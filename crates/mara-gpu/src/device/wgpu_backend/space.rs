//! 3D pictures on wgpu.

use std::collections::HashMap;
use std::num::NonZeroU64;

use mara_scene::SpaceShader;

use super::{Texture, WgpuDevice, blend_state, block_on, buffer};
use crate::device::space::{
    Attachment, BufId, BufKind, Cover, SAMPLES, SpaceDevice, SpacePass, attributes,
};
use crate::device::{Blend, Format, GpuError, ShaderId, TexDesc, TexId};

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// Nothing here exists before the first 3D picture.
#[derive(Default)]
pub(super) struct Spaces {
    buffers: Vec<Option<wgpu::Buffer>>,
    free: Vec<u32>,
    shaders: Vec<Shader>,
    common: Option<Common>,
}

struct Shader {
    module: wgpu::ShaderModule,
    pipelines: HashMap<Cover, wgpu::RenderPipeline>,
}

struct Common {
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    repeat: wgpu::Sampler,
    compare: wgpu::Sampler,
    white: wgpu::TextureView,
    /// Stands in for the depth map.
    near: wgpu::TextureView,
}

fn common(device: &wgpu::Device, queue: &wgpu::Queue) -> Common {
    let fragment = wgpu::ShaderStages::FRAGMENT;
    let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    };
    let texture = |sample_type| wgpu::BindingType::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let uniform = wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let mut entries = vec![entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, uniform)];
    let color = texture(wgpu::TextureSampleType::Float { filterable: true });
    entries.extend((1..=3).map(|binding| entry(binding, fragment, color)));
    entries.push(entry(4, fragment, texture(wgpu::TextureSampleType::Depth)));
    for (binding, kind) in [
        (5, wgpu::SamplerBindingType::Filtering),
        (6, wgpu::SamplerBindingType::Comparison),
    ] {
        entries.push(entry(binding, fragment, wgpu::BindingType::Sampler(kind)));
    }
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("mara 3d"),
        entries: &entries,
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pixel = |format, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | usage,
            view_formats: &[],
        })
    };
    let white = pixel(
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::TextureUsages::COPY_DST,
    );
    queue.write_texture(
        white.as_image_copy(),
        &[255; 4],
        wgpu::TexelCopyBufferLayout::default(),
        wgpu::Extent3d::default(),
    );
    // wgpu fills what was never written with zeros.
    let near = pixel(DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT);
    let linear = wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    };
    Common {
        repeat: device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..linear
        }),
        compare: device.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..linear
        }),
        white: white.create_view(&wgpu::TextureViewDescriptor::default()),
        near: near.create_view(&wgpu::TextureViewDescriptor::default()),
        layout,
        pipeline_layout,
    }
}

