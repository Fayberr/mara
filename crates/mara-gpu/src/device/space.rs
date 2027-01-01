//! What a 3D picture needs of a graphics API beyond the quads of the renderer: buffers that stay,
//! depth, several samples per pixel, and textures with smaller versions.

use mara_scene::SpaceShader;

use super::{GpuError, ShaderId, TexId};

/// Samples per pixel. Every device of this feature level has four for these formats.
pub(crate) const SAMPLES: u32 = 4;

/// A buffer that keeps its content between frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BufId(pub(crate) u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BufKind {
    /// Vertices and instances.
    Vertex,
    Index,
    /// Always written as a whole.
    Uniform,
}

/// A target that only passes of 3D pictures use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Attachment {
    /// BGRA8 with [`SAMPLES`] samples.
    Color,
    /// 32 bit depth with [`SAMPLES`] samples.
    Depth,
    /// 32 bit depth with one sample, which shaders can read.
    Map,
}

/// How triangles cover what is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Cover {
    /// Only depth, through `vs_depth`, moved away by twice its slope.
    Depth,
    Solid {
        two_sided: bool,
    },
    /// Source over, leaving depth as it is.
    Glass {
        two_sided: bool,
    },
}

/// One mesh, drawn `count` times.
#[derive(Clone, Debug)]
pub(crate) struct Call {
    pub(crate) shader: ShaderId,
    pub(crate) cover: Cover,
    pub(crate) vertices: BufId,
    pub(crate) indices: BufId,
    pub(crate) index_count: u32,
    pub(crate) instances: BufId,
    /// Bytes before the first instance.
    pub(crate) offset: u32,
    pub(crate) count: u32,
    /// Bindings 1 to 3, white where there is none.
    pub(crate) images: [Option<TexId>; 3],
}

#[derive(Clone, Debug)]
pub(crate) struct SpacePass {
    /// The color target of several samples and the texture it ends in. None draws only depth.
    pub(crate) color: Option<(TexId, TexId)>,
    pub(crate) depth: TexId,
    /// Width and height of the part drawn, from the top left.
    pub(crate) size: (u32, u32),
    pub(crate) clear: [f32; 4],
    /// Binding 0.
    pub(crate) globals: BufId,
    /// Binding 4.
    pub(crate) map: Option<TexId>,
    pub(crate) calls: Vec<Call>,
}

/// The part of [`super::Device`] that 3D pictures use.
pub(crate) trait SpaceDevice {
    /// A buffer of at least `bytes`, which are a multiple of four.
    fn create_buffer(&mut self, kind: BufKind, bytes: u32) -> Result<BufId, GpuError>;
    /// Replaces a part, before anything submitted later runs.
    fn write_buffer(&mut self, id: BufId, offset: u32, data: &[u8]);
    fn destroy_buffer(&mut self, id: BufId);
    /// A BGRA8 texture whose sRGB values read as linear ones. Each level is half as large as the
    /// one before, rounded down, until one pixel is left.
    fn create_mipped(&mut self, size: (u32, u32), levels: &[Vec<u8>]) -> Result<TexId, GpuError>;
    fn create_attachment(&mut self, size: (u32, u32), kind: Attachment) -> Result<TexId, GpuError>;
    /// Compiles the module of a [`SpaceShader`].
    fn create_space_shader(&mut self, wgsl: &str) -> Result<ShaderId, String>;
    /// Makes what calls with this shader and cover need, once before the first of them.
    fn prepare(&mut self, id: ShaderId, shader: &SpaceShader, cover: Cover) -> Result<(), String>;
}

/// `(location, numbers before it, numbers)` of each attribute, starting at location `first`.
pub(crate) fn attributes(parts: &[u8], first: u32) -> impl Iterator<Item = (u32, u32, u8)> + '_ {
    parts
        .iter()
        .scan((first, 0), |(location, before), &numbers| {
            let out = (*location, *before, numbers);
            *location += 1;
            *before += u32::from(numbers);
            Some(out)
        })
}

/// The bytes of plain numbers.
pub(crate) fn bytes<T: Number>(numbers: &[T]) -> &[u8] {
    // SAFETY: `Number` is only implemented for 4 byte types without padding, every byte of which
    // is initialized; the length is that of the slice.
    unsafe {
        std::slice::from_raw_parts(
            numbers.as_ptr().cast::<u8>(),
            std::mem::size_of_val(numbers),
        )
    }
}

/// `f32` or `u32`.
pub(crate) trait Number: Copy {}
impl Number for f32 {}
impl Number for u32 {}
