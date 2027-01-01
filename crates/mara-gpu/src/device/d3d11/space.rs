//! 3D pictures on Direct3D 11.

use std::collections::HashMap;

use mara_scene::SpaceShader;
use windows::Win32::Graphics::Direct3D::{
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_SRV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use super::{D3d11Device, Texture, error, pipeline};
use crate::device::space::{
    Attachment, BufId, BufKind, Cover, SAMPLES, SpaceDevice, SpacePass, attributes,
};
use crate::device::{Blend, Device, Format, GpuError, ShaderId, TexDesc, TexId};
use crate::shader::hlsl;

/// Nothing here exists before the first 3D picture.
#[derive(Default)]
pub(super) struct Spaces {
    buffers: Vec<Option<(ID3D11Buffer, BufKind)>>,
    free: Vec<u32>,
    shaders: Vec<Shader>,
    depth_views: HashMap<TexId, ID3D11DepthStencilView>,
    common: Option<Common>,
}

struct Shader {
    translated: hlsl::Space,
    /// Made on the first use: the picture's and the depth map's.
    main: Option<(ID3D11VertexShader, ID3D11PixelShader, ID3D11InputLayout)>,
    depth: Option<(ID3D11VertexShader, ID3D11InputLayout)>,
    strides: [u32; 2],
}

struct Common {
    repeat: ID3D11SamplerState,
    compare: ID3D11SamplerState,
    /// Writing depth, and leaving it.
    writes: ID3D11DepthStencilState,
    reads: ID3D11DepthStencilState,
    one_sided: ID3D11RasterizerState,
    two_sided: ID3D11RasterizerState,
    map: ID3D11RasterizerState,
    white: ID3D11ShaderResourceView,
    /// Stands in for the depth map.
    near: ID3D11ShaderResourceView,
}

fn made<T>(what: &str, made: Option<T>) -> Result<T, GpuError> {
    made.ok_or_else(|| GpuError::new(format!("{what} returned nothing")))
}

fn sampler(
    device: &ID3D11Device,
    desc: &D3D11_SAMPLER_DESC,
) -> Result<ID3D11SamplerState, GpuError> {
    let mut state = None;
    // SAFETY: valid description, live out pointer.
    unsafe { device.CreateSamplerState(desc, Some(&mut state)) }
        .map_err(|e| error("CreateSamplerState", e))?;
    made("CreateSamplerState", state)
}

fn depth_state(
    device: &ID3D11Device,
    write: D3D11_DEPTH_WRITE_MASK,
) -> Result<ID3D11DepthStencilState, GpuError> {
    let desc = D3D11_DEPTH_STENCIL_DESC {
        DepthEnable: true.into(),
        DepthWriteMask: write,
        DepthFunc: D3D11_COMPARISON_LESS_EQUAL,
        ..Default::default()
    };
    let mut state = None;
    // SAFETY: valid description, live out pointer.
    unsafe { device.CreateDepthStencilState(&desc, Some(&mut state)) }
        .map_err(|e| error("CreateDepthStencilState", e))?;
    made("CreateDepthStencilState", state)
}

fn rasterizer(
    device: &ID3D11Device,
    cull: D3D11_CULL_MODE,
    slope: f32,
) -> Result<ID3D11RasterizerState, GpuError> {
    let desc = D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_SOLID,
        CullMode: cull,
        FrontCounterClockwise: true.into(),
        SlopeScaledDepthBias: slope,
        DepthClipEnable: true.into(),
        MultisampleEnable: true.into(),
        ..Default::default()
    };
    let mut state = None;
    // SAFETY: valid description, live out pointer.
    unsafe { device.CreateRasterizerState(&desc, Some(&mut state)) }
        .map_err(|e| error("CreateRasterizerState", e))?;
    made("CreateRasterizerState", state)
}

/// A texture of one pixel that never changes.
fn pixel(
    device: &ID3D11Device,
    format: DXGI_FORMAT,
    value: u32,
) -> Result<ID3D11ShaderResourceView, GpuError> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: 1,
        Height: 1,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: (&raw const value).cast(),
        SysMemPitch: 4,
        SysMemSlicePitch: 0,
    };
    let mut texture = None;
    // SAFETY: the description is one 4 byte pixel, which `data` points to.
    unsafe { device.CreateTexture2D(&desc, Some(&data), Some(&mut texture)) }
        .map_err(|e| error("CreateTexture2D", e))?;
    let texture = made("CreateTexture2D", texture)?;
    let mut view = None;
    // SAFETY: the texture has the shader resource bind flag.
    unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut view)) }
        .map_err(|e| error("CreateShaderResourceView", e))?;
    made("CreateShaderResourceView", view)
}

