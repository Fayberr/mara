//! Video pictures on the GPU tier: the same pixels as the CPU tier, textures
//! that follow the stream, and shared textures refused cleanly.

mod common;

use std::error::Error;
use std::sync::Arc;

use common::*;
use mara_gpu::{Canvas, Gpu};
use mara_scene::{
    Clip, ColorMatrix, ColorRange, Damage, Layer, Op, Scene, Shape, VideoColor, VideoFrame,
    VideoId, VideoOp, VideoPlane, VideoRotation,
};
use mara_types::{Affine, Color, Rect};

/// Smooth gradients with some detail, so that wrong taps or matrices show.
fn plane(width: usize, height: usize, step: usize, seed: usize) -> VideoPlane {
    let stride = width * step + 7;
    let mut data = vec![0; stride * height];
    for y in 0..height {
        for x in 0..width {
            for c in 0..step {
                let wave = (x * (3 + c + seed) + y * (5 + seed)) % 219;
                let block = if (x / 4 + y / 4) % 2 == 0 { 16 } else { 36 };
                data[y * stride + x * step + c] = ((wave + block) % 256) as u8;
            }
        }
    }
    VideoPlane::new(data, stride)
}

fn nv12(w: u32, h: u32, seed: usize) -> VideoFrame {
    let (cw, ch) = ((w as usize).div_ceil(2), (h as usize).div_ceil(2));
    VideoFrame::nv12(
        w,
        h,
        plane(w as usize, h as usize, 1, seed),
        plane(cw, ch, 2, seed + 1),
    )
    .expect("fits")
}

fn i420(w: u32, h: u32, seed: usize) -> VideoFrame {
    let (cw, ch) = ((w as usize).div_ceil(2), (h as usize).div_ceil(2));
    VideoFrame::i420(
        w,
        h,
        plane(w as usize, h as usize, 1, seed),
        plane(cw, ch, 1, seed + 1),
        plane(cw, ch, 1, seed + 2),
    )
    .expect("fits")
}

fn bgra(w: u32, h: u32, seed: usize) -> VideoFrame {
    VideoFrame::bgra(w, h, plane(w as usize, h as usize, 4, seed)).expect("fits")
}

fn op(id: u64, frame: VideoFrame, dest: impl Into<Shape>) -> VideoOp {
    VideoOp::new(VideoId(id), 1, Arc::new(frame), dest)
}

