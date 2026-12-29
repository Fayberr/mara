use mara_cpu::{CpuRenderer, Target};
use mara_scene::*;
use mara_types::{Affine, Color, Corners, Insets, IntRect, Point, Rect, Transform3d};
use std::sync::Arc;

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u32
    }

    fn range(&mut self, n: u32) -> u32 {
        self.next() % n
    }

    fn offset(&mut self, n: u32) -> f32 {
        self.range(n * 4) as f32 * 0.25
    }

    fn color(&mut self) -> Color {
        Color::hex(self.next() & 0x00ffffff).with_alpha(0.2 + self.range(81) as f32 * 0.01)
    }
}

fn draw(s: &mut Scene, shape: impl Into<Shape>, brush: impl Into<Brush>) {
    s.push(Op::Rect(RectOp::new(shape, brush)));
}

fn gradient(r: Rect, a: Color, b: Color) -> Brush {
    Brush::Linear(Arc::new(LinearGradient::new(
        r.origin(),
        Point::new(r.right(), r.bottom()),
        [GradientStop::new(0.0, a), GradientStop::new(1.0, b)],
    )))
}

fn randomized(rng: &mut Rng, with_backdrop: bool) -> Scene {
    let (w, h) = (250.0, 174.0);
    let mut scene = Scene::new((w as u32, h as u32), Color::hex(0x151720));
    let frame = Rect::new(0.0, 0.0, w, h);
    draw(
        &mut scene,
        frame,
        gradient(frame, Color::hex(0x040608), Color::hex(0x0d1524)),
    );
    for i in 0..24 {
        let r = Rect::new(
            rng.offset(225),
            rng.offset(155),
            8.0 + rng.offset(65),
            8.0 + rng.offset(44),
        );
        let shape = Shape::new(
            r,
            Corners::new(rng.offset(14), rng.offset(9), rng.offset(6), rng.offset(8)),
            (i % 4) as f32 / 3.0,
        );
        match i % 4 {
            0 => {
                let mut shadow = ShadowOp::new(
                    shape,
                    rng.color(),
                    Point::new(1.25, 2.5),
                    1.0 + rng.offset(9),
                );
                shadow.spread = rng.offset(3) - 1.0;
                shadow.inset = i % 8 == 0;
                scene.push(Op::Shadow(shadow));
                draw(&mut scene, shape, rng.color());
            }
            1 => {
                let mut border = BorderOp::new(shape, Insets::new(2.0, 5.0, 3.0, 6.0), rng.color());
                border.brushes[1] = rng.color().into();
                border.brushes[2] = gradient(r, rng.color(), rng.color());
                border.style = if i % 8 == 1 {
                    BorderStyle::Dotted
                } else {
                    BorderStyle::Dashed
                };
                scene.push(Op::Border(border));
            }
            2 => {
                let mut op = RectOp::new(shape, gradient(r, rng.color(), rng.color()));
                op.transform = Affine::translate(3.0, 7.0) * Affine::rotate(0.08);
                scene.push(Op::Rect(op));
            }
            _ => draw(&mut scene, shape, rng.color()),
        };
    }

    let region = Rect::new(11.25, 16.75, 226.5, 151.0);
    let mut outer = Layer::new(region);
    outer.clip = Some(Clip::Shape(Shape::rounded(region, 9.0)));
    if with_backdrop {
        outer.opacity = 0.91;
    }
    scene.push_layer(outer);
    let image = Image::new(
        ImageId(151),
        (4, 4),
        rng.next() as u64,
        (0..16)
            .map(|_| rng.color().to_premul_bgra8())
            .collect::<Vec<_>>(),
    );
    let mut img = ImageOp::new(
        image,
        Shape::rounded(Rect::new(51.5, 15.0, 104.0, 86.0), 8.0),
    );
    img.transform = Affine::translate(11.0, 0.0) * Affine::rotate(0.14);
    scene.push(Op::Image(img));

    let mut path = Path::new();
    path.move_to(Point::new(18.5, 45.25))
        .cubic_to(
            Point::new(245.0, 4.0),
            Point::new(160.25, 175.5),
            Point::new(241.5, 142.5),
        )
        .line_to(Point::new(15.0, 137.75))
        .quad_to(Point::new(92.0, 74.0), Point::new(18.5, 45.25))
        .close();
    scene.push(Op::Path(PathOp::new(
        Arc::new(path),
        PathPaint::Fill(FillRule::EvenOdd),
        rng.color(),
    )));

    let r = Rect::new(24.75, 30.25, 169.5, 106.5);
    let mut filter = Layer::new(r);
    filter.filters = Arc::from([
        Filter::Blur(if with_backdrop { 2.25 } else { 23.25 }),
        Filter::DropShadow {
            offset: Point::new(-4.3, 5.4),
            blur: 1.35,
            color: Color::hex(0xff3050).with_alpha(0.65),
        },
        Filter::Saturate(1.2),
    ]);
    filter.mask = Some(Mask::new(
        gradient(r, Color::WHITE.with_alpha(0.65), Color::WHITE),
        MaskMode::Alpha,
    ));
    filter.blend = BlendMode::Screen;
    scene.push_layer(filter);
    let orb = Rect::new(63.25, 45.25, 102.0, 72.0);
    draw(&mut scene, Shape::rounded(orb, 28.0), rng.color());
    scene.pop_layer();

    let r = Rect::new(92.5, 55.25, 101.5, 73.25);
    let shape = Shape::rounded(r, 18.0);
    let mut effect = Layer::new(r);
    if with_backdrop {
        let mut backdrop = Backdrop::new(shape);
        backdrop.filters = Arc::from([Filter::Blur(3.5)]);
        backdrop.glass = Some(Glass {
            refraction: 6.0,
            thickness: 7.0,
            dispersion: 1.25,
            rim_light: 0.3,
            noise: 0.012,
        });
        effect.backdrop = Some(Arc::new(backdrop));
    } else {
        effect.clip = Some(Clip::Shape(shape));
        effect.projection = Some(
            Transform3d::new()
                .rotate_y(0.31)
                .rotate_z(0.09)
                .translate(6.75, 2.25, 0.0)
                .perspective(220.0)
                .to_homography(),
        );
    }
    scene.push_layer(effect);
    draw(
        &mut scene,
        shape,
        gradient(
            r,
            rng.color().with_alpha(0.48),
            rng.color().with_alpha(0.35),
        ),
    );
    scene.pop_layer().pop_layer();
    scene
}

