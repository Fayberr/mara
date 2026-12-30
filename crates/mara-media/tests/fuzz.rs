mod common;

use common::{
    GifFrameSpec, Rng, build_animated_webp, encode_gif, encode_png, encode_webp, jpeg_enc,
};
use gif::{DisposalMethod, Repeat};
use image_webp::ColorType as WebpColorType;
use mara_media::{Animation, DecodeLimits, DecodeOptions, decode_bytes, probe_size};
use mara_scene::ImageId;
use std::time::Duration;

#[test]
fn fuzz_truncated_and_bitflipped_inputs_never_panic() {
    let png_rgb = encode_png(
        8,
        6,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &[120u8; 8 * 6 * 3],
        None,
    );
    let png_rgba = encode_png(
        8,
        6,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        &[120u8; 8 * 6 * 4],
        Some(&jpeg_enc::build_exif_orientation(6)),
    );
    let jpeg = jpeg_enc::encode_jpeg_rgb(16, 16, &vec![90u8; 16 * 16 * 3], Some(3));
    let webp_static = encode_webp(8, 6, WebpColorType::Rgba8, &[110u8; 8 * 6 * 4]);
    let webp_anim = build_animated_webp(8, 6, 0, &[(&webp_static, 50), (&webp_static, 50)]);
    let gif_static = encode_gif(
        4,
        4,
        &[255, 0, 0, 0, 255, 0],
        None,
        &[GifFrameSpec {
            left: 0,
            top: 0,
            width: 4,
            height: 4,
            delay_cs: 5,
            dispose: DisposalMethod::Keep,
            transparent: None,
            indices: vec![0; 16],
        }],
    );
    let gif_anim = encode_gif(
        4,
        4,
        &[255, 0, 0, 0, 255, 0],
        Some(Repeat::Infinite),
        &[
            GifFrameSpec {
                left: 0,
                top: 0,
                width: 4,
                height: 4,
                delay_cs: 1,
                dispose: DisposalMethod::Previous,
                transparent: Some(1),
                indices: vec![0; 16],
            },
            GifFrameSpec {
                left: 1,
                top: 1,
                width: 2,
                height: 2,
                delay_cs: 0,
                dispose: DisposalMethod::Background,
                transparent: Some(1),
                indices: vec![1; 4],
            },
        ],
    );

    let apng_anim = {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 4, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_animated(2, 0).expect("apng acTL");
            let mut w = enc.write_header().expect("apng header");
            w.set_frame_delay(20, 1000).expect("delay");
            w.set_dispose_op(png::DisposeOp::Previous).expect("dispose");
            w.set_blend_op(png::BlendOp::Over).expect("blend");
            w.write_image_data(&[100u8; 4 * 2 * 4]).expect("f0");
            w.set_frame_delay(10, 1000).expect("delay");
            w.write_image_data(&[200u8; 4 * 2 * 4]).expect("f1");
        }
        out
    };
    let seeds: [&[u8]; 8] = [
        &png_rgb,
        &png_rgba,
        &apng_anim,
        &jpeg,
        &webp_static,
        &webp_anim,
        &gif_static,
        &gif_anim,
    ];

    let limits = DecodeLimits {
        max_width: 256,
        max_height: 256,
        max_pixels: 256 * 256,
        max_memory_bytes: 2 * 1024 * 1024,
        max_frames: 32,
        max_file_bytes: 64 * 1024,
    };
    let opts = DecodeOptions::new().with_limits(limits);
    let opts_scaled = DecodeOptions::new().with_limits(limits).with_target(5, 5);

    let mut rng = Rng::new(0x5EED_CAFE_BABE_1234);
    let mut cases = 0usize;

    for seed in seeds {
        // Every prefix truncation up to min(len, 160) plus sampled longer prefixes.
        for len in 0..seed.len().min(160) {
            let _ = decode_bytes(&seed[..len], &opts);
            let _ = probe_size(&seed[..len], &opts.limits);
            let _ = decode_bytes(&seed[..len], &opts_scaled);
            if let Ok(mut anim) = Animation::from_bytes(&seed[..len], ImageId(1), None, limits) {
                let _ = anim.frame_at(Duration::from_millis(0));
                let _ = anim.frame_at(Duration::from_millis(120));
            }
            cases += 1;
        }

        // 500 bit-flip and byte-corrupt mutations per seed (3,500+ total).
        for _ in 0..500 {
            let mut mutated = seed.to_vec();
            let flips = 1 + rng.next_usize(4);
            for _ in 0..flips {
                let idx = rng.next_usize(mutated.len());
                let bit = 1u8 << rng.next_usize(8);
                mutated[idx] ^= bit;
            }
            if rng.next_usize(3) == 0 && mutated.len() > 16 {
                let new_len = 8 + rng.next_usize(mutated.len() - 8);
                mutated.truncate(new_len);
            }
            let _ = decode_bytes(&mutated, &opts);
            let _ = probe_size(&mutated, &opts.limits);
            let _ = decode_bytes(&mutated, &opts_scaled);
            if let Ok(mut anim) = Animation::from_bytes(mutated, ImageId(2), None, limits) {
                let _ = anim.frame_at(Duration::from_millis(0));
                let _ = anim.frame_at(Duration::from_millis(150));
            }
            cases += 1;
        }
    }

    assert!(cases >= 3_500, "expected >= 3500 fuzz cases, ran {cases}");
}
