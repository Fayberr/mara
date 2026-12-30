mod common;

use common::{GifFrameSpec, build_animated_webp, encode_gif, encode_webp, pack_bgra};
use gif::{DisposalMethod, Repeat};
use image_webp::ColorType as WebpColorType;
use mara_media::{Animation, DecodeLimits, LoopCount, MediaError};
use mara_scene::ImageId;
use std::time::Duration;

#[test]
fn gif_disposal_methods_keep_background_and_previous() {
    // Palette: 0=red, 1=green, 2=blue, 3=transparent.
    let palette = [255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0];
    let gif_bytes = encode_gif(
        2,
        1,
        &palette,
        Some(Repeat::Infinite),
        &[
            // Frame 0: [red, green], Keep
            GifFrameSpec {
                left: 0,
                top: 0,
                width: 2,
                height: 1,
                delay_cs: 10,
                dispose: DisposalMethod::Keep,
                transparent: Some(3),
                indices: vec![0, 1],
            },
            // Frame 1: draw blue at x=0, Previous -> should restore red at x=0 for frame 2.
            GifFrameSpec {
                left: 0,
                top: 0,
                width: 1,
                height: 1,
                delay_cs: 10,
                dispose: DisposalMethod::Previous,
                transparent: Some(3),
                indices: vec![2],
            },
            // Frame 2: transparent at x=0, Background -> frame 2 sees [red, green], then clears x=0.
            GifFrameSpec {
                left: 0,
                top: 0,
                width: 1,
                height: 1,
                delay_cs: 10,
                dispose: DisposalMethod::Background,
                transparent: Some(3),
                indices: vec![3],
            },
            // Frame 3: transparent at x=1 -> x=0 was cleared by Background to transparent.
            GifFrameSpec {
                left: 1,
                top: 0,
                width: 1,
                height: 1,
                delay_cs: 10,
                dispose: DisposalMethod::Keep,
                transparent: Some(3),
                indices: vec![3],
            },
        ],
    );

    let mut anim =
        Animation::from_bytes(gif_bytes, ImageId(42), None, DecodeLimits::default()).unwrap();
    assert_eq!(anim.frame_count(), 4);
    assert_eq!(anim.loop_count(), LoopCount::Infinite);

    let f0 = anim.frame_at(Duration::from_millis(0)).unwrap();
    assert_eq!(f0.frame_index, 0);
    assert_eq!(f0.image.id, ImageId(42));
    assert!(f0.is_opaque);
    assert!(f0.image.opaque);
    assert_eq!(
        &*f0.image.pixels,
        &[pack_bgra(255, 0, 0, 255), pack_bgra(0, 255, 0, 255)]
    );

    let f1 = anim.frame_at(Duration::from_millis(100)).unwrap();
    assert_eq!(f1.frame_index, 1);
    assert_ne!(f1.image.revision, f0.image.revision);
    assert_eq!(
        &*f1.image.pixels,
        &[pack_bgra(0, 0, 255, 255), pack_bgra(0, 255, 0, 255)]
    );

    let f2 = anim.frame_at(Duration::from_millis(200)).unwrap();
    assert_eq!(f2.frame_index, 2);
    assert_eq!(
        &*f2.image.pixels,
        &[pack_bgra(255, 0, 0, 255), pack_bgra(0, 255, 0, 255)]
    );

    let f3 = anim.frame_at(Duration::from_millis(300)).unwrap();
    assert_eq!(f3.frame_index, 3);
    assert!(!f3.is_opaque);
    assert!(!f3.image.opaque);
    assert_eq!(&*f3.image.pixels, &[0, pack_bgra(0, 255, 0, 255)]);

    // Wraps back to frame 0 cleanly after total duration (400 ms).
    let wrap = anim.frame_at(Duration::from_millis(410)).unwrap();
    assert_eq!(wrap.frame_index, 0);
    assert_eq!(wrap.next_due, Some(Duration::from_millis(90)));
    assert_eq!(
        &*wrap.image.pixels,
        &[pack_bgra(255, 0, 0, 255), pack_bgra(0, 255, 0, 255)]
    );
}

