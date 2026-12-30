use crate::presenter::Drawn;
use mara_scene::host::Wakeup;
use mara_types::Point;
use std::time::{Duration, Instant};

/// Default frame interval when the OS does not report a monitor refresh rate (60 Hz).
pub const DEFAULT_REFRESH_INTERVAL: Duration = Duration::from_nanos(16_666_667);
/// How long a window stays idle before renderer caches and scratch pools are trimmed.
pub const IDLE_TRIM_DELAY: Duration = Duration::from_secs(2);
const MAX_RESIZE_WAIT: Duration = Duration::from_millis(50);
const MAX_RETRY_BACKOFF: Duration = Duration::from_millis(500);
const MAX_SIZE_MISMATCH_BEFORE_SHOW: u32 = 3;
const MAX_CPU_RECOVERY_ATTEMPTS: u32 = 5;

/// Side effects the runner should perform after finishing a draw attempt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DrawOutcome {
    pub(crate) show_window: bool,
    pub(crate) log_size_mismatch: bool,
    pub(crate) log_cpu_unavailable: bool,
}

fn retry_backoff(refresh: Duration, doubling_step: u32) -> Duration {
    let shift = doubling_step.min(16);
    refresh.saturating_mul(1u32 << shift).min(MAX_RETRY_BACKOFF)
}

/// Per-window frame scheduling and pointer-move coalescing state.
#[derive(Clone, Debug)]
pub struct WindowScheduler {
    pub wakeup: Wakeup,
    pub needs_redraw: bool,
    pub occluded: bool,
    pub minimized: bool,
    pub first_frame_presented: bool,
    pub last_present: Option<Instant>,
    pub refresh_interval: Duration,
    idle_since: Option<Instant>,
    trimmed: bool,
    pending_move: Option<Point>,
    last_unpresented: Option<Instant>,
    /// When a frame the screen did not take is due again. Kept apart from
    /// `wakeup`, so a hidden window still counts as idle and trims its caches.
    retry: Option<Instant>,
    first_undrawn_resize: Option<Instant>,
    size_mismatch_surface: Option<(u32, u32)>,
    size_mismatch_count: u32,
    size_mismatch_logged: bool,
    cpu_recovery_attempts: u32,
    cpu_recovery_exhausted: bool,
    cpu_recovery_logged: bool,
    pub(crate) physical_size: (u32, u32),
    pub(crate) full_redraw: bool,
    pub(crate) resize_layout_pending: bool,
    pub(crate) drew_this_turn: bool,
}

impl Default for WindowScheduler {
    fn default() -> Self {
        Self::new(DEFAULT_REFRESH_INTERVAL)
    }
}

/// What the event loop should do for one window at `now`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAction {
    /// Nothing to draw and no timer needed.
    Idle,
    /// Draw immediately.
    DrawNow,
    /// Sleep until this instant before drawing.
    WaitUntil(Instant),
}

/// Aggregate event-loop wait policy across all open windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopWait {
    Wait,
    WaitUntil(Instant),
}

impl WindowScheduler {
    /// Creates a new scheduler with the given display refresh interval.
    pub fn new(refresh_interval: Duration) -> Self {
        Self {
            wakeup: Wakeup::Idle,
            needs_redraw: true,
            occluded: false,
            minimized: false,
            first_frame_presented: false,
            last_present: None,
            refresh_interval: refresh_interval.max(Duration::from_millis(1)),
            idle_since: None,
            trimmed: false,
            pending_move: None,
            last_unpresented: None,
            retry: None,
            first_undrawn_resize: None,
            size_mismatch_surface: None,
            size_mismatch_count: 0,
            size_mismatch_logged: false,
            cpu_recovery_attempts: 0,
            cpu_recovery_exhausted: false,
            cpu_recovery_logged: false,
            physical_size: (0, 0),
            full_redraw: false,
            resize_layout_pending: false,
            drew_this_turn: false,
        }
    }

