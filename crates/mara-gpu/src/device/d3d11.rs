//! Direct3D 11 behind the [`Device`] trait, used on Windows.

mod pipeline;
mod shared;
#[cfg(feature = "3d")]
mod space;
mod surface;

use std::sync::Arc;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM,
    DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{DXGI_ADAPTER_DESC, IDXGIDevice, IDXGIDevice1, IDXGIDevice3};
use windows::core::{BOOL, Interface};

use mara_scene::SharedTexture;

use super::{
    Adapter, AdapterCandidate, Blend, Device, Format, Frame, GpuError, INSTANCE_SIZE, Pass,
    Pipeline, Presented, ShaderId, TexDesc, TexId, UNIFORM_SIZE, WindowTarget, instance_bytes,
    is_software_adapter,
};
pub(crate) use surface::D3d11Surface;

struct Texture {
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    target: Option<ID3D11RenderTargetView>,
    desc: TexDesc,
}

/// A dynamic buffer rewritten with `WRITE_DISCARD`.
struct Dynamic {
    buffer: ID3D11Buffer,
    size: u32,
    bind: D3D11_BIND_FLAG,
}

pub(crate) struct D3d11Device {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    textures: Vec<Option<Texture>>,
    free: Vec<u32>,
    shaders: pipeline::Shaders,
    blends: [ID3D11BlendState; 3],
    rasterizer: ID3D11RasterizerState,
    instances: Dynamic,
    globals: Dynamic,
    app: Dynamic,
    params: Dynamic,
    shared: shared::Shared,
    uploaded: u64,
    #[cfg(feature = "3d")]
    spaces: space::Spaces,
}

fn error(context: &str, e: windows::core::Error) -> GpuError {
    GpuError::new(format!("{context}: {e}"))
}

fn dxgi_format(format: Format) -> DXGI_FORMAT {
    match format {
        Format::Bgra8 => DXGI_FORMAT_B8G8R8A8_UNORM,
        Format::R8 => DXGI_FORMAT_R8_UNORM,
        Format::Rg8 => DXGI_FORMAT_R8G8_UNORM,
        Format::Rgba32F => DXGI_FORMAT_R32G32B32A32_FLOAT,
        Format::R32F => DXGI_FORMAT_R32_FLOAT,
    }
}

/// What DXGI says about the adapter behind `device`.
fn adapter_description(device: &ID3D11Device) -> Option<DXGI_ADAPTER_DESC> {
    let dxgi = device.cast::<IDXGIDevice>().ok()?;
    // SAFETY: a getter on a live interface.
    let adapter = unsafe { dxgi.GetAdapter() }.ok()?;
    // SAFETY: as above.
    unsafe { adapter.GetDesc() }.ok()
}

fn create_dynamic(
    device: &ID3D11Device,
    size: u32,
    bind: D3D11_BIND_FLAG,
) -> Result<Dynamic, GpuError> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: size.next_multiple_of(16),
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: bind.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut buffer = None;
    // SAFETY: the description is valid and the out pointer outlives the call.
    unsafe { device.CreateBuffer(&desc, None, Some(&mut buffer)) }
        .map_err(|e| error("CreateBuffer", e))?;
    let buffer = buffer.ok_or_else(|| GpuError::new("CreateBuffer returned nothing"))?;
    Ok(Dynamic {
        buffer,
        size: desc.ByteWidth,
        bind,
    })
}

