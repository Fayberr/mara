//! wgpu (Vulkan) behind the [`Device`] trait, used on Linux.

mod dmabuf;
#[cfg(feature = "3d")]
mod space;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

use mara_scene::SharedTexture;

use super::{
    Adapter, AdapterCandidate, Blend, Device, Format, Frame, GpuError, INSTANCE_SIZE, Pass,
    Pipeline, Presented, ShaderId, TexDesc, TexId, UNIFORM_SIZE, WindowTarget, instance_bytes,
    select_adapter,
};
use crate::shader::Builtin;

struct Texture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    desc: TexDesc,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct BindKey {
    textures: [Option<TexId>; 5],
    /// Zero for built-ins, the app block length for custom shaders.
    app: u32,
}

pub(crate) struct WgpuDevice {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    dual: bool,
    textures: Vec<Option<Texture>>,
    free: Vec<u32>,
    builtin_layout: wgpu::BindGroupLayout,
    custom_layout: wgpu::BindGroupLayout,
    builtin_pipeline_layout: wgpu::PipelineLayout,
    custom_pipeline_layout: wgpu::PipelineLayout,
    modules: HashMap<Builtin, wgpu::ShaderModule>,
    custom: Vec<wgpu::ShaderModule>,
    pipelines: HashMap<(Pipeline, Blend, wgpu::TextureFormat), wgpu::RenderPipeline>,
    bind_groups: HashMap<BindKey, wgpu::BindGroup>,
    instances: wgpu::Buffer,
    uniforms: wgpu::Buffer,
    uploaded: u64,
    #[cfg(feature = "3d")]
    spaces: space::Spaces,
    /// Stands in for unused texture bindings.
    dummy: wgpu::TextureView,
    lost: Arc<Mutex<Option<String>>>,
    errors: Arc<Mutex<Option<String>>>,
}

pub(crate) struct WgpuSurface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// Uniforms of the copy that puts the canvas on screen.
    blit: wgpu::Buffer,
}

struct ThreadWaker(std::thread::Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park(),
        }
    }
}

fn texture_format(format: Format) -> wgpu::TextureFormat {
    match format {
        Format::Bgra8 => wgpu::TextureFormat::Bgra8Unorm,
        Format::R8 => wgpu::TextureFormat::R8Unorm,
        Format::Rg8 => wgpu::TextureFormat::Rg8Unorm,
        Format::Rgba32F => wgpu::TextureFormat::Rgba32Float,
        Format::R32F => wgpu::TextureFormat::R32Float,
    }
}

