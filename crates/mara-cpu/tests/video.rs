//! Video pictures on the CPU tier, checked against an independent reference.

use std::sync::Arc;

use mara_cpu::{CpuRenderer, Target};
use mara_scene::*;
use mara_types::{Affine, Color, IntRect, Point, Rect};

struct NoFonts;

impl GlyphSource for NoFonts {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

fn render(scene: &Scene) -> Vec<u32> {
    let (w, h) = scene.size;
    let mut buffer = vec![0; w as usize * h as usize];
    CpuRenderer::new().render(
        scene,
        &Damage::Full,
        &mut NoFonts,
        &mut Target::new(&mut buffer, w, h),
    );
    buffer
}

/// Deterministic noise.
fn noise(seed: u32, len: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(2_654_435_761) | 1;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 24) as u8
        })
        .collect()
}

struct Yuv {
    width: usize,
    height: usize,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

impl Yuv {
    fn noisy(width: usize, height: usize) -> Self {
        let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
        Self {
            width,
            height,
            y: noise(1, width * height),
            u: noise(2, cw * ch),
            v: noise(3, cw * ch),
        }
    }

    fn nv12(&self) -> VideoFrame {
        // A stride wider than the row, as decoders pad.
        let stride = self.width + 13;
        let cw = self.width.div_ceil(2);
        let mut y = vec![0; stride * self.height];
        for (row, src) in y.chunks_mut(stride).zip(self.y.chunks(self.width)) {
            row[..self.width].copy_from_slice(src);
        }
        let uv_stride = cw * 2 + 6;
        let mut uv = vec![0; uv_stride * self.height.div_ceil(2)];
        for (row, (u, v)) in uv
            .chunks_mut(uv_stride)
            .zip(self.u.chunks(cw).zip(self.v.chunks(cw)))
        {
            for i in 0..cw {
                row[i * 2] = u[i];
                row[i * 2 + 1] = v[i];
            }
        }
        VideoFrame::nv12(
            self.width as u32,
            self.height as u32,
            VideoPlane::new(y, stride),
            VideoPlane::new(uv, uv_stride),
        )
        .unwrap()
    }

    fn i420(&self) -> VideoFrame {
        let cw = self.width.div_ceil(2);
        VideoFrame::i420(
            self.width as u32,
            self.height as u32,
            VideoPlane::new(self.y.clone(), self.width),
            VideoPlane::new(self.u.clone(), cw),
            VideoPlane::new(self.v.clone(), cw),
        )
        .unwrap()
    }

