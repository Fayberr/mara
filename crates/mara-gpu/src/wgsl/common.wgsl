// Shared by the built-in shaders. Every formula here mirrors mara-cpu: coverage
// (shape.rs), brushes (brush.rs) and packed 8-bit arithmetic (pixel.rs). Colors
// travel as premultiplied bytes in u32 so rounding matches the CPU tier exactly.

struct Globals {
    size: vec2<f32>,
    // Device coordinates of the target's top-left pixel.
    origin: vec2<f32>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var data_tex: texture_2d<f32>;
@group(0) @binding(2) var mask_atlas: texture_2d<f32>;
@group(0) @binding(3) var image_tex: texture_2d<f32>;

const DATA_WIDTH: u32 = 1024u;
const NONE: u32 = 0xffffffffu;
const TAU: f32 = 6.28318530717958647692;

fn data(i: u32) -> vec4<f32> {
    return textureLoad(data_tex, vec2<i32>(i32(i % DATA_WIDTH), i32(i / DATA_WIDTH)), 0);
}

fn index_of(v: f32) -> u32 {
    if (v < 0.0) {
        return NONE;
    }
    return u32(v);
}

// Packed byte arithmetic.

fn bytes(v: vec4<f32>) -> vec4<u32> {
    return vec4<u32>(clamp(v, vec4<f32>(0.0), vec4<f32>(1.0)) * 255.0 + vec4<f32>(0.5));
}

fn byte(v: f32) -> u32 {
    return u32(clamp(v, 0.0, 1.0) * 255.0 + 0.5);
}

fn mul255(a: u32, b: u32) -> u32 {
    let v = a * b + 128u;
    return (v + (v >> 8u)) >> 8u;
}

fn scale_px(p: vec4<u32>, a: u32) -> vec4<u32> {
    let v = p * a + vec4<u32>(128u);
    return (v + (v >> vec4<u32>(8u))) >> vec4<u32>(8u);
}

fn to_unorm(p: vec4<u32>) -> vec4<f32> {
    return vec4<f32>(p) / 255.0;
}

// pixel.rs `pack`: every channel clamped to alpha.
fn pack_premul(v: vec4<f32>) -> vec4<u32> {
    let b = bytes(v);
    return vec4<u32>(min(b.x, b.w), min(b.y, b.w), min(b.z, b.w), b.w);
}

// Analytic coverage of rounded, squircled rectangles.

struct Shape {
    rect: vec4<f32>,
    rx: vec4<f32>,
    ry: vec4<f32>,
    smoothness: f32,
}

struct Edge {
    distance: f32,
    n: vec2<f32>,
    // Curvature of the outline at that point, for the area under the tangent.
    curve: f32,
}

struct Corner {
    i: i32,
    x: f32,
    y: f32,
}

fn is_rect(s: Shape) -> bool {
    return all(s.rx == vec4<f32>(0.0)) || all(s.ry == vec4<f32>(0.0));
}

fn corner_of(s: Shape, p: vec2<f32>) -> Corner {
    let l = p.x - s.rect.x;
    let t = p.y - s.rect.y;
    let r = s.rect.x + s.rect.z - p.x;
    let b = s.rect.y + s.rect.w - p.y;
    if (l < s.rx.x && t < s.ry.x && s.rx.x * s.ry.x > 0.0) {
        return Corner(0, s.rx.x - l, s.ry.x - t);
    }
    if (r < s.rx.y && t < s.ry.y && s.rx.y * s.ry.y > 0.0) {
        return Corner(1, s.rx.y - r, s.ry.y - t);
    }
    if (r < s.rx.z && b < s.ry.z && s.rx.z * s.ry.z > 0.0) {
        return Corner(2, s.rx.z - r, s.ry.z - b);
    }
    if (l < s.rx.w && b < s.ry.w && s.rx.w * s.ry.w > 0.0) {
        return Corner(3, s.rx.w - l, s.ry.w - b);
    }
    return Corner(-1, 0.0, 0.0);
}

fn corner_sign(i: i32) -> vec2<f32> {
    let sx = select(-1.0, 1.0, i == 1 || i == 2);
    let sy = select(-1.0, 1.0, i >= 2);
    return vec2<f32>(sx, sy);
}

// The cubic from (1, 0) to (0, 1) with x control (1, k).
fn cubic_axis(t: f32, k: f32) -> f32 {
    return 1.0 + (3.0 * k - 3.0) * t * t + (2.0 - 3.0 * k) * t * t * t;
}

fn cubic_tangent(t: f32, k: f32) -> f32 {
    return t * ((6.0 * k - 6.0) + (6.0 - 9.0 * k) * t);
}

fn corner_control(smoothness: f32) -> f32 {
    return 0.5522848 + (0.9090571 - 0.5522848) * smoothness;
}

fn corner_edge(s: Shape, c: Corner) -> Edge {
    let rx = s.rx[c.i];
    let ry = s.ry[c.i];
    let sign = corner_sign(c.i);
    let x = c.x;
    let y = c.y;
    if (s.smoothness == 0.0 && rx == ry) {
        let len = sqrt(x * x + y * y);
        return Edge(len - rx, vec2<f32>(sign.x * x / len, sign.y * y / len), 1.0 / rx);
    }
    let u = x / rx;
    let v = y / ry;
    let k = corner_control(s.smoothness);
    var t = v / (u + v);
    for (var i = 0; i < 5; i = i + 1) {
        let f = cubic_axis(1.0 - t, k) * u - cubic_axis(t, k) * v;
        let derivative = -cubic_tangent(1.0 - t, k) * u - cubic_tangent(t, k) * v;
        t = clamp(t - f / derivative, 0.0, 1.0);
    }
    let dx = -cubic_tangent(t, k) * rx;
    let dy = -cubic_tangent(1.0 - t, k) * ry;
    let len = max(sqrt(dx * dx + dy * dy), 1.1754944e-38);
    let nx = dy / len;
    let ny = dx / len;
    let d = (x - cubic_axis(t, k) * rx) * nx + (y - cubic_axis(1.0 - t, k) * ry) * ny;
    let second = (6.0 * k - 6.0) + 2.0 * (6.0 - 9.0 * k) * t;
    let other = (6.0 * k - 6.0) + 2.0 * (6.0 - 9.0 * k) * (1.0 - t);
    let cross = dx * other * ry + cubic_tangent(1.0 - t, k) * ry * second * rx;
    return Edge(d, vec2<f32>(sign.x * nx, sign.y * ny), abs(cross) / (len * len * len));
}

fn shape_edge(s: Shape, p: vec2<f32>) -> Edge {
    let c = corner_of(s, p);
    if (c.i >= 0) {
        return corner_edge(s, c);
    }
    var edge = Edge(s.rect.y - p.y, vec2<f32>(0.0, -1.0), 0.0);
    let right = p.x - (s.rect.x + s.rect.z);
    if (right > edge.distance) {
        edge = Edge(right, vec2<f32>(1.0, 0.0), 0.0);
    }
    let bottom = p.y - (s.rect.y + s.rect.w);
    if (bottom > edge.distance) {
        edge = Edge(bottom, vec2<f32>(0.0, 1.0), 0.0);
    }
    let left = s.rect.x - p.x;
    if (left > edge.distance) {
        edge = Edge(left, vec2<f32>(-1.0, 0.0), 0.0);
    }
    return edge;
}

// Area of a unit pixel clipped by a line.
fn half_plane(distance: f32, x: f32, y: f32) -> f32 {
    let a = max(x, y);
    let b = min(x, y);
    let t = (a + b) * 0.5 - abs(distance);
    var tail = 0.0;
    if (a == 0.0 || t <= 0.0) {
        tail = 0.0;
    } else if (t < b) {
        tail = t * t / (2.0 * a * b);
    } else {
        tail = (t - b * 0.5) / a;
    }
    if (distance <= 0.0) {
        return 1.0 - tail;
    }
    return tail;
}

// The pixel cut by the tangent, less the sliver between tangent and curve.
fn edge_coverage(e: Edge, m: vec4<f32>) -> f32 {
    let x = abs(e.n.x * m.x + e.n.y * m.y);
    let y = abs(e.n.x * m.z + e.n.y * m.w);
    let flat_area = half_plane(e.distance, x, y);
    if (flat_area <= 0.0 || flat_area >= 1.0) {
        return flat_area;
    }
    // A chord of length L across a curve of curvature c leaves about c L^3 / 24.
    let scale = max(x, y);
    let chord = length(vec2<f32>(x, y)) / max(scale, 1.0e-6);
    let bend = e.curve * length(m.xy);
    return max(flat_area - min(bend, 1.0) * chord * chord * chord / 24.0, 0.0);
}

// The part of the box [lo, hi], in coordinates out from the center of a circle
// corner of radius r, that lies in the corner square but outside the circle.
fn corner_cut(lo: vec2<f32>, hi: vec2<f32>, r: f32) -> f32 {
    let a = clamp(lo, vec2<f32>(0.0), vec2<f32>(r));
    let b = clamp(hi, vec2<f32>(0.0), vec2<f32>(r));
    if (b.x <= a.x || b.y <= a.y) {
        return 0.0;
    }
    // Where the circle leaves the box: below `from` it covers the box's full
    // height, beyond `to` none of it.
    let from_x = clamp(sqrt(max((r - b.y) * (r + b.y), 0.0)), a.x, b.x);
    let to_x = clamp(sqrt(max((r - a.y) * (r + a.y), 0.0)), a.x, b.x);
    let y_from = sqrt(max((r - from_x) * (r + from_x), 0.0));
    let y_to = sqrt(max((r - to_x) * (r + to_x), 0.0));
    // Under the arc: the trapezoid under its chord plus the circular segment,
    // which stays precise for large radii.
    let chord = length(vec2<f32>(to_x - from_x, y_to - y_from));
    let angle = 2.0 * asin(min(chord / (2.0 * r), 1.0));
    let square = angle * angle;
    let segment = 0.5 * r * r * angle * square * (1.0 / 6.0 - square / 120.0 + square * square / 5040.0);
    let between = (to_x - from_x) * (b.y - 0.5 * (y_from + y_to)) - segment;
    return max(between, 0.0) + (b.x - to_x) * (b.y - a.y);
}

fn overlap(p: f32, width: f32, lo: f32, hi: f32) -> f32 {
    let half = width * 0.5;
    return max(min(p + half, hi) - max(p - half, lo), 0.0) / width;
}

// `p` is in the shape's local space, `m` is the linear part of device to local.
// FXC inlines every call, so the corner solver is reached from one place only.
fn shape_coverage(s: Shape, p: vec2<f32>, m: vec4<f32>) -> f32 {
    if (!(s.rect.z > 0.0 && s.rect.w > 0.0)) {
        return 0.0;
    }
    // Pixel overlap bounds the coverage when the transform keeps the axes.
    var limit = 1.0;
    if (m.y == 0.0 && m.z == 0.0) {
        let cx = overlap(p.x, abs(m.x), s.rect.x, s.rect.x + s.rect.z);
        let cy = overlap(p.y, abs(m.w), s.rect.y, s.rect.y + s.rect.w);
        limit = cx * cy;
        if (limit == 0.0 || is_rect(s)) {
            return limit;
        }
        let c = corner_of(s, p);
        if (c.i < 0 && !(s.smoothness == 0.0 && all(s.rx == s.ry))) {
            return limit;
        }
        let radius = s.rx[max(c.i, 0)];
        let hx = c.x + abs(m.x) * 0.5;
        let hy = c.y + abs(m.w) * 0.5;
        if (c.i >= 0 && radius == s.ry[max(c.i, 0)] && cx == 1.0 && cy == 1.0 && hx * hx + hy * hy < radius * radius) {
            return 1.0;
        }
    }
    // Circle corners on an unrotated box have an exact area.
    if (m.y == 0.0 && m.z == 0.0 && s.smoothness == 0.0 && all(s.rx == s.ry)) {
        let half = 0.5 * vec2<f32>(abs(m.x), abs(m.w));
        var cut = 0.0;
        for (var i = 0; i < 4; i = i + 1) {
            let r = s.rx[i];
            if (r > 0.0) {
                let sign = corner_sign(i);
                let center = s.rect.xy + select(vec2<f32>(r), s.rect.zw - vec2<f32>(r), sign > vec2<f32>(0.0));
                let at = (p - center) * sign;
                cut = cut + corner_cut(at - half, at + half, r);
            }
        }
        return clamp(limit - cut / (4.0 * half.x * half.y), 0.0, 1.0);
    }
    return min(edge_coverage(shape_edge(s, p), m), limit);
}

// shape.rs `Round::inner`: widths in top, right, bottom, left order.
fn inner_shape(s: Shape, w: vec4<f32>) -> Shape {
    let rect = vec4<f32>(s.rect.x + w.w, s.rect.y + w.x, s.rect.z - w.w - w.y, s.rect.w - w.x - w.z);
    var rx = max(s.rx - vec4<f32>(w.w, w.y, w.y, w.w), vec4<f32>(0.0));
    var ry = max(s.ry - vec4<f32>(w.x, w.x, w.z, w.z), vec4<f32>(0.0));
    var scale = 1.0;
    if (rx.x + rx.y > 0.0) {
        scale = min(scale, rect.z / (rx.x + rx.y));
    }
    if (rx.z + rx.w > 0.0) {
        scale = min(scale, rect.z / (rx.z + rx.w));
    }
    if (ry.x + ry.w > 0.0) {
        scale = min(scale, rect.w / (ry.x + ry.w));
    }
    if (ry.y + ry.z > 0.0) {
        scale = min(scale, rect.w / (ry.y + ry.z));
    }
    scale = max(scale, 0.0);
    rx = rx * scale;
    ry = ry * scale;
    return Shape(rect, rx, ry, s.smoothness);
}

// Clip chains: a shape or path clip per layer, multiplied over all ancestors.
// Record: [kind, parent, has_bounds, smoothing], then kind data, bounds at +4.

fn same_shape(a: Shape, b: Shape) -> bool {
    return all(a.rect == b.rect) && all(a.rx == b.rx) && all(a.ry == b.ry) && a.smoothness == b.smoothness;
}

// shape.rs `Round::contains_round`.
fn contains_shape(a: Shape, b: Shape) -> bool {
    return same_shape(a, b) || (is_rect(a) && all(a.rect.xy <= b.rect.xy)
        && all(a.rect.xy + a.rect.zw >= b.rect.xy + b.rect.zw));
}

// The clip chain's share of the pixel at `p`, as `ClipContext::intersect` in
// mara-cpu: an edge that the drawn shape already has is not covered twice.
// `drawn` is that shape in device space, when `has_drawn`.
fn clip_coverage(head_index: u32, p: vec2<f32>, drawn: Shape, has_drawn: bool) -> f32 {
    var factor = 1.0;
    var held = drawn;
    var holding = has_drawn;
    var i = head_index;
    for (var n = 0; n < 16; n = n + 1) {
        if (i == NONE) {
            break;
        }
        let head = data(i);
        let kind = u32(head.x);
        let bounded = head.z != 0.0;
        var own = Shape(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), 0.0);
        if (kind == 1u) {
            own = Shape(data(i + 1u), data(i + 2u), data(i + 3u), head.w);
        }
        var limits = Shape(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), 0.0);
        if (bounded) {
            limits.rect = data(i + 4u);
        }
        // The single edge this node clips with, if it has one.
        var edge = own;
        var has_edge = false;
        if (kind == 1u) {
            has_edge = !bounded || contains_shape(limits, own);
        } else if (kind == 0u && bounded) {
            edge = limits;
            has_edge = true;
        }
        // 0: the node's own coverage, 1: nothing to do, 2: the node is inside
        // the held rectangle, 3: the edges cross.
        var relation = 0;
        if (holding && has_edge) {
            if (contains_shape(edge, held)) {
                relation = 1;
            } else if (contains_shape(held, edge)) {
                relation = 2;
            } else {
                relation = 3;
            }
        }
        var areas = vec2<f32>(1.0);
        for (var k = 0; k < 2; k = k + 1) {
            var shape = own;
            var needed = kind == 1u && relation != 1;
            if (k == 1) {
                shape = held;
                needed = relation >= 2;
            }
            if (needed) {
                // From the shape's corner, so that a shape and a pixel that
                // move together round the same way.
                let at = Shape(vec4<f32>(0.0, 0.0, shape.rect.zw), shape.rx, shape.ry, shape.smoothness);
                let c = shape_coverage(at, p - shape.rect.xy, vec4<f32>(1.0, 0.0, 0.0, 1.0));
                // FXC cannot store to a component chosen at run time.
                if (k == 0) {
                    areas.x = c;
                } else {
                    areas.y = c;
                }
            }
        }
        if (relation != 1) {
            var c = areas.x;
            if (kind == 2u) {
                let r = data(i + 1u);
                let q = floor(p);
                c = 0.0;
                if (q.x >= r.x && q.y >= r.y && q.x < r.z && q.y < r.w) {
                    let uv = vec2<i32>(q + data(i + 2u).xy);
                    c = textureLoad(mask_atlas, uv, 0).x;
                }
            } else if (kind == 3u) {
                c = 0.0;
            }
            if (bounded) {
                let b = limits.rect;
                let cx = overlap(p.x - b.x, 1.0, 0.0, b.z);
                let cy = overlap(p.y - b.y, 1.0, 0.0, b.w);
                c = min(c, cx * cy);
            }
            if (relation == 0) {
                factor = factor * c;
                if (!holding && has_edge) {
                    held = edge;
                    holding = true;
                }
            } else {
                let a = areas.y;
                var share = 0.0;
                if (a > 0.0) {
                    share = min(c / a, 1.0);
                    if (relation == 3 && a < 1.0 && c < 1.0) {
                        share = min(c, a) / a;
                    }
                }
                factor = factor * share;
                if (relation == 2) {
                    held = edge;
                } else {
                    holding = false;
                }
            }
        }
        if (factor == 0.0) {
            break;
        }
        i = index_of(head.y);
    }
    return factor;
}

