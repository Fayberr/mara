//! Reads the SVG subset that icons use.

use super::{SvgGroup, SvgIcon, SvgIconError, SvgPaint, SvgShape, default_stroke};
use mara_scene::{FillRule, LineCap, LineJoin, Path, Stroke};
use mara_types::{Color, Point, Rect};
use std::sync::Arc;

#[derive(Clone, Debug)]
struct InheritStyle {
    fill: SvgPaint,
    fill_rule: FillRule,
    stroke: SvgPaint,
    stroke_props: Stroke,
    fill_opacity: f32,
    stroke_opacity: f32,
}

impl Default for InheritStyle {
    fn default() -> Self {
        Self {
            fill: SvgPaint::CurrentColor,
            fill_rule: FillRule::NonZero,
            stroke: SvgPaint::None,
            stroke_props: default_stroke(),
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
        }
    }
}

impl InheritStyle {
    fn apply_attrs(&mut self, attrs: &[(String, String)]) {
        for (name, val) in attrs {
            match name.as_str() {
                "fill" => {
                    if let Some(paint) = parse_paint(val) {
                        self.fill = paint;
                    }
                }
                "fill-rule" => match val.trim() {
                    "evenodd" => self.fill_rule = FillRule::EvenOdd,
                    "nonzero" => self.fill_rule = FillRule::NonZero,
                    _ => {}
                },
                "stroke" => {
                    if let Some(paint) = parse_paint(val) {
                        self.stroke = paint;
                    }
                }
                "fill-opacity" => {
                    if let Some(a) = parse_opacity(val) {
                        self.fill_opacity = a;
                    }
                }
                "stroke-opacity" => {
                    if let Some(a) = parse_opacity(val) {
                        self.stroke_opacity = a;
                    }
                }
                "stroke-width" => {
                    if let Some(w) = parse_number(val)
                        && w >= 0.0
                    {
                        self.stroke_props.width = w;
                    }
                }
                "stroke-linecap" => match val.trim() {
                    "butt" => self.stroke_props.cap = LineCap::Butt,
                    "round" => self.stroke_props.cap = LineCap::Round,
                    "square" => self.stroke_props.cap = LineCap::Square,
                    _ => {}
                },
                "stroke-linejoin" => match val.trim() {
                    "miter" => self.stroke_props.join = LineJoin::Miter,
                    "round" => self.stroke_props.join = LineJoin::Round,
                    "bevel" => self.stroke_props.join = LineJoin::Bevel,
                    _ => {}
                },
                "stroke-miterlimit" => {
                    if let Some(m) = parse_number(val)
                        && m >= 1.0
                    {
                        self.stroke_props.miter_limit = m;
                    }
                }
                _ => {}
            }
        }
    }
}