impl D3d11Device {
    fn create(adapter: Adapter) -> Result<Self, GpuError> {
        let driver = match adapter {
            Adapter::Hardware => D3D_DRIVER_TYPE_HARDWARE,
            Adapter::Software => D3D_DRIVER_TYPE_WARP,
        };
        // One thread drives the device; skipping the driver's worker threads
        // saves memory and startup time.
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT
            | D3D11_CREATE_DEVICE_SINGLETHREADED
            | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
        let mut device = None;
        let mut context = None;
        // SAFETY: all out pointers are live locals.
        unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                flags,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .map_err(|e| error("D3D11CreateDevice", e))?;
        let device = device.ok_or_else(|| GpuError::new("no Direct3D 11 device"))?;
        let context = context.ok_or_else(|| GpuError::new("no Direct3D 11 context"))?;
        // Windows offers its software renderer as hardware when there is no
        // driver (vendor Microsoft, "Basic Render Driver").
        if adapter == Adapter::Hardware
            && let Some(description) = adapter_description(&device)
        {
            let end = description
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(description.Description.len());
            let name = String::from_utf16_lossy(&description.Description[..end]);
            let candidate = AdapterCandidate {
                name: &name,
                vendor_id: description.VendorId,
                device_id: description.DeviceId,
                is_cpu: false,
                is_low_power: false,
            };
            if is_software_adapter(&candidate) {
                return Err(GpuError::new(
                    "the only Direct3D adapter renders in software",
                ));
            }
        }
        // Queue at most one frame, so input shows up on the next refresh.
        if let Ok(dxgi) = device.cast::<IDXGIDevice1>() {
            // SAFETY: plain setter on a live interface.
            let _ = unsafe { dxgi.SetMaximumFrameLatency(1) };
        }
        let shaders = pipeline::Shaders::new(&device)?;
        let blends = [
            pipeline::blend_state(&device, Blend::Over)?,
            pipeline::blend_state(&device, Blend::Replace)?,
            pipeline::blend_state(&device, Blend::DualOver)?,
        ];
        let rasterizer = pipeline::rasterizer(&device)?;
        let instances = create_dynamic(&device, 64 * 1024, D3D11_BIND_VERTEX_BUFFER)?;
        let globals = create_dynamic(&device, 16, D3D11_BIND_CONSTANT_BUFFER)?;
        let app = create_dynamic(&device, 256, D3D11_BIND_CONSTANT_BUFFER)?;
        let params = create_dynamic(&device, UNIFORM_SIZE, D3D11_BIND_CONSTANT_BUFFER)?;
        Ok(Self {
            device,
            context,
            textures: Vec::new(),
            free: Vec::new(),
            shaders,
            blends,
            rasterizer,
            instances,
            globals,
            app,
            params,
            shared: Default::default(),
            uploaded: 0,
            #[cfg(feature = "3d")]
            spaces: Default::default(),
        })
    }

    fn texture(&self, id: TexId) -> Result<&Texture, GpuError> {
        self.textures
            .get(id.0 as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| GpuError::new("unknown texture"))
    }

    fn removed(&self, e: windows::core::Error, context: &str) -> GpuError {
        match self.lost() {
            Some(reason) => GpuError::lost(reason),
            None => error(context, e),
        }
    }

    /// Replaces the contents of a dynamic buffer, growing it when needed.
    fn write(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        dynamic: &mut Dynamic,
        bytes: &[u8],
    ) -> Result<(), GpuError> {
        if bytes.len() > dynamic.size as usize {
            let size = u32::try_from(bytes.len().next_power_of_two())
                .map_err(|_| GpuError::new("frame too large"))?;
            *dynamic = create_dynamic(device, size, dynamic.bind)?;
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the buffer is dynamic, so WRITE_DISCARD mapping is allowed.
        unsafe {
            context.Map(
                &dynamic.buffer,
                0,
                D3D11_MAP_WRITE_DISCARD,
                0,
                Some(&mut mapped),
            )
        }
        .map_err(|e| error("Map", e))?;
        // SAFETY: the mapping holds `dynamic.size >= bytes.len()` writable bytes
        // and does not overlap our slice.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.pData.cast::<u8>(), bytes.len());
            context.Unmap(&dynamic.buffer, 0);
        }
        Ok(())
    }