impl WgpuDevice {
    fn space_pipeline(
        &self,
        common: &Common,
        module: &wgpu::ShaderModule,
        shader: &SpaceShader,
        cover: Cover,
    ) -> wgpu::RenderPipeline {
        let collect = |parts: &[u8], first| -> Vec<wgpu::VertexAttribute> {
            attributes(parts, first)
                .map(|(shader_location, before, numbers)| wgpu::VertexAttribute {
                    format: match numbers {
                        1 => wgpu::VertexFormat::Float32,
                        2 => wgpu::VertexFormat::Float32x2,
                        3 => wgpu::VertexFormat::Float32x3,
                        _ => wgpu::VertexFormat::Float32x4,
                    },
                    offset: u64::from(before) * 4,
                    shader_location,
                })
                .collect()
        };
        let vertex = collect(shader.vertex, 0);
        let instance = collect(shader.instance, shader.vertex.len() as u32);
        let strides = shader.strides();
        let layout = |stride: usize, step_mode, attributes| {
            Some(wgpu::VertexBufferLayout {
                array_stride: stride as u64 * 4,
                step_mode,
                attributes,
            })
        };
        let depth_only = cover == Cover::Depth;
        let two_sided = matches!(
            cover,
            Cover::Depth | Cover::Solid { two_sided: true } | Cover::Glass { two_sided: true }
        );
        let glass = matches!(cover, Cover::Glass { .. });
        let targets = [Some(wgpu::ColorTargetState {
            format: COLOR,
            blend: glass.then(|| blend_state(Blend::Over)),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("mara 3d"),
                layout: Some(&common.pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(if depth_only { "vs_depth" } else { "vs_main" }),
                    compilation_options: Default::default(),
                    buffers: &[
                        layout(strides.0, wgpu::VertexStepMode::Vertex, &vertex),
                        layout(strides.1, wgpu::VertexStepMode::Instance, &instance),
                    ],
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: (!two_sided).then_some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(!glass),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState {
                        constant: 0,
                        slope_scale: if depth_only { 2.0 } else { 0.0 },
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState {
                    count: if depth_only { 1 } else { SAMPLES },
                    ..Default::default()
                },
                fragment: (!depth_only).then_some(wgpu::FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    fn space_buffer(&self, id: BufId) -> Result<&wgpu::Buffer, GpuError> {
        self.spaces
            .buffers
            .get(id.0 as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| GpuError::new("unknown buffer"))
    }

    pub(super) fn space_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pass: &SpacePass,
    ) -> Result<(), GpuError> {
        let Some(common) = &self.spaces.common else {
            return Ok(());
        };
        let map = match pass.map {
            Some(map) => &self.texture(map)?.view,
            None => &common.near,
        };
        let globals = self.space_buffer(pass.globals)?;
        let mut groups: HashMap<[Option<TexId>; 3], wgpu::BindGroup> = HashMap::new();
        for call in &pass.calls {
            groups.entry(call.images).or_insert_with(|| {
                let view = |binding: usize| {
                    let id = call.images[binding - 1];
                    let texture = id.and_then(|id| self.texture(id).ok());
                    texture.map_or(&common.white, |t| &t.view)
                };
                let whole = wgpu::BufferBinding {
                    buffer: globals,
                    offset: 0,
                    size: NonZeroU64::new(globals.size()),
                };
                let resources = [
                    wgpu::BindingResource::Buffer(whole),
                    wgpu::BindingResource::TextureView(view(1)),
                    wgpu::BindingResource::TextureView(view(2)),
                    wgpu::BindingResource::TextureView(view(3)),
                    wgpu::BindingResource::TextureView(map),
                    wgpu::BindingResource::Sampler(&common.repeat),
                    wgpu::BindingResource::Sampler(&common.compare),
                ];
                let entries: Vec<_> = (0..)
                    .zip(resources)
                    .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
                    .collect();
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &common.layout,
                    entries: &entries,
                })
            });
        }
        let attachment;
        let color = match pass.color {
            Some((samples, finished)) => {
                let [r, g, b, a] = pass.clear.map(f64::from);
                attachment = [Some(wgpu::RenderPassColorAttachment {
                    view: &self.texture(samples)?.view,
                    depth_slice: None,
                    resolve_target: Some(&self.texture(finished)?.view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                        store: wgpu::StoreOp::Discard,
                    },
                })];
                &attachment[..]
            }
            None => &[],
        };
        let mut render = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mara 3d"),
            color_attachments: color,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.texture(pass.depth)?.view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: if pass.color.is_some() {
                        wgpu::StoreOp::Discard
                    } else {
                        wgpu::StoreOp::Store
                    },
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        let (width, height) = pass.size;
        render.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
        render.set_scissor_rect(0, 0, width, height);
        for call in &pass.calls {
            let shader = self.spaces.shaders.get(call.shader.0 as usize);
            let (Some(pipeline), Some(group)) = (
                shader.and_then(|s| s.pipelines.get(&call.cover)),
                groups.get(&call.images),
            ) else {
                continue;
            };
            render.set_pipeline(pipeline);
            render.set_bind_group(0, group, &[]);
            render.set_vertex_buffer(0, self.space_buffer(call.vertices)?.slice(..));
            let instances = self.space_buffer(call.instances)?;
            render.set_vertex_buffer(1, instances.slice(u64::from(call.offset)..));
            let indices = self.space_buffer(call.indices)?;
            render.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            render.draw_indexed(0..call.index_count, 0, 0..call.count);
        }
        Ok(())
    }
}

impl SpaceDevice for WgpuDevice {
    fn create_buffer(&mut self, kind: BufKind, bytes: u32) -> Result<BufId, GpuError> {
        let limits = self.device.limits();
        let (usage, max) = match kind {
            BufKind::Vertex => (wgpu::BufferUsages::VERTEX, limits.max_buffer_size),
            BufKind::Index => (wgpu::BufferUsages::INDEX, limits.max_buffer_size),
            BufKind::Uniform => {
                let max = limits.max_uniform_buffer_binding_size;
                (wgpu::BufferUsages::UNIFORM, max)
            }
        };
        if u64::from(bytes) > max {
            return Err(GpuError::new(format!(
                "a buffer of {bytes} bytes is over {max}"
            )));
        }
        let made = buffer(&self.device, u64::from(bytes.max(16)), usage);
        let id = self.spaces.free.pop().unwrap_or_else(|| {
            self.spaces.buffers.push(None);
            self.spaces.buffers.len() as u32 - 1
        });
        self.spaces.buffers[id as usize] = Some(made);
        Ok(BufId(id))
    }

    fn write_buffer(&mut self, id: BufId, offset: u32, data: &[u8]) {
        if let Ok(buffer) = self.space_buffer(id) {
            self.queue.write_buffer(buffer, u64::from(offset), data);
            self.uploaded += data.len() as u64;
        }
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
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: wgpu::TextureFormat::Bgra8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (mip_level, pixels) in (0..).zip(levels) {
            let extent = size.mip_level_size(mip_level, wgpu::TextureDimension::D2);
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    mip_level,
                    ..texture.as_image_copy()
                },
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(extent.width * 4),
                    rows_per_image: None,
                },
                extent,
            );
            self.uploaded += pixels.len() as u64;
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(self.insert(Texture {
            texture,
            view,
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
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if kind == Attachment::Map {
            usage |= wgpu::TextureUsages::TEXTURE_BINDING;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: if kind == Attachment::Map { 1 } else { SAMPLES },
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: if kind == Attachment::Color {
                COLOR
            } else {
                DEPTH
            },
            usage,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(self.insert(Texture {
            texture,
            view,
            desc: TexDesc {
                width,
                height,
                format: Format::Bgra8,
                target: true,
            },
        }))
    }

    fn create_space_shader(&mut self, wgsl: &str) -> Result<ShaderId, String> {
        if self.spaces.common.is_none() {
            self.spaces.common = Some(common(&self.device, &self.queue));
        }
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("mara 3d"),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            });
        if let Some(error) = block_on(scope.pop()) {
            return Err(error.to_string());
        }
        self.spaces.shaders.push(Shader {
            module,
            pipelines: HashMap::new(),
        });
        Ok(ShaderId(self.spaces.shaders.len() as u32 - 1))
    }

    fn prepare(&mut self, id: ShaderId, shader: &SpaceShader, cover: Cover) -> Result<(), String> {
        let (Some(common), Some(made)) =
            (&self.spaces.common, self.spaces.shaders.get(id.0 as usize))
        else {
            return Err("unknown shader".into());
        };
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipeline = self.space_pipeline(common, &made.module, shader, cover);
        if let Some(error) = block_on(scope.pop()) {
            return Err(error.to_string());
        }
        if let Some(made) = self.spaces.shaders.get_mut(id.0 as usize) {
            made.pipelines.insert(cover, pipeline);
        }
        Ok(())
    }
}