// Images: a crop (and its box-filtered mip chain) packed into one texture.
// Level 0 sits at the image's offset; level k >= 1 is stacked in a column to
// its right.

fn image_texel(i: i32, lo: f32, hi: f32, len: i32, extend: u32) -> i32 {
    let low = i32(max(floor(lo), 0.0));
    let high = max(min(i32(ceil(hi)), len) - 1, low);
    let count = high - low + 1;
    if (extend == 1u) {
        var k = (i - low) % count;
        if (k < 0) {
            k = k + count;
        }
        return k + low;
    }
    if (extend == 2u) {
        var k = (i - low) % (2 * count);
        if (k < 0) {
            k = k + 2 * count;
        }
        return low + min(k, 2 * count - k - 1);
    }
    return clamp(i, low, high);
}

struct Level {
    origin: vec2<i32>,
    size: vec2<i32>,
    // Source rectangle in this level's texels: x0, y0, x1, y1.
    source: vec4<f32>,
}

fn image_level(at: vec2<i32>, size: vec2<i32>, source: vec4<f32>, level: u32) -> Level {
    var origin = vec2<i32>(0, 0);
    var s = size;
    var y = 0;
    for (var k = 1u; k <= level; k = k + 1u) {
        s = vec2<i32>((s.x + 1) / 2, (s.y + 1) / 2);
        origin = vec2<i32>(size.x, y);
        y = y + s.y;
    }
    let factor = f32(1u << level);
    return Level(at + origin, s, source / factor);
}

