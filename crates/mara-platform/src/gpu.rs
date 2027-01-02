//! The GPU tier of a window: one device shared by all windows, a swapchain
//! per window, and what happens when the device goes away.

use crate::PresentBackend;
use crate::options::RenderMode;
use crate::presenter::Drawn;
use mara_gpu::{Adapter, Gpu, GpuError, Presented, WindowSurface};
#[cfg(not(windows))]
use mara_scene::VideoPixels;
use mara_scene::{Damage, GlyphSource, Op, Scene, ShaderEffect, Update};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::window::Window;

/// Frames in a row that may fail before the tier gives up.
const ATTEMPTS: u32 = 3;

/// The wait before a frame the screen did not take is tried again. It doubles
/// each time up to 1.6 s: a locked screen or a switched off display can last
/// hours.
fn backoff(refused: u32) -> Duration {
    Duration::from_millis(100 << refused.min(4))
}

/// The device every GPU window draws with. It is made with the first one.
pub(crate) struct Device {
    gpu: Option<Gpu>,
    /// Counts devices, so that a window notices its swapchain is from an
    /// earlier one.
    generation: u64,
    adapter: Adapter,
    /// The zero of the time application shaders see.
    started: Instant,
}

/// Decides which adapter to use from `MARA_GPU_ADAPTER`.
/// Only `"software"` enables a software rasterizer (WARP, lavapipe, llvmpipe).
pub(crate) fn adapter_from_env(value: Option<&std::ffi::OsStr>) -> Adapter {
    if value.is_some_and(|v| v == "software") {
        Adapter::Software
    } else {
        Adapter::Hardware
    }
}

impl Default for Device {
    fn default() -> Self {
        Self {
            gpu: None,
            generation: 0,
            adapter: adapter_from_env(std::env::var_os("MARA_GPU_ADAPTER").as_deref()),
            started: Instant::now(),
        }
    }
}

impl Device {
    /// Drops the device; every window makes its swapchain again.
    fn forget(&mut self) {
        self.gpu = None;
        self.generation += 1;
    }
}

pub(crate) type SharedGpu = Rc<RefCell<Device>>;

enum ConnectError {
    Gpu(GpuError),
    #[cfg(windows)]
    Host(String),
}

impl ConnectError {
    fn is_device_lost(&self) -> bool {
        match self {
            Self::Gpu(e) => e.is_device_lost(),
            #[cfg(windows)]
            Self::Host(_) => false,
        }
    }
}

impl From<GpuError> for ConnectError {
    fn from(error: GpuError) -> Self {
        Self::Gpu(error)
    }
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gpu(e) => e.fmt(f),
            #[cfg(windows)]
            Self::Host(msg) => f.write_str(msg),
        }
    }
}

/// One window on the GPU tier.
pub(crate) struct GpuOutput {
    device: SharedGpu,
    window: Arc<Window>,
    #[cfg(windows)]
    host: Option<crate::gpu_win32::SwapchainHost>,
    surface: Option<(u64, WindowSurface)>,
    /// The screen does not show the last scene yet.
    missed: bool,
    failures: u32,
    /// Presents in a row that the screen did not take.
    refused: u32,
    /// The last reason a video was left out, so that it is said once.
    video_error: Option<String>,
    #[cfg(feature = "3d")]
    space_error: Option<String>,
}

impl GpuOutput {
    /// `None`, with the reason on stderr, when this machine cannot run the
    /// tier for `window`.
    pub(crate) fn open(device: &SharedGpu, window: &Arc<Window>) -> Option<Self> {
        let mut output = Self {
            device: Rc::clone(device),
            window: Arc::clone(window),
            #[cfg(windows)]
            host: None,
            surface: None,
            missed: true,
            failures: 0,
            refused: 0,
            video_error: None,
            #[cfg(feature = "3d")]
            space_error: None,
        };
        match output.connect() {
            Ok(()) => Some(output),
            Err(e) => {
                eprintln!("mara: no GPU for this window, drawing on the CPU: {e}");
                None
            }
        }
    }

