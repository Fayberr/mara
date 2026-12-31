use crate::{FillRule, Shape, Stroke, SvgPathError};
use mara_types::{Point, Rect};

/// A single path command. Curves store control points followed by the endpoint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathVerb {
    MoveTo(Point),
    LineTo(Point),
    QuadTo(Point, Point),
    CubicTo(Point, Point, Point),
    Close,
}

impl PathVerb {
    pub(crate) fn points(&self) -> impl Iterator<Item = Point> {
        let points = match *self {
            Self::MoveTo(p) | Self::LineTo(p) => [Some(p), None, None],
            Self::QuadTo(c, p) => [Some(c), Some(p), None],
            Self::CubicTo(c1, c2, p) => [Some(c1), Some(c2), Some(p)],
            Self::Close => [None; 3],
        };
        points.into_iter().flatten()
    }
}

/// A sequence of subpaths, with all coordinates in the same space.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    verbs: Vec<PathVerb>,
    hard: bool,
}

impl Path {
    pub const fn new() -> Self {
        Self {
            verbs: Vec::new(),
            hard: false,
        }
    }

    pub fn verbs(&self) -> &[PathVerb] {
        &self.verbs
    }

    /// Whether the path is drawn without smoothing. See [`set_hard_edges`](Self::set_hard_edges).
    pub fn hard_edges(&self) -> bool {
        self.hard
    }

    /// Draws the path without smoothing, as a fill, a stroke and a clip: a pixel belongs to it
    /// if its center does, and then all of it. For pixel art and technical drawings. Lines
    /// thinner than a device pixel get gaps.
    pub fn set_hard_edges(&mut self, hard: bool) -> &mut Self {
        self.hard = hard;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.verbs.is_empty()
    }

    pub fn move_to(&mut self, point: Point) -> &mut Self {
        self.verbs.push(PathVerb::MoveTo(point));
        self
    }

    pub fn line_to(&mut self, point: Point) -> &mut Self {
        self.verbs.push(PathVerb::LineTo(point));
        self
    }

    pub fn quad_to(&mut self, control: Point, point: Point) -> &mut Self {
        self.verbs.push(PathVerb::QuadTo(control, point));
        self
    }

    pub fn cubic_to(&mut self, control1: Point, control2: Point, point: Point) -> &mut Self {
        self.verbs
            .push(PathVerb::CubicTo(control1, control2, point));
        self
    }

    pub fn close(&mut self) -> &mut Self {
        self.verbs.push(PathVerb::Close);
        self
    }

    /// Builds a clockwise, closed rectangular outline.
    pub fn rect(rect: Rect) -> Self {
        Shape::rect(rect).to_path()
    }

    /// Builds a clockwise circle with four cubic segments.
    pub fn circle(center: Point, radius: f32) -> Self {
        Shape::rounded(
            Rect::new(
                center.x - radius,
                center.y - radius,
                2.0 * radius,
                2.0 * radius,
            ),
            radius,
        )
        .to_path()
    }

    /// Parses SVG path data, reducing arcs and shorthand to the base verbs.
    pub fn from_svg(data: &str) -> Result<Self, SvgPathError> {
        crate::svg::parse(data)
    }

    /// Returns conservative bounds including all Bézier control points.
    pub fn bounds(&self) -> Option<Rect> {
        let mut points = self.verbs.iter().flat_map(PathVerb::points);
        let first = points.next()?;
        let (mut left, mut top, mut right, mut bottom) = (first.x, first.y, first.x, first.y);
        for p in points {
            left = left.min(p.x);
            top = top.min(p.y);
            right = right.max(p.x);
            bottom = bottom.max(p.y);
        }
        Some(Rect::from_ltrb(left, top, right, bottom))
    }

    /// Tests whether `point` lies inside the filled region using `rule`.
    pub fn contains(&self, point: Point, rule: FillRule) -> bool {
        crate::path_geom::contains(self, point, rule)
    }

    /// Tests whether `point` lies on the line that `stroke` draws along this path, or within
    /// `tolerance` of it. Width, caps and joins count as they are drawn; the gaps of a dashed
    /// line count as line, since a pointer aims at the whole of it.
    ///
    /// ```
    /// use mara_scene::{Path, Stroke};
    /// use mara_types::Point;
    /// let line = Path::from_svg("M0 0 H100")?;
    /// let stroke = Stroke::new(2.0);
    /// assert!(!line.stroke_contains(Point::new(50.0, 4.0), &stroke, 0.0));
    /// assert!(line.stroke_contains(Point::new(50.0, 4.0), &stroke, 3.0));
    /// # Ok::<(), mara_scene::SvgPathError>(())
    /// ```
    pub fn stroke_contains(&self, point: Point, stroke: &Stroke, tolerance: f32) -> bool {
        crate::path_stroke::contains(self, point, stroke, tolerance)
    }

    /// Returns a matching [`Shape`] if this path is a single closed axis-aligned
    /// rectangle or rounded rectangle matching [`Shape::to_path`].
    pub fn as_shape(&self) -> Option<Shape> {
        crate::path_geom::as_shape(self)
    }
}

impl std::str::FromStr for Path {
    type Err = SvgPathError;

    fn from_str(data: &str) -> Result<Self, Self::Err> {
        Self::from_svg(data)
    }
}
