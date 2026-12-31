//! Reads the part of SVG that icons and simple drawings use.

use super::style::{
    Fill, Style, fit, parse_length, parse_number, parse_number_list, parse_opacity,
    parse_transform, parse_view_box,
};
use super::xml::{Document, Node, read};
use super::{SvgClip, SvgGroup, SvgIcon, SvgIconError, SvgPaint, SvgShape, reach};
use mara_scene::{FillRule, Path, PathVerb};
use mara_types::{Affine, Point, Rect, Size};
use std::collections::HashMap;
use std::sync::Arc;

/// How deep `use`, markers and patterns can lie in each other.
const MAX_DEPTH: usize = 16;
/// How many elements they can draw again, so that a small file cannot take all memory.
const MAX_REPEATED: usize = 100_000;

pub(super) fn parse_svg(input: &str) -> Result<SvgIcon, SvgIconError> {
    let document = read(input)?;
    let root = document.nodes.iter().position(|node| node.name == "svg");
    let size = |name| {
        let node = document.node(root?)?;
        node.attr(name).and_then(parse_number)
    };
    let view_box = root
        .and_then(|at| document.node(at)?.attr("viewBox"))
        .and_then(parse_view_box)
        .or_else(|| match (size("width"), size("height")) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some(Rect::new(0.0, 0.0, w, h)),
            _ => None,
        });
    let viewport = view_box.map_or(Size::new(24.0, 24.0), |r| Size::new(r.width, r.height));

    let mut reader = Reader {
        document: &document,
        root,
        shapes: Vec::new(),
        groups: Vec::new(),
        depth: 0,
        repeated: 0,
        outside: HashMap::new(),
    };
    let level = Level {
        end: document.nodes.len(),
        style: Style::default(),
        to: Affine::IDENTITY,
        viewport,
        group: None,
    };
    reader.walk(0, level)?;
    let (shapes, mut groups) = (reader.shapes, reader.groups);
    groups.retain(|group| !group.shapes.is_empty());

    if root.is_none() && shapes.is_empty() {
        return Err(SvgIconError {
            message: "no <svg> element or supported icon shapes found".into(),
        });
    }
    let drawn = || {
        let bounds = shapes.iter().filter_map(|shape| shape.path.bounds());
        bounds.reduce(Rect::union)
    };
    Ok(SvgIcon {
        view_box: view_box
            .or_else(drawn)
            .unwrap_or(Rect::new(0.0, 0.0, 24.0, 24.0)),
        shapes,
        groups,
    })
}

/// An element whose inside is being read.
#[derive(Clone)]
pub(super) struct Level {
    /// The place in the list where it ends.
    pub end: usize,
    pub style: Style,
    /// From its coordinates to those of the icon.
    pub to: Affine,
    /// What percentages are of.
    pub viewport: Size,
    /// The group it started, if it is see-through or cut.
    pub group: Option<usize>,
}

pub(super) struct Reader<'a> {
    pub document: &'a Document,
    root: Option<usize>,
    pub shapes: Vec<SvgShape>,
    pub groups: Vec<SvgGroup>,
    pub depth: usize,
    /// Elements drawn from `use`, markers and patterns.
    repeated: usize,
    /// What markers and patterns get from the elements around them.
    outside: HashMap<usize, Style>,
}