fn common(device: &ID3D11Device) -> Result<Common, GpuError> {
    let repeat = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_ANISOTROPIC,
        AddressU: D3D11_TEXTURE_ADDRESS_WRAP,
        AddressV: D3D11_TEXTURE_ADDRESS_WRAP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        MaxAnisotropy: 8,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        MaxLOD: f32::MAX,
        ..Default::default()
    };
    let compare = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        ComparisonFunc: D3D11_COMPARISON_LESS_EQUAL,
        MaxLOD: f32::MAX,
        ..Default::default()
    };
    Ok(Common {
        repeat: sampler(device, &repeat)?,
        compare: sampler(device, &compare)?,
        writes: depth_state(device, D3D11_DEPTH_WRITE_MASK_ALL)?,
        reads: depth_state(device, D3D11_DEPTH_WRITE_MASK_ZERO)?,
        one_sided: rasterizer(device, D3D11_CULL_BACK, 0.0)?,
        two_sided: rasterizer(device, D3D11_CULL_NONE, 0.0)?,
        map: rasterizer(device, D3D11_CULL_NONE, 2.0)?,
        white: pixel(device, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, u32::MAX)?,
        near: pixel(device, DXGI_FORMAT_R32_FLOAT, 0)?,
    })
}

fn input_layout(
    device: &ID3D11Device,
    shader: &SpaceShader,
    code: &[u8],
) -> Result<ID3D11InputLayout, GpuError> {
    let element = |slot, (location, before, numbers): (u32, u32, u8)| D3D11_INPUT_ELEMENT_DESC {
        SemanticName: s!("LOC"),
        SemanticIndex: location,
        Format: match numbers {
            1 => DXGI_FORMAT_R32_FLOAT,
            2 => DXGI_FORMAT_R32G32_FLOAT,
            3 => DXGI_FORMAT_R32G32B32_FLOAT,
            _ => DXGI_FORMAT_R32G32B32A32_FLOAT,
        },
        InputSlot: slot,
        AlignedByteOffset: before * 4,
        InputSlotClass: if slot == 0 {
            D3D11_INPUT_PER_VERTEX_DATA
        } else {
            D3D11_INPUT_PER_INSTANCE_DATA
        },
        InstanceDataStepRate: slot,
    };
    let elements: Vec<_> = attributes(shader.vertex, 0)
        .map(|a| element(0, a))
        .chain(attributes(shader.instance, shader.vertex.len() as u32).map(|a| element(1, a)))
        .collect();
    let mut layout = None;
    // SAFETY: `code` is the complete container of a vertex shader; the semantic name is static.
    unsafe { device.CreateInputLayout(&elements, code, Some(&mut layout)) }
        .map_err(|e| error("CreateInputLayout", e))?;
    made("CreateInputLayout", layout)
}

fn vertex_shader(device: &ID3D11Device, code: &[u8]) -> Result<ID3D11VertexShader, GpuError> {
    let mut shader = None;
    // SAFETY: `code` is a complete shader container.
    unsafe { device.CreateVertexShader(code, None, Some(&mut shader)) }
        .map_err(|e| error("CreateVertexShader", e))?;
    made("CreateVertexShader", shader)
}

impl D3d11Device {
    pub(super) fn forget_depth(&mut self, id: TexId) {
        self.spaces.depth_views.remove(&id);
    }

    fn space_buffer(&self, id: BufId) -> Result<&(ID3D11Buffer, BufKind), GpuError> {
        self.spaces
            .buffers
            .get(id.0 as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| GpuError::new("unknown buffer"))
    }

