//! What event handlers receive.

use crate::tree::NodeId;
use mara_reactive::{Scope, Signal};
use mara_types::{
    ClipboardImage, DataDropEvent, DragData, DragRequest, DragResult, FileDropEvent, ImeEvent,
    KeyEvent, Modifiers, Point, PointerButton, PointerType, SharedStr, Size,
};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

/// The event kinds an element can listen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EventKind {
    Click,
    DoubleClick,
    PointerDown,
    PointerUp,
    PointerCancel,
    PointerMove,
    PointerEnter,
    PointerLeave,
    Wheel,
    LongPress,
    Pinch,
    Link,
    KeyDown,
    KeyUp,
    Focus,
    Blur,
    Ime,
    Paste,
    PasteImage,
    FileDropEnter,
    FileDropOver,
    FileDropLeave,
    FileDrop,
    DataDropEnter,
    DataDropOver,
    DataDropLeave,
    DataDrop,
    DragEnd,
    SelectText,
}

pub(crate) type Callback = Rc<RefCell<dyn FnMut(&mut Event)>>;

#[derive(Clone)]
pub(crate) struct Handler {
    pub kind: EventKind,
    /// Runs on the way down from the root instead of on the way up.
    pub capture: bool,
    pub run: Callback,
}

/// Names one element so that an event handler can move focus to it, as arrow
/// keys do inside radio groups and tab bars. Make one with
/// [`cx.focus_handle()`](FocusExt::focus_handle) and attach it with
/// [`focus_handle`](crate::Interactive::focus_handle).
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn form(cx: Scope) -> Element {
///     let field = cx.focus_handle();
///     column()
///         .child(row().focusable(true).focus_handle(field).child("Target"))
///         .child(row().on_click_event(move |e| e.focus(field)).child("Focus it"))
/// }
/// # let ui = Ui::new(form, UiConfig::default());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusHandle(pub(crate) Signal<Option<NodeId>>);

impl FocusHandle {
    /// The element, once mounted. It may have been removed or its scope
    /// disposed since.
    pub fn get(self) -> Option<NodeId> {
        self.0.try_with(|id| *id).flatten()
    }
}

/// Focus handle constructor on [`Scope`].
pub trait FocusExt {
    /// A focus handle owned by this scope. Attach it with
    /// [`focus_handle`](crate::Interactive::focus_handle).
    fn focus_handle(self) -> FocusHandle;
}

impl FocusExt for Scope {
    #[track_caller]
    fn focus_handle(self) -> FocusHandle {
        FocusHandle(self.signal(None))
    }
}

/// One event on its way through the tree.
///
/// Not every accessor applies to every event: a key event has no position.
///
/// ```
/// use mara_ui::prelude::*;
/// let pad = row().on_pointer_down(|e| {
///     let at = e.local_position();
///     e.capture_pointer();
///     e.stop_propagation();
///     # let _ = at;
/// });
/// ```
#[derive(Clone, Debug, Default)]
pub struct Event {
    pub(crate) position: Point,
    pub(crate) local: Point,
    pub(crate) button: Option<PointerButton>,
    pub(crate) pointer_type: PointerType,
    pub(crate) modifiers: Modifiers,
    pub(crate) click_count: u32,
    pub(crate) delta: Point,
    pub(crate) key: Option<KeyEvent>,
    pub(crate) link: Option<u64>,
    pub(crate) stopped: bool,
    pub(crate) prevented: bool,
    pub(crate) capture_requested: bool,
    pub(crate) context_requested: bool,
    pub(crate) size: Size,
    pub(crate) ime: Option<ImeEvent>,
    pub(crate) pasted: Option<SharedStr>,
    pub(crate) file_drop: Option<FileDropEvent>,
    pub(crate) data_drop: Option<DataDropEvent>,
    pub(crate) drag_result: Option<DragResult>,
    pub(crate) drag_request: Option<DragRequest>,
    pub(crate) text_selection_request: Option<(usize, usize)>,
    pub(crate) copy: Option<SharedStr>,
    pub(crate) paste_requested: bool,
    pub(crate) image_requested: bool,
    pub(crate) pasted_image: Option<ClipboardImage>,
    pub(crate) focus_requested: Option<NodeId>,
    pub(crate) focus_kept: Option<FocusHandle>,
    pub(crate) blur_requested: bool,
    pub(crate) alt_alone: bool,
    pub(crate) time: Option<std::time::Instant>,
    pub(crate) copy_selection: bool,
    pub(crate) pressure: Option<f32>,
    pub(crate) tilt: Option<Point>,
    pub(crate) scale: f32,
    pub(crate) rtl: bool,
}

impl Event {
    /// Pointer position in the window, in logical pixels.
    pub fn position(&self) -> Point {
        self.position
    }

    /// Pointer position relative to the top left of the element whose handler
    /// is running, undoing its transforms.
    pub fn local_position(&self) -> Point {
        self.local
    }

    /// The button that changed, for pointer down, up and click.
    pub fn button(&self) -> Option<PointerButton> {
        self.button
    }

    /// Mouse, touch or pen.
    pub fn pointer_type(&self) -> PointerType {
        self.pointer_type
    }

    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// How hard a pen or finger presses, 0 to 1, where the device says.
    pub fn pressure(&self) -> Option<f32> {
        self.pressure
    }

    /// The pen's lean from upright in degrees, x toward the right and y
    /// toward the user, where the device says.
    pub fn tilt(&self) -> Option<Point> {
        self.tilt
    }

    /// For [`on_pinch`](crate::Interactive::on_pinch): how much the two
    /// fingers moved apart since the last event, as a factor. Above 1 zooms in.
    pub fn pinch_scale(&self) -> f32 {
        if self.scale > 0.0 { self.scale } else { 1.0 }
    }

    /// 1 for a click, 2 for a double click and so on.
    pub fn click_count(&self) -> u32 {
        self.click_count
    }

    /// Wheel movement in logical pixels. Positive y scrolls toward the top.
    pub fn delta(&self) -> Point {
        self.delta
    }

    /// When the event is handled, on the UI's clock, so that timing such as
    /// type-ahead can be tested with a fake one.
    pub fn time(&self) -> std::time::Instant {
        self.time.unwrap_or_else(std::time::Instant::now)
    }

    /// Whether the element whose handler is running is laid out
    /// [right to left](crate::Styled::direction).
    pub fn is_rtl(&self) -> bool {
        self.rtl
    }

    /// The border box size of the element whose handler is running.
    pub fn size(&self) -> Size {
        self.size
    }

    /// The input method event, for [`on_ime`](crate::Interactive::on_ime).
    pub fn ime(&self) -> Option<&ImeEvent> {
        self.ime.as_ref()
    }

    /// The clipboard's text, for [`on_paste`](crate::Interactive::on_paste).
    pub fn pasted(&self) -> Option<&str> {
        self.pasted.as_deref()
    }

    /// The OS file drag-and-drop event, for file-drop handlers.
    pub fn file_drop(&self) -> Option<&FileDropEvent> {
        self.file_drop.as_ref()
    }

    /// Dropped or hovered file paths when carried by this file-drop event.
    pub fn file_paths(&self) -> &[std::path::PathBuf] {
        match &self.file_drop {
            Some(FileDropEvent::Enter { paths, .. } | FileDropEvent::Drop { paths, .. }) => paths,
            _ => &[],
        }
    }

    /// Helper returning the first dropped path, if any.
    pub fn first_file_path(&self) -> Option<&Path> {
        self.file_paths().first().map(std::path::PathBuf::as_path)
    }

    /// The drag-and-drop event carrying text, image, or files (e.g. between Mara windows).
    pub fn data_drop(&self) -> Option<&DataDropEvent> {
        self.data_drop.as_ref()
    }

    /// Payload carried by a data-drop event, when present.
    pub fn drag_data(&self) -> Option<&DragData> {
        match &self.data_drop {
            Some(DataDropEvent::Enter { data, .. } | DataDropEvent::Drop { data, .. }) => {
                Some(data)
            }
            _ => None,
        }
    }

    /// Outcome of an outgoing drag, for [`on_drag_end`](crate::Interactive::on_drag_end).
    pub fn drag_result(&self) -> Option<DragResult> {
        self.drag_result
    }

    /// Starts an outgoing OS drag-and-drop operation with files, text, or an image.
    pub fn start_drag(&mut self, request: DragRequest) {
        self.drag_request = Some(request);
    }

    /// Character indices `(anchor, focus)` requested by assistive technology's `SetTextSelection`.
    pub fn text_selection_request(&self) -> Option<(usize, usize)> {
        self.text_selection_request
    }

    /// Puts text on the system clipboard.
    pub fn copy_to_clipboard(&mut self, text: impl Into<SharedStr>) {
        self.copy = Some(text.into());
    }

    /// Puts the selected text on the clipboard after the event, as Ctrl+C
    /// does, for a "Copy" menu item. Does nothing without a selection.
    pub fn copy_selection(&mut self) {
        self.copy_selection = true;
    }

    /// Asks for the clipboard's text. It arrives at this element's
    /// [`on_paste`](crate::Interactive::on_paste) handlers.
    pub fn request_paste(&mut self) {
        self.paste_requested = true;
    }

    /// Asks for the picture on the clipboard. It arrives later at this
    /// element's [`on_paste_image`](crate::Interactive::on_paste_image)
    /// handlers, and not at all if the clipboard holds none.
    pub fn request_paste_image(&mut self) {
        self.image_requested = true;
    }

    /// The pasted picture, for [`on_paste_image`](crate::Interactive::on_paste_image).
    pub fn pasted_image(&self) -> Option<&ClipboardImage> {
        self.pasted_image.as_ref()
    }

    /// Moves keyboard focus to the element holding `handle`, after the event.
    pub fn focus(&mut self, handle: FocusHandle) {
        self.focus_requested = handle.get();
        self.blur_requested = false;
    }

    /// Puts whatever has the keyboard now into `handle`, so that
    /// [`focus`](Self::focus) can bring it back there later. An empty handle
    /// if nothing has it. `handle` should not be attached to an element.
    pub fn remember_focus(&mut self, handle: FocusHandle) {
        self.focus_kept = Some(handle);
    }

    /// Takes the keyboard from whatever has it, after the event.
    pub fn blur(&mut self) {
        self.focus_requested = None;
        self.blur_requested = true;
    }

    /// True for the key up of Alt that was pressed and released with nothing
    /// in between: no other key or modifier, no mouse button or wheel, and the
    /// window kept the keyboard. It is what opens a menu bar.
    pub fn alt_alone(&self) -> bool {
        self.alt_alone
    }

    /// The key, for key events.
    pub fn key(&self) -> Option<&KeyEvent> {
        self.key.as_ref()
    }

    /// The id of the clicked link, for link events.
    pub fn link(&self) -> Option<u64> {
        self.link
    }

    /// No further element sees this event.
    pub fn stop_propagation(&mut self) {
        self.stopped = true;
    }

    /// Do not apply the default action (scrolling, Tab focus, keyboard click,
    /// a text field's editing).
    pub fn prevent_default(&mut self) {
        self.prevented = true;
    }

    /// Whether an earlier handler called [`prevent_default`](Self::prevent_default),
    /// for widgets whose own handling is a default action.
    pub fn default_prevented(&self) -> bool {
        self.prevented
    }

    /// Send all further events of this pointer here until it is released.
    /// Meaningful in a pointer down handler, in a long press handler, and in a
    /// pointer move handler while the primary button is held. Capturing from a
    /// move takes the press, so that lifting does not click: that is how a drag
    /// begins only once the pointer has travelled.
    pub fn capture_pointer(&mut self) {
        self.capture_requested = true;
    }

    /// Once this handler has run, does what a right click where the event
    /// happened would, which is how a finger that held still gets the menu
    /// after all.
    pub fn open_context_menu(&mut self) {
        self.context_requested = true;
    }
}
