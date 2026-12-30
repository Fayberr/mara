//! A virtual list in the node tree: taking new data and choosing which rows to
//! mount.

use super::heights::Anchor;
use super::view::{Seek, Window};
use super::{HeightEdit, Heights, RowAlign, Rows, ViewHook, VirtualSpec};
use crate::tree::{NodeId, NodeKind, Tree};
use mara_types::Point;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// Rows this far outside the view are mounted too.
const OVERSCAN: f32 = 200.0;

pub(crate) enum VirtualUpdate {
    Attach(Rc<RefCell<dyn Rows>>),
    /// The rows that follow belong to something else: start over.
    Reset,
    Rows(Vec<u64>),
    Edit(Vec<HeightEdit>),
}

pub(crate) struct VirtualState {
    pub heights: Heights,
    source: Option<Rc<RefCell<dyn Rows>>>,
    pub mounted: Range<usize>,
    /// How wide the rows were when they were last laid out.
    pub width: f32,
    /// Last known device pixel ratio, for snapping anchors captured between layouts.
    pub scale: f32,
    /// The data changed, so the mounted rows must be listed again.
    stale: bool,
    /// Taken before the data changed, for the next layout.
    pub anchor: Option<Anchor>,
    /// Sent to the end, which moves as rows there get measured.
    pub seek_end: bool,
    /// Just reset: the next rows are not anchored to the old ones.
    reset: bool,
    /// A row that was scrolled to and is held in its place.
    pub seek: Option<Seek>,
    pub hook: Option<ViewHook>,
    /// The ids of the first and last row last reported, and where the first was.
    pub reported: Option<(Option<u64>, Option<u64>, f32)>,
}

impl VirtualState {
    pub fn new(spec: &VirtualSpec) -> Self {
        Self {
            heights: Heights::new(spec.estimate),
            source: None,
            mounted: 0..0,
            width: 0.0,
            scale: 1.0,
            stale: false,
            anchor: None,
            seek_end: false,
            reset: false,
            seek: None,
            hook: spec.seen.clone(),
            reported: None,
        }
    }
}

impl VirtualState {
    /// Confirmed short rows can fill much more of the view than the original
    /// estimate predicted. Extend each uncovered edge by up to the length of
    /// the measured run in case the rows beyond it are taller.
    fn extend_short_run(&self, range: &mut Range<usize>, from: f64, to: f64) {
        let old = &self.mounted;
        if self.stale || old.is_empty() || range.start >= old.end || range.end <= old.start {
            return;
        }
        let top = self.heights.top(old.start);
        let bottom = self.heights.top(old.end);
        let step = (bottom - top) / old.len() as f64;
        if step >= f64::from(self.heights.estimate()) * 0.5 {
            return;
        }
        let extra = |distance: f64| {
            if step > 0.0 {
                ((distance / step).ceil() as usize).min(old.len())
            } else {
                old.len()
            }
        };
        if range.start < old.start {
            range.start = range.start.min(old.start.saturating_sub(extra(top - from)));
        }
        if range.end > old.end {
            range.end = range
                .end
                .max((old.end + extra(to - bottom)).min(self.heights.len()));
        }
    }

    pub fn source(&self) -> Option<Rc<RefCell<dyn Rows>>> {
        self.source.clone()
    }
}

impl Tree {
    /// An update from the rows fragment, which belongs to the list above it.
    pub fn apply_virtual(&mut self, fragment: NodeId, update: VirtualUpdate) {
        let Some(list) = self.nodes.get(fragment).and_then(|n| n.parent) else {
            return;
        };
        let Some(node) = self.nodes.get_mut(list) else {
            return;
        };
        let scroll = node.scroll.y;
        let window = Window::of(&node.layout);
        let NodeKind::VirtualList(state) = &mut node.kind else {
            return;
        };
        match update {
            VirtualUpdate::Attach(source) => {
                state.source = Some(source);
                self.virtual_lists.insert(list);
            }
            VirtualUpdate::Reset => {
                state.heights = Heights::new(state.heights.estimate());
                state.anchor = None;
                state.seek_end = false;
                state.seek = None;
                state.reported = None;
                state.reset = true;
                node.scroll = Point::ZERO;
                if let Some(scroller) = &mut node.scroller {
                    scroller.stop();
                    // A list that follows its end starts there again.
                    scroller.settled = false;
                }
                self.mark_layout(list);
            }
            update @ (VirtualUpdate::Rows(_) | VirtualUpdate::Edit(_)) => {
                if !std::mem::take(&mut state.reset) && state.anchor.is_none() {
                    state.anchor = state.heights.anchor(
                        scroll,
                        window.border_top,
                        window.padding_top,
                        window.height,
                        state.scale,
                    );
                }
                match update {
                    VirtualUpdate::Rows(ids) => state.heights.set_rows(ids),
                    VirtualUpdate::Edit(edits) => state.heights.edit(edits),
                    _ => unreachable!(),
                }
                state.stale = true;
                self.mark_layout(list);
            }
        }
    }

