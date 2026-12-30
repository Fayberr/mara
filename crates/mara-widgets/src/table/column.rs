//! Columns: what an app declares, and the arithmetic of their widths and order.

use mara_reactive::{Scope, Signal};
use mara_types::SharedStr;
use mara_ui::{Element, IntoElement, Justify};
use std::rc::Rc;

/// How wide a column is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColumnWidth {
    /// Logical pixels.
    Px(f32),
    /// A share of what the other columns leave, by weight.
    Share(f32),
    /// As wide as the widest header or cell that has been in view, so that
    /// scrolling never makes it narrower again.
    Content,
}

type Cell<T> = Rc<dyn Fn(Scope, Signal<T>) -> Element>;

/// One column of a [`Table`](crate::Table). Built by [`table_column`].
pub struct Column<T> {
    pub(super) title: SharedStr,
    pub(super) width: ColumnWidth,
    pub(super) min: f32,
    pub(super) max: f32,
    pub(super) resizable: bool,
    pub(super) sortable: bool,
    pub(super) justify: Justify,
    pub(super) cell: Cell<T>,
}

impl<T> std::fmt::Debug for Column<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Column")
            .field("title", &self.title)
            .field("width", &self.width)
            .finish_non_exhaustive()
    }
}

/// A column titled `title` whose cells are what `cell` returns for a row's
/// item: any element. Text in a cell stays on one line and is cut with an
/// ellipsis. A column takes a share of 1 until told otherwise.
///
/// ```
/// use mara_reactive::Signal;
/// use mara_ui::{Justify, text_rx};
/// use mara_widgets::table_column;
///
/// let size = table_column("Size", |_, file: Signal<(String, u64)>| {
///     text_rx(move || file.with(|f| format!("{} kB", f.1)))
/// })
/// .width(90.0)
/// .justify(Justify::End);
/// ```
pub fn table_column<T: 'static, E: IntoElement>(
    title: impl Into<SharedStr>,
    cell: impl Fn(Scope, Signal<T>) -> E + 'static,
) -> Column<T> {
    Column {
        title: title.into(),
        width: ColumnWidth::Share(1.0),
        min: 40.0,
        max: f32::INFINITY,
        resizable: true,
        sortable: false,
        justify: Justify::Start,
        cell: Rc::new(move |cx, item| cell(cx, item).into_element()),
    }
}

impl<T> Column<T> {
    /// `px` logical pixels wide.
    pub fn width(mut self, px: f32) -> Self {
        if px.is_finite() && px >= 0.0 {
            self.width = ColumnWidth::Px(px);
        }
        self
    }

    /// A share of what the other columns leave, by weight.
    pub fn share(mut self, weight: f32) -> Self {
        if weight.is_finite() && weight >= 0.0 {
            self.width = ColumnWidth::Share(weight);
        }
        self
    }

    /// As wide as what has been seen in it.
    pub fn content(mut self) -> Self {
        self.width = ColumnWidth::Content;
        self
    }

    /// The narrowest it gets, 40 logical pixels by default.
    pub fn min_width(mut self, px: f32) -> Self {
        if px.is_finite() && px >= 0.0 {
            self.min = px;
        }
        self
    }

    /// The widest it gets.
    pub fn max_width(mut self, px: f32) -> Self {
        if px >= 0.0 {
            self.max = px;
        }
        self
    }

    /// Whether the user can change its width. True by default.
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Whether a click on its header asks the table's `on_sort` to sort by it.
    pub fn sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }

    /// Where header and cells sit in the column, such as `Justify::End` for
    /// numbers.
    pub fn justify(mut self, justify: Justify) -> Self {
        self.justify = justify;
        self
    }
}

/// What limits a column's width.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limit {
    pub min: f32,
    pub max: f32,
}

impl Limit {
    pub fn clamp(self, width: f32) -> f32 {
        // Not `f32::clamp`, which panics when the minimum is above the maximum.
        width.min(self.max).max(self.min)
    }
}

