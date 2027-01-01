// One instanced pipeline for rects, borders, shadows, glyphs, images and path
// masks, so painter's order rarely breaks a batch. Each instance is a device
// space quad; the fragment shader repeats the CPU tier's per-pixel work.

@group(0) @binding(4) var color_atlas: texture_2d<f32>;

const KIND_FILL: u32 = 0u;
const KIND_BORDER: u32 = 1u;
const KIND_SHADOW: u32 = 2u;
const KIND_GLYPH: u32 = 3u;
const KIND_GLYPH_AFFINE: u32 = 4u;
const KIND_IMAGE: u32 = 5u;
const KIND_MASK: u32 = 6u;

// Flag bits above the kind byte.
const ONE_BRUSH: u32 = 0x100u;
const INSET: u32 = 0x200u;
const HARD: u32 = 0x400u;
const LCD: u32 = 0x800u;
const NEAREST: u32 = 0x1000u;
const DASHED: u32 = 0x2000u;
const DOTTED: u32 = 0x4000u;
const FORMAT_LCD: u32 = 0x8000u;
const FORMAT_BGRA: u32 = 0x10000u;
// A path mask in a texture of its own, bound in place of the color atlas.
const LARGE: u32 = 0x20000u;
// A border drawn together with the fill it shares its outer edge with.
const FILL: u32 = 0x40000u;
const IMAGE_FILL: u32 = 0x80000u;
// An image whose source starts at the corner of its box.
const CORNER: u32 = 0x100000u;

struct Instance {
    @location(0) bounds: vec4<f32>,
    @location(1) rect: vec4<f32>,
    @location(2) rx: vec4<f32>,
    @location(3) ry: vec4<f32>,
    // Linear part (a, b, c, d) of the device to local transform.
    @location(4) m: vec4<f32>,
    // Translation (e, f), smoothing, one kind specific value.
    @location(5) t: vec4<f32>,
    @location(6) color: vec4<f32>,
    @location(7) p: vec4<f32>,
    @location(8) q: vec4<f32>,
    // kind | flags, paint record, clip record, extra.
    @location(9) ids: vec4<u32>,
}

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) rect: vec4<f32>,
    @location(1) @interpolate(flat) rx: vec4<f32>,
    @location(2) @interpolate(flat) ry: vec4<f32>,
    @location(3) @interpolate(flat) m: vec4<f32>,
    @location(4) @interpolate(flat) t: vec4<f32>,
    @location(5) @interpolate(flat) color: vec4<f32>,
    @location(6) @interpolate(flat) p: vec4<f32>,
    @location(7) @interpolate(flat) q: vec4<f32>,
    @location(8) @interpolate(flat) ids: vec4<u32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, i: Instance) -> Varyings {
    let corner = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    let device = mix(i.bounds.xy, i.bounds.zw, corner);
    let ndc = (device - globals.origin) / globals.size * 2.0 - vec2<f32>(1.0);
    var out: Varyings;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.rect = i.rect;
    out.rx = i.rx;
    out.ry = i.ry;
    out.m = i.m;
    out.t = i.t;
    out.color = i.color;
    out.p = i.p;
    out.q = i.q;
    out.ids = i.ids;
    return out;
}

struct Pixel {
    color: vec4<f32>,
    // Per channel source alpha for dual source blending.
    mask: vec4<f32>,
}

fn solid_pixel(c: vec4<u32>) -> Pixel {
    let v = to_unorm(c);
    return Pixel(v, vec4<f32>(v.a));
}

fn local_point(v: Varyings, device: vec2<f32>) -> vec2<f32> {
    let m = v.m;
    return vec2<f32>(m.x * device.x + m.z * device.y + v.t.x, m.y * device.x + m.w * device.y + v.t.y);
}

fn erf(x: f32) -> f32 {
    let a = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * a);
    let y = 1.0 - ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * exp(-a * a);
    return sign(x) * y;
}

