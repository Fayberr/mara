use crate::{Color, Point, SharedStr, Size};
use std::ops::{BitOr, BitOrAssign, Range};
use std::sync::Arc;

/// Modifiers active when an input event was generated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub super_key: bool,
}

impl Modifiers {
    pub const NONE: Self = Self::new(false, false, false, false);
    pub const SHIFT: Self = Self::new(true, false, false, false);
    pub const CONTROL: Self = Self::new(false, true, false, false);
    pub const ALT: Self = Self::new(false, false, true, false);
    pub const SUPER: Self = Self::new(false, false, false, true);

    pub const fn new(shift: bool, control: bool, alt: bool, super_key: bool) -> Self {
        Self {
            shift,
            control,
            alt,
            super_key,
        }
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.shift || !other.shift)
            && (self.control || !other.control)
            && (self.alt || !other.alt)
            && (self.super_key || !other.super_key)
    }
}

impl BitOr for Modifiers {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self::new(
            self.shift || rhs.shift,
            self.control || rhs.control,
            self.alt || rhs.alt,
            self.super_key || rhs.super_key,
        )
    }
}

impl BitOrAssign for Modifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = *self | rhs;
    }
}

/// Identifies a pointer across events. Touch and pen contacts can coexist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PointerId(pub u64);

impl PointerId {
    pub const MOUSE: Self = Self(0);
}

/// The source of a pointer event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointerType {
    #[default]
    Mouse,
    Touch,
    Pen,
}

/// The button that changed during a pointer event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
    Back,
    Forward,
    Other(u16),
}

/// Scrolling in wheel lines or logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WheelDelta {
    Lines(f32, f32),
    Pixels(f32, f32),
}

/// The change a pointer event reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerEventKind {
    Enter,
    Leave,
    Move,
    Down(PointerButton),
    Up(PointerButton),
    Cancel,
    Wheel(WheelDelta),
}

/// A pointer update in window-local logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerEvent {
    pub id: PointerId,
    pub kind: PointerEventKind,
    pub pointer_type: PointerType,
    pub position: Point,
    pub modifiers: Modifiers,
    /// How hard a pen or finger presses, 0 to 1, where the device says.
    pub pressure: Option<f32>,
    /// The pen's lean from upright in degrees, x toward the right and y
    /// toward the user, where the device says.
    pub tilt: Option<Point>,
}

impl PointerEvent {
    pub const fn new(
        id: PointerId,
        kind: PointerEventKind,
        pointer_type: PointerType,
        position: Point,
        modifiers: Modifiers,
    ) -> Self {
        Self {
            id,
            kind,
            pointer_type,
            position,
            modifiers,
            pressure: None,
            tilt: None,
        }
    }
}

/// The logical meaning of a key under the current keyboard layout.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Key {
    Character(SharedStr),
    Dead(Option<char>),
    Unidentified,
    Alt,
    AltGraph,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    Backspace,
    CapsLock,
    ContextMenu,
    Control,
    Delete,
    End,
    Enter,
    Escape,
    Function(u8),
    Home,
    Insert,
    NumLock,
    PageDown,
    PageUp,
    Pause,
    PrintScreen,
    ScrollLock,
    Shift,
    Space,
    Super,
    Tab,
}

/// A physical keyboard position, independent of the current keyboard layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum KeyCode {
    Unidentified,
    Backquote,
    Backslash,
    BracketLeft,
    BracketRight,
    Comma,
    Equal,
    IntlBackslash,
    IntlRo,
    IntlYen,
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Minus,
    Period,
    Quote,
    Semicolon,
    Slash,
    AltLeft,
    AltRight,
    ControlLeft,
    ControlRight,
    ShiftLeft,
    ShiftRight,
    SuperLeft,
    SuperRight,
    Backspace,
    CapsLock,
    ContextMenu,
    Enter,
    Space,
    Tab,
    Delete,
    End,
    Home,
    Insert,
    PageDown,
    PageUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    NumLock,
    NumpadDigit(u8),
    NumpadAdd,
    NumpadDecimal,
    NumpadDivide,
    NumpadEnter,
    NumpadEqual,
    NumpadMultiply,
    NumpadSubtract,
    Escape,
    Function(u8),
    Pause,
    PrintScreen,
    ScrollLock,
}

/// A key press or release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyState {
    Pressed,
    Released,
}

/// Keyboard input with layout-aware key, physical code, and OS-supplied printable text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub code: KeyCode,
    pub state: KeyState,
    pub modifiers: Modifiers,
    pub repeat: bool,
    pub text: Option<SharedStr>,
}

impl KeyEvent {
    pub fn new(key: Key, code: KeyCode, state: KeyState, modifiers: Modifiers) -> Self {
        Self {
            key,
            code,
            state,
            modifiers,
            repeat: false,
            text: None,
        }
    }
}

