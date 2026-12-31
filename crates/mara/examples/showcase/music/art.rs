//! The seven record covers and their blurred faces. Each is painted into a picture once, so a
//! frame only has to scale it, which costs next to nothing compared with drawing it anew.

use std::sync::OnceLock;

use mara::prelude::*;

/// Base, middle and light color of each album.
pub const ALBUMS: [[u32; 3]; 7] = [
    [0x12303a, 0x3f9c88, 0xf3dc97],
    [0x2c2150, 0x8d6bb0, 0xffc9a3],
    [0x223866, 0x5b85bd, 0xd2eef2],
    [0x4a2a2e, 0xb8655c, 0xffcb86],
    [0x1f3a2a, 0x64925a, 0xe2d67e],
    [0x0f3b47, 0x2f8f9d, 0xbdf3e3],
    [0x40224a, 0x93507f, 0xf2a481],
];

const SIDE: u32 = 560;

static SHARP: [OnceLock<Image>; 7] = [const { OnceLock::new() }; 7];
static SOFT: [OnceLock<Image>; 7] = [const { OnceLock::new() }; 7];

/// The sharp cover of an album.
pub fn cover(album: usize) -> Image {
    SHARP[album].get_or_init(|| painted(album)).clone()
}

/// The same cover, heavily blurred.
pub fn backdrop(album: usize) -> Image {
    SOFT[album].get_or_init(|| blurred(&cover(album))).clone()
}

/// Paints every cover away from the user interface, so that the first visit does not wait.
pub fn warm() {
    std::thread::spawn(|| {
        for album in 0..ALBUMS.len() {
            backdrop(album);
        }
    });
}

type Rgb = [f32; 3];

fn rgb(c: u32) -> Rgb {
    [(c >> 16) & 255, (c >> 8) & 255, c & 255].map(|v| v as f32)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// One pixel being painted: its place in the unit square and the color so far.
struct Dab {
    x: f32,
    y: f32,
    color: Rgb,
}

impl Dab {
    /// Lays `ink` over the pixel where the signed distance to a shape is negative, with one
    /// pixel of anti-aliasing at the edge.
    fn fill(&mut self, distance: f32, ink: Rgb, alpha: f32) {
        let cover = (0.5 - distance * SIDE as f32).clamp(0.0, 1.0);
        if cover == 0.0 {
            return;
        }
        self.color = mix(self.color, ink, cover * alpha);
    }

    fn disc(&self, x: f32, y: f32, r: f32) -> f32 {
        // Not `hypot`, which is many times slower and these numbers cannot overflow.
        length(self.x - x, self.y - y) - r
    }

    /// A line with round ends.
    fn capsule(&self, a: (f32, f32), b: (f32, f32), r: f32) -> f32 {
        let (px, py, dx, dy) = (self.x - a.0, self.y - a.1, b.0 - a.0, b.1 - a.1);
        let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        length(px - dx * t, py - dy * t) - r
    }
}

fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

fn scatter(n: u32) -> f32 {
    let v = (n.wrapping_mul(2_654_435_761) >> 8) % 1000;
    v as f32 / 1000.0
}

/// Centre and radius of every growth on the lichen cover.
fn growths() -> &'static [(f32, f32, f32)] {
    static GROWTHS: std::sync::LazyLock<Vec<(f32, f32, f32)>> = std::sync::LazyLock::new(|| {
        (0..70)
            .map(|i| {
                let x = 0.08 + 0.84 * scatter(i * 11 + 3);
                let y = 0.08 + 0.84 * scatter(i * 5 + 40);
                (x, y, 0.012 + 0.07 * scatter(i * 13 + 7).powi(2))
            })
            .collect()
    });
    &GROWTHS
}

