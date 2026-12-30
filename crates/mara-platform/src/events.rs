use mara_scene::host::ResizeEdge;
use mara_types::{
    ColorScheme, CursorIcon, ImeEvent, Key, KeyCode, KeyEvent, KeyState, Modifiers, Point,
    PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, SharedStr, Size,
    WheelDelta,
};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, Touch, TouchPhase};
use winit::keyboard::{
    Key as WinitKey, KeyCode as WinitKeyCode, ModifiersState, NamedKey, PhysicalKey,
};
use winit::window::{CursorIcon as WinitCursorIcon, ResizeDirection, Theme};

/// Per-window input translation state keeping scale factor, modifiers, and cursor position.
#[derive(Clone, Debug)]
pub struct EventTranslator {
    pub scale_factor: f64,
    pub modifiers: Modifiers,
    pub cursor_position: Point,
}

impl EventTranslator {
    /// Creates a translator initialized with the window's current scale factor.
    pub fn new(scale_factor: f64) -> Self {
        Self {
            scale_factor: sanitize_scale(scale_factor),
            modifiers: Modifiers::NONE,
            cursor_position: Point::ZERO,
        }
    }

    /// Updates the cached scale factor and returns the new `f32` value.
    pub fn set_scale_factor(&mut self, scale_factor: f64) -> f32 {
        let next = sanitize_scale(scale_factor);
        let ratio = sanitize_scale(self.scale_factor) / next;
        self.cursor_position = Point::new(
            (f64::from(self.cursor_position.x) * ratio) as f32,
            (f64::from(self.cursor_position.y) * ratio) as f32,
        );
        self.scale_factor = next;
        self.scale_factor as f32
    }

    /// Converts a physical pointer position into window-local logical pixels.
    pub fn to_logical_point(&self, pos: PhysicalPosition<f64>) -> Point {
        physical_to_logical_point(pos, self.scale_factor)
    }

    /// Converts a physical window size into logical pixels.
    pub fn to_logical_size(&self, size: PhysicalSize<u32>) -> Size {
        physical_to_logical_size(size, self.scale_factor)
    }

    /// Builds a mouse pointer event at the given logical position.
    pub fn pointer_event(&self, kind: PointerEventKind, position: Point) -> PointerEvent {
        PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            position,
            self.modifiers,
        )
    }

    /// Translates a mouse button event using the latest known cursor position.
    pub fn mouse_input(&self, state: ElementState, button: MouseButton) -> PointerEvent {
        let mapped = map_mouse_button(button);
        let kind = match state {
            ElementState::Pressed => PointerEventKind::Down(mapped),
            ElementState::Released => PointerEventKind::Up(mapped),
        };
        self.pointer_event(kind, self.cursor_position)
    }

    /// Translates a mouse wheel or touchpad scroll event at the latest cursor position.
    pub fn mouse_wheel(&self, delta: MouseScrollDelta) -> PointerEvent {
        let mapped = map_wheel_delta(delta, self.scale_factor);
        self.pointer_event(PointerEventKind::Wheel(mapped), self.cursor_position)
    }

    /// Translates a touch event, reserving `PointerId(0)` for mouse input.
    pub fn touch(&self, touch: Touch) -> PointerEvent {
        #[cfg_attr(not(windows), allow(unused_mut, reason = "only Windows adds to it"))]
        let mut event = map_touch_event(touch, self.scale_factor, self.modifiers);
        #[cfg(windows)]
        crate::pen::describe(&mut event, touch.id);
        event
    }
}

fn sanitize_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// Converts physical pixel coordinates to logical pixel coordinates.
pub fn physical_to_logical_point(pos: PhysicalPosition<f64>, scale_factor: f64) -> Point {
    let s = sanitize_scale(scale_factor);
    Point::new((pos.x / s) as f32, (pos.y / s) as f32)
}

