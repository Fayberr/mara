//! Moving along a path at an even speed.

use mara_scene::{Path, PathVerb};
use mara_types::Point;
use std::rc::Rc;

/// Straight pieces one curve is measured in. Directions are blended within a
/// piece, so that turning along it shows no steps.
const PIECES: u16 = 48;

/// A straight piece of the way.
#[derive(Clone, Copy, Debug)]
struct Piece {
    /// The length of the way up to its end.
    until: f32,
    from: Point,
    to: Point,
    /// Which way the path runs at both ends, as vectors of length one.
    heading: (Point, Point),
}

/// A [`Path`] to move along: where a fraction of its length is, and which way
/// the path runs there. Equal steps of the fraction are equal distances, on
/// straight lines and in tight curves alike. Cheap to clone.
///
/// Coordinates are logical pixels. Used as a shift they count from the
/// element's own place, so a path that starts at 0, 0 starts there. Between the
/// parts of a path (`move_to`) it jumps.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn lap(_cx: Scope) -> Element {
///     let way = Route::new(&Path::circle(Point::new(0.0, 0.0), 60.0));
///     let done = Keyframes::new(ms(3000), [(0.0, 0.0), (1.0, 1.0)]).forever().play();
///     row().size(20.0).bg(Color::hex(0x6366f1)).along_rx(&way, done)
/// }
/// # let ui = Ui::new(lap, UiConfig::default());
/// ```
#[derive(Clone, Debug)]
pub struct Route {
    pieces: Rc<[Piece]>,
    turning: bool,
}

