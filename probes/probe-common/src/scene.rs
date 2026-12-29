/// Shared scene constants and geometry for all windowed probes.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 800;
pub const CARD_COUNT: usize = 40;
pub const CARD_COLS: usize = 8;
pub const CARD_ROWS: usize = 5;
pub const BLOB_COUNT: usize = 3;

/// Top-left and bottom-right background gradient colors (sRGB 0..1).
pub const BG_TOP_LEFT: [f32; 3] = [0.067, 0.086, 0.165];
pub const BG_BOTTOM_RIGHT: [f32; 3] = [0.133, 0.192, 0.306];

/// A rounded card rectangle in physical pixels.
#[derive(Debug, Clone, Copy)]
pub struct Card {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    pub color: [f32; 4],
}

/// A large blurred circular shape in physical pixels.
#[derive(Debug, Clone, Copy)]
pub struct Blob {
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub color: [f32; 4],
}

/// Compute the 3 blurred blob positions for the given animation phase.
pub fn blobs(phase: f32) -> [Blob; BLOB_COUNT] {
    [
        Blob {
            cx: 360.0 + (phase * 0.9).sin() * 140.0,
            cy: 290.0 + (phase * 0.7).cos() * 90.0,
            radius: 220.0,
            color: [0.24, 0.44, 0.96, 0.55],
        },
        Blob {
            cx: 880.0 + (phase * 0.65 + 2.1).cos() * 160.0,
            cy: 430.0 + (phase * 0.85 + 1.0).sin() * 110.0,
            radius: 195.0,
            color: [0.12, 0.78, 0.72, 0.48],
        },
        Blob {
            cx: 620.0 + (phase * 1.1 + 4.2).sin() * 190.0,
            cy: 560.0 + (phase * 0.55 + 3.0).cos() * 85.0,
            radius: 175.0,
            color: [0.94, 0.34, 0.56, 0.45],
        },
    ]
}

/// Compute the 40 rounded cards for the given animation phase.
pub fn cards(phase: f32) -> [Card; CARD_COUNT] {
    let margin_x = 44.0_f32;
    let margin_y = 44.0_f32;
    let gap = 16.0_f32;
    let avail_w = WIDTH as f32 - margin_x * 2.0 - gap * (CARD_COLS as f32 - 1.0);
    let avail_h = HEIGHT as f32 - margin_y * 2.0 - gap * (CARD_ROWS as f32 - 1.0);
    let card_w = avail_w / CARD_COLS as f32;
    let card_h = avail_h / CARD_ROWS as f32;

    let mut out = [Card {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        radius: 14.0,
        color: [1.0, 1.0, 1.0, 0.14],
    }; CARD_COUNT];

    for (idx, slot) in out.iter_mut().enumerate() {
        let col = idx % CARD_COLS;
        let row = idx / CARD_COLS;
        let wave = (phase * 1.5 + idx as f32 * 0.35).sin();
        let x = margin_x + col as f32 * (card_w + gap);
        let y = margin_y + row as f32 * (card_h + gap) + wave * 6.0;
        let tint = 0.06 * ((idx % 5) as f32 / 4.0);
        *slot = Card {
            x,
            y,
            w: card_w,
            h: card_h,
            radius: 14.0,
            color: [
                0.92 + tint,
                0.94 + tint * 0.5,
                1.0,
                0.15 + 0.04 * (idx % 3) as f32,
            ],
        };
    }
    out
}

/// Convert animation frame index to phase angle in radians.
pub fn frame_phase(frame_idx: u32, no_anim: bool) -> f32 {
    if no_anim {
        0.0
    } else {
        frame_idx as f32 * 0.03
    }
}