fn every_kind() -> Scene {
    let mut scene = Scene::new((640, 420), Color::hex(0x1b1f27));
    let colors = [
        VideoColor::new(ColorMatrix::Bt601, ColorRange::Limited),
        VideoColor::new(ColorMatrix::Bt709, ColorRange::Full),
    ];
    // At one to one, odd sizes, each layout and matrix.
    let frames = [nv12(97, 55, 1), i420(97, 55, 2), bgra(97, 55, 3)];
    for (i, frame) in frames.iter().enumerate() {
        for (j, color) in colors.iter().enumerate() {
            let at = Rect::new(4.0 + i as f32 * 101.0, 4.0 + j as f32 * 59.0, 97.0, 55.0);
            let id = (i * 2 + j) as u64;
            scene.push(Op::Video(op(id, frame.clone().with_color(*color), at)));
        }
    }
    // Scaled up, shrunk with several taps, cropped, at fractions of a pixel.
    scene.push(Op::Video(op(
        10,
        nv12(64, 36, 4),
        Rect::new(310.0, 4.5, 190.5, 107.0),
    )));
    scene.push(Op::Video(op(
        11,
        nv12(640, 360, 5),
        Rect::new(504.0, 4.0, 128.0, 72.0),
    )));
    scene.push(Op::Video(op(
        12,
        i420(640, 360, 6),
        Rect::new(504.0, 80.0, 60.0, 34.0),
    )));
    let mut cropped = op(13, nv12(128, 72, 7), Rect::new(4.0, 124.0, 140.0, 100.0));
    cropped.src = Some(Rect::new(20.0, 10.0, 70.0, 50.0));
    scene.push(Op::Video(cropped));
    // Every rotation, mirrored or not.
    for (i, rotation) in [
        VideoRotation::Cw90,
        VideoRotation::Cw180,
        VideoRotation::Cw270,
    ]
    .into_iter()
    .enumerate()
    {
        let frame = nv12(80, 46, 8).with_rotation(rotation);
        let (w, h) = frame.display_size();
        let at = Rect::new(150.0 + i as f32 * 84.0, 124.0, w as f32, h as f32);
        let mut video = op(20 + i as u64, frame, at);
        video.mirror = i % 2 == 0;
        scene.push(Op::Video(video));
    }
    // Rounded, faded, under a rounded clip, and turned.
    let rounded = Shape::rounded(Rect::new(410.0, 124.0, 160.0, 90.0), 18.0);
    scene.push(Op::Video(op(30, bgra(160, 90, 9), rounded)));
    let mut faded = op(31, nv12(120, 68, 10), Rect::new(4.0, 232.0, 120.0, 68.0));
    faded.opacity = 0.6;
    scene.push(Op::Video(faded));
    let bounds = Rect::new(140.0, 232.0, 120.0, 80.0);
    let mut layer = Layer::new(bounds);
    layer.clip = Some(Clip::Shape(Shape::rounded(bounds, 30.0)));
    scene.push(Op::PushLayer(layer));
    scene.push(Op::Video(op(
        32,
        nv12(150, 90, 11),
        Rect::new(130.0, 225.0, 150.0, 90.0),
    )));
    scene.push(Op::PopLayer);
    let mut turned = op(
        33,
        i420(128, 72, 12),
        Shape::rounded(Rect::new(300.0, 250.0, 128.0, 72.0), 10.0),
    );
    turned.transform = Affine::translate(30.0, -20.0) * Affine::rotate(0.2);
    scene.push(Op::Video(turned));
    // Shrunk to a third, where each pixel takes two taps a side: upright and
    // mirrored, and on its side.
    let mut small = op(40, nv12(300, 168, 13), Rect::new(520.0, 232.0, 100.0, 56.0));
    small.mirror = true;
    scene.push(Op::Video(small));
    let lying = nv12(240, 136, 14).with_rotation(VideoRotation::Cw90);
    scene.push(Op::Video(op(
        41,
        lying,
        Rect::new(470.0, 232.0, 45.0, 80.0),
    )));
    scene
}

#[test]
fn both_tiers_show_the_same_video() -> Result<(), Box<dyn Error>> {
    let mut gpu = Gpu::headless(adapter())?;
    let scene = every_kind();
    let expected = cpu_pixels(&scene);
    let actual = gpu_pixels(&mut gpu, &scene)?;
    assert_eq!(gpu.video_error(), None);
    let d = compare(&expected, &actual);
    let visible = d.visible as f32 / expected.len() as f32 * 100.0;
    println!("max {} >2: {visible:.3}% >8: {}", d.max, d.large);
    if std::env::var_os("MARA_SCENES_ALL").is_some() || visible > 0.02 || d.max > 4 {
        let out = output_directory();
        save(&out.join("video-cpu.png"), scene.size, &expected)?;
        save(&out.join("video-gpu.png"), scene.size, &actual)?;
        save(
            &out.join("video-diff.png"),
            scene.size,
            &difference_image(&expected, &actual),
        )?;
    }
    // Only the antialiased edges of turned and squircled shapes may differ.
    assert!(
        d.max <= 4 && visible <= 0.02,
        "{d:?}, pictures in {:?}",
        output_directory()
    );
    Ok(())
}

