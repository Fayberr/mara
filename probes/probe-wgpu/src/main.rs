#[cfg(all(feature = "dx12", feature = "vulkan"))]
compile_error!("enable at most one backend feature on probe-wgpu: dx12 or vulkan");

#[cfg(not(any(feature = "dx12", feature = "vulkan")))]
compile_error!("enable exactly one backend feature on probe-wgpu: dx12 or vulkan");

use probe_common::metrics;
use probe_common::scene::{self, HEIGHT, WIDTH};
use probe_common::{ProbeArgs, build_report, elapsed_ms};
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

const BLUR_LEVELS: usize = 4;

fn backend_name() -> &'static str {
    #[cfg(feature = "dx12")]
    {
        "probe-wgpu-dx12"
    }
    #[cfg(feature = "vulkan")]
    {
        "probe-wgpu-vulkan"
    }
}

fn backend_flag() -> wgpu::Backends {
    #[cfg(feature = "dx12")]
    {
        wgpu::Backends::DX12
    }
    #[cfg(feature = "vulkan")]
    {
        wgpu::Backends::VULKAN
    }
}

struct ThreadWaker(std::thread::Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(val) => return val,
            Poll::Pending => std::thread::park(),
        }
    }
}

fn pack_scene_uniforms(width: u32, height: u32, phase: f32) -> Vec<u8> {
    // Matches WGSL Params layout (std140/uniform alignment):
    // vec2 resolution, f32 phase, f32 pad, 3*vec4 blobs, 3*vec4 colors,
    // 40*vec4 card_rects, 40*vec4 card_colors = (1 + 3 + 3 + 40 + 40) * 16 = 1392 bytes.
    let mut bytes = Vec::with_capacity(1392);
    let push_f32 = |b: &mut Vec<u8>, v: f32| b.extend_from_slice(&v.to_le_bytes());

    push_f32(&mut bytes, width as f32);
    push_f32(&mut bytes, height as f32);
    push_f32(&mut bytes, phase);
    push_f32(&mut bytes, 0.0);

    let blobs = scene::blobs(phase);
    for blob in &blobs {
        push_f32(&mut bytes, blob.cx);
        push_f32(&mut bytes, blob.cy);
        push_f32(&mut bytes, blob.radius);
        push_f32(&mut bytes, 0.0);
    }
    for blob in &blobs {
        for c in blob.color {
            push_f32(&mut bytes, c);
        }
    }
    let cards = scene::cards(phase);
    for card in &cards {
        push_f32(&mut bytes, card.x);
        push_f32(&mut bytes, card.y);
        push_f32(&mut bytes, card.w);
        push_f32(&mut bytes, card.h);
    }
    for card in &cards {
        for c in card.color {
            push_f32(&mut bytes, c);
        }
    }
    bytes
}

fn pack_blur_uniforms(src_w: u32, src_h: u32, offset: f32) -> [u8; 16] {
    let mut out = [0_u8; 16];
    let tx = 1.0 / src_w.max(1) as f32;
    let ty = 1.0 / src_h.max(1) as f32;
    out[0..4].copy_from_slice(&tx.to_le_bytes());
    out[4..8].copy_from_slice(&ty.to_le_bytes());
    out[8..12].copy_from_slice(&offset.to_le_bytes());
    out[12..16].copy_from_slice(&0.0_f32.to_le_bytes());
    out
}

struct BlurPassStep {
    target_view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    is_upsample: bool,
}

struct Pipelines {
    scene: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
}

struct PipelineSetup {
    scene_bgl: wgpu::BindGroupLayout,
    blur_bgl: wgpu::BindGroupLayout,
    composite_bgl: wgpu::BindGroupLayout,
    work_format: wgpu::TextureFormat,
    surface_format: wgpu::TextureFormat,
}

struct GpuState {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    adapter_name: String,
    is_software: bool,
    scene_uniform_buf: wgpu::Buffer,
    scene_tex_view: wgpu::TextureView,
    scene_bind_group: wgpu::BindGroup,
    blur_steps: Vec<BlurPassStep>,
    composite_bind_group: wgpu::BindGroup,
    setup: Option<PipelineSetup>,
    pipelines: Option<Pipelines>,
}

