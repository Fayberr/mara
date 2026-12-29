use crate::{Path, PathVerb};
use mara_types::Point;
use std::fmt;

/// Invalid SVG path data, with a byte offset into the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SvgPathError {
    pub offset: usize,
    pub message: &'static str,
}

impl fmt::Display for SvgPathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} at byte {}", self.message, self.offset)
    }
}

impl std::error::Error for SvgPathError {}

pub(crate) fn parse(text: &str) -> Result<Path, SvgPathError> {
    let mut input = Input {
        text,
        offset: 0,
        after_argument: false,
    };
    let mut path = Path::new();
    let mut command = None;
    let mut previous_kind = None;
    let (mut current, mut start) = (Point::ZERO, Point::ZERO);

    while let Some(next) = input.peek() {
        let cmd = if next.is_ascii_alphabetic() {
            input.offset += 1;
            input.after_argument = false;
            next
        } else {
            command.ok_or_else(|| input.error("expected a path command"))?
        };
        let kind = cmd.to_ascii_uppercase();
        let base = if cmd.is_ascii_lowercase() {
            current
        } else {
            Point::ZERO
        };

        if path.is_empty() && kind != b'M' {
            return Err(input.error("path must start with moveto"));
        }

        // SVG starts another subpath at the closed subpath's origin if more segments follow.
        let previous = path.verbs().last().copied();
        if previous == Some(PathVerb::Close) && !matches!(kind, b'M' | b'Z') {
            path.move_to(current);
        }
        let first_new_verb = path.verbs().len();
        command = Some(cmd);
        match kind {
            b'M' => {
                current = input.point(base)?;
                start = current;
                path.move_to(current);
                command = Some(if cmd == b'm' { b'l' } else { b'L' });
            }
            b'L' => {
                current = input.point(base)?;
                path.line_to(current);
            }
            b'H' => {
                current.x = base.x + input.number()?;
                path.line_to(current);
            }
            b'V' => {
                current.y = base.y + input.number()?;
                path.line_to(current);
            }
            b'C' => {
                let first = input.point(base)?;
                let second = input.point(base)?;
                current = input.point(base)?;
                path.cubic_to(first, second, current);
            }
            b'S' => {
                let first = match (previous_kind, previous) {
                    (Some(b'C' | b'S'), Some(PathVerb::CubicTo(_, control, _))) => {
                        reflected(current, control)
                    }
                    _ => current,
                };
                let second = input.point(base)?;
                current = input.point(base)?;
                path.cubic_to(first, second, current);
            }
            b'Q' => {
                let control = input.point(base)?;
                current = input.point(base)?;
                path.quad_to(control, current);
            }
            b'T' => {
                let control = match (previous_kind, previous) {
                    (Some(b'Q' | b'T'), Some(PathVerb::QuadTo(control, _))) => {
                        reflected(current, control)
                    }
                    _ => current,
                };
                current = input.point(base)?;
                path.quad_to(control, current);
            }
            b'A' => {
                let rx = input.number()?;
                let ry = input.number()?;
                let rotation = input.number()?;
                let large = input.flag()?;
                let sweep = input.flag()?;
                let end = input.point(base)?;
                arc_to(&mut path, current, end, (rx, ry), rotation, large, sweep);
                current = end;
            }
            b'Z' => {
                current = start;
                path.close();
                command = None;
            }
            _ => return Err(input.error("unknown path command")),
        }

        previous_kind = Some(kind);
        if path.verbs()[first_new_verb..]
            .iter()
            .flat_map(PathVerb::points)
            .any(|p| !p.x.is_finite() || !p.y.is_finite())
        {
            return Err(input.error("path coordinate out of range"));
        }
    }

    Ok(path)
}

fn reflected(around: Point, control: Point) -> Point {
    Point::new(
        (2.0 * f64::from(around.x) - f64::from(control.x)) as f32,
        (2.0 * f64::from(around.y) - f64::from(control.y)) as f32,
    )
}

struct Input<'a> {
    text: &'a str,
    offset: usize,
    after_argument: bool,
}