    pub(super) fn space_pass(&mut self, pass: &SpacePass) -> Result<(), GpuError> {
        let Some(common) = &self.spaces.common else {
            return Ok(());
        };
        let context = &self.context;
        let depth = self
            .spaces
            .depth_views
            .get(&pass.depth)
            .ok_or_else(|| GpuError::new("unknown depth target"))?;
        let target = match pass.color {
            Some((samples, _)) => self.texture(samples)?.target.clone(),
            None => None,
        };
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: pass.size.0 as f32,
            Height: pass.size.1 as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        let map = match pass.map {
            Some(map) => self.texture(map)?.view.clone(),
            None => common.near.clone(),
        };
        let globals = [Some(self.space_buffer(pass.globals)?.0.clone())];
        // SAFETY: every interface is alive for the calls, and slices are complete arrays.
        unsafe {
            context.PSSetShaderResources(1, Some(&[None, None, None, None, None]));
            context.OMSetRenderTargets(Some(std::slice::from_ref(&target)), depth);
            context.RSSetViewports(Some(&[viewport]));
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            if let Some(target) = &target {
                context.ClearRenderTargetView(target, &pass.clear);
            }
            context.ClearDepthStencilView(depth, D3D11_CLEAR_DEPTH.0, 1.0, 0);
            context.VSSetConstantBuffers(0, Some(&globals));
            context.PSSetConstantBuffers(0, Some(&globals));
            context.PSSetSamplers(
                5,
                Some(&[Some(common.repeat.clone()), Some(common.compare.clone())]),
            );
        }
        for call in &pass.calls {
            let Some(shader) = self.spaces.shaders.get(call.shader.0 as usize) else {
                continue;
            };
            let (vertex, pixel, layout) = match (call.cover, &shader.main, &shader.depth) {
                (Cover::Depth, _, Some((vertex, layout))) => (vertex, None, layout),
                (Cover::Solid { .. } | Cover::Glass { .. }, Some((vertex, pixel, layout)), _) => {
                    (vertex, Some(pixel), layout)
                }
                _ => continue,
            };
            let (raster, state, blend) = match call.cover {
                Cover::Depth => (&common.map, &common.writes, Blend::Replace),
                Cover::Solid { two_sided } => {
                    let raster = [&common.one_sided, &common.two_sided][usize::from(two_sided)];
                    (raster, &common.writes, Blend::Replace)
                }
                Cover::Glass { two_sided } => {
                    let raster = [&common.one_sided, &common.two_sided][usize::from(two_sided)];
                    (raster, &common.reads, Blend::Over)
                }
            };
            let view = |id: Option<TexId>| {
                let texture = id.and_then(|id| self.texture(id).ok());
                Some(texture.map_or(&common.white, |t| &t.view).clone())
            };
            let [a, b, c] = call.images.map(view);
            let vertices = [
                Some(self.space_buffer(call.vertices)?.0.clone()),
                Some(self.space_buffer(call.instances)?.0.clone()),
            ];
            let offsets = [0, call.offset];
            let indices = &self.space_buffer(call.indices)?.0;
            // SAFETY: as above; the vertex buffer arrays all have two entries, and the renderer
            // checked that indices and instances lie inside their buffers.
            unsafe {
                context.IASetInputLayout(layout);
                context.VSSetShader(vertex, None);
                context.PSSetShader(pixel, None);
                context.RSSetState(raster);
                context.OMSetDepthStencilState(state, 0);
                context.OMSetBlendState(&self.blends[blend as usize], None, u32::MAX);
                context.PSSetShaderResources(1, Some(&[a, b, c, Some(map.clone())]));
                context.IASetVertexBuffers(
                    0,
                    2,
                    Some(vertices.as_ptr()),
                    Some(shader.strides.as_ptr()),
                    Some(offsets.as_ptr()),
                );
                context.IASetIndexBuffer(indices, DXGI_FORMAT_R32_UINT, 0);
                context.DrawIndexedInstanced(call.index_count, call.count, 0, 0, 0);
            }
        }
        // SAFETY: as above. The renderer's own passes expect no depth and nothing bound.
        unsafe {
            context.PSSetShaderResources(1, Some(&[None, None, None, None, None]));
            context.OMSetRenderTargets(None, None);
            context.OMSetDepthStencilState(None, 0);
            if let Some((samples, finished)) = pass.color {
                context.ResolveSubresource(
                    &self.texture(finished)?.texture,
                    0,
                    &self.texture(samples)?.texture,
                    0,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                );
            }
        }
        Ok(())
    }
}

