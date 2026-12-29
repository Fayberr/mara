//! Minimal pure-Rust baseline JPEG encoder for tests and benchmarks.
//! Encodes RGB8 images as baseline sequential 4:4:4 YCbCr JPEGs with optional EXIF orientation.

use std::f32::consts::PI;

#[rustfmt::skip]
const ZIGZAG: [usize; 64] = [
     0,  1,  8, 16,  9,  2,  3, 10,
    17, 24, 32, 25, 18, 11,  4,  5,
    12, 19, 26, 33, 40, 48, 41, 34,
    27, 20, 13,  6,  7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36,
    29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46,
    53, 60, 61, 54, 47, 55, 62, 63,
];

#[rustfmt::skip]
const STD_LUMA_QUANT: [u8; 64] = [
    16, 11, 10, 16,  24,  40,  51,  61,
    12, 12, 14, 19,  26,  58,  60,  55,
    14, 13, 16, 24,  40,  57,  69,  56,
    14, 17, 22, 29,  51,  87,  80,  62,
    18, 22, 37, 56,  68, 109, 103,  77,
    24, 35, 55, 64,  81, 104, 113,  92,
    49, 64, 78, 87, 103, 121, 120, 101,
    72, 92, 95, 98, 112, 100, 103,  99,
];

#[rustfmt::skip]
const STD_CHROMA_QUANT: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99,
    18, 21, 26, 66, 99, 99, 99, 99,
    24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
];

// Standard Annex K Huffman tables (Y DC, Y AC, C DC, C AC).
const DC_LUMA_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
const DC_LUMA_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const DC_CHROMA_BITS: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
const DC_CHROMA_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

const AC_LUMA_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7D];
#[rustfmt::skip]
const AC_LUMA_VALS: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12,
    0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xA1, 0x08,
    0x23, 0x42, 0xB1, 0xC1, 0x15, 0x52, 0xD1, 0xF0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0A, 0x16,
    0x17, 0x18, 0x19, 0x1A, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2A, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39,
    0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59,
    0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79,
    0x7A, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98,
    0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7,
    0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6,
    0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3, 0xC4, 0xC5,
    0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4,
    0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xE1, 0xE2,
    0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA,
    0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
    0xF9, 0xFA,
];

const AC_CHROMA_BITS: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77];
#[rustfmt::skip]
const AC_CHROMA_VALS: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21,
    0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
    0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91,
    0xA1, 0xB1, 0xC1, 0x09, 0x23, 0x33, 0x52, 0xF0,
    0x15, 0x62, 0x72, 0xD1, 0x0A, 0x16, 0x24, 0x34,
    0xE1, 0x25, 0xF1, 0x17, 0x18, 0x19, 0x1A, 0x26,
    0x27, 0x28, 0x29, 0x2A, 0x35, 0x36, 0x37, 0x38,
    0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58,
    0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
    0x69, 0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78,
    0x79, 0x7A, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8A, 0x92, 0x93, 0x94, 0x95, 0x96,
    0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5,
    0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4,
    0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3,
    0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2,
    0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA,
    0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9,
    0xEA, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
    0xF9, 0xFA,
];

struct HuffTable {
    codes: [u16; 256],
    lens: [u8; 256],
}

impl HuffTable {
    fn build(bits: &[u8; 16], vals: &[u8]) -> Self {
        let mut codes = [0u16; 256];
        let mut lens = [0u8; 256];
        let mut code = 0u16;
        let mut idx = 0usize;
        for (len_idx, &count) in bits.iter().enumerate() {
            let bit_len = (len_idx + 1) as u8;
            for _ in 0..count {
                let sym = vals[idx] as usize;
                codes[sym] = code;
                lens[sym] = bit_len;
                code += 1;
                idx += 1;
            }
            code <<= 1;
        }
        Self { codes, lens }
    }
}

struct BitWriter {
    out: Vec<u8>,
    buf: u32,
    bits: u8,
}

impl BitWriter {
    fn new(out: Vec<u8>) -> Self {
        Self {
            out,
            buf: 0,
            bits: 0,
        }
    }

    fn write_bits(&mut self, value: u16, count: u8) {
        self.buf = (self.buf << count) | u32::from(value);
        self.bits += count;
        while self.bits >= 8 {
            self.bits -= 8;
            let byte = (self.buf >> self.bits) as u8;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0x00);
            }
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            let pad = 8 - self.bits;
            self.write_bits((1u16 << pad) - 1, pad);
        }
        self.out
    }
}