    /// Updates idle-trim tracking after a frame finishes or wakeup changes.
    pub fn update_idle_state(&mut self, now: Instant) {
        let is_idle = !self.needs_redraw && matches!(self.wakeup, Wakeup::Idle);
        if is_idle {
            if self.idle_since.is_none() {
                self.idle_since = Some(now);
                self.trimmed = false;
            }
        } else {
            self.idle_since = None;
            self.trimmed = false;
        }
    }

    /// Returns the instant when the idle cache trim should run, if scheduled.
    pub fn trim_deadline(&self) -> Option<Instant> {
        if self.trimmed
            || self.cpu_recovery_exhausted
            || self.needs_redraw
            || !matches!(self.wakeup, Wakeup::Idle)
        {
            return None;
        }
        self.idle_since.map(|t| t + IDLE_TRIM_DELAY)
    }

    /// Returns `true` once if the idle trim delay has elapsed and caches should be trimmed now.
    pub fn take_due_trim(&mut self, now: Instant) -> bool {
        if let Some(deadline) = self.trim_deadline()
            && now >= deadline
        {
            self.trimmed = true;
            return true;
        }
        false
    }

    /// Converts a monitor refresh rate in millihertz into a frame interval.
    pub fn refresh_interval_from_mhz(refresh_mhz: Option<u32>) -> Duration {
        match refresh_mhz {
            Some(mhz) if mhz >= 1_000 => Duration::from_secs_f64(1_000.0 / f64::from(mhz)),
            _ => DEFAULT_REFRESH_INTERVAL,
        }
    }

    /// Returns true while drawing is suppressed because no part of the window is visible.
    pub fn is_hidden_from_compositor(&self) -> bool {
        self.occluded || self.minimized
    }

    /// Coalesces a pointer move. Only the latest position is emitted before the next flush.
    pub fn queue_move(&mut self, position: Point) {
        self.pending_move = Some(position);
    }

    /// Forgets the coalesced move if it went to `position`: it was the
    /// system's echo of a touch there.
    pub fn drop_move_at(&mut self, position: Point) {
        if self.pending_move == Some(position) {
            self.pending_move = None;
        }
    }

    /// Takes the coalesced pointer move, if any.
    pub fn take_pending_move(&mut self) -> Option<Point> {
        self.pending_move.take()
    }

    fn reset_size_mismatch(&mut self) {
        self.size_mismatch_surface = None;
        self.size_mismatch_count = 0;
        self.size_mismatch_logged = false;
    }

    /// Keep input at the latest delivered geometry, independently of when we draw.
    pub(crate) fn resized(&mut self, size: (u32, u32), synchronous: bool) -> bool {
        if self.physical_size != size {
            self.resize_layout_pending = true;
            self.reset_size_mismatch();
        }
        self.physical_size = size;
        self.restore();
        synchronous
    }

    /// Records the first mismatch at `surface` and asks the caller to redeliver
    /// the current size and retry right away (covering synchronous modal loops).
    pub(crate) fn prepare_size_mismatch_retry(&mut self, surface: (u32, u32)) -> bool {
        if self.size_mismatch_surface != Some(surface) {
            self.size_mismatch_surface = Some(surface);
            self.size_mismatch_count = 0;
            self.size_mismatch_logged = false;
        }
        if self.size_mismatch_count == 0 {
            self.size_mismatch_count = 1;
            self.full_redraw = true;
            return true;
        }
        false
    }

    pub(crate) fn restore(&mut self) {
        self.full_redraw = true;
        self.needs_redraw = true;
    }

    pub(crate) fn resize_event(
        &mut self,
        size: (u32, u32),
        synchronous: bool,
        now: Instant,
    ) -> bool {
        self.resized(size, synchronous);
        // X11 may keep draining configure events without ever reaching about_to_wait.
        let first = *self.first_undrawn_resize.get_or_insert(now);
        synchronous || now.duration_since(first) > MAX_RESIZE_WAIT
    }

    pub(crate) fn due_this_turn(&self, now: Instant) -> bool {
        !self.drew_this_turn && self.evaluate(now) == WindowAction::DrawNow
    }

    /// Records that a frame was presented at `now`.
    pub fn mark_presented(&mut self, now: Instant) {
        let at = self.frame_time(now);
        self.first_frame_presented = true;
        self.needs_redraw = false;
        self.full_redraw = false;
        self.last_present = Some(at);
        self.last_unpresented = None;
        self.update_idle_state(now);
    }