/// Converts a physical pixel size to a logical pixel size.
pub fn physical_to_logical_size(size: PhysicalSize<u32>, scale_factor: f64) -> Size {
    let s = sanitize_scale(scale_factor);
    Size::new(
        (f64::from(size.width) / s) as f32,
        (f64::from(size.height) / s) as f32,
    )
}

/// The physical size a window of `size` takes when its scale goes from `old`
/// to `new`.
///
/// Physical sizes are rounded, so scaling them directly creeps: 150 logical
/// pixels are 188 at 125%, and 188 taken to 200% is 301, then 151 at 100%.
/// The whole logical size that rounds to `size` is what was meant.
pub(crate) fn rescaled_size(size: PhysicalSize<u32>, old: f64, new: f64) -> PhysicalSize<u32> {
    let (old, new) = (sanitize_scale(old), sanitize_scale(new));
    let side = |physical: u32| {
        let exact = f64::from(physical) / old;
        let whole = exact.round();
        let logical = if (whole * old).round() == f64::from(physical) {
            whole
        } else {
            exact
        };
        (logical * new).round() as u32
    };
    PhysicalSize::new(side(size.width), side(size.height))
}

/// Translates winit modifier flags into Mara modifiers.
pub fn map_modifiers(state: ModifiersState) -> Modifiers {
    Modifiers::new(
        state.shift_key(),
        state.control_key(),
        state.alt_key(),
        state.super_key(),
    )
}

/// Translates a winit mouse button into a Mara pointer button.
pub fn map_mouse_button(button: MouseButton) -> PointerButton {
    match button {
        MouseButton::Left => PointerButton::Primary,
        MouseButton::Right => PointerButton::Secondary,
        MouseButton::Middle => PointerButton::Middle,
        MouseButton::Back => PointerButton::Back,
        MouseButton::Forward => PointerButton::Forward,
        MouseButton::Other(n) => PointerButton::Other(n),
    }
}

/// Translates wheel deltas, converting pixel deltas from physical to logical pixels.
pub fn map_wheel_delta(delta: MouseScrollDelta, scale_factor: f64) -> WheelDelta {
    let s = sanitize_scale(scale_factor);
    match delta {
        MouseScrollDelta::LineDelta(x, y) => WheelDelta::Lines(x, y),
        MouseScrollDelta::PixelDelta(pos) => {
            WheelDelta::Pixels((pos.x / s) as f32, (pos.y / s) as f32)
        }
    }
}

/// Translates a touch event into a Mara pointer event.
pub fn map_touch_event(touch: Touch, scale_factor: f64, modifiers: Modifiers) -> PointerEvent {
    let kind = match touch.phase {
        TouchPhase::Started => PointerEventKind::Down(PointerButton::Primary),
        TouchPhase::Moved => PointerEventKind::Move,
        TouchPhase::Ended => PointerEventKind::Up(PointerButton::Primary),
        TouchPhase::Cancelled => PointerEventKind::Cancel,
    };
    let pos = physical_to_logical_point(touch.location, scale_factor);
    // Reserve PointerId(0) for PointerId::MOUSE.
    let id = PointerId(touch.id.saturating_add(1));
    let mut event = PointerEvent::new(id, kind, PointerType::Touch, pos, modifiers);
    event.pressure = touch
        .force
        .map(|force| force.normalized().clamp(0.0, 1.0) as f32)
        .filter(|p| p.is_finite());
    event
}

/// Translates a winit IME event into a Mara IME event.
pub fn map_ime_event(ime: Ime) -> ImeEvent {
    match ime {
        Ime::Enabled => ImeEvent::Enabled,
        Ime::Preedit(text, range) => {
            ImeEvent::Preedit(SharedStr::from(text), range.map(|(start, end)| start..end))
        }
        Ime::Commit(text) => ImeEvent::Commit(SharedStr::from(text)),
        Ime::Disabled => ImeEvent::Disabled,
    }
}