fn category_and_bits(v: i32) -> (u8, u16) {
    if v == 0 {
        return (0, 0);
    }
    let abs = v.unsigned_abs();
    let cat = (32 - abs.leading_zeros()) as u8;
    let bits = if v > 0 {
        abs as u16
    } else {
        ((1u32 << cat) - 1 - abs) as u16
    };
    (cat, bits)
}

fn make_cos_table() -> [[f32; 8]; 8] {
    let mut t = [[0.0f32; 8]; 8];
    for (u, row) in t.iter_mut().enumerate() {
        for (x, cell) in row.iter_mut().enumerate() {
            let cu = if u == 0 { 0.5f32.sqrt() } else { 1.0 };
            *cell = 0.5 * cu * (((2 * x + 1) as f32 * u as f32 * PI) / 16.0).cos();
        }
    }
    t
}

fn fdct_quant(block: &[f32; 64], quant: &[f32; 64], cos: &[[f32; 8]; 8]) -> [i32; 64] {
    let mut tmp = [0.0f32; 64];
    for y in 0..8 {
        for u in 0..8 {
            let mut s = 0.0f32;
            for x in 0..8 {
                s += block[y * 8 + x] * cos[u][x];
            }
            tmp[y * 8 + u] = s;
        }
    }
    let mut out = [0i32; 64];
    for v in 0..8 {
        for u in 0..8 {
            let mut s = 0.0f32;
            for y in 0..8 {
                s += tmp[y * 8 + u] * cos[v][y];
            }
            let q = (s * quant[v * 8 + u]).round() as i32;
            out[v * 8 + u] = q;
        }
    }
    out
}

fn encode_block(
    bw: &mut BitWriter,
    coeffs: &[i32; 64],
    prev_dc: &mut i32,
    dc_table: &HuffTable,
    ac_table: &HuffTable,
) {
    let diff = coeffs[0] - *prev_dc;
    *prev_dc = coeffs[0];
    let (cat, bits) = category_and_bits(diff);
    bw.write_bits(dc_table.codes[cat as usize], dc_table.lens[cat as usize]);
    if cat > 0 {
        bw.write_bits(bits, cat);
    }

    let mut zero_run = 0u8;
    for &zi in &ZIGZAG[1..] {
        let v = coeffs[zi];
        if v == 0 {
            zero_run += 1;
        } else {
            while zero_run >= 16 {
                bw.write_bits(ac_table.codes[0xF0], ac_table.lens[0xF0]);
                zero_run -= 16;
            }
            let (cat, bits) = category_and_bits(v);
            let sym = ((zero_run << 4) | cat) as usize;
            bw.write_bits(ac_table.codes[sym], ac_table.lens[sym]);
            bw.write_bits(bits, cat);
            zero_run = 0;
        }
    }
    if zero_run > 0 {
        bw.write_bits(ac_table.codes[0x00], ac_table.lens[0x00]);
    }
}

pub fn build_exif_orientation(orientation: u16) -> Vec<u8> {
    let mut e = Vec::new();
    e.extend_from_slice(b"Exif\0\0");
    e.extend_from_slice(b"II");
    e.extend_from_slice(&0x002Au16.to_le_bytes());
    e.extend_from_slice(&8u32.to_le_bytes());
    e.extend_from_slice(&1u16.to_le_bytes());
    e.extend_from_slice(&0x0112u16.to_le_bytes());
    e.extend_from_slice(&3u16.to_le_bytes());
    e.extend_from_slice(&1u32.to_le_bytes());
    e.extend_from_slice(&orientation.to_le_bytes());
    e.extend_from_slice(&[0, 0]);
    e.extend_from_slice(&0u32.to_le_bytes());
    e
}