impl Reader<'_> {
    /// Counts what is drawn again. False once it is too much.
    pub fn repeat(&mut self, count: usize) -> bool {
        self.repeated = self.repeated.saturating_add(count);
        self.repeated <= MAX_REPEATED
    }

    pub fn open_group(&mut self, opacity: f32, clip: Option<SvgClip>) -> Option<usize> {
        if opacity >= 1.0 && clip.is_none() {
            return None;
        }
        self.groups.push(SvgGroup {
            shapes: self.shapes.len()..usize::MAX,
            opacity,
            clip,
        });
        Some(self.groups.len() - 1)
    }

    pub fn close_group(&mut self, group: Option<usize>) {
        let end = self.shapes.len();
        if let Some(group) = group.and_then(|at| self.groups.get_mut(at)) {
            group.shapes.end = end;
        }
    }

    /// Reads the elements from `at` to the end of `level`. The depth of plain elements has no
    /// limit, so they are kept in a list and not on the stack of the thread.
    pub fn walk(&mut self, mut at: usize, level: Level) -> Result<(), SvgIconError> {
        let end = level.end;
        let mut open = vec![level];
        while at < end {
            while open.len() > 1 && open.last().is_some_and(|level| at >= level.end) {
                let group = open.pop().and_then(|level| level.group);
                self.close_group(group);
            }
            let (Some(node), Some(around)) = (self.document.node(at), open.last()) else {
                break;
            };
            if self.depth > 0 && !self.repeat(1) {
                break;
            }
            let hidden = matches!(
                node.name.as_str(),
                "defs"
                    | "symbol"
                    | "marker"
                    | "pattern"
                    | "clipPath"
                    | "mask"
                    | "filter"
                    | "linearGradient"
                    | "radialGradient"
            ) || node.attr("display").is_some_and(|d| d.trim() == "none");
            if hidden {
                at = node.end;
                continue;
            }
            let container = matches!(node.name.as_str(), "svg" | "g" | "a" | "switch");
            let shape = shape_path(node, around.viewport)?;
            if !container && shape.is_none() && node.name != "use" {
                at += 1;
                continue;
            }

            let mut level = Level {
                end: node.end,
                ..around.clone()
            };
            level.style.apply(node, self.document);
            if let Some(own) = node.attr("transform").and_then(parse_transform) {
                level.to = level.to * own;
            }
            if node.attr("d").is_some_and(|d| d.contains(['a', 'A'])) {
                // An arc is several curves here, whose joints are no corners of the line.
                level.style.markers[1] = None;
            }
            // `opacity` is not inherited: it applies once, to the element as a whole.
            level.group = self.open_group(opacity(node), None);
            let group = level.group;
            if let Some((path, lined)) = shape {
                self.draw(path, lined, &level)?;
                self.close_group(group);
                at += 1;
            } else if node.name == "use" {
                self.draw_use(node, level)?;
                self.close_group(group);
                at = node.end;
            } else if node.name == "svg" && self.root != Some(at) && self.depth < MAX_DEPTH {
                let place = (level.to, node);
                self.viewport(at, place, &level)?;
                self.close_group(group);
                at = node.end;
            } else {
                open.push(level);
                at += 1;
            }
        }
        while let Some(level) = open.pop().filter(|_| !open.is_empty()) {
            self.close_group(level.group);
        }
        Ok(())
    }

    fn draw_use(&mut self, node: &Node, mut level: Level) -> Result<(), SvgIconError> {
        let link = node.attr("href").or_else(|| node.attr("xlink:href"));
        let Some(at) = link.and_then(|link| self.document.target(link)) else {
            return Ok(());
        };
        let Some(target) = self.document.node(at).filter(|_| self.depth < MAX_DEPTH) else {
            return Ok(());
        };
        let x = length(node, "x", level.viewport.width).unwrap_or(0.0);
        let y = length(node, "y", level.viewport.height).unwrap_or(0.0);
        level.to = level.to * Affine::translate(x, y);
        if matches!(target.name.as_str(), "symbol" | "svg") {
            let to = level.to;
            level.style.apply(target, self.document);
            let group = self.open_group(opacity(target), None);
            self.viewport(at, (to, node), &level)?;
            self.close_group(group);
            return Ok(());
        }
        self.depth += 1;
        level.end = target.end;
        let read = self.walk(at, level);
        self.depth -= 1;
        read
    }

    /// Draws what is inside the `svg` or `symbol` at `at` in an area of its own. `sized` is the
    /// element whose width and height come first.
    fn viewport(
        &mut self,
        at: usize,
        (to, sized): (Affine, &Node),
        level: &Level,
    ) -> Result<(), SvgIconError> {
        let Some(node) = self.document.node(at) else {
            return Ok(());
        };
        let whole = level.viewport;
        let side = |name, whole| {
            let own = length(sized, name, whole).or_else(|| length(node, name, whole));
            own.unwrap_or(whole)
        };
        let (width, height) = (side("width", whole.width), side("height", whole.height));
        let mut to = to;
        if node.name == "svg" {
            let x = length(node, "x", whole.width).unwrap_or(0.0);
            let y = length(node, "y", whole.height).unwrap_or(0.0);
            to = to * Affine::translate(x, y);
        }
        self.area(at, to, Rect::new(0.0, 0.0, width, height), &level.style)
    }

    /// Draws what is inside the element at `at`, whose `viewBox` fills `area`, and cuts it there.
    pub fn area(
        &mut self,
        at: usize,
        to: Affine,
        area: Rect,
        style: &Style,
    ) -> Result<(), SvgIconError> {
        let Some(node) = self.document.node(at).filter(|_| !area.is_empty()) else {
            return Ok(());
        };
        let view_box = node.attr("viewBox").and_then(parse_view_box);
        let place = to * Affine::translate(area.x, area.y);
        let (inner, viewport) = match view_box {
            Some(b) => {
                let aspect = node.attr("preserveAspectRatio");
                let fitted = fit(b, area.width, area.height, aspect);
                (place * fitted, Size::new(b.width, b.height))
            }
            None => (place, Size::new(area.width, area.height)),
        };
        let shown = node.attr("overflow").map(str::trim);
        let cut = !matches!(shown, Some("visible" | "auto"));
        let clip = cut.then(|| SvgClip {
            path: Arc::new(moved(&Path::rect(area), to)),
            rule: FillRule::NonZero,
        });
        let group = self.open_group(1.0, clip);
        let first = self.shapes.len();
        self.depth += 1;
        let read = self.walk(
            at + 1,
            Level {
                end: node.end,
                style: style.clone(),
                to: inner,
                viewport,
                group: None,
            },
        );
        self.depth -= 1;
        self.close_group(group);
        if let Some(group) = group.and_then(|at| self.groups.get_mut(at))
            && inside(self.shapes.get(first..).unwrap_or(&[]), to, area)
        {
            // Nothing to cut, which saves a layer.
            group.clip = None;
        }
        read
    }

    /// What the marker or pattern at `at` gets from the elements around it, and its own.
    pub fn style_at(&mut self, at: usize, context: Option<(SvgPaint, SvgPaint)>) -> Style {
        let document = self.document;
        let outside = self.outside.entry(at).or_insert_with(|| {
            let parent = |at: &usize| document.node(*at).and_then(|node| node.parent);
            let chain: Vec<_> = std::iter::successors(parent(&at), parent).collect();
            let mut style = Style::default();
            for node in chain.iter().rev().filter_map(|&at| document.node(at)) {
                style.apply(node, document);
            }
            style
        });
        let mut style = outside.clone();
        style.context = context;
        if let Some(node) = document.node(at) {
            style.apply(node, document);
        }
        style
    }

    fn draw(&mut self, mut path: Path, lined: bool, level: &Level) -> Result<(), SvgIconError> {
        let Level { style, to, .. } = level;
        path.set_hard_edges(style.hard);
        let fill = match style.fill {
            Fill::Paint(paint) => paint,
            Fill::Pattern(at) => {
                self.fill_pattern(at, &path, level)?;
                SvgPaint::None
            }
        };
        let mut stroke_props = style.stroke_props.clone();
        let [a, b, c, d, _, _] = to.0;
        stroke_props.width *= (a * d - b * c).abs().sqrt();
        self.shapes.push(SvgShape {
            path: Arc::new(moved(&path, *to)),
            fill,
            fill_rule: style.fill_rule,
            stroke: style.stroke,
            stroke_props,
            fill_opacity: style.fill_opacity,
            stroke_opacity: style.stroke_opacity,
        });
        if lined && style.markers != [None; 3] {
            self.draw_markers(&path, fill, level)?;
        }
        Ok(())
    }
}

