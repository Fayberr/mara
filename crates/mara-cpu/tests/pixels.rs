use mara_cpu::{CpuRenderer, Target};
use mara_scene::*;
use mara_types::{Affine, Color, Corners, Insets, IntRect, Point, Rect, Transform3d};
use std::sync::Arc;

#[derive(Default)]
struct Font {
    requests: Vec<GlyphKey>,
}

impl GlyphSource for Font {
    fn rasterize(&mut self, key: &GlyphKey) -> Option<GlyphBitmap> {
        self.requests.push(key.clone());
        let (format, data) = match key.glyph {
            2 => (GlyphFormat::Bgra, [30, 60, 120, 128].repeat(4)),
            _ if key.mode == GlyphMode::Lcd => (GlyphFormat::Lcd, [255, 128, 0].repeat(4)),
            _ => (GlyphFormat::A8, vec![128, 255, 0, 255]),
        };
        Some(GlyphBitmap {
            left: 0,
            top: 2,
            width: 2,
            height: 2,
            format,
            data,
        })
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h)
}

fn fill(scene: &mut Scene, shape: impl Into<Shape>, brush: impl Into<Brush>) {
    scene.push(Op::Rect(RectOp::new(shape, brush)));
}

fn render(scene: &Scene) -> Vec<u32> {
    let (w, h) = scene.size;
    let mut buffer = vec![0; w as usize * h as usize];
    CpuRenderer::new().render(
        scene,
        &Damage::Full,
        &mut Font::default(),
        &mut Target::new(&mut buffer, w, h),
    );
    buffer
}

fn px(buf: &[u32], width: usize, x: usize, y: usize) -> u32 {
    buf[y * width + x]
}

fn a(p: u32) -> u8 {
    (p >> 24) as u8
}
fn r(p: u32) -> u8 {
    (p >> 16) as u8
}
fn g(p: u32) -> u8 {
    (p >> 8) as u8
}
fn b(p: u32) -> u8 {
    p as u8
}

#[test]
fn target_stride_damage_and_thin_rect_coverage() {
    let mut s = Scene::new((10, 4), Color::TRANSPARENT);
    fill(&mut s, rect(1.25, 0.25, 0.5, 1.5), Color::WHITE);
    let mut p = [0x12345678; 4 * 13];
    let damage = [IntRect::new(0, 0, 2, 4), IntRect::new(1, 0, 2, 2)];
    let mut renderer = CpuRenderer::new();
    renderer.render_rects(
        &s,
        &damage,
        &mut Font::default(),
        &mut Target::with_stride(&mut p, 10, 4, 13),
    );
    assert_eq!(p[1], 0x60606060);
    assert_eq!(p[14], 0x60606060);
    assert_eq!(p[27], 0);
    assert_eq!(p[3], 0x12345678);
    assert_eq!(p[12], 0x12345678);
    assert_eq!(renderer.memory().peak_scratch_bytes, 0);
}

#[test]
fn rounded_squircle_and_uneven_borders_blend_at_most_once() {
    let mut s = Scene::new((80, 52), Color::TRANSPARENT);
    let shape = Shape::new(
        rect(2.0, 2.0, 76.0, 48.0),
        Corners::new(14.0, 8.0, 19.0, 10.0),
        0.8,
    );
    let red = Color::hex(0xff0000).with_alpha(0.5);
    let blue = Color::hex(0x0000ff).with_alpha(0.5);
    let mut border = BorderOp::new(shape, Insets::new(7.0, 3.0, 10.0, 13.0), red);
    border.brushes[1] = blue.into();
    border.brushes[3] = blue.into();
    s.push(Op::Border(border));
    let p = render(&s);
    assert_eq!(px(&p, 80, 2, 2), 0);
    assert_eq!(px(&p, 80, 40, 4), 0x80800000);
    assert_eq!(px(&p, 80, 76, 25), 0x80000080);
    assert_eq!(px(&p, 80, 40, 25), 0);
    assert!(p.iter().all(|p| a(*p) <= 128));
    assert!(p.iter().any(|p| a(*p) == 128 && b(*p) > 5 && r(*p) > 5));
    assert!(p.iter().any(|p| (1..128).contains(&a(*p))));
}

