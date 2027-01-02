//! Video pictures: each source keeps one texture per plane, filled again when
//! the picture changes, or a decoder's shared texture is read as it is.

use std::collections::HashMap;

use mara_scene::{
    SharedFormat, SharedHandle, SharedTexture, VideoId, VideoOp, VideoPixels, VideoPlane,
    chroma_size,
};
use mara_types::Affine;

use super::draw::Geometry;
use super::geom::intersect;
use super::layers::push_vec4;
use super::{Context, Renderer};
use crate::device::{Blend, Device, Draw, Format, GpuError, Pipeline, TexDesc, TexId};
use crate::shader::Builtin;

/// Submissions a picture stays cached without being drawn.
const KEEP: u64 = 120;

/// A picture's textures and how they are bound.
type Bound = ([Option<TexId>; 3], Layout);

/// How the planes are bound, as `video.wgsl` numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    Nv12 = 0,
    I420 = 1,
    Bgra = 2,
}

#[derive(Debug)]
struct Entry {
    textures: [Option<TexId>; 3],
    layout: Layout,
    size: (u32, u32),
    revision: u64,
    bytes: u64,
    used: u64,
}

/// Texture id, handle, size and format: anything else is another import.
type ImportKey = (u64, i64, (u32, u32), SharedFormat);

struct Imported {
    textures: [Option<TexId>; 2],
    layout: Layout,
    used: u64,
}

/// Uploaded and imported video textures. An imported texture is kept open by
/// its own reference; the producer's `keep_alive` stays with the frame, so a
/// decoder gets its texture back as soon as Mara lets the frame go.
#[derive(Default)]
pub(crate) struct Videos {
    entries: HashMap<VideoId, Entry>,
    imported: HashMap<ImportKey, Imported>,
    bytes: u64,
}

impl Videos {
    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Frees pictures not drawn for a while. Call after a submission.
    pub(crate) fn end_frame<D: Device>(&mut self, device: &mut D, epoch: u64) {
        let old = |used: u64| used + KEEP < epoch;
        let stale: Vec<VideoId> = self
            .entries
            .iter()
            .filter(|(_, e)| old(e.used))
            .map(|(&id, _)| id)
            .collect();
        for id in stale {
            self.drop_entry(device, id);
        }
        self.imported.retain(|_, imported| {
            let keep = !old(imported.used);
            if !keep {
                imported.textures.iter().flatten().for_each(|&t| {
                    device.destroy_texture(t);
                });
            }
            keep
        });
    }

    fn drop_entry<D: Device>(&mut self, device: &mut D, id: VideoId) {
        if let Some(entry) = self.entries.remove(&id) {
            entry.textures.iter().flatten().for_each(|&t| {
                device.destroy_texture(t);
            });
            self.bytes -= entry.bytes;
        }
    }

    pub(crate) fn clear<D: Device>(&mut self, device: &mut D) {
        let ids: Vec<VideoId> = self.entries.keys().copied().collect();
        for id in ids {
            self.drop_entry(device, id);
        }
        for (_, imported) in self.imported.drain() {
            imported.textures.iter().flatten().for_each(|&t| {
                device.destroy_texture(t);
            });
        }
    }
}

/// The planes of a frame in main memory, with their texture descriptions.
fn planes(op: &VideoOp) -> Option<(Layout, Vec<(&VideoPlane, TexDesc)>)> {
    let (w, h) = op.frame.size();
    let (cw, ch) = chroma_size(w, h);
    let desc = |width, height, format| TexDesc {
        width,
        height,
        format,
        target: false,
    };
    match op.frame.pixels() {
        VideoPixels::Nv12 { y, uv } => Some((
            Layout::Nv12,
            vec![(y, desc(w, h, Format::R8)), (uv, desc(cw, ch, Format::Rg8))],
        )),
        VideoPixels::I420 { y, u, v } => Some((
            Layout::I420,
            vec![
                (y, desc(w, h, Format::R8)),
                (u, desc(cw, ch, Format::R8)),
                (v, desc(cw, ch, Format::R8)),
            ],
        )),
        VideoPixels::Bgra { data } => Some((Layout::Bgra, vec![(data, desc(w, h, Format::Bgra8))])),
        _ => None,
    }
}

