//! [`TestApp`]: the headless Mara test driver.

use crate::builder::TestAppBuilder;
use crate::keys::{char_key_code, parse_shortcut};
use crate::popups::PopupScreens;
use crate::query::{Query, ScrollDelta, Target, find_all, resolve_one};
use crate::snapshot::{Pixels, check_snapshot, unpack_rgba};
use crate::tree::format_tree;
use mara_cpu::{CpuRenderer, Damage, Target as CpuTarget, shift};
use mara_reactive::Scope;
use mara_scene::host::{HostRequest, Popup, Wakeup, WindowContent};
use mara_scene::{DamageTracker, Scene, Update};
use mara_types::{
    Color, ImeEvent, Key, KeyEvent, KeyState, Modifiers, Point, PointerButton, PointerEvent,
    PointerEventKind, PointerId, PointerType, Rect, SharedStr, Size, WheelDelta, WindowEvent,
};
use mara_ui::{IntoElement, NodeId, Ui, UiStats};
use std::cell::Cell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Frame step used by [`TestApp::advance`] and [`TestApp::settle`] (60 Hz).
const FRAME_STEP: Duration = Duration::from_nanos(16_666_667);

/// Wakeups farther ahead than this are left alone by [`TestApp::settle`].
const SETTLE_HORIZON: Duration = Duration::from_secs(5);
/// Maximum frames [`TestApp::settle`] runs before failing.
const SETTLE_MAX_FRAMES: usize = 600;
/// Maximum fake time [`TestApp::settle`] advances before failing.
const SETTLE_MAX_TIME: Duration = Duration::from_secs(10);

pub(crate) fn from_parts(
    ui: Ui,
    clock: Rc<Cell<Instant>>,
    verify_damage: bool,
    snapshot_dir: PathBuf,
    snapshot_tolerance: u8,
) -> TestApp {
    let mut app = TestApp {
        ui,
        clock,
        pointer: Point::ZERO,
        modifiers: Modifiers::NONE,
        requests: Vec::new(),
        clipboard: None,
        damage_tracker: DamageTracker::new(),
        damage_renderer: CpuRenderer::new(),
        full_renderer: CpuRenderer::new(),
        pixels: Pixels::empty(),
        last_damage: Damage::Full,
        frame_count: 0,
        verify_damage,
        snapshot_dir,
        snapshot_tolerance,
        popups: PopupScreens::default(),
    };
    app.drain_requests();
    app.render_frame();
    app
}

/// Headless driver for testing a Mara view with a fake clock, embedded fonts,
/// automatic damage verification, and PNG snapshots.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_testing::TestApp;
/// use mara_ui::prelude::*;
///
/// fn counter(cx: Scope) -> Element {
///     let count = cx.signal(0);
///     column()
///         .child(text_rx(move || format!("Count: {}", count.get())))
///         .child(row().on_click(move || count.update(|n| *n += 1)).child("Add"))
/// }
///
/// let mut app = TestApp::new(counter);
/// app.click("Add");
/// assert!(app.find("Count: 1").is_some());
/// app.assert_idle();
/// ```
pub struct TestApp {
    ui: Ui,
    /// The one fake time: what frames get and what the UI reads between them.
    clock: Rc<Cell<Instant>>,
    pointer: Point,
    pub(crate) modifiers: Modifiers,
    requests: Vec<HostRequest>,
    clipboard: Option<String>,
    damage_tracker: DamageTracker,
    damage_renderer: CpuRenderer,
    full_renderer: CpuRenderer,
    pixels: Pixels,
    last_damage: Damage,
    frame_count: u64,
    verify_damage: bool,
    snapshot_dir: PathBuf,
    snapshot_tolerance: u8,
    popups: PopupScreens,
}

impl std::fmt::Debug for TestApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestApp")
            .field("ui", &self.ui)
            .field("frame_count", &self.frame_count)
            .field("verify_damage", &self.verify_damage)
            .field("clipboard", &self.clipboard)
            .finish_non_exhaustive()
    }
}

impl TestApp {
    /// Mounts `view` with default settings (800x600 logical, scale 1.0, white
    /// background, black 14px text, embedded test fonts, no system fonts).
    pub fn new<E: IntoElement>(view: impl FnOnce(Scope) -> E) -> Self {
        TestAppBuilder::default().build(view)
    }

    /// Starts configuring a [`TestApp`].
    pub fn builder() -> TestAppBuilder {
        TestAppBuilder::default()
    }