#[test]
fn dashed_and_dotted_rings_have_rounded_contours_and_gaps() {
    let mut s = Scene::new((160, 56), Color::TRANSPARENT);
    for (x, style) in [(0.0, BorderStyle::Dashed), (80.0, BorderStyle::Dotted)] {
        let shape = Shape::rounded(rect(x + 4.0, 4.0, 72.0, 48.0), 12.0);
        let mut op = BorderOp::new(shape, 6.0, Color::WHITE);
        op.style = style;
        s.push(Op::Border(op));
    }
    let p = render(&s);
    for x in [0, 80] {
        let row: Vec<_> = (x + 17..x + 63).map(|i| a(px(&p, 160, i, 6))).collect();
        assert!(row.contains(&0));
        assert!(row.contains(&255));
        assert_eq!(px(&p, 160, x + 40, 28), 0);
        assert!(p.iter().any(|p| (1..255).contains(&a(*p))));
    }
    let dash_count = (17..63).filter(|x| a(px(&p, 160, *x, 4)) > 200).count();
    let dot_count = (97..143).filter(|x| a(px(&p, 160, *x, 4)) > 200).count();
    assert!(dash_count > dot_count, "{dash_count} {dot_count}");
}

#[test]
fn gradients_fix_hard_stops_premultiply_and_dither_in_device_space() {
    let mut s = Scene::new((64, 32), Color::TRANSPARENT);
    let gradient = LinearGradient::new(
        Point::new(0.5, 0.0),
        Point::new(63.5, 0.0),
        [
            GradientStop::new(0.0, Color::hex(0xff0000).with_alpha(0.0)),
            GradientStop::new(0.5, Color::hex(0x0000ff)),
            GradientStop::new(0.5, Color::hex(0x00ff00)),
            GradientStop::new(1.0, Color::hex(0x00ff00)),
        ],
    );
    fill(
        &mut s,
        rect(0.0, 0.0, 64.0, 8.0),
        Brush::Linear(Arc::new(gradient)),
    );
    let dark = LinearGradient::new(
        Point::ZERO,
        Point::new(64.0, 0.0),
        [
            GradientStop::new(0.0, Color::hex(0x040404)),
            GradientStop::new(1.0, Color::hex(0x070707)),
        ],
    );
    fill(
        &mut s,
        rect(0.0, 8.0, 64.0, 8.0),
        Brush::Linear(Arc::new(dark)),
    );
    let mut radial = RadialGradient::new(
        Point::new(16.5, 23.5),
        10.0,
        [
            GradientStop::new(0.0, Color::hex(0xb72d62)),
            GradientStop::new(1.0, Color::hex(0xe4c566)),
        ],
    );
    radial.space = ColorSpace::Oklch;
    let expected = radial.stops[0]
        .color
        .mix_oklch(radial.stops[1].color, 0.5)
        .to_premul_bgra8();
    fill(
        &mut s,
        rect(0.0, 16.0, 32.0, 16.0),
        Brush::Radial(Arc::new(radial)),
    );
    let mut conic = ConicGradient::new(
        Point::new(48.5, 24.5),
        0.0,
        [
            GradientStop::new(0.0, Color::WHITE),
            GradientStop::new(0.25, Color::BLACK),
        ],
    );
    conic.extend = ExtendMode::Reflect;
    fill(
        &mut s,
        rect(32.0, 16.0, 32.0, 16.0),
        Brush::Conic(Arc::new(conic)),
    );
    let p = render(&s);
    assert_eq!(px(&p, 64, 0, 0), 0);
    assert_eq!(r(px(&p, 64, 15, 0)), 0);
    assert!((120..=124).contains(&a(px(&p, 64, 15, 0))));
    assert_eq!(px(&p, 64, 32, 0), 0xff00ff00);
    assert!((0..64).any(|x| px(&p, 64, x, 8) != px(&p, 64, x, 9)));
    assert!(r(px(&p, 64, 21, 23)).abs_diff(r(expected)) <= 1);
    assert_eq!(px(&p, 64, 54, 24), 0xffffffff);
    assert_eq!(px(&p, 64, 48, 30), 0xff000000);
    assert_eq!(px(&p, 64, 42, 24), 0xffffffff);
}

#[test]
fn shadow_uses_css_sigma_and_clips_both_kinds() {
    let mut s = Scene::new((112, 80), Color::TRANSPARENT);
    let rect = rect(20.0, 10.0, 72.0, 60.0);
    s.push(Op::Shadow(ShadowOp::new(
        Shape::rounded(rect, 5.0),
        Color::BLACK,
        Point::ZERO,
        8.0,
    )));
    let p = render(&s);
    assert_eq!(px(&p, 112, 20, 40), 0);
    assert!((94..=135).contains(&a(px(&p, 112, 19, 40))));
    assert!((29..=54).contains(&a(px(&p, 112, 15, 40))));
    assert_eq!(px(&p, 112, 7, 40), 0);
    let mut s = Scene::new((112, 80), Color::TRANSPARENT);
    let mut shadow = ShadowOp::new(
        Shape::rounded(rect, 5.0),
        Color::BLACK,
        Point::new(3.0, 0.0),
        8.0,
    );
    shadow.inset = true;
    shadow.spread = 2.0;
    s.push(Op::Shadow(shadow));
    let p = render(&s);
    assert_eq!(px(&p, 112, 19, 40), 0);
    assert!(a(px(&p, 112, 20, 40)) > 200);
    assert_eq!(px(&p, 112, 56, 40), 0);
}