fn handle_key(texture: &SharedTexture) -> i64 {
    match &texture.handle {
        SharedHandle::D3d11 { handle } => *handle as i64,
        #[cfg(unix)]
        SharedHandle::DmaBuf { planes, .. } => {
            use std::os::fd::AsRawFd;
            planes.first().map_or(-1, |p| i64::from(p.fd.as_raw_fd()))
        }
    }
}

impl<D: Device> Renderer<D> {
    /// The textures holding `op`'s picture, uploading or importing them.
    fn video_textures(&mut self, op: &VideoOp) -> Result<Option<Bound>, GpuError> {
        if let VideoPixels::Shared(shared) = op.frame.pixels() {
            let imported = self.import_video(shared, op.frame.size());
            #[cfg(windows)]
            if imported.is_none()
                && let Some(frame) = op.frame.cpu_frame()
            {
                let mut copy = op.clone();
                copy.frame = std::sync::Arc::new(frame.clone());
                return self.video_textures(&copy);
            }
            return Ok(imported);
        }
        if op.frame.check_planes().is_err() {
            return Ok(None);
        }
        let Some((layout, planes)) = planes(op) else {
            return Ok(None);
        };
        let size = op.frame.size();
        // A frame no texture can hold is left out, not a failed window.
        let max = self.device.max_texture_size();
        if size.0 > max || size.1 > max {
            self.video_error = Some(format!(
                "video of {}x{} is larger than this GPU's textures ({max})",
                size.0, size.1
            ));
            return Ok(None);
        }
        let current = self.videos.entries.get(&op.id);
        let same = current.is_some_and(|e| e.layout == layout && e.size == size);
        if same && current.is_some_and(|e| e.revision == op.revision) {
            let epoch = self.epoch;
            return Ok(self.videos.entries.get_mut(&op.id).map(|e| {
                e.used = epoch;
                (e.textures, e.layout)
            }));
        }
        // Draws already recorded read the textures as they are now.
        if current.is_some_and(|e| e.used == self.epoch) {
            self.flush()?;
        }
        if !same {
            self.videos.drop_entry(&mut self.device, op.id);
            let mut textures = [None; 3];
            let mut bytes = 0;
            for (slot, (_, desc)) in textures.iter_mut().zip(&planes) {
                match self.device.create_texture(*desc) {
                    Ok(texture) => *slot = Some(texture),
                    Err(error) => {
                        textures.iter().flatten().for_each(|&t| {
                            self.device.destroy_texture(t);
                        });
                        return Err(error);
                    }
                }
                bytes += desc.bytes();
            }
            self.videos.bytes += bytes;
            self.videos.entries.insert(
                op.id,
                Entry {
                    textures,
                    layout,
                    size,
                    revision: op.revision,
                    bytes,
                    used: self.epoch,
                },
            );
        }
        let Some(entry) = self.videos.entries.get_mut(&op.id) else {
            return Ok(None);
        };
        entry.revision = op.revision;
        entry.used = self.epoch;
        for (texture, (plane, desc)) in entry.textures.iter().flatten().zip(&planes) {
            self.device.upload(
                *texture,
                [0, 0, desc.width, desc.height],
                plane.bytes(),
                plane.stride(),
            );
        }
        Ok(Some((entry.textures, entry.layout)))
    }

    /// Opens a decoder's texture, once per texture. A failure is kept for
    /// [`crate::Gpu::video_error`] and the picture left out.
    fn import_video(&mut self, shared: &SharedTexture, size: (u32, u32)) -> Option<Bound> {
        let key = (shared.texture_id, handle_key(shared), size, shared.format);
        if !self.videos.imported.contains_key(&key) {
            match self.device.import_shared(shared, size) {
                Ok(textures) => {
                    let layout = if textures[1].is_some() {
                        Layout::Nv12
                    } else {
                        Layout::Bgra
                    };
                    self.videos.imported.insert(
                        key,
                        Imported {
                            textures,
                            layout,
                            used: self.epoch,
                        },
                    );
                }
                Err(error) => {
                    self.video_error = Some(error);
                    return None;
                }
            }
        }
        let epoch = self.epoch;
        let imported = self.videos.imported.get_mut(&key)?;
        imported.used = epoch;
        let [first, second] = imported.textures;
        if let Some(first) = first
            && !self.enc.frame.shared.iter().any(|(t, _)| *t == first)
        {
            self.enc.frame.shared.push((first, shared.sync));
        }
        Some(([first, second, None], imported.layout))
    }