/// Encodes RGB8 pixels as a baseline JPEG with optional EXIF orientation tag.
pub fn encode_jpeg_rgb(
    width: u16,
    height: u16,
    rgb: &[u8],
    exif_orientation: Option<u16>,
) -> Vec<u8> {
    assert_eq!(rgb.len(), usize::from(width) * usize::from(height) * 3);
    let mut out = Vec::new();
    // SOI
    out.extend_from_slice(&[0xFF, 0xD8]);
    // Optional APP1 EXIF
    if let Some(orient) = exif_orientation {
        let exif = build_exif_orientation(orient);
        let len = (exif.len() + 2) as u16;
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&exif);
    }
    // DQT (table 0: luma, table 1: chroma)
    for (id, table) in [(0u8, &STD_LUMA_QUANT), (1u8, &STD_CHROMA_QUANT)] {
        out.extend_from_slice(&[0xFF, 0xDB, 0x00, 67, id]);
        for &zi in &ZIGZAG {
            out.push(table[zi]);
        }
    }
    // SOF0 (baseline DCT, 3 components, 4:4:4)
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 17, 8]);
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&[3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]);
    // DHT
    let write_dht = |out: &mut Vec<u8>, class_id: u8, bits: &[u8; 16], vals: &[u8]| {
        let len = (2 + 1 + 16 + vals.len()) as u16;
        out.extend_from_slice(&[0xFF, 0xC4]);
        out.extend_from_slice(&len.to_be_bytes());
        out.push(class_id);
        out.extend_from_slice(bits);
        out.extend_from_slice(vals);
    };
    write_dht(&mut out, 0x00, &DC_LUMA_BITS, &DC_LUMA_VALS);
    write_dht(&mut out, 0x10, &AC_LUMA_BITS, &AC_LUMA_VALS);
    write_dht(&mut out, 0x01, &DC_CHROMA_BITS, &DC_CHROMA_VALS);
    write_dht(&mut out, 0x11, &AC_CHROMA_BITS, &AC_CHROMA_VALS);
    // SOS
    out.extend_from_slice(&[
        0xFF, 0xDA, 0x00, 12, 3, 1, 0x00, 2, 0x11, 3, 0x11, 0x00, 63, 0x00,
    ]);

    let dc_luma = HuffTable::build(&DC_LUMA_BITS, &DC_LUMA_VALS);
    let ac_luma = HuffTable::build(&AC_LUMA_BITS, &AC_LUMA_VALS);
    let dc_chroma = HuffTable::build(&DC_CHROMA_BITS, &DC_CHROMA_VALS);
    let ac_chroma = HuffTable::build(&AC_CHROMA_BITS, &AC_CHROMA_VALS);
    let cos = make_cos_table();
    let inv_luma: [f32; 64] = std::array::from_fn(|i| 1.0 / f32::from(STD_LUMA_QUANT[i]));
    let inv_chroma: [f32; 64] = std::array::from_fn(|i| 1.0 / f32::from(STD_CHROMA_QUANT[i]));

    let w = usize::from(width);
    let h = usize::from(height);
    let mut bw = BitWriter::new(out);
    let mut prev_dc = [0i32; 3];
    let mut y_blk = [0.0f32; 64];
    let mut cb_blk = [0.0f32; 64];
    let mut cr_blk = [0.0f32; 64];

    for by in (0..h).step_by(8) {
        for bx in (0..w).step_by(8) {
            for dy in 0..8 {
                let sy = (by + dy).min(h - 1);
                for dx in 0..8 {
                    let sx = (bx + dx).min(w - 1);
                    let i = (sy * w + sx) * 3;
                    let r = f32::from(rgb[i]);
                    let g = f32::from(rgb[i + 1]);
                    let b = f32::from(rgb[i + 2]);
                    let k = dy * 8 + dx;
                    y_blk[k] = 0.299 * r + 0.587 * g + 0.114 * b - 128.0;
                    cb_blk[k] = -0.168_736 * r - 0.331_264 * g + 0.5 * b;
                    cr_blk[k] = 0.5 * r - 0.418_688 * g - 0.081_312 * b;
                }
            }
            let cy = fdct_quant(&y_blk, &inv_luma, &cos);
            let ccb = fdct_quant(&cb_blk, &inv_chroma, &cos);
            let ccr = fdct_quant(&cr_blk, &inv_chroma, &cos);
            encode_block(&mut bw, &cy, &mut prev_dc[0], &dc_luma, &ac_luma);
            encode_block(&mut bw, &ccb, &mut prev_dc[1], &dc_chroma, &ac_chroma);
            encode_block(&mut bw, &ccr, &mut prev_dc[2], &dc_chroma, &ac_chroma);
        }
    }

    let mut out = bw.finish();
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}