    fn render(&mut self, frame: &Frame, pass: &Pass, blocked: &[TexId]) -> Result<(), GpuError> {
        let Pass::Render {
            target,
            globals,
            moves,
            clear,
            draws,
        } = pass
        else {
            return Ok(());
        };
        let block = |b: &super::Block| {
            let start = b.offset as usize;
            frame.uniforms.get(start..start + b.len as usize)
        };
        let target = self.texture(*target)?;
        let rtv = target
            .target
            .clone()
            .ok_or_else(|| GpuError::new("texture is not a render target"))?;
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: target.desc.width as f32,
            Height: target.desc.height as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        let bytes = block(globals).ok_or_else(|| GpuError::new("bad globals block"))?;
        Self::write(&self.device, &self.context, &mut self.globals, bytes)?;
        let context = &self.context;
        // SAFETY: every interface passed below is alive for the call, and the
        // slices are complete arrays of the lengths given.
        unsafe {
            // Nothing may stay bound as input while it becomes the output.
            context.PSSetShaderResources(1, Some(&[None, None, None, None, None]));
            context.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            context.RSSetViewports(Some(&[viewport]));
            context.RSSetState(&self.rasterizer);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            if let Some(color) = clear {
                context.ClearRenderTargetView(&rtv, color);
            }
        }
        let mut bound: Option<(Pipeline, Blend)> = None;
        let mut moves = moves.iter().peekable();
        for (index, draw) in draws.iter().enumerate() {
            while let Some((_, moved)) = moves.next_if(|m| m.0 as usize <= index) {
                let bytes = block(moved).ok_or_else(|| GpuError::new("bad globals block"))?;
                Self::write(&self.device, &self.context, &mut self.globals, bytes)?;
            }
            let [x, y, width, height] = draw.scissor;
            if width == 0
                || height == 0
                || draw.textures.iter().flatten().any(|t| blocked.contains(t))
            {
                continue;
            }
            if bound != Some((draw.pipeline, draw.blend)) {
                if !self.shaders.bind(&self.context, draw.pipeline) {
                    continue;
                }
                let blend = &self.blends[draw.blend as usize];
                // SAFETY: the blend state belongs to this device.
                unsafe { self.context.OMSetBlendState(blend, None, u32::MAX) };
                bound = Some((draw.pipeline, draw.blend));
            }
            if let Some(bytes) = draw.params.as_ref().and_then(&block) {
                Self::write(&self.device, &self.context, &mut self.params, bytes)?;
            }
            if let Some(bytes) = draw.app.as_ref().and_then(&block) {
                Self::write(&self.device, &self.context, &mut self.app, bytes)?;
            }
            let views: Vec<Option<ID3D11ShaderResourceView>> = draw
                .textures
                .iter()
                .map(|id| {
                    id.and_then(|id| self.textures.get(id.0 as usize))
                        .and_then(Option::as_ref)
                        .map(|t| t.view.clone())
                })
                .collect();
            let buffers = [
                Some(self.globals.buffer.clone()),
                Some(self.app.buffer.clone()),
                None,
                None,
                None,
                None,
                Some(self.params.buffer.clone()),
            ];
            let scissor = windows::Win32::Foundation::RECT {
                left: x as i32,
                top: y as i32,
                right: (x + width) as i32,
                bottom: (y + height) as i32,
            };
            // SAFETY: as above; buffer and view arrays match their slot ranges.
            unsafe {
                self.context.VSSetConstantBuffers(0, Some(&buffers));
                self.context.PSSetConstantBuffers(0, Some(&buffers));
                self.context.PSSetShaderResources(1, Some(&views));
                self.context.RSSetScissorRects(Some(&[scissor]));
                let stride = INSTANCE_SIZE;
                let offset = 0;
                self.context.IASetVertexBuffers(
                    0,
                    1,
                    Some(&Some(self.instances.buffer.clone())),
                    Some(&stride),
                    Some(&offset),
                );
                self.context.DrawInstanced(
                    4,
                    draw.instances.end - draw.instances.start,
                    0,
                    draw.instances.start,
                );
            }
        }
        Ok(())
    }
}

impl Device for D3d11Device {
    type Surface = D3d11Surface;

    fn headless(adapter: Adapter) -> Result<Self, GpuError> {
        Self::create(adapter)
    }

    fn for_window<W: WindowTarget>(
        adapter: Adapter,
        window: Arc<W>,
        width: u32,
        height: u32,
    ) -> Result<(Self, D3d11Surface), GpuError> {
        let mut device = Self::create(adapter)?;
        let surface = device.create_surface(window, width, height)?;
        Ok((device, surface))
    }

    fn dual_source(&self) -> bool {
        // Required by feature level 11.0.
        true
    }

    fn max_texture_size(&self) -> u32 {
        D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION
    }

    fn description(&self) -> String {
        let name = adapter_description(&self.device).map(|d| {
            let len = d.Description.iter().position(|&c| c == 0).unwrap_or(0);
            String::from_utf16_lossy(&d.Description[..len])
        });
        name.unwrap_or_else(|| "Direct3D 11".to_owned())
    }