#[test]
fn seeded_random_scene_replays_duplicate_and_overlapping_damage_exactly() {
    let mut rng = Rng(0xa011_8adc_7783_620f);
    let mut renderer = CpuRenderer::new();
    let mut glyphs = NoGlyphs;
    for seed in 0..18 {
        let previous_scene = randomized(&mut rng, seed % 2 == 0);
        let (w, h) = previous_scene.size;
        let mut previous = vec![0; (w * h) as usize];
        renderer.render(
            &previous_scene,
            &Damage::Full,
            &mut glyphs,
            &mut Target::new(&mut previous, w, h),
        );

        let mut current = previous_scene.clone();
        let random_rect = |rng: &mut Rng| {
            IntRect::new(
                14 + rng.range(w - 76) as i32,
                12 + rng.range(h - 55) as i32,
                24 + rng.range(32) as i32,
                16 + rng.range(23) as i32,
            )
        };
        let a = random_rect(&mut rng);
        let b = IntRect::new(a.x + 7, a.y + 6, 33, 25);
        let c = random_rect(&mut rng);
        for r in [a, b, c] {
            let outer = Rect::from(r);
            let inner = outer.inset(Insets::from(1.25));
            draw(
                &mut current,
                Shape::rounded(inner, rng.offset(12)),
                gradient(inner, rng.color(), rng.color()),
            );
        }
        let mut full = vec![0; previous.len()];
        renderer.render(
            &current,
            &Damage::Full,
            &mut glyphs,
            &mut Target::new(&mut full, w, h),
        );
        let damage = [a, b, c, a];
        renderer.render_rects(
            &current,
            &damage,
            &mut glyphs,
            &mut Target::new(&mut previous, w, h),
        );
        if let Some((i, (partial, full))) = previous
            .iter()
            .zip(&full)
            .enumerate()
            .find(|(_, (a, b))| a != b)
        {
            panic!(
                "seed {seed}, ({}, {}) partial {partial:08x}, full {full:08x}",
                i % w as usize,
                i / w as usize
            );
        }
        assert!(previous.iter().all(|p| p >> 24 == 255));
    }
}

