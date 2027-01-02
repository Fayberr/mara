//! Lays out one block of a document and finds out what of it belongs together.

use super::breaks::{Breaks, Rank, Span};
use super::{Error, Mark, Marks};
use crate::element::Element;
use crate::style::Styled;
use crate::text::SharedText;
use crate::tree::{NodeId, NodeKind};
use crate::ui::{Ui, UiConfig};
use crate::views::column;
use mara_reactive::{Scope, with_owner};
use mara_scene::Op;
use mara_types::{Color, Rect, SharedStr, Size};
use std::rc::Rc;
use std::time::Instant;

/// Places in a scene are exact to a pixel up to here.
const MOST_PIXELS: f32 = 16_777_216.0;

/// A laid out block, which needs its elements no longer.
pub(super) struct Block {
    pub ops: Vec<Op>,
    pub breaks: Breaks,
    /// Places that lead to an address, in logical pixels.
    pub links: Vec<(Rect, SharedStr)>,
}

/// One tree for all blocks of a document, which hold it one after the other.
pub(super) struct Press {
    ui: Ui,
    size: Size,
    now: Instant,
    block: Option<Scope>,
    pub marks: Marks,
}

type Address<'a> = Option<&'a dyn Fn(u64) -> Option<SharedStr>>;

impl Press {
    /// `size` is the width of the content and the height of a page.
    pub fn new(config: UiConfig, size: Size, scale: f32) -> Self {
        let now = Instant::now();
        let config = UiConfig {
            size,
            scale,
            clear: Color::WHITE,
            motion_override: Some(true),
            clock: Some(Rc::new(move || now)),
            ..config
        };
        let ui = Ui::new(|_| column(), config);
        ui.text.lock().record_runs();
        let marks = Marks::default();
        ui.root_scope().provide_context(marks.clone());
        Self {
            ui,
            size,
            now,
            block: None,
            marks,
        }
    }

    /// Owns what the code that describes the document creates.
    pub fn scope(&self) -> Scope {
        self.ui.root_scope()
    }

    pub fn text(&self) -> SharedText {
        self.ui.text.clone()
    }

    /// Frees what was kept to read the text of blocks that are on their page.
    pub fn forget(&mut self) {
        // Paragraphs that come again are not shaped again until then.
        if self.ui.text.lock().recorded_runs() > 4096 {
            self.clear();
            self.ui.text.lock().forget_runs();
        }
    }

    fn clear(&mut self) {
        self.ui.replace_root(None);
        if let Some(scope) = self.block.take() {
            scope.dispose();
        }
    }

    pub fn lay_out(&mut self, element: Element, address: Address<'_>) -> Result<Block, Error> {
        self.clear();
        let scope = self.ui.root_scope().child_scope();
        self.block = Some(scope);
        // As high as its content, whatever the height of the window.
        let content = column().shrink(0.0).child(element);
        let outer = column().child(content);
        with_owner(scope, || self.ui.replace_root(Some((outer, scope))));
        self.ui.fit_window(self.size);
        self.ui.update(Some(self.now));
        let content = self.content().ok_or(Error::TooLarge)?;
        let height = self.height(content);
        let most = MOST_PIXELS / self.ui.viewport().1;
        if !(0.0..=most).contains(&height) {
            return Err(Error::TooLarge);
        }
        if height > self.size.height {
            // What is outside the window is not painted.
            let size = Size::new(self.size.width, height.ceil());
            self.ui.fit_window(size);
            self.ui.update(Some(self.now));
        }
        let mut found = Found {
            ui: &self.ui,
            spans: Vec::new(),
            links: Vec::new(),
            address,
        };
        found.walk(content);
        let (mut spans, mut links) = (found.spans, found.links);
        let mut forced = Vec::new();
        let mut after = Vec::new();
        self.marks.0.borrow_mut().retain(|(place, mark)| {
            let Some(r) = place.get() else {
                return true;
            };
            match mark {
                Mark::Link(to) => links.push((r, to.clone())),
                Mark::Keep => spans.push(Span {
                    top: r.y,
                    bottom: r.bottom(),
                    rank: Rank::Kept,
                }),
                Mark::Break => forced.push(r.y),
                Mark::WithNext => after.push(r),
            }
            false
        });
        for r in after {
            let next = spans
                .iter()
                .filter(|s| s.top >= r.bottom() - 0.02)
                .min_by(|a, b| a.top.total_cmp(&b.top).then(b.bottom.total_cmp(&a.bottom)));
            let bottom = next.map_or(r.bottom(), |s| s.bottom);
            spans.push(Span {
                top: r.y,
                bottom,
                rank: Rank::Kept,
            });
        }
        Ok(Block {
            ops: self.ui.scene().ops().to_vec(),
            breaks: Breaks {
                spans,
                forced,
                height: self.height(content),
            },
            links,
        })
    }