fn blend_state(blend: Blend) -> wgpu::BlendState {
    let dst = match blend {
        Blend::Over => wgpu::BlendFactor::OneMinusSrcAlpha,
        Blend::Replace => wgpu::BlendFactor::Zero,
        Blend::DualOver => wgpu::BlendFactor::OneMinusSrc1,
    };
    let alpha_dst = match blend {
        Blend::Over => wgpu::BlendFactor::OneMinusSrcAlpha,
        Blend::Replace => wgpu::BlendFactor::Zero,
        Blend::DualOver => wgpu::BlendFactor::OneMinusSrc1Alpha,
    };
    let component = |dst_factor| wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState {
        color: component(dst),
        alpha: component(alpha_dst),
    }
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn buffer(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

const INSTANCE_ATTRIBUTES: [wgpu::VertexAttribute; 10] = {
    let mut attributes = [wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: 0,
        shader_location: 0,
    }; 10];
    let mut i = 0;
    while i < 10 {
        attributes[i].offset = 16 * i as u64;
        attributes[i].shader_location = i as u32;
        i += 1;
    }
    attributes[9].format = wgpu::VertexFormat::Uint32x4;
    attributes
};

impl WgpuDevice {
    fn create(
        adapter_choice: Adapter,
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'static>>,
    ) -> Result<Self, GpuError> {
        let adapters: Vec<wgpu::Adapter> =
            block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN))
                .into_iter()
                .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
                .collect();
        let infos: Vec<wgpu::AdapterInfo> = adapters.iter().map(|a| a.get_info()).collect();
        let candidates: Vec<AdapterCandidate<'_>> = infos
            .iter()
            .map(|info| AdapterCandidate {
                name: &info.name,
                vendor_id: info.vendor,
                device_id: info.device,
                is_cpu: info.device_type == wgpu::DeviceType::Cpu,
                is_low_power: info.device_type == wgpu::DeviceType::IntegratedGpu,
            })
            .collect();
        let Some(chosen) = select_adapter(adapter_choice, &candidates) else {
            return Err(match adapter_choice {
                Adapter::Hardware => GpuError::new("no hardware Vulkan adapter"),
                Adapter::Software => GpuError::new("no software Vulkan adapter"),
            });
        };
        let adapter = adapters
            .into_iter()
            .nth(chosen)
            .ok_or_else(|| GpuError::new("selected Vulkan adapter disappeared"))?;
        let dual = adapter
            .features()
            .contains(wgpu::Features::DUAL_SOURCE_BLENDING);
        let features = if dual {
            wgpu::Features::DUAL_SOURCE_BLENDING
        } else {
            wgpu::Features::empty()
        };
        let (device, queue) = block_on(
            adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("mara"),
                required_features: features,
                required_limits: wgpu::Limits {
                    // The bones of models in a 3D scene take up to 62 KB, as Direct3D 11 allows.
                    #[cfg(feature = "3d")]
                    max_uniform_buffer_binding_size: adapter
                        .limits()
                        .max_uniform_buffer_binding_size
                        .min(64 << 10),
                    ..wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits())
                },
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                ..Default::default()
            }),
        )
        .map_err(|e| GpuError::new(format!("no Vulkan device: {e}")))?;

        // wgpu panics on uncaptured errors by default; record them instead.
        let lost = Arc::new(Mutex::new(None));
        let errors = Arc::new(Mutex::new(None));
        let sink = Arc::clone(&lost);
        device.set_device_lost_callback(move |reason, message| {
            if let Ok(mut slot) = sink.lock() {
                *slot = Some(format!("{reason:?}: {message}"));
            }
        });
        let sink = Arc::clone(&errors);
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            if let Ok(mut slot) = sink.lock() {
                slot.get_or_insert(error.to_string());
            }
        }));

        let mut entries = vec![uniform_entry(0)];
        entries.extend((1..=5).map(texture_entry));
        entries.push(uniform_entry(6));
        let builtin_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mara builtin"),
            entries: &entries,
        });
        let custom_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mara custom"),
            entries: &[
                uniform_entry(0),
                uniform_entry(1),
                texture_entry(4),
                texture_entry(5),
                uniform_entry(6),
            ],
        });
        let pipeline_layout = |layout: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            })
        };
        let builtin_pipeline_layout = pipeline_layout(&builtin_layout);
        let custom_pipeline_layout = pipeline_layout(&custom_layout);
        let dummy = device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d::default(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                texture_binding_view_dimension: None,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let instances = buffer(&device, 64 * 1024, wgpu::BufferUsages::VERTEX);
        let uniforms = buffer(&device, 64 * 1024, wgpu::BufferUsages::UNIFORM);

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            dual,
            textures: Vec::new(),
            free: Vec::new(),
            builtin_layout,
            custom_layout,
            builtin_pipeline_layout,
            custom_pipeline_layout,
            modules: HashMap::new(),
            custom: Vec::new(),
            pipelines: HashMap::new(),
            bind_groups: HashMap::new(),
            instances,
            uniforms,
            uploaded: 0,
            #[cfg(feature = "3d")]
            spaces: Default::default(),
            dummy,
            lost,
            errors,
        })
    }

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

    fn remove(&mut self, id: TexId) {
        if let Some(slot) = self.textures.get_mut(id.0 as usize)
            && slot.take().is_some()
        {
            self.free.push(id.0);
            self.bind_groups
                .retain(|key, _| !key.textures.contains(&Some(id)));
        }
    }

    fn texture(&self, id: TexId) -> Result<&Texture, GpuError> {
        self.textures
            .get(id.0 as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| GpuError::new("unknown texture"))
    }

    fn view(&self, id: Option<TexId>) -> &wgpu::TextureView {
        id.and_then(|id| self.textures.get(id.0 as usize))
            .and_then(Option::as_ref)
            .map_or(&self.dummy, |t| &t.view)
    }

    fn pipeline(&mut self, pipeline: Pipeline, blend: Blend, format: wgpu::TextureFormat) {
        if self.pipelines.contains_key(&(pipeline, blend, format)) {
            return;
        }
        let device = &self.device;
        let (module, layout, instanced) = match pipeline {
            Pipeline::Builtin(builtin) => {
                let module = self.modules.entry(builtin).or_insert_with(|| {
                    device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some(builtin.name()),
                        source: wgpu::ShaderSource::Wgsl(builtin.wgsl().into()),
                    })
                });
                let instanced = matches!(builtin, Builtin::Prim | Builtin::PrimSingle);
                (&*module, &self.builtin_pipeline_layout, instanced)
            }
            Pipeline::Custom(id) => match self.custom.get(id.0 as usize) {
                Some(module) => (module, &self.custom_pipeline_layout, false),
                None => return,
            },
        };
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: u64::from(INSTANCE_SIZE),
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &INSTANCE_ATTRIBUTES,
        };
        let buffers = [Some(instance_layout)];
        let created = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: if instanced { &buffers } else { &[] },
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: (blend != Blend::Replace).then(|| blend_state(blend)),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.pipelines.insert((pipeline, blend, format), created);
    }

    fn bind_group(&mut self, key: BindKey) {
        if self.bind_groups.contains_key(&key) {
            return;
        }
        let uniform = |binding, size: u32| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &self.uniforms,
                offset: 0,
                size: std::num::NonZeroU64::new(u64::from(size)),
            }),
        };
        let texture = |binding, id| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(self.view(id)),
        };
        let (layout, entries) = if key.app == 0 {
            let mut entries = vec![uniform(0, 16)];
            entries.extend((1..=5).map(|i| texture(i, key.textures[i as usize - 1])));
            entries.push(uniform(6, UNIFORM_SIZE));
            (&self.builtin_layout, entries)
        } else {
            let entries = vec![
                uniform(0, 16),
                uniform(1, key.app),
                texture(4, key.textures[3]),
                texture(5, key.textures[4]),
                uniform(6, UNIFORM_SIZE),
            ];
            (&self.custom_layout, entries)
        };
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &entries,
        });
        self.bind_groups.insert(key, group);
    }

    fn upload_buffers(&mut self, frame: &Frame) {
        let instances = instance_bytes(&frame.instances);
        if instances.len() as u64 > self.instances.size() {
            let size = (instances.len() as u64).next_power_of_two();
            self.instances = buffer(&self.device, size, wgpu::BufferUsages::VERTEX);
        }
        // Every dynamic offset must leave room for a whole binding.
        let needed = frame.uniforms.len() as u64 + u64::from(UNIFORM_SIZE);
        if needed > self.uniforms.size() {
            let size = needed.next_power_of_two();
            self.uniforms = buffer(&self.device, size, wgpu::BufferUsages::UNIFORM);
            self.bind_groups.clear();
        }
        if !instances.is_empty() {
            self.queue.write_buffer(&self.instances, 0, instances);
        }
        if !frame.uniforms.is_empty() {
            self.queue.write_buffer(&self.uniforms, 0, &frame.uniforms);
        }
    }

    fn check(&self) -> Result<(), GpuError> {
        if let Some(message) = self.lost() {
            return Err(GpuError::lost(message));
        }
        match self.errors.lock().ok().and_then(|mut e| e.take()) {
            Some(message) => Err(GpuError::new(message)),
            None => Ok(()),
        }
    }

    fn surface_config(
        &self,
        surface: &wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<wgpu::SurfaceConfiguration, GpuError> {
        let caps = surface.get_capabilities(&self.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .ok_or_else(|| GpuError::new("the surface offers no 8 bit linear format"))?;
        // Composited transparency when the window system offers it.
        let alpha_mode = caps
            .alpha_modes
            .iter()
            .copied()
            .find(|m| *m == wgpu::CompositeAlphaMode::PreMultiplied)
            .or_else(|| caps.alpha_modes.first().copied())
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);
        Ok(wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::default(),
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats: Vec::new(),
            desired_maximum_frame_latency: 1,
        })
    }
}