/// The width of every column in a view `available` wide. `fit` is what each
/// column's content was measured to need.
pub(super) fn solve(
    widths: &[ColumnWidth],
    limits: &[Limit],
    fit: &[f32],
    available: f32,
) -> Vec<f32> {
    let mut out: Vec<f32> = widths
        .iter()
        .zip(limits)
        .zip(fit)
        .map(|((width, limit), &fit)| match *width {
            ColumnWidth::Px(px) => limit.clamp(px),
            ColumnWidth::Content => limit.clamp(fit.ceil()),
            ColumnWidth::Share(_) => 0.0,
        })
        .collect();
    let mut open: Vec<(usize, f32)> = widths
        .iter()
        .enumerate()
        .filter_map(|(i, width)| match *width {
            ColumnWidth::Share(w) => Some((i, w)),
            _ => None,
        })
        .collect();
    let mut room = available - out.iter().sum::<f32>();
    // Shares that would pass a limit take it, and the others share what is left.
    while !open.is_empty() {
        let weights: f32 = open.iter().map(|&(_, w)| w).sum();
        let unit = if weights > 0.0 {
            room.max(0.0) / weights
        } else {
            0.0
        };
        let before = open.len();
        open.retain(|&(i, w)| {
            let wanted = w * unit;
            let allowed = limits[i].clamp(wanted);
            if allowed == wanted {
                return true;
            }
            out[i] = allowed;
            room -= allowed;
            false
        });
        if open.len() < before {
            continue;
        }
        // Whole pixels, the last taking the rest, so that the row is exactly
        // as wide as the view and needs no scrolling.
        let mut given = 0.0;
        for (n, &(i, w)) in open.iter().enumerate() {
            out[i] = if n + 1 == open.len() {
                (room - given).max(0.0)
            } else {
                (w * unit).floor()
            };
            given += out[i];
        }
        break;
    }
    out
}

/// `order` as a list of every column once: unknown and doubled entries drop out,
/// missing ones go to the end.
pub(super) fn sanitize(order: &[usize], count: usize) -> Vec<usize> {
    let mut seen = vec![false; count];
    let mut out = Vec::with_capacity(count);
    for &column in order {
        if let Some(seen) = seen.get_mut(column)
            && !std::mem::replace(seen, true)
        {
            out.push(column);
        }
    }
    out.extend((0..count).filter(|&column| !seen[column]));
    out
}

/// `order` with `column` moved to position `to`.
pub(super) fn moved(order: &[usize], column: usize, to: usize) -> Vec<usize> {
    let mut out: Vec<usize> = order.iter().copied().filter(|&c| c != column).collect();
    if out.len() < order.len() {
        out.insert(to.min(out.len()), column);
    }
    out
}

/// Where a column dragged to `x` belongs: after every other column whose middle
/// is left of `x`. It does not depend on where the column is now, so it cannot
/// flicker between two places.
pub(super) fn slot(order: &[usize], widths: &[f32], column: usize, x: f32) -> usize {
    let mut left = 0.0;
    let mut slot = 0;
    for &other in order.iter().filter(|&&c| c != column) {
        let width = widths.get(other).copied().unwrap_or(0.0);
        if x > left + width / 2.0 {
            slot += 1;
        }
        left += width;
    }
    slot
}

#[cfg(test)]
mod tests {
    use super::*;
    use ColumnWidth::{Content, Px, Share};

    const FREE: Limit = Limit {
        min: 40.0,
        max: f32::INFINITY,
    };

    #[test]
    fn shares_split_what_fixed_and_content_leave_in_whole_pixels() {
        let widths = [Px(100.0), Content, Share(1.0), Share(2.0)];
        let out = solve(&widths, &[FREE; 4], &[0.0, 59.2, 0.0, 0.0], 500.0);
        assert_eq!(out, [100.0, 60.0, 113.0, 227.0]);
        assert_eq!(out.iter().sum::<f32>(), 500.0);
    }

    #[test]
    fn limits_are_kept_and_the_rest_is_shared_again() {
        let widths = [Share(1.0), Share(1.0), Share(1.0)];
        let limits = [
            Limit {
                min: 40.0,
                max: 50.0,
            },
            Limit {
                min: 200.0,
                max: f32::INFINITY,
            },
            FREE,
        ];
        assert_eq!(
            solve(&widths, &limits, &[0.0; 3], 400.0),
            [50.0, 200.0, 150.0]
        );
        // Too narrow for all of them: each keeps its minimum and they overflow.
        assert_eq!(solve(&widths, &[FREE; 3], &[0.0; 3], 60.0), [40.0; 3]);
    }

    #[test]
    fn an_order_is_completed_and_moves_stay_stable() {
        assert_eq!(sanitize(&[2, 9, 2, 0], 4), [2, 0, 1, 3]);
        assert_eq!(moved(&[0, 1, 2], 0, 2), [1, 2, 0]);
        assert_eq!(moved(&[0, 1, 2], 7, 0), [0, 1, 2]);
        let widths = [100.0, 40.0, 100.0];
        for order in [[0, 1, 2], [1, 0, 2]] {
            assert_eq!(slot(&order, &widths, 1, 40.0), 0, "{order:?}");
            assert_eq!(slot(&order, &widths, 1, 60.0), 1, "{order:?}");
            assert_eq!(slot(&order, &widths, 1, 170.0), 2, "{order:?}");
        }
    }
}