#[test]
fn the_buffer_pool_expires_large_allocations_after_quiet_frames() {
    let mut s = Scene::new((160, 120), Color::BLACK);
    let mut layer = Layer::new(Rect::new(0.0, 0.0, 160.0, 120.0));
    layer.filters = Arc::from([Filter::Blur(5.0)]);
    s.push_layer(layer);
    draw(&mut s, Rect::new(5.0, 5.0, 90.0, 90.0), Color::WHITE);
    s.pop_layer();
    let mut r = CpuRenderer::new();
    let mut pixels = vec![0; 160 * 120];
    let mut target = Target::new(&mut pixels, 160, 120);
    r.render(&s, &Damage::Full, &mut NoGlyphs, &mut target);
    let warm = r.memory();
    assert!(warm.pooled_bytes >= 2 * 160 * 120 * size_of::<u32>());
    r.render(&s, &Damage::Full, &mut NoGlyphs, &mut target);
    assert_eq!(r.memory(), warm);
    for _ in 0..31 {
        r.render(&s, &Damage::None, &mut NoGlyphs, &mut target);
    }
    assert_eq!(r.memory().pooled_bytes, 0);
}

#[test]
fn path_clip_tiles_match_a_full_frame_and_unrelated_damage_needs_no_backdrop_buffer() {
    let (w, h) = (384, 288);
    let mut scene = Scene::new((w, h), Color::hex(0x040608));
    let frame = Rect::new(0.0, 0.0, w as f32, h as f32);
    let path = Path::from_svg("M6 20 Q180 -20 364 13 Q341 118 376 244 L88 280 Q97 130 6 20Z")
        .expect("valid clip");
    let mut clip = Layer::new(frame);
    clip.clip = Some(Clip::Path(Arc::new(path), FillRule::NonZero));
    scene.push_layer(clip);
    draw(
        &mut scene,
        frame,
        gradient(frame, Color::hex(0x062b3e), Color::hex(0x525a94)),
    );
    scene.pop_layer();
    let panel = Rect::new(260.0, 65.0, 100.0, 102.0);
    let mut backdrop = Backdrop::new(Shape::rounded(panel, 12.0));
    backdrop.filters = Arc::from([Filter::Blur(6.5)]);
    let mut group = Layer::new(panel);
    group.backdrop = Some(Arc::new(backdrop));
    scene.push_layer(group).pop_layer();

    let mut cpu = CpuRenderer::new();
    let mut glyphs = NoGlyphs;
    let mut full = vec![0; (w * h) as usize];
    cpu.render(
        &scene,
        &Damage::Full,
        &mut glyphs,
        &mut Target::new(&mut full, w, h),
    );
    let mut partial = vec![0; full.len()];
    let dirty = IntRect::new(90, 124, 81, 24);
    cpu.render_rects(
        &scene,
        &[dirty],
        &mut glyphs,
        &mut Target::new(&mut partial, w, h),
    );
    assert_eq!(cpu.memory().peak_scratch_bytes, 0);
    for y in dirty.y..dirty.bottom() {
        let start = y as usize * w as usize + dirty.x as usize;
        assert_eq!(
            &partial[start..start + dirty.width as usize],
            &full[start..start + dirty.width as usize]
        );
    }
}

mod allocation {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    struct CountAlloc;

    thread_local! {
        static COUNT: Cell<Option<usize>> = const { Cell::new(None) };
    }

