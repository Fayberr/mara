use crate::options::WindowId;
use crate::presenter::Drawn;
use std::fmt;
use std::rc::Rc;
use std::time::Instant;

/// The renderer that submitted a window's frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentBackend {
    /// Software renderer.
    Cpu,
    /// GPU rendering tier.
    Gpu,
}

/// Timing for a frame handed to the OS. The display can show it later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FramePresented {
    /// The window that submitted the frame.
    pub window_id: WindowId,
    /// The number of new frames submitted by this window, starting at one.
    pub frame_number: u64,
    /// The renderer that actually submitted the frame, including after fallback.
    pub backend: PresentBackend,
    /// The instant before building and rendering the frame.
    pub started_at: Instant,
    /// The instant the submission returned successfully.
    pub submitted_at: Instant,
}

/// A UI-thread callback carried from the facade's window builder to the runner.
#[doc(hidden)]
#[derive(Clone)]
pub struct AfterPresentCallback(Rc<dyn Fn(FramePresented)>);

impl fmt::Debug for AfterPresentCallback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AfterPresentCallback")
            .finish_non_exhaustive()
    }
}

impl AfterPresentCallback {
    /// Wraps a callback owned by a window and its cloned builders.
    pub fn new(callback: impl Fn(FramePresented) + 'static) -> Self {
        Self(Rc::new(callback))
    }
}

pub(crate) struct PresentObserver {
    callback: AfterPresentCallback,
    window_id: WindowId,
    frame_number: u64,
}

impl PresentObserver {
    pub(crate) fn new(window_id: WindowId, callback: AfterPresentCallback) -> Self {
        Self {
            callback,
            window_id,
            frame_number: 0,
        }
    }
}

/// Keep the untimed path to a single test of the optional listener. Finish the
/// frame and its scheduler updates before running any application code.
pub(crate) fn draw<S>(
    observer: Option<PresentObserver>,
    state: &mut S,
    mut clock: impl FnMut() -> Instant,
    paint: impl FnOnce(&mut S) -> Drawn,
    finish: impl FnOnce(&mut S, Drawn),
) -> Option<PresentObserver> {
    let Some(mut observer) = observer else {
        let drawn = paint(state);
        finish(state, drawn);
        return None;
    };

    let started_at = clock();
    let drawn = paint(state);
    let frame = if let Drawn::Presented(backend) = drawn {
        observer.frame_number += 1;
        Some(FramePresented {
            window_id: observer.window_id,
            frame_number: observer.frame_number,
            backend,
            started_at,
            submitted_at: clock(),
        })
    } else {
        None
    };
    finish(state, drawn);
    if let Some(frame) = frame {
        (observer.callback.0)(frame);
    }
    Some(observer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::time::Duration;

    #[test]
    fn no_listener_reads_no_clock() {
        let mut finished = false;
        let observer = draw(
            None,
            &mut finished,
            || panic!("the unobserved draw called the clock"),
            |_| Drawn::Presented(PresentBackend::Cpu),
            |finished, _| *finished = true,
        );
        assert!(observer.is_none());
        assert!(finished);
    }

    #[test]
    fn observes_only_new_submissions_with_actual_times_after_finishing() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let finished = Rc::new(Cell::new(false));
        let callback = AfterPresentCallback::new({
            let seen = seen.clone();
            let finished = finished.clone();
            move |frame| {
                assert!(finished.get());
                seen.borrow_mut().push(frame);
            }
        });
        let mut observer = Some(PresentObserver::new(WindowId(7), callback));
        let start = Instant::now();
        let elapsed = Duration::from_millis(2);
        let mut now = start;
        let mut run = |observer, result| {
            finished.set(false);
            draw(
                observer,
                &mut (),
                || {
                    let at = now;
                    now += elapsed;
                    at
                },
                |_| result,
                |_, _| finished.set(true),
            )
        };
        for result in [
            Drawn::Failed,
            Drawn::SizeMismatch((20, 10)),
            Drawn::Later(elapsed),
            Drawn::Unchanged,
            Drawn::Restored,
        ] {
            observer = run(observer, result);
        }
        assert!(seen.borrow().is_empty());
        observer = run(observer, Drawn::Presented(PresentBackend::Gpu));
        let _ = run(observer, Drawn::Presented(PresentBackend::Cpu));
        assert_eq!(
            &*seen.borrow(),
            &[
                FramePresented {
                    window_id: WindowId(7),
                    frame_number: 1,
                    backend: PresentBackend::Gpu,
                    started_at: start + elapsed * 5,
                    submitted_at: start + elapsed * 6,
                },
                FramePresented {
                    window_id: WindowId(7),
                    frame_number: 2,
                    backend: PresentBackend::Cpu,
                    started_at: start + elapsed * 7,
                    submitted_at: start + elapsed * 8,
                },
            ]
        );
    }
}