fn draw(album: usize, d: &mut Dab) {
    let [base, mid, light] = ALBUMS[album].map(rgb);
    d.color = mix(base, mid, (d.x + d.y * 1.4) / 2.2);
    match album {
        // Meridian: rings around a point, with bodies in orbit.
        0 => {
            let r = length(d.x - 0.5, d.y - 0.5);
            for i in 0..12 {
                let ring = 0.13 + i as f32 * 0.028;
                d.fill((r - ring).abs() - 0.0022, light, 0.85 - i as f32 * 0.062);
            }
            d.fill(d.disc(0.5, 0.5, 0.095), light, 1.0);
            d.fill(d.disc(0.74, 0.28, 0.055), light, 1.0);
            d.fill(d.disc(0.24, 0.66, 0.032), light, 0.9);
        }
        // Paper moons: three crescents over flat hills.
        1 => {
            for (x, y, r) in [(0.36, 0.35, 0.20), (0.72, 0.24, 0.09), (0.70, 0.55, 0.055)] {
                let moon = d
                    .disc(x, y, r)
                    .max(-d.disc(x + r * 0.55, y - r * 0.35, r * 0.95));
                d.fill(moon, light, 1.0);
            }
            d.fill(d.disc(0.18, 1.34, 0.62), base, 0.75);
            d.fill(d.disc(0.86, 1.42, 0.66), base, 1.0);
        }
        // Borrowed weather: a cloud and slanted rain.
        2 => {
            for i in 0..26 {
                let x = 0.10 + 0.85 * scatter(i * 3 + 1);
                let y = 0.48 + 0.42 * scatter(i * 7 + 2);
                d.fill(d.capsule((x, y), (x - 0.045, y + 0.09), 0.006), light, 0.65);
            }
            let cloud = d
                .disc(0.34, 0.36, 0.14)
                .min(d.disc(0.51, 0.28, 0.18))
                .min(d.disc(0.68, 0.37, 0.13))
                .min(d.capsule((0.32, 0.41), (0.68, 0.41), 0.09));
            d.fill(cloud, light, 1.0);
        }
        // Beacon: a low sun, bands of fog and a tower.
        3 => {
            d.fill(d.disc(0.5, 0.52, 0.27).max(d.y - 0.62), light, 0.95);
            for (i, y) in [0.50, 0.60, 0.71, 0.83].into_iter().enumerate() {
                let shift = if i % 2 == 0 { 0.08 } else { -0.08 };
                let band = d.capsule((0.12 + shift, y), (0.88 + shift, y), 0.022);
                d.fill(band, mid, 0.85);
            }
            let lean = (d.x - 0.5).abs() - (0.020 + (d.y - 0.30) * 0.11);
            d.fill(lean.max(0.30 - d.y).max(d.y - 0.92), base, 1.0);
            d.fill(d.disc(0.5, 0.27, 0.042), light, 1.0);
        }
        // Lichen: crowded round growths.
        4 => {
            for (i, &(x, y, r)) in growths().iter().enumerate() {
                // Most growths are nowhere near this pixel.
                if (d.x - x).abs() > r + 0.01 || (d.y - y).abs() > r + 0.01 {
                    continue;
                }
                let ink = if i % 3 == 0 { light } else { mid };
                d.fill(d.disc(x, y, r), ink, 0.88);
                d.fill(d.disc(x, y, r * 0.42), base, 0.55);
            }
        }
        // Signal: stacked waves, each a little later than the one above.
        5 => {
            for i in 0..9 {
                let t = i as f32 / 8.0;
                let swell = (std::f32::consts::PI * d.x).sin();
                let y = 0.16 + t * 0.68 + 0.07 * swell * (d.x * 13.0 + t * 5.5).sin();
                d.fill(
                    (d.y - y).abs() - (0.004 + 0.006 * swell),
                    mix(mid, light, t),
                    1.0,
                );
            }
        }
        // Dusk crossing: a sun, three arches of a bridge and their reflection.
        _ => {
            d.fill(d.disc(0.5, 0.36, 0.17), light, 1.0);
            let deck = (d.y - 0.555).abs() - 0.022;
            d.fill(deck, base, 1.0);
            let water = d.y - 0.56;
            let mut arch = water.max(0.70 - d.y - 0.4).max(d.y - 0.74);
            for x in [0.20, 0.50, 0.80] {
                arch = arch.max(-d.disc(x, 0.74, 0.125));
            }
            d.fill(arch, base, 1.0);
            for i in 0..5 {
                let y = 0.78 + i as f32 * 0.04;
                let half = 0.16 - i as f32 * 0.026;
                d.fill(
                    d.capsule((0.5 - half, y), (0.5 + half, y), 0.006),
                    light,
                    0.8,
                );
            }
        }
    }
}