    /// Makes sure the window has a swapchain of the current device.
    fn connect(&mut self) -> Result<(), ConnectError> {
        let mut device = self.device.borrow_mut();
        if self
            .surface
            .as_ref()
            .is_some_and(|(generation, _)| *generation == device.generation)
        {
            #[cfg(windows)]
            if let Some(host) = &self.host {
                host.sync_size();
            }
            return Ok(());
        }
        // A window takes one swapchain at a time.
        self.surface = None;
        let size = self.window.inner_size();
        let (width, height) = (size.width.max(1), size.height.max(1));
        #[cfg(windows)]
        let target = {
            if self.host.is_none() {
                self.host = Some(
                    crate::gpu_win32::SwapchainHost::new(&self.window)
                        .map_err(|e| ConnectError::Host(format!("child swapchain host: {e}")))?,
                );
            }
            let host = self.host.as_ref().ok_or_else(|| {
                ConnectError::Host("child swapchain host missing after creation".into())
            })?;
            host.sync_size();
            host.target()
        };
        #[cfg(not(windows))]
        let target = Arc::clone(&self.window);
        let surface = match &mut device.gpu {
            Some(gpu) => gpu.create_surface(target, width, height)?,
            None => {
                let (gpu, surface) = Gpu::for_window(device.adapter, target, width, height)?;
                device.gpu = Some(gpu);
                surface
            }
        };
        self.surface = Some((device.generation, surface));
        self.missed = true;
        Ok(())
    }

    /// Brings the window to `scene` with `update` and presents it. `None` once the GPU has
    /// failed for good and the CPU tier must take over.
    pub(crate) fn draw(
        &mut self,
        window: &Window,
        scene: &Scene,
        glyphs: &mut dyn GlyphSource,
        update: &Update,
        full: bool,
    ) -> Option<Drawn> {
        if !full && update.is_none() && !self.missed {
            return Some(Drawn::Unchanged);
        }
        let update = match (full, update.is_none()) {
            // An empty rectangle list submits the entire retained canvas without
            // rasterizing it. The GPU still redraws if the canvas is stale.
            (true, true) => Update::repaint(Damage::Rects(Default::default())),
            (true, false) => Update::repaint(Damage::Full),
            (false, _) => *update,
        };
        match self.present(window, scene, glyphs, &update) {
            Ok(drawn) => Some(drawn),
            Err(e) => self.recover(&e),
        }
    }

    fn present(
        &mut self,
        window: &Window,
        scene: &Scene,
        glyphs: &mut dyn GlyphSource,
        update: &Update,
    ) -> Result<Drawn, ConnectError> {
        self.connect()?;
        let mut device = self.device.borrow_mut();
        let time = device.started.elapsed().as_secs_f32();
        let (Some(gpu), Some((_, surface))) = (device.gpu.as_mut(), self.surface.as_mut()) else {
            return Ok(Drawn::Failed);
        };
        gpu.set_time(time);
        window.pre_present_notify();
        // A stale swapchain was just remade, so it is worth a second try.
        for _ in 0..2 {
            let presented = gpu.present(surface, scene, update, glyphs)?;
            for error in gpu.take_shader_errors() {
                eprintln!("mara: {error}");
            }
            if let Some(error) = gpu.video_error()
                && self.video_error.as_deref() != Some(error)
            {
                eprintln!("mara: a video is not shown: {error}");
                self.video_error = Some(error.to_owned());
            }
            #[cfg(feature = "3d")]
            if let Some(error) = gpu.space_error()
                && self.space_error.as_deref() != Some(error)
            {
                eprintln!("mara: a 3D picture is shown as a gray box: {error}");
                self.space_error = Some(error.to_owned());
            }
            match presented {
                Presented::Shown => {
                    self.missed = false;
                    self.failures = 0;
                    self.refused = 0;
                    return Ok(Drawn::Presented(PresentBackend::Gpu));
                }
                Presented::Skipped => break,
                Presented::Stale => {}
            }
        }
        self.missed = true;
        let delay = backoff(self.refused);
        self.refused = self.refused.saturating_add(1);
        Ok(Drawn::Later(delay))
    }