    fn frame_time(&self, now: Instant) -> Instant {
        match self.last_frame_time() {
            Some(prev) if self.wakeup == Wakeup::NextFrame => {
                // Keep cadence aligned to refresh boundaries without burst catch-up.
                let next = prev + self.refresh_interval;
                if next <= now && now.duration_since(next) < self.refresh_interval {
                    next
                } else {
                    now
                }
            }
            _ => now,
        }
    }

    fn last_frame_time(&self) -> Option<Instant> {
        self.last_unpresented.or(self.last_present)
    }

    /// Draws again at `at`, for a frame the screen could not take.
    pub(crate) fn retry_at(&mut self, at: Instant) {
        self.retry = Some(at);
    }

    /// Updates the scheduler after content completed a frame.
    pub(crate) fn finish_frame(&mut self, now: Instant, presented: bool) {
        self.retry = None;
        self.first_undrawn_resize = None;
        if presented {
            self.mark_presented(now);
        } else {
            self.needs_redraw = false;
            self.last_unpresented = Some(self.frame_time(now));
            self.update_idle_state(now);
        }
    }

    /// Retry after a paced delay, even if content has no work of its own.
    #[cfg(test)]
    pub(crate) fn finish_draw(&mut self, now: Instant, drawn: Drawn) -> DrawOutcome {
        self.finish_draw_with_clock(now, drawn, &mut || now)
    }

    /// Updates frame cadence and idle state from the pre-render `now`, and reads
    /// `end_clock` only when scheduling a retry backoff after an attempt finishes.
    pub(crate) fn finish_draw_with_clock(
        &mut self,
        now: Instant,
        drawn: Drawn,
        end_clock: &mut dyn FnMut() -> Instant,
    ) -> DrawOutcome {
        self.finish_frame(now, drawn.submitted());
        let mut outcome = DrawOutcome::default();
        match drawn {
            Drawn::Presented(_) | Drawn::Restored | Drawn::Unchanged => {
                self.reset_size_mismatch();
                self.cpu_recovery_attempts = 0;
                self.cpu_recovery_exhausted = false;
                self.cpu_recovery_logged = false;
            }
            Drawn::Later(delay) => self.retry_at(now + delay),
            Drawn::SizeMismatch(surface) => {
                if self.size_mismatch_surface != Some(surface) {
                    self.size_mismatch_surface = Some(surface);
                    self.size_mismatch_count = 0;
                    self.size_mismatch_logged = false;
                }
                self.size_mismatch_count = self.size_mismatch_count.saturating_add(1);
                self.full_redraw = true;
                let step = self.size_mismatch_count.saturating_sub(2);
                self.retry_at(end_clock() + retry_backoff(self.refresh_interval, step));
                if self.size_mismatch_count >= MAX_SIZE_MISMATCH_BEFORE_SHOW {
                    outcome.show_window = true;
                    if !self.size_mismatch_logged {
                        self.size_mismatch_logged = true;
                        outcome.log_size_mismatch = true;
                    }
                }
            }
            Drawn::CpuUnavailable => {
                if self.cpu_recovery_attempts < MAX_CPU_RECOVERY_ATTEMPTS {
                    let delay = retry_backoff(self.refresh_interval, self.cpu_recovery_attempts);
                    self.cpu_recovery_attempts += 1;
                    self.full_redraw = true;
                    self.retry_at(end_clock() + delay);
                } else {
                    self.full_redraw = false;
                    self.cpu_recovery_exhausted = true;
                    if !self.cpu_recovery_logged {
                        self.cpu_recovery_logged = true;
                        outcome.log_cpu_unavailable = true;
                    }
                }
            }
            Drawn::Failed => {
                self.full_redraw = true;
                self.retry_at(now + self.refresh_interval);
            }
        }
        outcome
    }

