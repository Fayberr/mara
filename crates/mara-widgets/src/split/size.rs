//! The arithmetic of a split: how the panes share the room, and where a divider
//! may go.

/// How large a pane is along its split.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneSize {
    /// Logical pixels, which stay when the split grows or shrinks.
    Px(f32),
    /// A share of what the pixel panes leave, by weight.
    Share(f32),
}

impl PaneSize {
    /// What an app may have put in: a negative or unreadable amount falls back.
    pub(super) fn or(self, fallback: PaneSize) -> PaneSize {
        match self {
            PaneSize::Px(v) | PaneSize::Share(v) if !(v.is_finite() && v >= 0.0) => fallback,
            good => good,
        }
    }
}

/// What holds a pane back.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limits {
    pub min: f32,
    /// Infinite when the pane has no maximum.
    pub max: f32,
    pub collapsible: bool,
}

/// The flexbox settings of one pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Flex {
    pub basis: f32,
    pub grow: f32,
    pub shrink: f32,
}

/// The room a pane holds for closed ones: pixels, and weight of shares.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Lent {
    pub px: f32,
    pub weight: f32,
}

/// What every open pane holds for the closed ones. A closed pane lends its room
/// to `heirs[i]`, the pane across the divider that closed it, or else to the
/// next open one, or the one before. Its own size stays stored, so opening it
/// gives exactly the layout there was.
pub(super) fn lent(sizes: &[PaneSize], collapsed: &[bool], heirs: &[Option<usize>]) -> Vec<Lent> {
    let mut out = vec![Lent::default(); sizes.len()];
    let open = |i: &usize| collapsed.get(*i) == Some(&false);
    for (index, (size, &gone)) in sizes.iter().zip(collapsed).enumerate() {
        if !gone {
            continue;
        }
        let heir = heirs
            .get(index)
            .copied()
            .flatten()
            .filter(open)
            .or_else(|| (index + 1..sizes.len()).find(open))
            .or_else(|| (0..index).rev().find(open));
        let Some(heir) = heir else {
            continue;
        };
        match (*size, sizes[heir]) {
            (PaneSize::Px(px), _) => out[heir].px += px,
            (PaneSize::Share(w), PaneSize::Share(_)) => out[heir].weight += w,
            // A pixel pane cannot take a share: the other shares grow instead.
            (PaneSize::Share(_), PaneSize::Px(_)) => {}
        }
    }
    out
}

/// The settings of every pane. Shares are scaled to add up to their count, since
/// flexbox leaves room unused when the grow factors add up to less than one. If
/// no open pane takes the rest, the last one does, so there is never a hole.
pub(super) fn flex(sizes: &[PaneSize], collapsed: &[bool], lent: &[Lent]) -> Vec<Flex> {
    let shares = sizes.iter().zip(collapsed).zip(lent);
    let shares = shares.filter_map(|((size, &gone), lent)| match size {
        PaneSize::Share(w) if !gone => Some(w + lent.weight),
        _ => None,
    });
    let (count, total) = shares.fold((0.0, 0.0), |(n, sum), w| (n + 1.0, sum + w));
    let mut all: Vec<Flex> = sizes
        .iter()
        .zip(collapsed)
        .zip(lent)
        .map(|((size, &gone), lent)| {
            let (basis, grow, shrink) = match *size {
                _ if gone => (0.0, 0.0, 0.0),
                PaneSize::Px(px) => (px + lent.px, 0.0, 1.0),
                PaneSize::Share(w) if total > 0.0 => {
                    (lent.px, (w + lent.weight) * count / total, 1.0)
                }
                PaneSize::Share(_) => (lent.px, 0.0, 1.0),
            };
            Flex {
                basis,
                grow,
                shrink,
            }
        })
        .collect();
    if all.iter().all(|f| f.grow == 0.0)
        && let Some(last) = collapsed.iter().rposition(|&gone| !gone)
        && let Some(flex) = all.get_mut(last)
    {
        flex.grow = 1.0;
    }
    all
}

/// The two panes beside a divider after it moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Moved {
    pub before: f32,
    pub after: f32,
    pub collapse_before: bool,
    pub collapse_after: bool,
}

