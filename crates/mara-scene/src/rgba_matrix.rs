use std::fmt;

/// A free mix of the color channels, for [`Filter::Matrix`](crate::Filter::Matrix).
///
/// There is a row for red, green, blue and alpha of the result. Each holds the shares of
/// red, green, blue and alpha of the source and an amount that is added. Colors are straight,
/// not multiplied by alpha, run from 0 to 1 and are sRGB encoded. This is the SVG filter
/// `feRgbaMatrix` with `color-interpolation-filters="sRGB"`, with the same order of values.
///
/// A row for alpha with an added amount also fills transparent pixels.
///
/// ```
/// use mara_scene::{RgbaMatrix, Filter};
/// // Red and blue change places.
/// let swap = Filter::Matrix(RgbaMatrix::new([
///     [0.0, 0.0, 1.0, 0.0, 0.0],
///     [0.0, 1.0, 0.0, 0.0, 0.0],
///     [1.0, 0.0, 0.0, 0.0, 0.0],
///     [0.0, 0.0, 0.0, 1.0, 0.0],
/// ]));
/// ```
#[derive(Clone, Copy, PartialEq)]
pub struct RgbaMatrix([[f32; 5]; 4]);

impl RgbaMatrix {
    /// Changes nothing.
    pub const IDENTITY: Self = Self([
        [1.0, 0.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0, 0.0],
    ]);

    /// Brightness as alpha, on black. Over an opaque black ground this is how bright a
    /// picture is and how much of it there is, in one number.
    pub const LUMINANCE_TO_ALPHA: Self = Self([
        [0.0; 5],
        [0.0; 5],
        [0.0; 5],
        [0.2125, 0.7154, 0.0721, 0.0, 0.0],
    ]);

    /// Values that are not finite count as 0.
    pub fn new(rows: [[f32; 5]; 4]) -> Self {
        Self(rows.map(|row| row.map(|v| if v.is_finite() { v } else { 0.0 })))
    }

    pub fn rows(&self) -> [[f32; 5]; 4] {
        self.0
    }

    /// Both matrices in one: first this one, then `next`. Values that leave 0 to 1 between
    /// the two are not cut off, as they would be with two filters.
    pub fn then(&self, next: &Self) -> Self {
        Self::new(next.0.map(|row| {
            std::array::from_fn(|column| {
                let sum: f32 = (0..4).map(|k| row[k] * self.0[k][column]).sum();
                sum + if column == 4 { row[4] } else { 0.0 }
            })
        }))
    }

    /// Whether transparent pixels stay transparent.
    pub fn keeps_transparent(&self) -> bool {
        self.0[3][4] <= 0.0
    }

    /// Whether opaque pixels stay opaque, whatever their color.
    pub fn keeps_opaque(&self) -> bool {
        let [r, g, b, a, add] = self.0[3];
        a + add + r.min(0.0) + g.min(0.0) + b.min(0.0) >= 1.0
    }

    /// The premultiplied result for one pixel, from premultiplied bytes in the order red,
    /// green, blue, alpha. Renderers on the graphics card repeat these steps.
    pub fn apply(&self, [r, g, b, a]: [u8; 4]) -> [u8; 4] {
        let straight = |v: u8| {
            if a == 0 {
                0.0
            } else {
                f32::from(v) / f32::from(a)
            }
        };
        let v = [straight(r), straight(g), straight(b), f32::from(a) / 255.0];
        let row = |[r, g, b, a, add]: [f32; 5]| {
            (r * v[0] + g * v[1] + b * v[2] + a * v[3] + add).clamp(0.0, 1.0)
        };
        let alpha = row(self.0[3]) * 255.0;
        let color = |i: usize| (row(self.0[i]) * alpha + 0.5) as u8;
        [color(0), color(1), color(2), (alpha + 0.5) as u8]
    }
}

impl Default for RgbaMatrix {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl fmt::Debug for RgbaMatrix {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("RgbaMatrix").field(&self.0).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matrix_works_on_straight_colors_and_can_add_alpha() {
        let half_red = [128, 0, 0, 128];
        assert_eq!(RgbaMatrix::IDENTITY.apply(half_red), half_red);
        // Straight red is 1 here, so all of it goes to green.
        let mut rows = RgbaMatrix::IDENTITY.rows();
        rows[0] = [0.0; 5];
        rows[1] = [1.0, 0.0, 0.0, 0.0, 0.0];
        assert_eq!(RgbaMatrix::new(rows).apply(half_red), [0, 128, 0, 128]);
        // Alpha from an amount alone paints also where nothing was.
        rows[3] = [0.0, 0.0, 0.0, 0.0, 0.5];
        rows[2] = [0.0, 0.0, 0.0, 0.0, 1.0];
        let fill = RgbaMatrix::new(rows);
        assert_eq!(fill.apply([0; 4]), [0, 0, 128, 128]);
        assert!(!fill.keeps_transparent() && !fill.keeps_opaque());
        assert!(RgbaMatrix::IDENTITY.keeps_transparent());
        assert!(RgbaMatrix::IDENTITY.keeps_opaque());
    }

    #[test]
    fn two_matrices_in_one_do_the_first_first() {
        let mut brighter = RgbaMatrix::IDENTITY.rows();
        brighter[0][4] = 0.25;
        let mut double = RgbaMatrix::IDENTITY.rows();
        double[0][0] = 2.0;
        let (brighter, double) = (RgbaMatrix::new(brighter), RgbaMatrix::new(double));
        let px = [51, 0, 0, 255];
        for (a, b) in [(brighter, double), (double, brighter)] {
            let once = a.then(&b).apply(px)[0];
            assert!(once.abs_diff(b.apply(a.apply(px))[0]) <= 2);
        }
        assert_ne!(brighter.then(&double), double.then(&brighter));
    }

    #[test]
    fn values_that_are_no_numbers_count_as_nothing() {
        let matrix = RgbaMatrix::new([[f32::NAN; 5], [f32::INFINITY; 5], [0.0; 5], [0.0; 5]]);
        assert_eq!(matrix.apply([255; 4]), [0; 4]);
    }
}
