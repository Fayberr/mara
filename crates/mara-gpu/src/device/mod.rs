//! The thin graphics API layer. The renderer records a [`Frame`] of passes
//! and hands it to a [`Device`]: Direct3D 11 on Windows, wgpu (Vulkan) on
//! Linux. Nothing above this module knows which one it talks to.

use std::fmt;
use std::sync::Arc;

use mara_scene::{SharedSync, SharedTexture};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::shader::Builtin;

#[cfg(feature = "3d")]
pub(crate) mod space;

#[cfg(windows)]
mod d3d11;
#[cfg(not(windows))]
mod wgpu_backend;

#[cfg(windows)]
pub(crate) use d3d11::D3d11Device as Backend;
#[cfg(not(windows))]
pub(crate) use wgpu_backend::WgpuDevice as Backend;

/// A window a surface can be made for.
pub trait WindowTarget: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static {}

impl<T: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static> WindowTarget for T {}

/// Why a GPU operation failed. A lost device can be recreated; anything else
/// means this machine cannot run the tier and the CPU tier should take over.
#[derive(Clone, Debug)]
pub struct GpuError {
    message: String,
    lost: bool,
}

impl GpuError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            lost: false,
        }
    }

    pub(crate) fn lost(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            lost: true,
        }
    }

    /// True when the device was removed or reset and can be created again.
    pub fn is_device_lost(&self) -> bool {
        self.lost
    }
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for GpuError {}

/// How a device is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Adapter {
    /// The GPU the system prefers for low power use. A software driver
    /// posing as one is refused.
    #[default]
    Hardware,
    /// The software rasterizer (WARP on Windows, lavapipe on Linux).
    Software,
}

/// Summary of one candidate graphics adapter used by [`select_adapter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AdapterCandidate<'a> {
    pub(crate) name: &'a str,
    pub(crate) vendor_id: u32,
    pub(crate) device_id: u32,
    pub(crate) is_cpu: bool,
    pub(crate) is_low_power: bool,
}

/// Microsoft Basic Render Driver (WARP) PCI IDs.
const WARP_ID: (u32, u32) = (0x1414, 0x8c);

/// True when an adapter is a software rasterizer (WARP, lavapipe, llvmpipe,
/// SwiftShader, softpipe), even if its driver reports a non-CPU device type.
pub(crate) fn is_software_adapter(candidate: &AdapterCandidate<'_>) -> bool {
    if candidate.is_cpu || (candidate.vendor_id, candidate.device_id) == WARP_ID {
        return true;
    }
    let name = candidate.name.to_ascii_lowercase();
    name.contains("llvmpipe")
        || name.contains("lavapipe")
        || name.contains("swiftshader")
        || name.contains("softpipe")
        || name.contains("microsoft basic render")
        || name.contains("warp")
}