fn mix(a: Point, b: Point, t: f32) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn minus(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

/// `v` with length one, or `None` if it points nowhere.
fn unit(v: Point) -> Option<Point> {
    let length = v.x.hypot(v.y);
    (length > 1e-6 && length.is_finite()).then(|| Point::new(v.x / length, v.y / length))
}

/// The point and the derivative of a cubic at `t`.
fn cubic(p: [Point; 4], t: f32) -> (Point, Point) {
    let (ab, bc, cd) = (mix(p[0], p[1], t), mix(p[1], p[2], t), mix(p[2], p[3], t));
    let (abc, bcd) = (mix(ab, bc, t), mix(bc, cd, t));
    (mix(abc, bcd, t), minus(bcd, abc))
}

struct Survey {
    pieces: Vec<Piece>,
    length: f32,
}

impl Survey {
    fn piece(&mut self, from: Point, to: Point, heading: (Option<Point>, Option<Point>)) {
        let step = minus(to, from);
        // Nothing to walk, or nothing that can be measured.
        let Some(straight) = unit(step) else {
            return;
        };
        self.length += step.x.hypot(step.y);
        self.pieces.push(Piece {
            until: self.length,
            from,
            to,
            heading: (heading.0.unwrap_or(straight), heading.1.unwrap_or(straight)),
        });
    }

    fn curve(&mut self, p: [Point; 4]) {
        let mut last = cubic(p, 0.0);
        for i in 1..=PIECES {
            let next = cubic(p, f32::from(i) / f32::from(PIECES));
            self.piece(last.0, next.0, (unit(last.1), unit(next.1)));
            last = next;
        }
    }
}

impl Route {
    /// Measures `path` once.
    pub fn new(path: &Path) -> Self {
        let mut survey = Survey {
            pieces: Vec::new(),
            length: 0.0,
        };
        let (mut start, mut at) = (Point::ZERO, Point::ZERO);
        for verb in path.verbs() {
            match *verb {
                PathVerb::MoveTo(p) => (start, at) = (p, p),
                PathVerb::LineTo(p) => {
                    survey.piece(at, p, (None, None));
                    at = p;
                }
                PathVerb::QuadTo(c, p) => {
                    let third = 2.0 / 3.0;
                    survey.curve([at, mix(at, c, third), mix(p, c, third), p]);
                    at = p;
                }
                PathVerb::CubicTo(a, b, p) => {
                    survey.curve([at, a, b, p]);
                    at = p;
                }
                PathVerb::Close => {
                    survey.piece(at, start, (None, None));
                    at = start;
                }
            }
        }
        if survey.pieces.is_empty() {
            // A path without length is a place to stand on.
            let right = Point::new(1.0, 0.0);
            survey.pieces.push(Piece {
                until: 0.0,
                from: at,
                to: at,
                heading: (right, right),
            });
        }
        Self {
            pieces: survey.pieces.into(),
            turning: false,
        }
    }

    /// Elements moving [`along`](crate::Styled::along) it turn into its
    /// direction. Their own right side points ahead.
    pub fn turning(mut self) -> Self {
        self.turning = true;
        self
    }

    pub(crate) fn turns(&self) -> bool {
        self.turning
    }

    /// How long the way is, in logical pixels.
    pub fn length(&self) -> f32 {
        self.pieces.last().map_or(0.0, |piece| piece.until)
    }

    /// The piece a fraction of the length is in, and how far into it. Fractions
    /// beyond the ends stay at the ends.
    fn find(&self, fraction: f32) -> Option<(&Piece, f32)> {
        let fraction = if fraction.is_nan() { 0.0 } else { fraction };
        let walked = fraction.clamp(0.0, 1.0) * self.length();
        // At a corner the next piece counts, so turning is over on arrival.
        let index = self.pieces.partition_point(|piece| piece.until <= walked);
        let piece = self.pieces.get(index).or(self.pieces.last())?;
        let before = index.checked_sub(1).and_then(|i| self.pieces.get(i));
        let start = before.map_or(0.0, |piece| piece.until);
        let length = piece.until - start;
        let t = if index < self.pieces.len() && length > 0.0 {
            (walked - start) / length
        } else {
            1.0
        };
        Some((piece, t.clamp(0.0, 1.0)))
    }

    /// The point a fraction of the length along the way, from 0 to 1, ready for
    /// [`translate_rx`](crate::Styled::translate_rx).
    pub fn at(&self, fraction: f32) -> (f32, f32) {
        self.find(fraction).map_or((0.0, 0.0), |(piece, t)| {
            let p = mix(piece.from, piece.to, t);
            (p.x, p.y)
        })
    }

    /// Which way the path runs there, in degrees clockwise from pointing right,
    /// ready for [`rotate_rx`](crate::Styled::rotate_rx).
    pub fn direction(&self, fraction: f32) -> f32 {
        self.find(fraction).map_or(0.0, |(piece, t)| {
            let (a, b) = piece.heading;
            let v = mix(a, b, t);
            v.y.atan2(v.x).to_degrees()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(data: &str) -> Route {
        Route::new(&Path::from_svg(data).expect("path data"))
    }

    #[test]
    fn equal_fractions_are_equal_distances_on_curves_too() {
        // Control points bunched at one end: even steps of the curve's own
        // parameter would be very uneven.
        let way = svg("M0 0 C2 0 4 0 100 80 L100 120");
        let steps: Vec<f32> = (0..50)
            .map(|i| {
                let (a, b) = (way.at(i as f32 / 50.0), way.at((i + 1) as f32 / 50.0));
                (b.0 - a.0).hypot(b.1 - a.1)
            })
            .collect();
        let each = way.length() / 50.0;
        // One step cuts the corner between curve and line.
        let off = steps.iter().filter(|s| (*s - each).abs() > each * 0.02);
        assert!(off.count() <= 1, "{each}: {steps:?}");
    }

    #[test]
    fn a_circle_is_as_long_as_it_should_be_and_turns_without_steps() {
        let way = Route::new(&Path::circle(Point::new(0.0, 0.0), 50.0));
        let round = std::f32::consts::TAU * 50.0;
        assert!((way.length() - round).abs() < 0.15, "{}", way.length());
        let mut last = way.direction(0.0);
        for i in 1..=2000 {
            let next = way.direction(i as f32 / 2000.0);
            let turn = (next - last + 540.0).rem_euclid(360.0) - 180.0;
            assert!((turn.abs() - 0.18).abs() < 0.05, "{i}: {turn}");
            last = next;
        }
    }

    #[test]
    fn corners_turn_at_once_and_ends_hold() {
        let way = svg("M0 0 H100 V100");
        assert_eq!(way.at(0.25), (50.0, 0.0));
        assert_eq!(way.direction(0.49), 0.0);
        assert_eq!(way.at(0.5), (100.0, 0.0));
        assert_eq!(way.direction(0.5), 90.0);
        assert_eq!(way.at(1.0), (100.0, 100.0));
        assert_eq!(way.direction(1.0), 90.0);
        assert_eq!(way.at(1.4), way.at(1.0));
        assert_eq!(way.at(-3.0), (0.0, 0.0));
        assert_eq!(way.at(f32::NAN), (0.0, 0.0));
    }

    #[test]
    fn parts_are_jumped_between_and_closing_counts() {
        let way = svg("M0 0 H10 M50 0 H60");
        assert_eq!(way.length(), 20.0);
        assert_eq!(way.at(0.75), (55.0, 0.0));
        assert_eq!(svg("M0 0 H30 V40 Z").length(), 120.0);
        let nowhere = svg("M7 9");
        assert_eq!((nowhere.length(), nowhere.at(0.5)), (0.0, (7.0, 9.0)));
        assert_eq!(Route::new(&Path::default()).at(0.5), (0.0, 0.0));
    }
}