    fn count() {
        let _ = COUNT.try_with(|count| {
            if let Some(n) = count.get() {
                count.set(Some(n + 1));
            }
        });
    }

    // SAFETY: every allocation operation delegates the same pointer and
    // layout to System, and the thread-local counter never allocates.
    unsafe impl GlobalAlloc for CountAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            count();
            // SAFETY: the layout is forwarded from GlobalAlloc unchanged.
            unsafe { System.alloc(layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            count();
            // SAFETY: the pointer and layout came from System through this allocator.
            unsafe { System.realloc(ptr, layout, size) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: the pointer and layout came from System through this allocator.
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: CountAlloc = CountAlloc;

    struct TestFont;

    impl GlyphSource for TestFont {
        fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
            Some(GlyphBitmap {
                left: 0,
                top: 2,
                width: 2,
                height: 2,
                format: GlyphFormat::A8,
                data: vec![80, 120, 255, 0],
            })
        }
    }

    #[test]
    fn warmed_repaints_allocate_nothing() {
        let mut scene = randomized(&mut Rng(0xbd4e_8377_ab48_8d8e), true);
        let (w, h) = scene.size;
        let texels = (0..256)
            .map(|i| if i % 2 == 0 { 0xffffffff } else { 0xff000000 })
            .collect::<Vec<_>>();
        let image = Image::new(ImageId(2), (16, 16), 0, texels);
        scene.push(Op::Image(ImageOp::new(
            image,
            Rect::new(120.0, 98.0, 3.0, 3.0),
        )));
        scene.push(Op::Glyphs(GlyphRun::new(
            FontId(1),
            13.0,
            Color::WHITE,
            [Glyph::new(7, 80.25, 82.0)],
        )));
        let mut cpu = CpuRenderer::new();
        let mut glyphs = TestFont;
        let mut pixels = vec![0; (w * h) as usize];
        let mut target = Target::new(&mut pixels, w, h);
        let damage = [IntRect::new(74, 73, 60, 35)];
        cpu.render(&scene, &Damage::Full, &mut glyphs, &mut target);
        cpu.render_rects(&scene, &damage, &mut glyphs, &mut target);

        COUNT.set(Some(0));
        for _ in 0..5 {
            cpu.render(&scene, &Damage::Full, &mut glyphs, &mut target);
            cpu.render_rects(&scene, &damage, &mut glyphs, &mut target);
        }
        let allocations = COUNT.replace(None);
        assert_eq!(allocations, Some(0));
    }

    #[test]
    fn rounded_coverage_is_reused_when_boxes_move_and_change_color() {
        let scene = |offset: i32, color: u32| {
            let mut scene = Scene::new((320, 220), Color::BLACK);
            for i in 0..400 {
                let x = ((i * 13 + offset) % 287) as f32;
                let y = (i * 19 % 193) as f32;
                let shape = Shape::new(Rect::new(x, y, 30.0, 22.0), 6.0.into(), 0.7);
                draw(
                    &mut scene,
                    shape,
                    Color::hex(color.wrapping_add(i as u32 * 0x4321)),
                );
            }
            scene
        };
        let first = scene(0, 0x234567);
        let second = scene(1, 0x345678);
        let mut pixels = vec![0; 320 * 220];
        let mut target = Target::new(&mut pixels, 320, 220);
        let mut cpu = CpuRenderer::new();
        cpu.render(&first, &Damage::Full, &mut NoGlyphs, &mut target);
        let cached = cpu.memory().patch_cache_bytes;
        assert!(cached > 0);

        COUNT.set(Some(0));
        cpu.render(&second, &Damage::Full, &mut NoGlyphs, &mut target);
        let allocations = COUNT.replace(None);
        assert_eq!(allocations, Some(0));
        assert_eq!(cpu.memory().patch_cache_bytes, cached);
        cpu.trim();
        assert_eq!(cpu.memory(), mara_cpu::MemoryStats::default());
    }
}

#[test]
fn band_repaints_match_serial_and_workers_expire() {
    struct Font;
    impl GlyphSource for Font {
        fn rasterize(&mut self, key: &GlyphKey) -> Option<GlyphBitmap> {
            let (format, data) = if key.mode == GlyphMode::Lcd {
                (GlyphFormat::Lcd, vec![255, 128, 40, 0, 90, 230])
            } else {
                (GlyphFormat::A8, vec![140, 230])
            };
            Some(GlyphBitmap {
                left: 0,
                top: 1,
                width: 2,
                height: 1,
                format,
                data,
            })
        }
    }

    let (w, h) = (1080, 620);
    let stride = w as usize + 8;
    let total = stride * h as usize - 8;
    let mut scene = Scene::new((w, h), Color::hex(0x243450));
    for i in 0..36 {
        let r = Rect::new(
            26.0 + (i % 6) as f32 * 160.0,
            40.0 + (i / 6) as f32 * 88.0,
            166.0,
            88.0,
        );
        scene.push(Op::Border(BorderOp::new(
            Shape::rounded(r, 18.0),
            2.0,
            Color::WHITE.with_alpha(0.7),
        )));
    }
    let r = Rect::new(115.0, 117.0, 844.0, 378.0);
    draw(
        &mut scene,
        r,
        gradient(r, Color::hex(0x536a83), Color::hex(0xc396a4)),
    );
    let shape = Shape::rounded(Rect::new(178.25, 212.25, 656.5, 233.5), 27.0);
    let mut backdrop = Backdrop::new(shape);
    backdrop.glass = Some(Glass {
        refraction: 15.0,
        thickness: 41.0,
        dispersion: 1.2,
        rim_light: 0.6,
        noise: 0.02,
    });
    backdrop.filters = Arc::from([Filter::Blur(8.0)]);
    let mut layer = Layer::new(shape.rect);
    layer.opacity = 0.9;
    let mut glass_layer = layer.clone();
    glass_layer.backdrop = Some(Arc::new(backdrop));
    scene.push_layer(layer);
    draw(&mut scene, shape, Color::hex(0x6880ad));
    scene.push(Op::Glyphs(GlyphRun::new(
        FontId(1),
        14.0,
        Color::WHITE,
        [Glyph::new(0, 303.25, 310.0), Glyph::new(0, 101.25, 465.0)],
    )));
    scene.pop_layer();
    scene.push(Op::Glyphs(GlyphRun::new(
        FontId(1),
        14.0,
        Color::WHITE,
        [Glyph::new(0, 390.25, 465.0)],
    )));

    let output = |scene: &Scene, threads, damage: Option<IntRect>| {
        let mut renderer = CpuRenderer::new();
        renderer.set_threads(threads);
        let mut pixels = vec![0x927c6a51; total];
        let mut target = Target::with_stride(&mut pixels, w, h, stride);
        if let Some(rect) = damage {
            renderer.render_rects(scene, &[rect], &mut Font, &mut target);
        } else {
            renderer.render(scene, &Damage::Full, &mut Font, &mut target);
        }
        (renderer, pixels)
    };

    let (mut renderer, threaded) = output(&scene, 4, None);
    assert_eq!(renderer.memory().active_workers, 3);
    let (_, serial) = output(&scene, 1, None);
    assert!(serial == threaded);
    let rect = Some(IntRect::new(25, 42, 1024, 540));
    let (_, serial) = output(&scene, 1, rect);
    let (_, threaded) = output(&scene, 4, rect);
    assert!(serial == threaded);

    scene.push_layer(glass_layer).pop_layer();
    let (glass, threaded) = output(&scene, 4, None);
    assert_eq!(glass.memory().active_workers, 0);
    let (_, serial) = output(&scene, 1, None);
    assert!(serial == threaded);

    let timeout = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while renderer.memory().active_workers != 0 && std::time::Instant::now() < timeout {
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    assert_eq!(renderer.memory().active_workers, 0);
    renderer.trim();
    assert_eq!(renderer.memory(), mara_cpu::MemoryStats::default());
}