// How far the outline of a corner is from the straight side at depth `dy`
// into the corner (0 at the tip, the radius where the side begins).
fn corner_inset(rx: f32, ry: f32, dy: f32, smoothness: f32) -> f32 {
    if (rx <= 0.0 || ry <= 0.0 || dy >= ry) {
        return 0.0;
    }
    let v = clamp((ry - dy) / ry, 0.0, 1.0);
    if (smoothness == 0.0 && rx == ry) {
        return rx * (1.0 - sqrt(max(1.0 - v * v, 0.0)));
    }
    let k = corner_control(smoothness);
    var t = v;
    for (var i = 0; i < 6; i = i + 1) {
        let f = cubic_axis(1.0 - t, k) - v;
        let derivative = -cubic_tangent(1.0 - t, k);
        if (derivative == 0.0) {
            break;
        }
        t = clamp(t - f / derivative, 0.0, 1.0);
    }
    return rx * (1.0 - cubic_axis(t, k));
}

// Mass of a gaussian centred at `p` over a rounded rect: analytic in x, exact
// for the straight middle band, numeric across the two corner bands.
fn blurred_shape(s: Shape, p: vec2<f32>, sigma: f32) -> f32 {
    let left = s.rect.x;
    let top = s.rect.y;
    let right = s.rect.x + s.rect.z;
    let bottom = s.rect.y + s.rect.w;
    let k = 1.0 / (sigma * 1.41421356237);
    let reach = 3.5 * sigma;
    let top_h = max(s.ry.x, s.ry.y);
    let bottom_h = max(s.ry.z, s.ry.w);
    var total = 0.0;

    let mid_top = top + top_h;
    let mid_bottom = bottom - bottom_h;
    if (mid_bottom > mid_top) {
        let fx = erf((right - p.x) * k) - erf((left - p.x) * k);
        let fy = erf((mid_bottom - p.y) * k) - erf((mid_top - p.y) * k);
        total = fx * fy * 0.25;
    }
    for (var band = 0; band < 2; band = band + 1) {
        var lo = top;
        var hi = mid_top;
        if (band == 1) {
            // Overlapping bands (large radii) meet at the middle.
            lo = max(mid_bottom, mid_top);
            hi = bottom;
        }
        lo = max(lo, p.y - reach);
        hi = min(hi, p.y + reach);
        if (!(hi > lo)) {
            continue;
        }
        let step = (hi - lo) / 8.0;
        for (var i = 0; i < 8; i = i + 1) {
            let y = lo + (f32(i) + 0.5) * step;
            let from_top = y - top;
            let from_bottom = bottom - y;
            // Pick the corner per side first: the solver below is large.
            var left_corner = vec3<f32>(0.0);
            var right_corner = vec3<f32>(0.0);
            if (from_top < s.ry.x) {
                left_corner = vec3<f32>(s.rx.x, s.ry.x, from_top);
            } else if (from_bottom < s.ry.w) {
                left_corner = vec3<f32>(s.rx.w, s.ry.w, from_bottom);
            }
            if (from_top < s.ry.y) {
                right_corner = vec3<f32>(s.rx.y, s.ry.y, from_top);
            } else if (from_bottom < s.ry.z) {
                right_corner = vec3<f32>(s.rx.z, s.ry.z, from_bottom);
            }
            let inset_l = corner_inset(left_corner.x, left_corner.y, left_corner.z, s.smoothness);
            let inset_r = corner_inset(right_corner.x, right_corner.y, right_corner.z, s.smoothness);
            let l = left + inset_l;
            let r = right - inset_r;
            if (r > l) {
                let fx = erf((r - p.x) * k) - erf((l - p.x) * k);
                let d = (y - p.y) / sigma;
                let weight = exp(-0.5 * d * d) / (2.50662827463 * sigma);
                total = total + fx * 0.5 * weight * step;
            }
        }
    }
    return clamp(total, 0.0, 1.0);
}

// The shape a kind draws: `inner` picks the inside edge of a border.
fn drawn_shape(v: Varyings, inner: bool) -> Shape {
    let outer = Shape(v.rect, v.rx, v.ry, v.t.z);
    if (inner) {
        return inner_shape(outer, max(v.p, vec4<f32>(0.0)));
    }
    return outer;
}