/// Translates a winit window theme into a Mara color scheme.
pub fn map_theme(theme: Theme) -> ColorScheme {
    match theme {
        Theme::Light => ColorScheme::Light,
        Theme::Dark => ColorScheme::Dark,
    }
}

/// Translates a Mara resize edge into a winit resize direction.
pub fn map_resize_edge(edge: ResizeEdge) -> ResizeDirection {
    match edge {
        ResizeEdge::North => ResizeDirection::North,
        ResizeEdge::NorthEast => ResizeDirection::NorthEast,
        ResizeEdge::East => ResizeDirection::East,
        ResizeEdge::SouthEast => ResizeDirection::SouthEast,
        ResizeEdge::South => ResizeDirection::South,
        ResizeEdge::SouthWest => ResizeDirection::SouthWest,
        ResizeEdge::West => ResizeDirection::West,
        ResizeEdge::NorthWest => ResizeDirection::NorthWest,
    }
}

/// Translates a Mara cursor icon into a winit cursor icon.
/// Returns `None` for `CursorIcon::Hidden`, which hides the cursor instead.
pub fn map_cursor_icon(icon: CursorIcon) -> Option<WinitCursorIcon> {
    Some(match icon {
        CursorIcon::Default => WinitCursorIcon::Default,
        CursorIcon::Hidden => return None,
        CursorIcon::Pointer => WinitCursorIcon::Pointer,
        CursorIcon::Text => WinitCursorIcon::Text,
        CursorIcon::VerticalText => WinitCursorIcon::VerticalText,
        CursorIcon::Crosshair => WinitCursorIcon::Crosshair,
        CursorIcon::Move => WinitCursorIcon::Move,
        CursorIcon::Grab => WinitCursorIcon::Grab,
        CursorIcon::Grabbing => WinitCursorIcon::Grabbing,
        CursorIcon::NotAllowed => WinitCursorIcon::NotAllowed,
        CursorIcon::NoDrop => WinitCursorIcon::NoDrop,
        CursorIcon::Wait => WinitCursorIcon::Wait,
        CursorIcon::Progress => WinitCursorIcon::Progress,
        CursorIcon::Help => WinitCursorIcon::Help,
        CursorIcon::ContextMenu => WinitCursorIcon::ContextMenu,
        CursorIcon::Cell => WinitCursorIcon::Cell,
        CursorIcon::Alias => WinitCursorIcon::Alias,
        CursorIcon::Copy => WinitCursorIcon::Copy,
        CursorIcon::AllScroll => WinitCursorIcon::AllScroll,
        CursorIcon::ColResize => WinitCursorIcon::ColResize,
        CursorIcon::RowResize => WinitCursorIcon::RowResize,
        CursorIcon::EResize => WinitCursorIcon::EResize,
        CursorIcon::NResize => WinitCursorIcon::NResize,
        CursorIcon::NeResize => WinitCursorIcon::NeResize,
        CursorIcon::NwResize => WinitCursorIcon::NwResize,
        CursorIcon::SResize => WinitCursorIcon::SResize,
        CursorIcon::SeResize => WinitCursorIcon::SeResize,
        CursorIcon::SwResize => WinitCursorIcon::SwResize,
        CursorIcon::WResize => WinitCursorIcon::WResize,
        CursorIcon::EwResize => WinitCursorIcon::EwResize,
        CursorIcon::NsResize => WinitCursorIcon::NsResize,
        CursorIcon::NeswResize => WinitCursorIcon::NeswResize,
        CursorIcon::NwseResize => WinitCursorIcon::NwseResize,
        CursorIcon::ZoomIn => WinitCursorIcon::ZoomIn,
        CursorIcon::ZoomOut => WinitCursorIcon::ZoomOut,
        _ => WinitCursorIcon::Default,
    })
}

