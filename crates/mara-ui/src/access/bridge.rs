//! Lazy, incremental bridge between `mara_ui::AccessTree` and `mara_scene::host`.
//!
//! Zero memory is held while inactive; deactivating drops the cached snapshots.

use super::{AccessAction, AccessNode, AccessRole};
use crate::style::Role;
use crate::tree::NodeId;
use crate::ui::Ui;
use mara_scene::host::{
    AccessActionRequest, AccessNodeAction, AccessNodeData, AccessNodeId, AccessNodeRole,
    AccessNodeState, AccessTextSelection, AccessTreeUpdate,
};
use mara_types::Rect;
use rustc_hash::{FxHashMap, FxHashSet};

/// What a platform accessibility adapter was last sent.
#[derive(Default)]
struct Sent {
    nodes: FxHashMap<AccessNodeId, AccessNodeData>,
    focus: Option<AccessNodeId>,
    focus_elsewhere: bool,
    /// The tree may have changed since.
    stale: bool,
}

/// The window's snapshots, and one per popup where those have their own trees.
#[derive(Default)]
pub(crate) struct AccessBridge {
    window: Sent,
    popups: FxHashMap<u64, Sent>,
}

impl AccessBridge {
    /// The window's tree for `None`, else the tree of that popup. With `split`,
    /// each popup's content is only in its own.
    pub(crate) fn take_update(
        &mut self,
        ui: &Ui,
        popup: Option<u64>,
        split: bool,
        full: bool,
    ) -> Option<AccessTreeUpdate> {
        if ui.access_changed() {
            // One flag for every tree: note it for all of them.
            self.window.stale = true;
            self.popups.values_mut().for_each(|sent| sent.stale = true);
            ui.tree.access_changed.set(false);
        }
        let roots = if split { ui.popup_roots() } else { Vec::new() };
        self.popups
            .retain(|key, _| roots.iter().any(|(_, open)| open == key));
        let sent = match popup {
            None => &mut self.window,
            Some(key) => {
                if !roots.iter().any(|&(_, open)| open == key) {
                    return None;
                }
                self.popups.entry(key).or_insert_with(|| Sent {
                    stale: true,
                    ..Sent::default()
                })
            }
        };
        // A window's tree starts out stale: nothing was ever sent.
        if !full && !sent.stale && !sent.nodes.is_empty() {
            return None;
        }
        sent.stale = false;
        let tree = ui.access_tree();

        // Which popup each node is shown in, parents first as they come.
        let mut shown_in = FxHashMap::default();
        let mut root = None;
        let mut nodes = Vec::new();
        let mut seen = FxHashSet::default();
        let mut protected_ids = FxHashSet::default();
        for node in tree.iter() {
            let here = roots
                .iter()
                .find(|&&(id, _)| id == node.id)
                .map(|&(_, key)| key)
                .or_else(|| node.parent.and_then(|p| shown_in.get(&p).copied()));
            if let Some(key) = here {
                shown_in.insert(node.id, key);
            }
            if node.parent.is_some_and(|p| protected_ids.contains(&p)) {
                protected_ids.insert(node.id);
                continue;
            }
            if node.state.protected {
                protected_ids.insert(node.id);
            }
            if here != popup {
                continue;
            }
            let mut data = convert_node(node, ui.zoom());
            data.children
                .retain(|child| !roots.iter().any(|&(id, _)| to_id(id) == *child));
            if root.is_none() {
                root = Some(data.id);
                if popup.is_some() {
                    data.parent = None;
                    data.role = AccessNodeRole::Window;
                }
            }
            seen.insert(data.id);
            if full || sent.nodes.get(&data.id) != Some(&data) {
                nodes.push(data);
            }
        }
        let root = root?;
        let focused = tree.focus().map(to_id);
        let focus = focused.filter(|id| seen.contains(id));
        // A popup's tree claims the focus only when it is inside.
        let focus_elsewhere = match popup {
            None => focused.is_some() && focus.is_none(),
            Some(_) => focus.is_none(),
        };
        let focus = focus.unwrap_or(root);
        let mut removed = Vec::new();
        if !full {
            removed.extend(sent.nodes.keys().filter(|id| !seen.contains(id)));
        }

        if !full
            && nodes.is_empty()
            && removed.is_empty()
            && sent.focus == Some(focus)
            && sent.focus_elsewhere == focus_elsewhere
        {
            return None;
        }

        // Update cache in place without retaining removed entries.
        sent.nodes.retain(|id, _| seen.contains(id));
        for node in &nodes {
            sent.nodes.insert(node.id, node.clone());
        }
        sent.focus = Some(focus);
        sent.focus_elsewhere = focus_elsewhere;

        Some(AccessTreeUpdate {
            nodes,
            removed,
            root,
            focus,
            focus_elsewhere,
        })
    }
}

