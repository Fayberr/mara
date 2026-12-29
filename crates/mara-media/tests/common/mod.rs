#![allow(dead_code)]

pub mod jpeg_enc;

use gif::{DisposalMethod, Encoder, Frame, Repeat};
use image_webp::{ColorType as WebpColorType, WebPEncoder};
use std::borrow::Cow;
use std::io::Cursor;

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn next_usize(&mut self, upper: usize) -> usize {
        if upper == 0 {
            0
        } else {
            (self.next_u64() as usize) % upper
        }
    }
}

pub fn encode_png(
    width: u32,
    height: u32,
    color_type: png::ColorType,
    bit_depth: png::BitDepth,
    pixels: &[u8],
    exif: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color_type);
        encoder.set_depth(bit_depth);
        let mut writer = encoder.write_header().expect("png header");
        if let Some(exif_bytes) = exif {
            writer
                .write_chunk(png::chunk::ChunkType(*b"eXIf"), exif_bytes)
                .expect("exif chunk");
        }
        writer.write_image_data(pixels).expect("png data");
    }
    out
}

pub fn encode_webp(width: u32, height: u32, color: WebpColorType, pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let encoder = WebPEncoder::new(Cursor::new(&mut out));
    encoder
        .encode(pixels, width, height, color)
        .expect("webp encode");
    out
}

/// Wraps a lossless VP8L WebP payload into an extended animated WebP container.
pub fn build_animated_webp(
    width: u32,
    height: u32,
    loop_count: u16,
    frames: &[(&[u8], u32)], // (encoded lossless WebP file bytes, duration_ms)
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(b"WEBP");

    // VP8X chunk: flags (animation = 0x02 | alpha = 0x10), 3 reserved, w-1 (24-bit LE), h-1 (24-bit LE).
    let mut vp8x = [0u8; 10];
    vp8x[0] = 0x12;
    let wm1 = (width - 1).to_le_bytes();
    let hm1 = (height - 1).to_le_bytes();
    vp8x[4..7].copy_from_slice(&wm1[0..3]);
    vp8x[7..10].copy_from_slice(&hm1[0..3]);
    write_riff_chunk(&mut body, *b"VP8X", &vp8x);

    // ANIM chunk: bgra (4 bytes), loop count (u16 LE; 0 = infinite).
    let mut anim = [0u8; 6];
    anim[4..6].copy_from_slice(&loop_count.to_le_bytes());
    write_riff_chunk(&mut body, *b"ANIM", &anim);

    for &(webp_bytes, duration_ms) in frames {
        let vp8l_payload = extract_riff_chunk(webp_bytes, *b"VP8L").expect("VP8L chunk");
        let mut anmf = Vec::new();
        anmf.extend_from_slice(&[0, 0, 0]); // x_offset / 2
        anmf.extend_from_slice(&[0, 0, 0]); // y_offset / 2
        anmf.extend_from_slice(&wm1[0..3]);
        anmf.extend_from_slice(&hm1[0..3]);
        anmf.extend_from_slice(&duration_ms.to_le_bytes()[0..3]);
        anmf.push(0x02); // do not blend, dispose to none
        write_riff_chunk(&mut anmf, *b"VP8L", vp8l_payload);
        write_riff_chunk(&mut body, *b"ANMF", &anmf);
    }

    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

fn write_riff_chunk(out: &mut Vec<u8>, fourcc: [u8; 4], payload: &[u8]) {
    out.extend_from_slice(&fourcc);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
}

fn extract_riff_chunk(bytes: &[u8], target: [u8; 4]) -> Option<&[u8]> {
    let mut pos = 12usize;
    while let Some(hdr) = bytes.get(pos..pos + 8) {
        let fourcc = &hdr[0..4];
        let size = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
        let payload = bytes.get(pos + 8..pos + 8 + size)?;
        if fourcc == target {
            return Some(payload);
        }
        pos = pos + 8 + size + (size & 1);
    }
    None
}

pub struct GifFrameSpec {
    pub left: u16,
    pub top: u16,
    pub width: u16,
    pub height: u16,
    pub delay_cs: u16,
    pub dispose: DisposalMethod,
    pub transparent: Option<u8>,
    pub indices: Vec<u8>,
}

pub fn encode_gif(
    width: u16,
    height: u16,
    palette: &[u8],
    repeat: Option<Repeat>,
    frames: &[GifFrameSpec],
) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = Encoder::new(&mut out, width, height, palette).expect("gif header");
        if let Some(rep) = repeat {
            encoder.set_repeat(rep).expect("gif repeat");
        }
        for spec in frames {
            let frame = Frame {
                delay: spec.delay_cs,
                dispose: spec.dispose,
                transparent: spec.transparent,
                left: spec.left,
                top: spec.top,
                width: spec.width,
                height: spec.height,
                buffer: Cow::Borrowed(&spec.indices),
                ..Frame::default()
            };
            encoder.write_frame(&frame).expect("gif frame");
        }
    }
    out
}

pub fn pack_bgra(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}