    pub(super) fn video(&mut self, op: &VideoOp, context: Context) -> Result<(), GpuError> {
        let Some(geometry) = Geometry::new(op.dest, op.transform) else {
            return Ok(());
        };
        let visible = intersect(context.clip, geometry.bounds);
        // As mara-cpu's `byte`.
        let opacity = (op.opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as i32;
        if visible.is_empty() || opacity == 0 {
            return Ok(());
        }
        let (Some(local), Some(crop)) = (op.frame_from_local(), op.coded_crop()) else {
            return Ok(());
        };
        let map = local * geometry.inverse;
        // Worked out as if the picture were at the origin, so that it comes out
        // the same wherever the picture is.
        let mut unmoved = op.clone();
        (unmoved.dest.rect.x, unmoved.dest.rect.y) = (0.0, 0.0);
        let corner = unmoved
            .frame_from_local()
            .map_or(mara_types::Point::ZERO, |m| {
                m.transform_point(mara_types::Point::ZERO)
            });
        // A moved box keeps its analytic spans, as in mara-cpu.
        let shape_geometry = match op.transform.0 {
            [1.0, 0.0, 0.0, 1.0, x, y] => {
                let mut shape = op.dest;
                shape.rect = shape.rect.translate(mara_types::Point::new(x, y));
                match Geometry::new(shape, Affine::IDENTITY) {
                    Some(moved) => moved,
                    None => return Ok(()),
                }
            }
            _ => geometry,
        };
        let Some((textures, layout)) = self.video_textures(op)? else {
            return Ok(());
        };
        let (w, h) = op.frame.size();
        let (cw, ch) = chroma_size(w, h);
        let range = |scale: f32, width: u32, height: u32| {
            let (x0, x1) = VideoOp::texel_range(crop.x, crop.right(), scale, width);
            let (y0, y1) = VideoOp::texel_range(crop.y, crop.bottom(), scale, height);
            [x0, y0, x1, y1]
        };
        let matrix = op.frame.color().fixed();
        let ints = [
            range(1.0, w, h),
            range(0.5, cw, ch),
            [matrix.rv, matrix.gu, matrix.gv, matrix.bu],
            [
                matrix.y_offset,
                matrix.y_scale,
                layout as i32,
                i32::from_le_bytes(context.node.to_le_bytes()),
            ],
            [VideoOp::taps(map) as i32, opacity, 0, 0],
        ];
        let [a, b, c, d, e, f] = shape_geometry.inverse.0;
        let [ma, mb, mc, md, me, mf] = map.0;
        let bounds = super::geom::corners(visible);
        let mut params = Vec::with_capacity(192);
        for v in [
            bounds,
            shape_geometry.rect,
            shape_geometry.radii,
            [a, b, c, d],
            [e, f, shape_geometry.smoothing, 0.0],
            [ma, mb, mc, md],
            [me, mf, corner.x, corner.y],
        ] {
            push_vec4(&mut params, v);
        }
        for v in ints.iter().flatten() {
            params.extend_from_slice(&v.to_le_bytes());
        }
        self.enc.target(context.surface);
        let params = self.enc.frame.block(&params);
        let [luma, chroma, red] = textures;
        self.enc.draw(Draw {
            pipeline: Pipeline::Builtin(Builtin::Video),
            blend: Blend::Over,
            textures: [None, Some(self.atlases.mask.texture), luma, chroma, red],
            params: Some(params),
            app: None,
            instances: 0..1,
            scissor: context.surface.scissor(visible),
        });
        Ok(())
    }
}