pub(super) fn parse_svg(input: &str) -> Result<SvgIcon, SvgIconError> {
    let mut pos = 0usize;
    let bytes = input.as_bytes();
    let mut stack = vec![InheritStyle::default()];
    // For each open <svg> or <g>, the group it started if it is translucent.
    let mut translucent: Vec<Option<usize>> = Vec::new();
    let mut groups: Vec<SvgGroup> = Vec::new();
    let mut shapes = Vec::new();
    let mut view_box: Option<Rect> = None;
    let mut width_attr: Option<f32> = None;
    let mut height_attr: Option<f32> = None;
    let mut saw_svg = false;

    while let Some(rel) = input[pos..].find('<') {
        pos += rel;
        if input[pos..].starts_with("<!--") {
            let end = input[pos + 4..].find("-->").ok_or_else(|| SvgIconError {
                message: "unterminated XML comment".into(),
            })?;
            pos += 4 + end + 3;
            continue;
        }
        if input[pos..].starts_with("<?") {
            let end = input[pos + 2..].find("?>").ok_or_else(|| SvgIconError {
                message: "unterminated processing instruction".into(),
            })?;
            pos += 2 + end + 2;
            continue;
        }
        if input[pos..].starts_with("<!") {
            let end = input[pos + 2..].find('>').ok_or_else(|| SvgIconError {
                message: "unterminated declaration".into(),
            })?;
            pos += 2 + end + 1;
            continue;
        }
        pos += 1; // skip '<'
        if bytes.get(pos) == Some(&b'/') {
            pos += 1;
            let name = read_ident(input, &mut pos);
            skip_until(input, &mut pos, b'>');
            if (name == "g" || name == "svg") && stack.len() > 1 {
                stack.pop();
                if let Some(Some(group)) = translucent.pop() {
                    groups[group].shapes.end = shapes.len();
                }
            }
            continue;
        }

        let name = read_ident(input, &mut pos);
        if name.is_empty() {
            return Err(SvgIconError {
                message: "expected element name after '<'".into(),
            });
        }
        let (attrs, self_closing) = read_attrs(input, &mut pos)?;

        let mut style = stack.last().cloned().unwrap_or_default();
        style.apply_attrs(&attrs);

        // `opacity` is not inherited: it applies once, to the element as a whole.
        let opacity = find_attr(&attrs, "opacity")
            .and_then(parse_opacity)
            .unwrap_or(1.0);
        let first = shapes.len();
        let mut open_group = |groups: &mut Vec<SvgGroup>| {
            translucent.push((opacity < 1.0).then(|| {
                groups.push(SvgGroup {
                    shapes: first..usize::MAX,
                    opacity,
                });
                groups.len() - 1
            }));
        };

        match name.as_str() {
            "svg" => {
                saw_svg = true;
                if let Some(vb) = find_attr(&attrs, "viewBox") {
                    view_box = parse_view_box(vb);
                }
                if let Some(w) = find_attr(&attrs, "width").and_then(parse_number) {
                    width_attr = Some(w);
                }
                if let Some(h) = find_attr(&attrs, "height").and_then(parse_number) {
                    height_attr = Some(h);
                }
                if !self_closing {
                    stack.push(style);
                    open_group(&mut groups);
                }
            }
            "g" => {
                if !self_closing {
                    stack.push(style);
                    open_group(&mut groups);
                }
            }
            "path" => {
                if let Some(d) = find_attr(&attrs, "d") {
                    let path = Path::from_svg(d).map_err(|e| SvgIconError {
                        message: format!("invalid <path> d attribute: {e}"),
                    })?;
                    push_shape(&mut shapes, path, style);
                }
            }
            "circle" => {
                let cx = find_num(&attrs, "cx").unwrap_or(0.0);
                let cy = find_num(&attrs, "cy").unwrap_or(0.0);
                let r = find_num(&attrs, "r").unwrap_or(0.0);
                if r > 0.0 {
                    push_shape(&mut shapes, Path::circle(Point::new(cx, cy), r), style);
                }
            }
            "rect" => {
                let x = find_num(&attrs, "x").unwrap_or(0.0);
                let y = find_num(&attrs, "y").unwrap_or(0.0);
                let w = find_num(&attrs, "width").unwrap_or(0.0);
                let h = find_num(&attrs, "height").unwrap_or(0.0);
                let rx = find_num(&attrs, "rx");
                let ry = find_num(&attrs, "ry");
                if w > 0.0 && h > 0.0 {
                    let rect = Rect::new(x, y, w, h);
                    let path = match (rx, ry) {
                        (Some(rx), Some(ry)) => rounded_rect_path(rect, rx.max(ry)),
                        (Some(rx), None) => rounded_rect_path(rect, rx),
                        (None, Some(ry)) => rounded_rect_path(rect, ry),
                        (None, None) => Path::rect(rect),
                    };
                    push_shape(&mut shapes, path, style);
                }
            }
            "line" => {
                let x1 = find_num(&attrs, "x1").unwrap_or(0.0);
                let y1 = find_num(&attrs, "y1").unwrap_or(0.0);
                let x2 = find_num(&attrs, "x2").unwrap_or(0.0);
                let y2 = find_num(&attrs, "y2").unwrap_or(0.0);
                let mut path = Path::new();
                path.move_to(Point::new(x1, y1)).line_to(Point::new(x2, y2));
                push_shape(&mut shapes, path, style);
            }
            "polyline" | "polygon" => {
                if let Some(points) = find_attr(&attrs, "points") {
                    let nums = parse_number_list(points);
                    if nums.len() >= 2 {
                        let mut path = Path::new();
                        let mut pairs = nums.as_chunks::<2>().0.iter();
                        if let Some(&[x0, y0]) = pairs.next() {
                            path.move_to(Point::new(x0, y0));
                            for &[x, y] in pairs {
                                path.line_to(Point::new(x, y));
                            }
                            if name == "polygon" {
                                path.close();
                            }
                            push_shape(&mut shapes, path, style);
                        }
                    }
                }
            }
            _ => {}
        }
        if opacity < 1.0 && !matches!(name.as_str(), "svg" | "g") && shapes.len() > first {
            groups.push(SvgGroup {
                shapes: first..shapes.len(),
                opacity,
            });
        }
    }
    for group in &mut groups {
        group.shapes.end = group.shapes.end.min(shapes.len());
    }
    groups.retain(|group| !group.shapes.is_empty());

    if !saw_svg && shapes.is_empty() {
        return Err(SvgIconError {
            message: "no <svg> element or supported icon shapes found".into(),
        });
    }

    let resolved_vb = view_box
        .or_else(|| match (width_attr, height_attr) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some(Rect::new(0.0, 0.0, w, h)),
            _ => None,
        })
        .or_else(|| {
            let mut bounds: Option<Rect> = None;
            for shape in &shapes {
                if let Some(b) = shape.path.bounds() {
                    bounds = Some(bounds.map_or(b, |acc| acc.union(b)));
                }
            }
            bounds
        })
        .unwrap_or(Rect::new(0.0, 0.0, 24.0, 24.0));

    Ok(SvgIcon {
        view_box: resolved_vb,
        shapes,
        groups,
    })
}

