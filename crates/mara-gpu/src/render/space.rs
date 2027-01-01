//! 3D pictures: each one is drawn into a texture of its own when its content changed, and then
//! placed like an image.

mod data;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mara_scene::{Image, ImageId, Op, Space, SpaceDraw, SpaceId, SpaceMesh, SpaceOp, SpaceShader};
use mara_types::{Affine, SharedStr};

use self::data::{Uniform, changes, check, fits, levels};
use super::draw::{Geometry, KIND_IMAGE, NEAREST, byte};
use super::geom::intersect;
use super::{Context, Renderer, records};
use crate::device::space::{Attachment, BufId, BufKind, Call, Cover, SAMPLES, SpacePass, bytes};
use crate::device::{Device, Format, GpuError, Pass, ShaderId, TexDesc, TexId};

/// Submissions the large shared targets stay without being drawn into.
const KEEP: u64 = 30;

type ImageKey = (ImageId, u64, (u32, u32));

#[derive(Debug)]
struct Picture {
    canvas: TexId,
    id: SpaceId,
    drawn: Option<(u64, (u32, u32))>,
    texture: TexId,
    /// Of the texture, at least that of the picture.
    size: (u32, u32),
    globals: Uniform,
    map_globals: Uniform,
    instances: Option<(BufId, u32)>,
    /// What the instance buffer holds.
    kept: Arc<[f32]>,
    meshes: Vec<u64>,
    images: Vec<ImageKey>,
    /// The submission that last showed it.
    used: u64,
}

#[derive(Debug)]
struct Mesh {
    vertices: BufId,
    indices: BufId,
    bytes: u64,
}

#[derive(Debug)]
struct Shader {
    id: ShaderId,
    /// Bytes of its shared numbers.
    globals: u32,
    ready: HashSet<Cover>,
}

/// The targets all pictures of one size are drawn in, one after the other.
#[derive(Debug)]
struct Targets {
    size: (u32, u32),
    color: TexId,
    depth: TexId,
    used: u64,
}

#[derive(Debug)]
struct Map {
    size: u32,
    texture: TexId,
    used: u64,
}

/// Everything kept for 3D pictures. Empty until the first one is drawn.
#[derive(Debug, Default)]
pub(crate) struct Spaces {
    pictures: Vec<Picture>,
    meshes: HashMap<u64, Mesh>,
    images: HashMap<ImageKey, (TexId, u64)>,
    shaders: HashMap<Arc<SpaceShader>, Result<Shader, SharedStr>>,
    /// One for each size in use.
    targets: Vec<Targets>,
    maps: Vec<Map>,
    canvas: Option<TexId>,
    /// A picture was drawn, so meshes and textures of its last content may be left over.
    redrawn: bool,
    /// Why the last render left a picture out.
    pub(crate) error: Option<String>,
}

/// Why a picture is not drawn: this frame fails, or only this picture does.
enum Failure {
    Frame(GpuError),
    Picture(String),
}

/// A working device that refuses a buffer or a texture costs this picture, not the whole window.
impl From<GpuError> for Failure {
    fn from(error: GpuError) -> Self {
        if error.is_device_lost() {
            Self::Frame(error)
        } else {
            Self::Picture(error.to_string())
        }
    }
}

impl From<String> for Failure {
    fn from(error: String) -> Self {
        Self::Picture(error)
    }
}

fn area((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height)
}

impl Spaces {
    pub(crate) fn bytes(&self) -> u64 {
        let pictures: u64 = self
            .pictures
            .iter()
            .map(|p| area(p.size) * 4 + p.instances.map_or(0, |(_, size)| u64::from(size)))
            .sum();
        let samples = u64::from(SAMPLES) * 8;
        pictures
            + self.meshes.values().map(|m| m.bytes).sum::<u64>()
            + self.images.values().map(|i| i.1).sum::<u64>()
            + self
                .targets
                .iter()
                .map(|t| area(t.size) * samples)
                .sum::<u64>()
            + self
                .maps
                .iter()
                .map(|m| area((m.size, m.size)) * 4)
                .sum::<u64>()
    }

    pub(crate) fn begin(&mut self, canvas: Option<TexId>) {
        self.canvas = canvas;
        self.error = None;
    }

