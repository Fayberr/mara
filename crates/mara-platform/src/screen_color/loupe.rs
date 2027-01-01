//! The magnifier beside the pointer: pixels of the screen drawn large, the one that would be
//! taken in a frame, and its color below.

use mara_types::{Color, IntRect};

/// Pixels to each side of the one under the pointer.
const AROUND: i32 = 6;
const COLUMNS: i32 = 2 * AROUND + 1;

const EDGE: u32 = 0x0020_2020;
const LIGHT: u32 = 0x00ff_ffff;
/// Beside the screen.
const NOTHING: u32 = 0x0040_4040;

/// A picture of the screen: rows from the top, each pixel `0x00RRGGBB`.
#[derive(Clone, Copy)]
pub(super) struct Pixels<'a> {
    pub bits: &'a [u32],
    pub width: i32,
    pub height: i32,
}

impl Pixels<'_> {
    pub fn at(&self, x: i32, y: i32) -> Option<u32> {
        let inside = (0..self.width).contains(&x) && (0..self.height).contains(&y);
        inside
            .then(|| y as usize * self.width as usize + x as usize)
            .and_then(|i| self.bits.get(i))
            .map(|pixel| pixel & 0x00ff_ffff)
    }

    pub fn color_at(&self, x: i32, y: i32) -> Option<Color> {
        self.at(x, y).map(Color::hex)
    }
}

/// The sizes at one scale of the screen, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Loupe {
    cell: i32,
    line: i32,
    /// The height of the color below.
    strip: i32,
}

impl Loupe {
    pub fn new(scale: f32) -> Self {
        let pixels = |logical: f32| ((logical * scale).round() as i32).max(1);
        Self {
            cell: pixels(10.0),
            line: pixels(1.0),
            strip: pixels(20.0),
        }
    }

    /// Width and height.
    pub fn size(self) -> (i32, i32) {
        let width = COLUMNS * self.cell + 4 * self.line;
        (width, width + self.strip + self.line)
    }

    /// Where it goes: below and to the right of the pointer, or on the other side where the
    /// monitor ends.
    pub fn place(self, (x, y): (i32, i32), monitor: IntRect) -> IntRect {
        let gap = 2 * self.cell;
        let side = |at: i32, length: i32, from: i32, to: i32| {
            let start = if at + gap + length <= to {
                at + gap
            } else {
                at - gap - length
            };
            start.min(to - length).max(from)
        };
        let (width, height) = self.size();
        let left = side(x, width, monitor.x, monitor.right());
        let top = side(y, height, monitor.y, monitor.bottom());
        IntRect::from_ltrb(left, top, left + width, top + height)
    }

    /// Draws it for the pixel at `x`, `y` into `out`, rows from the top.
    pub fn draw(self, screen: Pixels, (x, y): (i32, i32), out: &mut Vec<u32>) {
        let (width, height) = self.size();
        out.clear();
        out.resize(width as usize * height as usize, EDGE);
        let mut fill = |left: i32, top: i32, w: i32, h: i32, color: u32| {
            for row in top..top + h {
                let start = row as usize * width as usize + left as usize;
                out[start..start + w as usize].fill(color);
            }
        };
        // A dark and a light line around, so that it shows on every screen.
        let line = self.line;
        fill(line, line, width - 2 * line, height - 2 * line, LIGHT);
        let inner = 2 * line;
        for row in 0..COLUMNS {
            for column in 0..COLUMNS {
                let color = screen.at(x + column - AROUND, y + row - AROUND);
                fill(
                    inner + column * self.cell,
                    inner + row * self.cell,
                    self.cell,
                    self.cell,
                    color.unwrap_or(NOTHING),
                );
            }
        }
        let taken = screen.at(x, y).unwrap_or(NOTHING);
        // The frame lies outside of the pixel it shows.
        let middle = inner + AROUND * self.cell;
        for (out_by, color) in [(2 * line, EDGE), (line, LIGHT), (0, taken)] {
            let side = self.cell + 2 * out_by;
            fill(middle - out_by, middle - out_by, side, side, color);
        }
        let below = inner + COLUMNS * self.cell + line;
        fill(inner, below, COLUMNS * self.cell, self.strip, taken);
    }
}

/// What a key does while a color is picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    Take,
    Cancel,
    /// Moves the pointer by so many pixels.
    Move(i32, i32),
}

