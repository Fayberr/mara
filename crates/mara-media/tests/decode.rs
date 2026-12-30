mod common;

use common::{GifFrameSpec, encode_gif, encode_png, encode_webp, jpeg_enc, pack_bgra};
use gif::DisposalMethod;
use image_webp::ColorType as WebpColorType;
use mara_media::{DecodeLimits, DecodeOptions, ImageFormat, MediaError, decode_bytes, decode_file};
use mara_scene::ImageId;

#[test]
fn decodes_png_rgb_rgba_gray_16bit_and_exif() {
    // Opaque RGB PNG
    let rgb = [255, 0, 0, 0, 255, 0, 0, 0, 255, 10, 20, 30];
    let png_rgb = encode_png(2, 2, png::ColorType::Rgb, png::BitDepth::Eight, &rgb, None);
    let dec = decode_bytes(&png_rgb, &DecodeOptions::new().with_identity(ImageId(7), 2)).unwrap();
    assert_eq!(dec.format, ImageFormat::Png);
    assert!(dec.is_opaque);
    assert!(dec.image.opaque);
    assert_eq!(dec.image.id, ImageId(7));
    assert_eq!(dec.image.revision, 2);
    assert_eq!(dec.image.size, (2, 2));
    assert_eq!(
        &*dec.image.pixels,
        &[
            pack_bgra(255, 0, 0, 255),
            pack_bgra(0, 255, 0, 255),
            pack_bgra(0, 0, 255, 255),
            pack_bgra(10, 20, 30, 255),
        ]
    );

    // Semi-transparent RGBA PNG -> exact rounded sRGB premultiplication
    let rgba = [255, 128, 1, 128, 200, 100, 50, 0];
    let png_rgba = encode_png(
        2,
        1,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        &rgba,
        None,
    );
    let dec = decode_bytes(&png_rgba, &DecodeOptions::default()).unwrap();
    assert!(!dec.is_opaque);
    assert!(!dec.image.opaque);
    // round(255*128/255)=128, round(128*128/255)=64, round(1*128/255)=1
    assert_eq!(dec.image.pixels[0], pack_bgra(128, 64, 1, 128));
    assert_eq!(dec.image.pixels[1], 0);

    // Grayscale opaque PNG
    let gray = [0, 128, 255];
    let png_g = encode_png(
        3,
        1,
        png::ColorType::Grayscale,
        png::BitDepth::Eight,
        &gray,
        None,
    );
    let dec = decode_bytes(&png_g, &DecodeOptions::default()).unwrap();
    assert!(dec.is_opaque);
    assert_eq!(
        &*dec.image.pixels,
        &[
            pack_bgra(0, 0, 0, 255),
            pack_bgra(128, 128, 128, 255),
            pack_bgra(255, 255, 255, 255),
        ]
    );

    // GrayscaleAlpha PNG
    let ga = [200, 128];
    let png_ga = encode_png(
        1,
        1,
        png::ColorType::GrayscaleAlpha,
        png::BitDepth::Eight,
        &ga,
        None,
    );
    let dec = decode_bytes(&png_ga, &DecodeOptions::default()).unwrap();
    assert!(!dec.is_opaque);
    // round(200*128/255)=100
    assert_eq!(dec.image.pixels[0], pack_bgra(100, 100, 100, 128));

    // 16-bit RGB PNG
    let rgb16 = [0xFFu8, 0xFF, 0x80, 0x00, 0x00, 0x00];
    let png_16 = encode_png(
        1,
        1,
        png::ColorType::Rgb,
        png::BitDepth::Sixteen,
        &rgb16,
        None,
    );
    let dec = decode_bytes(&png_16, &DecodeOptions::default()).unwrap();
    assert!(dec.is_opaque);
    assert_eq!(dec.image.pixels[0], pack_bgra(255, 128, 0, 255));

    // PNG with EXIF Rotate90 (6) on 2x1: [red, blue] -> 1x2 [red; blue]
    let exif = jpeg_enc::build_exif_orientation(6);
    let two_px = [255, 0, 0, 0, 0, 255];
    let png_rot = encode_png(
        2,
        1,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &two_px,
        Some(&exif[6..]), // raw TIFF payload without Exif\0\0
    );
    let dec = decode_bytes(&png_rot, &DecodeOptions::default()).unwrap();
    assert_eq!(dec.image.size, (1, 2));
    assert_eq!(
        &*dec.image.pixels,
        &[pack_bgra(255, 0, 0, 255), pack_bgra(0, 0, 255, 255)]
    );
}