    fn content(&self) -> Option<NodeId> {
        let tree = &self.ui.tree;
        let outer = *tree.nodes.get(tree.root)?.layout_children.first()?;
        tree.nodes.get(outer)?.layout_children.first().copied()
    }

    fn height(&self, content: NodeId) -> f32 {
        let node = self.ui.tree.nodes.get(content);
        node.map_or(0.0, |n| n.layout.size.height)
    }
}

impl Drop for Press {
    fn drop(&mut self) {
        self.clear();
    }
}

struct Found<'a> {
    ui: &'a Ui,
    spans: Vec<Span>,
    links: Vec<(Rect, SharedStr)>,
    address: Address<'a>,
}

impl Found<'_> {
    fn push(&mut self, top: f32, bottom: f32, rank: Rank) {
        if bottom > top {
            self.spans.push(Span { top, bottom, rank });
        }
    }

    fn walk(&mut self, id: NodeId) {
        let tree = &self.ui.tree;
        let Some((node, rect)) = tree.nodes.get(id).zip(tree.window_rect(id)) else {
            return;
        };
        if node.suppressed || node.exiting {
            return;
        }
        let paint = &node.computed.paint;
        let border = node.layout.border;
        let framed = paint.bg.is_some()
            || paint.layers().is_some()
            || !paint.shadows.0.is_empty()
            || border.top + border.right + border.bottom + border.left > 0.0;
        let overflow = node.computed.layout.overflow;
        if paint.has_transform() || overflow.y.is_scroll_container() {
            return self.push(rect.y, rect.bottom(), Rank::Leaf);
        }
        let first = self.spans.len();
        match &node.kind {
            NodeKind::Spacer => return,
            NodeKind::Text(text) => {
                let Some(shown) = text.shown() else {
                    return;
                };
                let x = rect.x + border.left + node.layout.padding.left;
                let y = rect.y + border.top + node.layout.padding.top;
                let lines = shown.lines();
                for line in lines {
                    self.push(y + line.top, y + line.top + line.height, Rank::Line);
                }
                // Columns go side by side, so that neighbors in the list are not below each
                // other.
                if let [a, b, .., c, d] = lines
                    && !shown.has_columns()
                {
                    self.push(y + a.top, y + b.top + b.height, Rank::Kept);
                    self.push(y + c.top, y + d.top + d.height, Rank::Kept);
                } else if let [a, .., d] = lines {
                    self.push(y + a.top, y + d.top + d.height, Rank::Kept);
                }
                if let Some(address) = self.address {
                    for span in &text.content.spans {
                        let Some(to) = span.style.link.and_then(address) else {
                            continue;
                        };
                        for r in shown.selection_rects(span.range.clone()) {
                            let r = Rect::new(x + r.x, y + r.y, r.width, r.height);
                            self.links.push((r, to.clone()));
                        }
                    }
                }
            }
            _ if node.layout_children.is_empty() => {
                if framed || !matches!(node.kind, NodeKind::Box(_)) {
                    self.push(rect.y, rect.bottom(), Rank::Leaf);
                }
                return;
            }
            _ => {
                for &child in &node.layout_children {
                    self.walk(child);
                }
            }
        }
        if !framed {
            return;
        }
        // An edge of the box stays with the content next to it.
        let inner = &self.spans[first..];
        let upper = inner
            .iter()
            .min_by(|a, b| a.top.total_cmp(&b.top).then(b.bottom.total_cmp(&a.bottom)));
        let lower = inner
            .iter()
            .max_by(|a, b| a.bottom.total_cmp(&b.bottom).then(b.top.total_cmp(&a.top)));
        if let (Some(upper), Some(lower)) = (upper.copied(), lower.copied()) {
            self.push(rect.y, upper.bottom, Rank::Kept);
            self.push(lower.top, rect.bottom(), Rank::Kept);
        } else {
            self.push(rect.y, rect.bottom(), Rank::Leaf);
        }
    }
}