impl Device for WgpuDevice {
    type Surface = WgpuSurface;

    fn headless(adapter: Adapter) -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        Self::create(adapter, instance, None)
    }

    fn for_window<W: WindowTarget>(
        adapter: Adapter,
        window: Arc<W>,
        width: u32,
        height: u32,
    ) -> Result<(Self, WgpuSurface), GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance
            .create_surface(window)
            .map_err(|e| GpuError::new(format!("no Vulkan surface: {e}")))?;
        let mut device = Self::create(adapter, instance, Some(&surface))?;
        let surface = device.configure_surface(surface, width, height)?;
        Ok((device, surface))
    }

    fn dual_source(&self) -> bool {
        self.dual
    }

    fn max_texture_size(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    fn description(&self) -> String {
        let info = self.adapter.get_info();
        format!("{} ({:?}, {:?})", info.name, info.device_type, info.backend)
    }

    fn create_texture(&mut self, desc: TexDesc) -> Result<TexId, GpuError> {
        let max = self.max_texture_size();
        if desc.width == 0 || desc.height == 0 || desc.width > max || desc.height > max {
            return Err(GpuError::new(format!(
                "texture size {}x{} is outside 1..={max}",
                desc.width, desc.height
            )));
        }
        let mut usage = wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC;
        if desc.target {
            usage |= wgpu::TextureUsages::RENDER_ATTACHMENT;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: desc.width,
                height: desc.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: texture_format(desc.format),
            usage,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(self.insert(Texture {
            texture,
            view,
            desc,
        }))
    }

    fn destroy_texture(&mut self, id: TexId) {
        self.remove(id);
    }

    fn import_shared(
        &mut self,
        texture: &SharedTexture,
        size: (u32, u32),
    ) -> Result<[Option<TexId>; 2], String> {
        self.open_shared(texture, size)
    }

    fn shared_error(&mut self) -> Option<String> {
        // Imports that need waiting are refused, so nothing fails later.
        None
    }

    fn upload(&mut self, id: TexId, rect: [u32; 4], data: &[u8], stride: usize) {
        let Ok(texture) = self.texture(id) else {
            return;
        };
        let [x, y, width, height] = rect;
        if width == 0 || height == 0 {
            return;
        }
        // One row has no pitch to speak of, however large the stride says it is.
        let row = width as usize * texture.desc.format.bytes_per_texel() as usize;
        let Ok(pitch) = u32::try_from(if height == 1 { row } else { stride }) else {
            return;
        };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.uploaded += row as u64 * u64::from(height);
    }

    fn take_uploaded(&mut self) -> u64 {
        std::mem::take(&mut self.uploaded)
    }

    fn create_shader(&mut self, wgsl: &str) -> Result<ShaderId, String> {
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("mara effect"),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            });
        if let Some(error) = block_on(scope.pop()) {
            return Err(error.to_string());
        }
        self.custom.push(module);
        let id = ShaderId(self.custom.len() as u32 - 1);
        // Pipeline creation can still fail (a mismatched interface), so do it
        // now, inside a scope, rather than during a frame.
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        for blend in [Blend::Over, Blend::Replace] {
            self.pipeline(Pipeline::Custom(id), blend, wgpu::TextureFormat::Bgra8Unorm);
        }
        match block_on(scope.pop()) {
            Some(error) => {
                self.pipelines
                    .retain(|(p, _, _), _| *p != Pipeline::Custom(id));
                Err(error.to_string())
            }
            None => Ok(id),
        }
    }

    fn submit(&mut self, frame: &Frame) -> Result<(), GpuError> {
        self.check()?;
        if frame.is_empty() {
            return Ok(());
        }
        self.upload_buffers(frame);
        self.uploaded += frame.buffer_bytes();
        // Pipelines and bind groups first: passes borrow them.
        for pass in &frame.passes {
            let Pass::Render { draws, .. } = pass else {
                continue;
            };
            for draw in draws {
                self.pipeline(draw.pipeline, draw.blend, wgpu::TextureFormat::Bgra8Unorm);
                self.bind_group(bind_key(draw));
            }
        }
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        for pass in &frame.passes {
            match pass {
                Pass::Render {
                    target,
                    globals,
                    moves,
                    clear,
                    draws,
                } => {
                    let view = &self.texture(*target)?.view;
                    let load = match clear {
                        Some([r, g, b, a]) => wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(*r),
                            g: f64::from(*g),
                            b: f64::from(*b),
                            a: f64::from(*a),
                        }),
                        None => wgpu::LoadOp::Load,
                    };
                    let mut render = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: None,
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                    render.set_vertex_buffer(0, self.instances.slice(..));
                    let mut globals = *globals;
                    let mut moves = moves.iter().peekable();
                    for (index, draw) in draws.iter().enumerate() {
                        while let Some((_, block)) = moves.next_if(|m| m.0 as usize <= index) {
                            globals = *block;
                        }
                        let key = (draw.pipeline, draw.blend, wgpu::TextureFormat::Bgra8Unorm);
                        let (Some(pipeline), Some(group)) = (
                            self.pipelines.get(&key),
                            self.bind_groups.get(&bind_key(draw)),
                        ) else {
                            continue;
                        };
                        let [x, y, w, h] = draw.scissor;
                        if w == 0 || h == 0 {
                            continue;
                        }
                        render.set_pipeline(pipeline);
                        let params = draw.params.map_or(0, |b| b.offset);
                        match draw.app {
                            Some(app) => render.set_bind_group(
                                0,
                                group,
                                &[globals.offset, app.offset, params],
                            ),
                            None => render.set_bind_group(0, group, &[globals.offset, params]),
                        }
                        render.set_scissor_rect(x, y, w, h);
                        render.draw(0..4, draw.instances.clone());
                    }
                }
                #[cfg(feature = "3d")]
                Pass::Space(pass) => self.space_pass(&mut encoder, pass)?,
                Pass::Copy {
                    src,
                    dst,
                    src_rect,
                    dst_origin,
                } => {
                    let [x, y, width, height] = *src_rect;
                    let info = |texture, x, y| wgpu::TexelCopyTextureInfo {
                        texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    };
                    encoder.copy_texture_to_texture(
                        info(&self.texture(*src)?.texture, x, y),
                        info(&self.texture(*dst)?.texture, dst_origin[0], dst_origin[1]),
                        wgpu::Extent3d {
                            width,
                            height,
                            depth_or_array_layers: 1,
                        },
                    );
                }
            }
        }
        self.queue.submit([encoder.finish()]);
        self.check()
    }

    fn read(&mut self, id: TexId) -> Result<Vec<u32>, GpuError> {
        self.check()?;
        let texture = self.texture(id)?;
        let TexDesc { width, height, .. } = texture.desc;
        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            texture.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        let slice = staging.slice(..);
        let (send, receive) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            // The receiver outlives the poll below.
            let _ = send.send(result);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::lost(e.to_string()))?;
        receive
            .recv()
            .map_err(|e| GpuError::new(e.to_string()))?
            .map_err(|e| GpuError::new(e.to_string()))?;
        let data = slice
            .get_mapped_range()
            .map_err(|e| GpuError::new(e.to_string()))?;
        let mut pixels = Vec::with_capacity(width as usize * height as usize);
        for line in data.chunks_exact(row as usize) {
            pixels.extend(
                line.as_chunks::<4>()
                    .0
                    .iter()
                    .take(width as usize)
                    .map(|&p| u32::from_le_bytes(p)),
            );
        }
        self.check()?;
        Ok(pixels)
    }

    fn create_surface<W: WindowTarget>(
        &mut self,
        window: Arc<W>,
        width: u32,
        height: u32,
    ) -> Result<WgpuSurface, GpuError> {
        let surface = self
            .instance
            .create_surface(window)
            .map_err(|e| GpuError::new(format!("no Vulkan surface: {e}")))?;
        self.configure_surface(surface, width, height)
    }

    fn resize_surface(
        &mut self,
        surface: &mut WgpuSurface,
        width: u32,
        height: u32,
    ) -> Result<(), GpuError> {
        surface.config.width = width.max(1);
        surface.config.height = height.max(1);
        surface.surface.configure(&self.device, &surface.config);
        self.check()
    }

    fn present(
        &mut self,
        surface: &mut WgpuSurface,
        canvas: TexId,
        damage: &[[u32; 4]],
    ) -> Result<Presented, GpuError> {
        self.check()?;
        let frame = match surface.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(Presented::Skipped);
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.surface.configure(&self.device, &surface.config);
                return Ok(Presented::Stale);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                self.check()?;
                return Err(GpuError::new("the surface could not be acquired"));
            }
        };
        let size = self.texture(canvas)?.desc;
        let mut params = [0_u8; UNIFORM_SIZE as usize];
        let (width, height) = (size.width as f32, size.height as f32);
        // `Effect`: bounds, source and second rects, mode COPY.
        for (i, v) in [0.0, 0.0, width, height, 0.0, 0.0, width, height]
            .into_iter()
            .enumerate()
        {
            params[i * 4..i * 4 + 4].copy_from_slice(&f32::to_le_bytes(v));
        }
        let mut globals = [0_u8; 16];
        globals[..4].copy_from_slice(&(surface.config.width as f32).to_le_bytes());
        globals[4..8].copy_from_slice(&(surface.config.height as f32).to_le_bytes());
        self.queue.write_buffer(&surface.blit, 0, &globals);
        self.queue.write_buffer(&surface.blit, 256, &params);

        let format = surface.config.format;
        self.pipeline(Pipeline::Builtin(Builtin::Effects), Blend::Replace, format);
        let entry = |binding, offset, size| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &surface.blit,
                offset,
                size: std::num::NonZeroU64::new(size),
            }),
        };
        let mut entries = vec![entry(0, 0, 16)];
        entries.extend((1..=5).map(|binding| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(
                self.view((binding == 4).then_some(canvas)),
            ),
        }));
        entries.push(entry(6, 256, u64::from(UNIFORM_SIZE)));
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.builtin_layout,
            entries: &entries,
        });
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let key = (Pipeline::Builtin(Builtin::Effects), Blend::Replace, format);
            if let Some(pipeline) = self.pipelines.get(&key) {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[0, 0]);
                pass.draw(0..4, 0..1);
            }
        }
        self.queue.submit([encoder.finish()]);
        let rects: Vec<wgpu::Rect<u32>> = damage
            .iter()
            .map(|&[x, y, w, h]| wgpu::Rect { x, y, w, h })
            .collect();
        self.queue.present_with_damage(frame, &rects);
        self.check()?;
        Ok(Presented::Shown)
    }

    fn finish(&mut self) -> Result<(), GpuError> {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::lost(e.to_string()))?;
        self.check()
    }

    fn trim(&mut self) {
        self.bind_groups.clear();
        // wgpu frees destroyed resources while it submits or is polled, and an
        // idle app does neither. An error here shows up on the next frame.
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    fn lost(&self) -> Option<String> {
        self.lost.lock().ok().and_then(|l| l.clone())
    }
}

impl WgpuDevice {
    fn configure_surface(
        &mut self,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<WgpuSurface, GpuError> {
        let config = self.surface_config(&surface, width, height)?;
        surface.configure(&self.device, &config);
        self.check()?;
        let blit = buffer(
            &self.device,
            256 + u64::from(UNIFORM_SIZE),
            wgpu::BufferUsages::UNIFORM,
        );
        Ok(WgpuSurface {
            surface,
            config,
            blit,
        })
    }
}

fn bind_key(draw: &super::Draw) -> BindKey {
    BindKey {
        textures: draw.textures,
        app: draw.app.map_or(0, |b| b.len.next_multiple_of(16).max(16)),
    }
}
