use crate::after_present::{self, PresentObserver};
use crate::events::{EventTranslator, map_cursor_icon, map_resize_edge};
#[cfg(not(windows))]
use crate::options::Decorations;
use crate::options::WindowId;
use crate::popup::Popups;
use crate::presenter::{Drawn, Presenter};
use crate::scheduler::WindowScheduler;
#[cfg(not(windows))]
use crate::titlebar::{DoubleClickTracker, csd_resize_cursor_override};
#[cfg(not(windows))]
use mara_scene::host::TitlebarRegions;
use mara_scene::host::{HostRequest, WindowContent};
use mara_types::{
    ClipboardImage, CursorIcon, DragRequest, FileDropEvent, Point, PointerEvent, PointerEventKind,
    SharedStr, WindowBounds, WindowEvent,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use winit::window::{Fullscreen, Window};

pub(crate) struct ManagedWindow {
    #[cfg(all(windows, feature = "native-view"))]
    pub(crate) native_views: crate::native_view::NativeViews,
    pub(crate) id: WindowId,
    pub(crate) window: Arc<Window>,
    pub(crate) content: Box<dyn WindowContent>,
    pub(crate) presenter: Presenter,
    pub(crate) translator: EventTranslator,
    pub(crate) scheduler: WindowScheduler,
    pub(crate) after_present: Option<PresentObserver>,
    #[cfg(not(windows))]
    pub(crate) decorations: Decorations,
    #[cfg(not(windows))]
    pub(crate) resizable: bool,
    pub(crate) maximized: bool,
    pub(crate) fullscreen: bool,
    pub(crate) ime_allowed: bool,
    pub(crate) cursor_icon: CursorIcon,
    pub(crate) cursor_visible: bool,
    pub(crate) cursor_inside: bool,
    pub(crate) csd_override_cursor: Option<CursorIcon>,
    #[cfg(not(windows))]
    pub(crate) titlebar: TitlebarRegions,
    #[cfg(not(windows))]
    pub(crate) double_click: DoubleClickTracker,
    /// The scale changed and no resize may follow: tell the size again.
    pub(crate) report_size: bool,
    pub(crate) dragging_files: bool,
    pub(crate) pending_drag: Option<DragRequest>,
    pub(crate) close_requested: bool,
    pub(crate) shown: bool,
    /// X11 keeps the mark in the taskbar until the window takes it back.
    pub(crate) wants_attention: bool,
    /// The last place reported to the content.
    pub(crate) bounds: Option<WindowBounds>,
    /// A position to check once the window is on screen.
    pub(crate) restore: Option<PhysicalPosition<i32>>,
    #[cfg(any(windows, feature = "access"))]
    pub(crate) access: crate::access::AccessBridge,
    #[cfg(windows)]
    pub(crate) win32_state: Option<crate::win32::Win32WindowState>,
    #[cfg(windows)]
    pub(crate) _drop_target: Option<crate::drag::win32_target::DropTargetGuard>,
}

#[cfg(windows)]
impl Drop for ManagedWindow {
    fn drop(&mut self) {
        // Clear the raw content pointer stored in the Win32 subclass before `content` drops.
        self.access.clear_content();
    }
}

impl ManagedWindow {
    pub(crate) fn sync_cursor(&mut self) {
        let desired = self.csd_override_cursor.unwrap_or(self.cursor_icon);
        match map_cursor_icon(desired) {
            None => {
                if self.cursor_visible {
                    self.window.set_cursor_visible(false);
                    self.cursor_visible = false;
                }
            }
            Some(icon) => {
                if !self.cursor_visible {
                    self.window.set_cursor_visible(true);
                    self.cursor_visible = true;
                }
                self.window.set_cursor(icon);
            }
        }
    }

    /// Translates a touch. X11 moves the pointer along with the first finger
    /// and winit reports that just before the touch; delivered, it would leave
    /// a mouse hover behind.
    pub(crate) fn translate_touch(&mut self, touch: winit::event::Touch) -> PointerEvent {
        let event = self.translator.touch(touch);
        if cfg!(not(windows)) {
            self.scheduler.drop_move_at(event.position);
        }
        event
    }

    #[cfg(not(windows))]
    pub(crate) fn logical_size(&self) -> mara_types::Size {
        let (width, height) = self.scheduler.physical_size;
        self.translator
            .to_logical_size(winit::dpi::PhysicalSize::new(width, height))
    }

    pub(crate) fn update_csd_cursor_override(&mut self, pos: Point) {
        #[cfg(not(windows))]
        if self.decorations == Decorations::Custom {
            let size = self.logical_size();
            let can_resize = self.resizable && !self.maximized && !self.fullscreen;
            let next_override =
                csd_resize_cursor_override(self.cursor_inside, pos, size, can_resize);
            if next_override != self.csd_override_cursor {
                self.csd_override_cursor = next_override;
                self.sync_cursor();
            }
        }
        #[cfg(windows)]
        let _ = pos;
    }

    pub(crate) fn refresh_csd_cursor_override(&mut self) {
        self.update_csd_cursor_override(self.translator.cursor_position);
    }

    pub(crate) fn flush_pending_move(&mut self) -> bool {
        let Some(pos) = self.scheduler.take_pending_move() else {
            return false;
        };
        self.cursor_inside = true;
        self.update_csd_cursor_override(pos);
        let ev = self.translator.pointer_event(PointerEventKind::Move, pos);
        deliver_pointer_move(&mut self.scheduler, self.content.as_mut(), ev);
        true
    }

    pub(crate) fn apply_requests(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        // Guard against unbounded request loops if content responds to ClipboardText with ReadClipboard.
        for _ in 0..8 {
            let requests = self.content.take_requests();
            if requests.is_empty() {
                break;
            }
            for req in requests {
                match req {
                    HostRequest::SetCursor(icon) => {
                        if icon != self.cursor_icon {
                            self.cursor_icon = icon;
                            self.sync_cursor();
                        }
                    }
                    HostRequest::SetTitle(title) => {
                        self.window.set_title(&title);
                        #[cfg(any(windows, feature = "access"))]
                        self.access.set_title(title.to_string());
                    }
                    HostRequest::WriteClipboard(text) => {
                        if let Some(cb) = ensure_clipboard(clipboard) {
                            let _ = cb.set_text(text.to_string());
                        }
                    }
                    HostRequest::ReadClipboard => {
                        let text = ensure_clipboard(clipboard)
                            .and_then(|cb| cb.get_text().ok())
                            .map(SharedStr::from);
                        let res = self.content.handle(WindowEvent::ClipboardText(text));
                        if res.redraw {
                            self.scheduler.needs_redraw = true;
                        }
                    }
                    HostRequest::WriteClipboardImage(image) => {
                        write_clipboard_image(clipboard, &image);
                    }
                    HostRequest::ReadClipboardImage => {
                        let image = read_clipboard_image(clipboard);
                        let res = self.content.handle(WindowEvent::ClipboardImage(image));
                        if res.redraw {
                            self.scheduler.needs_redraw = true;
                        }
                    }
                    HostRequest::SetImeArea(area) => match area {
                        None => {
                            if self.ime_allowed {
                                self.window.set_ime_allowed(false);
                                self.ime_allowed = false;
                            }
                        }
                        Some(rect) => {
                            if !self.ime_allowed {
                                self.window.set_ime_allowed(true);
                                self.ime_allowed = true;
                            }
                            self.window.set_ime_cursor_area(
                                LogicalPosition::new(rect.x, rect.y),
                                LogicalSize::new(rect.width.max(1.0), rect.height.max(1.0)),
                            );
                        }
                    },
                    HostRequest::StartDrag(request) => {
                        self.pending_drag = Some(request);
                    }
                    HostRequest::DragWindow => {
                        let _ = self.window.drag_window();
                    }
                    HostRequest::DragResize(edge) => {
                        let _ = self.window.drag_resize_window(map_resize_edge(edge));
                    }
                    HostRequest::SetTitlebar(regions) => {
                        #[cfg(windows)]
                        if let Some(state) = &self.win32_state {
                            state.set_titlebar(regions);
                        }
                        #[cfg(not(windows))]
                        {
                            self.titlebar = regions;
                        }
                    }
                    HostRequest::Minimize => {
                        self.window.set_minimized(true);
                        self.set_minimized(true);
                    }
                    HostRequest::ToggleMaximize => {
                        let next = !self.window.is_maximized();
                        self.window.set_maximized(next);
                        self.maximized = next;
                        #[cfg(windows)]
                        if let Some(state) = &self.win32_state {
                            state.set_maximized(next);
                        }
                        self.refresh_csd_cursor_override();
                    }
                    HostRequest::SetFullscreen(on) => {
                        self.fullscreen = on;
                        let target = on.then_some(Fullscreen::Borderless(None));
                        self.window.set_fullscreen(target);
                        #[cfg(windows)]
                        if let Some(state) = &self.win32_state {
                            state.set_fullscreen(on);
                        }
                        self.refresh_csd_cursor_override();
                    }
                    HostRequest::Close => {
                        self.close_requested = true;
                    }
                    HostRequest::BringToFront => {
                        crate::front::bring_to_front(&self.window);
                        if self.window.is_minimized() != Some(true) {
                            self.set_minimized(false);
                        }
                    }
                    HostRequest::RequestAttention(attention) => {
                        crate::front::request_attention(&self.window, attention);
                        self.wants_attention = true;
                    }
                    _ => {}
                }
            }
        }
    }

    /// A file drag is over the window.
    pub(crate) fn file_hovered(
        &mut self,
        path: PathBuf,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        self.dragging_files = true;
        let position = self.file_position();
        self.file_drop(
            FileDropEvent::Enter {
                position,
                paths: vec![path],
            },
            clipboard,
        );
    }

    /// The file drag left without dropping.
    pub(crate) fn file_left(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        self.dragging_files = false;
        self.file_drop(FileDropEvent::Leave, clipboard);
    }

    /// A file was dropped.
    pub(crate) fn file_dropped(
        &mut self,
        path: PathBuf,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        self.dragging_files = false;
        let position = self.file_position();
        self.file_drop(
            FileDropEvent::Drop {
                position,
                paths: vec![path],
            },
            clipboard,
        );
    }

    /// Where a file drag is: on Windows the drop target noted it, elsewhere
    /// it is the last pointer position.
    fn file_position(&mut self) -> Point {
        #[cfg(windows)]
        if let Some(at) = crate::drag::win32_target::file_point() {
            self.translator.cursor_position = at;
        }
        self.translator.cursor_position
    }

    fn file_drop(&mut self, event: FileDropEvent, clipboard: &mut Option<arboard::Clipboard>) {
        if self.content.handle(WindowEvent::FileDrop(event)).redraw {
            self.scheduler.needs_redraw = true;
        }
        self.apply_requests(clipboard);
    }

    /// Tells the content where the window is, when that changed.
    pub(crate) fn report_bounds(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        if self.fullscreen {
            return;
        }
        let bounds = crate::front::normal_bounds(&self.window);
        if bounds.is_none() || bounds == self.bounds {
            return;
        }
        self.bounds = bounds;
        if let Some(bounds) = bounds {
            if self.content.handle(WindowEvent::Bounds(bounds)).redraw {
                self.scheduler.needs_redraw = true;
            }
            self.apply_requests(clipboard);
        }
    }

    pub(crate) fn render_and_present(
        &mut self,
        now: Instant,
        clipboard: &mut Option<arboard::Clipboard>,
        popups: &mut Popups,
    ) {
        if self.scheduler.is_hidden_from_compositor() {
            #[cfg(all(windows, feature = "native-view"))]
            self.native_views.hide();
            return;
        }
        let phys = self.window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            self.set_minimized(true);
            return;
        }

        // Deliver any coalesced pointer move before painting so hover/drag state is current.
        self.flush_pending_move();

        let first = !self.scheduler.first_frame_presented;
        self.scheduler.drew_this_turn = true;
        self.scheduler.resize_layout_pending = false;
        let after_present = self.after_present.take();
        let mut ctx = (self, clipboard);
        let observer = finish_render(
            after_present,
            &mut ctx,
            now,
            Instant::now,
            |(w, clipboard)| {
                popups.provide_if_needed(w, now);
                let frame = w.content.frame(now);
                let drawn = w
                    .presenter
                    .draw(&w.window, frame, w.scheduler.full_redraw || first);
                if let Drawn::SizeMismatch(surface) = drawn
                    && w.scheduler.prepare_size_mismatch_retry(surface)
                {
                    let current = w.window.inner_size();
                    if current.width > 0 && current.height > 0 {
                        w.scheduler.physical_size = (current.width, current.height);
                        w.refresh_csd_cursor_override();
                        let logical = w.translator.to_logical_size(current);
                        let _ = w.content.handle(WindowEvent::Resized(logical));
                        w.apply_requests(clipboard);
                        popups.provide_if_needed(w, now);
                        let frame = w.content.frame(now);
                        return w.presenter.draw(
                            &w.window,
                            frame,
                            w.scheduler.full_redraw || first,
                        );
                    }
                }
                drawn
            },
            |(w, clipboard), tick, drawn, end_clock| {
                w.finish_draw(tick, drawn, end_clock, clipboard);
            },
        );
        ctx.0.after_present = observer;
    }

    fn finish_draw(
        &mut self,
        now: Instant,
        drawn: Drawn,
        end_clock: &mut dyn FnMut() -> Instant,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        if let Drawn::SizeMismatch(size) = drawn {
            // A configure may have arrived at the server while building the
            // scene. Let queued input and size events drain before resyncing.
            self.report_size |= size != self.scheduler.physical_size;
        }

        // Update wakeup and drain any requests generated during frame().
        self.scheduler.wakeup = self.content.next_wakeup();
        let outcome = self.scheduler.finish_draw_with_clock(now, drawn, end_clock);
        if outcome.log_size_mismatch {
            eprintln!(
                "mara: scene size did not match window surface after 3 attempts; showing window anyway"
            );
        }
        if outcome.log_cpu_unavailable {
            eprintln!(
                "mara: could not create a CPU window buffer after GPU failure; waiting for resize or expose"
            );
        }
        self.apply_requests(clipboard);
        #[cfg(any(windows, feature = "access"))]
        self.access
            .push_update(self.content.as_mut(), self.window.scale_factor());

        // Reveal the window only after its first complete frame is presented.
        // A screen that cannot take it yet must not keep the window hidden.
        if !self.shown
            && (drawn.submitted() || matches!(drawn, Drawn::Later(_)) || outcome.show_window)
        {
            self.shown = true;
            self.window.set_visible(true);
            // Window managers take a position asked for at creation as a wish.
            if let Some(wanted) = self.restore.take()
                && !self.window.is_maximized()
                && self.window.outer_position().is_ok_and(|p| p != wanted)
            {
                self.window.set_outer_position(wanted);
            }
            #[cfg(feature = "dev")]
            crate::dev::shown(self.id, &self.window);
            self.report_bounds(clipboard);
        }
        #[cfg(all(windows, feature = "native-view"))]
        self.native_views
            .sync(&self.window, self.content.native_views());
    }

    pub(crate) fn update_refresh_rate(&mut self) {
        let mhz = self
            .window
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz());
        self.scheduler.refresh_interval = WindowScheduler::refresh_interval_from_mhz(mhz);
    }

    pub(crate) fn check_minimized_state(&mut self) {
        if let Some(min) = self.window.is_minimized() {
            self.set_minimized(min);
        }
    }

    /// Tells the content too: not every system reports a minimized window as
    /// occluded, and content such as video stops work while it is unseen.
    pub(crate) fn set_minimized(&mut self, minimized: bool) {
        if self.scheduler.minimized == minimized {
            return;
        }
        self.scheduler.minimized = minimized;
        let hidden = self.scheduler.is_hidden_from_compositor();
        #[cfg(all(windows, feature = "native-view"))]
        if hidden {
            self.native_views.hide();
        }
        let res = self.content.handle(WindowEvent::Occluded(hidden));
        if !hidden && res.redraw {
            self.scheduler.needs_redraw = true;
        }
    }
}