    /// Enables or disables comparing every damage render against a full render.
    pub fn verify_damage(&mut self, enabled: bool) {
        self.verify_damage = enabled;
    }

    /// Current fake clock instant.
    pub fn now(&self) -> Instant {
        self.clock.get()
    }

    /// Current wakeup request from the UI.
    pub fn wakeup(&self) -> Wakeup {
        self.ui.next_wakeup()
    }

    /// Immutable access to the underlying [`Ui`].
    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    /// Mutable access to the underlying [`Ui`].
    pub fn ui_mut(&mut self) -> &mut Ui {
        &mut self.ui
    }

    /// The last painted scene, in physical pixels.
    pub fn scene(&self) -> &Scene {
        self.ui.scene()
    }

    /// Current UI work counters.
    pub fn stats(&self) -> UiStats {
        self.ui.stats()
    }

    /// Cache and pool memory retained by the damage-based CPU renderer.
    pub fn renderer_memory(&self) -> mara_cpu::MemoryStats {
        self.damage_renderer.memory()
    }

    /// Releases cached buffers and pools held by the CPU renderers.
    pub fn trim_renderer(&mut self) {
        self.damage_renderer.trim();
        self.full_renderer.trim();
    }

    /// Problems recorded while mounting, such as invalid SVG path data.
    pub fn diagnostics(&self) -> &[SharedStr] {
        self.ui.diagnostics()
    }

    /// The last rendered frame's pixels.
    pub fn pixels(&self) -> &Pixels {
        &self.pixels
    }

    /// The damage computed for the most recent rendered frame.
    pub fn last_damage(&self) -> &Damage {
        &self.last_damage
    }

    /// All host requests emitted since creation or [`clear_requests`](Self::clear_requests).
    pub fn requests(&self) -> &[HostRequest] {
        &self.requests
    }

    /// Clears the accumulated host requests.
    pub fn clear_requests(&mut self) {
        self.requests.clear();
    }

    /// The latest text written via `HostRequest::WriteClipboard`, if any.
    pub fn clipboard(&self) -> Option<&str> {
        self.clipboard.as_deref()
    }

    /// Readable dump of what is currently on screen.
    pub fn tree(&self) -> String {
        format_tree(&self.ui, &[])
    }

    /// Runs the visual lint checks against the last rendered frame.
    pub fn lint(&self) -> crate::lint::LintReport {
        crate::lint::run_lint(self, &crate::lint::LintConfig::default())
    }

    /// Runs the visual lint checks using explicit allowances.
    pub fn lint_with(&self, config: &crate::lint::LintConfig) -> crate::lint::LintReport {
        crate::lint::run_lint(self, config)
    }