#[test]
fn decodes_jpeg_with_exif_orientation_and_target_downscale() {
    let w = 64u16;
    let h = 32u16;
    let mut rgb = Vec::with_capacity(usize::from(w) * usize::from(h) * 3);
    for y in 0..h {
        for x in 0..w {
            let r = if x < w / 2 { 220 } else { 20 };
            let g = (y * 6) as u8;
            let b = if x < w / 2 { 30 } else { 210 };
            rgb.extend_from_slice(&[r, g, b]);
        }
    }
    let jpg = jpeg_enc::encode_jpeg_rgb(w, h, &rgb, Some(6)); // Rotate90 -> 32x64
    let dec = decode_bytes(&jpg, &DecodeOptions::default()).unwrap();
    assert_eq!(dec.format, ImageFormat::Jpeg);
    assert!(dec.is_opaque);
    assert!(dec.image.opaque);
    assert_eq!(dec.original_size, (32, 64));
    assert_eq!(dec.image.size, (32, 64));

    // Top row after Rotate90 came from left column (reddish).
    let top_px = dec.image.pixels[16];
    let top_r = (top_px >> 16) & 0xFF;
    let top_b = top_px & 0xFF;
    assert!(
        top_r > 180 && top_b < 80,
        "expected reddish top, got {top_px:#010x}"
    );

    // Bottom row came from right column (bluish).
    let bot_px = dec.image.pixels[63 * 32 + 16];
    let bot_r = (bot_px >> 16) & 0xFF;
    let bot_b = bot_px & 0xFF;
    assert!(
        bot_b > 180 && bot_r < 80,
        "expected bluish bottom, got {bot_px:#010x}"
    );

    // Downscale target fits oriented 32x64 inside 16x16 -> 8x16
    let scaled = decode_bytes(&jpg, &DecodeOptions::new().with_target(16, 16)).unwrap();
    assert_eq!(scaled.original_size, (32, 64));
    assert_eq!(scaled.image.size, (8, 16));
    assert!(scaled.is_opaque);
}

#[test]
fn decodes_webp_opaque_and_alpha() {
    let rgb = [10, 200, 30, 250, 40, 50];
    let webp_rgb = encode_webp(2, 1, WebpColorType::Rgb8, &rgb);
    let dec = decode_bytes(&webp_rgb, &DecodeOptions::default()).unwrap();
    assert_eq!(dec.format, ImageFormat::Webp);
    assert!(dec.is_opaque);
    assert!(dec.image.opaque);
    assert_eq!(
        &*dec.image.pixels,
        &[pack_bgra(10, 200, 30, 255), pack_bgra(250, 40, 50, 255)]
    );

    let rgba = [255, 0, 128, 128];
    let webp_rgba = encode_webp(1, 1, WebpColorType::Rgba8, &rgba);
    let dec = decode_bytes(&webp_rgba, &DecodeOptions::default()).unwrap();
    assert!(!dec.is_opaque);
    assert!(!dec.image.opaque);
    assert_eq!(dec.image.pixels[0], pack_bgra(128, 0, 64, 128));
}

#[test]
fn decodes_gif_static_and_detects_opacity() {
    let palette = [255, 0, 0, 0, 255, 0];
    let opaque_gif = encode_gif(
        2,
        1,
        &palette,
        None,
        &[GifFrameSpec {
            left: 0,
            top: 0,
            width: 2,
            height: 1,
            delay_cs: 0,
            dispose: DisposalMethod::Keep,
            transparent: None,
            indices: vec![0, 1],
        }],
    );
    let dec = decode_bytes(&opaque_gif, &DecodeOptions::default()).unwrap();
    assert_eq!(dec.format, ImageFormat::Gif);
    assert!(dec.is_opaque);
    assert!(dec.image.opaque);
    assert_eq!(
        &*dec.image.pixels,
        &[pack_bgra(255, 0, 0, 255), pack_bgra(0, 255, 0, 255)]
    );

    let trans_gif = encode_gif(
        2,
        1,
        &palette,
        None,
        &[GifFrameSpec {
            left: 0,
            top: 0,
            width: 2,
            height: 1,
            delay_cs: 0,
            dispose: DisposalMethod::Keep,
            transparent: Some(1),
            indices: vec![0, 1],
        }],
    );
    let dec = decode_bytes(&trans_gif, &DecodeOptions::default()).unwrap();
    assert!(!dec.is_opaque);
    assert!(!dec.image.opaque);
    assert_eq!(&*dec.image.pixels, &[pack_bgra(255, 0, 0, 255), 0]);
}

