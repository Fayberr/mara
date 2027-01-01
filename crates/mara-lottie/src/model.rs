//! Typed Lottie subset model and JSON-to-model parser.

use crate::anim::{BezierShape, Keyframe, Lerp, Prop};
use crate::json::Value;
use mara_scene::{FillRule, LineCap, LineJoin};
use mara_types::{Color, Point};
use std::collections::HashMap;
use std::fmt;

/// Error returned when parsing a Lottie JSON document fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LottieError {
    pub message: String,
}

impl fmt::Display for LottieError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LottieError {}

#[derive(Clone, Debug)]
pub(crate) struct Composition {
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) frame_rate: f32,
    pub(crate) in_point: f32,
    pub(crate) out_point: f32,
    pub(crate) layers: Vec<LottieLayer>,
    pub(crate) precomps: HashMap<String, Vec<LottieLayer>>,
}

#[derive(Clone, Debug)]
pub(crate) struct Transform {
    pub(crate) anchor: Prop<Point>,
    pub(crate) position: Prop<Point>,
    /// Scale in percent (100 = 1.0).
    pub(crate) scale: Prop<Point>,
    /// Rotation in degrees.
    pub(crate) rotation: Prop<f32>,
    /// Opacity in percent (100 = 1.0).
    pub(crate) opacity: Prop<f32>,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            anchor: Prop::Static(Point::ZERO),
            position: Prop::Static(Point::ZERO),
            scale: Prop::Static(Point::new(100.0, 100.0)),
            rotation: Prop::Static(0.0),
            opacity: Prop::Static(100.0),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct MaskProp {
    pub(crate) path: Prop<BezierShape>,
    pub(crate) opacity: Prop<f32>,
    pub(crate) mode_add: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct LottieLayer {
    pub(crate) ind: Option<i32>,
    pub(crate) parent: Option<i32>,
    pub(crate) in_point: f32,
    pub(crate) out_point: f32,
    pub(crate) start_time: f32,
    pub(crate) time_stretch: f32,
    pub(crate) transform: Transform,
    pub(crate) masks: Vec<MaskProp>,
    pub(crate) kind: LayerKind,
}

#[derive(Clone, Debug)]
pub(crate) enum LayerKind {
    Precomp {
        ref_id: String,
    },
    Solid {
        color: Color,
        width: f32,
        height: f32,
    },
    Null,
    Shape {
        items: Vec<ShapeItem>,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum ShapeItem {
    Group {
        items: Vec<ShapeItem>,
        transform: Transform,
    },
    Path(Prop<BezierShape>),
    Rect {
        position: Prop<Point>,
        size: Prop<Point>,
        roundness: Prop<f32>,
    },
    Ellipse {
        position: Prop<Point>,
        size: Prop<Point>,
    },
    Trim {
        start: Prop<f32>,
        end: Prop<f32>,
        offset: Prop<f32>,
    },
    Fill {
        color: Prop<Color>,
        opacity: Prop<f32>,
        rule: FillRule,
    },
    Stroke {
        color: Prop<Color>,
        opacity: Prop<f32>,
        width: Prop<f32>,
        cap: LineCap,
        join: LineJoin,
        miter_limit: f32,
    },
    GradientFill {
        radial: bool,
        start: Prop<Point>,
        end: Prop<Point>,
        color_stops: usize,
        raw_stops: Prop<Vec<f32>>,
        opacity: Prop<f32>,
        rule: FillRule,
    },
    GradientStroke {
        radial: bool,
        start: Prop<Point>,
        end: Prop<Point>,
        color_stops: usize,
        raw_stops: Prop<Vec<f32>>,
        opacity: Prop<f32>,
        width: Prop<f32>,
        cap: LineCap,
        join: LineJoin,
        miter_limit: f32,
    },
}

pub(crate) fn parse_composition(root: &Value) -> Result<Composition, LottieError> {
    let width = root.get_f32("w").unwrap_or(512.0).max(1.0);
    let height = root.get_f32("h").unwrap_or(512.0).max(1.0);
    let frame_rate = root.get_f32("fr").unwrap_or(60.0).max(1.0);
    let in_point = root.get_f32("ip").unwrap_or(0.0);
    let out_point = root.get_f32("op").unwrap_or(in_point + frame_rate);
    let layers = root
        .get("layers")
        .and_then(Value::as_array)
        .map(parse_layers)
        .unwrap_or_default();

    let mut precomps = HashMap::new();
    if let Some(assets) = root.get("assets").and_then(Value::as_array) {
        for asset in assets {
            if let (Some(id), Some(asset_layers)) = (
                asset.get_str("id"),
                asset.get("layers").and_then(Value::as_array),
            ) {
                precomps.insert(id.to_string(), parse_layers(asset_layers));
            }
        }
    }

    Ok(Composition {
        width,
        height,
        frame_rate,
        in_point,
        out_point,
        layers,
        precomps,
    })
}

fn parse_layers(values: &[Value]) -> Vec<LottieLayer> {
    let mut out = Vec::with_capacity(values.len());
    for v in values {
        if let Some(layer) = parse_layer(v) {
            out.push(layer);
        }
    }
    out
}

fn parse_layer(v: &Value) -> Option<LottieLayer> {
    let ty = v.get_f32("ty")? as i32;
    let kind = match ty {
        0 => LayerKind::Precomp {
            ref_id: v.get_str("refId")?.to_string(),
        },
        1 => {
            let color = v
                .get_str("sc")
                .and_then(Color::parse)
                .unwrap_or(Color::BLACK);
            let width = v.get_f32("sw").unwrap_or(0.0);
            let height = v.get_f32("sh").unwrap_or(0.0);
            LayerKind::Solid {
                color,
                width,
                height,
            }
        }
        3 => LayerKind::Null,
        4 => {
            let items = v
                .get("shapes")
                .and_then(Value::as_array)
                .map(parse_shape_items)
                .unwrap_or_default();
            LayerKind::Shape { items }
        }
        _ => return None,
    };

    let transform = v.get("ks").map(parse_transform).unwrap_or_default();
    let masks = v
        .get("masksProperties")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_mask).collect())
        .unwrap_or_default();

    Some(LottieLayer {
        ind: v.get_f32("ind").map(|n| n as i32),
        parent: v.get_f32("parent").map(|n| n as i32),
        in_point: v.get_f32("ip").unwrap_or(0.0),
        out_point: v.get_f32("op").unwrap_or(1.0e6),
        start_time: v.get_f32("st").unwrap_or(0.0),
        time_stretch: v.get_f32("sr").filter(|&s| s.abs() > 1e-4).unwrap_or(1.0),
        transform,
        masks,
        kind,
    })
}

fn parse_mask(v: &Value) -> Option<MaskProp> {
    let mode = v.get_str("mode").unwrap_or("a");
    let path = parse_prop(v.get("pt")?, parse_bezier)?;
    let opacity = v
        .get("o")
        .and_then(|o| parse_prop(o, Value::as_f32))
        .unwrap_or(Prop::Static(100.0));
    Some(MaskProp {
        path,
        opacity,
        mode_add: mode == "a",
    })
}

fn parse_transform(v: &Value) -> Transform {
    Transform {
        anchor: v
            .get("a")
            .and_then(|x| parse_prop(x, parse_point))
            .unwrap_or(Prop::Static(Point::ZERO)),
        position: v
            .get("p")
            .and_then(|x| parse_prop(x, parse_point))
            .unwrap_or(Prop::Static(Point::ZERO)),
        scale: v
            .get("s")
            .and_then(|x| parse_prop(x, parse_point))
            .unwrap_or(Prop::Static(Point::new(100.0, 100.0))),
        rotation: v
            .get("r")
            .and_then(|x| parse_prop(x, Value::as_f32))
            .unwrap_or(Prop::Static(0.0)),
        opacity: v
            .get("o")
            .and_then(|x| parse_prop(x, Value::as_f32))
            .unwrap_or(Prop::Static(100.0)),
    }
}

fn parse_shape_items(values: &[Value]) -> Vec<ShapeItem> {
    let mut out = Vec::new();
    for v in values {
        if let Some(item) = parse_shape_item(v) {
            out.push(item);
        }
    }
    out
}

fn parse_shape_item(v: &Value) -> Option<ShapeItem> {
    match v.get_str("ty")? {
        "gr" => {
            let arr = v.get("it").and_then(Value::as_array)?;
            let mut transform = Transform::default();
            let mut items = Vec::new();
            for entry in arr {
                if entry.get_str("ty") == Some("tr") {
                    transform = parse_transform(entry);
                } else if let Some(item) = parse_shape_item(entry) {
                    items.push(item);
                }
            }
            Some(ShapeItem::Group { items, transform })
        }
        "sh" => Some(ShapeItem::Path(parse_prop(v.get("ks")?, parse_bezier)?)),
        "rc" => Some(ShapeItem::Rect {
            position: v
                .get("p")
                .and_then(|x| parse_prop(x, parse_point))
                .unwrap_or(Prop::Static(Point::ZERO)),
            size: v
                .get("s")
                .and_then(|x| parse_prop(x, parse_point))
                .unwrap_or(Prop::Static(Point::ZERO)),
            roundness: v
                .get("r")
                .and_then(|x| parse_prop(x, Value::as_f32))
                .unwrap_or(Prop::Static(0.0)),
        }),
        "el" => Some(ShapeItem::Ellipse {
            position: v
                .get("p")
                .and_then(|x| parse_prop(x, parse_point))
                .unwrap_or(Prop::Static(Point::ZERO)),
            size: v
                .get("s")
                .and_then(|x| parse_prop(x, parse_point))
                .unwrap_or(Prop::Static(Point::ZERO)),
        }),
        "tm" => Some(ShapeItem::Trim {
            start: v
                .get("s")
                .and_then(|x| parse_prop(x, Value::as_f32))
                .unwrap_or(Prop::Static(0.0)),
            end: v
                .get("e")
                .and_then(|x| parse_prop(x, Value::as_f32))
                .unwrap_or(Prop::Static(100.0)),
            offset: v
                .get("o")
                .and_then(|x| parse_prop(x, Value::as_f32))
                .unwrap_or(Prop::Static(0.0)),
        }),
        "fl" => Some(ShapeItem::Fill {
            color: v
                .get("c")
                .and_then(|x| parse_prop(x, parse_color))
                .unwrap_or(Prop::Static(Color::BLACK)),
            opacity: v
                .get("o")
                .and_then(|x| parse_prop(x, Value::as_f32))
                .unwrap_or(Prop::Static(100.0)),
            rule: match v.get_f32("r").map(|n| n as i32) {
                Some(2) => FillRule::EvenOdd,
                _ => FillRule::NonZero,
            },
        }),
        "st" => Some(ShapeItem::Stroke {
            color: v
                .get("c")
                .and_then(|x| parse_prop(x, parse_color))
                .unwrap_or(Prop::Static(Color::BLACK)),
            opacity: v
                .get("o")
                .and_then(|x| parse_prop(x, Value::as_f32))
                .unwrap_or(Prop::Static(100.0)),
            width: v
                .get("w")
                .and_then(|x| parse_prop(x, Value::as_f32))
                .unwrap_or(Prop::Static(1.0)),
            cap: parse_cap(v.get_f32("lc").map(|n| n as i32)),
            join: parse_join(v.get_f32("lj").map(|n| n as i32)),
            miter_limit: v.get_f32("ml").unwrap_or(4.0).max(1.0),
        }),
        "gf" => {
            let g = v.get("g")?;
            let color_stops = parse_stop_count(g)?;
            let raw_stops = parse_prop(g.get("k")?, parse_stop_numbers)?;
            Some(ShapeItem::GradientFill {
                radial: v.get_f32("t").map(|n| n as i32) == Some(2),
                start: v
                    .get("s")
                    .and_then(|x| parse_prop(x, parse_point))
                    .unwrap_or(Prop::Static(Point::ZERO)),
                end: v
                    .get("e")
                    .and_then(|x| parse_prop(x, parse_point))
                    .unwrap_or(Prop::Static(Point::new(100.0, 0.0))),
                color_stops,
                raw_stops,
                opacity: v
                    .get("o")
                    .and_then(|x| parse_prop(x, Value::as_f32))
                    .unwrap_or(Prop::Static(100.0)),
                rule: match v.get_f32("r").map(|n| n as i32) {
                    Some(2) => FillRule::EvenOdd,
                    _ => FillRule::NonZero,
                },
            })
        }
        "gs" => {
            let g = v.get("g")?;
            let color_stops = parse_stop_count(g)?;
            let raw_stops = parse_prop(g.get("k")?, parse_stop_numbers)?;
            Some(ShapeItem::GradientStroke {
                radial: v.get_f32("t").map(|n| n as i32) == Some(2),
                start: v
                    .get("s")
                    .and_then(|x| parse_prop(x, parse_point))
                    .unwrap_or(Prop::Static(Point::ZERO)),
                end: v
                    .get("e")
                    .and_then(|x| parse_prop(x, parse_point))
                    .unwrap_or(Prop::Static(Point::new(100.0, 0.0))),
                color_stops,
                raw_stops,
                opacity: v
                    .get("o")
                    .and_then(|x| parse_prop(x, Value::as_f32))
                    .unwrap_or(Prop::Static(100.0)),
                width: v
                    .get("w")
                    .and_then(|x| parse_prop(x, Value::as_f32))
                    .unwrap_or(Prop::Static(1.0)),
                cap: parse_cap(v.get_f32("lc").map(|n| n as i32)),
                join: parse_join(v.get_f32("lj").map(|n| n as i32)),
                miter_limit: v.get_f32("ml").unwrap_or(4.0).max(1.0),
            })
        }
        _ => None,
    }
}

fn parse_cap(v: Option<i32>) -> LineCap {
    match v {
        Some(2) => LineCap::Round,
        Some(3) => LineCap::Square,
        _ => LineCap::Butt,
    }
}

fn parse_join(v: Option<i32>) -> LineJoin {
    match v {
        Some(2) => LineJoin::Round,
        Some(3) => LineJoin::Bevel,
        _ => LineJoin::Miter,
    }
}

fn parse_prop<T: Lerp>(v: &Value, f: fn(&Value) -> Option<T>) -> Option<Prop<T>> {
    let animated = v.get_f32("a").unwrap_or(0.0) != 0.0;
    let k = v.get("k")?;
    if !animated {
        return f(k).map(Prop::Static);
    }
    let arr = k.as_array()?;
    let mut keys = Vec::with_capacity(arr.len());
    for entry in arr {
        let time = entry.get_f32("t").unwrap_or(0.0);
        let start = entry.get("s").and_then(|s| parse_kf_val(s, f))?;
        let end = entry.get("e").and_then(|e| parse_kf_val(e, f));
        let hold = entry.get_f32("h").unwrap_or(0.0) != 0.0;
        let out_ease = entry.get("o").and_then(parse_ease).unwrap_or((0.0, 0.0));
        let in_ease = entry.get("i").and_then(parse_ease).unwrap_or((1.0, 1.0));
        keys.push(Keyframe {
            time,
            start,
            end,
            hold,
            out_ease,
            in_ease,
        });
    }
    keys.sort_by(|a, b| a.time.total_cmp(&b.time));
    if keys.is_empty() {
        None
    } else {
        Some(Prop::Animated(keys))
    }
}

fn parse_kf_val<T>(v: &Value, f: fn(&Value) -> Option<T>) -> Option<T> {
    f(v).or_else(|| v.as_array().and_then(|a| a.first()).and_then(f))
}

fn parse_ease(v: &Value) -> Option<(f32, f32)> {
    let x = v.get("x").and_then(first_num)?;
    let y = v.get("y").and_then(first_num)?;
    Some((x.clamp(0.0, 1.0), y))
}

fn first_num(v: &Value) -> Option<f32> {
    v.as_f32()
        .or_else(|| v.as_array().and_then(|a| a.first()).and_then(Value::as_f32))
}

fn parse_point(v: &Value) -> Option<Point> {
    let a = v.as_array()?;
    let x = a.first()?.as_f32()?;
    let y = a.get(1)?.as_f32()?;
    Some(Point::new(x, y))
}

fn parse_color(v: &Value) -> Option<Color> {
    let a = v.as_array()?;
    let r = a.first()?.as_f32()?;
    let g = a.get(1)?.as_f32()?;
    let b = a.get(2)?.as_f32()?;
    let alpha = a.get(3).and_then(Value::as_f32).unwrap_or(1.0);
    let unit = |c: f32| c.clamp(0.0, 1.0);
    Some(Color::new(unit(r), unit(g), unit(b), unit(alpha)))
}

/// More color stops than any gradient needs. The work to build one grows with
/// the square of this.
const MAX_STOPS: usize = 256;

/// `None` drops the gradient.
fn parse_stop_count(g: &Value) -> Option<usize> {
    let count = g.get_f32("p").unwrap_or(0.0).max(0.0) as usize;
    (count <= MAX_STOPS).then_some(count)
}

/// Four numbers per color stop, then two per alpha stop.
fn parse_stop_numbers(v: &Value) -> Option<Vec<f32>> {
    v.as_array()?
        .iter()
        .take(MAX_STOPS * 6)
        .map(Value::as_f32)
        .collect()
}

fn parse_bezier(v: &Value) -> Option<BezierShape> {
    let closed = match v.get("c") {
        Some(Value::Bool(b)) => *b,
        _ => false,
    };
    // Keyframe values wrap the shape in an array. A missing vertex field
    // must fail here so parse_kf_val can try the array's first element.
    let vertices = v
        .get("v")?
        .as_array()?
        .iter()
        .filter_map(parse_point)
        .collect();
    let in_tangents = v
        .get("i")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_point).collect())
        .unwrap_or_default();
    let out_tangents = v
        .get("o")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_point).collect())
        .unwrap_or_default();
    Some(BezierShape {
        closed,
        vertices,
        in_tangents,
        out_tangents,
    })
}
