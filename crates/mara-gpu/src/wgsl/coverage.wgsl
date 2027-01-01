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

// The nearest edge at a squircle's corner.
fn corner_edge(s: Shape, c: Corner) -> Edge {
    let rx = s.rx[c.i];
    let ry = s.ry[c.i];
    let sign = corner_sign(c.i);
    let x = c.x;
    let y = c.y;
    let u = x / rx;
    let v = y / ry;
    let k = corner_control(s.smoothness);
    let sum = u + v;
    var t = 0.5;
    if (sum > 0.0) {
        t = v / sum;
    }
    for (var i = 0; i < 5; i = i + 1) {
        let f = cubic_axis(1.0 - t, k) * u - cubic_axis(t, k) * v;
        let derivative = -cubic_tangent(1.0 - t, k) * u - cubic_tangent(t, k) * v;
        if (derivative == 0.0) {
            break;
        }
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
    // The cube can underflow even when the tangent length is nonzero.
    let volume = max(len * len * len, 1.1754944e-38);
    return Edge(d, vec2<f32>(sign.x * nx, sign.y * ny), abs(cross) / volume);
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
    var half_extent: f32;
    if (a <= 1.7014117e38) {
        half_extent = (a + b) * 0.5;
    } else {
        half_extent = a * 0.5 + b * 0.5;
    }
    let t = half_extent - abs(distance);
    var tail = 0.0;
    if (a == 0.0 || t <= 0.0) {
        tail = 0.0;
    } else if (t < b) {
        var twice_product = 0.0;
        if (a <= 1.0e18) {
            twice_product = 2.0 * a * b;
        }
        if (twice_product >= 1.1754944e-38) {
            tail = t * t / twice_product;
        } else {
            // Both ratios stay bounded when the product would underflow or overflow.
            tail = 0.5 * (t / a) * (t / b);
        }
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

// What an outline's edge from `a` to `b`, in pixels from the pixel's center, adds
// to the area inside: over the rows of the pixel it crosses, the width to its
// left. Going once around a shape sums up to the area of the pixel in it.
fn edge_area(a: vec2<f32>, b: vec2<f32>) -> f32 {
    let from_y = clamp(a.y, -0.5, 0.5);
    let to_y = clamp(b.y, -0.5, 0.5);
    if (from_y == to_y) {
        return 0.0;
    }
    let slope = (b.x - a.x) / (b.y - a.y);
    let u = a.x + (from_y - a.y) * slope;
    let v = a.x + (to_y - a.y) * slope;
    let lo = min(u, v);
    let hi = max(u, v);
    // The mean of x + 0.5 over the edge, with x held inside the pixel.
    var width = clamp(lo, -0.5, 0.5) + 0.5;
    if (hi - lo > 1.0e-4) {
        let c_lo = clamp(lo, -0.5, 0.5);
        let c_hi = clamp(hi, -0.5, 0.5);
        let beyond = max(hi - max(lo, 0.5), 0.0);
        width = (beyond + (c_hi - c_lo) * (0.5 * (c_lo + c_hi) + 0.5)) / (hi - lo);
    }
    return (to_y - from_y) * width;
}

// Edges that stand in for the piece of a corner's curve near the pixel.
const CURVE_EDGES: i32 = 8;

// The exact area of a pixel inside a turned or slanted shape, as
// shape_coverage.rs. Only pixels that see two sides or a corner's curve need
// their outline followed.
fn turned_coverage(s: Shape, p: vec2<f32>, m: vec4<f32>) -> f32 {
    // Half the pixel's extent, and the box's corners from the pixel's center.
    let half = 0.5 * vec2<f32>(abs(m.x) + abs(m.z), abs(m.y) + abs(m.w));
    let low = s.rect.xy - p;
    let high = low + s.rect.zw;
    // How far the center is outside each side: top, right, bottom, left.
    let outside = vec4<f32>(low.y, -high.x, -high.y, low.x);
    if (any(outside >= half.yxyx)) {
        return 0.0;
    }
    let cut = outside > -half.yxyx;
    // The pixel out from the center of each corner's curve.
    let round = (s.rx > vec4<f32>(0.0)) & (s.ry > vec4<f32>(0.0));
    let x = outside.wyyw + s.rx;
    let y = outside.xxzz + s.ry;
    let limit = s.rx * s.rx * s.ry * s.ry;
    if (s.smoothness == 0.0) {
        let ix = max(x - vec4<f32>(half.x), vec4<f32>(0.0)) * s.ry;
        let iy = max(y - vec4<f32>(half.y), vec4<f32>(0.0)) * s.rx;
        if (any(round & (ix * ix + iy * iy > limit * 1.00001))) {
            return 0.0;
        }
    }
    let ox = max(x + vec4<f32>(half.x), vec4<f32>(0.0));
    let oy = max(y + vec4<f32>(half.y), vec4<f32>(0.0));
    let within = round & (ox > vec4<f32>(0.0)) & (oy > vec4<f32>(0.0));
    let curved = within & (ox * ox * s.ry * s.ry + oy * oy * s.rx * s.rx > limit);
    if (!any(curved)) {
        let sides = select(vec4<f32>(0.0), vec4<f32>(1.0), cut);
        let count = dot(sides, vec4<f32>(1.0));
        if (count == 0.0) {
            return 1.0;
        }
        if (count == 1.0) {
            let across = abs(select(m.xz, m.yw, cut.x || cut.z));
            return half_plane(dot(sides, outside), across.x, across.y);
        }
    }
    let det = m.x * m.w - m.y * m.z;
    if (det == 0.0) {
        return 0.0;
    }
    let to_x = vec2<f32>(m.w, -m.z) / det;
    let to_y = vec2<f32>(-m.y, m.x) / det;
    let k = corner_control(s.smoothness);
    // Clockwise from where the left side ends.
    let start = vec2<f32>(low.x, high.y - select(0.0, s.ry.w, round.w));
    var last = vec2<f32>(dot(to_x, start), dot(to_y, start));
    var area = 0.0;
    for (var i = 0; i < 4; i = i + 1) {
        let sign = corner_sign(i);
        let r = select(vec2<f32>(0.0), vec2<f32>(s.rx[i], s.ry[i]), round[i]);
        let center = select(low, high, sign > vec2<f32>(0.0)) - sign * r;
        // The curve runs from (1, 0) to (0, 1) in radii from its center. Only
        // the piece between `a` and `b`, which passes the pixel, is followed;
        // straight lines to its ends stay clear of the pixel.
        var a = vec2<f32>(1.0, 0.0);
        var b = vec2<f32>(0.0, 1.0);
        var edges = 0;
        var final_point = 0;
        if (round[i]) {
            final_point = 1;
        }
        if (within[i]) {
            // A little more than the pixel, for the rounding in here.
            let at = vec2<f32>(x[i], y[i]);
            let lo = clamp((at - 1.25 * half) / r, vec2<f32>(0.0), vec2<f32>(1.0));
            let hi = clamp((at + 1.25 * half) / r, vec2<f32>(0.0), vec2<f32>(1.0));
            if (s.smoothness == 0.0) {
                let lo_other = sqrt((vec2<f32>(1.0) - lo) * (vec2<f32>(1.0) + lo)).yx;
                let hi_other = sqrt((vec2<f32>(1.0) - hi) * (vec2<f32>(1.0) + hi)).yx;
                a = vec2<f32>(min(hi.x, lo_other.x), max(lo.y, hi_other.y));
                b = vec2<f32>(max(lo.x, hi_other.x), min(hi.y, lo_other.y));
                if (b.y > a.y) {
                    edges = CURVE_EDGES;
                } else {
                    b = a;
                }
            } else {
                // Where the cubic passes each of the four limits, by halving.
                let goal = vec4<f32>(hi.x, lo.y, lo.x, hi.y);
                var t = vec4<f32>(0.5);
                var step = 0.25;
                for (var n = 0; n < 14; n = n + 1) {
                    let value = vec4<f32>(1.0) + ((3.0 * k - 3.0) + (2.0 - 3.0 * k) * t) * t * t;
                    t = t + select(vec4<f32>(-step), vec4<f32>(step), value > goal);
                    step = step * 0.5;
                }
                // Here `a.x` and `b.x` are places along the cubic.
                a = vec2<f32>(max(t.x, 1.0 - t.y), 0.0);
                b = vec2<f32>(min(t.z, 1.0 - t.w), 0.0);
                if (b.x > a.x) {
                    edges = CURVE_EDGES;
                } else {
                    b = a;
                }
            }
            final_point = edges + 2;
        }
        // Edges of equal length on a circle lose a known share of its area.
        let chord = (b - a) / f32(CURVE_EDGES);
        let swell = 1.0 + dot(chord, chord) / 12.0;
        for (var n = 0; n <= final_point; n = n + 1) {
            // Every other corner is passed the other way round.
            let at = select(n, final_point - n, (i & 1) == 1);
            var unit = vec2<f32>(1.0, 0.0);
            if (at > 0 && at == final_point) {
                unit = vec2<f32>(0.0, 1.0);
            } else if (at > 0) {
                unit = mix(a, b, f32(at - 1) / f32(max(edges, 1)));
                if (s.smoothness == 0.0) {
                    unit = normalize(unit) * swell;
                } else {
                    unit = vec2<f32>(cubic_axis(unit.x, k), cubic_axis(1.0 - unit.x, k));
                }
            }
            let local = center + sign * r * unit;
            let next = vec2<f32>(dot(to_x, local), dot(to_y, local));
            area = area + edge_area(last, next);
            last = next;
        }
    }
    return clamp(abs(area), 0.0, 1.0);
}

// `p` is in the shape's local space, `m` is the linear part of device to local.
// FXC inlines every call, so the corner solver is reached from one place only.
fn shape_coverage(s: Shape, p: vec2<f32>, m: vec4<f32>) -> f32 {
    if (!(s.rect.z > 0.0 && s.rect.w > 0.0)) {
        return 0.0;
    }
    if (m.y != 0.0 || m.z != 0.0) {
        return turned_coverage(s, p, m);
    }
    if (m.x == 0.0 || m.w == 0.0) {
        return 0.0;
    }
    // Pixel overlap bounds the coverage.
    let cx = overlap(p.x, abs(m.x), s.rect.x, s.rect.x + s.rect.z);
    let cy = overlap(p.y, abs(m.w), s.rect.y, s.rect.y + s.rect.w);
    let limit = cx * cy;
    if (limit == 0.0 || is_rect(s)) {
        return limit;
    }
    // Round corners on an unrotated box have an exact area, an ellipse as the circle it is
    // when stretched down.
    if (s.smoothness == 0.0) {
        let half = 0.5 * abs(m.xw);
        let low = p - s.rect.xy;
        let high = s.rect.zw - low;
        // The pixel out from the center of each corner's curve.
        let x = s.rx - vec4<f32>(low.x, high.x, high.x, low.x);
        let y = s.ry - vec4<f32>(low.y, low.y, high.y, high.y);
        let far_x = max(x + vec4<f32>(half.x), vec4<f32>(0.0)) * s.ry;
        let far_y = max(y + vec4<f32>(half.y), vec4<f32>(0.0)) * s.rx;
        let edge = s.rx * s.ry;
        let crossed = (far_x > vec4<f32>(0.0)) & (far_y > vec4<f32>(0.0)) & (far_x * far_x + far_y * far_y > edge * edge);
        if (!any(crossed)) {
            return limit;
        }
        var cut = 0.0;
        for (var i = 0; i < 4; i = i + 1) {
            if (crossed[i]) {
                let stretch = vec2<f32>(1.0, s.rx[i] / s.ry[i]);
                let at = vec2<f32>(x[i], y[i]);
                cut = cut + corner_cut((at - half) * stretch, (at + half) * stretch, s.rx[i]) / stretch.y;
            }
        }
        let pixel_area = max(4.0 * half.x * half.y, 1.1754944e-38);
        return clamp(limit - cut / pixel_area, 0.0, 1.0);
    }
    if (corner_of(s, p).i < 0) {
        return limit;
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

