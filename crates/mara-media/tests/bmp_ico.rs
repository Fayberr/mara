mod common;

use common::encode_png;
use mara_media::{DecodeLimits, DecodeOptions, ImageFormat, MediaError, decode_bytes, probe_size};

const RED: u32 = 0xffff0000;
const GREEN: u32 = 0xff00ff00;
const BLUE: u32 = 0xff0000ff;
const BLACK: u32 = 0xff000000;

fn dib(header: usize, width: i32, height: i32, depth: u16, compression: u32) -> Vec<u8> {
    let mut bytes = vec![0; header];
    bytes[..4].copy_from_slice(&(header as u32).to_le_bytes());
    if header == 12 {
        bytes[4..6].copy_from_slice(&(width as u16).to_le_bytes());
        bytes[6..8].copy_from_slice(&(height as u16).to_le_bytes());
        bytes[8..10].copy_from_slice(&1u16.to_le_bytes());
        bytes[10..12].copy_from_slice(&depth.to_le_bytes());
    } else {
        bytes[4..8].copy_from_slice(&width.to_le_bytes());
        bytes[8..12].copy_from_slice(&height.to_le_bytes());
        bytes[12..14].copy_from_slice(&1u16.to_le_bytes());
        bytes[14..16].copy_from_slice(&depth.to_le_bytes());
        bytes[16..20].copy_from_slice(&compression.to_le_bytes());
    }
    bytes
}