#[test]
fn detects_format_from_content_ignoring_extension() {
    let png = encode_png(
        1,
        1,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &[9, 8, 7],
        None,
    );
    let path =
        std::env::temp_dir().join(format!("mara-media-wrong-ext-{}.jpg", std::process::id()));
    std::fs::write(&path, &png).unwrap();
    let res = decode_file(&path, &DecodeOptions::default());
    let _ = std::fs::remove_file(&path);
    let dec = res.unwrap();
    assert_eq!(dec.format, ImageFormat::Png);
    assert_eq!(dec.image.pixels[0], pack_bgra(9, 8, 7, 255));
}

#[test]
fn downscale_preserves_premultiplied_alpha() {
    // 4x1: two opaque red, two transparent black -> downscale to 2x1 and 1x1.
    let rgba = [255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0];
    let png = encode_png(
        4,
        1,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        &rgba,
        None,
    );
    let dec = decode_bytes(&png, &DecodeOptions::new().with_target(1, 1)).unwrap();
    assert_eq!(dec.image.size, (1, 1));
    assert_eq!(dec.image.pixels[0], pack_bgra(128, 0, 0, 128));
}

#[test]
fn rejects_hostile_limits_and_unknown_format() {
    assert!(matches!(
        decode_bytes(b"not an image", &DecodeOptions::default()),
        Err(MediaError::UnsupportedFormat)
    ));

    let rgb = vec![128u8; 32 * 32 * 3];
    let png = encode_png(
        32,
        32,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &rgb,
        None,
    );

    let limits = DecodeLimits {
        max_width: 16,
        ..Default::default()
    };
    assert!(matches!(
        decode_bytes(&png, &DecodeOptions::new().with_limits(limits)),
        Err(MediaError::LimitExceeded { .. })
    ));

    let limits = DecodeLimits {
        max_pixels: 100,
        ..Default::default()
    };
    assert!(matches!(
        decode_bytes(&png, &DecodeOptions::new().with_limits(limits)),
        Err(MediaError::LimitExceeded { .. })
    ));

    let limits = DecodeLimits {
        max_memory_bytes: 512,
        ..Default::default()
    };
    assert!(matches!(
        decode_bytes(&png, &DecodeOptions::new().with_limits(limits)),
        Err(MediaError::LimitExceeded { .. })
    ));

    let limits = DecodeLimits {
        max_file_bytes: 10,
        ..Default::default()
    };
    assert!(matches!(
        decode_bytes(&png, &DecodeOptions::new().with_limits(limits)),
        Err(MediaError::LimitExceeded { .. })
    ));
}

#[test]
fn default_options_assign_distinct_unique_ids_and_preserve_explicit_id() {
    let opts = DecodeOptions::default();
    assert_eq!(opts.id, ImageId(0));
    assert_eq!(DecodeOptions::default().id, opts.id);

    let red_png = encode_png(
        4,
        4,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &[255, 0, 0].repeat(16),
        None,
    );
    let green_png = encode_png(
        4,
        4,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &[0, 255, 0].repeat(16),
        None,
    );

    let red = decode_bytes(&red_png, &opts).unwrap();
    let green = decode_bytes(&green_png, &opts).unwrap();
    assert_ne!(red.image.id, ImageId(0));
    assert_ne!(green.image.id, ImageId(0));
    assert_ne!(red.image.id, green.image.id);
    assert_eq!(red.image.pixels[0], 0xffff_0000);
    assert_eq!(green.image.pixels[0], 0xff00_ff00);

    let explicit = decode_bytes(
        &red_png,
        &DecodeOptions::new().with_identity(ImageId(99), 3),
    )
    .unwrap();
    assert_eq!(explicit.image.id, ImageId(99));
    assert_eq!(explicit.image.revision, 3);
}