fn minimal_limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
    let supported = adapter.limits();
    let base = wgpu::Limits::downlevel_defaults();
    wgpu::Limits {
        max_texture_dimension_1d: base.max_texture_dimension_1d.min(supported.max_texture_dimension_1d),
        max_texture_dimension_2d: 4096.min(supported.max_texture_dimension_2d),
        max_texture_dimension_3d: 1,
        max_texture_array_layers: 1,
        max_bind_groups: 4.min(supported.max_bind_groups),
        max_bindings_per_bind_group: 4.min(supported.max_bindings_per_bind_group),
        max_dynamic_uniform_buffers_per_pipeline_layout: 0,
        max_dynamic_storage_buffers_per_pipeline_layout: 0,
        max_sampled_textures_per_shader_stage: 2.min(supported.max_sampled_textures_per_shader_stage),
        max_samplers_per_shader_stage: 2.min(supported.max_samplers_per_shader_stage),
        max_storage_buffers_per_shader_stage: 0,
        max_storage_textures_per_shader_stage: 0,
        max_uniform_buffers_per_shader_stage: 2.min(supported.max_uniform_buffers_per_shader_stage),
        max_uniform_buffer_binding_size: 4096.min(supported.max_uniform_buffer_binding_size),
        max_storage_buffer_binding_size: 0,
        max_vertex_buffers: 0,
        max_buffer_size: (4 * 1024 * 1024).min(supported.max_buffer_size),
        max_vertex_attributes: 0,
        max_vertex_buffer_array_stride: 0,
        max_color_attachments: 1,
        // DX12 sizes its shader-visible CBV/SRV/UAV descriptor heap directly from this limit
        // (1,000,000 by default). Lowering it avoids committing tens of MB up front.
        max_non_sampler_bindings: 256.min(supported.max_non_sampler_bindings),
        ..base.using_resolution(supported)
    }
}