    fn create_texture(&mut self, desc: TexDesc) -> Result<TexId, GpuError> {
        let max = self.max_texture_size();
        if desc.width == 0 || desc.height == 0 || desc.width > max || desc.height > max {
            return Err(GpuError::new(format!(
                "texture size {}x{} is outside 1..={max}",
                desc.width, desc.height
            )));
        }
        let mut bind = D3D11_BIND_SHADER_RESOURCE.0;
        if desc.target {
            bind |= D3D11_BIND_RENDER_TARGET.0;
        }
        let description = D3D11_TEXTURE2D_DESC {
            Width: desc.width,
            Height: desc.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: dxgi_format(desc.format),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: valid description, live out pointer.
        unsafe {
            self.device
                .CreateTexture2D(&description, None, Some(&mut texture))
        }
        .map_err(|e| self.removed(e, "CreateTexture2D"))?;
        let texture = texture.ok_or_else(|| GpuError::new("no texture"))?;
        let mut view = None;
        // SAFETY: the texture has the shader resource bind flag.
        unsafe {
            self.device
                .CreateShaderResourceView(&texture, None, Some(&mut view))
        }
        .map_err(|e| self.removed(e, "CreateShaderResourceView"))?;
        let view = view.ok_or_else(|| GpuError::new("no shader resource view"))?;
        let mut target = None;
        if desc.target {
            // SAFETY: the texture has the render target bind flag.
            unsafe {
                self.device
                    .CreateRenderTargetView(&texture, None, Some(&mut target))
            }
            .map_err(|e| self.removed(e, "CreateRenderTargetView"))?;
        }
        Ok(self.insert(Texture {
            texture,
            view,
            target,
            desc,
        }))
    }

    fn destroy_texture(&mut self, id: TexId) {
        if let Some(slot) = self.textures.get_mut(id.0 as usize)
            && slot.take().is_some()
        {
            self.free.push(id.0);
            self.shared.forget(id);
            #[cfg(feature = "3d")]
            self.forget_depth(id);
        }
    }

    fn import_shared(
        &mut self,
        texture: &SharedTexture,
        size: (u32, u32),
    ) -> Result<[Option<TexId>; 2], String> {
        self.open_shared(texture, size)
    }

    fn shared_error(&mut self) -> Option<String> {
        self.shared.take_error()
    }

    fn upload(&mut self, id: TexId, rect: [u32; 4], data: &[u8], stride: usize) {
        let Ok(texture) = self.texture(id) else {
            return;
        };
        let [x, y, width, height] = rect;
        let row = width as usize * texture.desc.format.bytes_per_texel() as usize;
        if width == 0
            || height == 0
            || x + width > texture.desc.width
            || y + height > texture.desc.height
            || stride < row
            || data.len() < stride * (height as usize - 1) + row
        {
            return;
        }
        let area = D3D11_BOX {
            left: x,
            top: y,
            front: 0,
            right: x + width,
            bottom: y + height,
            back: 1,
        };
        // SAFETY: the box lies inside the texture and `data` covers every row,
        // both checked above.
        unsafe {
            self.context.UpdateSubresource(
                &texture.texture,
                0,
                Some(&area),
                data.as_ptr().cast(),
                stride as u32,
                0,
            );
        }
        self.uploaded += row as u64 * u64::from(height);
    }

    fn take_uploaded(&mut self) -> u64 {
        std::mem::take(&mut self.uploaded)
    }

    fn create_shader(&mut self, wgsl: &str) -> Result<ShaderId, String> {
        self.shaders.create(&self.device, wgsl)
    }

    fn submit(&mut self, frame: &Frame) -> Result<(), GpuError> {
        if frame.is_empty() {
            return Ok(());
        }
        let instances = instance_bytes(&frame.instances);
        if !instances.is_empty() {
            Self::write(&self.device, &self.context, &mut self.instances, instances)?;
        }
        self.uploaded += frame.buffer_bytes();
        let held = self.acquire_shared(&frame.shared);
        let drawn = self.run(frame, &held.blocked);
        self.release_shared(held);
        drawn?;
        match self.lost() {
            Some(reason) => Err(GpuError::lost(reason)),
            None => Ok(()),
        }
    }

    fn read(&mut self, id: TexId) -> Result<Vec<u32>, GpuError> {
        let texture = self.texture(id)?;
        let TexDesc { width, height, .. } = texture.desc;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging = None;
        // SAFETY: valid description, live out pointer.
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut staging)) }
            .map_err(|e| self.removed(e, "CreateTexture2D staging"))?;
        let staging = staging.ok_or_else(|| GpuError::new("no staging texture"))?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: same size and format as the source.
        unsafe {
            self.context.CopyResource(&staging, &texture.texture);
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .map_err(|e| self.removed(e, "Map staging"))?;
        let mut pixels = Vec::with_capacity(width as usize * height as usize);
        for y in 0..height as usize {
            // SAFETY: the mapping has `height` rows of `RowPitch` bytes, each
            // starting with `width` 4 byte texels.
            let row = unsafe {
                std::slice::from_raw_parts(
                    mapped
                        .pData
                        .cast::<u8>()
                        .add(y * mapped.RowPitch as usize)
                        .cast::<u32>(),
                    width as usize,
                )
            };
            pixels.extend_from_slice(row);
        }
        // SAFETY: mapped above.
        unsafe { self.context.Unmap(&staging, 0) };
        Ok(pixels)
    }

    fn create_surface<W: WindowTarget>(
        &mut self,
        window: Arc<W>,
        width: u32,
        height: u32,
    ) -> Result<D3d11Surface, GpuError> {
        D3d11Surface::new(&self.device, window, width, height)
    }

    fn resize_surface(
        &mut self,
        surface: &mut D3d11Surface,
        width: u32,
        height: u32,
    ) -> Result<(), GpuError> {
        surface
            .resize(&self.context, width, height)
            .map_err(|e| self.removed(e, "ResizeBuffers"))
    }

    fn present(
        &mut self,
        surface: &mut D3d11Surface,
        canvas: TexId,
        damage: &[[u32; 4]],
    ) -> Result<Presented, GpuError> {
        let canvas = self.texture(canvas)?;
        surface
            .present(
                &self.context,
                &canvas.texture,
                [canvas.desc.width, canvas.desc.height],
                damage,
            )
            .map_err(|e| self.removed(e, "Present"))
    }

    fn finish(&mut self) -> Result<(), GpuError> {
        let description = D3D11_QUERY_DESC {
            Query: D3D11_QUERY_EVENT,
            MiscFlags: 0,
        };
        let mut query = None;
        // SAFETY: valid description, live out pointer.
        unsafe { self.device.CreateQuery(&description, Some(&mut query)) }
            .map_err(|e| self.removed(e, "CreateQuery"))?;
        let query = query.ok_or_else(|| GpuError::new("no query"))?;
        // SAFETY: the query is an event query of this device.
        unsafe {
            self.context.End(&query);
            self.context.Flush();
        }
        let mut done = BOOL::default();
        loop {
            // The binding turns "not yet" (S_FALSE) into success, so the
            // flag is what tells.
            // SAFETY: an event query writes one BOOL.
            unsafe {
                self.context.GetData(
                    &query,
                    Some((&raw mut done).cast()),
                    std::mem::size_of::<BOOL>() as u32,
                    0,
                )
            }
            .map_err(|e| self.removed(e, "GetData"))?;
            if done.as_bool() {
                return Ok(());
            }
            std::thread::yield_now();
        }
    }

    fn trim(&mut self) {
        // SAFETY: nothing needs the bound state; every pass sets its own.
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
        if let Ok(dxgi) = self.device.cast::<IDXGIDevice3>() {
            // SAFETY: plain call on a live interface.
            unsafe { dxgi.Trim() };
        }
    }

    fn lost(&self) -> Option<String> {
        // SAFETY: getter on a live device.
        unsafe { self.device.GetDeviceRemovedReason() }
            .err()
            .map(|e| format!("device removed: {e}"))
    }
}

