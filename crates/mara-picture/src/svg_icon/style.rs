//! What an SVG element passes on to those inside it, and how its values are written.

use super::xml::{Document, Node};
use super::{SvgPaint, default_stroke};
use mara_scene::{FillRule, LineCap, LineJoin, Stroke};
use mara_types::{Affine, Color, Rect};

/// How a shape is filled.
#[derive(Clone, Copy, Debug)]
pub(super) enum Fill {
    Paint(SvgPaint),
    /// The place of a `pattern` element.
    Pattern(usize),
}

#[derive(Clone, Debug)]
pub(super) struct Style {
    pub fill: Fill,
    pub fill_rule: FillRule,
    pub stroke: SvgPaint,
    pub stroke_props: Stroke,
    pub fill_opacity: f32,
    pub stroke_opacity: f32,
    /// Drawn without smoothing.
    pub hard: bool,
    /// The places of the `marker` elements for the start, the corners and the end of a line.
    pub markers: [Option<usize>; 3],
    /// In a marker, the fill and the stroke of the line it is on.
    pub context: Option<(SvgPaint, SvgPaint)>,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: Fill::Paint(SvgPaint::CurrentColor),
            fill_rule: FillRule::NonZero,
            stroke: SvgPaint::None,
            stroke_props: default_stroke(),
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            hard: false,
            markers: [None; 3],
            context: None,
        }
    }
}

impl Style {
    /// What is inside `node` starts with this, if `self` is what `node` starts with.
    pub fn apply(&mut self, node: &Node, document: &Document) {
        let stroke = &mut self.stroke_props;
        for (name, val) in &node.attrs {
            let word = val.trim();
            match name.as_str() {
                "fill" => {
                    if let Some(paint) = read_paint(word, self.context, document) {
                        self.fill = paint;
                    }
                }
                "stroke" => match read_paint(word, self.context, document) {
                    Some(Fill::Paint(paint)) => self.stroke = paint,
                    // Only areas are filled with a pattern.
                    Some(Fill::Pattern(_)) => self.stroke = after_link(word),
                    None => {}
                },
                "fill-rule" => match word {
                    "evenodd" => self.fill_rule = FillRule::EvenOdd,
                    "nonzero" => self.fill_rule = FillRule::NonZero,
                    _ => {}
                },
                "fill-opacity" => {
                    self.fill_opacity = parse_opacity(val).unwrap_or(self.fill_opacity)
                }
                "stroke-opacity" => {
                    self.stroke_opacity = parse_opacity(val).unwrap_or(self.stroke_opacity);
                }
                "stroke-width" => {
                    if let Some(w) = parse_number(val).filter(|w| *w >= 0.0) {
                        stroke.width = w;
                    }
                }
                "stroke-linecap" => match word {
                    "butt" => stroke.cap = LineCap::Butt,
                    "round" => stroke.cap = LineCap::Round,
                    "square" => stroke.cap = LineCap::Square,
                    _ => {}
                },
                "stroke-linejoin" => match word {
                    "miter" => stroke.join = LineJoin::Miter,
                    "round" => stroke.join = LineJoin::Round,
                    "bevel" => stroke.join = LineJoin::Bevel,
                    _ => {}
                },
                "stroke-miterlimit" => {
                    if let Some(m) = parse_number(val).filter(|m| *m >= 1.0) {
                        stroke.miter_limit = m;
                    }
                }
                "shape-rendering" => self.hard = matches!(word, "crispEdges" | "optimizeSpeed"),
                "marker-start" => self.markers[0] = marker(word, document),
                "marker-mid" => self.markers[1] = marker(word, document),
                "marker-end" => self.markers[2] = marker(word, document),
                _ => {}
            }
        }
    }
}

fn marker(word: &str, document: &Document) -> Option<usize> {
    let at = document.target(word)?;
    (document.node(at)?.name == "marker").then_some(at)
}

/// A paint, or nothing where it cannot be read and the one from outside stays.
fn read_paint(
    word: &str,
    context: Option<(SvgPaint, SvgPaint)>,
    document: &Document,
) -> Option<Fill> {
    match word {
        "context-fill" => return context.map(|(fill, _)| Fill::Paint(fill)),
        "context-stroke" => return context.map(|(_, stroke)| Fill::Paint(stroke)),
        _ => {}
    }
    if !word.starts_with("url(") {
        return parse_paint(word).map(Fill::Paint);
    }
    let pattern = document
        .target(word)
        .filter(|&at| document.node(at).is_some_and(|node| node.name == "pattern"));
    match pattern {
        Some(at) => Some(Fill::Pattern(at)),
        None => word
            .split_once(')')
            .and_then(|(_, other)| parse_paint(other))
            .map(Fill::Paint),
    }
}

/// The paint written after a link, for where the link cannot be used.
fn after_link(word: &str) -> SvgPaint {
    word.split_once(')')
        .and_then(|(_, other)| parse_paint(other))
        .unwrap_or(SvgPaint::None)
}