// Coverage of the shapes a kind needs: a border's outer and inner edge, or a
// shadow's shape and, for a hard one, what casts it.
fn shape_pair(v: Varyings, kind: u32, local: vec2<f32>) -> vec2<f32> {
    var count = 1;
    let flags = v.ids.x;
    let solid_border = kind == KIND_BORDER && (flags & (DASHED | DOTTED)) == 0u;
    if (solid_border || (kind == KIND_SHADOW && (flags & HARD) != 0u)) {
        count = 2;
    }
    var result = vec2<f32>(0.0);
    for (var n = 0; n < count; n = n + 1) {
        var s = Shape(v.rect, v.rx, v.ry, v.t.z);
        if (n == 1) {
            if (kind == KIND_BORDER) {
                s = drawn_shape(v, true);
            } else {
                s = Shape(v.p, v.q, v.q, v.t.z);
            }
        }
        let c = shape_coverage(s, local, v.m);
        if (n == 0) {
            result.x = c;
        } else {
            result.y = c;
        }
    }
    return result;
}

// The clip chain over a kind's outer edge (x) and a solid border's inner one.
fn clip_pair(v: Varyings, kind: u32, device: vec2<f32>) -> vec2<f32> {
    var result = vec2<f32>(1.0);
    if (v.ids.z == NONE) {
        return result;
    }
    let shaped = kind == KIND_FILL || kind == KIND_IMAGE || kind == KIND_BORDER;
    // Only an untransformed (moved) shape has a device space twin.
    let moved = shaped && all(v.m == vec4<f32>(1.0, 0.0, 0.0, 1.0));
    var count = 1;
    if (kind == KIND_BORDER && (v.ids.x & (DASHED | DOTTED)) == 0u) {
        count = 2;
    }
    for (var n = 0; n < count; n = n + 1) {
        var s = drawn_shape(v, n == 1);
        s.rect = vec4<f32>(s.rect.xy - v.t.xy, s.rect.zw);
        let c = clip_coverage(v.ids.z, device, s, moved);
        if (n == 0) {
            result.x = c;
        } else {
            result.y = c;
        }
    }
    return result;
}

struct Sides {
    // Nearest and second nearest side of a border, -1 when absent.
    first: i32,
    second: i32,
    // Weight of the first side on the joint between them.
    weight: f32,
}

// Bands meet on the line from each outer corner to the inset corner.
fn border_sides(v: Varyings, local: vec2<f32>) -> Sides {
    let width = max(v.p, vec4<f32>(0.0));
    let r = v.rect;
    let side_distance = vec4<f32>(local.y - r.y, r.x + r.z - local.x, r.y + r.w - local.y, local.x - r.x);
    // The vector division runs even for absent sides. Give their lanes a
    // finite denominator before FXC lowers the score and the joint normal.
    let has_side = width > vec4<f32>(0.0);
    let divisor = select(vec4<f32>(1.0), width, has_side);
    let score = side_distance / divisor;
    var first = -1;
    var second = -1;
    for (var i = 0; i < 4; i = i + 1) {
        if (!has_side[i]) {
            continue;
        }
        if (first < 0 || score[i] < score[first]) {
            second = first;
            first = i;
        } else if (second < 0 || score[i] < score[second]) {
            second = i;
        }
    }
    var weight = 1.0;
    if (second >= 0) {
        var normals = array<vec2<f32>, 4>(
            vec2<f32>(0.0, 1.0),
            vec2<f32>(-1.0, 0.0),
            vec2<f32>(0.0, -1.0),
            vec2<f32>(1.0, 0.0),
        );
        let n = normals[first] / divisor[first] - normals[second] / divisor[second];
        weight = half_plane(score[first] - score[second], abs(n.x * v.m.x + n.y * v.m.y), abs(n.x * v.m.z + n.y * v.m.w));
    }
    return Sides(first, second, weight);
}

fn correct_coverage(v: u32, gamma: f32) -> u32 {
    if (v == 0u) {
        return 0u;
    }
    return byte(pow(f32(v) / 255.0, gamma));
}

