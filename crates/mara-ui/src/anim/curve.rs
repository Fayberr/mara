//! Easing curves and spring physics.

/// How progress runs over time: a CSS cubic-bezier curve or a number of steps.
///
/// ```
/// use mara_ui::Ease;
/// let overshoot = Ease::cubic_bezier(0.34, 1.56, 0.64, 1.0);
/// let ticking = Ease::steps(12);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ease(Kind);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Bezier { x1: f32, y1: f32, x2: f32, y2: f32 },
    Steps { count: u32, at_start: bool },
}

impl Ease {
    pub const LINEAR: Ease = Ease::cubic_bezier(0.0, 0.0, 1.0, 1.0);
    /// The CSS `ease`.
    pub const DEFAULT: Ease = Ease::cubic_bezier(0.25, 0.1, 0.25, 1.0);
    /// Starts slowly.
    pub const IN: Ease = Ease::cubic_bezier(0.42, 0.0, 1.0, 1.0);
    /// Ends slowly. A good choice for things reacting to input.
    pub const OUT: Ease = Ease::cubic_bezier(0.0, 0.0, 0.58, 1.0);
    /// Starts and ends slowly.
    pub const IN_OUT: Ease = Ease::cubic_bezier(0.42, 0.0, 0.58, 1.0);

    /// The same parameters as CSS. The x coordinates are kept within 0 and 1.
    pub const fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32) -> Ease {
        const fn unit(v: f32) -> f32 {
            if v < 0.0 {
                0.0
            } else if v > 1.0 {
                1.0
            } else {
                v
            }
        }
        Ease(Kind::Bezier {
            x1: unit(x1),
            y1,
            x2: unit(x2),
            y2,
        })
    }

    /// Jumps in `count` equal steps, each at the end of its share of the time,
    /// as CSS `steps(count, end)`: it starts at the old value and reaches the
    /// new one at the very end. At least one step.
    ///
    /// Good for the pictures of a sprite, a ticking hand or a typing cursor.
    pub const fn steps(count: u32) -> Ease {
        Ease(Kind::Steps {
            count: if count == 0 { 1 } else { count },
            at_start: false,
        })
    }

    /// Like [`steps`](Self::steps), but each step comes at the start of its
    /// share, as CSS `steps(count, start)`: the first one is taken at once.
    pub const fn steps_start(count: u32) -> Ease {
        Ease(Kind::Steps {
            count: if count == 0 { 1 } else { count },
            at_start: true,
        })
    }

    /// Whether it jumps, so that there is no speed to speak of.
    pub(crate) fn jumps(self) -> bool {
        matches!(self.0, Kind::Steps { .. })
    }

    /// Progress and its slope at time fraction `x`.
    pub(crate) fn at(self, x: f32) -> (f32, f32) {
        let x = x.clamp(0.0, 1.0);
        let (x1, y1, x2, y2) = match self.0 {
            Kind::Bezier { x1, y1, x2, y2 } => (x1, y1, x2, y2),
            Kind::Steps { count, at_start } => {
                let count = count as f32;
                // A step that is due must not wait for a frame over a rounding error.
                let taken = (x * count + 1e-4).floor() + if at_start { 1.0 } else { 0.0 };
                return ((taken / count).min(1.0), 0.0);
            }
        };
        // One coordinate of the curve and its derivative by the parameter.
        let curve = |a: f32, b: f32, t: f32| {
            let u = 1.0 - t;
            let value = 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t;
            let slope = 3.0 * u * u * a + 6.0 * u * t * (b - a) + 3.0 * t * t * (1.0 - b);
            (value, slope)
        };
        // Newton converges fast but can leave the interval; bisection cannot.
        let (mut lo, mut hi, mut t) = (0.0_f32, 1.0_f32, x);
        for _ in 0..24 {
            let (value, slope) = curve(x1, x2, t);
            let error = value - x;
            if error.abs() < 1e-6 {
                break;
            }
            if error < 0.0 {
                lo = t;
            } else {
                hi = t;
            }
            let guess = t - error / slope;
            t = if slope > 1e-6 && guess > lo && guess < hi {
                guess
            } else {
                (lo + hi) * 0.5
            };
        }
        let (y, dy) = curve(y1, y2, t);
        let (_, dx) = curve(x1, x2, t);
        // A vertical tangent has no slope; cap it instead.
        (y, (dy / dx.max(1e-3)).clamp(-20.0, 20.0))
    }
}