fn image_fetch(l: Level, x: i32, y: i32, extend: vec2<u32>) -> vec4<f32> {
    let tx = image_texel(x, l.source.x, l.source.z, l.size.x, extend.x);
    let ty = image_texel(y, l.source.y, l.source.w, l.size.y, extend.y);
    return textureLoad(image_tex, l.origin + vec2<i32>(tx, ty), 0);
}

fn image_bilinear(l: Level, p: vec2<f32>, extend: vec2<u32>) -> vec4<f32> {
    let q = p - vec2<f32>(0.5);
    let f = floor(q);
    let uv = q - f;
    let i = vec2<i32>(clamp(f, vec2<f32>(-1.0e8), vec2<f32>(1.0e8)));
    let a = image_fetch(l, i.x, i.y, extend);
    let b = image_fetch(l, i.x + 1, i.y, extend);
    let c = image_fetch(l, i.x, i.y + 1, extend);
    let d = image_fetch(l, i.x + 1, i.y + 1, extend);
    let top = a + (b - a) * uv.x;
    let bottom = c + (d - c) * uv.x;
    return top + (bottom - top) * uv.y;
}

// `p` and `source` are in level 0 texels. Returns premultiplied bytes.
fn image_sample(r: Sample) -> vec4<u32> {
    let p = r.p;
    let size = r.size;
    let source = r.source;
    let extend = r.extend;
    if (r.nearest) {
        let l = image_level(r.offset, size, source, 0u);
        let i = vec2<i32>(clamp(floor(p), vec2<f32>(-1.0e8), vec2<f32>(1.0e8)));
        return bytes(image_fetch(l, i.x, i.y, extend));
    }
    let level = min(r.lod, f32(r.levels));
    let low = u32(level);
    let fraction = level - f32(low);
    let l0 = image_level(r.offset, size, source, low);
    let a = image_bilinear(l0, p / f32(1u << low), extend);
    if (fraction == 0.0) {
        return pack_premul(a);
    }
    let l1 = image_level(r.offset, size, source, low + 1u);
    let b = image_bilinear(l1, p / f32(2u << low), extend);
    return pack_premul(a + (b - a) * fraction);
}

