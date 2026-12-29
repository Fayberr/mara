//! Walking a region in reading order: marking what to highlight and putting
//! together the text to copy.

use crate::tree::{NodeId, NodeKind, Tree};
use crate::ui::Ui;
use mara_types::SharedStr;
use taffy::style::{Display, FlexDirection};

/// The part of a region between two caret keys.
pub(super) struct Range {
    pub start: Vec<u64>,
    pub end: Vec<u64>,
}

impl Range {
    /// Whether anything below the node with this key can be inside.
    fn overlaps(&self, key: &[u64]) -> bool {
        let starts_behind = self.start.as_slice() > key && !self.start.starts_with(key);
        self.end.as_slice() > key && !starts_behind
    }

    /// The selected offsets of the node with this key, out of `len`.
    fn within(&self, key: &[u64], len: usize) -> (usize, usize) {
        let offset = |caret: &[u64]| {
            if caret.len() > key.len() && caret.starts_with(key) {
                usize::try_from(caret[key.len()] / 2).map_or(len, |o| o.min(len))
            } else if caret > key {
                len
            } else {
                0
            }
        };
        (offset(&self.start), offset(&self.end))
    }

    /// The first and last of `count` rows below the list with this key.
    fn rows(&self, key: &[u64], count: usize) -> std::ops::Range<usize> {
        let row = |caret: &[u64], outside: usize| {
            if caret.len() > key.len() && caret.starts_with(key) {
                usize::try_from(caret[key.len()]).map_or(count, |i| i.min(count))
            } else {
                outside
            }
        };
        let first = row(&self.start, 0);
        let last = row(&self.end, count);
        first..(last.saturating_add(1)).min(count)
    }
}

/// What a selectable node contributes.
enum Content<'a> {
    /// Copied as a whole: whatever is inside is not looked at.
    Whole(&'a SharedStr),
    Text(&'a str),
    Children,
}

fn content(tree: &Tree, id: NodeId) -> Option<Content<'_>> {
    let node = tree.nodes.get(id)?;
    if !node.inherited.visible || node.suppressed || node.exiting {
        return None;
    }
    if node.inherited.selectable {
        if let Some(copy) = &node.computed.meta.copy_text {
            return Some(Content::Whole(copy));
        }
        if let NodeKind::Text(text) = &node.kind {
            return Some(Content::Text(&text.content.text));
        }
    }
    Some(Content::Children)
}

impl Tree {
    /// Collects the mounted nodes with something selected, and which offsets.
    pub(super) fn mark_selection(
        &self,
        id: NodeId,
        key: &mut Vec<u64>,
        range: &Range,
        out: &mut Vec<(NodeId, (u32, u32))>,
    ) {
        if !range.overlaps(key) {
            return;
        }
        let Some(content) = content(self, id) else {
            return;
        };
        let mut mark = |len: usize| {
            let (a, b) = range.within(key, len);
            if a < b {
                let narrow = |v| u32::try_from(v).unwrap_or(u32::MAX);
                out.push((id, (narrow(a), narrow(b))));
            }
        };
        match content {
            Content::Whole(_) => return mark(1),
            Content::Text(text) => mark(text.len()),
            Content::Children => {}
        }
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if let NodeKind::VirtualList(state) = &node.kind {
            for index in range.rows(key, state.heights.len()) {
                let row = state.heights.id(index);
                if let Some(row) = row.and_then(|row| self.row_box(id, row)) {
                    key.push(index as u64);
                    self.mark_selection(row, key, range, out);
                    key.pop();
                }
            }
            return;
        }
        for (index, &child) in node.children.iter().enumerate() {
            let depth = key.len();
            self.push_step(id, index, key);
            self.mark_selection(child, key, range, out);
            key.truncate(depth);
        }
    }
}

/// Text being put together, with the line breaks and spaces between pieces.
#[derive(Default)]
pub(super) struct Copy {
    pub out: String,
    /// What goes between the last piece and the next, from the shallowest
    /// boundary crossed since: the one of their common parent.
    between: Option<(usize, &'static str)>,
}

impl Copy {
    fn boundary(&mut self, depth: usize, separator: &'static str) {
        if self.between.is_none_or(|(d, _)| depth < d) {
            self.between = Some((depth, separator));
        }
    }

