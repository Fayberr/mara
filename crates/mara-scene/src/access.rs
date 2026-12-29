//! Plain, dependency-free accessibility tree snapshots and actions exchanged
//! between `WindowContent` (e.g. `mara-ui`) and platform adapters (e.g. AccessKit).
//!
//! Nothing is built or cached until the host calls [`WindowContent::set_access_active(true)`].

use mara_types::{Point, Rect, SharedStr};

/// Opaque identifier of a node within one window's accessibility tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AccessNodeId(pub u64);

/// Role of a node exposed to platform assistive technology.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AccessNodeRole {
    Window,
    Text,
    ScrollArea,
    Container,
    Button,
    Checkbox,
    Switch,
    Slider,
    TextInput,
    MultilineTextInput,
    Link,
    List,
    ListItem,
    Image,
    Heading,
    Dialog,
    Menu,
    MenuItem,
    Tab,
    TabList,
    Group,
    Radio,
    RadioGroup,
    ProgressBar,
    ComboBox,
    ListBox,
    ListOption,
    AlertDialog,
    Status,
    Navigation,
    Main,
    Search,
    Tree,
    TreeItem,
    Log,
}

/// Action a node currently supports from assistive technology.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AccessNodeAction {
    Click,
    Focus,
    ScrollIntoView,
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
    Increment,
    Decrement,
    SetValue,
    SetTextSelection,
    ScrollToIndex,
}

/// State flags for one accessibility node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccessNodeState {
    pub disabled: bool,
    pub hidden: bool,
    pub focusable: bool,
    pub focused: bool,
    /// Password or secret field: value, text children, and selection are never exposed.
    pub protected: bool,
    pub modal: bool,
    pub multiline: bool,
    pub selected: bool,
}

/// Caret or selection range inside a text node, in UTF-8 byte offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessTextSelection {
    pub anchor: usize,
    pub focus: usize,
}

/// Snapshot data for a single node.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessNodeData {
    pub id: AccessNodeId,
    pub parent: Option<AccessNodeId>,
    pub children: Vec<AccessNodeId>,
    pub role: AccessNodeRole,
    pub name: SharedStr,
    pub value: Option<SharedStr>,
    pub state: AccessNodeState,
    /// Bounds in logical window pixels.
    pub bounds: Rect,
    pub actions: Vec<AccessNodeAction>,
    pub scroll_offset: Option<Point>,
    pub scroll_max: Option<Point>,
    /// 1-based position within a list or virtual list.
    pub position_in_set: Option<usize>,
    /// Total number of items in a list or virtual list.
    pub size_of_set: Option<usize>,
    pub text_selection: Option<AccessTextSelection>,
    /// Owned/controlled popup or list box (e.g. autocomplete suggestions for a text field).
    pub controls: Option<AccessNodeId>,
    /// Currently active option inside a list box or owned popup.
    pub active_descendant: Option<AccessNodeId>,
    /// Misspelled ranges in UTF-8 byte offsets of `value`.
    pub invalid_ranges: Vec<(usize, usize)>,
}

/// Full or incremental update to send to an OS accessibility adapter.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessTreeUpdate {
    /// Added or changed nodes (or every node when `full` was requested).
    pub nodes: Vec<AccessNodeData>,
    /// Nodes that disappeared since the last update.
    pub removed: Vec<AccessNodeId>,
    pub root: AccessNodeId,
    pub focus: AccessNodeId,
    /// The focus is in another tree of the same window, such as a popup's:
    /// this one's window must not claim it.
    pub focus_elsewhere: bool,
}

/// Action requested by assistive technology.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccessActionRequest {
    Click(AccessNodeId),
    Focus(AccessNodeId),
    ScrollIntoView(AccessNodeId),
    ScrollUp(AccessNodeId),
    ScrollDown(AccessNodeId),
    ScrollLeft(AccessNodeId),
    ScrollRight(AccessNodeId),
    Increment(AccessNodeId),
    Decrement(AccessNodeId),
    SetValue {
        target: AccessNodeId,
        value: String,
    },
    SetTextSelection {
        target: AccessNodeId,
        anchor: usize,
        focus: usize,
    },
    ScrollToIndex {
        target: AccessNodeId,
        index: usize,
    },
}