    /// Luma and bilinear chroma (co-sited left, centred vertically) at coded
    /// pixel center `(x, y)`, then the matrix in floating point.
    fn reference(&self, color: VideoColor, x: usize, y: usize) -> [f64; 3] {
        let (cw, ch) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let at = |p: &[u8], x: isize, y: isize| {
            let x = x.clamp(0, cw as isize - 1) as usize;
            let y = y.clamp(0, ch as isize - 1) as usize;
            f64::from(p[y * cw + x])
        };
        // In chroma texels, sample i is at luma column 2i, row 2j + 0.5.
        let cx = x as f64 / 2.0;
        let cy = (y as f64 - 0.5) / 2.0;
        let (x0, y0) = (cx.floor() as isize, cy.floor() as isize);
        let (fx, fy) = (cx - cx.floor(), cy - cy.floor());
        let chroma = |p: &[u8]| {
            let top = at(p, x0, y0) * (1.0 - fx) + at(p, x0 + 1, y0) * fx;
            let bottom = at(p, x0, y0 + 1) * (1.0 - fx) + at(p, x0 + 1, y0 + 1) * fx;
            top * (1.0 - fy) + bottom * fy
        };
        convert(
            color,
            f64::from(self.y[y * self.width + x]),
            chroma(&self.u),
            chroma(&self.v),
        )
    }
}

fn convert(color: VideoColor, y: f64, u: f64, v: f64) -> [f64; 3] {
    let (kr, kb) = match color.matrix {
        ColorMatrix::Bt601 => (0.299, 0.114),
        ColorMatrix::Bt709 => (0.2126, 0.0722),
    };
    let kg = 1.0 - kr - kb;
    let (luma, chroma) = match color.range {
        ColorRange::Limited => ((y - 16.0) * 255.0 / 219.0, 255.0 / 224.0),
        ColorRange::Full => (y, 1.0),
    };
    let (cb, cr) = ((u - 128.0) * chroma, (v - 128.0) * chroma);
    [
        luma + 2.0 * (1.0 - kr) * cr,
        luma - 2.0 * kb * (1.0 - kb) / kg * cb - 2.0 * kr * (1.0 - kr) / kg * cr,
        luma + 2.0 * (1.0 - kb) * cb,
    ]
    .map(|c| c.clamp(0.0, 255.0))
}

fn rgb(p: u32) -> [u8; 3] {
    [(p >> 16) as u8, (p >> 8) as u8, p as u8]
}

fn op(frame: VideoFrame, dest: Rect) -> VideoOp {
    VideoOp::new(VideoId(1), 1, Arc::new(frame), dest)
}

fn scene_with(size: (u32, u32), ops: impl IntoIterator<Item = VideoOp>) -> Scene {
    let mut scene = Scene::new(size, Color::TRANSPARENT);
    for op in ops {
        scene.push(Op::Video(op));
    }
    scene
}

const COLORS: [VideoColor; 4] = [
    VideoColor::new(ColorMatrix::Bt601, ColorRange::Limited),
    VideoColor::new(ColorMatrix::Bt601, ColorRange::Full),
    VideoColor::new(ColorMatrix::Bt709, ColorRange::Limited),
    VideoColor::new(ColorMatrix::Bt709, ColorRange::Full),
];

#[test]
fn at_one_to_one_every_pixel_matches_the_reference_conversion() {
    // Odd sizes exercise the last chroma column and row.
    let picture = Yuv::noisy(37, 23);
    for color in COLORS {
        for (name, frame) in [("nv12", picture.nv12()), ("i420", picture.i420())] {
            let scene = scene_with(
                (37, 23),
                [op(frame.with_color(color), Rect::new(0.0, 0.0, 37.0, 23.0))],
            );
            let pixels = render(&scene);
            let mut worst = 0.0_f64;
            for y in 0..23 {
                for x in 0..37 {
                    let got = rgb(pixels[y * 37 + x]);
                    let want = picture.reference(color, x, y);
                    for (g, w) in got.into_iter().zip(want) {
                        worst = worst.max((f64::from(g) - w).abs());
                    }
                }
            }
            // Chroma is rounded to whole values before the matrix.
            assert!(worst <= 1.6, "{name} {color:?}: {worst}");
        }
    }
}

#[test]
fn a_flat_color_is_exact_at_any_scale_and_position() {
    let color = VideoColor::new(ColorMatrix::Bt601, ColorRange::Limited);
    let flat = |w: usize, h: usize| Yuv {
        width: w,
        height: h,
        y: vec![81; w * h],
        u: vec![90; w.div_ceil(2) * h.div_ceil(2)],
        v: vec![240; w.div_ceil(2) * h.div_ceil(2)],
    };
    for (size, dest) in [
        ((8, 6), Rect::new(3.0, 2.0, 40.0, 30.0)),
        ((97, 55), Rect::new(1.0, 1.0, 13.0, 7.0)),
        ((64, 36), Rect::new(0.0, 0.0, 64.0, 36.0)),
    ] {
        let frame = flat(size.0, size.1).nv12().with_color(color);
        let pixels = render(&scene_with((48, 40), [op(frame, dest)]));
        for y in 0..40 {
            for x in 0..48 {
                let inside = Rect::new(dest.x, dest.y, dest.width, dest.height)
                    .contains(Point::new(x as f32 + 0.5, y as f32 + 0.5));
                let want = if inside { 0xfffe_0000 } else { 0 };
                assert_eq!(pixels[y * 48 + x], want, "{size:?} {x},{y}");
            }
        }
    }
}

fn bgra(width: usize, height: usize) -> (Vec<u32>, VideoFrame) {
    let pixels: Vec<u32> = noise(7, width * height * 4)
        .chunks(4)
        .map(|c| 0xff00_0000 | u32::from_le_bytes([c[0], c[1], c[2], 0]))
        .collect();
    let bytes: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
    let frame = VideoFrame::bgra(
        width as u32,
        height as u32,
        VideoPlane::new(bytes, width * 4),
    )
    .unwrap();
    (pixels, frame)
}

#[test]
fn rotation_and_mirroring_put_every_pixel_where_it_belongs() {
    let (w, h) = (23, 14);
    let (source, frame) = bgra(w, h);
    for rotation in [
        VideoRotation::None,
        VideoRotation::Cw90,
        VideoRotation::Cw180,
        VideoRotation::Cw270,
    ] {
        for mirror in [false, true] {
            let frame = frame.clone().with_rotation(rotation);
            let (dw, dh) = frame.display_size();
            let mut video = op(frame, Rect::new(0.0, 0.0, dw as f32, dh as f32));
            video.mirror = mirror;
            let pixels = render(&scene_with((dw, dh), [video]));
            let (dw, dh) = (dw as usize, dh as usize);
            for y in 0..dh {
                for x in 0..dw {
                    let ux = if mirror { dw - 1 - x } else { x };
                    let (sx, sy) = match rotation {
                        VideoRotation::None => (ux, y),
                        VideoRotation::Cw90 => (y, h - 1 - ux),
                        VideoRotation::Cw180 => (w - 1 - ux, h - 1 - y),
                        VideoRotation::Cw270 => (w - 1 - y, ux),
                    };
                    assert_eq!(
                        pixels[y * dw + x],
                        source[sy * w + sx],
                        "{rotation:?} mirror {mirror} at {x},{y}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_cropped_source_never_samples_outside_its_rect() {
    // Left half green, right half red: showing the right half enlarged must
    // not pick up any green at its left edge.
    let (w, h) = (16, 4);
    let bytes: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let p: u32 = if i % w < 8 { 0xff00_ff00 } else { 0xffff_0000 };
            p.to_le_bytes()
        })
        .collect();
    let frame = VideoFrame::bgra(w as u32, h as u32, VideoPlane::new(bytes, w * 4)).unwrap();
    let mut video = op(frame, Rect::new(0.0, 0.0, 40.0, 20.0));
    video.src = Some(Rect::new(8.0, 0.0, 8.0, 4.0));
    let pixels = render(&scene_with((40, 20), [video]));
    assert!(pixels.iter().all(|&p| p == 0xffff_0000));
}

#[test]
fn shrunk_pictures_average_instead_of_skipping_lines() {
    // Alternating black and white columns shown at a quarter must turn gray.
    let (w, h) = (128, 64);
    let y: Vec<u8> = (0..w * h)
        .map(|i| if i % 2 == 0 { 0 } else { 255 })
        .collect();
    let frame = VideoFrame::nv12(
        w as u32,
        h as u32,
        VideoPlane::new(y, w),
        VideoPlane::new(vec![128; w * h / 2], w),
    )
    .unwrap()
    .with_color(VideoColor::new(ColorMatrix::Bt709, ColorRange::Full));
    let pixels = render(&scene_with(
        (32, 16),
        [op(frame, Rect::new(0.0, 0.0, 32.0, 16.0))],
    ));
    for p in pixels {
        let [r, g, b] = rgb(p);
        assert!((120..=136).contains(&r) && r == g && g == b, "{p:08x}");
    }
}

#[test]
fn rounded_corners_and_opacity_blend_over_what_is_below() {
    let (_, frame) = bgra(40, 40);
    let mut scene = Scene::new((48, 48), Color::WHITE);
    let shape = Shape::rounded(Rect::new(4.0, 4.0, 40.0, 40.0), 16.0);
    let mut video = VideoOp::new(VideoId(1), 1, Arc::new(frame), shape);
    video.opacity = 0.0;
    scene.push(Op::Video(video.clone()));
    assert!(render(&scene).iter().all(|&p| p == 0xffff_ffff));
    video.opacity = 1.0;
    let mut scene = Scene::new((48, 48), Color::WHITE);
    scene.push(Op::Video(video));
    let pixels = render(&scene);
    // Outside the corner the background stays, inside the picture shows.
    assert_eq!(pixels[4 * 48 + 4], 0xffff_ffff);
    assert_eq!(pixels[5 * 48 + 5], 0xffff_ffff);
    assert_ne!(pixels[24 * 48 + 24], 0xffff_ffff);
    // The edge of the round corner is antialiased, not a staircase.
    let soft = (0..48 * 48)
        .filter(|&i| {
            let p = pixels[i];
            p != 0xffff_ffff && (i % 48 < 12) && (i / 48 < 12)
        })
        .count();
    assert!(soft > 10);
}

#[test]
fn damaged_redraws_equal_a_full_render() {
    let picture = Yuv::noisy(64, 36);
    let dest = [
        Rect::new(2.0, 3.0, 50.5, 28.0),
        Rect::new(60.0, 3.0, 36.0, 36.0),
        Rect::new(2.0, 36.0, 90.0, 30.0),
    ];
    let scene = |revision: u64| {
        let mut scene = Scene::new((100, 70), Color::hex(0x202830));
        for (i, dest) in dest.iter().enumerate() {
            let mut frame = picture.nv12();
            if i == 1 {
                frame = frame.with_rotation(VideoRotation::Cw90);
            }
            let mut video = VideoOp::new(
                VideoId(i as u64),
                revision,
                Arc::new(frame),
                Shape::rounded(*dest, 6.0),
            );
            video.mirror = i == 2;
            if i == 0 {
                video.transform = Affine::translate(1.25, 0.5);
            }
            scene.push(Op::Video(video));
        }
        scene
    };
    let full = render(&scene(1));
    let mut partial = full.clone();
    let mut renderer = CpuRenderer::new();
    let rects = [
        IntRect::new(0, 0, 30, 20),
        IntRect::new(13, 11, 57, 33),
        IntRect::new(55, 40, 45, 30),
    ];
    // Spoil the damaged areas so the redraw has to restore them.
    for r in rects {
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                if (0..100).contains(&x) && (0..70).contains(&y) {
                    partial[y as usize * 100 + x as usize] = 0xff00_ff00;
                }
            }
        }
    }
    renderer.render_rects(
        &scene(2),
        &rects,
        &mut NoFonts,
        &mut Target::new(&mut partial, 100, 70),
    );
    // Same pictures, so the damaged pixels come out as before.
    assert_eq!(partial, full);
}

#[test]
fn threads_draw_the_same_picture() {
    let picture = Yuv::noisy(320, 180);
    let mut scene = Scene::new((960, 540), Color::BLACK);
    for i in 0..48 {
        let dest = Rect::new((i % 6) as f32 * 160.0, (i / 6) as f32 * 66.0, 150.0, 62.0);
        scene.push(Op::Border(BorderOp::new(
            dest.outset(2.0),
            2.0,
            Color::WHITE,
        )));
        scene.push(Op::Video(op(picture.nv12(), dest)));
    }
    let single = render(&scene);
    let mut renderer = CpuRenderer::new();
    renderer.set_threads(4);
    let mut buffer = vec![0; 960 * 540];
    renderer.render(
        &scene,
        &Damage::Full,
        &mut NoFonts,
        &mut Target::new(&mut buffer, 960, 540),
    );
    assert_eq!(buffer, single);
}

#[test]
fn a_texture_the_cpu_cannot_read_leaves_what_is_below() {
    let texture = SharedTexture {
        handle: SharedHandle::D3d11 { handle: 0 },
        texture_id: 1,
        format: SharedFormat::Nv12,
        sync: SharedSync::None,
        keep_alive: None,
    };
    let frame = VideoFrame::shared(16, 16, texture).unwrap();
    let mut scene = Scene::new((16, 16), Color::WHITE);
    scene.push(Op::Video(op(frame, Rect::new(0.0, 0.0, 16.0, 16.0))));
    assert!(render(&scene).iter().all(|&p| p == 0xffff_ffff));
}
