//! The size read from a header is the size the picture decodes to, header and
//! pixels arrive one after the other for a file, and a cache drops only what
//! nobody else holds.

mod common;

use common::{GifFrameSpec, encode_gif, encode_png, encode_webp, jpeg_enc};
use mara_media::{
    DecodeLimits, DecodeOptions, ImageCache, ImageKey, ImageLoader, decode_bytes, probe_size,
};
use std::sync::mpsc;
use std::time::Duration;

/// The header says what the decode says.
fn agrees(name: &str, bytes: &[u8], expected: (u32, u32)) {
    let decoded = decode_bytes(bytes, &DecodeOptions::default()).expect(name);
    assert_eq!(decoded.original_size, expected, "{name}");
    assert_eq!(
        probe_size(bytes, &DecodeLimits::default()),
        Some(expected),
        "{name}"
    );
}

fn png(width: u32, height: u32, exif: Option<&[u8]>) -> Vec<u8> {
    encode_png(
        width,
        height,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &vec![90; (width * height * 3) as usize],
        exif,
    )
}

#[test]
fn the_header_gives_the_decoded_size_of_every_format() {
    agrees("png", &png(31, 17, None), (31, 17));
    let turned = jpeg_enc::build_exif_orientation(6);
    agrees("turned png", &png(31, 17, Some(&turned[6..])), (17, 31));
    let rgb = vec![120; 40 * 24 * 3];
    agrees(
        "jpeg",
        &jpeg_enc::encode_jpeg_rgb(40, 24, &rgb, None),
        (40, 24),
    );
    for orientation in 1..=8 {
        let size = if orientation <= 4 { (40, 24) } else { (24, 40) };
        agrees(
            &format!("jpeg orientation {orientation}"),
            &jpeg_enc::encode_jpeg_rgb(40, 24, &rgb, Some(orientation)),
            size,
        );
    }
    agrees(
        "webp",
        &encode_webp(23, 41, image_webp::ColorType::Rgb8, &vec![7; 23 * 41 * 3]),
        (23, 41),
    );
    let frame = GifFrameSpec {
        left: 0,
        top: 0,
        width: 13,
        height: 9,
        delay_cs: 10,
        dispose: gif::DisposalMethod::Keep,
        transparent: None,
        indices: vec![0; 13 * 9],
    };
    agrees(
        "gif",
        &encode_gif(13, 9, &[0, 0, 0, 255, 255, 255], None, &[frame]),
        (13, 9),
    );
}

#[test]
fn a_header_that_cannot_be_trusted_gives_no_size() {
    let limits = DecodeLimits::default();
    assert_eq!(probe_size(b"", &limits), None);
    assert_eq!(probe_size(b"not a picture at all", &limits), None);
    let whole = png(31, 17, None);
    assert_eq!(probe_size(&whole[..20], &limits), None, "cut in the header");
    let small = DecodeLimits {
        max_width: 30,
        ..limits
    };
    assert_eq!(probe_size(&whole, &small), None, "over the limits");
    let short = DecodeLimits {
        max_file_bytes: 8,
        ..limits
    };
    assert_eq!(probe_size(&whole, &short), None, "too large a file");
    let mut huge = b"GIF89a".to_vec();
    huge.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0]);
    assert_eq!(probe_size(&huge, &limits), None, "65535 by 65535");
}

#[test]
fn a_file_delivers_its_size_before_its_pixels() {
    let path = std::env::temp_dir().join(format!("mara-media-size-{}.png", std::process::id()));
    std::fs::write(&path, png(31, 17, None)).expect("write");
    let loader = ImageLoader::new();
    let (tx, rx) = mpsc::channel();
    let pixels = tx.clone();
    loader.load_file_sized(
        path.clone(),
        Some((10, 10)),
        DecodeLimits::default(),
        move |size| tx.send((size, false)).expect("size"),
        move |result| {
            let decoded = result.expect("decode");
            pixels.send((decoded.original_size, true)).expect("pixels");
        },
    );
    let wait = Duration::from_secs(5);
    assert_eq!(rx.recv_timeout(wait), Ok(((31, 17), false)));
    assert_eq!(rx.recv_timeout(wait), Ok(((31, 17), true)));
    std::fs::remove_file(path).expect("remove");
}

#[test]
fn only_a_request_that_has_not_started_is_cancelled_as_queued() {
    let loader = ImageLoader::with_config(1, Duration::from_millis(200));
    let (started_tx, started) = mpsc::channel();
    let (go, wait) = mpsc::channel::<()>();
    let limits = DecodeLimits::default();
    let running = loader.load_bytes(png(2, 2, None), None, limits, move |_| {
        started_tx.send(()).expect("started");
        wait.recv().expect("go");
    });
    started
        .recv_timeout(Duration::from_secs(5))
        .expect("started");

    let (done_tx, done) = mpsc::channel();
    let dropped = done_tx.clone();
    let queued = loader.load_bytes(png(3, 3, None), None, limits, move |_| {
        dropped.send(3).expect("queued");
    });
    loader.load_bytes(png(4, 4, None), None, limits, move |_| {
        done_tx.send(4).expect("kept");
    });
    assert!(!running.cancel_if_queued(), "it is being worked on");
    assert!(!running.is_cancelled());
    assert!(queued.cancel_if_queued());
    assert!(queued.is_cancelled());
    go.send(()).expect("release");
    assert_eq!(done.recv_timeout(Duration::from_secs(5)), Ok(4));
    assert!(done.try_recv().is_err(), "the cancelled one never ran");
}

#[test]
fn eviction_of_unshared_entries_spares_what_is_held_elsewhere() {
    let mut cache = ImageCache::new(1 << 20);
    let decoded = |n: u32| decode_bytes(&png(n, 2, None), &DecodeOptions::default()).expect("png");
    let keys = [1, 2, 3, 4].map(|n| ImageKey::hash(n, None));
    let held = decoded(10);
    cache.insert(keys[0].clone(), decoded(10));
    cache.insert(keys[1].clone(), held.clone());
    cache.insert(keys[2].clone(), decoded(10));
    cache.insert(keys[3].clone(), decoded(10));
    assert_eq!(cache.bytes_used(), 320);

    // The oldest goes, the held one stays, the next oldest goes.
    assert_eq!(cache.evict_unshared(81), 160);
    assert!(cache.peek(&keys[0]).is_none() && cache.peek(&keys[2]).is_none());
    assert!(cache.peek(&keys[1]).is_some() && cache.peek(&keys[3]).is_some());
    assert_eq!(cache.evict_unshared(1000), 80, "only what is unshared");
    assert_eq!(cache.bytes_used(), 80);
}
