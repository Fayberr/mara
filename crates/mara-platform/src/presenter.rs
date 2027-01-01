//! Puts a window's frames on screen: the CPU tier through `softbuffer`, or
//! with the `gpu` feature the swapchain of `mara-gpu`.

use crate::PresentBackend;
use crate::damage::DamageRing;
use crate::options::{PlatformError, RenderMode};
use mara_cpu::{CpuRenderer, Target, shift};
use mara_scene::host::Frame;
use mara_scene::{Damage, DamageTracker, GlyphSource, Scene, Update};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

type Context = softbuffer::Context<OwnedDisplayHandle>;

/// What became of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Drawn {
    /// Nothing had changed.
    Unchanged,
    Presented(PresentBackend),
    /// The OS got a complete copy of the previous picture.
    Restored,
    /// The drawable size did not match the scene. Carries the observed window size.
    SizeMismatch((u32, u32)),
    /// The screen could not take the frame; ask again after this long.
    #[cfg_attr(not(feature = "gpu"), allow(dead_code))]
    Later(Duration),
    /// Creating a fallback CPU window buffer failed after GPU loss/promotion.
    #[cfg_attr(not(feature = "gpu"), allow(dead_code))]
    CpuUnavailable,
    /// The window buffer is unusable right now.
    Failed,
}

impl Drawn {
    pub(crate) fn submitted(self) -> bool {
        matches!(self, Self::Presented(_) | Self::Restored)
    }
}

fn check_size(scene: (u32, u32), surface: (u32, u32)) -> Result<(), Drawn> {
    if scene != surface {
        return Err(Drawn::SizeMismatch(surface));
    }
    Ok(())
}

/// What every window's presenter is made from.
pub(crate) struct Surfaces {
    context: Rc<Context>,
    #[cfg(feature = "gpu")]
    gpu: crate::gpu::SharedGpu,
}

impl Surfaces {
    pub(crate) fn new(display: OwnedDisplayHandle) -> Result<Self, PlatformError> {
        let context = Context::new(display).map_err(|e| PlatformError::Surface(e.to_string()))?;
        Ok(Self {
            context: Rc::new(context),
            #[cfg(feature = "gpu")]
            gpu: crate::gpu::SharedGpu::default(),
        })
    }

    /// The presenter of a new window. A GPU window without a usable GPU gets
    /// the CPU tier.
    pub(crate) fn presenter(
        &self,
        window: &Arc<Window>,
        mode: RenderMode,
    ) -> Result<Presenter, PlatformError> {
        #[cfg(feature = "gpu")]
        {
            let mode = crate::gpu::mode_override().unwrap_or(mode);
            if mode == RenderMode::LowCpu
                && let Some(output) = crate::gpu::GpuOutput::open(&self.gpu, window)
            {
                return Ok(self.with(Tier::Gpu(Box::new(output))));
            }
            let mut presenter = self.cpu(window)?;
            if mode == RenderMode::Auto {
                presenter.promotion = Some(self.gpu.clone());
            }
            Ok(presenter)
        }
        #[cfg(not(feature = "gpu"))]
        {
            let _ = mode;
            self.cpu(window)
        }
    }

    fn cpu(&self, window: &Arc<Window>) -> Result<Presenter, PlatformError> {
        let output = CpuOutput::new(&self.context, window)?;
        Ok(self.with(Tier::Cpu(Box::new(output))))
    }

    fn with(&self, tier: Tier) -> Presenter {
        Presenter {
            tracker: DamageTracker::new(),
            tier,
            #[cfg(feature = "gpu")]
            context: Rc::clone(&self.context),
            #[cfg(feature = "gpu")]
            promotion: None,
        }
    }
}

/// One window's renderer and the memory of what it last drew.
pub(crate) struct Presenter {
    tracker: DamageTracker,
    tier: Tier,
    /// To make a window buffer when the tiers change.
    #[cfg(feature = "gpu")]
    context: Rc<Context>,
    /// Set while an [`RenderMode::Auto`] window may still move to the GPU.
    #[cfg(feature = "gpu")]
    promotion: Option<crate::gpu::SharedGpu>,
}

enum Tier {
    /// Gone only while one tier replaces the other.
    #[cfg(feature = "gpu")]
    None,
    Cpu(Box<CpuOutput>),
    #[cfg(feature = "gpu")]
    Gpu(Box<crate::gpu::GpuOutput>),
}

