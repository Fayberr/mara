use crate::{Effect, EffectPixel};
use mara_types::{Color, Point};

/// A soft relief: the alpha of the element is its height, and light falls on it from afar.
///
/// `height` is how far the element rises from the ground, as `surfaceScale` in SVG; below 0 it
/// is pressed in. `soft` is how wide its edges slope, as the sigma of a blur, and can be moved
/// between 0 and the value given here. The light comes from `angle`, in degrees clockwise from
/// the right, and stands `elevation` degrees above the surface.
///
/// `diffuse` is the light that colors take on, `shine` that of the highlight, `sharpness` how
/// small the highlight is, and `color` that of the light. With what it starts with, flat parts
/// keep their colors.
///
/// Each pixel looks at all others in three times `soft`, so the cost grows with its square.
pub fn relief(height: f32, soft: f32) -> Effect {
    lit(
        height,
        soft,
        "vec3<f32>(
            cos(radians(params.angle)) * cos(radians(params.elevation)),
            sin(radians(params.angle)) * cos(radians(params.elevation)),
            sin(radians(params.elevation)),
        )",
    )
    .param("angle", 225.0)
    .param("elevation", 45.0)
    .param("diffuse", std::f32::consts::SQRT_2)
    .cpu(|at| {
        let (turn, up) = (at.number("angle"), at.number("elevation"));
        let (turn, up) = (turn.to_radians(), up.to_radians());
        let light = [turn.cos() * up.cos(), turn.sin() * up.cos(), up.sin()];
        paint(at, |_| light)
    })
}

/// As [`relief`], with a lamp over the element in place of the light from afar.
///
/// It hangs over the point `light`, measured from the corner of the element, `above` pixels
/// high. Move `light` to let it follow something.
pub fn lamp(height: f32, soft: f32, above: f32) -> Effect {
    lit(
        height,
        soft,
        "normalize(vec3<f32>(params.light - at.pos, max(params.above - rise, 0.001)))",
    )
    .param("light", Point::ZERO)
    .param("above", above)
    .param("diffuse", 1.0)
    .cpu(|at| {
        let (light, above) = (at.point("light"), at.number("above"));
        paint(at, |rise| {
            let up = (above - rise).max(0.001);
            unit([light.x - at.pos.x, light.y - at.pos.y, up])
        })
    })
}

/// What both have in common. `toward` is the direction to the light, in WGSL.
fn lit(height: f32, soft: f32, toward: &str) -> Effect {
    Effect::new(format!(
        "fn bell(i: f32, sigma: f32) -> f32 {{
            return exp(-0.5 * i * i / (sigma * sigma));
        }}

        fn paint(at: Place) -> vec4<f32> {{
            let color = picture(at.pos);
            if (color.w <= 0.0) {{
                return color;
            }}
            let across = pixel_step(vec2<f32>(1.0, 0.0));
            let down = pixel_step(vec2<f32>(0.0, 1.0));
            let area = across.x * down.y - across.y * down.x;
            // The slope of the alpha as SVG measures it, blurred in the same go. Wider steps
            // where it would be too many.
            let blur = max(params.soft, 0.0) / sqrt(abs(area));
            let wide = max(blur / 6.0, 1.0);
            let sigma = max(blur / wide, 0.1);
            let steps = i32(ceil(sigma * 3.0)) + 1;
            var slope = vec2<f32>(0.0);
            var rise = 0.0;
            var total = 0.0;
            for (var y = -steps; y <= steps; y = y + 1) {{
                let v = f32(y);
                let v0 = bell(v - 1.0, sigma);
                let v1 = bell(v, sigma);
                let v2 = bell(v + 1.0, sigma);
                for (var x = -steps; x <= steps; x = x + 1) {{
                    let u = f32(x);
                    let u0 = bell(u - 1.0, sigma);
                    let u1 = bell(u, sigma);
                    let u2 = bell(u + 1.0, sigma);
                    let alpha = picture(at.pos + pixel_step(vec2<f32>(u, v) * wide)).w;
                    let sobel = vec2<f32>(
                        (u0 - u2) * (v0 + 2.0 * v1 + v2),
                        (u0 + 2.0 * u1 + u2) * (v0 - v2),
                    );
                    slope = slope + sobel * alpha;
                    rise = rise + u1 * v1 * alpha;
                    total = total + u1 * v1;
                }}
            }}
            rise = rise / total * params.height;
            slope = slope / (total * 4.0 * wide * area) * params.height;
            // From pixels of the screen to the measure of the element.
            slope = vec2<f32>(
                down.y * slope.x - across.y * slope.y,
                across.x * slope.y - down.x * slope.x,
            );
            let normal = normalize(vec3<f32>(-slope, 1.0));
            let light = {toward};
            let half_way = normalize(light + vec3<f32>(0.0, 0.0, 1.0));
            let diffuse = max(dot(normal, light), 0.0) * params.diffuse;
            let glint = pow(max(dot(normal, half_way), 0.0001), params.sharpness);
            let shine = clamp(params.color.xyz * (params.shine * glint), vec3<f32>(0.0), vec3<f32>(1.0));
            let cover = max(max(shine.x, shine.y), shine.z);
            let base = min(color.xyz * params.color.xyz * diffuse, vec3<f32>(1.0));
            let result = vec4<f32>(base * (1.0 - cover) + shine, color.w);
            return blend(color, result, params.color.w);
        }}"
    ))
    .param("height", height)
    .param("soft", soft)
    .param("shine", 0.5)
    .param("sharpness", 40.0)
    .param("color", Color::WHITE)
    .reach(soft.max(0.0) * 3.0 + 2.0)
}

