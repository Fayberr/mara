//! Which rows of a virtual list are in view, and bringing one of them to a
//! place while the rows around it are still being measured.

use super::{Heights, Rows};
use crate::tree::{NodeId, NodeKind, Tree};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

/// Where [`scroll_to_index_aligned`](crate::ScrollHandle::scroll_to_index_aligned)
/// puts a row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum RowAlign {
    /// At the top, below the list's padding.
    #[default]
    Start,
    /// In the middle of the view.
    Center,
    /// At the bottom, above the list's padding.
    End,
    /// Its top edge this far below the top of the view, negative for above.
    /// Takes the [`first_top`](RowsInView::first_top) that was reported, to
    /// show a list exactly as it was.
    At(f32),
}

/// The rows of a virtual list that can be seen, by their keys. See
/// [`on_rows_in_view`](crate::Element::on_rows_in_view).
#[derive(Clone, Debug, PartialEq)]
pub struct RowsInView<K> {
    /// The row at the top, even if only a part of it shows.
    pub first: K,
    /// The row at the bottom, even if only a part of it shows.
    pub last: K,
    /// Where the top edge of `first` is, relative to the top of the view.
    pub first_top: f32,
}

/// Receives the keys of the first and last row in view. Returns `false` if the
/// list's keys are of another type.
pub(crate) type ViewHook = Rc<RefCell<dyn FnMut(&dyn Any, &dyn Any, f32) -> bool>>;

pub(crate) fn hook<K: Clone + 'static>(mut f: impl FnMut(RowsInView<K>) + 'static) -> ViewHook {
    Rc::new(RefCell::new(
        move |first: &dyn Any, last: &dyn Any, first_top: f32| {
            let (Some(first), Some(last)) = (first.downcast_ref::<K>(), last.downcast_ref::<K>())
            else {
                return false;
            };
            f(RowsInView {
                first: first.clone(),
                last: last.clone(),
                first_top,
            });
            true
        },
    ))
}

/// A row that was scrolled to, known by its id so that new data does not shift
/// it. It is held where it was asked to be until something else scrolls.
#[derive(Clone, Copy)]
pub(crate) struct Seek {
    id: u64,
    align: RowAlign,
    /// Where the row was last found, so that it is not searched for again.
    index: usize,
}

/// Rounds a logical position to whole device pixels, matching painting.
pub(crate) fn snap_px(value: f64, scale: f32) -> f64 {
    let s = f64::from(scale);
    if s > 0.0 && s.is_finite() {
        (value * s).round() / s
    } else {
        value
    }
}

/// Logical y of row `index` inside the list, rounded to whole device pixels.
/// Shared by row placement, seek targets, and anchor restores so a row's
/// position on screen does not depend on rounding of heights above it.
pub(crate) fn placed_top(heights: &Heights, index: usize, origin_top: f32, scale: f32) -> f32 {
    snap_px(f64::from(origin_top) + heights.top(index), scale) as f32
}

/// The view of a list: the box it scrolls in, without its border.
#[derive(Clone, Copy)]
pub(crate) struct Window {
    pub height: f32,
    pub border_top: f32,
    pub padding_top: f32,
    pub padding_bottom: f32,
}

impl Window {
    pub fn of(layout: &taffy::Layout) -> Self {
        let frame = crate::layout::frame(layout);
        Self {
            height: layout.size.height - frame.top - frame.bottom,
            border_top: layout.border.top,
            padding_top: layout.padding.top,
            padding_bottom: layout.padding.bottom,
        }
    }

    /// The largest offset a list of these rows allows, on whole device pixels.
    fn max(self, heights: &Heights, scale: f32) -> f32 {
        let content =
            f64::from(self.padding_top) + heights.total() + f64::from(self.padding_bottom);
        snap_px((content - f64::from(self.height)).max(0.0), scale) as f32
    }

    /// Where `align` wants a row's top edge, in the list's local coordinates.
    fn wanted(self, align: RowAlign, height: f64) -> f64 {
        let border = f64::from(self.border_top);
        match align {
            RowAlign::Start => border + f64::from(self.padding_top),
            RowAlign::Center => border + (f64::from(self.height) - height) / 2.0,
            RowAlign::End => {
                border + f64::from(self.height) - f64::from(self.padding_bottom) - height
            }
            RowAlign::At(y) => border + f64::from(y),
        }
    }

    /// The first and last row that show at `scroll`, and where the first starts.
    fn rows(self, heights: &Heights, scroll: f32) -> Option<(usize, usize, f32)> {
        if heights.len() == 0 || self.height <= 0.0 {
            return None;
        }
        let from = scroll - self.padding_top;
        let first = heights.index_at(f64::from(from.max(0.0)));
        // Just inside the bottom edge: a row starting there does not show yet.
        let last = heights.index_at(f64::from((from + self.height - 0.01).max(0.0)));
        let first_top = self.padding_top + heights.top(first) as f32 - scroll;
        Some((first, last.max(first), first_top))
    }
}

impl Seek {
    pub fn new(id: u64, index: usize, align: RowAlign) -> Self {
        Self { id, align, index }
    }

    /// The index the row has now, or `None` once it is gone.
    pub fn find(&mut self, heights: &Heights) -> Option<usize> {
        if heights.id(self.index) != Some(self.id) {
            self.index = heights.index_near(self.id, self.index)?;
        }
        Some(self.index)
    }

    /// The offset to be at, or `None` once the row is gone.
    pub fn target(&mut self, heights: &Heights, window: Window, scale: f32) -> Option<f32> {
        self.find(heights)?;
        let origin_top = window.border_top + window.padding_top;
        let top = f64::from(placed_top(heights, self.index, origin_top, scale));
        let height = heights.top(self.index + 1) - heights.top(self.index);
        let wanted = snap_px(window.wanted(self.align, height), scale);
        let offset = (top - wanted) as f32;
        Some(offset.clamp(0.0, window.max(heights, scale)))
    }
}