fn bmp(mut dib: Vec<u8>, rows: &[u8]) -> Vec<u8> {
    let offset = 14 + dib.len() as u32;
    let mut bytes = b"BM".to_vec();
    bytes.extend((offset + rows.len() as u32).to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend(offset.to_le_bytes());
    bytes.append(&mut dib);
    bytes.extend(rows);
    bytes
}

fn palette_dib(depth: u16, w: i32, h: i32, compression: u32) -> Vec<u8> {
    let mut bytes = dib(40, w, h, depth, compression);
    let colors = if depth == 1 { 2u32 } else { 4u32 };
    bytes[32..36].copy_from_slice(&colors.to_le_bytes());
    for color in [BLACK, RED, GREEN, BLUE].into_iter().take(colors as usize) {
        bytes.extend((color & 0x00ffffff).to_le_bytes());
    }
    bytes
}

fn ico(entries: &[(u32, u32, u16, Vec<u8>)]) -> Vec<u8> {
    let mut bytes = vec![0, 0, 1, 0];
    bytes.extend((entries.len() as u16).to_le_bytes());
    let mut offset = 6 + entries.len() as u32 * 16;
    for (w, h, depth, data) in entries {
        bytes.extend([*w as u8, *h as u8, 0, 0, 1, 0]);
        bytes.extend(depth.to_le_bytes());
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, _, _, data) in entries {
        bytes.extend(data);
    }
    bytes
}

fn check(bytes: &[u8], format: ImageFormat, size: (u32, u32), pixels: &[u32]) {
    let result = decode_bytes(bytes, &DecodeOptions::default()).expect("decode");
    assert_eq!(result.format, format);
    assert_eq!(probe_size(bytes, &DecodeLimits::default()), Some(size));
    assert_eq!(result.original_size, size);
    assert_eq!(&*result.image.pixels, pixels);
    assert_eq!(
        result.is_opaque,
        pixels.iter().all(|pixel| pixel >> 24 == 255)
    );
}

#[test]
fn bmp_ico_indexed_rows_unpack_high_bits_and_ignore_palette_reserved_bytes() {
    for (depth, src, want) in [
        (1, [0xa0, 0, 0, 0], [RED, BLACK, RED]),
        (4, [0x12, 0x30, 0, 0], [RED, GREEN, BLUE]),
        (8, [1, 2, 3, 0], [RED, GREEN, BLUE]),
    ] {
        let mut header = palette_dib(depth, 3, 1, 0);
        header[47] = 126;
        check(&bmp(header, &src), ImageFormat::Bmp, (3, 1), &want);
    }
    let mut core = dib(12, 3, 1, 1, 0);
    core.extend([0, 0, 0, 0, 0, 255]);
    check(
        &bmp(core, &[0xa0, 0, 0, 0]),
        ImageFormat::Bmp,
        (3, 1),
        &[RED, BLACK, RED],
    );
}

#[test]
fn bmp_ico_rgb_rows_follow_height_sign_and_padding() {
    for (height, rows) in [
        (2, [0, 255, 0, 19, 0, 0, 255, 23]),
        (-2, [0, 0, 255, 19, 0, 255, 0, 23]),
    ] {
        check(
            &bmp(dib(40, 1, height, 24, 0), &rows),
            ImageFormat::Bmp,
            (1, 2),
            &[RED, GREEN],
        );
    }
    check(
        &bmp(dib(40, 2, 1, 16, 0), &[0, 0xfc, 0xe0, 3]),
        ImageFormat::Bmp,
        (2, 1),
        &[RED, GREEN],
    );
    check(
        &bmp(dib(40, 2, 1, 32, 0), &[0, 0, 255, 0, 255, 0, 0, 32]),
        ImageFormat::Bmp,
        (2, 1),
        &[RED, BLUE],
    );
}

#[test]
fn bmp_ico_bitfields_support_external_and_v3_through_v5_masks() {
    let mut external = dib(40, 2, -1, 16, 3);
    for mask in [0xf800u32, 0x07e0, 0x001f] {
        external.extend(mask.to_le_bytes());
    }
    check(
        &bmp(external, &[0, 0xf8, 0xe0, 7]),
        ImageFormat::Bmp,
        (2, 1),
        &[RED, GREEN],
    );

    let mut v2 = dib(52, 1, 1, 16, 3);
    v2[40..52].copy_from_slice(&[0x1f, 0, 0, 0, 0xe0, 7, 0, 0, 0, 0xf8, 0, 0]);
    check(&bmp(v2, &[0x1f, 0, 0, 0]), ImageFormat::Bmp, (1, 1), &[RED]);

    for (header, compression) in [(40, 6), (56, 3), (108, 3), (124, 3)] {
        let mut fields = dib(header, 2, 1, 32, compression);
        fields.resize(header.max(56), 0);
        for (i, mask) in [0xffu32, 0xff00, 0xff0000, 0xff000000]
            .into_iter()
            .enumerate()
        {
            fields[40 + i * 4..44 + i * 4].copy_from_slice(&mask.to_le_bytes());
        }
        check(
            &bmp(fields, &[255, 0, 0, 128, 255, 255, 255, 0]),
            ImageFormat::Bmp,
            (2, 1),
            &[0x80800000, 0],
        );
    }
}

#[test]
fn bmp_ico_rle_handles_runs_literals_deltas_and_padding() {
    let rle8 = [
        2, 1, 0, 2, 1, 0, 1, 2, 0, 0, 0, 3, 3, 2, 1, 99, 1, 2, 0, 0, 0, 1,
    ];
    check(
        &bmp(palette_dib(8, 4, 2, 1), &rle8),
        ImageFormat::Bmp,
        (4, 2),
        &[BLUE, GREEN, RED, GREEN, RED, RED, BLACK, GREEN],
    );
    let rle4 = [6, 0x12, 0, 0, 0, 5, 0x32, 0x13, 0x20, 99, 1, 0x10, 0, 1];
    check(
        &bmp(palette_dib(4, 6, 2, 2), &rle4),
        ImageFormat::Bmp,
        (6, 2),
        &[
            BLUE, GREEN, RED, BLUE, GREEN, RED, RED, GREEN, RED, GREEN, RED, GREEN,
        ],
    );
}

#[test]
fn bmp_flaws_that_browsers_overlook_do_not_matter() {
    // Runs and literals that go on past the right edge.
    let stream = [3, 1, 4, 2, 0, 0, 2, 3, 0, 4, 1, 2, 3, 1, 0, 1];
    let long = bmp(palette_dib(8, 4, 2, 1), &stream);
    let pixels = [BLUE, BLUE, RED, GREEN, RED, RED, RED, GREEN];
    check(&long, ImageFormat::Bmp, (4, 2), &pixels);
    // A file size and a size of the compressed rows that are not true.
    for size in [1u32, 60, 1 << 30] {
        let mut wrong = long.clone();
        wrong[2..6].copy_from_slice(&size.to_le_bytes());
        wrong[34..38].copy_from_slice(&(1u32 << 30).to_le_bytes());
        check(&wrong, ImageFormat::Bmp, (4, 2), &pixels);
    }
}

#[test]
fn bmp_ico_icons_apply_legacy_and_masks_or_use_real_alpha() {
    let mut indexed = palette_dib(1, 3, 4, 0);
    indexed.extend([0xa0, 0, 0, 0, 0xe0, 0, 0, 0, 0x20, 0, 0, 0, 0x80, 0, 0, 0]);
    check(
        &ico(&[(3, 2, 1, indexed)]),
        ImageFormat::Ico,
        (3, 2),
        &[0, RED, RED, RED, BLACK, 0],
    );

    let mut legacy = dib(40, 2, 2, 32, 0);
    legacy.extend([0, 0, 255, 0, 255, 0, 0, 0, 0x80, 0, 0, 0]);
    check(
        &ico(&[(2, 1, 32, legacy)]),
        ImageFormat::Ico,
        (2, 1),
        &[0, BLUE],
    );

    let mut alpha = dib(40, 2, 2, 32, 0);
    alpha.extend([0, 0, 255, 128, 255, 0, 0, 0, 0x80, 0, 0, 0]);
    check(
        &ico(&[(2, 1, 32, alpha)]),
        ImageFormat::Ico,
        (2, 1),
        &[0x80800000, 0],
    );
}

#[test]
fn bmp_ico_target_picks_smallest_adequate_entry_and_prefers_depth_on_ties() {
    let png = |side: u32, color: [u8; 3]| {
        encode_png(
            side,
            side,
            png::ColorType::Rgb,
            png::BitDepth::Eight,
            &color.repeat((side * side) as usize),
            None,
        )
    };
    let mut small = dib(40, 1, 2, 24, 0);
    small.extend([0, 0, 255, 0, 0, 0, 0, 0]);
    let bytes = ico(&[
        (1, 1, 24, small),
        (4, 4, 24, png(4, [255, 0, 0])),
        (4, 4, 32, png(4, [0, 0, 255])),
        (256, 256, 0, png(256, [0, 255, 0])),
    ]);
    for (target, original, output, pixel) in [
        (Some((1, 1)), 1, 1, RED),
        (Some((2, 2)), 4, 2, BLUE),
        (Some((4, 4)), 4, 4, BLUE),
        (Some((512, 512)), 256, 256, GREEN),
        (None, 256, 256, GREEN),
    ] {
        let options = DecodeOptions {
            target,
            ..Default::default()
        };
        let result = decode_bytes(&bytes, &options).expect("icon");
        assert_eq!(result.format, ImageFormat::Ico);
        assert_eq!(result.original_size, (original, original));
        assert_eq!(result.image.size, (output, output));
        assert!(result.image.pixels.iter().all(|&p| p == pixel));
    }
    assert_eq!(
        probe_size(&bytes, &DecodeLimits::default()),
        Some((256, 256))
    );

    let path = std::env::temp_dir().join(format!("mara-media-icon-{}.ico", std::process::id()));
    std::fs::write(&path, &bytes).expect("write fixture");
    let loader = mara_media::ImageLoader::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let size_message = tx.clone();
    loader.load_file_sized(
        path.clone(),
        Some((2, 2)),
        DecodeLimits::default(),
        move |size| size_message.send(size).expect("header message"),
        move |decoded| {
            tx.send(decoded.expect("loaded icon").original_size)
                .expect("decoded message")
        },
    );
    let timeout = std::time::Duration::from_secs(5);
    assert_eq!(rx.recv_timeout(timeout), Ok((4, 4)));
    assert_eq!(rx.recv_timeout(timeout), Ok((4, 4)));
    std::fs::remove_file(path).expect("remove fixture");
}

#[test]
fn bmp_ico_honor_limits_and_reject_invalid_masks_and_runs() {
    let bmp_data = bmp(dib(40, 2, 1, 24, 0), &[0; 8]);
    let mut icon_dib = dib(40, 2, 2, 24, 0);
    icon_dib.extend([0; 12]);
    let icon_data = ico(&[(2, 1, 24, icon_dib)]);
    for data in [&bmp_data, &icon_data] {
        for limits in [
            DecodeLimits {
                max_width: 1,
                ..Default::default()
            },
            DecodeLimits {
                max_pixels: 1,
                ..Default::default()
            },
            DecodeLimits {
                max_memory_bytes: 7,
                ..Default::default()
            },
            DecodeLimits {
                max_file_bytes: 10,
                ..Default::default()
            },
        ] {
            assert!(matches!(
                decode_bytes(data, &DecodeOptions::default().with_limits(limits)),
                Err(MediaError::LimitExceeded { .. })
            ));
        }
    }
    let mut fields = dib(40, 1, 1, 16, 3);
    for mask in [0x7c00u32, 0x7c00, 0x1f] {
        fields.extend(mask.to_le_bytes());
    }
    assert!(decode_bytes(&bmp(fields, &[0; 4]), &DecodeOptions::default()).is_err());
    for stream in [&[0, 2, 0, 2, 0, 1][..], &[1, 5, 0, 1], &[1, 1]] {
        assert!(
            decode_bytes(
                &bmp(palette_dib(8, 4, 1, 1), stream),
                &DecodeOptions::default()
            )
            .is_err()
        );
    }
}

#[test]
fn bmp_ico_truncated_random_and_mutated_inputs_do_not_panic() {
    let mut icon = dib(40, 1, 2, 24, 0);
    icon.extend([0; 8]);
    let valid = [bmp(dib(40, 1, 1, 24, 0), &[0; 4]), ico(&[(1, 1, 24, icon)])];
    let limits = DecodeLimits {
        max_width: 32,
        max_height: 32,
        ..Default::default()
    };
    let opts = DecodeOptions::default().with_limits(limits);
    for file in &valid {
        for end in 0..file.len() {
            assert!(
                decode_bytes(&file[..end], &opts).is_err(),
                "prefix length {end}"
            );
            let _ = probe_size(&file[..end], &limits);
        }
        for pos in 0..file.len() {
            let mut mutated = file.clone();
            for byte in [0, 1, 0x80, 0xff] {
                mutated[pos] = byte;
                let _ = decode_bytes(&mutated, &opts);
                let _ = probe_size(&mutated, &limits);
            }
        }
    }
    let mut state = 0x1234_5678u32;
    for len in 0..1024 {
        for signature in [&b"BM"[..], &[0, 0, 1, 0]] {
            let mut bytes = signature.to_vec();
            for _ in 0..len % 160 {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                bytes.push(state as u8);
            }
            let _ = decode_bytes(&bytes, &opts);
            let _ = probe_size(&bytes, &limits);
        }
    }
}