    /// A canvas got another texture, as it does when a window is resized.
    pub(crate) fn renamed(&mut self, old: Option<TexId>, new: TexId) {
        for picture in &mut self.pictures {
            if Some(picture.canvas) == old {
                picture.canvas = new;
            }
        }
    }

    /// Frees the pictures of `canvas` other than `shown`, and what no other picture uses.
    pub(crate) fn release<D: Device>(&mut self, device: &mut D, canvas: TexId, shown: &[SpaceId]) {
        let before = self.pictures.len();
        self.pictures.retain_mut(|picture| {
            let keep = picture.canvas != canvas || shown.contains(&picture.id);
            if !keep {
                picture.destroy(device);
            }
            keep
        });
        if self.pictures.len() != before {
            self.sweep(device);
        }
    }

    /// Frees meshes and textures no picture uses.
    fn sweep<D: Device>(&mut self, device: &mut D) {
        let pictures = &self.pictures;
        self.meshes.retain(|id, mesh| {
            let keep = pictures.iter().any(|p| p.meshes.contains(id));
            if !keep {
                device.destroy_buffer(mesh.vertices);
                device.destroy_buffer(mesh.indices);
            }
            keep
        });
        self.images.retain(|key, (texture, _)| {
            let keep = pictures.iter().any(|p| p.images.contains(key));
            if !keep {
                device.destroy_texture(*texture);
            }
            keep
        });
    }