/// Translates a winit keyboard event, preserving OS-supplied printable text (AltGr, dead keys).
pub fn map_key_event(event: &winit::event::KeyEvent, modifiers: Modifiers) -> KeyEvent {
    let state = match event.state {
        ElementState::Pressed => KeyState::Pressed,
        ElementState::Released => KeyState::Released,
    };
    let key = map_logical_key(&event.logical_key);
    let code = map_physical_key(event.physical_key);
    let text = extract_printable_text(state, event.text.as_deref(), modifiers);
    KeyEvent {
        key,
        code,
        state,
        modifiers,
        repeat: event.repeat,
        text,
    }
}

/// Filters OS-supplied text so shortcuts and control keys do not inject control bytes,
/// while preserving AltGr (`Control + Alt`), dead-key fallback strings, spaces, and Unicode.
pub fn extract_printable_text(
    state: KeyState,
    raw: Option<&str>,
    modifiers: Modifiers,
) -> Option<SharedStr> {
    if state != KeyState::Pressed {
        return None;
    }
    // Windows reports AltGr as Control+Alt; only suppress plain Ctrl or Super shortcuts.
    let is_shortcut = (modifiers.control && !modifiers.alt) || modifiers.super_key;
    if is_shortcut {
        return None;
    }
    let s = raw?;
    if s.is_empty() || s.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(SharedStr::from(s.to_owned()))
}

fn map_logical_key(key: &WinitKey) -> Key {
    match key {
        WinitKey::Character(s) => Key::Character(SharedStr::from(s.as_str().to_owned())),
        WinitKey::Dead(ch) => Key::Dead(*ch),
        WinitKey::Named(named) => match named {
            NamedKey::Alt => Key::Alt,
            NamedKey::AltGraph => Key::AltGraph,
            NamedKey::ArrowDown => Key::ArrowDown,
            NamedKey::ArrowLeft => Key::ArrowLeft,
            NamedKey::ArrowRight => Key::ArrowRight,
            NamedKey::ArrowUp => Key::ArrowUp,
            NamedKey::Backspace => Key::Backspace,
            NamedKey::CapsLock => Key::CapsLock,
            NamedKey::ContextMenu => Key::ContextMenu,
            NamedKey::Control => Key::Control,
            NamedKey::Delete => Key::Delete,
            NamedKey::End => Key::End,
            NamedKey::Enter => Key::Enter,
            NamedKey::Escape => Key::Escape,
            NamedKey::Home => Key::Home,
            NamedKey::Insert => Key::Insert,
            NamedKey::NumLock => Key::NumLock,
            NamedKey::PageDown => Key::PageDown,
            NamedKey::PageUp => Key::PageUp,
            NamedKey::Pause => Key::Pause,
            NamedKey::PrintScreen => Key::PrintScreen,
            NamedKey::ScrollLock => Key::ScrollLock,
            NamedKey::Shift => Key::Shift,
            NamedKey::Space => Key::Space,
            NamedKey::Super | NamedKey::Meta => Key::Super,
            NamedKey::Tab => Key::Tab,
            NamedKey::F1 => Key::Function(1),
            NamedKey::F2 => Key::Function(2),
            NamedKey::F3 => Key::Function(3),
            NamedKey::F4 => Key::Function(4),
            NamedKey::F5 => Key::Function(5),
            NamedKey::F6 => Key::Function(6),
            NamedKey::F7 => Key::Function(7),
            NamedKey::F8 => Key::Function(8),
            NamedKey::F9 => Key::Function(9),
            NamedKey::F10 => Key::Function(10),
            NamedKey::F11 => Key::Function(11),
            NamedKey::F12 => Key::Function(12),
            NamedKey::F13 => Key::Function(13),
            NamedKey::F14 => Key::Function(14),
            NamedKey::F15 => Key::Function(15),
            NamedKey::F16 => Key::Function(16),
            NamedKey::F17 => Key::Function(17),
            NamedKey::F18 => Key::Function(18),
            NamedKey::F19 => Key::Function(19),
            NamedKey::F20 => Key::Function(20),
            NamedKey::F21 => Key::Function(21),
            NamedKey::F22 => Key::Function(22),
            NamedKey::F23 => Key::Function(23),
            NamedKey::F24 => Key::Function(24),
            _ => Key::Unidentified,
        },
        WinitKey::Unidentified(_) => Key::Unidentified,
    }
}