    fn push(&mut self, piece: &str) {
        if piece.is_empty() {
            return;
        }
        if let Some((_, separator)) = self.between.take()
            && !self.out.is_empty()
        {
            self.out.push_str(separator);
        }
        self.out.push_str(piece);
    }
}

/// Where a node sits relative to the boundaries around it.
#[derive(Clone, Copy)]
pub(super) struct Level {
    depth: usize,
    separator: &'static str,
}

impl Level {
    pub const TOP: Level = Level {
        depth: 0,
        separator: "\n",
    };
}

fn slice(text: &str, from: usize, to: usize) -> &str {
    let from = text.floor_char_boundary(from.min(text.len()));
    let to = text.floor_char_boundary(to.min(text.len()));
    text.get(from..to.max(from)).unwrap_or_default()
}

impl Ui {
    /// Appends the selected text of `id` and everything below it.
    pub(super) fn copy_node(
        &mut self,
        id: NodeId,
        key: &mut Vec<u64>,
        range: &Range,
        level: Level,
        copy: &mut Copy,
    ) {
        if !range.overlaps(key) {
            return;
        }
        let tree = &self.tree;
        let Some(content) = content(tree, id) else {
            return;
        };
        let Some(node) = tree.nodes.get(id) else {
            return;
        };
        match content {
            Content::Whole(text) => {
                let (a, b) = range.within(key, 1);
                if a < b {
                    copy.push(text);
                }
                return;
            }
            Content::Text(text) => {
                let (a, b) = range.within(key, text.len());
                let NodeKind::Text(data) = &node.kind else {
                    return;
                };
                let (text, boxes) = (data.content.text.clone(), data.content.boxes.clone());
                let children = node.children.clone();
                let inner = Level {
                    depth: level.depth + 1,
                    separator: "",
                };
                let mut from = a;
                for (index, (child, placed)) in children.into_iter().zip(boxes).enumerate() {
                    copy.push(slice(&text, from, placed.index.min(b)));
                    from = from.max(placed.index);
                    copy.boundary(inner.depth, inner.separator);
                    let depth = key.len();
                    self.tree.push_step(id, index, key);
                    self.copy_node(child, key, range, inner, copy);
                    key.truncate(depth);
                    copy.boundary(inner.depth, inner.separator);
                }
                copy.push(slice(&text, from, b));
                return;
            }
            Content::Children => {}
        }
        if let NodeKind::VirtualList(state) = &node.kind {
            let rows: Vec<(usize, u64)> = range
                .rows(key, state.heights.len())
                .filter_map(|i| state.heights.id(i).map(|row| (i, row)))
                .collect();
            let inner = Level {
                depth: level.depth + 1,
                separator: "\n",
            };
            for (index, row) in rows {
                copy.boundary(inner.depth, inner.separator);
                key.push(index as u64);
                self.with_row(id, index, row, |ui, row| {
                    ui.copy_node(row, key, range, inner, copy);
                });
                key.pop();
            }
            return;
        }
        // A fragment is not a box: its children belong to the one above.
        let inner = if matches!(node.kind, NodeKind::Fragment { .. }) {
            level
        } else {
            let layout = &node.computed.layout;
            let across = layout.display == Display::Flex
                && matches!(
                    layout.flex_direction,
                    FlexDirection::Row | FlexDirection::RowReverse
                );
            Level {
                depth: level.depth + 1,
                separator: if across { " " } else { "\n" },
            }
        };
        let children = node.children.clone();
        for (index, child) in children.into_iter().enumerate() {
            copy.boundary(inner.depth, inner.separator);
            let depth = key.len();
            self.tree.push_step(id, index, key);
            self.copy_node(child, key, range, inner, copy);
            key.truncate(depth);
        }
    }

    /// Runs `read` with the box of a row, mounting it for that long if the list
    /// has scrolled it away.
    pub(super) fn with_row(
        &mut self,
        list: NodeId,
        index: usize,
        row: u64,
        read: impl FnOnce(&mut Ui, NodeId),
    ) {
        if let Some(node) = self.tree.row_box(list, row) {
            return read(self, node);
        }
        let Some(data) = self.tree.nodes.get(list) else {
            return;
        };
        let inherited = data.inherited.clone();
        let (NodeKind::VirtualList(state), Some(&fragment)) = (&data.kind, data.children.first())
        else {
            return;
        };
        let Some(source) = state.source() else {
            return;
        };
        let Some((scope, build)) = source.borrow_mut().probe(index) else {
            return;
        };
        let autofocus = self.tree.autofocus.take();
        let element = build();
        let node = self.tree.mount(element, fragment, scope);
        // Reactive text and dynamic parts arrive through effects.
        self.settle();
        self.tree.restyle_detached(node, &inherited);
        self.tree.autofocus = autofocus;
        read(self, node);
        self.tree.unmount(node);
        scope.dispose();
        self.settle();
    }
}