    /// Call after a submission.
    pub(crate) fn end_frame<D: Device>(
        &mut self,
        device: &mut D,
        ops: &[Op],
        canvas: TexId,
        epoch: u64,
    ) {
        if self.pictures.is_empty() && self.targets.is_empty() && self.maps.is_empty() {
            return;
        }
        let shown: Vec<SpaceId> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Space(op) => Some(op.space.id),
                _ => None,
            })
            .collect();
        self.release(device, canvas, &shown);
        if std::mem::take(&mut self.redrawn) {
            self.sweep(device);
        }
        self.drop_targets(device, |used| used + KEEP < epoch);
    }

    /// Frees the large shared targets whose last use is `old`.
    fn drop_targets<D: Device>(&mut self, device: &mut D, old: impl Fn(u64) -> bool) {
        self.targets.retain(|targets| {
            if old(targets.used) {
                device.destroy_texture(targets.color);
                device.destroy_texture(targets.depth);
            }
            !old(targets.used)
        });
        self.maps.retain(|map| {
            if old(map.used) {
                device.destroy_texture(map.texture);
            }
            !old(map.used)
        });
    }

    /// The frame that drew pictures did not reach the device.
    pub(crate) fn undrawn(&mut self) {
        for picture in &mut self.pictures {
            picture.drawn = None;
        }
    }

    /// The color and depth targets for pictures in a texture of `size`.
    fn targets<D: Device>(
        &mut self,
        device: &mut D,
        size: (u32, u32),
        epoch: u64,
    ) -> Result<(TexId, TexId), GpuError> {
        if let Some(known) = self.targets.iter_mut().find(|t| t.size == size) {
            known.used = epoch;
            return Ok((known.color, known.depth));
        }
        let color = device.create_attachment(size, Attachment::Color)?;
        let depth = match device.create_attachment(size, Attachment::Depth) {
            Ok(depth) => depth,
            Err(error) => {
                device.destroy_texture(color);
                return Err(error);
            }
        };
        self.targets.push(Targets {
            size,
            color,
            depth,
            used: epoch,
        });
        Ok((color, depth))
    }

    fn map<D: Device>(&mut self, device: &mut D, size: u32, epoch: u64) -> Result<TexId, GpuError> {
        if let Some(known) = self.maps.iter_mut().find(|m| m.size == size) {
            known.used = epoch;
            return Ok(known.texture);
        }
        let texture = device.create_attachment((size, size), Attachment::Map)?;
        self.maps.push(Map {
            size,
            texture,
            used: epoch,
        });
        Ok(texture)
    }

    pub(crate) fn clear<D: Device>(&mut self, device: &mut D) {
        for mut picture in self.pictures.drain(..) {
            picture.destroy(device);
        }
        self.sweep(device);
        self.drop_targets(device, |_| true);
    }

    fn mesh<D: Device>(&mut self, device: &mut D, mesh: &SpaceMesh) -> Result<(), GpuError> {
        if self.meshes.contains_key(&mesh.id()) {
            return Ok(());
        }
        let vertex_bytes = bytes(mesh.vertices());
        let index_bytes = bytes(mesh.indices());
        let vertices = device.create_buffer(BufKind::Vertex, vertex_bytes.len() as u32)?;
        let indices = match device.create_buffer(BufKind::Index, index_bytes.len() as u32) {
            Ok(indices) => indices,
            Err(error) => {
                device.destroy_buffer(vertices);
                return Err(error);
            }
        };
        device.write_buffer(vertices, 0, vertex_bytes);
        device.write_buffer(indices, 0, index_bytes);
        self.meshes.insert(
            mesh.id(),
            Mesh {
                vertices,
                indices,
                bytes: (vertex_bytes.len() + index_bytes.len()) as u64,
            },
        );
        Ok(())
    }

    fn image<D: Device>(&mut self, device: &mut D, image: &Image) -> Result<ImageKey, Failure> {
        let key = (image.id, image.revision, image.size);
        if self.images.contains_key(&key) {
            return Ok(key);
        }
        let max = device.max_texture_size();
        let (width, height) = image.size;
        if width == 0 || height == 0 || image.pixels.len() as u64 != area(image.size) {
            return Err(Failure::Picture(
                "the picture of a material is broken".into(),
            ));
        }
        if width > max || height > max {
            return Err(Failure::Picture(format!(
                "the picture of a material is {width}x{height}, more than the {max} pixels this \
                 graphics card takes"
            )));
        }
        let levels = levels(image);
        let size = levels.iter().map(|l| l.len() as u64).sum();
        let texture = device.create_mipped(image.size, &levels)?;
        self.images.insert(key, (texture, size));
        Ok(key)
    }

    /// The compiled shader, ready to cover as `cover` says.
    fn shader<D: Device>(
        &mut self,
        device: &mut D,
        shader: &Arc<SpaceShader>,
        cover: Cover,
    ) -> Result<(ShaderId, u32), String> {
        let known = self.shaders.entry(Arc::clone(shader)).or_insert_with(|| {
            let made = check(shader).and_then(|globals| {
                Ok(Shader {
                    id: device.create_space_shader(&shader.wgsl)?,
                    globals,
                    ready: HashSet::new(),
                })
            });
            made.map_err(SharedStr::from)
        });
        let made = match known {
            Ok(made) => made,
            Err(error) => return Err(error.to_string()),
        };
        if !made.ready.contains(&cover) {
            if let Err(error) = device.prepare(made.id, shader, cover) {
                *known = Err(SharedStr::from(error.clone()));
                return Err(error);
            }
            made.ready.insert(cover);
        }
        Ok((made.id, made.globals))
    }

    /// Everything `draws` need, and how large their shared numbers are.
    fn calls<D: Device>(
        &mut self,
        device: &mut D,
        draws: &[SpaceDraw],
        depth: bool,
        instances: BufId,
        needs: &mut (Vec<u64>, Vec<ImageKey>),
    ) -> Result<(Vec<Call>, u32), Failure> {
        let mut calls = Vec::with_capacity(draws.len());
        let mut globals = 0;
        for draw in draws {
            if draw.count == 0 || draw.mesh.indices().is_empty() {
                continue;
            }
            let two_sided = draw.two_sided;
            let cover = match draw.see_through {
                _ if depth => Cover::Depth,
                true => Cover::Glass { two_sided },
                false => Cover::Solid { two_sided },
            };
            let (shader, size) = self.shader(device, &draw.shader, cover)?;
            globals = globals.max(size);
            self.mesh(device, &draw.mesh)?;
            if !needs.0.contains(&draw.mesh.id()) {
                needs.0.push(draw.mesh.id());
            }
            let mut images = [None; 3];
            if !depth {
                for (slot, image) in images.iter_mut().zip(&draw.images) {
                    if let Some(image) = image {
                        let key = self.image(device, image)?;
                        *slot = self.images.get(&key).map(|i| i.0);
                        if !needs.1.contains(&key) {
                            needs.1.push(key);
                        }
                    }
                }
            }
            let Some(mesh) = self.meshes.get(&draw.mesh.id()) else {
                continue;
            };
            calls.push(Call {
                shader,
                cover,
                vertices: mesh.vertices,
                indices: mesh.indices,
                index_count: draw.mesh.indices().len() as u32,
                instances,
                offset: draw.first * 4,
                count: draw.count,
                images,
            });
        }
        Ok((calls, globals))
    }
}