#[test]
fn gif_normalizes_short_delays_and_loop_counts() {
    let palette = [255, 0, 0, 0, 255, 0];
    let make_frames = |delays: &[u16]| -> Vec<GifFrameSpec> {
        delays
            .iter()
            .enumerate()
            .map(|(i, &d)| GifFrameSpec {
                left: 0,
                top: 0,
                width: 1,
                height: 1,
                delay_cs: d,
                dispose: DisposalMethod::Keep,
                transparent: None,
                indices: vec![(i % 2) as u8],
            })
            .collect()
    };

    // Delays: 0 cs -> 100 ms, 1 cs -> 100 ms, 2 cs -> 20 ms, 5 cs -> 50 ms.
    let gif_bytes = encode_gif(
        1,
        1,
        &palette,
        Some(Repeat::Finite(2)),
        &make_frames(&[0, 1, 2, 5]),
    );
    let mut anim =
        Animation::from_bytes(gif_bytes, ImageId(1), None, DecodeLimits::default()).unwrap();
    assert_eq!(
        anim.frame_delays(),
        &[
            Duration::from_millis(100),
            Duration::from_millis(100),
            Duration::from_millis(20),
            Duration::from_millis(50),
        ]
    );
    assert_eq!(anim.total_duration(), Duration::from_millis(270));
    // NETSCAPE2.0 repeat=2 -> 1 initial + 2 repeats = 3 total plays.
    assert_eq!(anim.loop_count(), LoopCount::Times(3));

    let end = anim.frame_at(Duration::from_millis(270 * 3)).unwrap();
    assert!(end.finished);
    assert_eq!(end.next_due, None);
    assert_eq!(end.frame_index, 3);

    // Absent repeat extension -> play once.
    let once_bytes = encode_gif(1, 1, &palette, None, &make_frames(&[5, 5]));
    let once =
        Animation::from_bytes(once_bytes, ImageId(2), None, DecodeLimits::default()).unwrap();
    assert_eq!(once.loop_count(), LoopCount::Times(1));

    // Frame count limit enforced.
    let limits = DecodeLimits {
        max_frames: 2,
        ..Default::default()
    };
    let over = encode_gif(1, 1, &palette, None, &make_frames(&[5, 5, 5]));
    assert!(matches!(
        Animation::from_bytes(over, ImageId(3), None, limits),
        Err(MediaError::LimitExceeded { .. })
    ));
}

#[test]
fn gif_animation_keeps_bounded_frame_cache() {
    let palette = [255, 0, 0, 0, 255, 0];
    let frames: Vec<GifFrameSpec> = (0..8)
        .map(|i| GifFrameSpec {
            left: 0,
            top: 0,
            width: 1,
            height: 1,
            delay_cs: 10,
            dispose: DisposalMethod::Keep,
            transparent: None,
            indices: vec![(i % 2) as u8],
        })
        .collect();
    let bytes = encode_gif(1, 1, &palette, Some(Repeat::Infinite), &frames);
    let mut anim = Animation::from_bytes(bytes, ImageId(9), None, DecodeLimits::default()).unwrap();
    anim.set_max_cached_frames(3);
    for i in 0..8 {
        let q = anim.frame_at(Duration::from_millis(i * 100)).unwrap();
        assert_eq!(q.frame_index, i as usize);
        assert!(anim.cached_frame_count() <= 3);
    }
}

#[test]
fn animated_webp_decodes_frames_and_respects_loop_count() {
    let f0 = encode_webp(
        2,
        1,
        WebpColorType::Rgba8,
        &[255, 0, 0, 255, 0, 0, 255, 255],
    );
    let f1 = encode_webp(
        2,
        1,
        WebpColorType::Rgba8,
        &[0, 255, 0, 255, 255, 255, 0, 255],
    );
    let anim_bytes = build_animated_webp(2, 1, 2, &[(&f0, 80), (&f1, 120)]);

    let mut anim =
        Animation::from_bytes(anim_bytes, ImageId(55), None, DecodeLimits::default()).unwrap();
    assert_eq!(anim.frame_count(), 2);
    assert_eq!(anim.loop_count(), LoopCount::Times(2));
    assert_eq!(
        anim.frame_delays(),
        &[Duration::from_millis(80), Duration::from_millis(120)]
    );

    let q0 = anim.frame_at(Duration::from_millis(10)).unwrap();
    assert_eq!(q0.frame_index, 0);
    assert_eq!(q0.next_due, Some(Duration::from_millis(70)));
    assert_eq!(
        &*q0.image.pixels,
        &[pack_bgra(255, 0, 0, 255), pack_bgra(0, 0, 255, 255)]
    );

    let q1 = anim.frame_at(Duration::from_millis(100)).unwrap();
    assert_eq!(q1.frame_index, 1);
    assert_eq!(q1.next_due, Some(Duration::from_millis(100)));
    assert_eq!(
        &*q1.image.pixels,
        &[pack_bgra(0, 255, 0, 255), pack_bgra(255, 255, 0, 255)]
    );

    let done = anim.frame_at(Duration::from_millis(400)).unwrap();
    assert!(done.finished);
    assert_eq!(done.next_due, None);
    assert_eq!(done.frame_index, 1);
}

pub(crate) fn encode_test_apng(num_plays: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, 2, 1);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_animated(3, num_plays).unwrap();
        let mut writer = enc.write_header().unwrap();
        // Frame 0: [red, green], 80 ms, DisposeOp::None
        writer.set_frame_delay(80, 1000).unwrap();
        writer.set_dispose_op(png::DisposeOp::None).unwrap();
        writer.set_blend_op(png::BlendOp::Source).unwrap();
        writer
            .write_image_data(&[255, 0, 0, 255, 0, 255, 0, 255])
            .unwrap();
        // Frame 1: semi-transparent blue over canvas, 10 ms -> clamped to 100 ms, DisposeOp::Previous
        writer.set_frame_delay(10, 1000).unwrap();
        writer.set_dispose_op(png::DisposeOp::Previous).unwrap();
        writer.set_blend_op(png::BlendOp::Over).unwrap();
        writer
            .write_image_data(&[0, 0, 255, 128, 0, 0, 0, 0])
            .unwrap();
        // Frame 2: transparent -> sees restored [red, green] from DisposeOp::Previous, 50 ms
        writer.set_frame_delay(50, 1000).unwrap();
        writer.set_dispose_op(png::DisposeOp::Background).unwrap();
        writer.set_blend_op(png::BlendOp::Over).unwrap();
        writer.write_image_data(&[0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    }
    out
}