/// Chooses an adapter index from `candidates` for `choice`.
/// Under [`Adapter::Hardware`], software adapters are always refused.
/// Under [`Adapter::Software`], only software adapters are accepted.
#[cfg(any(not(windows), test))]
pub(crate) fn select_adapter(
    choice: Adapter,
    candidates: &[AdapterCandidate<'_>],
) -> Option<usize> {
    match choice {
        Adapter::Hardware => candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| !is_software_adapter(c))
            .max_by_key(|(_, c)| c.is_low_power)
            .map(|(i, _)| i),
        Adapter::Software => candidates.iter().position(is_software_adapter),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Format {
    /// Canvas, layers, images and color glyphs.
    Bgra8,
    /// Coverage masks and the planes of planar video.
    R8,
    /// The interleaved chroma of NV12 video.
    Rg8,
    /// Brush and clip records.
    Rgba32F,
    /// Glass distance fields.
    R32F,
}

impl Format {
    pub(crate) fn bytes_per_texel(self) -> u32 {
        match self {
            Self::Bgra8 | Self::R32F => 4,
            Self::R8 => 1,
            Self::Rg8 => 2,
            Self::Rgba32F => 16,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TexDesc {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) format: Format,
    /// Whether passes may render into it (only `Bgra8`).
    pub(crate) target: bool,
}

impl TexDesc {
    pub(crate) fn bytes(self) -> u64 {
        u64::from(self.width) * u64::from(self.height) * u64::from(self.format.bytes_per_texel())
    }
}

/// A texture owned by the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TexId(pub(crate) u32);

/// A compiled application shader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ShaderId(pub(crate) u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Pipeline {
    Builtin(Builtin),
    Custom(ShaderId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Blend {
    /// Premultiplied source over.
    Over,
    /// The source replaces the target.
    Replace,
    /// Source over with a per channel alpha from the second shader output.
    DualOver,
}

/// One primitive quad of the prim pipeline, laid out as its vertex attributes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Instance {
    pub(crate) bounds: [f32; 4],
    pub(crate) rect: [f32; 4],
    pub(crate) rx: [f32; 4],
    pub(crate) ry: [f32; 4],
    pub(crate) m: [f32; 4],
    pub(crate) t: [f32; 4],
    pub(crate) color: [f32; 4],
    pub(crate) p: [f32; 4],
    pub(crate) q: [f32; 4],
    pub(crate) ids: [u32; 4],
}

/// Bytes of one [`Instance`].
pub(crate) const INSTANCE_SIZE: u32 = 160;
const _: () = assert!(std::mem::size_of::<Instance>() == INSTANCE_SIZE as usize);

pub(crate) fn instance_bytes(instances: &[Instance]) -> &[u8] {
    // SAFETY: `Instance` is repr(C) made of f32 and u32 arrays, so it has no
    // padding and every byte is initialized; the length is that of the slice.
    unsafe {
        std::slice::from_raw_parts(
            instances.as_ptr().cast::<u8>(),
            std::mem::size_of_val(instances),
        )
    }
}

/// Size of the uniform block every built-in shader binds at most.
pub(crate) const UNIFORM_SIZE: u32 = 640;
/// Alignment of uniform blocks inside a frame.
pub(crate) const UNIFORM_ALIGN: usize = 256;

/// A block inside [`Frame::uniforms`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    pub(crate) offset: u32,
    pub(crate) len: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct Draw {
    pub(crate) pipeline: Pipeline,
    pub(crate) blend: Blend,
    /// Bindings 1 to 5. Custom shaders use 4 for what they read of the scene and 5 for the
    /// pictures of an effect.
    pub(crate) textures: [Option<TexId>; 5],
    /// Binding 6: the shader's parameters.
    pub(crate) params: Option<Block>,
    /// Binding 1 of a custom shader: the application's uniforms.
    pub(crate) app: Option<Block>,
    /// Instances of the prim pipeline; `0..1` for full quad passes.
    pub(crate) instances: std::ops::Range<u32>,
    /// `x, y, width, height` in target pixels, inside the target.
    pub(crate) scissor: [u32; 4],
}

#[derive(Clone, Debug)]
pub(crate) enum Pass {
    Render {
        target: TexId,
        /// The `Globals` block: target size and origin in device coordinates.
        globals: Block,
        /// `(draw, globals)`: from that draw on, another origin applies. Used
        /// to draw many device regions into one atlas without a new pass.
        moves: Vec<(u32, Block)>,
        /// Premultiplied color to clear the whole target to first.
        clear: Option<[f32; 4]>,
        draws: Vec<Draw>,
    },
    Copy {
        src: TexId,
        dst: TexId,
        /// `x, y, width, height` in `src` texels.
        src_rect: [u32; 4],
        dst_origin: [u32; 2],
    },
    #[cfg(feature = "3d")]
    Space(space::SpacePass),
}

/// Everything one submission draws. Instances and uniforms are uploaded once.
#[derive(Debug, Default)]
pub(crate) struct Frame {
    pub(crate) instances: Vec<Instance>,
    pub(crate) uniforms: Vec<u8>,
    pub(crate) passes: Vec<Pass>,
    /// Imported textures the passes read, each synchronized around them.
    pub(crate) shared: Vec<(TexId, SharedSync)>,
}

impl Frame {
    /// Appends a uniform block, padded to the binding alignment.
    pub(crate) fn block(&mut self, bytes: &[u8]) -> Block {
        let offset = self.uniforms.len();
        self.uniforms.extend_from_slice(bytes);
        let padded = self.uniforms.len().next_multiple_of(UNIFORM_ALIGN);
        self.uniforms.resize(padded, 0);
        Block {
            offset: offset as u32,
            len: bytes.len() as u32,
        }
    }

    /// Bytes of the buffers a submission uploads.
    pub(crate) fn buffer_bytes(&self) -> u64 {
        (std::mem::size_of_val(&self.instances[..]) + self.uniforms.len()) as u64
    }

    pub(crate) fn clear(&mut self) {
        self.instances.clear();
        self.uniforms.clear();
        self.passes.clear();
        self.shared.clear();
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.passes.is_empty()
    }
}

/// What happened to a present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presented {
    Shown,
    /// Nothing reached the screen (occluded or timed out); try again later.
    Skipped,
    /// The surface changed; it was reconfigured, draw again.
    Stale,
}

/// What [`Device`] also asks for, depending on features.
#[cfg(feature = "3d")]
pub(crate) use space::SpaceDevice as Extras;
#[cfg(not(feature = "3d"))]
pub(crate) trait Extras {}
#[cfg(not(feature = "3d"))]
impl Extras for Backend {}

/// A graphics API, as far as the renderer needs one.
pub(crate) trait Device: Sized + Extras {
    type Surface;

    fn headless(adapter: Adapter) -> Result<Self, GpuError>;
    fn for_window<W: WindowTarget>(
        adapter: Adapter,
        window: Arc<W>,
        width: u32,
        height: u32,
    ) -> Result<(Self, Self::Surface), GpuError>;

    fn dual_source(&self) -> bool;
    fn max_texture_size(&self) -> u32;
    fn description(&self) -> String;

    fn create_texture(&mut self, desc: TexDesc) -> Result<TexId, GpuError>;
    fn destroy_texture(&mut self, id: TexId);
    /// Writes a `width` by `height` block of texels, rows `stride` bytes apart.
    fn upload(&mut self, id: TexId, rect: [u32; 4], data: &[u8], stride: usize);
    /// Bytes written to textures and buffers since the last call.
    fn take_uploaded(&mut self) -> u64;

    /// Opens a texture another device wrote, such as a hardware decoder's.
    /// Gives the luma and chroma planes of NV12, or the one BGRA texture.
    fn import_shared(
        &mut self,
        texture: &SharedTexture,
        size: (u32, u32),
    ) -> Result<[Option<TexId>; 2], String>;

    /// Why a shared texture was left out of a submission, if one was.
    fn shared_error(&mut self) -> Option<String>;

    /// Compiles an application shader module with `vs_main` and `fs_main`.
    /// The error names the offending lines.
    fn create_shader(&mut self, wgsl: &str) -> Result<ShaderId, String>;

    fn submit(&mut self, frame: &Frame) -> Result<(), GpuError>;
    /// Reads a BGRA8 texture back as `0xAARRGGBB` pixels.
    fn read(&mut self, id: TexId) -> Result<Vec<u32>, GpuError>;

    fn create_surface<W: WindowTarget>(
        &mut self,
        window: Arc<W>,
        width: u32,
        height: u32,
    ) -> Result<Self::Surface, GpuError>;
    fn resize_surface(
        &mut self,
        surface: &mut Self::Surface,
        width: u32,
        height: u32,
    ) -> Result<(), GpuError>;
    /// Copies `canvas` to the window. `damage` lists the changed rects.
    fn present(
        &mut self,
        surface: &mut Self::Surface,
        canvas: TexId,
        damage: &[[u32; 4]],
    ) -> Result<Presented, GpuError>;

    /// Blocks until the GPU has done everything submitted.
    fn finish(&mut self) -> Result<(), GpuError>;

    /// Hands memory of destroyed resources back after the renderer dropped
    /// its caches.
    fn trim(&mut self);

    /// The reason the device stopped working, if it did.
    fn lost(&self) -> Option<String>;
}

#[cfg(test)]
mod adapter_tests {
    use super::*;

    fn cand(
        name: &'static str,
        vendor_id: u32,
        device_id: u32,
        is_cpu: bool,
        is_low_power: bool,
    ) -> AdapterCandidate<'static> {
        AdapterCandidate {
            name,
            vendor_id,
            device_id,
            is_cpu,
            is_low_power,
        }
    }

    #[test]
    fn hardware_mode_refuses_all_software_adapters() {
        let software_only = [
            cand("Microsoft Basic Render Driver", 0x1414, 0x8c, false, false),
            cand("llvmpipe (LLVM 19, 256 bits)", 0x10005, 0x0, true, false),
            cand("lavapipe", 0x10005, 0x0, false, false),
            cand("SwiftShader Device", 0x1ae0, 0xc0de, false, false),
            cand("softpipe", 0x10005, 0x0, false, false),
            cand("WARP", 0x1234, 0x5678, false, false),
        ];
        assert_eq!(select_adapter(Adapter::Hardware, &software_only), None);
        assert_eq!(select_adapter(Adapter::Software, &software_only), Some(0));
    }

    #[test]
    fn hardware_mode_skips_software_and_prefers_low_power_gpu() {
        let mixed = [
            cand("llvmpipe (LLVM 19, 256 bits)", 0x10005, 0x0, true, false),
            cand("NVIDIA GeForce RTX 4080", 0x10de, 0x2704, false, false),
            cand("Intel Arc Graphics", 0x8086, 0x7d55, false, true),
        ];
        assert_eq!(select_adapter(Adapter::Hardware, &mixed), Some(2));
        assert_eq!(select_adapter(Adapter::Software, &mixed), Some(0));

        let hardware_only = [cand("AMD Radeon RX 7800", 0x1002, 0x747e, false, false)];
        assert_eq!(select_adapter(Adapter::Hardware, &hardware_only), Some(0));
        assert_eq!(select_adapter(Adapter::Software, &hardware_only), None);
    }
}