impl Picture {
    fn destroy<D: Device>(&mut self, device: &mut D) {
        device.destroy_texture(self.texture);
        self.globals.destroy(device);
        self.map_globals.destroy(device);
        if let Some((buffer, _)) = self.instances.take() {
            device.destroy_buffer(buffer);
        }
    }

    /// Brings the instance buffer up to date, sending only what changed.
    fn upload<D: Device>(
        &mut self,
        device: &mut D,
        numbers: &Arc<[f32]>,
    ) -> Result<BufId, GpuError> {
        let need = numbers.len() as u32 * 4;
        let (buffer, fresh) = match self.instances {
            Some((buffer, size)) if size >= need => (buffer, false),
            _ => {
                let size = need.max(256).next_power_of_two();
                let made = device.create_buffer(BufKind::Vertex, size)?;
                if let Some((old, _)) = self.instances.replace((made, size)) {
                    device.destroy_buffer(old);
                }
                (made, true)
            }
        };
        let old: &[f32] = if fresh { &[] } else { &self.kept };
        for run in changes(old, numbers) {
            device.write_buffer(buffer, run.start as u32 * 4, bytes(&numbers[run]));
        }
        self.kept = Arc::clone(numbers);
        Ok(buffer)
    }
}

impl<D: Device> Renderer<D> {
    /// The finished picture of `space` and the size of its texture, drawn if it is not current.
    fn finished(&mut self, space: &Space) -> Result<(TexId, (u32, u32)), Failure> {
        let (width, height) = space.size;
        let max = self.device.max_texture_size();
        if width > max || height > max {
            return Err(Failure::Picture(format!(
                "{width}x{height} pixels are more than the {max} this graphics card takes"
            )));
        }
        let Some(canvas) = self.spaces.canvas else {
            return Err(Failure::Picture("there is no canvas".into()));
        };
        let epoch = self.epoch;
        let find = |spaces: &Spaces| -> Option<usize> {
            let same = |p: &Picture| p.canvas == canvas && p.id == space.id;
            spaces.pictures.iter().position(same)
        };
        let current = Some((space.revision, space.size));
        let mut index = find(&self.spaces);
        if let Some(at) = index {
            let picture = &mut self.spaces.pictures[at];
            if picture.drawn == current {
                picture.used = epoch;
                return Ok((picture.texture, picture.size));
            }
            // Draws already recorded read the picture and its buffers as they are now.
            if picture.used == epoch && picture.drawn.is_some() {
                self.flush().map_err(Failure::Frame)?;
            }
        }
        // Checked before anything is made.
        let sane = |draws: &[SpaceDraw]| draws.iter().all(|d| fits(d, space.instances.len()));
        let map_fits = |size| (1..=max).contains(&size);
        if !sane(&space.draws)
            || !space
                .depth
                .as_ref()
                .is_none_or(|d| sane(&d.draws) && map_fits(d.size))
            || space.instances.len() > 64 * 1024 * 1024
        {
            return Err(Failure::Picture(
                "a draw is outside its mesh, its instances or the sizes allowed".into(),
            ));
        }
        // Rounded up, so that a picture that grows a little keeps its textures.
        let round = |v: u32| v.next_multiple_of(64).min(max);
        let size = (round(width), round(height));
        if let Some(at) = index
            && self.spaces.pictures[at].size != size
        {
            // Queued draws may read the old one.
            self.flush().map_err(Failure::Frame)?;
            self.spaces.pictures[at].destroy(&mut self.device);
            self.spaces.pictures.swap_remove(at);
            index = None;
        }
        let at = match index {
            Some(at) => at,
            None => {
                let texture = self.device.create_texture(TexDesc {
                    width: size.0,
                    height: size.1,
                    format: Format::Bgra8,
                    target: true,
                })?;
                self.spaces.pictures.push(Picture {
                    canvas,
                    id: space.id,
                    drawn: None,
                    texture,
                    size,
                    globals: Uniform::default(),
                    map_globals: Uniform::default(),
                    instances: None,
                    kept: Arc::from([]),
                    meshes: Vec::new(),
                    images: Vec::new(),
                    used: epoch,
                });
                self.spaces.pictures.len() - 1
            }
        };
        self.spaces.pictures[at].drawn = None;
        self.spaces.redrawn = true;
        self.draw_space(space, at)?;
        let picture = &mut self.spaces.pictures[at];
        picture.drawn = current;
        picture.used = self.epoch;
        Ok((picture.texture, picture.size))
    }