impl Presenter {
    /// Draws what changed in `frame` and shows it. `full` draws everything,
    /// for a first frame or after the system discarded the window's contents.
    pub(crate) fn draw(&mut self, window: &Arc<Window>, frame: Frame<'_>, full: bool) -> Drawn {
        let Frame { scene, glyphs } = frame;
        let size = window.inner_size();
        if let Err(mismatch) = check_size(scene.size, (size.width, size.height)) {
            return mismatch;
        }
        #[cfg(feature = "gpu")]
        if !self.promote(window, scene) {
            return Drawn::CpuUnavailable;
        }
        let (drawn, unchanged) = match &mut self.tier {
            Tier::Cpu(cpu) => {
                let update = self.tracker.update_scrolling(scene);
                let unchanged =
                    update.is_none() || (full && update.changed().rects(scene.size).len() == 0);
                let update = if unchanged {
                    Update::repaint(Damage::None)
                } else {
                    update
                };
                (cpu.draw(window, scene, glyphs, &update, full), unchanged)
            }
            #[cfg(feature = "gpu")]
            Tier::Gpu(gpu) => {
                let update = self.tracker.update_scrolling(scene);
                // An invalidation outside the drawable area has no new pixels to submit.
                let unchanged = update.changed().rects(scene.size).len() == 0;
                let update = if unchanged {
                    Update::repaint(Damage::None)
                } else {
                    update
                };
                let drawn = match gpu.draw(window, scene, glyphs, &update, full) {
                    Some(drawn) => drawn,
                    None => self.fall_back(window, scene, glyphs),
                };
                if unchanged && drawn.submitted() {
                    (Drawn::Restored, true)
                } else {
                    (drawn, unchanged)
                }
            }
            #[cfg(feature = "gpu")]
            Tier::None => (self.recover_cpu(window, scene, glyphs), false),
        };
        // A failed draw of changed content leaves the buffers behind the
        // tracker. A failed expose still restores the same scene on retry.
        if !unchanged
            && matches!(
                drawn,
                Drawn::Failed | Drawn::Later(_) | Drawn::SizeMismatch(_)
            )
        {
            self.tracker = DamageTracker::new();
        }
        drawn
    }

    /// Releases caches and pooled buffers; the next frame rebuilds them.
    pub(crate) fn trim(&mut self) {
        match &mut self.tier {
            Tier::Cpu(cpu) => cpu.renderer.trim(),
            #[cfg(feature = "gpu")]
            Tier::Gpu(gpu) => gpu.trim(),
            #[cfg(feature = "gpu")]
            Tier::None => {}
        }
        release_freed_heap_pages();
    }

    /// Whether the window will not move to the graphics card any more.
    #[cfg(all(feature = "gpu", feature = "3d"))]
    pub(crate) fn stays(&self) -> bool {
        self.promotion.is_none()
    }

    /// Moves an `Auto` window to the GPU once it shows a shader that only the
    /// GPU can run. Returns `false` if neither tier could be created.
    #[cfg(feature = "gpu")]
    fn promote(&mut self, window: &Arc<Window>, scene: &Scene) -> bool {
        if self.promotion.is_none() || !crate::gpu::needs_gpu(scene) {
            return true;
        }
        // One attempt: without a GPU the window stays as it is.
        let Some(shared) = self.promotion.take() else {
            return true;
        };
        let Tier::Cpu(cpu) = std::mem::replace(&mut self.tier, Tier::None) else {
            return true;
        };
        // The window buffer must be gone before a swapchain takes the window.
        drop(cpu);
        let ready = match crate::gpu::GpuOutput::open(&shared, window) {
            Some(gpu) => {
                self.tier = Tier::Gpu(Box::new(gpu));
                true
            }
            None => match CpuOutput::new(&self.context, window) {
                Ok(cpu) => {
                    self.tier = Tier::Cpu(Box::new(cpu));
                    true
                }
                Err(_) => false,
            },
        };
        self.tracker = DamageTracker::new();
        ready
    }

    /// Replaces a GPU tier that stopped working, and draws with the CPU.
    #[cfg(feature = "gpu")]
    fn fall_back(
        &mut self,
        window: &Arc<Window>,
        scene: &Scene,
        glyphs: &mut dyn GlyphSource,
    ) -> Drawn {
        let Tier::Gpu(gpu) = std::mem::replace(&mut self.tier, Tier::None) else {
            return Drawn::CpuUnavailable;
        };
        drop(gpu);
        self.recover_cpu(window, scene, glyphs)
    }