impl GpuState {
    fn new(window: Arc<Window>, memory_hint: &str, latency: u32) -> Result<Self, String> {
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: backend_flag(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance
            .create_surface(window)
            .map_err(|e| format!("create_surface failed: {e}"))?;

        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::default(),
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("request_adapter failed: {e}"))?;

        let info = adapter.get_info();
        let adapter_name = format!("{} ({:?}/{:?})", info.name, info.device_type, info.backend);
        let lower_name = info.name.to_ascii_lowercase();
        let is_software = info.device_type == wgpu::DeviceType::Cpu
            || lower_name.contains("llvmpipe")
            || lower_name.contains("lavapipe");

        let memory_hints = match memory_hint {
            "performance" => wgpu::MemoryHints::Performance,
            _ => wgpu::MemoryHints::MemoryUsage,
        };
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("probe-wgpu"),
            required_limits: minimal_limits(&adapter),
            memory_hints,
            ..Default::default()
        }))
        .map_err(|e| format!("request_device failed: {e}"))?;

        let caps = surface.get_capabilities(&adapter);
        let surface_format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .or_else(|| caps.formats.first().copied())
            .ok_or("surface reported no formats")?;

        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::AutoNoVsync) {
            wgpu::PresentMode::AutoNoVsync
        } else if caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else {
            wgpu::PresentMode::Fifo
        };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            color_space: wgpu::SurfaceColorSpace::default(),
            width,
            height,
            present_mode,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Opaque),
            view_formats: vec![],
            desired_maximum_frame_latency: latency,
        };
        surface.configure(&device, &config);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("blur-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let scene_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene-uniform"),
            size: 1392,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let blur_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blur-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("composite-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let work_format = wgpu::TextureFormat::Rgba8Unorm;

        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene-bg"),
            layout: &scene_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene_uniform_buf.as_entire_binding(),
            }],
        });

        let make_tex = |label: &str, w: u32, h: u32| {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w.max(1),
                    height: h.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                texture_binding_view_dimension: None,
                format: work_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            tex.create_view(&wgpu::TextureViewDescriptor::default())
        };

        let scene_tex_view = make_tex("scene-tex", width, height);
        let mut down_views = Vec::with_capacity(BLUR_LEVELS);
        let mut sizes = vec![(width, height)];
        let (mut cw, mut ch) = (width, height);
        for level in 0..BLUR_LEVELS {
            cw = (cw / 2).max(1);
            ch = (ch / 2).max(1);
            sizes.push((cw, ch));
            down_views.push(make_tex(&format!("down-{level}"), cw, ch));
        }

        let mut up_views = Vec::with_capacity(BLUR_LEVELS);
        for level in 0..BLUR_LEVELS {
            let (uw, uh) = sizes[BLUR_LEVELS - 1 - level];
            up_views.push(make_tex(&format!("up-{level}"), uw, uh));
        }

        let make_blur_step = |src_view: &wgpu::TextureView,
                              target_view: wgpu::TextureView,
                              src_size: (u32, u32),
                              offset: f32,
                              is_upsample: bool| {
            let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("blur-uniform"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let data = pack_blur_uniforms(src_size.0, src_size.1, offset);
            queue.write_buffer(&ubuf, 0, &data);
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blur-bg"),
                layout: &blur_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(src_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: ubuf.as_entire_binding(),
                    },
                ],
            });
            BlurPassStep {
                target_view,
                bind_group: bg,
                is_upsample,
            }
        };

        let mut blur_steps = Vec::with_capacity(BLUR_LEVELS * 2);
        for i in 0..BLUR_LEVELS {
            let src_view = if i == 0 {
                &scene_tex_view
            } else {
                &down_views[i - 1]
            };
            blur_steps.push(make_blur_step(
                src_view,
                down_views[i].clone(),
                sizes[i],
                2.0,
                false,
            ));
        }
        for i in 0..BLUR_LEVELS {
            let src_view = if i == 0 {
                &down_views[BLUR_LEVELS - 1]
            } else {
                &up_views[i - 1]
            };
            let src_size = sizes[BLUR_LEVELS - i];
            blur_steps.push(make_blur_step(
                src_view,
                up_views[i].clone(),
                src_size,
                1.5,
                true,
            ));
        }

        let final_blur_view = up_views.last().ok_or("missing final blur texture view")?;
        let composite_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("composite-bg"),
            layout: &composite_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(final_blur_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        Ok(Self {
            surface,
            device,
            queue,
            config,
            adapter_name,
            is_software,
            scene_uniform_buf,
            scene_tex_view,
            scene_bind_group,
            blur_steps,
            composite_bind_group,
            setup: Some(PipelineSetup {
                scene_bgl,
                blur_bgl,
                composite_bgl,
                work_format,
                surface_format,
            }),
            pipelines: None,
        })
    }

    fn ensure_pipelines(&mut self) {
        if self.pipelines.is_some() {
            return;
        }
        let Some(setup) = self.setup.take() else {
            return;
        };
        // Compile shader lazily and drop both the shader module and bind group layouts
        // immediately after pipeline creation.
        let shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("probe-wgpu-shader"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
            });
        let scene = make_pipeline(
            &self.device,
            "scene-pipeline",
            &[Some(&setup.scene_bgl)],
            &shader,
            "fs_scene",
            setup.work_format,
        );
        let down = make_pipeline(
            &self.device,
            "down-pipeline",
            &[Some(&setup.blur_bgl)],
            &shader,
            "fs_downsample",
            setup.work_format,
        );
        let up = make_pipeline(
            &self.device,
            "up-pipeline",
            &[Some(&setup.blur_bgl)],
            &shader,
            "fs_upsample",
            setup.work_format,
        );
        let composite = make_pipeline(
            &self.device,
            "composite-pipeline",
            &[Some(&setup.composite_bgl)],
            &shader,
            "fs_composite",
            setup.surface_format,
        );
        self.pipelines = Some(Pipelines {
            scene,
            down,
            up,
            composite,
        });
    }

    fn render(&mut self, phase: f32) -> Result<(), String> {
        self.ensure_pipelines();
        let Some(pipelines) = &self.pipelines else {
            return Err("pipelines missing".to_string());
        };
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            other => return Err(format!("acquire surface texture failed: {other:?}")),
        };
        let surface_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let uniform_bytes = pack_scene_uniforms(self.config.width, self.config.height, phase);
        self.queue
            .write_buffer(&self.scene_uniform_buf, 0, &uniform_bytes);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("probe-wgpu-encoder"),
            });

        // 1. Render gradient + 3 blobs into full-res scene texture.
        run_pass(
            &mut encoder,
            "scene-pass",
            &self.scene_tex_view,
            &pipelines.scene,
            &self.scene_bind_group,
        );

        // 2. Full-window downsample/upsample Dual-Kawase blur chain.
        for step in &self.blur_steps {
            let pipe = if step.is_upsample {
                &pipelines.up
            } else {
                &pipelines.down
            };
            run_pass(
                &mut encoder,
                "blur-pass",
                &step.target_view,
                pipe,
                &step.bind_group,
            );
        }

        // 3. Composite blurred background with 40 rounded cards onto swapchain.
        run_pass(
            &mut encoder,
            "composite-pass",
            &surface_view,
            &pipelines.composite,
            &self.composite_bind_group,
        );

        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        Ok(())
    }
}