fn unit([x, y, z]: [f32; 3]) -> [f32; 3] {
    let long = (x * x + y * y + z * z).sqrt();
    [x / long, y / long, z / long]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The most steps to one side, with one more on each end for the slope.
const MOST: usize = 19;

fn paint(at: &EffectPixel<'_>, toward: impl Fn(f32) -> [f32; 3]) -> Color {
    let color = at.picture(at.pos);
    if color.a <= 0.0 {
        return color;
    }
    let (across, down) = (at.pixel_step(1.0, 0.0), at.pixel_step(0.0, 1.0));
    let area = across.x * down.y - across.y * down.x;
    let blur = at.number("soft").max(0.0) / area.abs().sqrt();
    let wide = (blur / 6.0).max(1.0);
    let sigma = (blur / wide).max(0.1);
    let steps = ((sigma * 3.0).ceil() as usize + 1).min(MOST);
    // How much a step counts for the height, for the slope in its direction and across it.
    let mut weights = [(0.0, 0.0, 0.0); 2 * MOST + 1];
    let weights = &mut weights[..2 * steps + 1];
    for (i, weight) in weights.iter_mut().enumerate() {
        let bell = |i: f32| (-0.5 * i * i / (sigma * sigma)).exp();
        let i = i as f32 - steps as f32;
        let (before, here, after) = (bell(i - 1.0), bell(i), bell(i + 1.0));
        *weight = (here, before - after, before + 2.0 * here + after);
    }
    let (mut slope, mut rise, mut total) = ((0.0, 0.0), 0.0, 0.0);
    for (y, v) in weights.iter().enumerate() {
        for (x, u) in weights.iter().enumerate() {
            let (x, y) = (x as f32 - steps as f32, y as f32 - steps as f32);
            let step = at.pixel_step(x * wide, y * wide);
            let beside = Point::new(at.pos.x + step.x, at.pos.y + step.y);
            let alpha = at.picture(beside).a;
            slope.0 += u.1 * v.2 * alpha;
            slope.1 += u.2 * v.1 * alpha;
            rise += u.0 * v.0 * alpha;
            total += u.0 * v.0;
        }
    }
    let height = at.number("height");
    let part = height / (total * 4.0 * wide * area);
    let (x, y) = (slope.0 * part, slope.1 * part);
    let normal = unit([across.y * y - down.y * x, down.x * x - across.x * y, 1.0]);
    let light = toward(rise / total * height);
    let half_way = unit([light[0], light[1], light[2] + 1.0]);
    let diffuse = dot(normal, light).max(0.0) * at.number("diffuse");
    let glint = dot(normal, half_way)
        .max(0.0001)
        .powf(at.number("sharpness"));
    let tint = at.color("color");
    let glint = glint * at.number("shine");
    let shine = [tint.r, tint.g, tint.b].map(|c| (c * glint).clamp(0.0, 1.0));
    let cover = shine[0].max(shine[1]).max(shine[2]);
    let mix =
        |own: f32, tint: f32, shine: f32| (own * tint * diffuse).min(1.0) * (1.0 - cover) + shine;
    let result = Color::new(
        mix(color.r, tint.r, shine[0]),
        mix(color.g, tint.g, shine[1]),
        mix(color.b, tint.b, shine[2]),
        color.a,
    );
    mara_scene::effect::blend(color, result, tint.a)
}