/// The outline of a shape element, and whether markers can be on it.
fn shape_path(node: &Node, viewport: Size) -> Result<Option<(Path, bool)>, SvgIconError> {
    let across = |name| length(node, name, viewport.width);
    let down = |name| length(node, name, viewport.height);
    let x = |name| across(name).unwrap_or(0.0);
    let y = |name| down(name).unwrap_or(0.0);
    let path = match node.name.as_str() {
        "path" => {
            let Some(data) = node.attr("d") else {
                return Ok(None);
            };
            let path = Path::from_svg(data).map_err(|e| SvgIconError {
                message: format!("invalid <path> d attribute: {e}"),
            })?;
            return Ok(Some((path, true)));
        }
        "circle" => {
            let r = x("r");
            (r > 0.0).then(|| Path::circle(Point::new(x("cx"), y("cy")), r))
        }
        "ellipse" => {
            let (rx, ry) = (across("rx").or(down("ry")), down("ry").or(across("rx")));
            let (rx, ry) = (rx.unwrap_or(0.0), ry.unwrap_or(0.0));
            let to = Affine::translate(x("cx"), y("cy")) * Affine::scale(rx, ry);
            (rx > 0.0 && ry > 0.0).then(|| moved(&Path::circle(Point::ZERO, 1.0), to))
        }
        "rect" => {
            let rect = Rect::new(x("x"), y("y"), x("width"), y("height"));
            let radius = across("rx").unwrap_or(0.0).max(down("ry").unwrap_or(0.0));
            (rect.width > 0.0 && rect.height > 0.0).then(|| rounded_rect_path(rect, radius))
        }
        "line" => {
            let mut path = Path::new();
            path.move_to(Point::new(x("x1"), y("y1")))
                .line_to(Point::new(x("x2"), y("y2")));
            return Ok(Some((path, true)));
        }
        "polyline" | "polygon" => {
            let numbers = parse_number_list(node.attr("points").unwrap_or(""));
            let mut pairs = numbers.as_chunks::<2>().0.iter();
            let Some(&[x, y]) = pairs.next() else {
                return Ok(None);
            };
            let mut path = Path::new();
            path.move_to(Point::new(x, y));
            for &[x, y] in pairs {
                path.line_to(Point::new(x, y));
            }
            if node.name == "polygon" {
                path.close();
            }
            return Ok(Some((path, true)));
        }
        _ => None,
    };
    Ok(path.map(|path| (path, false)))
}

