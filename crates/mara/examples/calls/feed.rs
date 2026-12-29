//! Test pictures: a few short loops of someone swaying and talking, drawn
//! straight into NV12, and the thread that plays them at 60 FPS.

use mara::prelude::*;
use mara::scene::{ColorMatrix, ColorRange, VideoColor};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Pictures per second the producer pushes.
pub const FPS: u32 = 60;

/// The colors of one loop.
struct Look {
    wall_top: [u8; 3],
    wall_bottom: [u8; 3],
    shirt: [u8; 3],
    hair: [u8; 3],
}

const fn look(wall_top: u32, wall_bottom: u32, shirt: u32, hair: u32) -> Look {
    const fn parts(c: u32) -> [u8; 3] {
        let [_, r, g, b] = c.to_be_bytes();
        [r, g, b]
    }
    Look {
        wall_top: parts(wall_top),
        wall_bottom: parts(wall_bottom),
        shirt: parts(shirt),
        hair: parts(hair),
    }
}

const LOOKS: [Look; 4] = [
    look(0x566c8c, 0x2c364a, 0x346ebe, 0x4a3024),
    look(0x94705c, 0x4e3832, 0x3a8468, 0x201816),
    look(0x60806c, 0x283c36, 0xb04c5c, 0x96683a),
    look(0x7a6c96, 0x38304c, 0xce943e, 0x342828),
];

const SKIN: [[u8; 3]; 4] = [
    [232, 190, 160],
    [160, 112, 82],
    [244, 208, 184],
    [198, 146, 108],
];

/// Loops of pictures shared by every tile that plays them.
pub type Loops = Arc<Vec<Vec<VideoFrame>>>;

/// One picture in luma and interleaved chroma.
struct Picture {
    width: usize,
    height: usize,
    y: Vec<u8>,
    uv: Vec<u8>,
}

/// BT.709, limited range.
fn yuv([r, g, b]: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|c| f32::from(c) / 255.0);
    [
        16.0 + 219.0 * (0.2126 * r + 0.7152 * g + 0.0722 * b),
        128.0 + 224.0 * (-0.1146 * r - 0.3854 * g + 0.5 * b),
        128.0 + 224.0 * (0.5 * r - 0.4542 * g - 0.0458 * b),
    ]
}

fn blend(sample: &mut u8, value: f32, coverage: f32) {
    let old = f32::from(*sample);
    *sample = (old + (value - old) * coverage).round() as u8;
}

impl Picture {
    fn wall(width: usize, height: usize, top: [u8; 3], bottom: [u8; 3]) -> Self {
        let chroma = (width.div_ceil(2), height.div_ceil(2));
        let (top, bottom) = (yuv(top), yuv(bottom));
        let mix = |at: f32, i: usize| (top[i] + (bottom[i] - top[i]) * at).round() as u8;
        let mut y = Vec::with_capacity(width * height);
        for row in 0..height {
            let value = mix(row as f32 / height as f32, 0);
            y.resize(y.len() + width, value);
        }
        let mut uv = Vec::with_capacity(chroma.0 * chroma.1 * 2);
        for row in 0..chroma.1 {
            let at = row as f32 / chroma.1 as f32;
            let pair = [mix(at, 1), mix(at, 2)];
            for _ in 0..chroma.0 {
                uv.extend_from_slice(&pair);
            }
        }
        Self {
            width,
            height,
            y,
            uv,
        }
    }

    /// A smooth-edged ellipse, placed in luma pixels.
    fn ellipse(&mut self, center: (f32, f32), radius: (f32, f32), color: [u8; 3]) {
        let [luma, u, v] = yuv(color);
        // `step` is the size of one sample of the plane in luma pixels.
        let coverage = |x: f32, y: f32, step: f32| {
            let (dx, dy) = ((x - center.0) / radius.0, (y - center.1) / radius.1);
            let distance = (dx.hypot(dy) - 1.0) * radius.0.min(radius.1);
            (0.5 - distance / step).clamp(0.0, 1.0)
        };
        let span = |middle: f32, r: f32, limit: usize, step: f32| {
            let from = ((middle - r) / step - 1.0).max(0.0) as usize;
            let to = (((middle + r) / step + 2.0).max(0.0) as usize).min(limit);
            from.min(to)..to
        };
        for row in span(center.1, radius.1, self.height, 1.0) {
            for column in span(center.0, radius.0, self.width, 1.0) {
                let c = coverage(column as f32 + 0.5, row as f32 + 0.5, 1.0);
                blend(&mut self.y[row * self.width + column], luma, c);
            }
        }
        let chroma = self.width.div_ceil(2);
        for row in span(center.1, radius.1, self.height.div_ceil(2), 2.0) {
            for column in span(center.0, radius.0, chroma, 2.0) {
                let c = coverage(column as f32 * 2.0 + 1.0, row as f32 * 2.0 + 1.0, 2.0);
                let at = (row * chroma + column) * 2;
                blend(&mut self.uv[at], u, c);
                blend(&mut self.uv[at + 1], v, c);
            }
        }
    }