    /// Computes what the event loop should do for this window at `now`.
    pub fn evaluate(&self, now: Instant) -> WindowAction {
        if self.is_hidden_from_compositor() {
            return WindowAction::Idle;
        }
        if self.cpu_recovery_exhausted {
            // Only a subsequent resize or expose (`full_redraw` + `needs_redraw`) tries once more.
            return if self.full_redraw && self.needs_redraw {
                WindowAction::DrawNow
            } else {
                WindowAction::Idle
            };
        }
        if (self.cpu_recovery_attempts > 0 || self.size_mismatch_count > 0)
            && let Some(at) = self.retry
        {
            return if at <= now {
                WindowAction::DrawNow
            } else {
                WindowAction::WaitUntil(at)
            };
        }
        if self.needs_redraw || self.retry.is_some_and(|at| at <= now) {
            return WindowAction::DrawNow;
        }
        let action = match self.wakeup {
            Wakeup::Idle => WindowAction::Idle,
            Wakeup::At(deadline) => {
                if deadline <= now {
                    WindowAction::DrawNow
                } else {
                    WindowAction::WaitUntil(deadline)
                }
            }
            Wakeup::NextFrame => match self.last_frame_time() {
                None => WindowAction::DrawNow,
                Some(last) => {
                    let due = last + self.refresh_interval;
                    if due <= now {
                        WindowAction::DrawNow
                    } else {
                        WindowAction::WaitUntil(due)
                    }
                }
            },
        };
        match (action, self.retry) {
            (WindowAction::Idle, Some(at)) => WindowAction::WaitUntil(at),
            (WindowAction::WaitUntil(due), Some(at)) => WindowAction::WaitUntil(due.min(at)),
            _ => action,
        }
    }
}