impl Input<'_> {
    fn byte(&self) -> Option<u8> {
        self.text.as_bytes().get(self.offset).copied()
    }

    fn peek(&mut self) -> Option<u8> {
        while matches!(self.byte(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.offset += 1;
        }
        self.byte()
    }

    fn argument_start(&mut self) -> usize {
        if self.peek() == Some(b',') && self.after_argument {
            self.offset += 1;
            self.peek();
        }
        self.after_argument = true;
        self.offset
    }

    fn digits(&mut self) {
        while matches!(self.byte(), Some(b'0'..=b'9')) {
            self.offset += 1;
        }
    }

    fn sign(&mut self) {
        if matches!(self.byte(), Some(b'+' | b'-')) {
            self.offset += 1;
        }
    }

    fn number(&mut self) -> Result<f32, SvgPathError> {
        let start = self.argument_start();
        self.sign();
        self.digits();
        if self.byte() == Some(b'.') {
            self.offset += 1;
            self.digits();
        }
        if matches!(self.byte(), Some(b'e' | b'E')) {
            self.offset += 1;
            self.sign();
            self.digits();
        }
        self.text[start..self.offset]
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or(SvgPathError {
                offset: start,
                message: "expected a finite number",
            })
    }

    fn point(&mut self, base: Point) -> Result<Point, SvgPathError> {
        let point = Point::new(base.x + self.number()?, base.y + self.number()?);
        if point.x.is_finite() && point.y.is_finite() {
            Ok(point)
        } else {
            Err(self.error("path coordinate out of range"))
        }
    }

    fn flag(&mut self) -> Result<bool, SvgPathError> {
        self.argument_start();
        match self.byte() {
            Some(byte @ (b'0' | b'1')) => {
                self.offset += 1;
                Ok(byte == b'1')
            }
            _ => Err(self.error("expected an arc flag of 0 or 1")),
        }
    }

    fn error(&self, message: &'static str) -> SvgPathError {
        SvgPathError {
            offset: self.offset,
            message,
        }
    }
}