// Gradients. Interpolated values are dithered with the CPU tier's Bayer matrix.

fn bayer(x: i32, y: i32) -> f32 {
    let ux = u32(x & 7);
    let uy = u32(y & 7);
    let xy = ux ^ uy;
    var v = 0u;
    for (var i = 0u; i < 3u; i = i + 1u) {
        v = v | (((xy >> i) & 1u) << (5u - 2u * i));
        v = v | (((ux >> i) & 1u) << (4u - 2u * i));
    }
    return (f32(v) + 0.5) / 64.0;
}

fn quantize_dithered(v: vec4<f32>, x: i32, y: i32) -> vec4<u32> {
    let bias = bayer(x, y);
    let a = byte(v.w);
    let c = vec3<u32>(clamp(v.xyz, vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0 + vec3<f32>(bias));
    return vec4<u32>(min(c.x, a), min(c.y, a), min(c.z, a), a);
}

fn cbrt(v: f32) -> f32 {
    return sign(v) * pow(abs(v), 1.0 / 3.0);
}

fn to_linear1(c: f32) -> f32 {
    let a = abs(c);
    if (a <= 0.04045) {
        return c / 12.92;
    }
    return sign(c) * pow((a + 0.055) / 1.055, 2.4);
}

fn to_srgb1(c: f32) -> f32 {
    let a = abs(c);
    if (a <= 0.0031308) {
        return c * 12.92;
    }
    return sign(c) * (1.055 * pow(a, 1.0 / 2.4) - 0.055);
}

fn to_oklch(c: vec3<f32>) -> vec3<f32> {
    let r = to_linear1(c.x);
    let g = to_linear1(c.y);
    let b = to_linear1(c.z);
    let l_ = cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    let m_ = cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    let s_ = cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    let l = 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_;
    let a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_;
    let bb = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_;
    let chroma = length(vec2<f32>(a, bb));
    if (chroma < 0.000001) {
        return vec3<f32>(l, 0.0, 0.0);
    }
    var h = atan2(bb, a) * (360.0 / TAU);
    if (h < 0.0) {
        h = h + 360.0;
    }
    return vec3<f32>(l, chroma, h);
}

fn from_oklch(lch: vec3<f32>) -> vec3<f32> {
    let h = lch.z * (TAU / 360.0);
    let a = lch.y * cos(h);
    let b = lch.y * sin(h);
    let l_ = lch.x + 0.3963377774 * a + 0.2158037573 * b;
    let m_ = lch.x - 0.1055613458 * a - 0.0638541728 * b;
    let s_ = lch.x - 0.0894841775 * a - 1.2914855480 * b;
    let l3 = l_ * l_ * l_;
    let m3 = m_ * m_ * m_;
    let s3 = s_ * s_ * s_;
    return vec3<f32>(
        to_srgb1(4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3),
        to_srgb1(-1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3),
        to_srgb1(-0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3),
    );
}

// Color::mix_oklch of straight colors, returned premultiplied.
fn mix_oklch(a: vec4<f32>, b: vec4<f32>, u: f32) -> vec4<f32> {
    let wa = a.w * (1.0 - u);
    let wb = b.w * u;
    let sum = wa + wb;
    if (sum == 0.0) {
        return vec4<f32>(0.0);
    }
    let left = wa / sum;
    let right = wb / sum;
    var p = to_oklch(a.xyz);
    var q = to_oklch(b.xyz);
    if (p.y == 0.0 || left == 0.0) {
        p.z = q.z;
    }
    if (q.y == 0.0 || right == 0.0) {
        q.z = p.z;
    }
    var delta = (q.z - p.z + 180.0) % 360.0;
    if (delta < 0.0) {
        delta = delta + 360.0;
    }
    delta = delta - 180.0;
    let mixed = from_oklch(vec3<f32>(p.x * left + q.x * right, p.y * left + q.y * right, p.z + delta * u));
    return vec4<f32>(clamp(mixed, vec3<f32>(0.0), vec3<f32>(1.0)) * sum, sum);
}

fn euclid(v: f32, m: f32) -> f32 {
    if (!(m > 0.0) || !(v - v == 0.0)) {
        return 0.0;
    }
    let q = floor(v / m);
    if (!(q - q == 0.0)) {
        return 0.0;
    }
    let r = v - m * q;
    return select(r, 0.0, r >= m || r < 0.0);
}

struct GradSample {
    value: vec4<f32>,
    exact: vec4<u32>,
    is_exact: bool,
}

fn eval_gradient_stops(at: u32, t: f32, space: u32, count: u32) -> GradSample {
    var hi = 0u;
    for (var i = 0u; i < count; i = i + 1u) {
        if (data(at + i * 3u + 2u).x <= t) {
            hi = i + 1u;
        } else {
            break;
        }
    }
    if (hi == 0u) {
        let p = data(at + 1u);
        return GradSample(p, bytes(p), true);
    }
    if (hi == count) {
        let p = data(at + (count - 1u) * 3u + 1u);
        return GradSample(p, bytes(p), true);
    }
    let a_at = at + (hi - 1u) * 3u;
    let b_at = at + hi * 3u;
    let oa = data(a_at + 2u).x;
    let ob = data(b_at + 2u).x;
    let delta = ob - oa;
    if (!(delta > 0.0)) {
        let p = data(a_at + 1u);
        return GradSample(p, bytes(p), true);
    }
    let u = (t - oa) / delta;
    let ca = data(a_at);
    let cb = data(b_at);
    if (u == 0.0 || all(ca == cb)) {
        let p = data(a_at + 1u);
        return GradSample(p, bytes(p), true);
    }
    var value: vec4<f32>;
    if (space == 0u) {
        let pa = vec4<f32>(clamp(ca.xyz, vec3<f32>(0.0), vec3<f32>(1.0)) * clamp(ca.w, 0.0, 1.0), clamp(ca.w, 0.0, 1.0));
        let pb = vec4<f32>(clamp(cb.xyz, vec3<f32>(0.0), vec3<f32>(1.0)) * clamp(cb.w, 0.0, 1.0), clamp(cb.w, 0.0, 1.0));
        value = pa + (pb - pa) * u;
    } else {
        value = mix_oklch(ca, cb, u);
    }
    return GradSample(value, vec4<u32>(0u), false);
}

fn premul_stop(c: vec4<f32>) -> vec4<f32> {
    let a = clamp(c.w, 0.0, 1.0);
    return vec4<f32>(clamp(c.xyz, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
}

// Brush records: [type, extend, space, stops], geometry, inverse affine (2),
// then 3 texels per stop: straight color, premultiplied bytes, offset.
fn gradient_color(at: u32, t_in: f32, extend: u32, space: u32, count: u32, dt: vec2<f32>, x: i32, y: i32) -> vec4<u32> {
    if (count == 0u) {
        return vec4<u32>(0u);
    }
    let last_px = data(at + (count - 1u) * 3u + 1u);
    if (!(t_in - t_in == 0.0)) {
        return bytes(last_px);
    }
    if (extend == 0u) {
        let s = eval_gradient_stops(at, t_in, space, count);
        if (s.is_exact) {
            return s.exact;
        }
        return quantize_dithered(s.value, x, y);
    }
    let first = data(at + 2u).x;
    let last = data(at + (count - 1u) * 3u + 2u).x;
    let period = last - first;
    if (!(period > 0.0) || !(period - period == 0.0)) {
        return bytes(last_px);
    }
    let dx = abs(dt.x);
    let dy = abs(dt.y);
    let span = 0.5 * (dx + dy);
    if (!(span - span == 0.0)) {
        return bytes(last_px);
    }
    if (period <= dx + dy) {
        var sum = vec4<f32>(0.0);
        for (var i = 0u; i + 1u < count; i = i + 1u) {
            let step = max(data(at + (i + 1u) * 3u + 2u).x - data(at + i * 3u + 2u).x, 0.0);
            if (step > 0.0 && step - step == 0.0) {
                let pa = premul_stop(data(at + i * 3u));
                let pb = premul_stop(data(at + (i + 1u) * 3u));
                sum = sum + 0.5 * (pa + pb) * step;
            }
        }
        return pack_premul(sum / period);
    }
    var phase: f32;
    if (extend == 1u) {
        phase = euclid(t_in - first, period);
    } else {
        let raw = euclid(t_in - first, 2.0 * period);
        phase = min(raw, 2.0 * period - raw);
    }
    let tw = first + phase;
    let base = eval_gradient_stops(at, tw, space, count);
    if (span == 0.0) {
        if (base.is_exact) {
            return base.exact;
        }
        return quantize_dithered(base.value, x, y);
    }
    let first_c = data(at);
    let last_c = data(at + (count - 1u) * 3u);
    if (extend == 1u && any(first_c != last_c)) {
        if (phase < span) {
            let w = half_plane(-phase, dx, dy);
            return pack_premul(mix(premul_stop(last_c), base.value, w));
        }
        if (period - phase < span) {
            let w = half_plane(phase - period, dx, dy);
            return pack_premul(mix(premul_stop(first_c), base.value, w));
        }
    }
    var hi = 0u;
    for (var i = 0u; i < count; i = i + 1u) {
        if (data(at + i * 3u + 2u).x <= tw) {
            hi = i + 1u;
        } else {
            break;
        }
    }
    if (hi >= 2u) {
        var l = hi - 1u;
        let edge = data(at + l * 3u + 2u).x;
        if (tw - edge < span) {
            while (l > 0u && data(at + (l - 1u) * 3u + 2u).x == edge) {
                l = l - 1u;
            }
            let lc = data(at + l * 3u);
            let rc = data(at + (hi - 1u) * 3u);
            if (l < hi - 1u && any(lc != rc)) {
                let w = half_plane(edge - tw, dx, dy);
                return pack_premul(mix(premul_stop(lc), base.value, w));
            }
        }
    }
    if (hi + 1u < count) {
        let edge = data(at + hi * 3u + 2u).x;
        if (edge - tw < span) {
            var r = hi;
            while (r + 1u < count && data(at + (r + 1u) * 3u + 2u).x == edge) {
                r = r + 1u;
            }
            let lc = data(at + hi * 3u);
            let rc = data(at + r * 3u);
            if (r > hi && any(lc != rc)) {
                let w = half_plane(tw - edge, dx, dy);
                return pack_premul(mix(premul_stop(rc), base.value, w));
            }
        }
    }
    if (base.is_exact) {
        return base.exact;
    }
    return quantize_dithered(base.value, x, y);
}

// Where and how to read `image_tex`.
struct Sample {
    p: vec2<f32>,
    size: vec2<i32>,
    source: vec4<f32>,
    extend: vec2<u32>,
    nearest: bool,
    lod: f32,
    levels: u32,
    offset: vec2<i32>,
}

// Premultiplied bytes of one paint at the device point `p`: the image `direct`
// when `use_direct` is set, `inline_color` without a brush record, and the
// record at `at` otherwise. One function so that the image sampler and the
// gradient code exist once in the compiled shader.
fn paint_color(at: u32, p: vec2<f32>, inline_color: vec4<f32>, use_direct: bool, direct: Sample) -> vec4<u32> {
    var request = direct;
    if (!use_direct) {
        if (at == NONE) {
            return bytes(inline_color);
        }
        let head = data(at);
        let kind = u32(head.x);
        if (kind == 0u) {
            return bytes(data(at + 1u));
        }
        let geometry = data(at + 1u);
        let m = data(at + 2u);
        let t2 = data(at + 3u);
        let q = vec2<f32>(m.x * p.x + m.z * p.y + t2.x, m.y * p.x + m.w * p.y + t2.y);
        if (kind != 4u) {
            var t = 1.0;
            var dt = vec2<f32>(0.0);
            if (kind == 1u) {
                let d = geometry.zw - geometry.xy;
                let len2 = dot(d, d);
                if (len2 > 0.0) {
                    t = dot(q - geometry.xy, d) / len2;
                    if (u32(head.y) != 0u) {
                        dt = vec2<f32>(dot(d, m.xy), dot(d, m.zw)) / len2;
                    }
                }
            } else if (kind == 2u) {
                let rx = geometry.z;
                let ry = geometry.w;
                let valid = rx > 0.0 && ry > 0.0 && rx - rx == 0.0 && ry - ry == 0.0;
                if (valid) {
                    let d = q - geometry.xy;
                    if (rx == ry) {
                        t = length(d) / rx;
                    } else {
                        t = length(d / vec2<f32>(rx, ry));
                    }
                    if (u32(head.y) != 0u && t > 0.0 && t - t == 0.0) {
                        let u = d / vec2<f32>(rx, ry);
                        let g = (u / t) / vec2<f32>(rx, ry);
                        dt = vec2<f32>(dot(g, m.xy), dot(g, m.zw));
                    }
                }
            } else {
                let d = q - geometry.xy;
                var angle = atan2(d.y, d.x);
                if (d.x == 0.0 && d.y == 0.0) {
                    angle = 0.0;
                }
                t = euclid(angle - geometry.z, TAU) / TAU;
                if (u32(head.y) != 0u) {
                    let len2 = dot(d, d);
                    if (len2 > 0.0 && len2 - len2 == 0.0) {
                        let scale = 1.0 / (TAU * len2);
                        let g = vec2<f32>(-d.y * scale, d.x * scale);
                        dt = vec2<f32>(dot(g, m.xy), dot(g, m.zw));
                    }
                }
            }
            let pixel = vec2<i32>(floor(p));
            return gradient_color(at + 4u, t, u32(head.y), u32(head.z), u32(head.w), dt, pixel.x, pixel.y);
        }
        // Image pattern: head = [4, quality, lod, levels], geometry = [size, extends].
        request.p = q;
        request.size = vec2<i32>(geometry.xy);
        request.source = vec4<f32>(0.0, 0.0, geometry.x, geometry.y);
        request.extend = vec2<u32>(u32(geometry.z), u32(geometry.w));
        request.nearest = head.y == 0.0;
        request.lod = head.z;
        request.levels = u32(head.w);
        request.offset = vec2<i32>(t2.zw);
    }
    return image_sample(request);
}