#[test]
fn paths_cover_curves_strokes_and_evenodd_clips_with_no_color_surface() {
    let mut s = Scene::new((64, 48), Color::TRANSPARENT);
    let path = Path::from_svg("M2 2H62V46H2Z M14 14H50V34H14Z").expect("valid path");
    let mut clip = Layer::new(rect(0.0, 0.0, 64.0, 48.0));
    clip.clip = Some(Clip::Path(Arc::new(path), FillRule::EvenOdd));
    s.push_layer(clip);
    fill(&mut s, rect(0.0, 0.0, 64.0, 48.0), Color::WHITE);
    s.pop_layer();
    let mut stroke = Stroke::new(4.0);
    stroke.cap = LineCap::Round;
    stroke.join = LineJoin::Bevel;
    stroke.dashes = Arc::from([5.0, 3.0, 2.0]);
    let path = Path::from_svg("M18 22 Q24 17 30 22 T46 22").expect("valid path");
    s.push(Op::Path(PathOp::new(
        path,
        PathPaint::Stroke(stroke),
        Color::hex(0x00d9a8),
    )));
    let mut renderer = CpuRenderer::new();
    let mut p = vec![0; 64 * 48];
    renderer.render(
        &s,
        &Damage::Full,
        &mut Font::default(),
        &mut Target::new(&mut p, 64, 48),
    );
    assert_eq!(renderer.memory().peak_scratch_bytes, 0);
    assert_eq!(px(&p, 64, 4, 4), 0xffffffff);
    assert_eq!(px(&p, 64, 32, 28), 0);
    assert!(g(px(&p, 64, 18, 22)) > 190);
    assert!(p.iter().any(|p| (1..255).contains(&a(*p))));
}

#[test]
fn image_crop_nearest_bilinear_and_mipmap() {
    let mut s = Scene::new((34, 24), Color::TRANSPARENT);
    let small = Image::new(ImageId(1), (3, 1), 0, [0xffff0000, 0xff00ff00, 0x80808080]);
    let mut crop = ImageOp::new(small.clone(), rect(0.0, 0.0, 8.0, 8.0));
    crop.src = Some(rect(1.0, 0.0, 1.0, 1.0));
    crop.quality = Sampling::Nearest;
    s.push(Op::Image(crop));
    let linear = ImageOp::new(small, Shape::rounded(rect(8.0, 0.0, 15.0, 8.0), 3.0));
    s.push(Op::Image(linear));
    let texels: Vec<_> = (0..256)
        .map(|i| {
            if (i % 16 + i / 16) % 2 == 0 {
                0xffffffff
            } else {
                0xff000000
            }
        })
        .collect();
    let tex = Image::new(ImageId(2), (16, 16), 0, texels);
    s.push(Op::Image(ImageOp::new(
        tex.clone(),
        rect(24.0, 1.0, 2.0, 2.0),
    )));
    let mut pattern = ImagePattern::new(tex);
    pattern.transform = Affine::scale(0.125, 0.125);
    pattern.extend_x = ExtendMode::Repeat;
    pattern.extend_y = ExtendMode::Reflect;
    fill(
        &mut s,
        rect(24.0, 6.0, 10.0, 10.0),
        Brush::Image(Arc::new(pattern)),
    );
    let p = render(&s);
    assert_eq!(px(&p, 34, 0, 0), 0xff00ff00);
    assert!(a(px(&p, 34, 8, 0)) < 100);
    assert_eq!(px(&p, 34, 22, 4), 0x80808080);
    assert!((100..=200).contains(&g(px(&p, 34, 13, 4))));
    assert_eq!(px(&p, 34, 24, 1), 0xff808080);
    assert_eq!(px(&p, 34, 31, 13), 0xff808080);
}

#[test]
fn minified_crop_does_not_read_texels_outside_the_crop() {
    let mut texels = vec![0xffff0000; 16 * 16];
    for y in 3..11 {
        texels[y * 16 + 5..y * 16 + 13].fill(0xff00ff00);
    }
    let tex = Image::new(ImageId(15), (16, 16), 1, texels);
    let mut op = ImageOp::new(tex, rect(1.0, 1.0, 2.0, 2.0));
    op.src = Some(rect(5.0, 3.0, 8.0, 8.0));
    let mut s = Scene::new((4, 4), Color::TRANSPARENT);
    s.push(Op::Image(op));
    let p = render(&s);
    assert_eq!(&p[5..7], &[0xff00ff00; 2]);
    assert_eq!(&p[9..11], &[0xff00ff00; 2]);
}