    fn into_frame(self) -> Option<VideoFrame> {
        let (width, height) = (self.width, self.height);
        let y = VideoPlane::new(self.y, width);
        let uv = VideoPlane::new(self.uv, width.div_ceil(2) * 2);
        let frame = VideoFrame::nv12(width as u32, height as u32, y, uv).ok()?;
        Some(frame.with_color(VideoColor::new(ColorMatrix::Bt709, ColorRange::Limited)))
    }
}

/// Draws the person of `look`, `phase` (0 to 1) of the way through the loop.
fn person(picture: &mut Picture, look: usize, phase: f32) {
    let Look { shirt, hair, .. } = LOOKS[look % LOOKS.len()];
    let skin = SKIN[look % SKIN.len()];
    let h = picture.height as f32;
    let turn = std::f32::consts::TAU * phase;
    let x = picture.width as f32 / 2.0 + turn.sin() * h * 0.035;
    let nod = (turn * 2.0).sin() * h * 0.008;
    picture.ellipse((x, h * 1.1), (h * 0.46, h * 0.38), shirt);
    picture.ellipse((x, h * 0.68 + nod), (h * 0.075, h * 0.12), skin);
    picture.ellipse((x, h * 0.41 + nod), (h * 0.19, h * 0.22), hair);
    picture.ellipse((x, h * 0.47 + nod), (h * 0.155, h * 0.2), skin);
    let ink = [38, 30, 30];
    for side in [-1.0, 1.0] {
        let eye = (x + side * h * 0.062, h * 0.45 + nod);
        picture.ellipse(eye, (h * 0.017, h * 0.019), ink);
    }
    let open = (turn * 3.0).sin().abs();
    let mouth = (x, h * 0.57 + nod);
    picture.ellipse(mouth, (h * 0.045, h * (0.008 + 0.022 * open)), ink);
}

/// `length` pictures of each look at the given size. A size no frame can have
/// gives empty loops, which the producer skips.
pub fn loops(width: u32, height: u32, length: u32) -> Loops {
    let loops = (0..LOOKS.len())
        .map(|look| {
            let Look {
                wall_top,
                wall_bottom,
                ..
            } = LOOKS[look];
            let wall = Picture::wall(width as usize, height as usize, wall_top, wall_bottom);
            (0..length)
                .filter_map(|i| {
                    let mut picture = Picture {
                        y: wall.y.clone(),
                        uv: wall.uv.clone(),
                        ..wall
                    };
                    person(&mut picture, look, i as f32 / length as f32);
                    picture.into_frame()
                })
                .collect()
        })
        .collect();
    Arc::new(loops)
}

/// What the producer plays into which source.
#[derive(Clone)]
pub struct Feed {
    pub sources: Arc<[VideoSource]>,
    /// Who sends a picture at all.
    pub sending: Arc<[bool]>,
    /// Whether the own camera (the first source) is on. Held while pushing, so
    /// that no picture lands after the camera was turned off.
    pub own_camera: Arc<Mutex<bool>>,
    pub loops: Loops,
}

impl Feed {
    /// Pushes the picture of `tick` into every sending source.
    pub fn push(&self, tick: usize, at: Duration) {
        for (i, source) in self.sources.iter().enumerate() {
            if !self.sending.get(i).copied().unwrap_or(false) {
                continue;
            }
            let Some(frames) = self.loops.get(i % self.loops.len().max(1)) else {
                continue;
            };
            // Neighbors with the same look move out of step.
            let Some(frame) = frames.get((tick + i * 11) % frames.len().max(1)) else {
                continue;
            };
            let frame = frame.clone().with_timestamp(at);
            if i == 0 {
                let on = self
                    .own_camera
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if *on {
                    source.push(frame);
                }
            } else {
                source.push(frame);
            }
        }
    }

    /// Plays at [`FPS`] until the process ends.
    pub fn spawn(self) {
        std::thread::spawn(move || {
            let started = Instant::now();
            let period = Duration::from_secs(1) / FPS;
            let mut due = started;
            let mut tick = 0_usize;
            loop {
                self.push(tick, started.elapsed());
                // Ticks missed while the machine slept are dropped, not run
                // in a burst.
                due = (due + period).max(Instant::now());
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                tick = tick.wrapping_add(1);
            }
        });
    }
}