/// A change in what a list shows, to be handed to the app.
pub(crate) struct ViewReport {
    list: NodeId,
    hook: ViewHook,
    rows: Rc<RefCell<dyn Rows>>,
    first: usize,
    last: usize,
    first_top: f32,
}

impl ViewReport {
    /// Calls the app. Returns the list if its keys are not what the app takes.
    pub fn run(self) -> Option<NodeId> {
        let rows = self.rows.try_borrow().ok()?;
        let (first, last) = (rows.key(self.first)?, rows.key(self.last)?);
        let mut hook = self.hook.try_borrow_mut().ok()?;
        (!hook(first, last, self.first_top)).then_some(self.list)
    }
}

impl Tree {
    /// The lists that show other rows, or the same ones elsewhere, since this
    /// was last asked.
    pub fn changed_rows_in_view(&mut self) -> Vec<ViewReport> {
        let mut out = Vec::new();
        for &id in &self.virtual_lists {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            let layout = node.layout;
            let scroll = node.scroll.y;
            let NodeKind::VirtualList(state) = &mut node.kind else {
                continue;
            };
            let (Some(hook), Some(rows)) = (state.hook.clone(), state.source()) else {
                continue;
            };
            let window = Window::of(&layout);
            let Some((first, last, first_top)) = window.rows(&state.heights, scroll) else {
                continue;
            };
            let now = (state.heights.id(first), state.heights.id(last), first_top);
            if state.reported == Some(now) {
                continue;
            }
            state.reported = Some(now);
            out.push(ViewReport {
                list: id,
                hook,
                rows,
                first,
                last,
                first_top,
            });
        }
        out
    }

    /// Says once that `on_rows_in_view` takes another type than the list's keys.
    pub fn report_key_types(&mut self, lists: Vec<NodeId>) {
        for list in lists {
            let Some(NodeKind::VirtualList(state)) = self.nodes.get_mut(list).map(|n| &mut n.kind)
            else {
                continue;
            };
            // It can never be called, so it is not tried again.
            state.hook = None;
            let message = "on_rows_in_view takes another type than the list's key returns";
            #[cfg(debug_assertions)]
            eprintln!("mara-ui warning: {message}");
            self.diagnostics
                .push(mara_types::SharedStr::from_static(message));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Heights {
        let mut heights = Heights::new(10.0);
        heights.set_rows((0..100).collect());
        heights
    }

    const WINDOW: Window = Window {
        height: 50.0,
        border_top: 0.0,
        padding_top: 4.0,
        padding_bottom: 6.0,
    };

    #[test]
    fn the_view_names_the_rows_its_edges_cut() {
        let heights = rows();
        assert_eq!(WINDOW.rows(&heights, 0.0), Some((0, 4, 4.0)));
        // Rows 2 to 6 show: 24 - 4 = 20 is the top of row 2.
        assert_eq!(WINDOW.rows(&heights, 24.0), Some((2, 6, 0.0)));
        assert_eq!(WINDOW.rows(&heights, 27.0), Some((2, 7, -3.0)));
    }

    #[test]
    fn a_row_is_put_at_the_top_middle_bottom_or_where_it_was() {
        let heights = rows();
        let offset = |align| Seek::new(20, 20, align).target(&heights, WINDOW, 1.0);
        assert_eq!(offset(RowAlign::Start), Some(200.0));
        // Row 20 spans 204 to 214 in the content.
        assert_eq!(offset(RowAlign::Center), Some(184.0));
        assert_eq!(offset(RowAlign::End), Some(170.0));
        assert_eq!(offset(RowAlign::At(-3.0)), Some(207.0));
        let (_, _, top) = WINDOW.rows(&heights, 207.0).expect("rows");
        assert_eq!(top, -3.0, "what was reported brings it back");
    }

    #[test]
    fn seek_target_places_row_on_same_device_pixel_regardless_of_heights_above() {
        for scale in [1.0, 1.25, 1.5] {
            let mut a = Heights::new(36.0);
            a.set_rows((0..60).collect());
            let mut b = Heights::new(36.0);
            b.set_rows((0..60).collect());
            // Shift heights above row 30 by half a device pixel.
            b.set(0, 36.0 + 0.5 / scale);
            a.set(30, 58.4);
            b.set(30, 58.4);
            let win = Window {
                height: 360.0,
                border_top: 0.0,
                padding_top: 0.0,
                padding_bottom: 0.0,
            };
            let off_a = Seek::new(30, 30, RowAlign::Center)
                .target(&a, win, scale)
                .expect("a");
            let off_b = Seek::new(30, 30, RowAlign::Center)
                .target(&b, win, scale)
                .expect("b");
            let top_a = ((f64::from(placed_top(&a, 30, 0.0, scale)) - f64::from(off_a))
                * f64::from(scale))
            .round();
            let top_b = ((f64::from(placed_top(&b, 30, 0.0, scale)) - f64::from(off_b))
                * f64::from(scale))
            .round();
            assert_eq!(top_a, top_b, "scale {scale}");
            let px_a = f64::from(off_a) * f64::from(scale);
            let px_b = f64::from(off_b) * f64::from(scale);
            assert!(
                (px_a - px_a.round()).abs() < 1e-3,
                "scale {scale}: offset {off_a} off grid ({px_a})"
            );
            assert!(
                (px_b - px_b.round()).abs() < 1e-3,
                "scale {scale}: offset {off_b} off grid ({px_b})"
            );
        }
    }
}