#[test]
fn glyphs_select_modes_once_keep_color_and_correct_coverage() {
    let mut s = Scene::new((24, 16), Color::WHITE);
    let run = GlyphRun::new(
        FontId(1),
        10.0,
        Color::BLACK,
        [
            Glyph::new(1, 2.25, 6.0),
            Glyph::new(2, 6.0, 6.0),
            Glyph::new(1, 10.25, 6.0),
        ],
    );
    s.push(Op::Glyphs(run.clone()));
    let mut gray = run;
    gray.transform = Affine::translate(0.0, 6.0) * Affine::rotate(0.1);
    gray.brush = Brush::Linear(Arc::new(LinearGradient::new(
        Point::ZERO,
        Point::new(18.0, 0.0),
        [
            GradientStop::new(0.0, Color::hex(0x0000ff)),
            GradientStop::new(1.0, Color::hex(0xff0000)),
        ],
    )));
    s.push(Op::Glyphs(gray));
    let mut font = Font::default();
    let mut p = vec![0; 24 * 16];
    let mut renderer = CpuRenderer::new();
    for _ in 0..2 {
        renderer.render(
            &s,
            &Damage::Full,
            &mut font,
            &mut Target::new(&mut p, 24, 16),
        );
    }
    assert_eq!(font.requests.len(), 4);
    assert_eq!(font.requests[0].subpixel_x, 1);
    assert_eq!(font.requests[0].mode, GlyphMode::Lcd);
    assert_eq!(font.requests[2].mode, GlyphMode::Gray);
    let lcd = px(&p, 24, 2, 4);
    assert_eq!(r(lcd), 0);
    assert!(g(lcd) < 126);
    assert_eq!(b(lcd), 255);
    assert_eq!(px(&p, 24, 6, 4), 0xfff7bb9d);
    assert!(
        p[8 * 24..]
            .iter()
            .any(|p| b(*p) > r(*p) + u8::from(r(*p) < 255))
    );
    assert!(p.iter().all(|p| a(*p) == 255));
}

#[test]
fn group_opacity_masks_and_perspective_antialiasing() {
    let mut s = Scene::new((64, 40), Color::TRANSPARENT);
    let mut layer = Layer::new(rect(0.0, 0.0, 28.0, 40.0));
    layer.opacity = 0.5;
    layer.mask = Some(Mask::new(Color::hex(0x808080), MaskMode::Luminance));
    s.push_layer(layer);
    fill(&mut s, rect(0.0, 1.0, 16.0, 30.0), Color::WHITE);
    fill(&mut s, rect(8.0, 1.0, 16.0, 30.0), Color::WHITE);
    s.pop_layer();
    let mut layer = Layer::new(rect(0.0, 0.0, 26.0, 31.0));
    layer.projection = Some(
        Transform3d::new()
            .rotate_y(0.55)
            .rotate_z(0.13)
            .translate(34.8, 6.2, 0.0)
            .perspective(120.0)
            .to_homography(),
    );
    layer.mask = Some(Mask::new(Color::WHITE, MaskMode::Alpha));
    s.push_layer(layer);
    fill(&mut s, rect(0.0, 0.0, 26.0, 31.0), Color::hex(0x44cc99));
    s.pop_layer();
    let p = render(&s);
    assert_eq!(px(&p, 64, 5, 9), 0x1c1c1c1c);
    assert_eq!(px(&p, 64, 10, 9), px(&p, 64, 5, 9));
    assert_eq!(px(&p, 64, 43, 16), 0xff44cc99);
    assert_eq!(px(&p, 64, 27, 16), 0);
    assert!((32..64).any(|x| (4..28).any(|y| (1..255).contains(&a(px(&p, 64, x, y))))));
}

