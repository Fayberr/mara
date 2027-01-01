//! A read-only picture of the window for assistive technology and tools, and
//! the way back: performing what it offers.
//!
//! This is what an adapter to the system's accessibility service needs. It
//! builds nothing until asked for.

mod actions;
mod bridge;

pub(crate) use bridge::{AccessBridge, apply_request};

use crate::element::BoxLayout;
use crate::overlay::Placing;
use crate::style::Role;
use crate::text::{BoxAlign, RichText, without_soft_hyphens};
use crate::tree::{Node, NodeId, NodeKind};
use crate::ui::Ui;
use actions::Context;
use mara_scene::host::AccessDetail;
use mara_types::{Point, Rect, SharedStr};
use rustc_hash::FxHashMap;
use taffy::style::Overflow;

/// What kind of thing an [`AccessNode`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccessRole {
    /// The root of the tree.
    Window,
    /// Text without a role of its own.
    Text,
    /// A scroll container without a role of its own.
    ScrollArea,
    /// Any other box.
    Container,
    /// What the element says it is with [`role`](crate::Styled::role).
    Widget(Role),
}

/// Something that can be done to a node with
/// [`Ui::perform_access_action`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccessAction {
    Click,
    Focus,
    ScrollIntoView,
    /// Scroll this container by most of its height or width.
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
    /// One step up or down, for sliders.
    Increment,
    Decrement,
    /// Replaces the text value of an editable control.
    SetValue,
    /// Moves the caret or selection of an editable control.
    SetTextSelection,
    /// Scrolls a virtual list straight to an item index, mounted or not.
    ScrollToIndex,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccessState {
    pub disabled: bool,
    /// Not shown: invisible, cut off, or on its way out.
    pub hidden: bool,
    pub focusable: bool,
    pub focused: bool,
    /// Holds a secret, such as a password. Its value and text are withheld.
    pub protected: bool,
    /// An overlay that keeps input from everything behind it.
    pub modal: bool,
    /// Currently selected or active option/item.
    pub selected: bool,
}

/// Where a scroll container is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccessScroll {
    /// From the top left of the content, whichever way it reads.
    pub offset: Point,
    pub max: Point,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessNode {
    /// Stays the same for as long as the element is mounted.
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub role: AccessRole,
    /// The [`aria_label`](crate::Styled::aria_label), else the text of a text
    /// node, else, for buttons and the like, the text inside.
    pub name: SharedStr,
    pub value: Option<SharedStr>,
    pub state: AccessState,
    /// In logical pixels of the window.
    pub bounds: Rect,
    /// Empty for what cannot be acted on now.
    pub actions: Vec<AccessAction>,
    pub scroll: Option<AccessScroll>,
    pub test_id: Option<SharedStr>,
    /// 1-based position within a virtual list.
    pub position_in_set: Option<usize>,
    /// Total item count of a virtual list or row inside one.
    pub size_of_set: Option<usize>,
    /// Table positions, sort direction and numeric range.
    pub detail: AccessDetail,
    /// Caret or selection byte range `(anchor, focus)` for editable text; always `None` when protected.
    pub text_selection: Option<(usize, usize)>,
    /// Whether a text input accepts multiple lines.
    pub multiline: bool,
    /// Owned/controlled element (such as an autocomplete popup list box).
    pub controls: Option<NodeId>,
    /// Active descendant option within a list box or controlled popup.
    pub active_descendant: Option<NodeId>,
    /// Misspelled byte ranges `(start, end)` within `value`; empty when protected.
    pub invalid_ranges: Vec<(usize, usize)>,
}

/// A snapshot of every element, parents before their children.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::{AccessAction, AccessRole};
///
/// let mut ui = Ui::new(
///     |cx| {
///         let count = cx.signal(0);
///         row()
///             .role(Role::Button)
///             .on_click(move || count.update(|c| *c += 1))
///             .child("Add")
///     },
///     UiConfig::default(),
/// );
/// let tree = ui.access_tree();
/// let button = tree
///     .iter()
///     .find(|n| n.role == AccessRole::Widget(Role::Button))
///     .unwrap();
/// assert_eq!(button.name.as_str(), "Add");
/// assert!(ui.perform_access_action(button.id, AccessAction::Click));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct AccessTree {
    nodes: Vec<AccessNode>,
    index: FxHashMap<NodeId, usize>,
    focus: Option<NodeId>,
}

impl AccessTree {
    /// The window.
    pub fn root(&self) -> Option<&AccessNode> {
        self.nodes.first()
    }

    pub fn get(&self, id: NodeId) -> Option<&AccessNode> {
        self.nodes.get(*self.index.get(&id)?)
    }