    /// Configures allowances fluently and runs the visual lint checks.
    pub fn lint_builder(&self) -> crate::lint::LintBuilder<'_> {
        crate::lint::LintBuilder::new(self)
    }

    /// Finds the single visible element matching `query`, or `None` if absent.
    ///
    /// Panics with a readable tree dump if multiple elements match.
    pub fn find(&self, query: impl Into<Query>) -> Option<NodeId> {
        let query = query.into();
        let matches = find_all(&self.ui, &query);
        match matches.as_slice() {
            [] => None,
            [only] => Some(*only),
            _ => Some(resolve_one(&self.ui, &query)),
        }
    }

    /// Finds all visible elements matching `query` in tree order.
    pub fn find_all(&self, query: impl Into<Query>) -> Vec<NodeId> {
        find_all(&self.ui, &query.into())
    }

    /// Moves the pointer to the center of the matched element.
    pub fn hover(&mut self, query: impl Into<Query>) {
        let p = self.center_of(&query.into());
        self.move_to(p.x, p.y);
    }

    /// Moves the pointer to logical coordinates `(x, y)`.
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.pointer = Point::new(x, y);
        self.send_pointer(PointerEventKind::Move, self.pointer);
        self.render_frame();
    }

    /// Clicks the center of the matched element with the primary button.
    pub fn click(&mut self, query: impl Into<Query>) {
        let p = self.center_of(&query.into());
        self.click_at(p.x, p.y);
    }

    /// Clicks logical coordinates `(x, y)` with the primary button.
    pub fn click_at(&mut self, x: f32, y: f32) {
        // A new gesture, however soon after the last one.
        self.ui.reset_click_count();
        self.pointer = Point::new(x, y);
        self.send_pointer(PointerEventKind::Move, self.pointer);
        self.send_pointer(PointerEventKind::Down(PointerButton::Primary), self.pointer);
        self.send_pointer(PointerEventKind::Up(PointerButton::Primary), self.pointer);
        self.render_frame();
    }

    /// Double-clicks the center of the matched element.
    pub fn double_click(&mut self, query: impl Into<Query>) {
        let p = self.center_of(&query.into());
        self.ui.reset_click_count();
        self.pointer = p;
        self.send_pointer(PointerEventKind::Move, p);
        for _ in 0..2 {
            self.send_pointer(PointerEventKind::Down(PointerButton::Primary), p);
            self.send_pointer(PointerEventKind::Up(PointerButton::Primary), p);
        }
        self.render_frame();
    }

    /// Right-clicks the center of the matched element.
    pub fn right_click(&mut self, query: impl Into<Query>) {
        let p = self.center_of(&query.into());
        self.ui.reset_click_count();
        self.pointer = p;
        self.send_pointer(PointerEventKind::Move, p);
        self.send_pointer(PointerEventKind::Down(PointerButton::Secondary), p);
        self.send_pointer(PointerEventKind::Up(PointerButton::Secondary), p);
        self.render_frame();
    }

    /// Drags with the primary button from `from` to `to`.
    pub fn drag(&mut self, from: impl Into<Target>, to: impl Into<Target>) {
        let start = self.resolve_target(from.into());
        let end = self.resolve_target(to.into());
        self.ui.reset_click_count();
        self.pointer = start;
        self.send_pointer(PointerEventKind::Move, start);
        self.send_pointer(PointerEventKind::Down(PointerButton::Primary), start);
        let steps = 4;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let p = Point::new(
                start.x + (end.x - start.x) * t,
                start.y + (end.y - start.y) * t,
            );
            self.pointer = p;
            self.send_pointer(PointerEventKind::Move, p);
        }
        self.send_pointer(PointerEventKind::Up(PointerButton::Primary), end);
        self.render_frame();
    }

    /// Scrolls at the center of the matched element.
    ///
    /// Follows `WheelDelta::Pixels`: positive `y` scrolls toward the top,
    /// negative `y` scrolls down.
    pub fn scroll(&mut self, query: impl Into<Query>, delta: impl Into<ScrollDelta>) {
        let p = self.center_of(&query.into());
        let ScrollDelta(delta) = delta.into();
        self.pointer = p;
        self.send_pointer(PointerEventKind::Move, p);
        self.send_pointer(
            PointerEventKind::Wheel(WheelDelta::Pixels(delta.x, delta.y)),
            p,
        );
        self.render_frame();
    }

    /// Presses and releases a key or shortcut such as `"Ctrl+A"` or `"Shift+Tab"`.
    pub fn key(&mut self, shortcut: &str) {
        let spec = parse_shortcut(shortcut).unwrap_or_else(|e| panic!("invalid key shortcut: {e}"));
        let prev_mods = self.modifiers;
        self.send_event(WindowEvent::ModifiersChanged(spec.modifiers));
        let mut press = KeyEvent::new(
            spec.key.clone(),
            spec.code,
            KeyState::Pressed,
            spec.modifiers,
        );
        press.text = spec.text;
        self.send_event(WindowEvent::Key(press));
        let release = KeyEvent::new(spec.key, spec.code, KeyState::Released, spec.modifiers);
        self.send_event(WindowEvent::Key(release));
        self.send_event(WindowEvent::ModifiersChanged(prev_mods));
        self.modifiers = prev_mods;
        self.render_frame();
    }

    /// Types each character of `text` as a key press and release carrying printable text.
    pub fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            let s = SharedStr::from(ch.to_string());
            let key = match ch {
                ' ' => Key::Space,
                '\n' | '\r' => Key::Enter,
                '\t' => Key::Tab,
                _ => Key::Character(s.clone()),
            };
            let code = char_key_code(ch);
            let mut mods = self.modifiers;
            if ch.is_ascii_uppercase() {
                mods.shift = true;
            }
            let mut press = KeyEvent::new(key.clone(), code, KeyState::Pressed, mods);
            press.text = Some(s);
            self.send_event(WindowEvent::Key(press));
            self.send_event(WindowEvent::Key(KeyEvent::new(
                key,
                code,
                KeyState::Released,
                mods,
            )));
        }
        self.render_frame();
    }

    /// Opens a keyboard on the screen over the lowest `height` logical pixels of the window, or
    /// closes it with 0.
    pub fn screen_keyboard(&mut self, height: f32) {
        let (view, zoom) = (self.ui.viewport().0, self.ui.zoom());
        let (width, bottom) = (view.width * zoom, view.height * zoom);
        let area = Rect::new(0.0, bottom - height, width, height);
        self.send_event(WindowEvent::KeyboardAreaChanged(
            (height > 0.0).then_some(area),
        ));
    }

    /// Delivers clipboard text to the UI (`WindowEvent::ClipboardText`).
    pub fn paste(&mut self, text: &str) {
        self.send_event(WindowEvent::ClipboardText(Some(SharedStr::from(
            text.to_owned(),
        ))));
        self.render_frame();
    }

    /// Sends an IME preedit composition update (`WindowEvent::Ime(ImeEvent::Preedit)`).
    pub fn ime_preedit(&mut self, text: &str, cursor: Option<Range<usize>>) {
        self.send_event(WindowEvent::Ime(ImeEvent::Preedit(
            SharedStr::from(text.to_owned()),
            cursor,
        )));
        self.render_frame();
    }

    /// Commits IME text (`WindowEvent::Ime(ImeEvent::Commit)`).
    pub fn ime_commit(&mut self, text: &str) {
        self.send_event(WindowEvent::Ime(ImeEvent::Commit(SharedStr::from(
            text.to_owned(),
        ))));
        self.render_frame();
    }

    /// Advances the fake clock by `ms` milliseconds, stepping animation frames
    /// at 60 Hz until the UI becomes idle or `ms` has elapsed.
    pub fn advance(&mut self, ms: u64) {
        let target = self.clock.get() + Duration::from_millis(ms);
        if ms == 0 {
            if self.ui.next_wakeup() != Wakeup::Idle {
                self.render_frame();
            }
            return;
        }
        while self.clock.get() < target {
            match self.ui.next_wakeup() {
                Wakeup::Idle => {
                    self.clock.set(target);
                    break;
                }
                Wakeup::NextFrame => {
                    self.clock.set((self.clock.get() + FRAME_STEP).min(target));
                    self.render_frame();
                }
                Wakeup::At(at) => {
                    if at <= target {
                        // A wake can already be due; time still has to move on.
                        let soonest = self.clock.get() + Duration::from_millis(1);
                        self.clock.set(at.max(soonest).min(target));
                        self.render_frame();
                    } else {
                        self.clock.set(target);
                        break;
                    }
                }
            }
        }
    }

    /// Advances the fake clock until the UI is idle or no wakeup is due soon
    /// (more than 5 seconds ahead).
    ///
    /// Runs animations at 60 Hz and jumps directly to `Wakeup::At` deadlines
    /// within the horizon. Panics with a readable summary if the UI does not
    /// settle within 600 frames or 10 seconds of fake time, as happens with
    /// endless animations or short repeating timers.
    pub fn settle(&mut self) {
        let start = self.clock.get();
        let limit = start + SETTLE_MAX_TIME;
        let mut frames = 0usize;
        loop {
            let now = self.clock.get();
            let wakeup = self.ui.next_wakeup();
            let next = match wakeup {
                Wakeup::Idle => return,
                Wakeup::NextFrame => now + FRAME_STEP,
                Wakeup::At(at) => {
                    if at.saturating_duration_since(now) > SETTLE_HORIZON {
                        return;
                    }
                    // A wake can already be due; time still has to move on.
                    at.max(now + Duration::from_millis(1))
                }
            };
            if frames >= SETTLE_MAX_FRAMES || next > limit {
                let due = match wakeup {
                    Wakeup::At(at) => {
                        format!(" (due in {:?})", at.saturating_duration_since(now))
                    }
                    _ => String::new(),
                };
                panic!(
                    "TestApp::settle() did not settle after {frames} frames ({:?} of fake time); \
                     last wakeup was {wakeup:?}{due}. \
                     For endless animations or short repeating timers, use advance(ms) instead.\n\n\
                     Current tree:\n{}",
                    now.saturating_duration_since(start),
                    self.tree()
                );
            }
            self.clock.set(next);
            self.render_frame();
            frames += 1;
        }
    }

    /// Resizes the logical viewport and renders the updated frame.
    pub fn resize(&mut self, width: f32, height: f32) {
        self.send_event(WindowEvent::Resized(Size::new(width, height)));
        self.render_frame();
    }

    /// Updates the display scale factor and renders the updated frame.
    pub fn set_scale(&mut self, scale: f32) {
        self.send_event(WindowEvent::ScaleFactorChanged(scale));
        self.render_frame();
    }

    /// Renders the current frame (with damage verification if enabled) and
    /// returns the resulting pixels.
    pub fn render(&mut self) -> &Pixels {
        self.render_frame();
        &self.pixels
    }

    /// Asserts that the UI is completely idle:
    /// - `next_wakeup()` returns `Wakeup::Idle`
    /// - rendering a second frame does not run layout again
    /// - the second frame's scene and rendered pixels are identical
    pub fn assert_idle(&mut self) {
        let wakeup = self.ui.next_wakeup();
        assert_eq!(
            wakeup,
            Wakeup::Idle,
            "expected UI to be idle, but next_wakeup() returned {wakeup:?}\n\nCurrent tree:\n{}",
            self.tree()
        );
        let prev_layout = self.ui.stats().layout_passes;
        let prev_scene = self.ui.scene().clone();
        let prev_pixels = self.pixels.clone();

        self.render_frame();

        let next_wakeup = self.ui.next_wakeup();
        assert_eq!(
            next_wakeup,
            Wakeup::Idle,
            "expected UI to remain idle after second frame, got {next_wakeup:?}"
        );
        let next_layout = self.ui.stats().layout_passes;
        assert_eq!(
            prev_layout, next_layout,
            "expected no relayout on idle second frame (layout_passes {prev_layout} -> {next_layout})"
        );
        let next_scene = self.ui.scene();
        assert_eq!(
            prev_scene.size, next_scene.size,
            "scene size changed on idle second frame"
        );
        assert_eq!(
            prev_scene.clear, next_scene.clear,
            "scene clear color changed on idle second frame"
        );
        assert_eq!(
            prev_scene.ops().len(),
            next_scene.ops().len(),
            "scene op count changed on idle second frame ({} -> {})",
            prev_scene.ops().len(),
            next_scene.ops().len()
        );
        assert_eq!(
            self.last_damage,
            Damage::None,
            "expected Damage::None on idle second frame, got {:?}",
            self.last_damage
        );
        assert_eq!(
            prev_pixels, self.pixels,
            "rendered pixels changed on idle second frame"
        );
    }

    /// Renders with `CpuRenderer` and compares against `tests/snapshots/<name>.png`.
    ///
    /// Writes `<name>.actual.png` and `<name>.diff.png` on mismatch. Set
    /// `MARA_UPDATE_SNAPSHOTS=1` to write or update the reference snapshot.
    pub fn snapshot(&mut self, name: &str) {
        self.render_frame();
        check_snapshot(
            &self.snapshot_dir,
            name,
            &self.pixels,
            self.snapshot_tolerance,
        );
    }

    /// Replaces the screens around the window, as when it is moved to another
    /// monitor. Empty: there is nowhere for popups to go.
    pub fn set_screens(&mut self, areas: &[Rect]) {
        if let Some(popups) = self.ui.popup_content() {
            popups.set_popup_areas(areas);
        }
        self.render_frame();
    }

    /// The window was moved or minimized by the system.
    pub fn move_window(&mut self) {
        if let Some(popups) = self.ui.popup_content() {
            popups.dismiss_popups();
        }
        self.render_frame();
    }

    /// The window gained or lost keyboard focus.
    pub fn focus_window(&mut self, focused: bool) {
        self.send_event(WindowEvent::Focused(focused));
        self.render_frame();
    }

    /// The overlays that are in windows of their own, bottom first.
    pub fn popups(&self) -> &[Popup] {
        &self.popups.list
    }

    pub(crate) fn popup_screens(&self) -> &PopupScreens {
        &self.popups
    }

    /// The pixels of one popup of the last frame, transparent where it is.
    ///
    /// Panics if there is no popup with that id.
    pub fn popup_pixels(&self, id: u64) -> &Pixels {
        &self
            .popups
            .surfaces
            .get(&id)
            .unwrap_or_else(|| panic!("no popup {id}"))
            .pixels
    }

    /// The screen as a user sees it: a desktop of one color, the window on it
    /// and the popups above. The second value is where the window's top left
    /// corner is in the picture, in physical pixels.
    pub fn screen_pixels(&self, desktop: Color) -> (Pixels, (i32, i32)) {
        self.popups.composite(&self.pixels, desktop)
    }

    /// Delivers `WindowEvent::CloseRequested`, renders the resulting frame, and
    /// returns `true` when closing was allowed (the content did not set `prevent_close`).
    pub fn request_close(&mut self) -> bool {
        let res = self.ui.handle(WindowEvent::CloseRequested);
        self.drain_requests();
        self.render_frame();
        !res.prevent_close
    }

    /// Delivers a window event as the platform would and renders the frame,
    /// for what only the system decides: its theme, motion or contrast setting.
    pub fn window_event(&mut self, event: WindowEvent) {
        self.send_event(event);
        self.render_frame();
    }

    pub(crate) fn send_event(&mut self, event: WindowEvent) {
        if let WindowEvent::ModifiersChanged(m) = event {
            self.modifiers = m;
        }
        self.ui.handle(event);
        self.drain_requests();
    }

    /// Sends a pointer event at a position in the view; the window is zoomed
    /// like a real one, so it reports the position in its own pixels.
    fn send_pointer(&mut self, kind: PointerEventKind, position: Point) {
        let zoom = self.ui.zoom();
        let position = Point::new(position.x * zoom, position.y * zoom);
        self.send_event(WindowEvent::Pointer(PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            position,
            self.modifiers,
        )));
    }

    fn drain_requests(&mut self) {
        for req in self.ui.take_requests() {
            if let HostRequest::WriteClipboard(ref text) = req {
                self.clipboard = Some(text.to_string());
            }
            self.requests.push(req);
        }
    }

    fn center_of(&self, query: &Query) -> Point {
        let id = resolve_one(&self.ui, query);
        let bounds = self.ui.bounds(id).unwrap_or_else(|| {
            panic!(
                "matched element for {query} has no bounds\n\nCurrent tree:\n{}",
                self.tree()
            )
        });
        bounds.center()
    }

    pub(crate) fn resolve_target(&self, target: Target) -> Point {
        match target {
            Target::Query(q) => self.center_of(&q),
            Target::Point(p) => p,
        }
    }

    pub(crate) fn render_frame(&mut self) {
        let frame = self.ui.frame(self.clock.get());
        let (width, height) = frame.scene.size;
        let len = width as usize * height as usize;
        let mut update = self.damage_tracker.update_scrolling(frame.scene);

        if (self.pixels.width, self.pixels.height) != (width, height) {
            self.pixels.width = width;
            self.pixels.height = height;
            self.pixels.data.resize(len, 0);
            self.pixels.data.fill(0);
        }

        if width > 0 && height > 0 {
            let mut target = CpuTarget::new(&mut self.pixels.data, width, height);
            // As the window presenter does: copy what moved, repaint the rest.
            if update
                .moved
                .is_some_and(|moved| !shift(&mut target, &moved))
            {
                update = Update::repaint(Damage::Full);
            }
            self.damage_renderer
                .render(frame.scene, &update.damage, frame.glyphs, &mut target);
            if self.verify_damage {
                let mut full = vec![0u32; len];
                self.full_renderer.render(
                    frame.scene,
                    &Damage::Full,
                    frame.glyphs,
                    &mut CpuTarget::new(&mut full, width, height),
                );
                if self.pixels.data != full {
                    let mut mismatched = 0usize;
                    let mut first = None;
                    for y in 0..height {
                        for x in 0..width {
                            let i = y as usize * width as usize + x as usize;
                            if self.pixels.data[i] != full[i] {
                                mismatched += 1;
                                if first.is_none() {
                                    first = Some((
                                        x,
                                        y,
                                        unpack_rgba(self.pixels.data[i]),
                                        unpack_rgba(full[i]),
                                    ));
                                }
                            }
                        }
                    }
                    let (fx, fy, dmg_px, full_px) = first.unwrap_or((0, 0, [0; 4], [0; 4]));
                    panic!(
                        "damage render mismatch on frame {} ({width}x{height}): \
                         {mismatched} pixels differ; first at ({fx}, {fy}): \
                         damage={dmg_px:?}, full={full_px:?}; {update:?}",
                        self.frame_count
                    );
                }
            }
        }

        self.last_damage = update.changed();
        self.frame_count += 1;
        self.popups.render(&mut self.ui, self.verify_damage);
        self.drain_requests();
    }
}