/// A length, where a percentage is one of `whole`.
pub(super) fn parse_length(value: &str, whole: f32) -> Option<f32> {
    match value.trim().strip_suffix('%') {
        Some(percent) => Some(parse_number(percent)? / 100.0 * whole),
        None => parse_number(value),
    }
}

/// A list of `translate`, `scale`, `rotate`, `skewX`, `skewY` and `matrix`.
pub(super) fn parse_transform(value: &str) -> Option<Affine> {
    let mut all = Affine::IDENTITY;
    let mut rest = value.trim();
    while !rest.is_empty() {
        let (name, after) = rest.split_once('(')?;
        let (numbers, after) = after.split_once(')')?;
        let n = parse_number_list(numbers);
        let turn = |degrees: f32| Affine::rotate(degrees.to_radians());
        let next = match (name.trim(), n.as_slice()) {
            ("translate", &[x]) => Affine::translate(x, 0.0),
            ("translate", &[x, y]) => Affine::translate(x, y),
            ("scale", &[k]) => Affine::scale(k, k),
            ("scale", &[x, y]) => Affine::scale(x, y),
            ("rotate", &[a]) => turn(a),
            ("rotate", &[a, x, y]) => Affine::translate(x, y) * turn(a) * Affine::translate(-x, -y),
            ("skewX", &[a]) => Affine::new(1.0, 0.0, a.to_radians().tan(), 1.0, 0.0, 0.0),
            ("skewY", &[a]) => Affine::new(1.0, a.to_radians().tan(), 0.0, 1.0, 0.0, 0.0),
            ("matrix", &[a, b, c, d, e, f]) => Affine::new(a, b, c, d, e, f),
            _ => return None,
        };
        all = all * next;
        rest = after.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
    }
    all.0.iter().all(|v| v.is_finite()).then_some(all)
}

/// Leads from `view_box` to an area of this size at the origin, as `preserveAspectRatio` says.
pub(super) fn fit(view_box: Rect, width: f32, height: f32, aspect: Option<&str>) -> Affine {
    let aspect = aspect.unwrap_or("").trim();
    let (x, y) = (width / view_box.width, height / view_box.height);
    let to = |x: f32, y: f32, left: f32, top: f32| {
        Affine::translate(left, top)
            * Affine::scale(x, y)
            * Affine::translate(-view_box.x, -view_box.y)
    };
    if aspect.starts_with("none") {
        return to(x, y, 0.0, 0.0);
    }
    let k = if aspect.ends_with("slice") {
        x.max(y)
    } else {
        x.min(y)
    };
    let share = |min: &str, max: &str| {
        if aspect.contains(min) {
            0.0
        } else if aspect.contains(max) {
            1.0
        } else {
            0.5
        }
    };
    let left = (width - view_box.width * k) * share("xMin", "xMax");
    let top = (height - view_box.height * k) * share("YMin", "YMax");
    to(k, k, left, top)
}

pub(super) fn parse_view_box(value: &str) -> Option<Rect> {
    let nums = parse_number_list(value);
    if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
        Some(Rect::new(nums[0], nums[1], nums[2], nums[3]))
    } else {
        None
    }
}

pub(super) fn parse_number_list(value: &str) -> Vec<f32> {
    value
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|s| !s.is_empty())
        .filter_map(parse_number)
        .collect()
}

pub(super) fn parse_number(value: &str) -> Option<f32> {
    let s = value.trim();
    let s = s.strip_suffix("px").unwrap_or(s).trim();
    let v = s.parse::<f32>().ok()?;
    v.is_finite().then_some(v)
}

pub(super) fn parse_opacity(value: &str) -> Option<f32> {
    let s = value.trim();
    let v = match s.strip_suffix('%') {
        Some(percent) => parse_number(percent)? / 100.0,
        None => parse_number(s)?,
    };
    Some(v.clamp(0.0, 1.0))
}

pub(super) fn parse_paint(value: &str) -> Option<SvgPaint> {
    let s = value.trim();
    if s.eq_ignore_ascii_case("none") {
        return Some(SvgPaint::None);
    }
    if s.eq_ignore_ascii_case("currentColor") {
        return Some(SvgPaint::CurrentColor);
    }
    if let Some(color) = Color::parse(s) {
        return Some(SvgPaint::Color(color));
    }
    let named = match s.to_ascii_lowercase().as_str() {
        "black" => Color::BLACK,
        "white" => Color::WHITE,
        "transparent" => Color::TRANSPARENT,
        "red" => Color::rgb8(255, 0, 0),
        "green" => Color::rgb8(0, 128, 0),
        "blue" => Color::rgb8(0, 0, 255),
        "yellow" => Color::rgb8(255, 255, 0),
        "cyan" => Color::rgb8(0, 255, 255),
        "magenta" => Color::rgb8(255, 0, 255),
        "orange" => Color::rgb8(255, 165, 0),
        "purple" => Color::rgb8(128, 0, 128),
        "gray" | "grey" => Color::rgb8(128, 128, 128),
        _ => return None,
    };
    Some(SvgPaint::Color(named))
}