    /// Decides what follows a failed frame.
    fn recover(&mut self, error: &ConnectError) -> Option<Drawn> {
        eprintln!("mara: a GPU frame failed: {error}");
        self.missed = true;
        self.failures += 1;
        let mut device = self.device.borrow_mut();
        let lost =
            error.is_device_lost() || device.gpu.as_ref().is_some_and(|g| g.lost().is_some());
        if lost {
            self.surface = None;
            device.forget();
        }
        next_after_failure(self.failures)
    }

    pub(crate) fn trim(&mut self) {
        if let Some(gpu) = self.device.borrow_mut().gpu.as_mut() {
            gpu.trim();
        }
    }
}

impl Drop for GpuOutput {
    fn drop(&mut self) {
        if let Some((generation, surface)) = self.surface.take()
            && let Ok(mut device) = self.device.try_borrow_mut()
            && device.generation == generation
            && let Some(gpu) = device.gpu.as_mut()
        {
            gpu.close(surface);
        }
        // Drop the child HWND after the swapchain so DXGI releases it first.
        #[cfg(windows)]
        let _ = self.host.take();
    }
}

/// Retries up to [`ATTEMPTS`] times, then hands the window to the CPU tier
/// instead of falling back to a software GPU driver.
pub(crate) fn next_after_failure(failures: u32) -> Option<Drawn> {
    if failures < ATTEMPTS {
        Some(Drawn::Later(backoff(0)))
    } else {
        None
    }
}

/// Test switch: `MARA_RENDER_MODE=gpu|cpu|auto` overrides what windows ask for.
pub(crate) fn mode_override() -> Option<RenderMode> {
    match std::env::var("MARA_RENDER_MODE").ok()?.as_str() {
        "gpu" => Some(RenderMode::LowCpu),
        "cpu" => Some(RenderMode::LowRam),
        "auto" => Some(RenderMode::Auto),
        _ => None,
    }
}