pub(crate) fn apply_request(ui: &mut Ui, request: AccessActionRequest) -> bool {
    match request {
        AccessActionRequest::Click(id) => {
            ui.perform_access_action(from_id(id), AccessAction::Click)
        }
        AccessActionRequest::Focus(id) => {
            ui.perform_access_action(from_id(id), AccessAction::Focus)
        }
        AccessActionRequest::ScrollIntoView(id) => {
            ui.perform_access_action(from_id(id), AccessAction::ScrollIntoView)
        }
        AccessActionRequest::ScrollUp(id) => {
            ui.perform_access_action(from_id(id), AccessAction::ScrollUp)
        }
        AccessActionRequest::ScrollDown(id) => {
            ui.perform_access_action(from_id(id), AccessAction::ScrollDown)
        }
        AccessActionRequest::ScrollLeft(id) => {
            ui.perform_access_action(from_id(id), AccessAction::ScrollLeft)
        }
        AccessActionRequest::ScrollRight(id) => {
            ui.perform_access_action(from_id(id), AccessAction::ScrollRight)
        }
        AccessActionRequest::Increment(id) => {
            ui.perform_access_action(from_id(id), AccessAction::Increment)
        }
        AccessActionRequest::Decrement(id) => {
            ui.perform_access_action(from_id(id), AccessAction::Decrement)
        }
        AccessActionRequest::SetValue { target, value } => {
            ui.set_access_value(from_id(target), &value)
        }
        AccessActionRequest::SetTextSelection {
            target,
            anchor,
            focus,
        } => ui.set_access_selection(from_id(target), anchor, focus),
        AccessActionRequest::ScrollToIndex { target, index } => {
            ui.scroll_access_to_index(from_id(target), index)
        }
        _ => false,
    }
}

fn to_id(id: NodeId) -> AccessNodeId {
    AccessNodeId(id.as_u64())
}

fn from_id(id: AccessNodeId) -> NodeId {
    NodeId::from_u64(id.0)
}

fn convert_node(node: &AccessNode, zoom: f32) -> AccessNodeData {
    let protected = node.state.protected;
    let bounds = node.bounds;
    AccessNodeData {
        id: to_id(node.id),
        parent: node.parent.map(to_id),
        // Never leak child nodes (e.g. text runs) inside a password field to the OS.
        children: if protected {
            Vec::new()
        } else {
            node.children.iter().copied().map(to_id).collect()
        },
        role: convert_role(node.role, node.multiline),
        name: node.name.clone(),
        value: if protected { None } else { node.value.clone() },
        state: AccessNodeState {
            disabled: node.state.disabled,
            hidden: node.state.hidden,
            focusable: node.state.focusable,
            focused: node.state.focused,
            protected,
            modal: node.state.modal,
            multiline: node.multiline,
            selected: node.state.selected,
        },
        // The adapter uses the window scale. Compare already zoomed bounds
        // so a zoom change is sent even for nodes whose local box is fixed.
        bounds: Rect::new(
            bounds.x * zoom,
            bounds.y * zoom,
            bounds.width * zoom,
            bounds.height * zoom,
        ),
        actions: node
            .actions
            .iter()
            .copied()
            .filter_map(convert_action)
            .collect(),
        scroll_offset: node.scroll.map(|s| s.offset),
        scroll_max: node.scroll.map(|s| s.max),
        position_in_set: node.position_in_set,
        size_of_set: node.size_of_set,
        detail: node.detail,
        text_selection: if protected {
            None
        } else {
            node.text_selection
                .map(|(anchor, focus)| AccessTextSelection { anchor, focus })
        },
        controls: node.controls.map(to_id),
        active_descendant: node.active_descendant.map(to_id),
        invalid_ranges: if protected {
            Vec::new()
        } else {
            node.invalid_ranges.clone()
        },
    }
}

