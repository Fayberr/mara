/// A position or displacement in pixels, with y increasing downwards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self::new(0.0, 0.0);

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// A width and height in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const ZERO: Self = Self::new(0.0, 0.0);

    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// An axis-aligned rectangle. Left and top are inclusive, right and bottom exclusive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self::new(left, top, right - left, bottom - top)
    }

    pub const fn right(self) -> f32 {
        self.x + self.width
    }

    pub const fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub const fn origin(self) -> Point {
        Point::new(self.x, self.y)
    }

    pub const fn size(self) -> Size {
        Size::new(self.width, self.height)
    }

    pub const fn center(self) -> Point {
        Point::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    pub fn contains(self, point: Point) -> bool {
        !self.is_empty()
            && point.x >= self.x
            && point.x < self.right()
            && point.y >= self.y
            && point.y < self.bottom()
    }

    /// Returns the common area, if it has positive width and height.
    pub fn intersect(self, other: Self) -> Option<Self> {
        if self.is_empty() || other.is_empty() {
            return None;
        }
        let rect = Self::from_ltrb(
            self.x.max(other.x),
            self.y.max(other.y),
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        (!rect.is_empty()).then_some(rect)
    }

    /// Returns the bounding rectangle of the non-empty inputs.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self::from_ltrb(
            self.x.min(other.x),
            self.y.min(other.y),
            self.right().max(other.right()),
            self.bottom().max(other.bottom()),
        )
    }

    /// Moves each edge inward by its corresponding inset.
    pub fn inset(self, insets: Insets) -> Self {
        Self::new(
            self.x + insets.left,
            self.y + insets.top,
            self.width - insets.left - insets.right,
            self.height - insets.top - insets.bottom,
        )
    }

    /// Moves all edges out by the same amount.
    pub fn outset(self, amount: f32) -> Self {
        self.inset(Insets::from(-amount))
    }

    pub fn translate(self, offset: Point) -> Self {
        Self::new(
            self.x + offset.x,
            self.y + offset.y,
            self.width,
            self.height,
        )
    }

    pub fn is_empty(self) -> bool {
        !(self.width > 0.0 && self.height > 0.0)
    }

    /// Covers the complete rectangle in integer pixels, rounding edges outwards.
    pub fn round_out(self) -> IntRect {
        let x = self.x.floor() as i32;
        let y = self.y.floor() as i32;
        if self.is_empty() {
            return IntRect::new(x, y, 0, 0);
        }
        IntRect::from_ltrb(
            x,
            y,
            self.right().ceil() as i32,
            self.bottom().ceil() as i32,
        )
    }
}

/// A rectangle in whole pixels, using exclusive right and bottom edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct IntRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl IntRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn from_ltrb(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self::new(
            left,
            top,
            right.saturating_sub(left),
            bottom.saturating_sub(top),
        )
    }

    pub const fn right(self) -> i32 {
        self.x.saturating_add(self.width)
    }

    pub const fn bottom(self) -> i32 {
        self.y.saturating_add(self.height)
    }

    pub const fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub fn intersect(self, other: Self) -> Option<Self> {
        let rect = Self::from_ltrb(
            self.x.max(other.x),
            self.y.max(other.y),
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        (!self.is_empty() && !other.is_empty() && !rect.is_empty()).then_some(rect)
    }
}

impl From<IntRect> for Rect {
    fn from(rect: IntRect) -> Self {
        Self::new(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
        )
    }
}

/// Distances from a rectangle's four edges.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Insets {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }
}

impl From<f32> for Insets {
    fn from(all: f32) -> Self {
        Self::new(all, all, all, all)
    }
}

impl From<(f32, f32)> for Insets {
    /// Uses CSS shorthand order, vertical followed by horizontal.
    fn from((vertical, horizontal): (f32, f32)) -> Self {
        Self::new(vertical, horizontal, vertical, horizontal)
    }
}

/// Corner radii in clockwise order, starting at the top left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl Corners {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    pub const fn new(top_left: f32, top_right: f32, bottom_right: f32, bottom_left: f32) -> Self {
        Self {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }
}

impl From<f32> for Corners {
    fn from(all: f32) -> Self {
        Self::new(all, all, all, all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_area_and_edges() {
        let a = Rect::from_ltrb(1.0, 2.0, 9.0, 10.0);
        let b = Rect::new(5.0, -2.0, 8.0, 6.0);
        assert!(a.contains(Point::new(1.0, 2.0)));
        assert!(!a.contains(Point::new(9.0, 2.0)));
        assert!(!a.contains(Point::new(1.0, 10.0)));
        assert_eq!(a.center(), Point::new(5.0, 6.0));
        assert_eq!(a.intersect(b), Some(Rect::new(5.0, 2.0, 4.0, 2.0)));
        assert_eq!(a.intersect(Rect::new(9.0, 2.0, 1.0, 1.0)), None);
        assert_eq!(a.union(b), Rect::from_ltrb(1.0, -2.0, 13.0, 10.0));
        assert_eq!(a.union(Rect::ZERO), a);
        assert_eq!(a.inset((1.0, 2.0).into()), Rect::new(3.0, 3.0, 4.0, 6.0));
        assert_eq!(a.outset(2.0), Rect::new(-1.0, 0.0, 12.0, 12.0));
    }

    #[test]
    fn rect_round_out_covers_fractional_pixels() {
        assert_eq!(
            Rect::from_ltrb(-2.2, 1.5, -0.5, 6.25).round_out(),
            IntRect::new(-3, 1, 3, 6)
        );
        assert!(Rect::new(2.5, 2.5, 0.0, 1.0).round_out().is_empty());
    }
}