    /// Mounts the rows each list now shows. Returns whether any list changed.
    pub fn mount_rows(&mut self, window_height: f32, scale: f32) -> bool {
        let lists: Vec<NodeId> = self.virtual_lists.iter().copied().collect();
        let mut changed = false;
        for id in lists {
            let Some(node) = self.nodes.get_mut(id) else {
                self.virtual_lists.remove(&id);
                continue;
            };
            let mut scroll = node.scroll.y;
            let max = node.scroll_max.y;
            let seeking = matches!(&node.kind, NodeKind::VirtualList(s) if s.seek_end);
            let glide = node.scroller.as_ref().and_then(|s| s.target());
            if seeking {
                if let Some(target) = glide {
                    // Gliding there: aim at where the end has moved to.
                    if (target.y - max).abs() > 0.5 {
                        self.scroll_to(id, Point::new(target.x, max), true);
                        changed = true;
                    }
                } else if scroll < max - 0.5 {
                    scroll = max;
                    node.scroll.y = max;
                    self.paint_dirty = true;
                    changed = true;
                }
            }
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            let gliding = node.scroller.as_ref().is_some_and(|s| s.target().is_some());
            // A list as tall as its content would otherwise mount everything.
            let view = node.layout.size.height.min(window_height);
            let window = Window::of(&node.layout);
            let padding = window.padding_top;
            let NodeKind::VirtualList(state) = &mut node.kind else {
                continue;
            };
            state.scale = scale;
            // Goes to a row just scrolled to, so that the rows around it are
            // mounted. Layout holds it in place from then on.
            if let Some(seek) = &mut state.seek {
                match seek.target(&state.heights, window, scale) {
                    Some(target) if (target - scroll).abs() > 0.5 => {
                        scroll = target;
                        node.scroll.y = target;
                        self.paint_dirty = true;
                        changed = true;
                    }
                    Some(_) => {}
                    None => state.seek = None,
                }
            }
            // Row positions count from below the padding.
            let from = f64::from((scroll - padding - OVERSCAN).max(0.0));
            let to = f64::from((scroll - padding + view + OVERSCAN).max(0.0));
            let mut range = if state.heights.len() == 0 {
                0..0
            } else {
                state.heights.index_at(from)..state.heights.index_at(to) + 1
            };
            if !state.stale && range == state.mounted {
                // Everything at the end has been measured by now.
                state.seek_end &= gliding || scroll < max - 0.5;
                continue;
            }
            state.extend_short_run(&mut range, from, to);
            state.stale = false;
            state.mounted = range.clone();
            if let Some(source) = state.source.clone() {
                let gone = source.borrow_mut().mount(range);
                for scope in gone {
                    scope.dispose();
                }
                changed = true;
            }
        }
        changed
    }

    /// Before a list is scrolled: whether to jump instead of gliding, and
    /// whether the target is the end.
    pub fn aim_list(&mut self, id: NodeId, offset: Point) -> bool {
        let Some(node) = self.nodes.get_mut(id) else {
            return false;
        };
        let (current, max, height) = (node.scroll.y, node.scroll_max.y, node.layout.size.height);
        let NodeKind::VirtualList(state) = &mut node.kind else {
            return false;
        };
        state.seek = None;
        state.seek_end = offset.y >= max - 0.5 && offset.y > current;
        // Rows far away are not there to be seen passing, and have only
        // estimated heights.
        (offset.y - current).abs() > 2.0 * height.max(1.0)
    }

    /// Keeps a list at its end while the rows there are measured.
    pub fn seek_end(&mut self, id: NodeId) {
        if let Some(NodeKind::VirtualList(state)) = self.nodes.get_mut(id).map(|n| &mut n.kind) {
            state.seek_end = true;
            self.paint_dirty = true;
        }
    }

    /// Jumps to a row. Not a glide: rows on the way have only estimated heights.
    pub fn scroll_to_row(&mut self, id: NodeId, index: usize, align: RowAlign) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let NodeKind::VirtualList(state) = &mut node.kind else {
            return;
        };
        let index = index.min(state.heights.len().saturating_sub(1));
        let Some(row) = state.heights.id(index) else {
            return;
        };
        state.seek = Some(Seek::new(row, index, align));
        state.seek_end = false;
        state.anchor = None;
        if let Some(scroller) = &mut node.scroller {
            scroller.stop();
            scroller.wake(None);
        }
        // The offset is set once the list next chooses its rows.
        self.paint_dirty = true;
    }
}