fn convert_role(role: AccessRole, multiline: bool) -> AccessNodeRole {
    match role {
        AccessRole::Window => AccessNodeRole::Window,
        AccessRole::Text => AccessNodeRole::Text,
        AccessRole::ScrollArea => AccessNodeRole::ScrollArea,
        AccessRole::Container => AccessNodeRole::Container,
        AccessRole::Widget(role) => match role {
            Role::Button => AccessNodeRole::Button,
            Role::Checkbox => AccessNodeRole::Checkbox,
            Role::Switch => AccessNodeRole::Switch,
            Role::Slider => AccessNodeRole::Slider,
            Role::TextInput if multiline => AccessNodeRole::MultilineTextInput,
            Role::TextInput => AccessNodeRole::TextInput,
            Role::Link => AccessNodeRole::Link,
            Role::List => AccessNodeRole::List,
            Role::ListItem => AccessNodeRole::ListItem,
            Role::Image => AccessNodeRole::Image,
            Role::Heading => AccessNodeRole::Heading,
            Role::Dialog => AccessNodeRole::Dialog,
            Role::Menu => AccessNodeRole::Menu,
            Role::MenuBar => AccessNodeRole::MenuBar,
            Role::MenuItem => AccessNodeRole::MenuItem,
            Role::Tab => AccessNodeRole::Tab,
            Role::TabList => AccessNodeRole::TabList,
            Role::Group => AccessNodeRole::Group,
            Role::Radio => AccessNodeRole::Radio,
            Role::RadioGroup => AccessNodeRole::RadioGroup,
            Role::ProgressBar => AccessNodeRole::ProgressBar,
            Role::ComboBox => AccessNodeRole::ComboBox,
            Role::ListBox => AccessNodeRole::ListBox,
            Role::ListOption => AccessNodeRole::ListOption,
            Role::AlertDialog => AccessNodeRole::AlertDialog,
            Role::Status => AccessNodeRole::Status,
            Role::Navigation => AccessNodeRole::Navigation,
            Role::Main => AccessNodeRole::Main,
            Role::Search => AccessNodeRole::Search,
            Role::Tree => AccessNodeRole::Tree,
            Role::TreeItem => AccessNodeRole::TreeItem,
            Role::Log => AccessNodeRole::Log,
            Role::Table => AccessNodeRole::Table,
            Role::Row => AccessNodeRole::Row,
            Role::Cell => AccessNodeRole::Cell,
            Role::ColumnHeader => AccessNodeRole::ColumnHeader,
            Role::Separator => AccessNodeRole::Separator,
            Role::SpinButton => AccessNodeRole::SpinButton,
        },
    }
}

fn convert_action(action: AccessAction) -> Option<AccessNodeAction> {
    Some(match action {
        AccessAction::Click => AccessNodeAction::Click,
        AccessAction::Focus => AccessNodeAction::Focus,
        AccessAction::ScrollIntoView => AccessNodeAction::ScrollIntoView,
        AccessAction::ScrollUp => AccessNodeAction::ScrollUp,
        AccessAction::ScrollDown => AccessNodeAction::ScrollDown,
        AccessAction::ScrollLeft => AccessNodeAction::ScrollLeft,
        AccessAction::ScrollRight => AccessNodeAction::ScrollRight,
        AccessAction::Increment => AccessNodeAction::Increment,
        AccessAction::Decrement => AccessNodeAction::Decrement,
        AccessAction::SetValue => AccessNodeAction::SetValue,
        AccessAction::SetTextSelection => AccessNodeAction::SetTextSelection,
        AccessAction::ScrollToIndex => AccessNodeAction::ScrollToIndex,
    })
}