fn luminance_gamma(color: vec4<u32>) -> f32 {
    var lum = 0.0;
    if (color.w != 0u) {
        let c = to_unorm(color);
        lum = 0.2126 * to_linear1(c.x / c.w) + 0.7152 * to_linear1(c.y / c.w) + 0.0722 * to_linear1(c.z / c.w);
    }
    let level = floor(clamp(lum, 0.0, 1.0) * 64.0 + 0.5);
    return 0.86 - 0.18 * level / 64.0;
}

fn glyph_texel(flags: u32, uv: vec2<i32>) -> vec4<u32> {
    if ((flags & (FORMAT_LCD | FORMAT_BGRA)) != 0u) {
        return bytes(textureLoad(color_atlas, uv, 0));
    }
    let a = bytes(textureLoad(mask_atlas, uv, 0)).x;
    return vec4<u32>(a);
}

// The glyph's coverage or color bytes. Aligned quads take one texel; transformed
// ones filter four by hand, with transparent black outside the atlas rect.
fn glyph_sample(v: Varyings, kind: u32, device: vec2<f32>) -> vec4<u32> {
    var count = 1;
    var base = vec2<i32>(floor(device) + v.p.xy);
    var uv = vec2<f32>(0.0);
    if (kind == KIND_GLYPH_AFFINE) {
        count = 4;
        let q = local_point(v, device) - vec2<f32>(0.5);
        let f = floor(q);
        uv = q - f;
        base = vec2<i32>(clamp(f, vec2<f32>(-1.0e8), vec2<f32>(1.0e8)));
    }
    var sum = vec4<f32>(0.0);
    for (var n = 0; n < count; n = n + 1) {
        var at = base;
        var weight = 1.0;
        if (kind == KIND_GLYPH_AFFINE) {
            let step = vec2<i32>(n & 1, n >> 1u);
            at = base + step;
            let size = vec2<i32>(v.p.zw);
            if (at.x < 0 || at.y < 0 || at.x >= size.x || at.y >= size.y) {
                continue;
            }
            weight = select(1.0 - uv.x, uv.x, step.x == 1) * select(1.0 - uv.y, uv.y, step.y == 1);
            at = at + vec2<i32>(v.p.xy);
        }
        sum = sum + vec4<f32>(glyph_texel(v.ids.x, at)) * weight;
    }
    return vec4<u32>(sum + vec4<f32>(0.5));
}

// Applies the paint color to a glyph texel.
fn glyph_pixel(v: Varyings, texel: vec4<u32>, color: vec4<u32>, coverage: u32) -> Pixel {
    let flags = v.ids.x;
    if ((flags & FORMAT_BGRA) != 0u) {
        return solid_pixel(scale_px(texel, coverage));
    }
    var gamma = v.t.w;
    if (v.ids.y != NONE) {
        gamma = luminance_gamma(color);
    }
    var t = texel.xyz;
    if ((flags & LCD) == 0u && (flags & FORMAT_LCD) != 0u) {
        t = vec3<u32>((texel.x + 2u * texel.y + texel.z + 2u) / 4u);
    }
    let mask = vec3<u32>(
        mul255(correct_coverage(t.x, gamma), coverage),
        mul255(correct_coverage(t.y, gamma), coverage),
        mul255(correct_coverage(t.z, gamma), coverage),
    );
    if ((flags & LCD) != 0u) {
        let src = vec4<u32>(mul255(color.x, mask.x), mul255(color.y, mask.y), mul255(color.z, mask.z), 0u);
        let alpha = vec4<u32>(mul255(color.w, mask.x), mul255(color.w, mask.y), mul255(color.w, mask.z), 0u);
        return Pixel(to_unorm(src), to_unorm(alpha));
    }
    return solid_pixel(scale_px(color, mask.x));
}