#[test]
fn apng_decodes_frames_dispose_blend_delays_and_loops() {
    let apng = encode_test_apng(2);
    let mut anim = Animation::from_bytes(apng, ImageId(77), None, DecodeLimits::default()).unwrap();
    assert_eq!(anim.frame_count(), 3);
    assert_eq!(anim.loop_count(), LoopCount::Times(2));
    assert_eq!(
        anim.frame_delays(),
        &[
            Duration::from_millis(80),
            Duration::from_millis(100), // 10 ms clamped to 100 ms
            Duration::from_millis(50),
        ]
    );

    let f0 = anim.frame_at(Duration::from_millis(0)).unwrap();
    assert_eq!(f0.frame_index, 0);
    assert!(f0.is_opaque);
    assert_eq!(
        &*f0.image.pixels,
        &[pack_bgra(255, 0, 0, 255), pack_bgra(0, 255, 0, 255)]
    );

    let f1 = anim.frame_at(Duration::from_millis(90)).unwrap();
    assert_eq!(f1.frame_index, 1);
    let p0 = f1.image.pixels[0];
    let (r, b) = ((p0 >> 16) & 0xFF, p0 & 0xFF);
    assert!(
        r > 100 && r < 150 && b > 100 && b < 150,
        "expected blended purple, got {p0:#010x}"
    );
    assert_eq!(f1.image.pixels[1], pack_bgra(0, 255, 0, 255));

    // Frame 2 sees canvas restored by DisposeOp::Previous.
    let f2 = anim.frame_at(Duration::from_millis(190)).unwrap();
    assert_eq!(f2.frame_index, 2);
    assert_eq!(
        &*f2.image.pixels,
        &[pack_bgra(255, 0, 0, 255), pack_bgra(0, 255, 0, 255)]
    );

    let done = anim.frame_at(Duration::from_millis(230 * 2)).unwrap();
    assert!(done.finished);
    assert_eq!(done.next_due, None);
    assert_eq!(done.frame_index, 2);

    // Frame count limit enforced on APNG too.
    let limits = DecodeLimits {
        max_frames: 2,
        ..Default::default()
    };
    assert!(matches!(
        Animation::from_bytes(encode_test_apng(0), ImageId(78), None, limits),
        Err(MediaError::LimitExceeded { .. })
    ));
}

/// The cache of decoded frames counts against the same memory limit as
/// decoding: four frames of the largest allowed canvas would be a gigabyte.
#[test]
fn cached_frames_stay_within_the_memory_limit() {
    let frames: Vec<GifFrameSpec> = (0..4)
        .map(|i| GifFrameSpec {
            left: 0,
            top: 0,
            width: 8,
            height: 8,
            delay_cs: 10,
            dispose: DisposalMethod::Keep,
            transparent: None,
            indices: vec![i % 2; 64],
        })
        .collect();
    let gif = encode_gif(
        8,
        8,
        &[255, 0, 0, 0, 255, 0],
        Some(Repeat::Infinite),
        &frames,
    );
    let limits = DecodeLimits {
        // Room for two decoded frames of 256 bytes.
        max_memory_bytes: 600,
        ..DecodeLimits::default()
    };
    let mut anim = Animation::from_bytes(gif, ImageId(1), None, limits).unwrap();
    for i in 0..4 {
        anim.frame_at(Duration::from_millis(i * 100)).unwrap();
    }
    assert_eq!(anim.cached_frame_count(), 2);
}

#[test]
fn zero_animation_id_assigns_unique_id_shared_across_frames() {
    let frames: Vec<GifFrameSpec> = (0..2)
        .map(|i| GifFrameSpec {
            left: 0,
            top: 0,
            width: 2,
            height: 2,
            delay_cs: 10,
            dispose: DisposalMethod::Keep,
            transparent: None,
            indices: vec![i; 4],
        })
        .collect();
    let gif = encode_gif(
        2,
        2,
        &[255, 0, 0, 0, 255, 0],
        Some(Repeat::Infinite),
        &frames,
    );

    let mut a =
        Animation::from_bytes(gif.clone(), ImageId(0), None, DecodeLimits::default()).unwrap();
    let mut b = Animation::from_bytes(gif, ImageId(0), None, DecodeLimits::default()).unwrap();

    let a0 = a.frame_at(Duration::ZERO).unwrap();
    let a1 = a.frame_at(Duration::from_millis(100)).unwrap();
    let b0 = b.frame_at(Duration::ZERO).unwrap();

    assert_ne!(a0.image.id, ImageId(0));
    assert_eq!(a0.image.id, a1.image.id);
    assert_ne!(a0.image.revision, a1.image.revision);
    assert_ne!(a0.image.id, b0.image.id);
}