fn make_pipeline(
    device: &wgpu::Device,
    label: &str,
    layouts: &[Option<&wgpu::BindGroupLayout>],
    shader: &wgpu::ShaderModule,
    fs_entry: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_fullscreen"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fs_entry),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn run_pass(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::DontCare(unsafe {
                    // SAFETY: fullscreen triangle overwrites every pixel of the render target.
                    wgpu::LoadOpDontCare::enabled()
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.draw(0..3, 0..1);
}

struct App {
    start: Instant,
    args: ProbeArgs,
    window: Option<Arc<Window>>,
    gpu: Option<GpuState>,
    frame_idx: u32,
    first_pixel_ms: Option<f64>,
    frame_samples_ms: Vec<f64>,
    idle_deadline: Option<Instant>,
    idle_cpu_start: f64,
    reported: bool,
}

impl App {
    fn new(start: Instant, args: ProbeArgs) -> Self {
        let cap = if args.no_anim {
            0
        } else {
            args.frames as usize
        };
        Self {
            start,
            args,
            window: None,
            gpu: None,
            frame_idx: 0,
            first_pixel_ms: None,
            frame_samples_ms: Vec::with_capacity(cap),
            idle_deadline: None,
            idle_cpu_start: 0.0,
            reported: false,
        }
    }

    fn finish(&mut self, event_loop: &ActiveEventLoop) {
        if self.reported {
            return;
        }
        self.reported = true;
        let idle_cpu_ms = (metrics::process_cpu_ms() - self.idle_cpu_start).max(0.0);
        let (adapter, note) = match &self.gpu {
            Some(g) => (
                g.adapter_name.clone(),
                if g.is_software && cfg!(feature = "vulkan") {
                    "software_vulkan_lavapipe_not_representative"
                } else {
                    ""
                },
            ),
            None => ("unknown".to_string(), ""),
        };
        let report = build_report(
            backend_name(),
            &adapter,
            &self.args,
            self.first_pixel_ms.unwrap_or(0.0),
            &self.frame_samples_ms,
            idle_cpu_ms,
            note,
        );
        println!("{}", report.to_json_line());
        event_loop.exit();
    }

    fn start_idle(&mut self, event_loop: &ActiveEventLoop) {
        if self.idle_deadline.is_some() {
            return;
        }
        self.idle_cpu_start = metrics::process_cpu_ms();
        let deadline = Instant::now() + self.args.idle_duration();
        self.idle_deadline = Some(deadline);
        event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
        if self.args.idle_secs == 0 {
            self.finish(event_loop);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(backend_name())
            .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
            .with_resizable(false)
            .with_active(false);
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("failed to create window: {e}");
                event_loop.exit();
                return;
            }
        };
        match GpuState::new(window.clone(), &self.args.memory_hint, self.args.latency) {
            Ok(gpu) => {
                window.request_redraw();
                self.gpu = Some(gpu);
                self.window = Some(window);
            }
            Err(e) => {
                eprintln!("failed to initialize wgpu: {e}");
                std::process::exit(1);
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => self.finish(event_loop),
            WindowEvent::RedrawRequested => {
                let Some(gpu) = &mut self.gpu else {
                    return;
                };
                let t0 = Instant::now();
                let phase = scene::frame_phase(self.frame_idx, self.args.no_anim);
                if let Err(e) = gpu.render(phase) {
                    eprintln!("render error: {e}");
                    std::process::exit(1);
                }
                let dt_ms = elapsed_ms(t0);

                if self.first_pixel_ms.is_none() {
                    self.first_pixel_ms = Some(elapsed_ms(self.start));
                    if self.args.no_anim {
                        self.start_idle(event_loop);
                        return;
                    }
                } else if !self.args.no_anim {
                    self.frame_samples_ms.push(dt_ms);
                }

                self.frame_idx = self.frame_idx.saturating_add(1);
                if self.frame_idx <= self.args.frames {
                    if let Some(win) = &self.window {
                        win.request_redraw();
                    }
                } else {
                    self.start_idle(event_loop);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(deadline) = self.idle_deadline {
            if Instant::now() >= deadline {
                self.finish(event_loop);
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
        }
    }
}

fn main() {
    let start = Instant::now();
    let args = match ProbeArgs::parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("argument error: {e}");
            std::process::exit(2);
        }
    };
    let event_loop = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("failed to create event loop: {e}");
            std::process::exit(1);
        }
    };
    let mut app = App::new(start, args);
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("event loop error: {e}");
        std::process::exit(1);
    }
}