// Every expensive function is called from one place here: FXC inlines all calls
// and would otherwise repeat the sampler, gradient and corner code per kind.
fn shade(v: Varyings) -> Pixel {
    let device = v.position.xy + globals.origin;
    let flags = v.ids.x;
    let kind = flags & 0xffu;
    let nothing = solid_pixel(vec4<u32>(0u));
    // From here on `u` and `local` are measured from the shape's corner: a
    // shape that moved by whole pixels then rounds as it did before, and pixels
    // a renderer copies equal the ones it would draw.
    var u = v;
    u.rect = vec4<f32>(0.0, 0.0, v.rect.zw);
    if (kind == KIND_SHADOW) {
        u.p = vec4<f32>(v.p.xy - v.rect.xy, v.p.zw);
    }
    let local = local_point(v, device) - v.rect.xy;
    let patterned = (flags & (DASHED | DOTTED)) != 0u;

    var cover = vec2<f32>(0.0);
    var sides = Sides(-1, -1, 1.0);
    var texel = vec4<u32>(0u);
    var paints = 1;
    var extra = vec4<f32>(0.0);
    if (kind == KIND_FILL || kind == KIND_IMAGE) {
        cover = shape_pair(u, kind, local);
        if (cover.x == 0.0) {
            return nothing;
        }
    } else if (kind == KIND_BORDER) {
        cover = shape_pair(u, kind, local);
        if (cover.x <= 0.0) {
            return nothing;
        }
        if ((flags & ONE_BRUSH) == 0u) {
            sides = border_sides(u, local);
            if (sides.second >= 0) {
                paints = 2;
            }
        }
        if (patterned || (flags & FILL) != 0u) {
            extra = data(v.ids.w);
        }
    } else if (kind == KIND_SHADOW) {
        cover = shape_pair(u, kind, local);
        // Fully under what casts it, an outer shadow shows nothing, and an
        // inset one nothing outside it: skip the blur there.
        if (cover.x == select(1.0, 0.0, (flags & INSET) != 0u)) {
            return nothing;
        }
        paints = 0;
        if ((flags & HARD) == 0u) {
            // Coverage is area sampled, which adds the variance of a pixel box.
            let sigma = sqrt(v.t.w * v.t.w + 1.0 / 12.0);
            cover.y = blurred_shape(Shape(u.p, v.q, v.q, v.t.z), local, sigma);
        }
    } else if (kind == KIND_GLYPH || kind == KIND_GLYPH_AFFINE) {
        texel = glyph_sample(v, kind, device);
        if (all(texel == vec4<u32>(0u))) {
            return nothing;
        }
        if ((flags & FORMAT_BGRA) != 0u) {
            paints = 0;
        }
    } else {
        let uv = vec2<i32>(floor(device) + v.p.xy);
        if ((flags & LARGE) != 0u) {
            cover.x = textureLoad(color_atlas, uv, 0).x;
        } else {
            cover.x = textureLoad(mask_atlas, uv, 0).x;
        }
        if (cover.x == 0.0) {
            return nothing;
        }
    }

    let clips = clip_pair(v, kind, device);
    let clip = clips.x;
    if (clip == 0.0) {
        return nothing;
    }

    // A border's painted part of the pixel, and the whole of its outer shape.
    var ring = 0.0;
    var outside = 0.0;
    if (kind == KIND_BORDER) {
        outside = cover.x * clip;
        if (patterned) {
            let uv = vec2<i32>(floor(device) + extra.xy);
            var dash = textureLoad(mask_atlas, uv, 0).x;
            if ((flags & LARGE) != 0u) {
                dash = textureLoad(color_atlas, uv, 0).x;
            }
            ring = min(dash, cover.x) * (outside / cover.x);
        } else {
            ring = max(outside - cover.y * clips.y, 0.0);
        }
        if (ring == 0.0 && (flags & FILL) == 0u) {
            return nothing;
        }
    }

    var direct = Sample();
    var opacity = 255u;
    if (kind == KIND_IMAGE || (flags & IMAGE_FILL) != 0u) {
        // Device to source texels, and the record of what the corner shows.
        var q = v.q;
        var t = v.color.xy;
        var at = v.ids.y;
        direct.source = v.p;
        if (kind == KIND_IMAGE) {
            direct.size = vec2<i32>(i32(v.ids.w & 0xffffu), i32(v.ids.w >> 16u));
            direct.nearest = (flags & NEAREST) != 0u;
            direct.lod = v.t.w;
            direct.levels = u32(v.color.z);
        } else {
            // [map], [translation, levels, opacity], [source],
            // [size, lod, nearest], [corner]
            at = u32(extra.w);
            q = data(at);
            let rest = data(at + 1u);
            t = rest.xy;
            direct.levels = u32(rest.z);
            opacity = u32(rest.w);
            direct.source = data(at + 2u);
            let shape = data(at + 3u);
            direct.size = vec2<i32>(shape.xy);
            direct.lod = shape.z;
            direct.nearest = shape.w != 0.0;
            at = at + 4u;
        }
        direct.p = vec2<f32>(q.x * device.x + q.z * device.y + t.x, q.y * device.x + q.w * device.y + t.y);
        // An upright image is measured from the corner of its box, which stays
        // the same when the box moves.
        if ((flags & (CORNER | IMAGE_FILL)) != 0u && all(v.m == vec4<f32>(1.0, 0.0, 0.0, 1.0))) {
            var corner = direct.source.xy;
            if (at != NONE) {
                corner = data(at).xy;
            }
            direct.p = corner + q.xw * local;
        }
    }
    var color = vec4<u32>(0u);
    var other = vec4<u32>(0u);
    var fill = vec4<u32>(0u);
    // One loop, so that FXC sees one use of the sampler and gradient code.
    for (var n = 0; n < 3; n = n + 1) {
        var record = v.ids.y;
        var inline_color = v.color;
        var sampled = kind == KIND_IMAGE;
        if (n < 2) {
            if (n >= paints) {
                continue;
            }
            if (sides.first >= 0) {
                var side = sides.first;
                if (n == 1) {
                    side = sides.second;
                }
                record = index_of(v.q[side]);
            }
        } else {
            if ((flags & FILL) == 0u) {
                continue;
            }
            record = index_of(extra.z);
            sampled = (flags & IMAGE_FILL) != 0u;
        }
        let c = paint_color(record, device, inline_color, sampled, direct);
        if (n == 0) {
            color = c;
        } else if (n == 1) {
            other = c;
        } else {
            fill = c;
        }
    }

    if (kind == KIND_GLYPH || kind == KIND_GLYPH_AFFINE) {
        return glyph_pixel(v, texel, color, byte(clip));
    }
    if (kind == KIND_SHADOW) {
        // shadow.rs: `cover.x` is what casts the shadow, `cover.y` its spread
        // and blurred shape.
        let inset = (flags & INSET) != 0u;
        var area = 0.0;
        if ((flags & HARD) != 0u) {
            let overlap = min(cover.x, cover.y);
            area = select(cover.y, cover.x, inset) - overlap;
        } else {
            var m8 = f32(byte(cover.y));
            var side = 1.0 - cover.x;
            if (inset) {
                m8 = 255.0 - m8;
                side = cover.x;
            }
            area = m8 / 255.0 * side;
        }
        return solid_pixel(scale_px(bytes(v.color), byte(max(area, 0.0) * clip)));
    }
    if (kind == KIND_IMAGE) {
        let faded = scale_px(color, u32(v.color.w));
        return solid_pixel(scale_px(faded, byte(cover.x * clip)));
    }
    if (kind != KIND_BORDER) {
        return solid_pixel(scale_px(color, byte(cover.x * clip)));
    }
    if (sides.second >= 0 && sides.weight != 1.0) {
        let a = to_unorm(color);
        let b = to_unorm(other);
        color = pack_premul(b + (a - b) * sides.weight);
    }
    if ((flags & ONE_BRUSH) == 0u && sides.first < 0) {
        color = vec4<u32>(0u);
    }
    if ((flags & FILL) == 0u) {
        return solid_pixel(scale_px(color, byte(ring)));
    }
    // The ring and the interior are disjoint areas: average their colors
    // before covering the pixel once.
    let bg = scale_px(fill, opacity);
    let over = color + scale_px(bg, 255u - color.w);
    var t = 0.0;
    if (outside > 0.0) {
        t = ring / outside;
    }
    let mixed = mix(to_unorm(bg), to_unorm(over), t) * outside;
    return solid_pixel(pack_premul(mixed));
}