fn rounded_rect_path(rect: Rect, radius: f32) -> Path {
    let r = radius.clamp(0.0, (rect.width * 0.5).min(rect.height * 0.5));
    if r <= 0.0 {
        return Path::rect(rect);
    }
    mara_scene::Shape::rounded(rect, r).to_path()
}

fn length(node: &Node, name: &str, whole: f32) -> Option<f32> {
    node.attr(name).and_then(|value| parse_length(value, whole))
}

fn opacity(node: &Node) -> f32 {
    node.attr("opacity").and_then(parse_opacity).unwrap_or(1.0)
}

/// Adds the outline that `to` makes of `path` to `out`.
pub(super) fn append(out: &mut Path, path: &Path, to: Affine) {
    let t = |p| to.transform_point(p);
    for verb in path.verbs() {
        match *verb {
            PathVerb::MoveTo(p) => out.move_to(t(p)),
            PathVerb::LineTo(p) => out.line_to(t(p)),
            PathVerb::QuadTo(c, p) => out.quad_to(t(c), t(p)),
            PathVerb::CubicTo(a, b, p) => out.cubic_to(t(a), t(b), t(p)),
            PathVerb::Close => out.close(),
        };
    }
}

pub(super) fn moved(path: &Path, to: Affine) -> Path {
    if to == Affine::IDENTITY {
        return path.clone();
    }
    let mut out = Path::new();
    append(&mut out, path, to);
    out.set_hard_edges(path.hard_edges());
    out
}

