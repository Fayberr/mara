//! Simple SVG icon parser and vector icon element.
//!
//! Supports `path`, `circle`, `ellipse`, `rect`, `line`, `polyline`, `polygon`, `svg`, `g`,
//! `use`, `symbol`, `marker`, `pattern` as a fill, `transform`, `viewBox`, `fill`, `fill-rule`, `stroke`, `stroke-width`, `stroke-linecap`,
//! `stroke-linejoin`, `opacity`, `fill-opacity`, `stroke-opacity`,
//! `shape-rendering="crispEdges"` and `currentColor` with no external dependencies. Styles
//! written as `style` or CSS classes are not read, and neither are gradients, text, clips and
//! masks. A line that a `transform` stretches in one direction keeps an even width.

mod cut;
mod parse;
mod repeat;
mod style;
mod xml;

use mara_scene::{
    Clip, FillRule, Layer, LineCap, LineJoin, Op, Path, PathOp, PathPaint, Scene, Stroke,
};
use mara_types::{Affine, Color, Rect, SharedStr, Size};
use mara_ui::{Element, Interactive, IntoElement, Leaf, LeafCx, StyleParts, Styled, leaf};
use std::fmt;
use std::sync::Arc;

use parse::parse_svg;

/// Error returned by [`SvgIcon::parse`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvgIconError {
    pub message: String,
}

impl fmt::Display for SvgIconError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SvgIconError {}

/// Paint value for an SVG shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SvgPaint {
    None,
    CurrentColor,
    Color(Color),
}

impl SvgPaint {
    fn resolve(self, current: Color) -> Option<Color> {
        match self {
            Self::None => None,
            Self::CurrentColor => Some(current),
            Self::Color(c) => Some(c),
        }
    }
}

/// One vector shape parsed from an SVG icon.
#[derive(Clone, Debug)]
pub struct SvgShape {
    pub path: Arc<Path>,
    pub fill: SvgPaint,
    pub fill_rule: FillRule,
    pub stroke: SvgPaint,
    pub stroke_props: Stroke,
    /// `fill-opacity`, kept apart so that `currentColor` and overrides honor it.
    pub fill_opacity: f32,
    pub stroke_opacity: f32,
}

/// An outline that cuts shapes, as the edge of a `symbol` does.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgClip {
    pub path: Arc<Path>,
    pub rule: FillRule,
}

/// Shapes that are composited together before `opacity` applies to the result,
/// as for `<g opacity>` or a shape's own `opacity`, or that are cut together.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgGroup {
    /// Indexes into [`SvgIcon::shapes`].
    pub shapes: std::ops::Range<usize>,
    pub opacity: f32,
    pub clip: Option<SvgClip>,
}

/// A parsed simple SVG icon.
#[derive(Clone, Debug)]
pub struct SvgIcon {
    pub view_box: Rect,
    pub shapes: Vec<SvgShape>,
    /// Translucent and cut groups, outer ones before the groups inside them.
    pub groups: Vec<SvgGroup>,
}

impl SvgIcon {
    /// Creates a single-shape icon from SVG path `d` data, filled with `currentColor`.
    pub fn from_path_data(data: &str) -> Result<Self, SvgIconError> {
        let path = Path::from_svg(data).map_err(|e| SvgIconError {
            message: format!("invalid SVG path data: {e}"),
        })?;
        let view_box = path.bounds().unwrap_or(Rect::new(0.0, 0.0, 24.0, 24.0));
        Ok(Self {
            view_box,
            shapes: vec![SvgShape {
                path: Arc::new(path),
                fill: SvgPaint::CurrentColor,
                fill_rule: FillRule::NonZero,
                stroke: SvgPaint::None,
                stroke_props: default_stroke(),
                fill_opacity: 1.0,
                stroke_opacity: 1.0,
            }],
            groups: Vec::new(),
        })
    }

    /// Parses a simple SVG icon XML document.
    pub fn parse(svg: &str) -> Result<Self, SvgIconError> {
        parse_svg(svg)
    }
}

pub(super) fn default_stroke() -> Stroke {
    let mut s = Stroke::new(1.0);
    s.cap = LineCap::Butt;
    s.join = LineJoin::Miter;
    s
}

/// A scalable vector icon element built with [`icon`] or [`svg_icon`].
pub struct Icon {
    element: Element,
    data: Option<SvgIcon>,
    explicit_view_box: Option<Rect>,
    fill_override: Option<SvgPaint>,
    stroke_override: Option<(SvgPaint, Stroke)>,
    diagnostic: Option<SharedStr>,
}