fn ensure_clipboard(slot: &mut Option<arboard::Clipboard>) -> Option<&mut arboard::Clipboard> {
    if slot.is_none() {
        *slot = arboard::Clipboard::new().ok();
    }
    slot.as_mut()
}

#[cfg(feature = "clipboard-image")]
fn write_clipboard_image(clipboard: &mut Option<arboard::Clipboard>, image: &ClipboardImage) {
    if image.has_valid_len()
        && let Some(cb) = ensure_clipboard(clipboard)
    {
        let _ = cb.set_image(arboard::ImageData {
            width: image.width as usize,
            height: image.height as usize,
            bytes: std::borrow::Cow::Borrowed(&image.rgba),
        });
    }
}

#[cfg(feature = "clipboard-image")]
fn read_clipboard_image(clipboard: &mut Option<arboard::Clipboard>) -> Option<ClipboardImage> {
    let data = ensure_clipboard(clipboard)?.get_image().ok()?;
    let image = ClipboardImage {
        width: u32::try_from(data.width).ok()?,
        height: u32::try_from(data.height).ok()?,
        rgba: std::sync::Arc::from(data.bytes.into_owned()),
    };
    image.has_valid_len().then_some(image)
}

#[cfg(not(feature = "clipboard-image"))]
fn write_clipboard_image(_: &mut Option<arboard::Clipboard>, _: &ClipboardImage) {
    missing_clipboard_image_feature();
}