/// Combines per-window actions into one `ControlFlow` wait decision.
pub fn combine_wait<'a>(
    schedulers: impl IntoIterator<Item = &'a WindowScheduler>,
    now: Instant,
) -> LoopWait {
    let mut earliest: Option<Instant> = None;
    for sched in schedulers {
        match sched.evaluate(now) {
            WindowAction::Idle => {}
            WindowAction::DrawNow => return LoopWait::WaitUntil(now),
            WindowAction::WaitUntil(t) => {
                earliest = Some(earliest.map_or(t, |cur| cur.min(t)));
            }
        }
        if let Some(trim_at) = sched.trim_deadline() {
            earliest = Some(earliest.map_or(trim_at, |cur| cur.min(trim_at)));
        }
    }
    match earliest {
        Some(t) => LoopWait::WaitUntil(t),
        None => LoopWait::Wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_unavailable_backs_off_five_times_logs_once_and_stops_waking() {
        let interval = Duration::from_millis(16);
        let max_backoff = Duration::from_millis(500);
        let mut sched = WindowScheduler::new(interval);
        sched.wakeup = Wakeup::NextFrame;
        let mut now = Instant::now();
        sched.wakeup = Wakeup::NextFrame;

        // Initial failure plus 4 more retries schedule 5 backed-off attempts total.
        let mut expected = interval;
        for attempt in 0..5 {
            let out = sched.finish_draw(now, Drawn::CpuUnavailable);
            assert!(
                !out.log_cpu_unavailable,
                "should not log on retry {attempt}"
            );
            let clamped = expected.min(max_backoff);
            assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(now + clamped));
            now += clamped;
            expected = expected.saturating_mul(2);
        }

        // After 5 retries fail, log once and stop waking up even with NextFrame.
        let out = sched.finish_draw(now, Drawn::CpuUnavailable);
        assert!(out.log_cpu_unavailable);
        assert_eq!(sched.evaluate(now), WindowAction::Idle);
        assert_eq!(combine_wait([&sched], now), LoopWait::Wait);

        // An unrelated redraw request does not wake it.
        sched.needs_redraw = true;
        assert_eq!(sched.evaluate(now), WindowAction::Idle);

        // A later resize or expose may try once more, without logging again or restarting retries.
        sched.restore();
        assert_eq!(sched.evaluate(now), WindowAction::DrawNow);
        let out = sched.finish_draw(now, Drawn::CpuUnavailable);
        assert!(!out.log_cpu_unavailable);
        assert_eq!(sched.evaluate(now), WindowAction::Idle);

        // A later resize that succeeds resets the recovery state.
        assert!(!sched.resized((300, 200), false));
        assert_eq!(sched.evaluate(now), WindowAction::DrawNow);
        let out = sched.finish_draw(now, Drawn::Presented(crate::PresentBackend::Cpu));
        assert!(!out.log_cpu_unavailable);
        assert!(
            !sched
                .finish_draw(now, Drawn::CpuUnavailable)
                .log_cpu_unavailable
        );
        assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(now + interval));
    }

    #[test]
    fn size_mismatch_first_retries_immediately_then_shows_and_logs_once_on_third() {
        let interval = Duration::from_millis(16);
        let mut sched = WindowScheduler::new(interval);
        sched.wakeup = Wakeup::NextFrame;
        let mut now = Instant::now();
        let surface = (200, 100);

        // First mismatch triggers immediate redelivery and retry.
        assert!(sched.prepare_size_mismatch_retry(surface));
        assert!(!sched.prepare_size_mismatch_retry(surface));
        // If that immediate retry still mismatches, back off 1x refresh.
        let out2 = sched.finish_draw(now, Drawn::SizeMismatch(surface));
        assert!(!out2.show_window);
        assert!(!out2.log_size_mismatch);
        assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(now + interval));
        // Third failure shows window, logs once, and doubles backoff to 2x refresh.
        now += interval;
        let out3 = sched.finish_draw(now, Drawn::SizeMismatch(surface));
        assert!(out3.show_window);
        assert!(out3.log_size_mismatch);
        assert_eq!(
            sched.evaluate(now),
            WindowAction::WaitUntil(now + interval * 2)
        );
        // Fourth failure does not log a second time.
        now += interval * 2;
        let out4 = sched.finish_draw(now, Drawn::SizeMismatch(surface));
        assert!(out4.show_window);
        assert!(!out4.log_size_mismatch);
        assert_eq!(
            sched.evaluate(now),
            WindowAction::WaitUntil(now + interval * 4)
        );
        // A different size resets so the next mismatch may retry immediately again.
        assert!(!sched.resized((240, 120), false));
        assert!(sched.prepare_size_mismatch_retry((240, 120)));
    }

    #[test]
    fn size_mismatch_backs_off_up_to_500ms_and_resets_on_size_change() {
        let interval = Duration::from_millis(16);
        let max_backoff = Duration::from_millis(500);
        let mut sched = WindowScheduler::new(interval);
        sched.wakeup = Wakeup::NextFrame;
        let mut now = Instant::now();
        let surface = (200, 100);

        // Attempt 1 (if deferred via finish_draw) waits 1x refresh.
        sched.finish_draw(now, Drawn::SizeMismatch(surface));
        assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(now + interval));
        // Attempt 2 waits 1x refresh (the first backoff after the immediate retry).
        now += interval;
        sched.finish_draw(now, Drawn::SizeMismatch(surface));
        assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(now + interval));
        // Attempt 3 doubles to 2x refresh.
        now += interval;
        sched.finish_draw(now, Drawn::SizeMismatch(surface));
        assert_eq!(
            sched.evaluate(now),
            WindowAction::WaitUntil(now + interval * 2)
        );
        // Subsequent attempts double until capped at 500 ms.
        let mut expected = interval * 4;
        for _ in 0..8 {
            now += Duration::from_millis(30);
            let clamped = expected.min(max_backoff);
            sched.finish_draw(now, Drawn::SizeMismatch(surface));
            assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(now + clamped));
            expected = expected.saturating_mul(2);
        }

        // A real size change resets the backoff.
        let changed = (210, 100);
        assert!(!sched.resized(changed, false));
        sched.finish_draw(now, Drawn::SizeMismatch(changed));
        assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(now + interval));
    }

    #[test]
    fn continuous_resizes_draw_after_fifty_ms_and_restart_the_clock() {
        let start = Instant::now();
        let mut sched = WindowScheduler::default();
        for ms in 0..=50 {
            assert!(!sched.resize_event(
                (100 + ms, 80),
                false,
                start + Duration::from_millis(ms.into())
            ));
        }
        let draw = start + Duration::from_millis(51);
        assert!(sched.resize_event((151, 80), false, draw));
        sched.finish_draw(draw, Drawn::Presented(crate::PresentBackend::Cpu));
        assert!(!sched.resize_event((152, 80), false, draw + Duration::from_millis(1)));
    }

    #[test]
    fn queued_resizes_draw_once_at_the_last_size() {
        let now = Instant::now();
        let mut sched = WindowScheduler::default();
        let mut frames = Vec::new();
        for width in 100..120 {
            if sched.resized((width, 80), false) {
                frames.push(sched.physical_size);
            }
            assert_eq!(sched.physical_size, (width, 80));
        }
        if sched.due_this_turn(now) {
            frames.push(sched.physical_size);
            sched.drew_this_turn = true;
            sched.finish_draw(now, Drawn::Presented(crate::PresentBackend::Cpu));
        }
        assert_eq!(frames, [(119, 80)]);
        assert!(!sched.due_this_turn(now));
    }

    #[test]
    fn resize_and_expose_share_one_full_frame() {
        let now = Instant::now();
        let mut sched = WindowScheduler::default();
        assert!(!sched.resized((120, 80), false));
        sched.restore();
        assert!(sched.due_this_turn(now));
        assert!(sched.full_redraw);
        sched.finish_draw(now, Drawn::Presented(crate::PresentBackend::Cpu));
        assert!(!sched.due_this_turn(now));
    }

    #[test]
    fn expose_requests_full_restore_even_when_idle() {
        let now = Instant::now();
        let mut sched = WindowScheduler::default();
        sched.finish_draw(now, Drawn::Presented(crate::PresentBackend::Cpu));
        assert!(!sched.due_this_turn(now));
        sched.restore();
        assert!(sched.due_this_turn(now));
        assert!(sched.full_redraw);
        sched.finish_draw(now, Drawn::Restored);
        assert!(!sched.due_this_turn(now));
    }

    #[test]
    fn modal_resize_draws_without_waiting_for_the_end_of_the_turn() {
        let now = Instant::now();
        let mut sched = WindowScheduler::default();
        for width in 100..120 {
            assert!(sched.resized((width, 80), true));
            assert!(sched.full_redraw);
            assert_eq!(sched.physical_size, (width, 80));
            sched.drew_this_turn = true;
            sched.finish_draw(now, Drawn::Presented(crate::PresentBackend::Cpu));
        }
        assert!(!sched.due_this_turn(now));
    }

    #[test]
    fn a_frame_with_no_damage_still_paces_the_next_animation_tick() {
        let mut sched = WindowScheduler::default();
        let start = Instant::now();
        sched.mark_presented(start);
        sched.wakeup = Wakeup::NextFrame;
        let tick = start + sched.refresh_interval;
        assert_eq!(sched.evaluate(tick), WindowAction::DrawNow);

        sched.finish_frame(tick, false);

        assert_eq!(sched.last_present, Some(start));
        assert_eq!(
            sched.evaluate(tick),
            WindowAction::WaitUntil(tick + sched.refresh_interval),
        );
    }

    #[test]
    fn a_retry_wakes_an_idle_window_without_holding_up_its_trim() {
        let now = Instant::now();
        let later = now + IDLE_TRIM_DELAY * 2;
        let mut sched = WindowScheduler::default();
        sched.finish_frame(now, false);
        sched.retry_at(later);
        assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(later));
        assert_eq!(sched.trim_deadline(), Some(now + IDLE_TRIM_DELAY));
        assert_eq!(sched.evaluate(later), WindowAction::DrawNow);
        sched.finish_frame(later, true);
        assert_eq!(sched.evaluate(later), WindowAction::Idle);
    }

    #[test]
    fn idle_sleeps_indefinitely_after_trim_fires() {
        let now = Instant::now();
        let mut sched = WindowScheduler {
            wakeup: Wakeup::Idle,
            ..Default::default()
        };
        sched.mark_presented(now);
        let trim_at = now + IDLE_TRIM_DELAY;
        assert_eq!(sched.evaluate(now), WindowAction::Idle);
        assert_eq!(combine_wait([&sched], now), LoopWait::WaitUntil(trim_at));
        assert!(!sched.take_due_trim(now + Duration::from_secs(1)));
        assert!(sched.take_due_trim(trim_at));
        assert!(!sched.take_due_trim(trim_at + Duration::from_secs(5)));
        assert_eq!(combine_wait([&sched], trim_at), LoopWait::Wait);
    }

    #[test]
    fn wakeup_at_waits_until_deadline_then_draws() {
        let now = Instant::now();
        let later = now + Duration::from_millis(500);
        let mut sched = WindowScheduler::default();
        sched.mark_presented(now);
        sched.wakeup = Wakeup::At(later);
        assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(later));
        assert_eq!(combine_wait([&sched], now), LoopWait::WaitUntil(later));
        assert_eq!(sched.evaluate(later), WindowAction::DrawNow);
    }

    #[test]
    fn next_frame_paces_to_refresh_interval() {
        let now = Instant::now();
        let interval = Duration::from_millis(16);
        let mut sched = WindowScheduler::new(interval);
        sched.wakeup = Wakeup::NextFrame;
        sched.mark_presented(now);
        assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(now + interval));
        assert_eq!(
            sched.evaluate(now + Duration::from_millis(16)),
            WindowAction::DrawNow
        );
    }

    #[test]
    fn occluded_or_minimized_suppresses_all_draws_and_timers() {
        let now = Instant::now();
        let mut sched = WindowScheduler {
            needs_redraw: true,
            wakeup: Wakeup::NextFrame,
            occluded: true,
            ..Default::default()
        };
        assert_eq!(sched.evaluate(now), WindowAction::Idle);
        assert_eq!(combine_wait([&sched], now), LoopWait::Wait);

        sched.occluded = false;
        sched.minimized = true;
        assert_eq!(sched.evaluate(now), WindowAction::Idle);
        assert_eq!(combine_wait([&sched], now), LoopWait::Wait);
    }

    #[test]
    fn coalesces_pointer_moves_to_latest() {
        let mut sched = WindowScheduler::default();
        assert_eq!(sched.take_pending_move(), None);
        sched.queue_move(Point::new(1.0, 2.0));
        sched.queue_move(Point::new(10.0, 20.0));
        sched.queue_move(Point::new(30.0, 40.0));
        assert_eq!(sched.take_pending_move(), Some(Point::new(30.0, 40.0)));
        assert_eq!(sched.take_pending_move(), None);
    }

    #[test]
    fn a_move_that_only_echoes_a_touch_is_dropped() {
        let mut sched = WindowScheduler::default();
        sched.queue_move(Point::new(4.0, 5.0));
        sched.drop_move_at(Point::new(9.0, 9.0));
        sched.drop_move_at(Point::new(4.0, 5.0));
        assert_eq!(sched.take_pending_move(), None);
        sched.queue_move(Point::new(4.0, 5.0));
        sched.drop_move_at(Point::new(9.0, 9.0));
        assert_eq!(sched.take_pending_move(), Some(Point::new(4.0, 5.0)));
    }

    #[test]
    fn refresh_interval_handles_missing_and_high_refresh_displays() {
        assert_eq!(
            WindowScheduler::refresh_interval_from_mhz(None),
            DEFAULT_REFRESH_INTERVAL
        );
        assert_eq!(
            WindowScheduler::refresh_interval_from_mhz(Some(0)),
            DEFAULT_REFRESH_INTERVAL
        );
        let hz120 = WindowScheduler::refresh_interval_from_mhz(Some(120_000));
        assert!((hz120.as_secs_f64() - 1.0 / 120.0).abs() < 1e-6);
    }

    #[test]
    fn combine_wait_picks_earliest_across_windows() {
        let now = Instant::now();
        let mut a = WindowScheduler::default();
        a.mark_presented(now);
        a.wakeup = Wakeup::At(now + Duration::from_millis(200));
        let mut b = WindowScheduler::default();
        b.mark_presented(now);
        b.wakeup = Wakeup::At(now + Duration::from_millis(50));
        assert_eq!(
            combine_wait([&a, &b], now),
            LoopWait::WaitUntil(now + Duration::from_millis(50))
        );
    }
}