/// Input method lifecycle and text. Preedit selection uses UTF-8 byte indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeEvent {
    Enabled,
    Preedit(SharedStr, Option<Range<usize>>),
    Commit(SharedStr),
    Disabled,
}

/// A platform-independent cursor icon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CursorIcon {
    #[default]
    Default,
    Hidden,
    Pointer,
    Text,
    VerticalText,
    Crosshair,
    Move,
    Grab,
    Grabbing,
    NotAllowed,
    NoDrop,
    Wait,
    Progress,
    Help,
    ContextMenu,
    Cell,
    Alias,
    Copy,
    AllScroll,
    ColResize,
    RowResize,
    EResize,
    NResize,
    NeResize,
    NwResize,
    SResize,
    SeResize,
    SwResize,
    WResize,
    EwResize,
    NsResize,
    NeswResize,
    NwseResize,
    /// Windows has no system cursor for this and shows the arrow.
    ZoomIn,
    /// Windows has no system cursor for this and shows the arrow.
    ZoomOut,
}

/// Straight RGBA8 image data transferred through the OS clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardImage {
    pub width: u32,
    pub height: u32,
    /// Row-major straight RGBA8 pixels (`width * height * 4` bytes).
    pub rgba: Arc<[u8]>,
}

impl ClipboardImage {
    /// Returns `true` when `rgba` matches `width * height * 4` without overflow.
    pub fn has_valid_len(&self) -> bool {
        (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|px| px.checked_mul(4))
            .is_some_and(|expected| expected == self.rgba.len())
    }
}

/// An event sent by a window host to a UI.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum WindowEvent {
    Pointer(PointerEvent),
    Key(KeyEvent),
    Ime(ImeEvent),
    ModifiersChanged(Modifiers),
    Focused(bool),
    /// The new content size in logical pixels.
    Resized(Size),
    /// The new number of physical pixels per logical pixel.
    ScaleFactorChanged(f32),
    /// The user switched the system theme.
    ColorSchemeChanged(ColorScheme),
    /// The user turned the system's animations off (`true`) or on.
    ReducedMotionChanged(bool),
    /// The user turned the system's high contrast mode on or off.
    HighContrastChanged(bool),
    /// The accent color the user picked for the system, or `None` where there is none. Sent,
    /// like the next two, to windows that asked with `HostRequest::FollowSystemLook`.
    AccentColorChanged(Option<Color>),
    /// How much larger than normal the user wants text, 1.0 for normal.
    TextScaleChanged(f32),
    /// The user turned the system's transparency effects off (`true`) or on.
    LessTransparencyChanged(bool),
    /// How far the screen's own shape, such as a notch or round corners, reaches into the window
    /// from each edge, in logical pixels. No system that Mara runs on has such screens or says so
    /// yet; this is for hosts that know.
    SafeAreaChanged(crate::Insets),
    /// Where the keyboard on the screen lies over the window, in logical pixels from its top
    /// left, or `None` once it is gone.
    KeyboardAreaChanged(Option<crate::Rect>),
    /// `true` while no part of the window is visible.
    Occluded(bool),
    /// The window became maximized or was restored.
    Maximized(bool),
    /// The window entered or exited fullscreen mode.
    Fullscreen(bool),
    /// The window moved or was resized while neither maximized, fullscreen nor
    /// minimized.
    Bounds(crate::WindowBounds),
    /// The answer to a clipboard read. `None` when the clipboard holds no text.
    ClipboardText(Option<SharedStr>),
    /// The answer to a clipboard image read. `None` when the clipboard holds no image.
    ClipboardImage(Option<ClipboardImage>),
    /// A file drag-and-drop event from the OS.
    FileDrop(crate::FileDropEvent),
    /// A drag-and-drop event carrying text, image, or files (e.g. between Mara windows).
    DataDrop(crate::DataDropEvent),
    /// An outgoing drag started with `HostRequest::StartDrag` finished.
    DragEnded(crate::DragResult),
    /// The active windowing backend's capabilities for non-normal windows.
    Capabilities(Box<crate::WindowCapabilities>),
    /// The window is now painted by the graphics card, or by the processor again (`false`, as
    /// every window starts). With 3D pictures in the build, `false` also comes once it is settled
    /// that the card will not.
    GraphicsCard(bool),
    /// Connected monitors, their bounds, work areas, or scales changed.
    MonitorsChanged(Vec<crate::MonitorInfo>),
    /// A requested non-normal window setting could not be honoured.
    UnsupportedSetting {
        setting: crate::WindowSetting,
        reason: SharedStr,
    },
    CloseRequested,
}

/// The system's light or dark preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorScheme {
    Light,
    #[default]
    Dark,
}