#[test]
fn a_new_picture_and_a_new_size_replace_the_old() -> Result<(), Box<dyn Error>> {
    let mut gpu = Gpu::headless(adapter())?;
    let mut canvas = Canvas::default();
    let dest = Rect::new(8.0, 8.0, 160.0, 90.0);
    let frames = [
        nv12(160, 90, 1),
        nv12(160, 90, 2),
        nv12(64, 36, 3),
        i420(64, 36, 4),
        bgra(320, 180, 5),
        nv12(160, 90, 6),
    ];
    for (revision, frame) in frames.into_iter().enumerate() {
        let mut scene = Scene::new((200, 120), Color::BLACK);
        let mut video = op(1, frame, dest);
        video.revision = revision as u64;
        scene.push(Op::Video(video));
        gpu.render(&mut canvas, &scene, &Damage::Full, &mut DemoFont)?;
        let d = compare(&cpu_pixels(&scene), &gpu.read(&canvas)?);
        assert!(d.max <= 1, "frame {revision}: {d:?}");
    }
    assert!(gpu.memory().video_bytes >= 160 * 90);
    // Only the planes of the last picture are kept.
    assert_eq!(gpu.memory().video_bytes, 160 * 90 + 80 * 45 * 2);
    gpu.release(canvas);
    gpu.trim();
    assert_eq!(gpu.memory().video_bytes, 0);
    Ok(())
}

#[test]
fn two_pictures_of_one_source_in_a_frame_stay_apart() -> Result<(), Box<dyn Error>> {
    let mut gpu = Gpu::headless(adapter())?;
    let mut scene = Scene::new((200, 100), Color::BLACK);
    for (i, seed) in [1, 9].into_iter().enumerate() {
        let mut video = op(
            1,
            nv12(80, 80, seed),
            Rect::new(10.0 + i as f32 * 90.0, 10.0, 80.0, 80.0),
        );
        video.revision = i as u64;
        scene.push(Op::Video(video));
    }
    let d = compare(&cpu_pixels(&scene), &gpu_pixels(&mut gpu, &scene)?);
    assert!(d.max <= 1, "{d:?}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_shared_texture_that_cannot_be_opened_is_reported() -> Result<(), Box<dyn Error>> {
    use mara_scene::{DmaBufPlane, SharedFormat, SharedHandle, SharedSync, SharedTexture};

    let mut gpu = Gpu::headless(adapter())?;
    let file = std::fs::File::open("/dev/null")?;
    let fd = Arc::new(std::os::fd::OwnedFd::from(file));
    let plane = DmaBufPlane {
        fd,
        offset: 0,
        stride: 64,
    };
    let dmabuf = SharedTexture {
        handle: SharedHandle::DmaBuf {
            planes: vec![plane.clone(), plane],
            modifier: 0,
        },
        texture_id: 1,
        format: SharedFormat::Nv12,
        sync: SharedSync::None,
        keep_alive: None,
    };
    let windows_handle = SharedTexture {
        handle: SharedHandle::D3d11 { handle: 4 },
        texture_id: 2,
        format: SharedFormat::Bgra8,
        sync: SharedSync::None,
        keep_alive: None,
    };
    for shared in [dmabuf, windows_handle] {
        let frame = VideoFrame::shared(64, 64, shared)?;
        let mut scene = Scene::new((80, 80), Color::WHITE);
        scene.push(Op::Video(op(1, frame, Rect::new(8.0, 8.0, 64.0, 64.0))));
        let pixels = gpu_pixels(&mut gpu, &scene)?;
        let error = gpu.video_error().expect("the reason");
        println!("{error}");
        assert!(pixels.iter().all(|&p| p == 0xffff_ffff), "{error}");
    }
    Ok(())
}

#[test]
fn slivers_and_single_pixels_look_alike_on_both_tiers() -> Result<(), Box<dyn Error>> {
    let mut gpu = Gpu::headless(adapter())?;
    let mut scene = Scene::new((200, 100), Color::BLACK);
    let frames = [
        nv12(1, 1, 1),
        i420(1, 57, 2),
        nv12(57, 1, 3),
        bgra(1, 1, 4),
        nv12(16384, 2, 5),
        i420(3, 16384, 6),
    ];
    for (i, frame) in frames.into_iter().enumerate() {
        let dest = Rect::new(4.0 + i as f32 * 32.0, 4.0, 28.0, 90.0);
        scene.push(Op::Video(op(i as u64, frame, dest)));
    }
    let d = compare(&cpu_pixels(&scene), &gpu_pixels(&mut gpu, &scene)?);
    assert_eq!(gpu.video_error(), None);
    assert!(d.max <= 4, "{d:?}");
    Ok(())
}