fn push_shape(shapes: &mut Vec<SvgShape>, path: Path, style: InheritStyle) {
    shapes.push(SvgShape {
        path: Arc::new(path),
        fill: style.fill,
        fill_rule: style.fill_rule,
        stroke: style.stroke,
        stroke_props: style.stroke_props,
        fill_opacity: style.fill_opacity,
        stroke_opacity: style.stroke_opacity,
    });
}

fn rounded_rect_path(rect: Rect, radius: f32) -> Path {
    let r = radius.clamp(0.0, (rect.width * 0.5).min(rect.height * 0.5));
    if r <= 0.0 {
        return Path::rect(rect);
    }
    mara_scene::Shape::rounded(rect, r).to_path()
}

fn find_attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn find_num(attrs: &[(String, String)], name: &str) -> Option<f32> {
    find_attr(attrs, name).and_then(parse_number)
}

fn parse_view_box(value: &str) -> Option<Rect> {
    let nums = parse_number_list(value);
    if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
        Some(Rect::new(nums[0], nums[1], nums[2], nums[3]))
    } else {
        None
    }
}

fn parse_number_list(value: &str) -> Vec<f32> {
    value
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|s| !s.is_empty())
        .filter_map(parse_number)
        .collect()
}

fn parse_number(value: &str) -> Option<f32> {
    let s = value.trim();
    let s = s.strip_suffix("px").unwrap_or(s).trim();
    let v = s.parse::<f32>().ok()?;
    v.is_finite().then_some(v)
}

fn parse_opacity(value: &str) -> Option<f32> {
    let s = value.trim();
    let v = match s.strip_suffix('%') {
        Some(percent) => parse_number(percent)? / 100.0,
        None => parse_number(s)?,
    };
    Some(v.clamp(0.0, 1.0))
}

fn parse_paint(value: &str) -> Option<SvgPaint> {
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

fn skip_ws(input: &str, pos: &mut usize) {
    let bytes = input.as_bytes();
    while let Some(&b) = bytes.get(*pos) {
        if b.is_ascii_whitespace() {
            *pos += 1;
        } else {
            break;
        }
    }
}

fn skip_until(input: &str, pos: &mut usize, target: u8) {
    let bytes = input.as_bytes();
    while let Some(&b) = bytes.get(*pos) {
        *pos += 1;
        if b == target {
            break;
        }
    }
}

fn read_ident(input: &str, pos: &mut usize) -> String {
    let start = *pos;
    let bytes = input.as_bytes();
    while let Some(&b) = bytes.get(*pos) {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.') {
            *pos += 1;
        } else {
            break;
        }
    }
    input[start..*pos].to_string()
}

fn read_attrs(input: &str, pos: &mut usize) -> Result<(Vec<(String, String)>, bool), SvgIconError> {
    let mut attrs = Vec::new();
    let bytes = input.as_bytes();
    loop {
        skip_ws(input, pos);
        match bytes.get(*pos) {
            None => {
                return Err(SvgIconError {
                    message: "unterminated SVG tag".into(),
                });
            }
            Some(b'>') => {
                *pos += 1;
                return Ok((attrs, false));
            }
            Some(b'/') => {
                *pos += 1;
                skip_ws(input, pos);
                if bytes.get(*pos) == Some(&b'>') {
                    *pos += 1;
                    return Ok((attrs, true));
                }
                return Err(SvgIconError {
                    message: "expected '>' after '/'".into(),
                });
            }
            Some(_) => {
                let name = read_ident(input, pos);
                if name.is_empty() {
                    return Err(SvgIconError {
                        message: "expected attribute name".into(),
                    });
                }
                skip_ws(input, pos);
                if bytes.get(*pos) != Some(&b'=') {
                    continue;
                }
                *pos += 1;
                skip_ws(input, pos);
                let quote = match bytes.get(*pos) {
                    Some(&q @ (b'"' | b'\'')) => {
                        *pos += 1;
                        q
                    }
                    _ => {
                        return Err(SvgIconError {
                            message: format!("expected quoted value for attribute '{name}'"),
                        });
                    }
                };
                let start = *pos;
                while let Some(&b) = bytes.get(*pos) {
                    if b == quote {
                        break;
                    }
                    *pos += 1;
                }
                if bytes.get(*pos) != Some(&quote) {
                    return Err(SvgIconError {
                        message: format!("unterminated value for attribute '{name}'"),
                    });
                }
                let value = input[start..*pos].to_string();
                *pos += 1;
                attrs.push((name, value));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let group = |shapes, opacity| SvgGroup { shapes, opacity };
        assert_eq!(icon.groups, [group(0..2, 0.5), group(1..2, 0.4)]);
    }

    #[test]
    fn rejects_invalid_svg_without_panicking() {
        assert!(SvgIcon::parse("not svg").is_err());
        assert!(SvgIcon::parse("<svg viewBox=\"0 0 24 24\"><path d=\"Z\"/></svg>").is_err());
        assert!(SvgIcon::parse("<svg><circle cx=\"1\"").is_err());
    }
}