#[test]
fn css_blend_modes_have_reference_rgb_and_keep_opaque_alpha() {
    use BlendMode::*;
    let every = [
        Normal, Multiply, Screen, Overlay, Darken, Lighten, ColorDodge, ColorBurn, HardLight,
        SoftLight, Difference, Exclusion, Hue, Saturation, Color, Luminosity,
    ];
    // CSS Compositing and Blending equations for source (0.8, 0.2, 0.4) and
    // backdrop (0.2, 0.6, 0.8), evaluated independently in straight sRGB.
    let expected = [
        [204, 51, 102],
        [41, 31, 82],
        [214, 173, 224],
        [82, 92, 194],
        [51, 51, 102],
        [204, 153, 204],
        [255, 191, 255],
        [0, 0, 128],
        [173, 61, 163],
        [89, 116, 196],
        [153, 102, 102],
        [173, 143, 143],
        [230, 77, 128],
        [51, 153, 204],
        [230, 77, 128],
        [26, 128, 179],
    ];
    let mut s = Scene::new((16, 1), mara_types::Color::rgb8(51, 153, 204));
    for (i, blend) in every.into_iter().enumerate() {
        let box_rect = rect(i as f32, 0.0, 1.0, 1.0);
        let mut l = Layer::new(box_rect);
        l.blend = blend;
        s.push_layer(l);
        fill(&mut s, box_rect, mara_types::Color::rgb8(204, 51, 102));
        s.pop_layer();
    }
    for ((mode, p), expected) in every.into_iter().zip(render(&s)).zip(expected) {
        assert_eq!(a(p), 255);
        let rgb = [r(p), g(p), b(p)];
        assert!(
            rgb.into_iter()
                .zip(expected)
                .all(|(a, b)| a.abs_diff(b) <= 1),
            "{mode:?} {rgb:?}"
        );
    }
}

#[test]
fn all_color_filters_apply_in_order_and_drop_shadows_use_alpha() {
    let mut s = Scene::new((28, 16), Color::TRANSPARENT);
    let mut l = Layer::new(rect(0.0, 0.0, 28.0, 16.0));
    l.filters = Arc::from([
        Filter::Brightness(0.5),
        Filter::Contrast(0.5),
        Filter::Saturate(0.6),
        Filter::HueRotate(0.4),
        Filter::Grayscale(1.0),
        Filter::Invert(0.25),
        Filter::DropShadow {
            offset: Point::new(12.0, 0.0),
            blur: 1.4,
            color: Color::hex(0xff0000),
        },
    ]);
    s.push_layer(l);
    fill(
        &mut s,
        rect(2.0, 3.0, 8.0, 10.0),
        Color::hex(0x6655dd).with_alpha(0.7),
    );
    s.pop_layer();
    let p = render(&s);
    let body = px(&p, 28, 5, 8);
    assert_eq!(r(body), g(body));
    assert_eq!(r(body), b(body));
    assert!((73..=79).contains(&r(body)));
    let shadow = px(&p, 28, 17, 8);
    assert!((162..=179).contains(&r(shadow)));
    assert_eq!(g(shadow), 0);
    assert!(a(px(&p, 28, 13, 8)) > 10);
}

fn glass_scene(glass: Option<Glass>, shader: bool) -> Scene {
    let mut s = Scene::new((100, 70), Color::hex(0x191c30));
    for i in 0..20 {
        if i % 2 == 0 {
            fill(
                &mut s,
                rect(i as f32 * 5.0, 0.0, 5.0, 70.0),
                Color::hex(0x54a6d9),
            );
        }
    }
    let outer = rect(4.0, 4.0, 92.0, 62.0);
    let mut layer = Layer::new(outer);
    layer.opacity = 0.92;
    s.push_layer(layer);
    let shape = Shape::rounded(rect(18.0, 12.0, 64.0, 46.0), 12.0);
    let mut l = Layer::new(shape.rect);
    let mut backdrop = Backdrop::new(shape);
    backdrop.glass = glass;
    backdrop.filters = Arc::from([Filter::Saturate(1.12)]);
    if shader {
        let mut effect = ShaderEffect::new("", [255, 35]);
        effect.cpu = Some(|input| {
            let distant = input.backdrop.expect("backdrop shader")(Point::new(4.5, 2.5));
            Color::new(
                distant.r,
                distant.g,
                f32::from(input.uniforms[1]) / 255.0,
                1.0,
            )
        });
        backdrop.shader = Some(effect);
    }
    l.backdrop = Some(Arc::new(backdrop));
    s.push_layer(l).pop_layer().pop_layer();
    s
}

#[test]
fn glass_refracts_has_dispersion_and_directional_rim_on_nested_backdrops() {
    let lens = Glass {
        refraction: 13.0,
        thickness: 10.0,
        dispersion: 2.5,
        rim_light: 0.65,
        noise: 0.0,
    };
    let p = render(&glass_scene(Some(lens), false));
    let no_lens = render(&glass_scene(None, false));
    assert_eq!(px(&p, 100, 43, 35), px(&no_lens, 100, 43, 35));
    assert_ne!(px(&p, 100, 20, 36), px(&no_lens, 100, 20, 36));
    let no_dispersion = render(&glass_scene(
        Some(Glass {
            dispersion: 0.0,
            ..lens
        }),
        false,
    ));
    assert!((19..26).any(|x| b(px(&p, 100, x, 35)) != b(px(&no_dispersion, 100, x, 35))));
    let upper = r(px(&p, 100, 43, 12)) as i32 - r(px(&no_lens, 100, 43, 12)) as i32;
    let lower = r(px(&p, 100, 43, 57)) as i32 - r(px(&no_lens, 100, 43, 57)) as i32;
    assert!(upper > lower + 10, "{upper} {lower}");
    assert!(p.iter().all(|p| a(*p) == 255));
}