impl std::fmt::Debug for Icon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Icon")
            .field("has_icon", &self.data.is_some())
            .field("diagnostic", &self.diagnostic)
            .finish()
    }
}

impl Icon {
    fn new(result: Result<SvgIcon, SvgIconError>) -> Self {
        let (data, diagnostic) = match result {
            Ok(icon) => (Some(icon), None),
            Err(err) => (None, Some(SharedStr::from(err.to_string()))),
        };
        let element = mara_ui::column().size(16.0);
        Self {
            element,
            data,
            explicit_view_box: None,
            fill_override: None,
            stroke_override: None,
            diagnostic,
        }
    }

    /// Overrides the icon's coordinate space (`viewBox`).
    pub fn view_box(mut self, x: f32, y: f32, width: f32, height: f32) -> Self {
        self.explicit_view_box = Some(Rect::new(x, y, width, height));
        self
    }

    /// Overrides fill color for single-path or whole icons.
    pub fn fill(mut self, color: Color) -> Self {
        self.fill_override = Some(SvgPaint::Color(color));
        self
    }

    /// Removes fill (useful for stroke-only path data icons).
    pub fn no_fill(mut self) -> Self {
        self.fill_override = Some(SvgPaint::None);
        self
    }

    /// Overrides stroke width and color (with round caps and joins by default).
    pub fn stroke(mut self, width: f32, color: Color) -> Self {
        let mut stroke = Stroke::new(width);
        stroke.cap = LineCap::Round;
        stroke.join = LineJoin::Round;
        self.stroke_override = Some((SvgPaint::Color(color), stroke));
        if self.fill_override.is_none() {
            self.fill_override = Some(SvgPaint::None);
        }
        self
    }

    /// Strokes using the inherited text color (`currentColor`).
    pub fn stroke_current(mut self, width: f32) -> Self {
        let mut stroke = Stroke::new(width);
        stroke.cap = LineCap::Round;
        stroke.join = LineJoin::Round;
        self.stroke_override = Some((SvgPaint::CurrentColor, stroke));
        if self.fill_override.is_none() {
            self.fill_override = Some(SvgPaint::None);
        }
        self
    }
}

/// Builds a vector icon from SVG path `d` data, filled with `currentColor`.
pub fn icon(svg_path_data: &str) -> Icon {
    Icon::new(SvgIcon::from_path_data(svg_path_data))
}

/// Parses a simple SVG icon XML file string into a vector icon element.
pub fn svg_icon(svg_xml: &str) -> Icon {
    Icon::new(SvgIcon::parse(svg_xml))
}

impl Styled for Icon {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.element.style_parts()
    }
}

impl Interactive for Icon {
    fn element_mut(&mut self) -> &mut Element {
        &mut self.element
    }
}

impl IntoElement for Icon {
    fn into_element(self) -> Element {
        let view = IconLeaf {
            icon: self.data.map(|mut icon| {
                if let Some(vb) = self.explicit_view_box {
                    icon.view_box = vb;
                }
                if self.fill_override.is_some() || self.stroke_override.is_some() {
                    for shape in &mut icon.shapes {
                        if let Some(fill) = self.fill_override {
                            shape.fill = fill;
                        }
                        if let Some((paint, ref stroke)) = self.stroke_override {
                            shape.stroke = paint;
                            shape.stroke_props = stroke.clone();
                        }
                    }
                }
                icon
            }),
        };
        let leaf_el = leaf(view, || ())
            .grow(1.0)
            .full()
            .min_width(0.0)
            .min_height(0.0);
        let mut outer = self.element.child(leaf_el);
        if let Some(msg) = self.diagnostic {
            outer = outer.aria_label(msg);
        }
        outer
    }
}

struct IconLeaf {
    icon: Option<SvgIcon>,
}

