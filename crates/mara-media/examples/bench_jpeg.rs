//! Benchmark: decode a 12 MP (4000x3000) JPEG straight to 800 px and report elapsed time and peak RSS.

#[allow(dead_code)]
#[path = "../tests/common/jpeg_enc.rs"]
mod jpeg_enc;

use mara_media::{DecodeOptions, decode_bytes};
use std::time::Instant;

fn read_proc_status_kb(key: &str) -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            return rest.split_whitespace().next()?.parse().ok();
        }
    }
    None
}

fn generate_12mp_jpeg() -> Vec<u8> {
    let w = 4000u16;
    let h = 3000u16;
    let mut rgb = vec![0u8; usize::from(w) * usize::from(h) * 3];
    for y in 0..usize::from(h) {
        let row = &mut rgb[y * usize::from(w) * 3..(y + 1) * usize::from(w) * 3];
        for x in 0..usize::from(w) {
            let i = x * 3;
            row[i] = ((x * 255) / usize::from(w)) as u8;
            row[i + 1] = ((y * 255) / usize::from(h)) as u8;
            row[i + 2] = (((x ^ y) * 3) & 0xFF) as u8;
        }
    }
    jpeg_enc::encode_jpeg_rgb(w, h, &rgb, None)
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "scaled".into());

    if mode == "gen" {
        let out_path = std::env::args().nth(2).expect("output path");
        let jpeg = generate_12mp_jpeg();
        std::fs::write(&out_path, &jpeg).expect("write jpeg");
        println!("wrote {out_path} ({} bytes)", jpeg.len());
        return;
    }

    let input = if mode == "file-scaled" || mode == "file-full" {
        let path = std::env::args().nth(2).expect("jpeg path");
        std::fs::read(&path).expect("read jpeg")
    } else {
        generate_12mp_jpeg()
    };

    let rss_before = read_proc_status_kb("VmRSS:");
    let hwm_before = read_proc_status_kb("VmHWM:");

    let opts = if mode.ends_with("full") {
        DecodeOptions::new()
    } else {
        DecodeOptions::new().with_target(800, 800)
    };

    let start = Instant::now();
    let decoded = decode_bytes(&input, &opts).expect("decode jpeg");
    let elapsed = start.elapsed();

    let rss_after = read_proc_status_kb("VmRSS:");
    let hwm_after = read_proc_status_kb("VmHWM:");

    println!(
        "mode={mode} input={} bytes orig={:?} out={:?} opaque={} time={:.2} ms rss_before={rss_before:?} kB rss_after={rss_after:?} kB hwm_before={hwm_before:?} kB hwm_after={hwm_after:?} kB",
        input.len(),
        decoded.original_size,
        decoded.image.size,
        decoded.is_opaque,
        elapsed.as_secs_f64() * 1000.0
    );
}