#[test]
fn shaders_both_run_and_skip_gpu_only_code_and_read_distant_backdrop() {
    let mut s = glass_scene(None, true);
    let mut shader = ShaderEffect::new("", [80]);
    shader.cpu = Some(|input| Color::rgb8(input.uniforms[0], input.position.x as u8, 140));
    s.push(Op::Shader(ShaderOp::new(
        rect(0.0, 0.0, 10.0, 10.0),
        shader,
    )));
    s.push(Op::Shader(ShaderOp::new(
        rect(0.0, 0.0, 10.0, 10.0),
        ShaderEffect::new("gpu_only", []),
    )));
    let p = render(&s);
    assert_eq!(px(&p, 100, 4, 4), 0xff50048c);
    assert!(b(px(&p, 100, 45, 28)) < 55);
    assert_ne!(
        px(&p, 100, 44, 28),
        px(&render(&glass_scene(None, false)), 100, 44, 28)
    );
    let mut partial = vec![0; p.len()];
    let dirty = [IntRect::new(41, 26, 13, 12)];
    CpuRenderer::new().render_rects(
        &s,
        &dirty,
        &mut Font::default(),
        &mut Target::new(&mut partial, 100, 70),
    );
    for y in 26..38 {
        assert_eq!(
            &partial[y * 100 + 41..y * 100 + 54],
            &p[y * 100 + 41..y * 100 + 54]
        );
    }
}

#[test]
fn blur_from_zero_to_forty_has_no_switch_jump() {
    let (w, h) = (144, 48);
    let box_rect = rect(0.0, 0.0, w as f32, h as f32);
    let mut previous = Vec::new();
    let mut renderer = CpuRenderer::new();
    let mut maximum = 0;
    let mut transition_max = 0;
    for step in 0..=160 {
        let radius = step as f32 * 0.25;
        let mut s = Scene::new((w, h), Color::BLACK);
        fill(&mut s, rect(72.0, 0.0, 72.0, h as f32), Color::WHITE);
        let mut l = Layer::new(box_rect);
        let mut backdrop = Backdrop::new(box_rect);
        backdrop.filters = Arc::from([Filter::Blur(radius)]);
        l.backdrop = Some(Arc::new(backdrop));
        s.push_layer(l).pop_layer();
        let mut p = vec![0; w as usize * h as usize];
        renderer.render(
            &s,
            &Damage::Full,
            &mut Font::default(),
            &mut Target::new(&mut p, w, h),
        );
        let difference = p
            .iter()
            .zip(&previous)
            .map(|(a, b)| r(*a).abs_diff(r(*b)))
            .max()
            .unwrap_or(0);
        maximum = maximum.max(difference);
        if radius >= 8.5 {
            transition_max = transition_max.max(difference);
        }
        assert!(p.iter().all(|p| a(*p) == 255));
        previous = p;
    }
    assert!(maximum <= 27, "largest adjacent change {maximum}");
    assert!(
        transition_max <= 4,
        "largest change near or after the switches {transition_max}"
    );
    eprintln!("blur sweep maximum {maximum}/255, from radius 8.5 onward {transition_max}/255");
}

#[test]
fn opaque_image_proves_lcd_for_the_whole_run_even_under_partial_damage() {
    let image = Image::new(ImageId(18), (16, 10), 0, vec![0xffffffff; 160]).with_opaque(true);
    let mut scene = Scene::new((24, 16), Color::TRANSPARENT);
    scene.push(Op::Image(ImageOp::new(image, rect(4.0, 3.0, 16.0, 10.0))));
    scene.push(Op::Glyphs(GlyphRun::new(
        FontId(1),
        10.0,
        Color::BLACK,
        [Glyph::new(1, 7.25, 7.0), Glyph::new(1, 13.25, 7.0)],
    )));
    scene.push(Op::Glyphs(GlyphRun::new(
        FontId(1),
        10.0,
        Color::BLACK,
        [Glyph::new(1, 18.25, 11.0), Glyph::new(1, 21.25, 11.0)],
    )));
    let full = render(&scene);
    let lcd = px(&full, 24, 7, 5);
    assert_eq!((r(lcd), b(lcd), a(lcd)), (0, 255, 255));
    let gray = px(&full, 24, 18, 9);
    assert_eq!(r(gray), b(gray));
    assert_ne!(a(px(&full, 24, 21, 9)), 255);
    let mut partial = vec![0; full.len()];
    CpuRenderer::new().render_rects(
        &scene,
        &[IntRect::new(7, 5, 1, 1)],
        &mut Font::default(),
        &mut Target::new(&mut partial, 24, 16),
    );
    assert_eq!(px(&partial, 24, 7, 5), lcd);
}

