//! Mara's GPU renderer: Direct3D 11 on Windows, wgpu with Vulkan elsewhere.
//! It draws the same [`Scene`]s as `mara-cpu`, to the same pixels within a
//! small tolerance.
//!
//! ```no_run
//! use mara_gpu::{Adapter, Canvas, Gpu};
//! use mara_scene::{Damage, GlyphSource, Scene};
//!
//! fn snapshot(scene: &Scene, fonts: &mut dyn GlyphSource) -> Result<Vec<u32>, mara_gpu::GpuError> {
//!     let mut gpu = Gpu::headless(Adapter::Hardware)?;
//!     let mut canvas = Canvas::default();
//!     gpu.render(&mut canvas, scene, &Damage::Full, fonts)?;
//!     gpu.read(&canvas)
//! }
//! ```

mod device;
mod render;
mod shader;

use std::sync::Arc;

use mara_scene::{GlyphSource, Scene, Update};
use mara_types::IntRect;

pub use device::{Adapter, GpuError, Presented, WindowTarget};
pub use render::{Canvas, FrameStats, MemoryStats, ShaderError};

use device::{Backend, Device};
use render::Renderer;

type Surface = <Backend as Device>::Surface;

impl std::fmt::Debug for Gpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gpu")
            .field("adapter", &self.description())
            .field("memory", &self.memory())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for WindowSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowSurface")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// A graphics device with the renderer's caches. One serves any number of
/// windows.
pub struct Gpu {
    renderer: Renderer<Backend>,
}

/// A window's swapchain and canvas.
pub struct WindowSurface {
    surface: Surface,
    canvas: Canvas,
    size: (u32, u32),
    /// The last present did not reach the screen, or the chain was resized:
    /// the next one copies everything.
    missed: bool,
}

impl Gpu {
    /// A device without a window, for offscreen rendering and tests.
    pub fn headless(adapter: Adapter) -> Result<Self, GpuError> {
        Ok(Self {
            renderer: Renderer::new(Backend::headless(adapter)?)?,
        })
    }

    /// A device that can present to `window`, and that window's surface.
    pub fn for_window<W: WindowTarget>(
        adapter: Adapter,
        window: Arc<W>,
        width: u32,
        height: u32,
    ) -> Result<(Self, WindowSurface), GpuError> {
        let (device, surface) = Backend::for_window(adapter, window, width, height)?;
        let gpu = Self {
            renderer: Renderer::new(device)?,
        };
        Ok((gpu, WindowSurface::new(surface, width, height)))
    }

    /// A surface for a further window on the same device.
    pub fn create_surface<W: WindowTarget>(
        &mut self,
        window: Arc<W>,
        width: u32,
        height: u32,
    ) -> Result<WindowSurface, GpuError> {
        let surface = self.renderer.device.create_surface(window, width, height)?;
        Ok(WindowSurface::new(surface, width, height))
    }

    /// Brings `canvas` from the previous frame to `scene`: draws the damaged
    /// parts, given as a [`Damage`], or also moves what scrolled, given as the
    /// [`Update`] of [`mara_scene::DamageTracker::update_scrolling`]. A canvas
    /// of another size is recreated and drawn completely.
    pub fn render(
        &mut self,
        canvas: &mut Canvas,
        scene: &Scene,
        update: impl Into<Update>,
        glyphs: &mut dyn GlyphSource,
    ) -> Result<(), GpuError> {
        let Update { damage, mut moved } = update.into();
        let (width, height) = scene.size;
        if width == 0 || height == 0 {
            return Ok(());
        }
        let fresh = self.renderer.resize_canvas(canvas, scene.size)?;
        let rects: Vec<IntRect> = if fresh || canvas.stale {
            moved = None;
            vec![IntRect::new(0, 0, width as i32, height as i32)]
        } else {
            damage.rects(scene.size).collect()
        };
        let result = self.renderer.render(scene, moved, &rects, canvas, glyphs);
        canvas.stale = result.is_err();
        result
    }