fn map_physical_key(physical: PhysicalKey) -> KeyCode {
    let PhysicalKey::Code(code) = physical else {
        return KeyCode::Unidentified;
    };
    match code {
        WinitKeyCode::Backquote => KeyCode::Backquote,
        WinitKeyCode::Backslash => KeyCode::Backslash,
        WinitKeyCode::BracketLeft => KeyCode::BracketLeft,
        WinitKeyCode::BracketRight => KeyCode::BracketRight,
        WinitKeyCode::Comma => KeyCode::Comma,
        WinitKeyCode::Equal => KeyCode::Equal,
        WinitKeyCode::IntlBackslash => KeyCode::IntlBackslash,
        WinitKeyCode::IntlRo => KeyCode::IntlRo,
        WinitKeyCode::IntlYen => KeyCode::IntlYen,
        WinitKeyCode::KeyA => KeyCode::KeyA,
        WinitKeyCode::KeyB => KeyCode::KeyB,
        WinitKeyCode::KeyC => KeyCode::KeyC,
        WinitKeyCode::KeyD => KeyCode::KeyD,
        WinitKeyCode::KeyE => KeyCode::KeyE,
        WinitKeyCode::KeyF => KeyCode::KeyF,
        WinitKeyCode::KeyG => KeyCode::KeyG,
        WinitKeyCode::KeyH => KeyCode::KeyH,
        WinitKeyCode::KeyI => KeyCode::KeyI,
        WinitKeyCode::KeyJ => KeyCode::KeyJ,
        WinitKeyCode::KeyK => KeyCode::KeyK,
        WinitKeyCode::KeyL => KeyCode::KeyL,
        WinitKeyCode::KeyM => KeyCode::KeyM,
        WinitKeyCode::KeyN => KeyCode::KeyN,
        WinitKeyCode::KeyO => KeyCode::KeyO,
        WinitKeyCode::KeyP => KeyCode::KeyP,
        WinitKeyCode::KeyQ => KeyCode::KeyQ,
        WinitKeyCode::KeyR => KeyCode::KeyR,
        WinitKeyCode::KeyS => KeyCode::KeyS,
        WinitKeyCode::KeyT => KeyCode::KeyT,
        WinitKeyCode::KeyU => KeyCode::KeyU,
        WinitKeyCode::KeyV => KeyCode::KeyV,
        WinitKeyCode::KeyW => KeyCode::KeyW,
        WinitKeyCode::KeyX => KeyCode::KeyX,
        WinitKeyCode::KeyY => KeyCode::KeyY,
        WinitKeyCode::KeyZ => KeyCode::KeyZ,
        WinitKeyCode::Digit0 => KeyCode::Digit0,
        WinitKeyCode::Digit1 => KeyCode::Digit1,
        WinitKeyCode::Digit2 => KeyCode::Digit2,
        WinitKeyCode::Digit3 => KeyCode::Digit3,
        WinitKeyCode::Digit4 => KeyCode::Digit4,
        WinitKeyCode::Digit5 => KeyCode::Digit5,
        WinitKeyCode::Digit6 => KeyCode::Digit6,
        WinitKeyCode::Digit7 => KeyCode::Digit7,
        WinitKeyCode::Digit8 => KeyCode::Digit8,
        WinitKeyCode::Digit9 => KeyCode::Digit9,
        WinitKeyCode::Minus => KeyCode::Minus,
        WinitKeyCode::Period => KeyCode::Period,
        WinitKeyCode::Quote => KeyCode::Quote,
        WinitKeyCode::Semicolon => KeyCode::Semicolon,
        WinitKeyCode::Slash => KeyCode::Slash,
        WinitKeyCode::AltLeft => KeyCode::AltLeft,
        WinitKeyCode::AltRight => KeyCode::AltRight,
        WinitKeyCode::ControlLeft => KeyCode::ControlLeft,
        WinitKeyCode::ControlRight => KeyCode::ControlRight,
        WinitKeyCode::ShiftLeft => KeyCode::ShiftLeft,
        WinitKeyCode::ShiftRight => KeyCode::ShiftRight,
        WinitKeyCode::SuperLeft => KeyCode::SuperLeft,
        WinitKeyCode::SuperRight => KeyCode::SuperRight,
        WinitKeyCode::Backspace => KeyCode::Backspace,
        WinitKeyCode::CapsLock => KeyCode::CapsLock,
        WinitKeyCode::ContextMenu => KeyCode::ContextMenu,
        WinitKeyCode::Enter => KeyCode::Enter,
        WinitKeyCode::Space => KeyCode::Space,
        WinitKeyCode::Tab => KeyCode::Tab,
        WinitKeyCode::Delete => KeyCode::Delete,
        WinitKeyCode::End => KeyCode::End,
        WinitKeyCode::Home => KeyCode::Home,
        WinitKeyCode::Insert => KeyCode::Insert,
        WinitKeyCode::PageDown => KeyCode::PageDown,
        WinitKeyCode::PageUp => KeyCode::PageUp,
        WinitKeyCode::ArrowDown => KeyCode::ArrowDown,
        WinitKeyCode::ArrowLeft => KeyCode::ArrowLeft,
        WinitKeyCode::ArrowRight => KeyCode::ArrowRight,
        WinitKeyCode::ArrowUp => KeyCode::ArrowUp,
        WinitKeyCode::NumLock => KeyCode::NumLock,
        WinitKeyCode::Numpad0 => KeyCode::NumpadDigit(0),
        WinitKeyCode::Numpad1 => KeyCode::NumpadDigit(1),
        WinitKeyCode::Numpad2 => KeyCode::NumpadDigit(2),
        WinitKeyCode::Numpad3 => KeyCode::NumpadDigit(3),
        WinitKeyCode::Numpad4 => KeyCode::NumpadDigit(4),
        WinitKeyCode::Numpad5 => KeyCode::NumpadDigit(5),
        WinitKeyCode::Numpad6 => KeyCode::NumpadDigit(6),
        WinitKeyCode::Numpad7 => KeyCode::NumpadDigit(7),
        WinitKeyCode::Numpad8 => KeyCode::NumpadDigit(8),
        WinitKeyCode::Numpad9 => KeyCode::NumpadDigit(9),
        WinitKeyCode::NumpadAdd => KeyCode::NumpadAdd,
        WinitKeyCode::NumpadDecimal => KeyCode::NumpadDecimal,
        WinitKeyCode::NumpadDivide => KeyCode::NumpadDivide,
        WinitKeyCode::NumpadEnter => KeyCode::NumpadEnter,
        WinitKeyCode::NumpadEqual => KeyCode::NumpadEqual,
        WinitKeyCode::NumpadMultiply => KeyCode::NumpadMultiply,
        WinitKeyCode::NumpadSubtract => KeyCode::NumpadSubtract,
        WinitKeyCode::Escape => KeyCode::Escape,
        WinitKeyCode::F1 => KeyCode::Function(1),
        WinitKeyCode::F2 => KeyCode::Function(2),
        WinitKeyCode::F3 => KeyCode::Function(3),
        WinitKeyCode::F4 => KeyCode::Function(4),
        WinitKeyCode::F5 => KeyCode::Function(5),
        WinitKeyCode::F6 => KeyCode::Function(6),
        WinitKeyCode::F7 => KeyCode::Function(7),
        WinitKeyCode::F8 => KeyCode::Function(8),
        WinitKeyCode::F9 => KeyCode::Function(9),
        WinitKeyCode::F10 => KeyCode::Function(10),
        WinitKeyCode::F11 => KeyCode::Function(11),
        WinitKeyCode::F12 => KeyCode::Function(12),
        WinitKeyCode::F13 => KeyCode::Function(13),
        WinitKeyCode::F14 => KeyCode::Function(14),
        WinitKeyCode::F15 => KeyCode::Function(15),
        WinitKeyCode::F16 => KeyCode::Function(16),
        WinitKeyCode::F17 => KeyCode::Function(17),
        WinitKeyCode::F18 => KeyCode::Function(18),
        WinitKeyCode::F19 => KeyCode::Function(19),
        WinitKeyCode::F20 => KeyCode::Function(20),
        WinitKeyCode::F21 => KeyCode::Function(21),
        WinitKeyCode::F22 => KeyCode::Function(22),
        WinitKeyCode::F23 => KeyCode::Function(23),
        WinitKeyCode::F24 => KeyCode::Function(24),
        WinitKeyCode::Pause => KeyCode::Pause,
        WinitKeyCode::PrintScreen => KeyCode::PrintScreen,
        WinitKeyCode::ScrollLock => KeyCode::ScrollLock,
        _ => KeyCode::Unidentified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_keeps_its_logical_size_through_any_run_of_scales() {
        let mut size = PhysicalSize::new(260, 150);
        let mut scale = 1.0;
        for next in [1.25, 2.0, 1.0, 1.75, 1.25, 2.0, 1.5, 1.25, 1.0] {
            size = rescaled_size(size, scale, next);
            scale = next;
        }
        assert_eq!(size, PhysicalSize::new(260, 150));
        // A size the user dragged to between two logical pixels settles.
        let odd = rescaled_size(PhysicalSize::new(401, 301), 1.5, 1.0);
        assert_eq!(odd, PhysicalSize::new(267, 201));
        assert_eq!(rescaled_size(odd, 1.0, 1.5), PhysicalSize::new(401, 302));
    }

    #[test]
    fn pointer_and_click_positions_convert_to_logical_pixels() {
        let mut tr = EventTranslator::new(2.0);
        tr.cursor_position = tr.to_logical_point(PhysicalPosition::new(300.0, 150.0));
        tr.modifiers = Modifiers::SHIFT;

        let ev = tr.mouse_input(ElementState::Pressed, MouseButton::Left);
        assert_eq!(ev.position, Point::new(150.0, 75.0));
        assert_eq!(ev.kind, PointerEventKind::Down(PointerButton::Primary));
        assert_eq!(ev.modifiers, Modifiers::SHIFT);
        assert_eq!(ev.id, PointerId::MOUSE);
    }

    #[test]
    fn click_without_a_move_after_dpi_change_uses_new_logical_coordinates() {
        let mut tr = EventTranslator::new(1.0);
        let physical = PhysicalPosition::new(150.0, 90.0);
        tr.cursor_position = tr.to_logical_point(physical);
        tr.set_scale_factor(1.5);

        let click = tr.mouse_input(ElementState::Pressed, MouseButton::Left);
        assert_eq!(click.position, tr.to_logical_point(physical));
        let scroll = tr.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0));
        assert_eq!(scroll.position, click.position);
    }

    #[test]
    fn wheel_distinguishes_lines_from_logical_pixels() {
        assert_eq!(
            map_wheel_delta(MouseScrollDelta::LineDelta(1.0, -3.0), 2.0),
            WheelDelta::Lines(1.0, -3.0)
        );
        assert_eq!(
            map_wheel_delta(
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(24.0, -48.0)),
                2.0
            ),
            WheelDelta::Pixels(12.0, -24.0)
        );
    }

    #[test]
    fn printable_text_preserves_altgr_and_dead_key_sequences_but_drops_control() {
        let altgr = Modifiers::CONTROL | Modifiers::ALT;
        assert_eq!(
            extract_printable_text(KeyState::Pressed, Some("@"), altgr).as_deref(),
            Some("@")
        );
        assert_eq!(
            extract_printable_text(KeyState::Pressed, Some("€"), altgr).as_deref(),
            Some("€")
        );
        // Uncombined dead key fallback string from Windows/Linux.
        assert_eq!(
            extract_printable_text(KeyState::Pressed, Some("^b"), Modifiers::NONE).as_deref(),
            Some("^b")
        );
        // Plain Ctrl+A and Enter control byte are filtered.
        assert_eq!(
            extract_printable_text(KeyState::Pressed, Some("\x01"), Modifiers::CONTROL),
            None
        );
        assert_eq!(
            extract_printable_text(KeyState::Pressed, Some(" "), Modifiers::CONTROL),
            None
        );
        assert_eq!(
            extract_printable_text(KeyState::Pressed, Some("\r"), Modifiers::NONE),
            None
        );
        // Released keys never inject text.
        assert_eq!(
            extract_printable_text(KeyState::Released, Some("a"), Modifiers::NONE),
            None
        );
    }

    #[test]
    fn ime_events_convert_ranges_and_text() {
        assert_eq!(map_ime_event(Ime::Enabled), ImeEvent::Enabled);
        assert_eq!(
            map_ime_event(Ime::Preedit("かん".to_owned(), Some((0, 6)))),
            ImeEvent::Preedit(SharedStr::from("かん"), Some(0..6))
        );
        assert_eq!(
            map_ime_event(Ime::Commit("漢".to_owned())),
            ImeEvent::Commit(SharedStr::from("漢"))
        );
        assert_eq!(map_ime_event(Ime::Disabled), ImeEvent::Disabled);
    }

    #[test]
    fn cursor_hidden_maps_to_none() {
        assert_eq!(map_cursor_icon(CursorIcon::Hidden), None);
        assert_eq!(
            map_cursor_icon(CursorIcon::Pointer),
            Some(WinitCursorIcon::Pointer)
        );
        assert_eq!(
            map_cursor_icon(CursorIcon::NwseResize),
            Some(WinitCursorIcon::NwseResize)
        );
    }

    #[test]
    fn modifiers_and_theme_translate() {
        let mut ms = ModifiersState::empty();
        ms.set(ModifiersState::SHIFT, true);
        ms.set(ModifiersState::SUPER, true);
        assert_eq!(map_modifiers(ms), Modifiers::new(true, false, false, true));
        assert_eq!(map_theme(Theme::Light), ColorScheme::Light);
        assert_eq!(map_theme(Theme::Dark), ColorScheme::Dark);
    }

    #[test]
    fn physical_to_logical_to_physical_is_exact_for_common_scales() {
        for scale in [1.0_f64, 1.25, 1.333, 1.5, 1.75, 2.0] {
            let tr = EventTranslator::new(scale);
            let host_scale = scale as f32;
            for width in 1..=4096_u32 {
                let logical = tr.to_logical_size(PhysicalSize::new(width, width));
                let roundtrip = (logical.width * host_scale).round().max(0.0) as u32;
                assert_eq!(
                    roundtrip, width,
                    "width {width} at scale {scale} -> logical {} -> {roundtrip}",
                    logical.width
                );
            }
        }
    }

    #[test]
    fn touch_id_does_not_collide_with_mouse_id() {
        let ev = map_touch_event(
            Touch {
                device_id: winit::event::DeviceId::dummy(),
                phase: TouchPhase::Started,
                location: PhysicalPosition::new(100.0, 200.0),
                force: None,
                id: 0,
            },
            2.0,
            Modifiers::NONE,
        );
        assert_eq!(ev.id, PointerId(1));
        assert_eq!(ev.pointer_type, PointerType::Touch);
        assert_eq!(ev.position, Point::new(50.0, 100.0));
        assert_eq!(ev.kind, PointerEventKind::Down(PointerButton::Primary));
    }
}