    /// Every node, parents before their children.
    pub fn iter(&self) -> std::slice::Iter<'_, AccessNode> {
        self.nodes.iter()
    }

    /// The node with keyboard focus.
    pub fn focus(&self) -> Option<NodeId> {
        self.focus
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

impl<'a> IntoIterator for &'a AccessTree {
    type Item = &'a AccessNode;
    type IntoIter = std::slice::Iter<'a, AccessNode>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Where each drawn node is, so that a snapshot does not search for every one.
type Drawn = FxHashMap<NodeId, Rect>;

/// What is the same for every node of one snapshot.
struct Walk<'a> {
    modal: Option<NodeId>,
    drawn: &'a Drawn,
}

impl Ui {
    /// Whether [`access_tree`](Self::access_tree) may differ from what it last
    /// returned. Cheap enough to ask after every frame.
    pub fn access_changed(&self) -> bool {
        self.tree.access_changed.get()
    }

    /// The tree as of the last frame.
    pub fn access_tree(&self) -> AccessTree {
        self.tree.access_changed.set(false);
        let mut drawn = Drawn::default();
        for item in &self.display.items {
            drawn.entry(item.node).or_insert_with(|| {
                crate::paint::project_rect(item.forward, item.shape.rect, item.shape.rect)
            });
        }
        let mut tree = AccessTree {
            nodes: Vec::with_capacity(self.tree.nodes.len()),
            index: FxHashMap::default(),
            focus: self.input.focus,
        };
        let modal = self.modal_overlay(false);
        let walk = Walk {
            modal,
            drawn: &drawn,
        };
        self.collect_access(
            self.tree.root,
            None,
            Context::default(),
            Placing::default(),
            None,
            &walk,
            &mut tree,
        );
        tree
    }

    /// Adds `id` and what is below it. Fragments hand their children up.
    #[allow(clippy::too_many_arguments)]
    fn collect_access(
        &self,
        id: NodeId,
        parent: Option<usize>,
        above: Context,
        mut placing: Placing,
        // Position, size of the list, and the table row of its first item.
        set_pos: Option<(usize, usize, Option<usize>)>,
        walk: &Walk<'_>,
        tree: &mut AccessTree,
    ) {
        let Some(node) = self.tree.nodes.get(id) else {
            return;
        };
        if matches!(node.kind, NodeKind::Fragment { .. }) {
            let vlist_info =
                node.parent
                    .and_then(|p| self.tree.nodes.get(p))
                    .and_then(|p| match &p.kind {
                        NodeKind::VirtualList(state) => {
                            let first = p.computed.meta.detail.as_ref().and_then(|d| d.row_index);
                            Some((state.mounted.start, state.heights.len(), first))
                        }
                        _ => None,
                    });
            for (i, &child) in node.children.iter().enumerate() {
                let child_set_pos = vlist_info
                    .map(|(start, len, first)| (start + i + 1, len, first))
                    .or(set_pos);
                self.collect_access(child, parent, above, placing, child_set_pos, walk, tree);
            }
            return;
        }
        let here = above.enter(self, id, node, walk.modal);
        let rect = placing.enter(node);
        // What was drawn is exact; the rest is placed as painting would.
        let bounds = walk
            .drawn
            .get(&id)
            .copied()
            .unwrap_or_else(|| placing.to_window(rect));
        let at = tree.nodes.len();
        let parent_id = parent.and_then(|p| tree.nodes.get(p)).map(|p| p.id);
        if let Some(parent) = parent.and_then(|p| tree.nodes.get_mut(p)) {
            parent.children.push(id);
        }
        tree.index.insert(id, at);
        let size_of_list = match &node.kind {
            NodeKind::VirtualList(state) => Some(state.heights.len()),
            _ => None,
        };
        let forward_set = set_pos.is_some()
            && node.computed.meta.role.is_none()
            && node.children.len() == 1
            && self
                .tree
                .nodes
                .get(node.children[0])
                .is_some_and(|c| c.computed.meta.role.is_some());
        let node_set = if forward_set {
            (None, None)
        } else {
            match (set_pos, size_of_list) {
                (Some((pos, total, _)), _) => (Some(pos), Some(total)),
                (None, Some(total)) => (None, Some(total)),
                (None, None) => (None, None),
            }
        };
        let child_forward = if forward_set { set_pos } else { None };
        let mut described = self.describe(id, node, parent_id, here, bounds, node_set);
        // A row of a virtual list knows its place from the list.
        if described.role == AccessRole::Widget(Role::Row)
            && described.detail.row_index.is_none()
            && let Some((pos, _, Some(first))) = set_pos
        {
            described.detail.row_index = Some(first + pos - 1);
        }
        if self.tree.tables.any() {
            self.describe_cells(id, node, &mut described);
        }
        tree.nodes.push(described);
        for &child in &node.children {
            self.collect_access(child, Some(at), here, placing, child_forward, walk, tree);
        }
    }

    fn describe(
        &self,
        id: NodeId,
        node: &Node,
        parent: Option<NodeId>,
        here: Context,
        bounds: Rect,
        node_set: (Option<usize>, Option<usize>),
    ) -> AccessNode {
        let meta = &node.computed.meta;
        let overflow = node.computed.layout.overflow;
        let scrolls = overflow.x == Overflow::Scroll || overflow.y == Overflow::Scroll;
        let role = match (meta.role, &node.kind) {
            (Some(role), _) => AccessRole::Widget(role),
            (None, NodeKind::Root) => AccessRole::Window,
            (None, NodeKind::Text(_)) => AccessRole::Text,
            (None, NodeKind::VirtualList(_)) => AccessRole::Widget(Role::List),
            (None, _) if scrolls => AccessRole::ScrollArea,
            _ => AccessRole::Container,
        };
        let name = match (&meta.label, &node.kind) {
            (Some(label), _) => label.clone(),
            _ if here.secret => SharedStr::default(),
            // Most texts are read as they are.
            (None, NodeKind::Text(text))
                if node.children.is_empty()
                    && text.content.text.is_ascii()
                    && text.content.spans.is_empty() =>
            {
                text.content.text.clone()
            }
            (None, NodeKind::Text(text)) => self.read_text(node, &text.content),
            (None, _) if meta.role.is_some_and(named_by_content) => self.shown_text(id),
            _ => SharedStr::default(),
        };
        // A tree item counts its siblings, not the rows of the list it is in.
        let node_set = match meta.detail.as_deref() {
            Some(d) if d.position.is_some() => (d.position, d.set_size),
            _ => node_set,
        };
        AccessNode {
            id,
            parent,
            children: Vec::new(),
            role,
            name,
            value: meta.value.clone().filter(|_| !here.secret),
            state: AccessState {
                disabled: node.inherited.disabled,
                hidden: here.hidden || self.is_big_letter(id, node),
                focusable: self.access_focusable(node, here),
                focused: self.input.focus == Some(id),
                protected: here.secret,
                modal: matches!(&node.kind, NodeKind::Overlay(o) if o.options.modal),
                selected: meta.selected,
            },
            bounds,
            actions: self.access_actions(node, here),
            scroll: scrolls.then_some(AccessScroll {
                offset: Point::new(node.scroll.x - node.scroll_range().0.x, node.scroll.y),
                max: node.scroll_max,
            }),
            test_id: meta.test_id.clone(),
            detail: match meta.detail.as_deref() {
                // A list's row is about its items, not about itself.
                Some(&detail) if matches!(node.kind, NodeKind::VirtualList(_)) => {
                    let mut detail = detail;
                    detail.row_index = None;
                    detail
                }
                Some(&detail) => detail,
                None => AccessDetail::default(),
            },
            position_in_set: node_set.0,
            size_of_set: node_set.1,
            text_selection: meta.selection.filter(|_| !here.secret),
            multiline: meta.multiline,
            controls: meta.controls,
            active_descendant: meta.active_descendant,
            invalid_ranges: if here.secret {
                Vec::new()
            } else {
                meta.invalid_ranges.clone()
            },
        }
    }

    /// What a `cell_table` knows about itself, its rows and its cells.
    fn describe_cells(&self, id: NodeId, node: &Node, described: &mut AccessNode) {
        let (tables, detail) = (&self.tree.tables, &mut described.detail);
        let given = tables.cells.get(&id).and_then(|cell| cell.given);
        let role = match (&node.kind, given) {
            (_, Some(given)) if !given.whole => {
                detail.row_index = detail.row_index.or(Some(given.row));
                detail.column_index = detail.column_index.or(Some(given.column));
                let row = self.tree.box_parent(id).map(|row| &row.kind);
                match row {
                    Some(NodeKind::Box(BoxLayout::HeaderRow)) => Role::ColumnHeader,
                    _ => Role::Cell,
                }
            }
            (NodeKind::Box(BoxLayout::Table), _) => {
                let (rows, columns) = tables.size(id).unwrap_or_default();
                detail.row_count = detail.row_count.or(Some(rows));
                detail.column_count = detail.column_count.or(Some(columns));
                Role::Table
            }
            (NodeKind::Box(BoxLayout::CellRow | BoxLayout::HeaderRow), _) => {
                let row = self.tree.box_parent(id).and_then(|table| {
                    let at = table.layout_children.iter().position(|&row| row == id);
                    at.filter(|_| matches!(table.kind, NodeKind::Box(BoxLayout::Table)))
                });
                detail.row_index = detail.row_index.or(row);
                Role::Row
            }
            _ => return,
        };
        if node.computed.meta.role.is_none() {
            described.role = AccessRole::Widget(role);
            if described.name.is_empty() && !described.state.protected && named_by_content(role) {
                described.name = self.shown_text(id);
            }
        }
    }

    /// The text of a child that stands beside the paragraph as the start of a word in it.
    fn big_letter<'a>(&'a self, content: &RichText, nth: usize, child: NodeId) -> Option<&'a str> {
        let slot = content.boxes.get(nth)?;
        let node = self.tree.nodes.get(child)?;
        let NodeKind::Text(letter) = &node.kind else {
            return None;
        };
        let meta = &node.computed.meta;
        let plain = node.children.is_empty()
            && meta.role.is_none()
            && meta.label.is_none()
            && !meta.secret
            && node.inherited.visible;
        let (before, after) = content.text.split_at_checked(slot.index)?;
        let joins = slot.align == BoxAlign::StartSide
            && after.starts_with(char::is_alphanumeric)
            && !before.ends_with(char::is_alphanumeric)
            && letter.content.text.ends_with(char::is_alphanumeric);
        (plain && joins).then_some(letter.content.text.as_str())
    }

    #[inline]
    fn is_big_letter(&self, id: NodeId, node: &Node) -> bool {
        // Only text has a place in text.
        if !matches!(node.kind, NodeKind::Text(_)) {
            return false;
        }
        let parent = node.parent.and_then(|p| self.tree.nodes.get(p));
        parent.is_some_and(|parent| match &parent.kind {
            NodeKind::Text(text) => self.is_big_letter_of(id, parent, &text.content),
            _ => false,
        })
    }

    #[inline(never)]
    fn is_big_letter_of(&self, id: NodeId, parent: &Node, content: &RichText) -> bool {
        let nth = parent.children.iter().position(|&c| c == id);
        nth.is_some_and(|nth| self.big_letter(content, nth, id).is_some())
    }

    /// A text as it is read aloud: big letters in their words, no soft hyphens.
    #[inline(never)]
    fn read_text(&self, node: &Node, content: &RichText) -> SharedStr {
        let read = self.with_readings_and_big_letters(node, content);
        let read = read.map_or_else(|| content.text.clone(), SharedStr::from);
        match without_soft_hyphens(&read) {
            std::borrow::Cow::Borrowed(_) => read,
            std::borrow::Cow::Owned(plain) => plain.into(),
        }
    }

    /// Insert readings after their bases and join large initial letters to their words.
    fn with_readings_and_big_letters(&self, node: &Node, content: &RichText) -> Option<String> {
        let readings = content.ruby_readings();
        if readings.is_empty() && node.children.is_empty() {
            return None;
        }
        let mut additions: Vec<_> = readings
            .into_iter()
            .map(|(range, reading)| (range.end, reading.text.as_str(), true))
            .collect();
        for (nth, &child) in node.children.iter().enumerate() {
            if let Some(letter) = self.big_letter(content, nth, child) {
                additions.push((content.boxes[nth].index, letter, false));
            }
        }
        if additions.is_empty() {
            return None;
        }
        additions.sort_by_key(|&(at, _, _)| at);
        let mut read = String::new();
        let mut from = 0;
        for (at, text, reading) in additions {
            read.push_str(&content.text[from..at]);
            if reading {
                read.push_str(" (");
            }
            read.push_str(text);
            if reading {
                read.push(')');
            }
            from = at;
        }
        read.push_str(&content.text[from..]);
        Some(read)
    }

    /// The text of the shown, not secret, text nodes inside `id`.
    fn shown_text(&self, id: NodeId) -> SharedStr {
        let mut out = String::new();
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            let Some(node) = self.tree.nodes.get(id) else {
                continue;
            };
            if node.computed.meta.secret || node.suppressed || node.exiting {
                continue;
            }
            if let NodeKind::Text(text) = &node.kind
                && node.inherited.visible
                && !self.is_big_letter(id, node)
            {
                // Separate texts are separate words to a screen reader.
                let joined = self.with_readings_and_big_letters(node, &text.content);
                let part = without_soft_hyphens(joined.as_deref().unwrap_or(&text.content.text));
                if !out.is_empty()
                    && !out.ends_with(char::is_whitespace)
                    && !part.starts_with(char::is_whitespace)
                {
                    out.push(' ');
                }
                out.push_str(&part);
            }
            stack.extend(node.children.iter().rev());
        }
        out.into()
    }
}

/// Roles that are called what is written in them, as in ARIA.
fn named_by_content(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::Link
            | Role::Checkbox
            | Role::Switch
            | Role::Radio
            | Role::Tab
            | Role::MenuItem
            | Role::ListItem
            | Role::TreeItem
            | Role::ListOption
            | Role::Heading
            | Role::Row
            | Role::Cell
            | Role::ColumnHeader
    )
}
