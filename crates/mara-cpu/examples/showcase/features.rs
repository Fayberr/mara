use super::{application, art::*};
use mara_scene::*;
use mara_types::{Affine, Color, Corners, Homography, Insets, Point, Transform3d};
use std::sync::Arc;

pub fn scenes() -> [(&'static str, Scene); 14] {
    [
        ("rounded-rects", shapes()),
        ("borders", borders()),
        ("gradients", gradients()),
        ("shadows", shadows()),
        ("blur", blur()),
        ("glass", glass()),
        ("masks", masks()),
        ("projection", projection()),
        ("text", text()),
        ("images", images()),
        ("paths", paths()),
        ("blend-modes", blends()),
        ("layer-filters", filters()),
        ("shaders", shaders()),
    ]
}

fn base(title: &str) -> Scene {
    let mut scene = Scene::new((760, 440), DARK);
    heading(&mut scene, title);
    scene
}

fn shapes() -> Scene {
    let mut s = base("ROUNDED RECTANGLES");
    for (i, label_text) in ["CIRCLE ARC", "SQUIRCLE", "ASYMMETRIC"]
        .into_iter()
        .enumerate()
    {
        let x = 33.25 + i as f32 * 244.0;
        let r = rect(x, 109.75, 204.0, 237.0);
        let shape = match i {
            0 => Shape::rounded(r, 54.0),
            1 => Shape::new(r, Corners::from(54.0), 1.0),
            _ => Shape::new(r, Corners::new(19.0, 70.0, 35.0, 90.0), 0.6),
        };
        fill(
            &mut s,
            shape,
            gradient(
                r.origin(),
                Point::new(r.right(), r.bottom()),
                [Color::hex(0x9fe0cb), Color::hex(0x4c7ea2)],
            ),
        );
        label(&mut s, x + 7.0, 387.0, 13.0, label_text, MUTED);
    }
    s
}

fn borders() -> Scene {
    let mut s = base("BORDERS");
    for (i, style) in [BorderStyle::Solid, BorderStyle::Dashed, BorderStyle::Dotted]
        .into_iter()
        .enumerate()
    {
        let x = 36.0 + i as f32 * 241.0;
        let r = rect(x, 121.0, 204.0, 205.0);
        let shape = Shape::rounded(r, Corners::new(33.0, 53.0, 28.0, 43.0));
        fill(&mut s, shape, Color::hex(0x282f43));
        let widths = if i == 0 {
            Insets::new(7.0, 17.0, 25.0, 11.0)
        } else {
            Insets::from(9.0)
        };
        let mut border = BorderOp::new(shape, widths, JADE);
        border.brushes[1] = Color::hex(0xadbedf).into();
        border.brushes[2] = Color::hex(0xe4a2bd).into();
        border.brushes[3] = Color::hex(0xf0cd9d).into();
        border.style = style;
        s.push(Op::Border(border));
        label(
            &mut s,
            x,
            372.0,
            13.0,
            ["UNEQUAL SIDES", "DASHED", "DOTTED"][i],
            MUTED,
        );
    }
    s
}

fn gradients() -> Scene {
    let mut s = base("GRADIENTS");
    let r = rect(35.0, 91.0, 690.0, 60.0);
    let dark = gradient(
        r.origin(),
        Point::new(r.right(), r.y),
        [Color::hex(0x070b12), Color::hex(0x151d27)],
    );
    fill(&mut s, Shape::rounded(r, 11.0), dark);
    let r = rect(35.0, 171.0, 690.0, 58.0);
    fill(
        &mut s,
        Shape::rounded(r, 11.0),
        Brush::Linear(Arc::new(LinearGradient::new(
            r.origin(),
            Point::new(r.right(), r.y),
            [
                GradientStop::new(0.0, Color::hex(0x629fa9)),
                GradientStop::new(0.52, Color::hex(0x9cdbcb)),
                GradientStop::new(0.52, Color::hex(0xdcb0bd)),
                GradientStop::new(1.0, Color::hex(0x655482).with_alpha(0.12)),
            ],
        ))),
    );
    let mut radial = RadialGradient::new(
        Point::new(190.0, 318.0),
        170.0,
        [
            GradientStop::new(0.0, Color::hex(0xf9c885)),
            GradientStop::new(0.56, Color::hex(0xba6a90)),
            GradientStop::new(1.0, Color::hex(0x293d76)),
        ],
    );
    radial.space = ColorSpace::Oklch;
    fill(
        &mut s,
        round(35.0, 250.0, 325.0, 150.0, 14.0),
        Brush::Radial(Arc::new(radial)),
    );
    let conic = ConicGradient::new(
        Point::new(550.0, 325.0),
        0.0,
        [
            GradientStop::new(0.0, JADE),
            GradientStop::new(0.32, Color::hex(0x566ca1)),
            GradientStop::new(0.57, Color::hex(0xda96b6)),
            GradientStop::new(1.0, JADE),
        ],
    );
    fill(
        &mut s,
        round(385.0, 250.0, 340.0, 150.0, 14.0),
        Brush::Conic(Arc::new(conic)),
    );
    s
}

fn shadows() -> Scene {
    let mut s = base("BOX SHADOWS");
    let r = rect(43.0, 128.0, 307.0, 231.0);
    let shape = squircle(r, 32.0);
    let mut ambient = ShadowOp::new(
        shape,
        Color::hex(0x031120).with_alpha(0.72),
        Point::new(5.0, 15.0),
        34.0,
    );
    ambient.spread = 12.0;
    s.push(Op::Shadow(ambient));
    shadow(&mut s, shape, 0.6, 12.0, 4.0);
    fill(
        &mut s,
        shape,
        vertical(
            r,
            Color::hex(0x7499a8).with_alpha(0.62),
            Color::hex(0x3e6074).with_alpha(0.65),
        ),
    );
    label(&mut s, r.x + 23.0, 177.0, 19.0, "OUTER", INK);
    let r = rect(410.0, 128.0, 307.0, 231.0);
    let shape = squircle(r, 32.0);
    fill(&mut s, shape, Color::hex(0x4f798a));
    let mut inset = ShadowOp::new(
        shape,
        Color::hex(0x15243a).with_alpha(0.88),
        Point::new(3.0, 9.0),
        33.0,
    );
    inset.spread = 11.0;
    inset.inset = true;
    s.push(Op::Shadow(inset));
    stroke(&mut s, shape, 1.0, INK.with_alpha(0.3));
    label(&mut s, r.x + 23.0, 177.0, 19.0, "INSET", INK);
    s
}

fn blur() -> Scene {
    let mut s = base("BACKDROP BLUR");
    put_image(
        &mut s,
        wallpaper((690, 305)),
        round(35.0, 81.0, 690.0, 305.0, 16.0),
    );
    for (i, sigma) in [0.0, 4.0, 12.0, 40.0].into_iter().enumerate() {
        let x = 56.0 + i as f32 * 165.0;
        for j in 0..15 {
            fill(
                &mut s,
                rect(x + j as f32 * 9.0, 104.0, 5.0, 246.0),
                INK.with_alpha(0.24),
            );
        }
        let shape = round(x, 124.0, 148.0, 210.0, 11.0);
        let mut backdrop = Backdrop::new(shape);
        backdrop.filters = Arc::from([Filter::Blur(sigma)]);
        let mut l = Layer::new(shape.rect);
        l.backdrop = Some(Arc::new(backdrop));
        s.push_layer(l).pop_layer();
        stroke(&mut s, shape, 1.0, INK.with_alpha(0.42));
        label(
            &mut s,
            x + 6.0,
            414.0,
            12.0,
            ["SIGMA 0", "SIGMA 4", "SIGMA 12", "SIGMA 40"][i],
            MUTED,
        );
    }
    s
}

fn glass() -> Scene {
    let mut s = base("REFRACTIVE GLASS");
    put_image(
        &mut s,
        wallpaper((698, 323)),
        round(31.0, 83.0, 698.0, 323.0, 15.0),
    );
    for i in 0..31 {
        fill(
            &mut s,
            rect(49.0 + i as f32 * 22.0, 108.0, 2.0, 275.0),
            INK.with_alpha(0.29),
        );
    }
    for i in 0..11 {
        fill(
            &mut s,
            rect(49.0, 115.0 + i as f32 * 25.0, 660.0, 1.5),
            INK.with_alpha(0.36),
        );
    }
    let shape = Shape::rounded(
        rect(86.0, 130.0, 410.0, 230.0),
        Corners::new(8.0, 14.0, 26.0, 42.0),
    );
    shadow(&mut s, shape, 0.24, 23.0, 8.0);
    application::glass(&mut s, shape, 0.7, 23.0);
    fill(&mut s, shape, Color::hex(0x829ebb).with_alpha(0.12));
    let shape = round(425.0, 166.0, 250.0, 158.0, 79.0);
    shadow(&mut s, shape, 0.33, 18.0, 7.0);
    application::glass(&mut s, shape, 1.0, 18.0);
    label(&mut s, 119.0, 197.0, 20.0, "AIR TO GLASS", INK);
    label(&mut s, 466.0, 228.0, 13.0, "DOUBLE LENS", INK);
    s
}

fn masks() -> Scene {
    let mut s = base("ALPHA AND LUMINANCE MASKS");
    let image = wallpaper((680, 280));
    for (i, mode) in [MaskMode::Alpha, MaskMode::Luminance]
        .into_iter()
        .enumerate()
    {
        let r = rect(32.0 + i as f32 * 359.0, 107.0, 336.0, 260.0);
        let shape = squircle(r, 31.0);
        stroke(&mut s, shape, 1.0, INK.with_alpha(0.38));
        let mut layer = Layer::new(r);
        layer.clip = Some(Clip::Shape(shape));
        layer.opacity = 0.93;
        let transparent = if i == 0 {
            Color::WHITE.with_alpha(0.0)
        } else {
            Color::BLACK
        };
        let mut radial = RadialGradient::new(
            r.center(),
            158.0,
            [
                GradientStop::new(0.0, Color::WHITE),
                GradientStop::new(0.53, Color::WHITE),
                GradientStop::new(1.0, transparent),
            ],
        );
        if i == 1 {
            radial.extend = ExtendMode::Reflect;
        }
        layer.mask = Some(Mask::new(Brush::Radial(Arc::new(radial)), mode));
        s.push_layer(layer);
        put_image(&mut s, image.clone(), r);
        fill(
            &mut s,
            round(r.x + 89.0, 157.0, 155.0, 152.0, 33.0),
            JADE.with_alpha(0.34),
        );
        fill(
            &mut s,
            round(r.x + 134.0, 176.0, 111.0, 113.0, 33.0),
            INK.with_alpha(0.32),
        );
        s.pop_layer();
        label(
            &mut s,
            r.x + 9.0,
            401.0,
            12.0,
            ["ALPHA / GROUP OPACITY", "LUMINANCE / SHAPE CLIP"][i],
            MUTED,
        );
    }
    s
}

fn projection() -> Scene {
    let mut s = base("PERSPECTIVE PROJECTION");
    let image = wallpaper((620, 280));
    for (i, angle) in [-0.48, 0.36, 0.63].into_iter().enumerate() {
        let r = rect(-114.0, -122.0, 228.0, 244.0);
        let mut layer = Layer::new(r);
        let pose = Transform3d::new()
            .rotate_y(angle)
            .rotate_x(-0.2)
            .rotate_z([-0.12, 0.05, 0.16][i])
            .translate(0.0, 0.0, -22.0)
            .perspective(525.0)
            .to_homography();
        layer.projection =
            Some(Homography::from(Affine::translate(142.0 + i as f32 * 236.0, 242.0)) * pose);
        s.push_layer(layer);
        put_image(&mut s, image.clone(), Shape::rounded(r, 16.0));
        stroke(&mut s, Shape::rounded(r, 16.0), 1.5, INK.with_alpha(0.45));
        for j in 0..10 {
            fill(
                &mut s,
                rect(-101.0, -94.0 + j as f32 * 20.0, 202.0, 1.0),
                JADE.with_alpha(0.48),
            );
        }
        label(&mut s, -93.0, 84.0, 14.0, "TIDELINE", INK);
        s.pop_layer();
    }
    s
}

fn text() -> Scene {
    let mut s = base("GLYPH RASTERS");
    let light = round(34.0, 91.0, 692.0, 106.0, 13.0);
    fill(&mut s, light, Color::hex(0xe7ecf2));
    label(
        &mut s,
        60.25,
        155.0,
        26.0,
        "LCD COVERAGE",
        Color::hex(0x202c3d),
    );
    label(
        &mut s,
        485.0,
        151.0,
        13.0,
        "QUARTER PIXEL",
        Color::hex(0x41556a),
    );
    let r = rect(34.0, 218.0, 692.0, 91.0);
    let shape = Shape::rounded(r, 13.0);
    stroke(&mut s, shape, 1.0, INK.with_alpha(0.29));
    let mut layer = Layer::new(r);
    layer.opacity = 0.91;
    s.push_layer(layer);
    label(
        &mut s,
        60.0,
        274.0,
        26.0,
        "GRAY COVERAGE",
        gradient(
            r.origin(),
            Point::new(r.right(), r.y),
            [JADE, Color::hex(0xe6a6c5)],
        ),
    );
    s.pop_layer();
    label(&mut s, 60.0, 383.0, 29.0, "◆ COLOR BITMAP", INK);
    s
}

fn images() -> Scene {
    let mut s = base("IMAGE SAMPLING");
    let pixels: Vec<_> = (0..256)
        .map(|i| {
            let (x, y) = (i % 16, i / 16);
            let color = match (x / 4 + y / 4) % 4 {
                0 => JADE,
                1 => Color::hex(0xa6a7db),
                2 => Color::hex(0xebafc9),
                _ => Color::hex(0x385372),
            };
            color
                .with_alpha(if (x - 8_i32).abs() + (y - 8_i32).abs() <= 10 {
                    1.0
                } else {
                    0.3
                })
                .to_premul_bgra8()
        })
        .collect();
    let image = Image::new(ImageId(0x170), (16, 16), 1, pixels);
    for (i, sampling) in [Sampling::Nearest, Sampling::Linear]
        .into_iter()
        .enumerate()
    {
        let shape = round(31.0 + i as f32 * 239.0, 109.0, 214.0, 235.0, 17.0);
        let mut op = ImageOp::new(image.clone(), shape);
        op.quality = sampling;
        op.src = Some(rect(1.0, 3.0, 14.0, 11.0));
        s.push(Op::Image(op));
        stroke(&mut s, shape, 1.0, INK.with_alpha(0.25));
        label(
            &mut s,
            shape.rect.x,
            383.0,
            14.0,
            ["NEAREST / CROP", "BILINEAR / CROP"][i],
            MUTED,
        );
    }
    let mut pattern = ImagePattern::new(wallpaper((256, 200)));
    pattern.transform = Affine::translate(510.0, 109.0) * Affine::scale(0.135, 0.135);
    pattern.extend_x = ExtendMode::Reflect;
    pattern.extend_y = ExtendMode::Repeat;
    fill(
        &mut s,
        round(510.0, 109.0, 219.0, 235.0, 17.0),
        Brush::Image(Arc::new(pattern)),
    );
    label(&mut s, 510.0, 383.0, 14.0, "MIP / PATTERN", MUTED);
    s
}

fn paths() -> Scene {
    let mut s = base("PATHS AND PATH CLIPS");
    let path = Path::from_svg("M181 93 C247 93 316 144 316 221 C316 293 249 358 181 358 C112 358 47 296 47 221 C47 145 113 93 181 93 Z M162 151 Q214 145 215 204 Q262 247 218 290 Q159 315 131 256 Q85 210 162 151 Z").expect("gallery path");
    let path = Arc::new(path);
    let mut layer = Layer::new(rect(31.0, 88.0, 310.0, 278.0));
    layer.clip = Some(Clip::Path(Arc::clone(&path), FillRule::EvenOdd));
    s.push_layer(layer);
    put_image(
        &mut s,
        wallpaper((310, 278)),
        rect(31.0, 88.0, 310.0, 278.0),
    );
    s.pop_layer();
    let mut style = Stroke::new(2.5);
    style.cap = LineCap::Round;
    style.join = LineJoin::Round;
    style.dashes = Arc::from([7.0, 5.0]);
    s.push(Op::Path(PathOp::new(
        path,
        PathPaint::Stroke(style.clone()),
        JADE,
    )));
    let path = Path::from_svg("M391 294 C465 340 493 98 539 102 Q616 96 698 278 M392 230 C484 190 527 360 604 298 Q675 245 707 152").expect("gallery path");
    style.width = 4.0;
    style.dashes = Arc::from([12.0, 7.0, 2.0, 7.0]);
    style.dash_offset = 8.0;
    let brush = gradient(
        Point::new(410.0, 0.0),
        Point::new(680.0, 0.0),
        [Color::hex(0xe6a1a7), JADE],
    );
    s.push(Op::Path(PathOp::new(path, PathPaint::Stroke(style), brush)));
    s
}

fn blends() -> Scene {
    use BlendMode::*;
    use mara_types::Color;
    let mut s = Scene::new((800, 700), DARK);
    heading(&mut s, "CSS BLEND MODES");
    let modes = [
        (Normal, "NORMAL"),
        (Multiply, "MULTIPLY"),
        (Screen, "SCREEN"),
        (Overlay, "OVERLAY"),
        (Darken, "DARKEN"),
        (Lighten, "LIGHTEN"),
        (ColorDodge, "COLOR DODGE"),
        (ColorBurn, "COLOR BURN"),
        (HardLight, "HARD LIGHT"),
        (SoftLight, "SOFT LIGHT"),
        (Difference, "DIFFERENCE"),
        (Exclusion, "EXCLUSION"),
        (Hue, "HUE"),
        (Saturation, "SATURATION"),
        (BlendMode::Color, "COLOR"),
        (Luminosity, "LUMINOSITY"),
    ];
    for (i, (mode, name)) in modes.into_iter().enumerate() {
        let x = 30.0 + (i % 4) as f32 * 187.0;
        let y = 81.0 + (i / 4) as f32 * 149.0;
        let r = rect(x, y, 177.0, 113.0);
        fill(
            &mut s,
            Shape::rounded(r, 12.0),
            vertical(r, Color::hex(0x323751), Color::hex(0x1d2541)),
        );
        fill(
            &mut s,
            round(x + 33.0, y + 15.0, 82.0, 82.0, 41.0),
            Color::hex(0x7dc5c6),
        );
        let mut layer = Layer::new(r);
        layer.blend = mode;
        s.push_layer(layer);
        fill(
            &mut s,
            round(x + 64.0, y + 15.0, 82.0, 82.0, 41.0),
            Color::hex(0xd58abb),
        );
        s.pop_layer();
        label(&mut s, x + 2.0, y + 134.0, 10.0, name, MUTED);
    }
    s
}

fn filters() -> Scene {
    let mut s = base("LAYER FILTERS");
    let image = wallpaper((720, 340));
    let suites: [(&str, &[Filter]); 6] = [
        ("BRIGHTNESS", &[Filter::Brightness(1.37)]),
        ("CONTRAST", &[Filter::Contrast(1.8)]),
        (
            "HUE / SATURATION",
            &[Filter::HueRotate(0.9), Filter::Saturate(1.7)],
        ),
        ("GRAYSCALE", &[Filter::Grayscale(1.0)]),
        ("INVERT", &[Filter::Invert(0.85)]),
        (
            "DROP SHADOW",
            &[Filter::DropShadow {
                offset: Point::new(0.0, 9.0),
                blur: 7.0,
                color: JADE.with_alpha(0.55),
            }],
        ),
    ];
    for (i, (name, filters)) in suites.into_iter().enumerate() {
        let x = 31.0 + (i % 3) as f32 * 238.0;
        let y = 79.0 + (i / 3) as f32 * 164.0;
        let mut layer = Layer::new(rect(x, y, 221.0, 145.0));
        layer.filters = Arc::from(filters);
        s.push_layer(layer);
        let image_box = if i == 5 {
            round(x + 24.0, y + 9.0, 174.0, 92.0, 13.0)
        } else {
            round(x + 6.0, y + 4.0, 211.0, 112.0, 13.0)
        };
        put_image(&mut s, image.clone(), image_box);
        s.pop_layer();
        label(&mut s, x + 6.0, y + 148.0, 11.0, name, MUTED);
    }
    s
}

fn shaders() -> Scene {
    let mut s = base("CPU SHADERS");
    let shape = round(34.0, 100.0, 330.0, 284.0, 21.0);
    let mut shader = ShaderEffect::new("", [23, 3]);
    shader.cpu = Some(|p| {
        let uv = Point::new(p.position.x - p.bounds.x, p.position.y - p.bounds.y);
        let frequency = f32::from(p.uniforms[0]);
        let line = (uv.x / frequency + (uv.y / 34.0).sin()).cos();
        let wave = (uv.y / frequency * 1.1 + (uv.x / 47.0).cos()).cos();
        let val = (line * wave * 6.0).sin() * 0.5 + 0.5;
        let r = uv.x / (p.bounds.width + f32::from(p.uniforms[1]));
        Color::hex(0x274569).mix(Color::hex(0x91ddcd), val * 0.43 + r * 0.32)
    });
    s.push(Op::Shader(ShaderOp::new(shape, shader)));
    let background = round(391.0, 100.0, 335.0, 284.0, 21.0);
    put_image(&mut s, wallpaper((335, 284)), background);
    let shape = round(422.0, 125.0, 274.0, 233.0, 14.0);
    let mut shader = ShaderEffect::new("", [12]);
    shader.cpu = Some(|p| {
        let Some(backdrop) = p.backdrop else {
            return Color::TRANSPARENT;
        };
        let u = (p.position.x - p.bounds.x) / p.bounds.width;
        let v = (p.position.y - p.bounds.y) / p.bounds.height;
        let shift = ((v * 32.0).round() / 32.0 * 20.0).sin() * f32::from(p.uniforms[0]);
        let q = Point::new(p.position.x + shift, p.position.y);
        let c = backdrop(q);
        let r = backdrop(Point::new(q.x + 3.0, q.y)).r;
        Color::new(r, c.g * (0.82 + u * 0.18), c.b, c.a)
    });
    let mut effect = Backdrop::new(shape);
    effect.shader = Some(shader);
    effect.filters = Arc::from([Filter::Saturate(1.4)]);
    let mut layer = Layer::new(shape.rect);
    layer.backdrop = Some(Arc::new(effect));
    s.push_layer(layer).pop_layer();
    stroke(&mut s, shape, 1.0, INK.with_alpha(0.4));
    s
}