impl SpaceDevice for D3d11Device {
    fn create_buffer(&mut self, kind: BufKind, bytes: u32) -> Result<BufId, GpuError> {
        if kind == BufKind::Uniform && bytes > 64 * 1024 {
            return Err(GpuError::new(format!(
                "a buffer of {bytes} bytes is over 65536"
            )));
        }
        let bind = match kind {
            BufKind::Vertex => D3D11_BIND_VERTEX_BUFFER,
            BufKind::Index => D3D11_BIND_INDEX_BUFFER,
            BufKind::Uniform => D3D11_BIND_CONSTANT_BUFFER,
        };
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: bytes.max(16).next_multiple_of(16),
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind.0 as u32,
            ..Default::default()
        };
        let mut buffer = None;
        // SAFETY: valid description, live out pointer.
        unsafe { self.device.CreateBuffer(&desc, None, Some(&mut buffer)) }
            .map_err(|e| self.removed(e, "CreateBuffer"))?;
        let buffer = made("CreateBuffer", buffer)?;
        let id = self.spaces.free.pop().unwrap_or_else(|| {
            self.spaces.buffers.push(None);
            self.spaces.buffers.len() as u32 - 1
        });
        self.spaces.buffers[id as usize] = Some((buffer, kind));
        Ok(BufId(id))
    }

    fn write_buffer(&mut self, id: BufId, offset: u32, data: &[u8]) {
        let Ok((buffer, kind)) = self.space_buffer(id) else {
            return;
        };
        let mut desc = D3D11_BUFFER_DESC::default();
        // SAFETY: a getter on a live buffer.
        unsafe { buffer.GetDesc(&mut desc) };
        if data.is_empty() || offset as usize + data.len() > desc.ByteWidth as usize {
            return;
        }
        let part = D3D11_BOX {
            left: offset,
            top: 0,
            front: 0,
            right: offset + data.len() as u32,
            bottom: 1,
            back: 1,
        };
        // Constant buffers can only be replaced whole, from as many bytes as they have.
        let mut whole = Vec::new();
        let (part, source) = if *kind == BufKind::Uniform {
            whole.extend_from_slice(data);
            whole.resize(desc.ByteWidth as usize, 0);
            (None, whole.as_ptr())
        } else {
            (Some(&raw const part), data.as_ptr())
        };
        // SAFETY: the part lies inside the buffer, checked above, and `source` has as many bytes.
        unsafe {
            self.context
                .UpdateSubresource(buffer, 0, part, source.cast(), 0, 0);
        }
        self.uploaded += data.len() as u64;
    }

    fn destroy_buffer(&mut self, id: BufId) {
        if let Some(slot) = self.spaces.buffers.get_mut(id.0 as usize)
            && slot.take().is_some()
        {
            self.spaces.free.push(id.0);
        }
    }

    fn create_mipped(
        &mut self,
        (width, height): (u32, u32),
        levels: &[Vec<u8>],
    ) -> Result<TexId, GpuError> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: levels.len() as u32,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let data: Vec<D3D11_SUBRESOURCE_DATA> = (0..)
            .zip(levels)
            .map(|(level, pixels)| D3D11_SUBRESOURCE_DATA {
                pSysMem: pixels.as_ptr().cast(),
                SysMemPitch: (width >> level).max(1) * 4,
                SysMemSlicePitch: 0,
            })
            .collect();
        let mut texture = None;
        // SAFETY: there is one entry per level, and each level has all its rows, as the trait asks.
        unsafe {
            self.device
                .CreateTexture2D(&desc, Some(data.as_ptr()), Some(&mut texture))
        }
        .map_err(|e| self.removed(e, "CreateTexture2D"))?;
        let texture = made("CreateTexture2D", texture)?;
        let mut view = None;
        // SAFETY: the texture has the shader resource bind flag.
        unsafe {
            self.device
                .CreateShaderResourceView(&texture, None, Some(&mut view))
        }
        .map_err(|e| self.removed(e, "CreateShaderResourceView"))?;
        let view = made("CreateShaderResourceView", view)?;
        self.uploaded += levels.iter().map(|l| l.len() as u64).sum::<u64>();
        Ok(self.insert(Texture {
            texture,
            view,
            target: None,
            desc: TexDesc {
                width,
                height,
                format: Format::Bgra8,
                target: false,
            },
        }))
    }

    fn create_attachment(
        &mut self,
        (width, height): (u32, u32),
        kind: Attachment,
    ) -> Result<TexId, GpuError> {
        // Every pass has a depth target, so this comes before anything else that needs it.
        let unread = match &self.spaces.common {
            Some(common) => common.near.clone(),
            None => {
                let made =
                    common(&self.device).map_err(|e| self.lost().map_or(e, GpuError::lost))?;
                self.spaces.common.insert(made).near.clone()
            }
        };
        let (format, bind, samples) = match kind {
            Attachment::Color => (
                DXGI_FORMAT_B8G8R8A8_UNORM,
                D3D11_BIND_RENDER_TARGET,
                SAMPLES,
            ),
            Attachment::Depth => (DXGI_FORMAT_D32_FLOAT, D3D11_BIND_DEPTH_STENCIL, SAMPLES),
            Attachment::Map => (
                DXGI_FORMAT_R32_TYPELESS,
                D3D11_BIND_DEPTH_STENCIL | D3D11_BIND_SHADER_RESOURCE,
                1,
            ),
        };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: samples,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: valid description, live out pointer.
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut texture)) }
            .map_err(|e| self.removed(e, "CreateTexture2D"))?;
        let texture = made("CreateTexture2D", texture)?;
        let (mut view, mut target, mut depth) = (None, None, None);
        let readable = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_FLOAT,
            ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                },
            },
        };
        let stencil = D3D11_DEPTH_STENCIL_VIEW_DESC {
            Format: DXGI_FORMAT_D32_FLOAT,
            ViewDimension: if kind == Attachment::Map {
                D3D11_DSV_DIMENSION_TEXTURE2D
            } else {
                D3D11_DSV_DIMENSION_TEXTURE2DMS
            },
            ..Default::default()
        };
        // SAFETY: each view matches the bind flags, format and sample count chosen above.
        let created = unsafe {
            match kind {
                Attachment::Color => {
                    self.device
                        .CreateRenderTargetView(&texture, None, Some(&mut target))
                }
                Attachment::Depth => {
                    self.device
                        .CreateDepthStencilView(&texture, Some(&stencil), Some(&mut depth))
                }
                Attachment::Map => self
                    .device
                    .CreateDepthStencilView(&texture, Some(&stencil), Some(&mut depth))
                    .and_then(|()| {
                        self.device.CreateShaderResourceView(
                            &texture,
                            Some(&readable),
                            Some(&mut view),
                        )
                    }),
            }
        };
        created.map_err(|e| self.removed(e, "creating a view"))?;
        // Nobody reads the targets of several samples; the entry needs some view.
        let view = match kind {
            Attachment::Map => made("CreateShaderResourceView", view)?,
            Attachment::Color | Attachment::Depth => unread,
        };
        let id = self.insert(Texture {
            texture,
            view,
            target,
            desc: TexDesc {
                width,
                height,
                format: Format::Bgra8,
                target: true,
            },
        });
        if let Some(depth) = depth {
            self.spaces.depth_views.insert(id, depth);
        }
        Ok(id)
    }

    fn create_space_shader(&mut self, wgsl: &str) -> Result<ShaderId, String> {
        self.spaces.shaders.push(Shader {
            translated: hlsl::translate_space(wgsl)?,
            main: None,
            depth: None,
            strides: [0; 2],
        });
        Ok(ShaderId(self.spaces.shaders.len() as u32 - 1))
    }

    fn prepare(&mut self, id: ShaderId, shader: &SpaceShader, cover: Cover) -> Result<(), String> {
        let device = &self.device;
        let Some(known) = self.spaces.shaders.get_mut(id.0 as usize) else {
            return Err("unknown shader".into());
        };
        let compile = pipeline::compiler()?;
        let hlsl = &known.translated;
        let (vertex, instance) = shader.strides();
        known.strides = [vertex as u32 * 4, instance as u32 * 4];
        let text = |e: GpuError| e.to_string();
        if cover == Cover::Depth {
            if known.depth.is_none() {
                let entry = hlsl
                    .depth
                    .as_deref()
                    .ok_or("it needs the function `vs_depth`")?;
                let code = pipeline::run(compile, &hlsl.code, entry, s!("vs_5_0"))?;
                let layout = input_layout(device, shader, &code).map_err(text)?;
                known.depth = Some((vertex_shader(device, &code).map_err(text)?, layout));
            }
            return Ok(());
        }
        if known.main.is_none() {
            let code = pipeline::run(compile, &hlsl.code, &hlsl.vertex, s!("vs_5_0"))?;
            let pixels = pipeline::run(compile, &hlsl.code, &hlsl.fragment, s!("ps_5_0"))?;
            let layout = input_layout(device, shader, &code).map_err(text)?;
            let vertex = vertex_shader(device, &code).map_err(text)?;
            let mut pixel = None;
            // SAFETY: `pixels` is a complete shader container.
            unsafe { device.CreatePixelShader(&pixels, None, Some(&mut pixel)) }
                .map_err(|e| e.to_string())?;
            let pixel = made("CreatePixelShader", pixel).map_err(text)?;
            known.main = Some((vertex, pixel, layout));
        }
        Ok(())
    }
}