    /// Tries to create a CPU window buffer after leaving the GPU tier (or a
    /// failed promotion) and draws the complete scene on success.
    #[cfg(feature = "gpu")]
    fn recover_cpu(
        &mut self,
        window: &Arc<Window>,
        scene: &Scene,
        glyphs: &mut dyn GlyphSource,
    ) -> Drawn {
        let Ok(mut cpu) = CpuOutput::new(&self.context, window) else {
            return Drawn::CpuUnavailable;
        };
        let drawn = cpu.draw(window, scene, glyphs, &Update::repaint(Damage::Full), true);
        self.tier = Tier::Cpu(Box::new(cpu));
        drawn
    }
}

/// The CPU tier's window buffer.
struct CpuOutput {
    surface: softbuffer::Surface<OwnedDisplayHandle, Arc<Window>>,
    renderer: CpuRenderer,
    ring: DamageRing,
    size: (u32, u32),
}

impl CpuOutput {
    fn new(context: &Context, window: &Arc<Window>) -> Result<Self, PlatformError> {
        let surface = softbuffer::Surface::new(context, Arc::clone(window))
            .map_err(|e| PlatformError::Surface(e.to_string()))?;
        Ok(Self {
            surface,
            renderer: CpuRenderer::default(),
            ring: DamageRing::default(),
            size: (0, 0),
        })
    }

    fn resize(&mut self, width: u32, height: u32) -> bool {
        if self.size == (width, height) {
            return true;
        }
        let (Some(w), Some(h)) = (NonZeroU32::new(width), NonZeroU32::new(height)) else {
            return false;
        };
        if self.surface.resize(w, h).is_err() {
            return false;
        }
        self.size = (width, height);
        self.ring.clear();
        true
    }

    /// Renders straight into the `softbuffer` buffer, honoring its age.
    fn draw(
        &mut self,
        window: &Window,
        scene: &Scene,
        glyphs: &mut dyn GlyphSource,
        update: &Update,
        full: bool,
    ) -> Drawn {
        // A newly installed CPU tier also takes its size from the validated scene.
        let (width, height) = scene.size;
        if !self.resize(width, height) {
            return Drawn::Failed;
        }
        if !full && update.is_none() {
            return Drawn::Unchanged;
        }
        let Ok(mut buffer) = self.surface.buffer_mut() else {
            return Drawn::Failed;
        };
        let (width, height) = (buffer.width().get(), buffer.height().get());
        if check_size(scene.size, (width, height)).is_err() {
            self.size = (0, 0);
            return Drawn::SizeMismatch((width, height));
        }
        let Some(mut plan) = self
            .ring
            .plan_window(buffer.age(), update, width, height, full)
        else {
            return Drawn::Unchanged;
        };
        let mut target = Target::new(&mut buffer, width, height);
        if plan.moved.is_some_and(|moved| !shift(&mut target, &moved)) {
            plan.render = Damage::Full;
        }
        if !plan.render.is_none() {
            self.renderer
                .render(scene, &plan.render, glyphs, &mut target);
        }
        let presented = match plan.present {
            Damage::None => return Drawn::Unchanged,
            Damage::Full => {
                window.pre_present_notify();
                buffer.present()
            }
            Damage::Rects(_) => {
                let rects: Vec<softbuffer::Rect> = plan
                    .present
                    .rects((width, height))
                    .filter_map(|r| {
                        Some(softbuffer::Rect {
                            x: r.x.max(0) as u32,
                            y: r.y.max(0) as u32,
                            width: NonZeroU32::new(r.width.max(0) as u32)?,
                            height: NonZeroU32::new(r.height.max(0) as u32)?,
                        })
                    })
                    .collect();
                if rects.is_empty() {
                    return Drawn::Unchanged;
                }
                window.pre_present_notify();
                buffer.present_with_damage(&rects)
            }
        };
        if presented.is_err() {
            self.ring.clear();
            return Drawn::Failed;
        }
        self.ring.record(plan.recorded);
        if update.is_none() {
            Drawn::Restored
        } else {
            Drawn::Presented(PresentBackend::Cpu)
        }
    }
}