/// Below this a dragged pane that can collapse does.
fn threshold(limits: Limits) -> f32 {
    limits.min.max(32.0) / 2.0
}

/// Moves the divider between panes now `before` and `after` pixels large by
/// `delta`. `None` if the limits of the two leave no place for it at all.
pub(super) fn moved(
    before: f32,
    after: f32,
    delta: f32,
    first: Limits,
    second: Limits,
    may_collapse: bool,
) -> Option<Moved> {
    let total = before + after;
    let wanted = before + delta;
    if total <= 0.0 {
        return None;
    }
    let collapsed = |before, after, first: bool| Moved {
        before,
        after,
        collapse_before: first,
        collapse_after: !first,
    };
    if may_collapse && first.collapsible && wanted < threshold(first) {
        return Some(collapsed(0.0, total, true));
    }
    if may_collapse && second.collapsible && total - wanted < threshold(second) {
        return Some(collapsed(total, 0.0, false));
    }
    let low = first.min.max(total - second.max);
    let high = first.max.min(total - second.min);
    if low > high {
        return None;
    }
    let before = wanted.clamp(low, high);
    Some(Moved {
        before,
        after: total - before,
        collapse_before: false,
        collapse_after: false,
    })
}

/// How many pixels a unit of share weight got in a painted split.
fn per_weight(sizes: &[PaneSize], collapsed: &[bool], lent: &[Lent], measured: &[f32]) -> f32 {
    let (mut pixels, mut weights) = (0.0, 0.0);
    let panes = sizes.iter().zip(collapsed).zip(lent).zip(measured);
    for (((size, &gone), lent), &px) in panes {
        if let PaneSize::Share(w) = *size
            && !gone
        {
            pixels += px - lent.px;
            weights += w + lent.weight;
        }
    }
    if weights > 0.0 && pixels > 0.0 {
        pixels / weights
    } else {
        1.0
    }
}