fn picture(width: u32, height: u32, colors: &[Rgb]) -> Image {
    let mut bytes = Vec::with_capacity(colors.len() * 4);
    for (i, color) in colors.iter().enumerate() {
        // An ordered grain keeps the slow ramps from showing steps.
        let grain = ((i as u32 % width * 2 + i as u32 / width * 3) % 5) as f32 * 0.2 - 0.4;
        bytes.extend(color.map(|c| (c + grain).round().clamp(0.0, 255.0) as u8));
        bytes.push(255);
    }
    Image::from_straight_rgba8(width, height, &bytes).expect("buffer matches its size")
}

fn painted(album: usize) -> Image {
    let colors: Vec<_> = (0..SIDE * SIDE)
        .map(|i| {
            let mut dab = Dab {
                x: (i % SIDE) as f32 / SIDE as f32,
                y: (i / SIDE) as f32 / SIDE as f32,
                color: [0.0; 3],
            };
            draw(album, &mut dab);
            dab.color
        })
        .collect();
    picture(SIDE, SIDE, &colors)
}

/// Averages the cover down to a few dozen pixels, smooths those, and keeps the result.
fn blurred(sharp: &Image) -> Image {
    const SMALL: usize = 40;
    const SOFT: usize = 160;
    let block = SIDE as usize / SMALL;
    let mut small = vec![[0.0_f32; 3]; SMALL * SMALL];
    for (i, &pixel) in sharp.pixels.iter().enumerate() {
        let (x, y) = (i % SIDE as usize, i / SIDE as usize);
        let cell = &mut small[y / block * SMALL + x / block];
        for (sum, channel) in cell.iter_mut().zip(rgb(pixel)) {
            *sum += channel / (block * block) as f32;
        }
    }
    for _ in 0..3 {
        for (step, line) in [(1, SMALL), (SMALL, 1)] {
            let from = small.clone();
            for row in 0..SMALL {
                for i in 0..SMALL {
                    let mut sum = [0.0_f32; 3];
                    for k in 0..9 {
                        let j = (i + k).saturating_sub(4).min(SMALL - 1);
                        for (s, c) in sum.iter_mut().zip(from[row * line + j * step]) {
                            *s += c / 9.0;
                        }
                    }
                    small[row * line + i * step] = sum;
                }
            }
        }
    }
    // Scale up with a smooth curve, so that the later stretch over the window shows no facets.
    let soft: Vec<_> = (0..SOFT * SOFT)
        .map(|i| {
            let at = |p: usize| (p as f32 + 0.5) / SOFT as f32 * (SMALL - 1) as f32;
            let (x, y) = (at(i % SOFT), at(i / SOFT));
            let (ix, iy) = ((x as usize).min(SMALL - 2), (y as usize).min(SMALL - 2));
            let ease = |t: f32| t * t * (3.0 - 2.0 * t);
            let (tx, ty) = (ease(x - ix as f32), ease(y - iy as f32));
            let get = |dx, dy| small[(iy + dy) * SMALL + ix + dx];
            mix(
                mix(get(0, 0), get(1, 0), tx),
                mix(get(0, 1), get(1, 1), tx),
                ty,
            )
        })
        .collect();
    picture(SOFT as u32, SOFT as u32, &soft)
}