/// Asks glibc to give freed pages back to the system.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn release_freed_heap_pages() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> std::ffi::c_int;
    }
    // SAFETY: `malloc_trim(0)` is safe to call from any thread on glibc to release free arena pages.
    unsafe {
        malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn release_freed_heap_pages() {}

#[cfg(test)]
#[test]
fn mismatched_scene_is_never_submitted_and_retries_at_the_right_size() {
    use crate::scheduler::{WindowAction, WindowScheduler};
    use std::time::Instant;

    let mut sched = WindowScheduler::default();
    let now = Instant::now();
    let surface = (120, 80);
    let mismatch = check_size((110, 75), surface).expect_err("stale scene");
    sched.finish_draw(now, mismatch);
    assert!(!mismatch.submitted());
    assert!(!sched.first_frame_presented);
    assert!(sched.full_redraw);
    let retry = now + sched.refresh_interval;
    assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(retry));
    assert!(sched.due_this_turn(retry));
    assert!(check_size(surface, surface).is_ok());
    sched.finish_draw(retry, Drawn::Presented(PresentBackend::Cpu));
    assert!(sched.first_frame_presented);
    assert!(!sched.due_this_turn(retry));
}

#[cfg(all(test, feature = "gpu"))]
mod tests {
    use super::*;
    use mara_scene::{Op, RectOp, Shape};
    use mara_types::{Color, Rect};

    struct NoGlyphs;

    impl GlyphSource for NoGlyphs {
        fn rasterize(&mut self, _key: &mara_scene::GlyphKey) -> Option<mara_scene::GlyphBitmap> {
            None
        }
    }

    fn render_cpu_frame(
        renderer: &mut CpuRenderer,
        ring: &mut DamageRing,
        scene: &Scene,
        damage: &Damage,
        full: bool,
        buf: &mut [u32],
    ) {
        let (w, h) = scene.size;
        let plan = ring.plan(0, damage, w, h, full).expect("plan");
        let mut target = Target::new(buf, w, h);
        renderer.render(scene, &plan.render, &mut NoGlyphs, &mut target);
        ring.record(plan.recorded);
    }

    #[test]
    fn simulated_gpu_loss_produces_complete_first_cpu_frame() {
        let size = (64, 48);
        let bg = Color::hex(0x112233);
        let card = Color::hex(0x33aa55);
        let badge_v1 = Color::hex(0x555555);
        let badge_v2 = Color::hex(0xee4422);

        let make_scene = |badge: Color| {
            let mut s = Scene::new(size, bg);
            s.push(Op::Rect(RectOp::new(
                Shape::rect(Rect::new(4.0, 4.0, 32.0, 32.0)),
                card,
            )));
            s.push(Op::Rect(RectOp::new(
                Shape::rect(Rect::new(44.0, 10.0, 12.0, 12.0)),
                badge,
            )));
            s
        };

        // Frame 1 succeeded on the GPU tier, so the damage tracker already knows it.
        let mut tracker = DamageTracker::new();
        let frame1 = make_scene(badge_v1);
        let _ = tracker.update(&frame1);

        // Frame 2 only changes the 12x12 badge, then the GPU fails ATTEMPTS times.
        let frame2 = make_scene(badge_v2);
        let partial = tracker.update(&frame2);
        assert!(
            matches!(partial, Damage::Rects(_)),
            "expected partial damage before loss, got {partial:?}"
        );
        assert!(crate::gpu::next_after_failure(1).is_some());
        assert!(crate::gpu::next_after_failure(2).is_some());
        assert_eq!(crate::gpu::next_after_failure(3), None);

        // On fallback, the fresh CPU output buffer starts empty (garbage/zeroed)
        // and Presenter::fall_back draws Damage::Full with full = true and resets tracker.
        let mut actual = vec![0xdead_beef_u32; (size.0 * size.1) as usize];
        let mut cpu = CpuRenderer::new();
        let mut ring = DamageRing::default();
        render_cpu_frame(
            &mut cpu,
            &mut ring,
            &frame2,
            &Damage::Full,
            true,
            &mut actual,
        );

        let mut expected = vec![0u32; (size.0 * size.1) as usize];
        let mut ref_cpu = CpuRenderer::new();
        let mut ref_target = Target::new(&mut expected, size.0, size.1);
        ref_cpu.render(&frame2, &Damage::Full, &mut NoGlyphs, &mut ref_target);

        assert_eq!(actual, expected);
        assert_eq!(actual[0], bg.to_premul_bgra8());
        assert_eq!(actual[10 * 64 + 10], card.to_premul_bgra8());
        assert_eq!(actual[14 * 64 + 48], badge_v2.to_premul_bgra8());
    }
}