/// The sizes to store once the divider after pane `at` moved. Every share takes
/// its own pixels as its weight, so that panes the divider does not touch stay
/// exactly where they are. A move that closes a pane changes no size.
pub(super) fn stored(
    sizes: &[PaneSize],
    collapsed: &[bool],
    heirs: &[Option<usize>],
    measured: &[f32],
    at: usize,
    to: Moved,
) -> Vec<PaneSize> {
    let held = lent(sizes, collapsed, heirs);
    let unit = per_weight(sizes, collapsed, &held, measured);
    let mut out: Vec<PaneSize> = sizes
        .iter()
        .map(|&size| match size {
            PaneSize::Share(w) => PaneSize::Share(w * unit),
            fixed => fixed,
        })
        .collect();
    if to.collapse_before || to.collapse_after {
        return out;
    }
    // What the two hold for others once both are open.
    let mut after = collapsed.to_vec();
    for i in [at, at + 1] {
        if let Some(gone) = after.get_mut(i) {
            *gone = false;
        }
    }
    let held = lent(sizes, &after, heirs);
    for (index, px) in [(at, to.before), (at + 1, to.after)] {
        if let (Some(size), Some(lent)) = (out.get_mut(index), held.get(index)) {
            let own = (px - lent.px - lent.weight * unit).max(0.0);
            *size = match size {
                PaneSize::Px(_) => PaneSize::Px(own),
                PaneSize::Share(_) => PaneSize::Share(own),
            };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use PaneSize::{Px, Share};

    fn limits(min: f32, max: f32, collapsible: bool) -> Limits {
        Limits {
            min,
            max,
            collapsible,
        }
    }

    fn open(sizes: &[PaneSize], collapsed: &[bool]) -> Vec<Flex> {
        flex(
            sizes,
            collapsed,
            &lent(sizes, collapsed, &vec![None; sizes.len()]),
        )
    }

    #[test]
    fn shares_split_what_is_left_and_somebody_always_takes_the_rest() {
        let grow = |sizes: &[PaneSize], collapsed: &[bool]| {
            open(sizes, collapsed)
                .iter()
                .map(|f| f.grow)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            grow(&[Px(100.0), Share(0.1), Share(0.3)], &[false; 3]),
            [0.0, 0.5, 1.5]
        );
        assert_eq!(grow(&[Px(100.0), Px(50.0)], &[false; 2]), [0.0, 1.0]);
        assert_eq!(grow(&[Px(100.0), Share(1.0)], &[false, true]), [1.0, 0.0]);
    }

    #[test]
    fn a_closed_pane_lends_its_room_to_its_heir_alone() {
        let sizes = [Px(100.0), Share(1.0), Share(1.0)];
        let collapsed = [true, false, false];
        let lent_to = |heir| lent(&sizes, &collapsed, &[heir, None, None]);
        assert_eq!(
            lent_to(None)[1],
            Lent {
                px: 100.0,
                weight: 0.0
            }
        );
        assert_eq!(
            lent_to(Some(2))[2],
            Lent {
                px: 100.0,
                weight: 0.0
            }
        );
        let flexed = flex(&sizes, &collapsed, &lent_to(None));
        assert_eq!((flexed[1].basis, flexed[2].basis), (100.0, 0.0));

        let sizes = [Share(1.0), Share(2.0), Share(1.0)];
        let flexed = open(&sizes, &[false, true, false]);
        assert_eq!([flexed[0].grow, flexed[2].grow], [0.5, 1.5]);
    }

    #[test]
    fn a_divider_stops_at_the_limits_of_both_sides() {
        let a = limits(100.0, 300.0, false);
        let b = limits(50.0, f32::INFINITY, false);
        let at = |delta| moved(200.0, 200.0, delta, a, b, true).map(|m| (m.before, m.after));
        assert_eq!(at(30.0), Some((230.0, 170.0)));
        assert_eq!(at(1000.0), Some((300.0, 100.0)));
        assert_eq!(at(-1000.0), Some((100.0, 300.0)));
        assert_eq!(moved(10.0, 10.0, 0.0, a, b, true), None);
    }

    #[test]
    fn dragging_far_past_the_minimum_collapses() {
        let a = limits(100.0, f32::INFINITY, true);
        let b = limits(0.0, f32::INFINITY, false);
        let at = |delta| moved(200.0, 200.0, delta, a, b, true).expect("room");
        assert_eq!(at(-140.0).before, 100.0);
        let gone = at(-160.0);
        assert!(gone.collapse_before);
        assert_eq!((gone.before, gone.after), (0.0, 400.0));
        assert_eq!(
            moved(200.0, 200.0, -160.0, a, b, false).map(|m| m.before),
            Some(100.0)
        );
    }

    #[test]
    fn storing_keeps_the_other_panes_and_the_size_to_come_back_to() {
        let sizes = [Share(1.0), Share(1.0), Px(80.0), Share(2.0)];
        let collapsed = [false, false, false, true];
        let heirs = [None; 4];
        // The last pane is closed; the one before holds nothing for it, being
        // in pixels, so the two open shares grew.
        let measured = [150.0, 250.0, 80.0, 0.0];
        let to = Moved {
            before: 180.0,
            after: 220.0,
            collapse_before: false,
            collapse_after: false,
        };
        assert_eq!(
            stored(&sizes, &collapsed, &heirs, &measured, 0, to),
            [Share(180.0), Share(220.0), Px(80.0), Share(400.0)]
        );
        let gone = Moved {
            before: 0.0,
            after: 400.0,
            collapse_before: true,
            collapse_after: false,
        };
        assert_eq!(
            stored(&sizes, &collapsed, &heirs, &measured, 0, gone)[..2],
            [Share(200.0), Share(200.0)]
        );
    }

    #[test]
    fn storing_leaves_out_what_a_pane_only_holds_for_a_closed_one() {
        let sizes = [Px(100.0), Share(1.0), Share(1.0)];
        let collapsed = [true, false, false];
        let measured = [0.0, 250.0, 150.0];
        let to = Moved {
            before: 260.0,
            after: 140.0,
            collapse_before: false,
            collapse_after: false,
        };
        // The second holds the sidebar's 100 pixels.
        assert_eq!(
            stored(&sizes, &collapsed, &[None; 3], &measured, 1, to)[1..],
            [Share(160.0), Share(140.0)]
        );
    }
}