/// Whether `shapes` draw nothing outside of `area`, which `to` puts in the icon.
pub(super) fn inside(shapes: &[SvgShape], to: Affine, area: Rect) -> bool {
    let Some(back) = to.inverse() else {
        return false;
    };
    let [a, b, c, d, _, _] = back.0;
    let scale = (a * d - b * c).abs().sqrt();
    let allowed = area.outset(1e-3 * area.width.max(area.height));
    shapes.iter().all(|shape| {
        moved(&shape.path, back).bounds().is_none_or(|path| {
            let r = path.outset(reach(shape) * scale);
            r.x >= allowed.x
                && r.y >= allowed.y
                && r.right() <= allowed.right()
                && r.bottom() <= allowed.bottom()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::{LineCap, LineJoin};
    use mara_types::Color;

    #[test]
    fn parses_all_simple_svg_shapes_and_inherits_styles() {
        let xml = r##"
            <!-- comment -->
            <?xml version="1.0"?>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                 stroke-linecap="round" stroke-linejoin="round">
                <g stroke="#ff0000">
                    <path d="M2 2 L10 10" />
                    <circle cx="12" cy="12" r="5" fill="currentColor" />
                    <rect x="1" y="2" width="10" height="8" rx="2" />
                    <line x1="0" y1="0" x2="24" y2="24" />
                    <polyline points="1,1 5,9 9,1" />
                    <polygon points="12,2 22,22 2,22" fill="blue" fill-rule="evenodd" />
                </g>
            </svg>
        "##;
        let parsed = SvgIcon::parse(xml).unwrap();
        assert_eq!(parsed.view_box, Rect::new(0.0, 0.0, 24.0, 24.0));
        assert_eq!(parsed.shapes.len(), 6);
        assert_eq!(parsed.shapes[0].fill, SvgPaint::None);
        assert_eq!(
            parsed.shapes[0].stroke,
            SvgPaint::Color(Color::rgb8(255, 0, 0))
        );
        assert_eq!(parsed.shapes[0].stroke_props.width, 2.0);
        assert_eq!(parsed.shapes[0].stroke_props.cap, LineCap::Round);
        assert_eq!(parsed.shapes[0].stroke_props.join, LineJoin::Round);
        assert_eq!(parsed.shapes[1].fill, SvgPaint::CurrentColor);
        assert_eq!(
            parsed.shapes[5].fill,
            SvgPaint::Color(Color::rgb8(0, 0, 255))
        );
        assert_eq!(parsed.shapes[5].fill_rule, FillRule::EvenOdd);
    }

    #[test]
    fn keeps_opacities_and_groups_translucent_shapes() {
        let xml = r##"<svg viewBox="0 0 8 8" fill-opacity="50%">
            <g opacity="0.5">
                <path d="M0 0h4v4z" stroke="#000" stroke-opacity=".25"/>
                <g><rect width="2" height="2" opacity="0.4"/></g>
            </g>
            <g opacity="0.1"></g>
            <circle cx="4" cy="4" r="2"/>
        </svg>"##;
        let icon = SvgIcon::parse(xml).unwrap();
        assert_eq!(icon.shapes[0].fill_opacity, 0.5);
        assert_eq!(icon.shapes[0].stroke_opacity, 0.25);
        assert_eq!(icon.shapes[2].stroke_opacity, 1.0);
        let group = |shapes, opacity| SvgGroup {
            shapes,
            opacity,
            clip: None,
        };
        assert_eq!(icon.groups, [group(0..2, 0.5), group(1..2, 0.4)]);
    }

    #[test]
    fn a_symbol_fits_its_box_and_is_cut_only_where_it_reaches_out() {
        let xml = r##"<svg viewBox="0 0 100 50">
            <defs><path id="tick" d="M0 0h2"/></defs>
            <symbol id="s" viewBox="0 0 10 10"><rect x="1" y="1" width="8" height="8"/></symbol>
            <symbol id="wide" viewBox="0 0 10 10"><rect width="20" height="5"/></symbol>
            <use href="#s" x="10" y="5" width="40" height="20" fill="#f00"/>
            <use xlink:href="#wide" x="60" width="20" height="20"/>
            <use href="#tick" transform="translate(3 4) scale(2)"/>
            <use href="#missing"/>
        </svg>"##;
        let icon = SvgIcon::parse(xml).unwrap();
        let bounds = |i: usize| icon.shapes[i].path.bounds().unwrap();
        assert_eq!(icon.shapes.len(), 3);
        // Ten by ten in forty by twenty: twice as large and in the middle.
        assert_eq!(bounds(0), Rect::new(22.0, 7.0, 16.0, 16.0));
        assert_eq!(icon.shapes[0].fill, SvgPaint::Color(Color::rgb8(255, 0, 0)));
        assert_eq!(bounds(2), Rect::new(3.0, 4.0, 4.0, 0.0));
        let cut: Vec<_> = icon.groups.iter().filter(|g| g.clip.is_some()).collect();
        assert_eq!(cut.len(), 1);
        assert_eq!(cut[0].shapes, 1..2);
    }

    #[test]
    fn a_pattern_becomes_one_shape_unless_its_tiles_cut() {
        let pattern = |inside: &str| {
            SvgIcon::parse(&format!(
                r##"<svg viewBox="0 0 40 20"><pattern id="p" width="5" height="5"
                    patternUnits="userSpaceOnUse">{inside}</pattern>
                    <rect width="100%" height="20" fill="url(#p) red"/></svg>"##
            ))
            .unwrap()
        };
        let dots = pattern(r#"<circle cx="2.5" cy="2.5" r="1"/>"#);
        let dots_outline = dots.shapes[0].path.verbs().len();
        assert_eq!(
            dots_outline,
            32 * Path::circle(Point::ZERO, 1.0).verbs().len()
        );
        // The dots, and the rectangle itself, which has no fill of its own.
        assert_eq!((dots.shapes.len(), dots.groups.len()), (2, 1));
        assert_eq!(
            dots.shapes[0].path.bounds(),
            Some(Rect::new(1.5, 1.5, 37.0, 17.0))
        );
        assert_eq!(dots.shapes[1].fill, SvgPaint::None);
        let cut = pattern(r#"<circle cx="0" cy="0" r="1"/>"#);
        // Its fill, its line and the rectangle, in no more layers than before.
        assert_eq!((cut.shapes.len(), cut.groups.len()), (3, 1));
        // Quarters of discs in all corners of the tiles, none outside of the rectangle.
        let bounds = cut.shapes[0].path.bounds().unwrap();
        assert_eq!(bounds, Rect::new(0.0, 0.0, 36.0, 16.0));
    }

    #[test]
    fn markers_stand_at_the_corners_and_turn_with_the_line() {
        let xml = r##"<svg viewBox="0 0 40 40">
            <marker id="m" markerWidth="4" markerHeight="4" refX="1" orient="auto-start-reverse"
                fill="context-stroke"><path d="M0 0h1v1z"/></marker>
            <path d="M10 10H20V30" stroke="#00f" stroke-width="2" fill="none"
                marker-start="url(#m)" marker-mid="url(#m)" marker-end="url(#m)"/></svg>"##;
        let icon = SvgIcon::parse(xml).unwrap();
        assert_eq!(icon.shapes.len(), 4);
        for shape in &icon.shapes[1..] {
            assert_eq!(shape.fill, SvgPaint::Color(Color::rgb8(0, 0, 255)));
        }
        let near = |i: usize, want: Rect| {
            let is = icon.shapes[i].path.bounds().unwrap();
            let off = [
                is.x - want.x,
                is.y - want.y,
                is.width - want.width,
                is.height - want.height,
            ];
            assert!(off.iter().all(|v: &f32| v.abs() < 1e-3), "{i}: {is:?}");
        };
        // Turned around at the start, half a corner in the middle, down at the end.
        near(1, Rect::new(10.0, 8.0, 2.0, 2.0));
        near(3, Rect::new(18.0, 28.0, 2.0, 2.0));
    }

    #[test]
    fn a_small_file_cannot_ask_for_endless_shapes() {
        let mut bomb = String::from("<svg><defs><g id='a0'><path d='M0 0h1'/></g>");
        for i in 1..30 {
            let one = format!("<use href='#a{}'/>", i - 1);
            bomb += &format!("<g id='a{i}'>{}</g>", one.repeat(10));
        }
        bomb += "</defs><use href='#a29'/><g id='self'><use href='#self'/></g>";
        bomb += "<pattern id='p' width='1e-6' height='1e-6'><rect width='1' height='1'/></pattern>";
        bomb += "<pattern id='q' width='.5' height='.5'><rect width='9' height='9' fill='url(#q)'/></pattern>";
        bomb += "<rect width='9' height='9' fill='url(#p)'/><rect width='9' height='9' fill='url(#q)'/></svg>";
        assert!(SvgIcon::parse(&bomb).unwrap().shapes.len() < 200_000);
    }

    #[test]
    fn rejects_invalid_svg_without_panicking() {
        assert!(SvgIcon::parse("not svg").is_err());
        assert!(SvgIcon::parse("<svg viewBox=\"0 0 24 24\"><path d=\"Z\"/></svg>").is_err());
        assert!(SvgIcon::parse("<svg><circle cx=\"1\"").is_err());
    }
}