/// True when the scene holds something that the CPU tier would skip: a shader
/// without a CPU twin, or a video frame that only the GPU can read.
pub(crate) fn needs_gpu(scene: &Scene) -> bool {
    let only_gpu = |effect: &ShaderEffect| !effect.runs_on_cpu() && !effect.wgsl.is_empty();
    scene.ops().iter().any(|op| match op {
        Op::Shader(shader) => only_gpu(&shader.effect),
        #[cfg(not(windows))]
        Op::Video(video) => matches!(video.frame.pixels(), VideoPixels::Shared(_)),
        #[cfg(windows)]
        Op::Video(video) => !video.frame.has_cpu_pixels(),
        #[cfg(feature = "3d")]
        Op::Space(_) => true,
        Op::PushLayer(layer) => layer
            .backdrop
            .as_ref()
            .and_then(|b| b.shader.as_ref())
            .is_some_and(only_gpu),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::{Backdrop, Layer, ShaderOp};
    use mara_types::Rect;

    #[test]
    fn a_shared_video_texture_promotes_a_window() {
        use mara_scene::{
            SharedFormat, SharedHandle, SharedSync, SharedTexture, VideoFrame, VideoId, VideoOp,
            VideoPlane,
        };
        let video = |frame| {
            let mut scene = Scene::new((10, 10), mara_types::Color::BLACK);
            let dest = Rect::new(0.0, 0.0, 10.0, 10.0);
            scene.push(Op::Video(VideoOp::new(
                VideoId(1),
                1,
                Arc::new(frame),
                dest,
            )));
            scene
        };
        let plane = VideoPlane::new(vec![0; 16], 8);
        let uploaded = VideoFrame::bgra(2, 2, plane).expect("fits");
        assert!(!needs_gpu(&video(uploaded)));
        let texture = SharedTexture {
            handle: SharedHandle::D3d11 { handle: 4 },
            texture_id: 1,
            format: SharedFormat::Nv12,
            sync: SharedSync::None,
            keep_alive: None,
        };
        let shared = VideoFrame::shared(2, 2, texture).expect("fits");
        assert!(needs_gpu(&video(shared)));
    }

    #[test]
    fn only_shaders_without_a_cpu_twin_promote_a_window() {
        let area = Rect::new(0.0, 0.0, 10.0, 10.0);
        let wgsl = || ShaderEffect::new("fn effect() {}", Vec::new());
        let mut scene = Scene::new((10, 10), mara_types::Color::BLACK);
        assert!(!needs_gpu(&scene));
        let mut twin = wgsl();
        twin.cpu = Some(|_| mara_types::Color::BLACK);
        scene.push(Op::Shader(ShaderOp::new(area, twin)));
        assert!(!needs_gpu(&scene));
        let mut backdrop = Backdrop::new(mara_scene::Shape::from(area));
        backdrop.shader = Some(wgsl());
        let mut layer = Layer::new(area);
        layer.backdrop = Some(Arc::new(backdrop));
        scene.push_layer(layer).pop_layer();
        assert!(needs_gpu(&scene));
    }

    #[cfg(feature = "3d")]
    #[test]
    fn a_3d_picture_promotes_a_window() {
        let space = mara_scene::Space {
            id: mara_scene::SpaceId::unique(),
            revision: 1,
            size: (10, 10),
            clear: mara_types::Color::TRANSPARENT,
            globals: Arc::from([]),
            instances: Arc::from([]),
            depth: None,
            draws: Vec::new(),
        };
        let mut scene = Scene::new((10, 10), mara_types::Color::BLACK);
        let op = mara_scene::SpaceOp::new(Arc::new(space), Rect::new(0.0, 0.0, 10.0, 10.0));
        scene.push(Op::Space(op));
        assert!(needs_gpu(&scene));
    }

    #[cfg(feature = "effects")]
    #[test]
    fn effects_with_a_function_keep_a_window_on_the_processor() {
        use mara_scene::effect::{EffectCode, EffectCpu, ElementEffect};

        let scene = |cpu: Option<EffectCpu>| {
            let element = ElementEffect {
                code: Arc::new(EffectCode::new("", [], 0, cpu, "test")),
                values: Arc::default(),
                images: Arc::default(),
                scale: 1.0,
                time: 0.0,
                pointer: None,
                reach: 0.0,
                input: Default::default(),
                outset: mara_types::Insets::ZERO,
                stand_in: Some(mara_types::Color::BLACK.into()),
            };
            let area = Rect::new(0.0, 0.0, 10.0, 10.0);
            let mut scene = Scene::new((10, 10), mara_types::Color::BLACK);
            scene.push(Op::Shader(ShaderOp::new(area, Arc::new(element).into())));
            scene
        };
        assert!(!needs_gpu(&scene(Some(|_| mara_types::Color::BLACK))));
        assert!(needs_gpu(&scene(None)));
    }

    #[test]
    fn software_adapter_requires_explicit_env_opt_in() {
        use std::ffi::OsStr;
        assert_eq!(adapter_from_env(None), Adapter::Hardware);
        assert_eq!(
            adapter_from_env(Some(OsStr::new("hardware"))),
            Adapter::Hardware
        );
        assert_eq!(
            adapter_from_env(Some(OsStr::new("warp"))),
            Adapter::Hardware
        );
        assert_eq!(
            adapter_from_env(Some(OsStr::new("software"))),
            Adapter::Software
        );
    }

    #[test]
    fn device_loss_switches_to_cpu_after_retries_without_software_adapter() {
        let device = Device {
            adapter: Adapter::Hardware,
            ..Default::default()
        };
        assert_eq!(next_after_failure(1), Some(Drawn::Later(backoff(0))));
        assert_eq!(next_after_failure(2), Some(Drawn::Later(backoff(0))));
        assert_eq!(next_after_failure(ATTEMPTS), None);
        assert_eq!(device.adapter, Adapter::Hardware);
    }
}