/// Converts an SVG endpoint-form arc to Béziers of at most a quarter turn each.
fn arc_to(
    path: &mut Path,
    start: Point,
    end: Point,
    radii: (f32, f32),
    rotation: f32,
    large: bool,
    sweep: bool,
) {
    if start == end {
        return;
    }
    let (mut rx, mut ry) = (f64::from(radii.0.abs()), f64::from(radii.1.abs()));
    if rx == 0.0 || ry == 0.0 {
        path.line_to(end);
        return;
    }

    let [x0, y0, x1, y1] = [start.x, start.y, end.x, end.y].map(f64::from);
    let (sin, cos) = f64::from(rotation).rem_euclid(360.0).to_radians().sin_cos();
    let (dx, dy) = ((x0 - x1) * 0.5, (y0 - y1) * 0.5);
    let (x, y) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let fit = (x / rx).hypot(y / ry);
    if fit > 1.0 {
        rx *= fit;
        ry *= fit;
    }
    let (u, v) = (x / rx, y / ry);
    let len = u.hypot(v);
    let sign = if large == sweep { -1.0 } else { 1.0 };
    let factor = sign * (1.0 - len * len).max(0.0).sqrt();
    let (cu, cv) = (factor * (v / len), -factor * (u / len));
    let (cx, cy) = (
        cos * rx * cu - sin * ry * cv + (x0 + x1) * 0.5,
        sin * rx * cu + cos * ry * cv + (y0 + y1) * 0.5,
    );
    let (su, sv) = (u - cu, v - cv);
    let (eu, ev) = (-u - cu, -v - cv);
    let start_angle = sv.atan2(su);
    let mut span = (su * ev - sv * eu).atan2(su * eu + sv * ev);
    if sweep && span < 0.0 {
        span += std::f64::consts::TAU;
    } else if !sweep && span > 0.0 {
        span -= std::f64::consts::TAU;
    }
    // A very small chord may round both centers' endpoints to the same unit vector.
    if span == 0.0 {
        if !large {
            path.line_to(end);
            return;
        }
        span = if sweep {
            std::f64::consts::TAU
        } else {
            -std::f64::consts::TAU
        };
    }

    // A computed quarter turn can exceed pi/2 by rounding error.
    let turns = span.abs() / std::f64::consts::FRAC_PI_2;
    let count = ((turns - 1e-12).ceil() as u32).max(1);
    let step = span / f64::from(count);
    let k = 4.0 / 3.0 * (step * 0.25).tan();
    let ellipse = |u: f64, v: f64| {
        Point::new(
            (cx + cos * rx * u - sin * ry * v) as f32,
            (cy + sin * rx * u + cos * ry * v) as f32,
        )
    };
    for index in 0..count {
        let (s0, c0) = (start_angle + f64::from(index) * step).sin_cos();
        let (s1, c1) = (start_angle + f64::from(index + 1) * step).sin_cos();
        let endpoint = if index + 1 == count {
            end
        } else {
            ellipse(c1, s1)
        };
        path.cubic_to(
            ellipse(c0 - k * s0, s0 + k * c0),
            ellipse(c1 + k * s1, s1 - k * c1),
            endpoint,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_relative_shorthand_and_compact_numbers() {
        let p = |x, y| Point::new(x, y);
        let path = parse("m1e1,20 5-5h5v5Q25 30 30 20t10 0z l.5.25").expect("valid SVG");
        assert_eq!(
            path.verbs(),
            &[
                PathVerb::MoveTo(p(10.0, 20.0)),
                PathVerb::LineTo(p(15.0, 15.0)),
                PathVerb::LineTo(p(20.0, 15.0)),
                PathVerb::LineTo(p(20.0, 20.0)),
                PathVerb::QuadTo(p(25.0, 30.0), p(30.0, 20.0)),
                PathVerb::QuadTo(p(35.0, 10.0), p(40.0, 20.0)),
                PathVerb::Close,
                PathVerb::MoveTo(p(10.0, 20.0)),
                PathVerb::LineTo(p(10.5, 20.25)),
            ]
        );
        let cubic = parse("M0 0 c1 2 3 4 5 6 s1 2 3 4").expect("valid SVG");
        assert_eq!(
            cubic.verbs().last(),
            Some(&PathVerb::CubicTo(p(7.0, 8.0), p(6.0, 8.0), p(8.0, 10.0)))
        );
    }

    #[test]
    fn arc_uses_flags_exact_endpoints_and_correct_tangents() {
        let arc = parse("M10 0 A10 10 0 010 10").expect("valid SVG");
        let &[PathVerb::MoveTo(_), PathVerb::CubicTo(first, second, end)] = arc.verbs() else {
            panic!("expected a quarter-circle cubic, got {arc:?}");
        };
        assert_eq!(end, Point::new(0.0, 10.0));
        assert!((first.x - 10.0).abs() < 0.001 && (first.y - 5.52285).abs() < 0.001);
        assert!((second.y - 10.0).abs() < 0.001 && (second.x - 5.52285).abs() < 0.001);
        let large = parse("M10 0 A10 10 0 1 1 0 10").expect("valid SVG");
        assert_eq!(large.verbs().len(), 4);
        let expanded = parse("M0 0 A1 1 0 0 1 20 0").expect("valid SVG");
        assert_eq!(expanded.verbs().len(), 3);
    }

    #[test]
    fn smooth_commands_reflect_only_the_previous_svg_curve_command() {
        let path = parse("M10 0 A10 10 0 0 1 0 10 S2 12 3 13 Q4 14 5 15 A1 1 0 0 1 5 15 T6 16")
            .expect("valid SVG");
        assert_eq!(
            path.verbs()[2],
            PathVerb::CubicTo(
                Point::new(0.0, 10.0),
                Point::new(2.0, 12.0),
                Point::new(3.0, 13.0)
            )
        );
        assert_eq!(
            path.verbs()[4],
            PathVerb::QuadTo(Point::new(5.0, 15.0), Point::new(6.0, 16.0))
        );
    }

    #[test]
    fn invalid_commands_and_arguments_report_errors() {
        for data in [
            "L1 2",
            "M,0 0",
            "M0,,1",
            "M0 0,",
            "M0",
            "M0 0 l1e+ 2",
            "M0 0E",
            "M0 0 A1 2 3 2 1 5 6",
            "M0 λ",
            "M1e100 0",
            "M3e38 0 l3e38 0",
        ] {
            assert!(parse(data).is_err(), "{data}");
        }
        assert!(parse("  ").expect("valid empty path").is_empty());
    }
}