#[test]
fn a_background_that_covers_everything_needs_no_clear_under_it() {
    // The clear is skipped only where the first operation overwrites every pixel;
    // whatever the buffer held before must not show through anywhere else.
    let red = Color::hex(0xdc2626);
    let stale = 0xff12_3456;
    let draw = |scene: &Scene| {
        let mut buffer = vec![stale; 16 * 8];
        CpuRenderer::new().render(
            scene,
            &Damage::Full,
            &mut Font::default(),
            &mut Target::new(&mut buffer, 16, 8),
        );
        buffer
    };
    let cases: [(Rect, Color); 4] = [
        (rect(0.0, 0.0, 16.0, 8.0), red),
        (rect(0.5, 0.0, 16.0, 8.0), red),
        (rect(0.0, 0.0, 16.0, 7.0), red),
        (rect(0.0, 0.0, 16.0, 8.0), red.with_alpha(0.5)),
    ];
    for (area, color) in cases {
        let mut scene = Scene::new((16, 8), Color::WHITE);
        fill(&mut scene, area, color);
        assert_eq!(draw(&scene), render(&scene), "{area:?} {color:?}");
    }
}

#[test]
fn half_red_pixel_blends_correctly_over_white_and_black() {
    let straight = Image::from_straight_rgba8(1, 1, &[255, 0, 0, 128]).expect("straight 1x1");
    let packed = Image::from_premul_bgra8(1, 1, Arc::from([0x8080_0000])).expect("packed 1x1");
    assert!(!straight.opaque);
    assert!(!packed.opaque);
    assert_eq!(straight.pixels.as_ref(), packed.pixels.as_ref());

    for img in [straight, packed] {
        let mut on_white = Scene::new((4, 4), Color::WHITE);
        let mut op = ImageOp::new(img.clone(), rect(0.0, 0.0, 4.0, 4.0));
        op.quality = Sampling::Nearest;
        on_white.push(Op::Image(op));
        assert_eq!(px(&render(&on_white), 4, 2, 2), 0xffff_7f7f);

        let mut on_black = Scene::new((4, 4), Color::BLACK);
        let mut op = ImageOp::new(img, rect(0.0, 0.0, 4.0, 4.0));
        op.quality = Sampling::Nearest;
        on_black.push(Op::Image(op));
        assert_eq!(px(&render(&on_black), 4, 2, 2), 0xff80_0000);
    }
}

#[test]
fn cpu_mip_cache_serves_stale_pixels_when_image_ids_collide() {
    let red = Image::new(ImageId(1), (16, 16), 1, vec![0xffff_0000; 256]).with_opaque(true);
    let colliding_green =
        Image::new(ImageId(1), (16, 16), 1, vec![0xff00_ff00; 256]).with_opaque(true);

    let draw = |renderer: &mut CpuRenderer, img: Image| {
        let mut scene = Scene::new((4, 4), Color::BLACK);
        scene.push(Op::Image(ImageOp::new(img, rect(0.0, 0.0, 4.0, 4.0))));
        let mut buf = vec![0; 16];
        renderer.render(
            &scene,
            &Damage::Full,
            &mut Font::default(),
            &mut Target::new(&mut buf, 4, 4),
        );
        px(&buf, 4, 1, 1)
    };

    let mut renderer = CpuRenderer::new();
    assert_eq!(draw(&mut renderer, red), 0xffff_0000);
    // Same (ImageId, revision, size) hits the cached red mip chain instead of green.
    assert_eq!(draw(&mut renderer, colliding_green), 0xffff_0000);
    let unique_green =
        Image::new(ImageId::unique(), (16, 16), 1, vec![0xff00_ff00; 256]).with_opaque(true);
    assert_eq!(draw(&mut renderer, unique_green), 0xff00_ff00);
}