#[cfg(not(feature = "clipboard-image"))]
fn read_clipboard_image(_: &mut Option<arboard::Clipboard>) -> Option<ClipboardImage> {
    missing_clipboard_image_feature();
    None
}

fn finish_render<S>(
    observer: Option<PresentObserver>,
    state: &mut S,
    now: Instant,
    clock: impl FnMut() -> Instant,
    paint: impl FnOnce(&mut S) -> Drawn,
    finish: impl FnOnce(&mut S, Instant, Drawn, &mut dyn FnMut() -> Instant),
) -> Option<PresentObserver> {
    let clock = std::cell::RefCell::new(clock);
    after_present::draw(
        observer,
        state,
        || (clock.borrow_mut())(),
        paint,
        |state, drawn| {
            let mut end_clock = || (clock.borrow_mut())();
            finish(state, now, drawn, &mut end_clock);
        },
    )
}

fn deliver_pointer_move(
    scheduler: &mut WindowScheduler,
    content: &mut dyn WindowContent,
    event: PointerEvent,
) {
    let result = content.handle(WindowEvent::Pointer(event));
    if result.redraw {
        scheduler.needs_redraw = true;
    }
    scheduler.wakeup = content.next_wakeup();
}

/// Says once why nothing happened, so that a missing feature is not a silent failure.
#[cfg(not(feature = "clipboard-image"))]
fn missing_clipboard_image_feature() {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        eprintln!("mara: images on the clipboard need the `clipboard-image` feature of `mara`");
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduler::WindowAction;
    use mara_scene::host::{EventResult, Frame, Wakeup};
    use mara_scene::{GlyphKey, GlyphSource, Scene};
    use mara_types::{Color, Modifiers, PointerId, PointerType};
    use std::time::Duration;

    struct NoGlyphs;
    impl GlyphSource for NoGlyphs {
        fn rasterize(&mut self, _: &GlyphKey) -> Option<mara_scene::GlyphBitmap> {
            None
        }
    }

    struct HoverTimer {
        deadline: Instant,
        armed: bool,
        scene: Scene,
        glyphs: NoGlyphs,
    }

    impl WindowContent for HoverTimer {
        fn handle(&mut self, event: WindowEvent) -> EventResult {
            if matches!(
                event,
                WindowEvent::Pointer(PointerEvent {
                    kind: PointerEventKind::Move,
                    ..
                })
            ) {
                self.armed = true;
            }
            EventResult {
                redraw: false,
                ..EventResult::default()
            }
        }

        fn frame(&mut self, _: Instant) -> Frame<'_> {
            Frame {
                scene: &self.scene,
                glyphs: &mut self.glyphs,
            }
        }

        fn take_requests(&mut self) -> Vec<HostRequest> {
            Vec::new()
        }

        fn set_waker(&mut self, _: Arc<dyn Fn() + Send + Sync>) {}

        fn next_wakeup(&self) -> Wakeup {
            if self.armed {
                Wakeup::At(self.deadline)
            } else {
                Wakeup::Idle
            }
        }
    }

    #[test]
    fn early_pointer_flush_preserves_wakeup_at_without_redraw() {
        let now = Instant::now();
        let deadline = now + Duration::from_millis(250);
        let mut sched = WindowScheduler::default();
        sched.mark_presented(now);
        assert_eq!(sched.evaluate(now), WindowAction::Idle);

        let mut content = HoverTimer {
            deadline,
            armed: false,
            scene: Scene::new((100, 100), Color::BLACK),
            glyphs: NoGlyphs,
        };
        let move_event = PointerEvent::new(
            PointerId::MOUSE,
            PointerEventKind::Move,
            PointerType::Mouse,
            Point::new(10.0, 20.0),
            Modifiers::NONE,
        );
        deliver_pointer_move(&mut sched, &mut content, move_event);
        assert!(!sched.needs_redraw);
        assert_eq!(sched.wakeup, Wakeup::At(deadline));
        assert_eq!(sched.evaluate(now), WindowAction::WaitUntil(deadline));
    }

    #[test]
    fn frame_cadence_uses_prerender_tick_and_skips_extra_clock_reads() {
        use crate::PresentBackend;
        use std::cell::Cell;
        use std::rc::Rc;

        let refresh = Duration::from_millis(16);
        let run_case = |frame_cost: Duration| -> (Vec<u64>, usize) {
            let start = Instant::now();
            let clock_now = Rc::new(Cell::new(start));
            let clock_reads = Rc::new(Cell::new(0usize));
            let mut sched = WindowScheduler::new(refresh);
            sched.wakeup = Wakeup::NextFrame;
            let mut starts = Vec::new();
            for _ in 0..6 {
                let tick = match sched.evaluate(clock_now.get()) {
                    WindowAction::DrawNow => clock_now.get(),
                    WindowAction::WaitUntil(due) => {
                        clock_now.set(due);
                        due
                    }
                    WindowAction::Idle => panic!("expected DrawNow or WaitUntil"),
                };
                starts.push(tick.duration_since(start).as_millis() as u64);
                let _ = finish_render(
                    None,
                    &mut sched,
                    tick,
                    || {
                        clock_reads.set(clock_reads.get() + 1);
                        clock_now.get()
                    },
                    |_| {
                        clock_now.set(tick + frame_cost);
                        Drawn::Presented(PresentBackend::Cpu)
                    },
                    |s, now, drawn, end_clock| {
                        let _ = s.finish_draw_with_clock(now, drawn, end_clock);
                    },
                );
            }
            (starts, clock_reads.get())
        };

        let (starts_8ms, reads_8ms) = run_case(Duration::from_millis(8));
        assert_eq!(starts_8ms, vec![0, 16, 32, 48, 64, 80]);
        assert_eq!(reads_8ms, 0, "unobserved presented frame read the clock");

        let (starts_20ms, reads_20ms) = run_case(Duration::from_millis(20));
        assert_eq!(starts_20ms, vec![0, 20, 40, 60, 80, 100]);
        assert_eq!(reads_20ms, 0, "unobserved presented frame read the clock");

        // Compare directly against the 0b6086d `finish_frame(pre_render_now, true)` contract.
        for cost_ms in [8u64, 20u64] {
            let start = Instant::now();
            let mut ref_now = start;
            let mut ref_sched = WindowScheduler::new(refresh);
            ref_sched.wakeup = Wakeup::NextFrame;
            let mut expected = Vec::new();
            for _ in 0..6 {
                let tick = match ref_sched.evaluate(ref_now) {
                    WindowAction::DrawNow => ref_now,
                    WindowAction::WaitUntil(due) => due,
                    WindowAction::Idle => panic!("expected DrawNow or WaitUntil"),
                };
                expected.push(tick.duration_since(start).as_millis() as u64);
                ref_now = tick + Duration::from_millis(cost_ms);
                ref_sched.finish_frame(tick, true);
            }
            let (actual, _) = run_case(Duration::from_millis(cost_ms));
            assert_eq!(actual, expected);
        }

        // Retry backoff still reads the end clock while keeping frame_time/idle_since on `now`.
        let start = Instant::now();
        let clock_now = Cell::new(start);
        let clock_reads = Cell::new(0usize);
        let mut sched = WindowScheduler::new(refresh);
        let _ = finish_render(
            None,
            &mut sched,
            start,
            || {
                clock_reads.set(clock_reads.get() + 1);
                clock_now.get()
            },
            |_| {
                clock_now.set(start + Duration::from_millis(25));
                Drawn::SizeMismatch((100, 100))
            },
            |s, now, drawn, end_clock| {
                let _ = s.finish_draw_with_clock(now, drawn, end_clock);
            },
        );
        assert_eq!(clock_reads.get(), 1);
        assert_eq!(
            sched.evaluate(start),
            WindowAction::WaitUntil(start + Duration::from_millis(25) + refresh)
        );
        assert_eq!(
            sched.trim_deadline(),
            Some(start + crate::scheduler::IDLE_TRIM_DELAY)
        );

        // CpuUnavailable also reads the end clock once for its retry backoff.
        let clock_now = Cell::new(start);
        let clock_reads = Cell::new(0usize);
        let mut sched = WindowScheduler::new(refresh);
        let _ = finish_render(
            None,
            &mut sched,
            start,
            || {
                clock_reads.set(clock_reads.get() + 1);
                clock_now.get()
            },
            |_| {
                clock_now.set(start + Duration::from_millis(30));
                Drawn::CpuUnavailable
            },
            |s, now, drawn, end_clock| {
                let _ = s.finish_draw_with_clock(now, drawn, end_clock);
            },
        );
        assert_eq!(clock_reads.get(), 1);
        assert_eq!(
            sched.evaluate(start),
            WindowAction::WaitUntil(start + Duration::from_millis(30) + refresh)
        );

        // With an observer, a presented frame reads only start/submit, never a third time.
        let clock_now = Cell::new(start);
        let clock_reads = Cell::new(0usize);
        let mut sched = WindowScheduler::new(refresh);
        let observer = PresentObserver::new(WindowId(1), crate::AfterPresentCallback::new(|_| {}));
        let _ = finish_render(
            Some(observer),
            &mut sched,
            start,
            || {
                clock_reads.set(clock_reads.get() + 1);
                clock_now.get()
            },
            |_| {
                clock_now.set(start + Duration::from_millis(8));
                Drawn::Presented(PresentBackend::Cpu)
            },
            |s, now, drawn, end_clock| {
                let _ = s.finish_draw_with_clock(now, drawn, end_clock);
            },
        );
        assert_eq!(clock_reads.get(), 2);
    }
}