/// By the key's Windows number. `held` is a key that was down before: the one that pressed the
/// button to get here takes nothing yet.
pub(super) fn act(key: usize, held: bool) -> Option<Act> {
    Some(match key {
        0x1b => Act::Cancel,
        // Enter and Space.
        0x0d | 0x20 if !held => Act::Take,
        0x25 => Act::Move(-1, 0),
        0x26 => Act::Move(0, -1),
        0x27 => Act::Move(1, 0),
        0x28 => Act::Move(0, 1),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_take_cancel_and_move() {
        assert_eq!(act(0x1b, true), Some(Act::Cancel));
        assert_eq!(act(0x0d, false), Some(Act::Take));
        assert_eq!(act(0x0d, true), None, "still held from the button");
        assert_eq!(act(0x25, true), Some(Act::Move(-1, 0)));
        assert_eq!(act(0x28, false), Some(Act::Move(0, 1)));
        assert_eq!(act(0x41, false), None);
    }

    /// Every pixel another color, with something in the unused byte.
    fn screen() -> Vec<u32> {
        (0..40 * 30).map(|i| 0xff00_0000 | (i * 200)).collect()
    }

    fn pixels(bits: &[u32]) -> Pixels<'_> {
        Pixels {
            bits,
            width: 40,
            height: 30,
        }
    }

    #[test]
    fn a_pixel_is_read_where_the_pointer_is() {
        let bits = screen();
        let screen = pixels(&bits);
        assert_eq!(screen.at(3, 2), Some(83 * 200));
        assert_eq!(screen.color_at(3, 2), Some(Color::hex(83 * 200)));
        for outside in [(-1, 0), (0, -1), (40, 0), (0, 30)] {
            assert_eq!(screen.at(outside.0, outside.1), None);
        }
    }

    #[test]
    fn the_magnifier_shows_the_pixels_around_and_the_color_taken() {
        let bits = screen();
        for scale in [1.0, 1.25, 2.0] {
            let loupe = Loupe::new(scale);
            let (width, height) = loupe.size();
            let mut out = Vec::new();
            loupe.draw(pixels(&bits), (10, 10), &mut out);
            assert_eq!(out.len(), (width * height) as usize);
            let inner = 2 * loupe.line;
            let middle_of = |column: i32, row: i32| {
                let at = |i: i32| inner + i * loupe.cell + loupe.cell / 2;
                out[(at(row) * width + at(column)) as usize]
            };
            assert_eq!(middle_of(AROUND, AROUND), 410 * 200, "the one taken");
            assert_eq!(middle_of(0, 0), (4 * 40 + 4) * 200);
            assert_eq!(middle_of(COLUMNS - 1, 0), (4 * 40 + 16) * 200);
            let strip = (height - inner - 2) * width + width / 2;
            assert_eq!(out[strip as usize], 410 * 200);
            assert_eq!((out[0], out[out.len() - 1]), (EDGE, EDGE));
        }
    }

    #[test]
    fn at_the_corner_of_the_screen_the_rest_is_gray() {
        let bits = screen();
        let loupe = Loupe::new(1.0);
        let mut out = Vec::new();
        loupe.draw(pixels(&bits), (0, 0), &mut out);
        let (width, _) = loupe.size();
        assert_eq!(out[(7 * width + 7) as usize], NOTHING);
        // Also with the pointer beside it, as between monitors of other heights.
        loupe.draw(pixels(&bits), (-500, 9000), &mut out);
    }

    #[test]
    fn it_stays_on_the_monitor_and_off_the_pointer() {
        let loupe = Loupe::new(1.0);
        let (width, height) = loupe.size();
        // A second monitor to the left of the first.
        let monitor = IntRect::from_ltrb(-800, 0, 0, 600);
        for x in (-800..0).step_by(7) {
            for y in (0..600).step_by(7) {
                let at = loupe.place((x, y), monitor);
                let (right, bottom) = (at.x + width, at.y + height);
                assert!(at.x >= -800 && right <= 0 && at.y >= 0 && bottom <= 600);
                let over =
                    (at.x - 10..right + 10).contains(&x) && (at.y - 10..bottom + 10).contains(&y);
                assert!(!over, "{at:?} is over {x}, {y}");
            }
        }
    }
}