#[test]
fn a_clip_changes_nothing_where_it_is_full() {
    let stops = [
        GradientStop::new(0.0, Color::hex(0x23306b)),
        GradientStop::new(0.4, Color::hex(0x2fb8a4)),
        GradientStop::new(1.0, Color::hex(0xf6c98b).with_alpha(0.6)),
    ];
    let slanted = |extend| {
        let mut g = LinearGradient::new(Point::new(30.0, 40.0), Point::new(90.0, 75.0), stops);
        g.extend = extend;
        Brush::Linear(Arc::new(g))
    };
    let draw = |clipped: bool| {
        let mut scene = Scene::new((200, 200), Color::WHITE);
        let mut layer = Layer::new(rect(0.0, 0.0, 200.0, 200.0));
        if clipped {
            layer.clip = Some(Clip::Shape(Shape::rounded(
                rect(0.0, 0.0, 200.0, 200.0),
                100.0,
            )));
        }
        scene.push_layer(layer);
        fill(
            &mut scene,
            rect(0.0, 0.0, 200.0, 200.0),
            slanted(ExtendMode::Reflect),
        );
        let card = Shape::rounded(rect(50.5, 60.0, 90.0, 60.0), 14.0);
        let shadow = ShadowOp::new(
            card,
            Color::BLACK.with_alpha(0.5),
            Point::new(3.0, 9.0),
            20.0,
        );
        scene.push(Op::Shadow(shadow));
        fill(&mut scene, card, slanted(ExtendMode::Pad));
        scene.push(Op::Path(PathOp::new(
            Path::circle(Point::new(120.0, 120.0), 31.3),
            PathPaint::Fill(FillRule::NonZero),
            slanted(ExtendMode::Repeat),
        )));
        let mut faded = Layer::new(rect(40.0, 90.0, 100.0, 60.0));
        faded.opacity = 0.7;
        faded.mask = Some(Mask::new(slanted(ExtendMode::Pad), MaskMode::Alpha));
        scene.push_layer(faded);
        fill(
            &mut scene,
            rect(45.5, 95.0, 80.0, 40.0),
            Color::hex(0xe0607a),
        );
        scene.pop_layer();
        scene.pop_layer();
        render(&scene)
    };
    let (with, without) = (draw(true), draw(false));
    let mut compared = 0;
    for y in 0..200 {
        for x in 0..200 {
            let (dx, dy) = (x as f32 - 99.5, y as f32 - 99.5);
            if dx * dx + dy * dy < 97.0 * 97.0 {
                assert_eq!(px(&with, 200, x, y), px(&without, 200, x, y), "{x},{y}");
                compared += 1;
            }
        }
    }
    assert!(compared > 29_000);
    assert_ne!(px(&with, 200, 0, 0), px(&without, 200, 0, 0));
}

/// A box that grows while it opens is painted like one laid out at that size.
#[test]
fn a_growing_box_looks_like_one_of_that_size() {
    let at = |grown: f32, smoothing: f32| {
        // Either the transform makes the box larger, or the box is larger.
        let scene = |moved: bool| {
            let k = if moved { 1.0 } else { grown };
            let (dx, dy) = if moved { (0.0, 0.0) } else { (7.25, 3.5) };
            let transform = if moved {
                Affine::new(grown, 0.0, 0.0, grown, 7.25, 3.5)
            } else {
                Affine::IDENTITY
            };
            let shape = Shape {
                rect: rect(20.0 * k + dx, 16.0 * k + dy, 230.0 * k, 150.0 * k),
                radii: Corners::from(14.0 * k),
                smoothing,
            };
            let mut scene = Scene::new((300, 220), Color::WHITE);
            let offset = Point::new(0.0, 4.0 * k);
            let mut shadow = ShadowOp::new(shape, Color::BLACK.with_alpha(0.3), offset, 12.0 * k);
            shadow.transform = transform;
            scene.push(Op::Shadow(shadow));
            let mut inside = RectOp::new(shape, Color::rgb8(40, 90, 160).with_alpha(0.8));
            inside.transform = transform;
            scene.push(Op::Rect(inside));
            let mut line = BorderOp::new(
                shape,
                Insets::new(2.0 * k, 2.0 * k, 2.0 * k, 2.0 * k),
                Color::rgb8(200, 30, 30),
            );
            line.transform = transform;
            scene.push(Op::Border(line));
            render(&scene)
        };
        let (moved, laid_out) = (scene(true), scene(false));
        let apart = moved
            .iter()
            .zip(&laid_out)
            .flat_map(|(a, b)| a.to_le_bytes().into_iter().zip(b.to_le_bytes()))
            .map(|(a, b)| a.abs_diff(b))
            .max();
        assert!(apart <= Some(2), "{grown} {smoothing}: {apart:?}");
    };
    for grown in [0.96, 0.984, 1.0, 1.03] {
        at(grown, 0.0);
        at(grown, 0.6);
    }
}