impl D3d11Device {
    fn insert(&mut self, texture: Texture) -> TexId {
        let entry = Some(texture);
        let id = match self.free.pop() {
            Some(id) => {
                self.textures[id as usize] = entry;
                id
            }
            None => {
                self.textures.push(entry);
                self.textures.len() as u32 - 1
            }
        };
        TexId(id)
    }

    /// Records every pass, leaving out draws of `blocked` textures.
    fn run(&mut self, frame: &Frame, blocked: &[TexId]) -> Result<(), GpuError> {
        for pass in &frame.passes {
            match pass {
                Pass::Render { .. } => self.render(frame, pass, blocked)?,
                #[cfg(feature = "3d")]
                Pass::Space(pass) => self.space_pass(pass)?,
                Pass::Copy {
                    src,
                    dst,
                    src_rect,
                    dst_origin,
                } => {
                    let [x, y, width, height] = *src_rect;
                    let area = D3D11_BOX {
                        left: x,
                        top: y,
                        front: 0,
                        right: x + width,
                        bottom: y + height,
                        back: 1,
                    };
                    let source = &self.texture(*src)?.texture;
                    let destination = &self.texture(*dst)?.texture;
                    // SAFETY: both textures are alive; D3D11 validates the box.
                    unsafe {
                        self.context.CopySubresourceRegion(
                            destination,
                            0,
                            dst_origin[0],
                            dst_origin[1],
                            0,
                            source,
                            0,
                            Some(&area),
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