    /// Records the passes of `space` into the picture at `index`.
    fn draw_space(&mut self, space: &Space, index: usize) -> Result<(), Failure> {
        let (spaces, device) = (&mut self.spaces, &mut self.device);
        let size = spaces.pictures[index].size;
        let (samples, depth) = spaces.targets(device, size, self.epoch)?;
        let instances = spaces.pictures[index].upload(device, &space.instances)?;
        let mut needs = (Vec::new(), Vec::new());
        let mut map = None;
        if let Some(wanted) = &space.depth {
            let made = spaces.map(device, wanted.size, self.epoch)?;
            let (calls, least) =
                spaces.calls(device, &wanted.draws, true, instances, &mut needs)?;
            let picture = &mut spaces.pictures[index];
            let globals = picture.map_globals.set(device, &wanted.globals, least)?;
            map = Some(made);
            self.enc.frame.passes.push(Pass::Space(SpacePass {
                color: None,
                depth: made,
                size: (wanted.size, wanted.size),
                clear: [0.0; 4],
                globals,
                map: None,
                calls,
            }));
        }
        let (calls, least) = spaces.calls(device, &space.draws, false, instances, &mut needs)?;
        let picture = &mut spaces.pictures[index];
        let globals = picture.globals.set(device, &space.globals, least)?;
        (picture.meshes, picture.images) = needs;
        let texture = picture.texture;
        self.enc.draw_calls += calls.len() as u32;
        // Before the pass being recorded, which may read the picture but not the other way round.
        self.enc.frame.passes.push(Pass::Space(SpacePass {
            color: Some((samples, texture)),
            depth,
            size: space.size,
            clear: records::premul(space.clear),
            globals,
            map,
            calls,
        }));
        Ok(())
    }

    pub(super) fn space(&mut self, op: &SpaceOp, context: Context) -> Result<(), GpuError> {
        let Some(geometry) = Geometry::new(op.dest, op.transform) else {
            return Ok(());
        };
        let visible = intersect(context.clip, geometry.bounds);
        let opacity = byte(op.opacity);
        let (width, height) = op.space.size;
        if visible.is_empty() || opacity == 0 || width == 0 || height == 0 {
            return Ok(());
        }
        let (texture, size) = match self.finished(&op.space) {
            Ok(finished) => finished,
            Err(Failure::Frame(error)) => return Err(error),
            Err(Failure::Picture(error)) => {
                self.spaces.error = Some(error);
                return self.rect(&op.plain(), context);
            }
        };
        let r = op.dest.rect;
        let (width, height) = (width as f32, height as f32);
        let [a, b, c, d, e, f] = (Affine::scale(width / r.width, height / r.height)
            * Affine::translate(-r.x, -r.y)
            * geometry.inverse)
            .0;
        let mut instance = geometry.instance(KIND_IMAGE, context.node);
        // Pixel on pixel, as long as nothing turns or scales the element.
        let whole = |v: f32| (v - v.round()).abs() < 1e-3;
        if [a, b, c, d] == [1.0, 0.0, 0.0, 1.0] && whole(e) && whole(f) {
            instance.ids[0] |= NEAREST;
        }
        instance.q = [a, b, c, d];
        instance.color = [e, f, 0.0, f32::from(opacity)];
        instance.p = [0.0, 0.0, width, height];
        instance.ids[3] = size.0 | (size.1 << 16);
        let blend = self.over();
        self.emit(
            context.surface,
            instance,
            visible,
            Some(texture),
            None,
            blend,
        )
    }
}
