//! What it takes to turn a buffer holding an older frame into the newest one.

use super::Damage;
use mara_types::IntRect;

/// Pixels of the previous frame that only moved by whole device pixels.
///
/// Every pixel `(x, y)` of `area` now shows what `(x - dx, y - dy)` showed in
/// the previous frame, unless [`Update::damage`] repaints it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    /// Where the moved pixels land. Its source is inside `region` too.
    pub area: IntRect,
    pub dx: i32,
    pub dy: i32,
    /// The scrolled area as a whole: what changed in it beyond the copy.
    pub region: IntRect,
}

impl Move {
    /// Where the copied pixels come from.
    pub fn source(&self) -> IntRect {
        shifted(self.area, -self.dx, -self.dy)
    }
}

/// How to bring a buffer from an earlier frame up to date: first copy the
/// pixels of `moved`, if any, then repaint `damage`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub damage: Damage,
    pub moved: Option<Move>,
}

impl Update {
    /// An update that only repaints.
    pub const fn repaint(damage: Damage) -> Self {
        Self {
            damage,
            moved: None,
        }
    }

    /// Whether the frame is the same as before.
    pub const fn is_none(&self) -> bool {
        self.damage.is_none() && self.moved.is_none()
    }

    /// Everything whose pixels may differ from the previous frame: what has to
    /// be shown on screen.
    #[must_use]
    pub fn changed(&self) -> Damage {
        match self.moved {
            None => self.damage,
            Some(moved) => self.damage.union(&Damage::from_rects([moved.area])),
        }
    }

    /// This update followed by `newer`: from the frame before this one straight
    /// to the frame after `newer`. A buffer two or more frames old needs it.
    ///
    /// ```
    /// use mara_scene::{Damage, Update};
    /// use mara_types::IntRect;
    /// let a = Update::repaint(Damage::from_rects([IntRect::new(0, 0, 4, 4)]));
    /// let b = Update::repaint(Damage::from_rects([IntRect::new(9, 9, 4, 4)]));
    /// assert_eq!(a.then(&b).damage.rects((20, 20)).len(), 2);
    /// ```
    #[must_use]
    pub fn then(&self, newer: &Update) -> Update {
        if matches!(self.damage, Damage::Full) || matches!(newer.damage, Damage::Full) {
            return Update::repaint(Damage::Full);
        }
        match (self.moved, newer.moved) {
            (None, None) => Update::repaint(self.damage.union(&newer.damage)),
            // The older move happens first; nothing moves afterwards.
            (Some(moved), None) => Update {
                moved: Some(moved),
                damage: self.damage.union(&newer.damage),
            },
            // The older repaint is now copied along with everything else.
            (None, Some(moved)) => {
                let carried = shift_damage(&self.damage, moved.dx, moved.dy, moved.region);
                Update {
                    moved: Some(moved),
                    damage: newer.damage.union(&self.damage).union(&carried),
                }
            }
            (Some(a), Some(b)) if a.region == b.region => {
                let carried = shift_damage(&self.damage, b.dx, b.dy, b.region);
                let damage = newer.damage.union(&self.damage).union(&carried);
                let area = b.area.intersect(shifted(a.area, b.dx, b.dy));
                let (dx, dy) = (a.dx + b.dx, a.dy + b.dy);
                match area {
                    Some(area) if !area.is_empty() => {
                        let strips = around(b.region, area);
                        Update {
                            moved: Some(Move {
                                area,
                                dx,
                                dy,
                                region: b.region,
                            }),
                            damage: damage.union(&Damage::from_rects(strips)),
                        }
                    }
                    _ => Update::repaint(damage.union(&Damage::from_rects([b.region]))),
                }
            }
            // Two different areas moved: the older one is repainted.
            (Some(a), Some(_)) => {
                Update::repaint(self.damage.union(&Damage::from_rects([a.region]))).then(newer)
            }
        }
    }
}

impl From<Damage> for Update {
    fn from(damage: Damage) -> Self {
        Self::repaint(damage)
    }
}

impl From<&Damage> for Update {
    fn from(damage: &Damage) -> Self {
        Self::repaint(*damage)
    }
}

impl From<&Update> for Update {
    fn from(update: &Update) -> Self {
        *update
    }
}

pub(super) fn shifted(rect: IntRect, dx: i32, dy: i32) -> IntRect {
    IntRect::new(rect.x + dx, rect.y + dy, rect.width, rect.height)
}

/// Where the damaged pixels inside `region` end up after it moves.
fn shift_damage(damage: &Damage, dx: i32, dy: i32, region: IntRect) -> Damage {
    match damage {
        Damage::None => Damage::None,
        Damage::Full => Damage::Full,
        Damage::Rects(rects) => Damage::from_rects(
            rects
                .iter()
                .filter_map(|&rect| shifted(rect.intersect(region)?, dx, dy).intersect(region)),
        ),
    }
}

/// The parts of `outer` outside `inner`, which lies within it.
pub(super) fn around(outer: IntRect, inner: IntRect) -> impl Iterator<Item = IntRect> {
    let strip = IntRect::from_ltrb;
    [
        strip(outer.x, outer.y, outer.right(), inner.y),
        strip(outer.x, inner.bottom(), outer.right(), outer.bottom()),
        strip(outer.x, inner.y, inner.x, inner.bottom()),
        strip(inner.right(), inner.y, outer.right(), inner.bottom()),
    ]
    .into_iter()
    .filter(|r| !r.is_empty())
}