impl Leaf for IconLeaf {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        match &self.icon {
            Some(icon) if icon.view_box.width > 0.0 && icon.view_box.height > 0.0 => {
                Size::new(icon.view_box.width, icon.view_box.height)
            }
            _ => Size::new(16.0, 16.0),
        }
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
        let Some(icon) = &self.icon else {
            return;
        };
        let vb = icon.view_box;
        if rect.is_empty() || vb.width.max(vb.height) <= 0.0 {
            return;
        }
        let k = if vb.width <= 0.0 {
            rect.height / vb.height
        } else if vb.height <= 0.0 {
            rect.width / vb.width
        } else {
            (rect.width / vb.width).min(rect.height / vb.height)
        };
        let tx = rect.x + (rect.width - vb.width * k) * 0.5 - vb.x * k;
        let ty = rect.y + (rect.height - vb.height * k) * 0.5 - vb.y * k;
        let transform = Affine::new(k, 0.0, 0.0, k, tx, ty);
        let current = cx.style.color;

        let ops_of = |shape: &SvgShape| {
            let visible = |paint: SvgPaint, opacity: f32| {
                let color = paint.resolve(current)?;
                let color = Color {
                    a: color.a * opacity,
                    ..color
                };
                (color.a > 0.0).then_some(color)
            };
            [
                visible(shape.fill, shape.fill_opacity),
                visible(shape.stroke, shape.stroke_opacity)
                    .filter(|_| shape.stroke_props.width > 0.0),
            ]
        };
        // Groups still open: where they end, whether they pushed a layer and
        // the opacity that applied outside them.
        let mut open: Vec<(usize, bool, f32)> = Vec::new();
        let mut groups = icon.groups.iter().peekable();
        let mut opacity = 1.0;
        for (i, shape) in icon.shapes.iter().enumerate() {
            while let Some(group) = groups.next_if(|group| group.shapes.start <= i) {
                let inside = &icon.shapes[i..group.shapes.end.min(icon.shapes.len())];
                let painted = inside.iter().flat_map(&ops_of).flatten().take(2).count();
                // A single paint looks the same with the opacity in its color
                // and needs no surface of its own.
                let layered = painted > 1 || group.clip.is_some();
                open.push((group.shapes.end, layered, opacity));
                if layered {
                    let mut bounds = painted_bounds(inside, transform);
                    let clip = group
                        .clip
                        .as_ref()
                        .map(|clip| (parse::moved(&clip.path, transform), clip.rule));
                    if let Some(edge) = clip.as_ref().and_then(|(path, _)| path.bounds()) {
                        bounds = bounds.intersect(edge.outset(1.0)).unwrap_or(Rect::ZERO);
                    }
                    let mut layer = Layer::new(bounds);
                    layer.clip = clip.map(|(path, rule)| Clip::Path(Arc::new(path), rule));
                    layer.opacity = group.opacity * opacity;
                    out.push(Op::PushLayer(layer));
                    opacity = 1.0;
                } else {
                    opacity *= group.opacity;
                }
            }
            let [fill, stroke] = ops_of(shape);
            let fill = fill.map(|color| (PathPaint::Fill(shape.fill_rule), color));
            let stroke = stroke.map(|color| (PathPaint::Stroke(shape.stroke_props.clone()), color));
            for (paint, mut color) in fill.into_iter().chain(stroke) {
                color.a *= opacity;
                let mut op = PathOp::new(shape.path.clone(), paint, color);
                op.transform = transform;
                out.push(Op::Path(op));
            }
            while let Some(&(end, layered, outside)) = open.last()
                && end <= i + 1
            {
                open.pop();
                if layered {
                    out.push(Op::PopLayer);
                }
                opacity = outside;
            }
        }
    }
}

/// How far the line of `shape` can reach from its path.
fn reach(shape: &SvgShape) -> f32 {
    if shape.stroke == SvgPaint::None {
        return 0.0;
    }
    // A miter reaches `miter_limit` half widths, a square cap less than two.
    shape.stroke_props.width * shape.stroke_props.miter_limit.max(2.0) * 0.5
}

/// Where `shapes` can paint: their paths, widened by what a stroke can reach.
fn painted_bounds(shapes: &[SvgShape], transform: Affine) -> Rect {
    let mut bounds: Option<Rect> = None;
    for shape in shapes {
        let Some(path) = shape.path.bounds() else {
            continue;
        };
        let reach = reach(shape);
        let path = Rect::new(
            path.x - reach,
            path.y - reach,
            path.width + reach * 2.0,
            path.height + reach * 2.0,
        );
        bounds = Some(bounds.map_or(path, |all| all.union(path)));
    }
    let device = transform.transform_rect(bounds.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0)));
    Rect::new(
        device.x - 1.0,
        device.y - 1.0,
        device.width + 2.0,
        device.height + 2.0,
    )
}