/// A damped spring of unit mass. Higher stiffness is faster, higher damping
/// bounces less; `2 * sqrt(stiffness)` is the fastest motion without overshoot.
///
/// ```
/// use mara_ui::Spring;
/// let lively = Spring::new(300.0, 20.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub const fn new(stiffness: f32, damping: f32) -> Spring {
        Spring { stiffness, damping }
    }

    /// Distance from the target and speed, `t` seconds after starting `x0`
    /// away from it with speed `v0`. Exact, so frame rate does not matter.
    pub(crate) fn at(self, x0: f32, v0: f32, t: f32) -> (f32, f32) {
        if !(self.stiffness > 0.0 && self.stiffness.is_finite()) {
            return (0.0, 0.0);
        }
        let omega = self.stiffness.sqrt();
        let zeta = self.damping.max(0.0) / (2.0 * omega);
        if zeta < 0.999 {
            let damped = omega * (1.0 - zeta * zeta).sqrt();
            let decay = (-zeta * omega * t).exp();
            let (sin, cos) = (damped * t).sin_cos();
            let b = (v0 + zeta * omega * x0) / damped;
            let x = decay * (x0 * cos + b * sin);
            let v = decay * damped * (b * cos - x0 * sin) - zeta * omega * x;
            (x, v)
        } else if zeta <= 1.001 {
            let b = v0 + omega * x0;
            let decay = (-omega * t).exp();
            ((x0 + b * t) * decay, (v0 - omega * b * t) * decay)
        } else {
            let root = (zeta * zeta - 1.0).sqrt();
            let (r1, r2) = (-omega * (zeta - root), -omega * (zeta + root));
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezier_hits_its_ends_and_matches_css() {
        for ease in [
            Ease::LINEAR,
            Ease::DEFAULT,
            Ease::IN,
            Ease::OUT,
            Ease::IN_OUT,
        ] {
            assert!(ease.at(0.0).0.abs() < 1e-5);
            assert!((ease.at(1.0).0 - 1.0).abs() < 1e-5);
        }
        assert!((Ease::LINEAR.at(0.3).0 - 0.3).abs() < 1e-4);
        // Value of `ease` at half time, as browsers compute it.
        assert!((Ease::DEFAULT.at(0.5).0 - 0.8024).abs() < 1e-3);
        assert!((Ease::IN_OUT.at(0.5).0 - 0.5).abs() < 1e-4);
    }

    #[test]
    fn steps_match_css() {
        let at = |ease: Ease| [0.0, 0.24, 0.25, 0.6, 0.99, 1.0].map(|x| ease.at(x).0);
        assert_eq!(at(Ease::steps(4)), [0.0, 0.0, 0.25, 0.5, 0.75, 1.0]);
        assert_eq!(at(Ease::steps_start(4)), [0.25, 0.25, 0.5, 0.75, 1.0, 1.0]);
        assert_eq!(at(Ease::steps(0)), [0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        // Every tenth exactly on time, whatever the fraction rounds to.
        for i in 0..10_u16 {
            let x = f32::from(i) / 10.0;
            assert_eq!(Ease::steps(10).at(x).0, x);
        }
    }

    #[test]
    fn spring_starts_as_told_and_comes_to_rest() {
        for damping in [5.0, 2.0 * 200.0_f32.sqrt(), 80.0] {
            let spring = Spring::new(200.0, damping);
            let (x, v) = spring.at(10.0, -3.0, 0.0);
            assert!((x - 10.0).abs() < 1e-3 && (v + 3.0).abs() < 1e-3);
            let (x, v) = spring.at(10.0, -3.0, 8.0);
            assert!(x.abs() < 1e-3 && v.abs() < 1e-2, "{damping}: {x} {v}");
            // The speed is the derivative of the position.
            let (a, _) = spring.at(10.0, -3.0, 0.1999);
            let (b, _) = spring.at(10.0, -3.0, 0.2001);
            let (_, v) = spring.at(10.0, -3.0, 0.2);
            assert!(((b - a) / 0.0002 - v).abs() < 0.1, "{damping}");
        }
    }
}