    /// Renders into the window's canvas and shows it. Takes the same updates
    /// as [`Self::render`]. Nothing happens when nothing changed.
    pub fn present(
        &mut self,
        window: &mut WindowSurface,
        scene: &Scene,
        update: impl Into<Update>,
        glyphs: &mut dyn GlyphSource,
    ) -> Result<Presented, GpuError> {
        let update = update.into();
        let (width, height) = scene.size;
        if width == 0 || height == 0 {
            return Ok(Presented::Skipped);
        }
        if window.size != scene.size {
            self.renderer
                .device
                .resize_surface(&mut window.surface, width, height)?;
            window.size = scene.size;
            window.missed = true;
        }
        let redraw = window.canvas.stale || window.canvas.size() != Some(scene.size);
        if !redraw && !window.missed && update.is_none() {
            return Ok(Presented::Shown);
        }
        self.render(&mut window.canvas, scene, update, glyphs)?;
        // The caller repeats a frame that was not shown, but pixels may only
        // move once: until this one is on screen, a repeat draws everything.
        window.canvas.stale = update.moved.is_some();
        let Some(canvas) = window.canvas.texture() else {
            return Ok(Presented::Skipped);
        };
        // No rects means all of it.
        let rects: Vec<[u32; 4]> = if redraw || window.missed {
            Vec::new()
        } else {
            update
                .changed()
                .rects(scene.size)
                .map(|r| {
                    [
                        r.x.max(0) as u32,
                        r.y.max(0) as u32,
                        r.width.max(0) as u32,
                        r.height.max(0) as u32,
                    ]
                })
                .collect()
        };
        let presented = self
            .renderer
            .device
            .present(&mut window.surface, canvas, &rects)?;
        window.missed = presented != Presented::Shown;
        window.canvas.stale &= window.missed;
        Ok(presented)
    }

    /// The pixels of `canvas` as premultiplied `0xAARRGGBB`, row by row.
    pub fn read(&mut self, canvas: &Canvas) -> Result<Vec<u32>, GpuError> {
        match canvas.texture() {
            Some(texture) => self.renderer.device.read(texture),
            None => Ok(Vec::new()),
        }
    }

    /// Blocks until the GPU has done all the drawing, for measurements.
    pub fn finish(&mut self) -> Result<(), GpuError> {
        self.renderer.device.finish()
    }

    /// Frees the canvas of a closed offscreen target.
    pub fn release(&mut self, mut canvas: Canvas) {
        self.renderer.release_canvas(&mut canvas);
    }

    /// Frees the resources of a closed window.
    pub fn close(&mut self, mut window: WindowSurface) {
        self.renderer.forget_glyphs();
        self.renderer.release_canvas(&mut window.canvas);
    }

    /// Releases caches and pooled targets; the next frame rebuilds them.
    pub fn trim(&mut self) {
        self.renderer.trim();
    }

    /// Bytes of GPU resources held, not counting swapchains.
    pub fn memory(&self) -> MemoryStats {
        self.renderer.memory()
    }

    /// Why the last render could not show a video, such as a shared texture
    /// the device could not open. The rest of the scene was drawn.
    pub fn video_error(&self) -> Option<&str> {
        self.renderer.video_error.as_deref()
    }

    /// Why the last render showed a gray box in place of a 3D picture, if it did.
    #[cfg(feature = "3d")]
    pub fn space_error(&self) -> Option<&str> {
        self.renderer.spaces.error.as_deref()
    }

    /// Counters of the last render.
    pub fn stats(&self) -> FrameStats {
        self.renderer.stats()
    }

    /// Seconds passed to application shaders.
    pub fn set_time(&mut self, seconds: f32) {
        self.renderer.set_time(seconds);
    }

    /// Application shaders that failed to compile since the last call. Their
    /// ops are skipped and backdrops drawn without them.
    pub fn take_shader_errors(&mut self) -> Vec<ShaderError> {
        self.renderer.effects.take_errors()
    }

    /// The adapter's name and type.
    pub fn description(&self) -> String {
        self.renderer.device.description()
    }

    /// Why the device stopped working, if it did. A lost device is replaced by
    /// creating a new `Gpu`; every canvas and surface of this one is then gone.
    pub fn lost(&self) -> Option<String> {
        self.renderer.device.lost()
    }
}

impl WindowSurface {
    fn new(surface: Surface, width: u32, height: u32) -> Self {
        Self {
            surface,
            canvas: Canvas::default(),
            size: (width, height),
            missed: true,
        }
    }

    /// The window's canvas, to read back in tests.
    pub fn canvas(&self) -> &Canvas {
        &self.canvas
    }
}
