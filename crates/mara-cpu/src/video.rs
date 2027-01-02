//! Video pictures: planes are sampled and converted a row at a time, straight
//! into the window buffer.
//!
//! The arithmetic is integer and identical to `video.wgsl`: 8 bit weights for
//! each bilinear tap, several taps when the picture is shown much smaller than
//! it is, then the fixed point matrix from `mara-scene`.

use crate::pixel::{Pixel, byte, over, scale};
use crate::shape::Geometry;
use crate::storage::{Surface, intersect, point};
use crate::{ClipContext, CpuRenderer};
use mara_scene::{VideoOp, VideoPixels, VideoPlane, YuvMatrix};
use mara_types::{Affine, IntRect, Rect};

/// One direction of a bilinear tap: byte offsets of the two neighbours and the
/// weight of the second, 0 to 255.
#[derive(Clone, Copy, Debug, Default)]
struct Tap {
    a: usize,
    b: usize,
    weight: u32,
}

/// One plane, and how coded luma coordinates map into it.
#[derive(Clone, Copy)]
struct Channel<'a> {
    data: &'a [u8],
    stride: usize,
    /// Bytes from one sample to the next in a row, and where the first is.
    step: usize,
    first: usize,
    /// Plane texel = coded pixel * `scale` + `shift`.
    scale: (f32, f32),
    shift: (f32, f32),
    /// Texel indices a sample may read.
    lo: (i32, i32),
    hi: (i32, i32),
}

impl<'a> Channel<'a> {
    fn new(
        plane: &'a VideoPlane,
        (width, height): (u32, u32),
        (step, first): (usize, usize),
        (scale, shift): ((f32, f32), (f32, f32)),
        crop: Rect,
    ) -> Self {
        let (lo_x, hi_x) = VideoOp::texel_range(crop.x, crop.right(), scale.0, width);
        let (lo_y, hi_y) = VideoOp::texel_range(crop.y, crop.bottom(), scale.1, height);
        Self {
            data: plane.bytes(),
            stride: plane.stride(),
            step,
            first,
            scale,
            shift,
            lo: (lo_x, lo_y),
            hi: (hi_x, hi_y),
        }
    }

    /// The tap at coded coordinate `p` along one axis of the picture.
    #[inline]
    fn tap(&self, p: f32, horizontal: bool) -> Tap {
        let (scale, shift, lo, hi, step) = if horizontal {
            (self.scale.0, self.shift.0, self.lo.0, self.hi.0, self.step)
        } else {
            (
                self.scale.1,
                self.shift.1,
                self.lo.1,
                self.hi.1,
                self.stride,
            )
        };
        let fixed = ((p * scale + shift - 0.5) * 256.0 + 0.5).floor() as i64;
        let fixed = fixed.clamp(i64::from(lo) * 256 - 256, i64::from(hi) * 256 + 256);
        let index = (fixed >> 8) as i32;
        let base = if horizontal { self.first } else { 0 };
        Tap {
            a: base + index.clamp(lo, hi) as usize * step,
            b: base + (index + 1).clamp(lo, hi) as usize * step,
            weight: (fixed & 255) as u32,
        }
    }

    #[inline]
    fn sample(&self, row: Tap, column: Tap) -> u32 {
        let at = |i: usize| u32::from(self.data[i]);
        let top =
            at(row.a + column.a) * (256 - column.weight) + at(row.a + column.b) * column.weight;
        let bottom =
            at(row.b + column.a) * (256 - column.weight) + at(row.b + column.b) * column.weight;
        (top * (256 - row.weight) + bottom * row.weight + 32768) >> 16
    }
}

/// Buffers reused from row to row and frame to frame.
#[derive(Debug, Default)]
pub(crate) struct VideoScratch {
    /// Per channel, per window column, one tap for each sample across it.
    columns: Vec<Tap>,
    blend: Vec<u16>,
    samples: [Vec<u8>; 3],
    sums: Vec<u32>,
    out: Vec<Pixel>,
}

impl VideoScratch {
    pub(crate) fn bytes(&self) -> usize {
        self.columns.capacity() * size_of::<Tap>()
            + self.blend.capacity() * 2
            + self.samples.iter().map(Vec::capacity).sum::<usize>()
            + (self.sums.capacity() + self.out.capacity()) * 4
    }
}

/// Where the rows of a picture come from.
struct Picture<'a> {
    channels: [Option<Channel<'a>>; 3],
    matrix: YuvMatrix,
    rgb: bool,
    /// Device to coded picture.
    map: Affine,
    taps: u32,
}

impl Picture<'_> {
    /// True when columns of the window follow one axis of the picture and rows
    /// the other, so taps can be computed once per column.
    fn separable(&self) -> Option<bool> {
        let [a, b, c, d, _, _] = self.map.0;
        if b == 0.0 && c == 0.0 {
            Some(false)
        } else if a == 0.0 && d == 0.0 {
            Some(true)
        } else {
            None
        }
    }

    /// The coded coordinates of device point `(x, y)`.
    #[inline]
    fn coded(&self, x: f32, y: f32) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.map.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Fills `scratch.out` with the pixels of row `y` from `x0`, `width` wide.
    fn row(&self, x0: i32, y: i32, width: usize, scratch: &mut VideoScratch) {
        let channels = self.channels.iter().flatten().count();
        scratch.out.resize(width, 0);
        for samples in &mut scratch.samples[..channels] {
            samples.resize(width, 0);
        }
        let n = self.taps as usize;
        let swapped = self.separable();
        for (index, channel) in self.channels.iter().flatten().enumerate() {
            let samples = &mut scratch.samples[index];
            match swapped {
                Some(swapped) if n == 1 => {
                    // Columns were prepared for this channel; one row tap.
                    let columns = &scratch.columns[index * width..][..width];
                    let row = self.row_tap(channel, swapped, x0, y as f32 + 0.5);
                    if !swapped {
                        separable_row(channel, row, columns, &mut scratch.blend, samples);
                    } else {
                        for (out, &column) in samples.iter_mut().zip(columns) {
                            *out = channel.sample(row, column) as u8;
                        }
                    }
                }
                Some(swapped) => {
                    let columns = &scratch.columns[index * width * n..][..width * n];
                    scratch.sums.clear();
                    scratch.sums.resize(width, 0);
                    for j in 0..n {
                        let fy = y as f32 + (j as f32 + 0.5) / n as f32;
                        let row = self.row_tap(channel, swapped, x0, fy);
                        let sums = &mut scratch.sums;
                        if !swapped {
                            let blend = &mut scratch.blend;
                            add_row(channel, row, columns, n, blend, sums);
                        } else {
                            for (sum, taps) in sums.iter_mut().zip(columns.chunks_exact(n)) {
                                for &column in taps {
                                    *sum += channel.sample(row, column);
                                }
                            }
                        }
                    }
                    average(&scratch.sums, n * n, samples);
                }
                None => {
                    scratch.sums.clear();
                    scratch.sums.resize(width, 0);
                    for j in 0..n {
                        let fy = y as f32 + (j as f32 + 0.5) / n as f32;
                        for i in 0..n {
                            let fx = x0 as f32 + (i as f32 + 0.5) / n as f32;
                            for (dx, sum) in scratch.sums.iter_mut().enumerate() {
                                let (cx, cy) = self.coded(fx + dx as f32, fy);
                                let (column, row) = (channel.tap(cx, true), channel.tap(cy, false));
                                *sum += channel.sample(row, column);
                            }
                        }
                    }
                    average(&scratch.sums, n * n, samples);
                }
            }
        }
        let [a, b, c] = &scratch.samples;
        if self.rgb {
            for (((out, &b0), &g), &r) in scratch.out.iter_mut().zip(a).zip(b).zip(c) {
                *out = 0xff00_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b0);
            }
        } else {
            convert(&self.matrix, a, b, c, &mut scratch.out);
        }
    }

    /// The tap across the picture's rows (its columns when `swapped`) at
    /// device height `fy` of a separable picture.
    fn row_tap(&self, channel: &Channel<'_>, swapped: bool, x0: i32, fy: f32) -> Tap {
        let (cx, cy) = self.coded(x0 as f32 + 0.5, fy);
        if swapped {
            channel.tap(cx, true)
        } else {
            channel.tap(cy, false)
        }
    }

    /// Computes the column taps of a separable picture once per draw.
    fn prepare(&self, x0: i32, y: i32, width: usize, scratch: &mut VideoScratch) {
        scratch.columns.clear();
        let Some(swapped) = self.separable() else {
            return;
        };
        let n = self.taps;
        for channel in self.channels.iter().flatten() {
            scratch.columns.extend((0..width).flat_map(|dx| {
                (0..n).map(move |i| {
                    let fx = x0 as f32 + (i as f32 + 0.5) / n as f32;
                    let (cx, cy) = self.coded(fx + dx as f32, y as f32 + 0.5);
                    if swapped {
                        channel.tap(cy, false)
                    } else {
                        channel.tap(cx, true)
                    }
                })
            }));
        }
    }
}

/// The two source rows of `row` blended over the bytes that `columns` read,
/// which the compiler vectorizes.
fn blend_rows(channel: &Channel<'_>, row: Tap, lo: usize, hi: usize, blend: &mut Vec<u16>) {
    let (top, bottom) = (
        &channel.data[row.a + lo..][..hi - lo],
        &channel.data[row.b + lo..][..hi - lo],
    );
    let w = row.weight as u16;
    blend.clear();
    blend.extend(
        top.iter()
            .zip(bottom)
            .map(|(&t, &b)| u16::from(t) * (256 - w) + u16::from(b) * w),
    );
}

/// Picks one column out of a blended row, rounded as `Channel::sample` does.
#[inline]
fn pick(blend: &[u16], lo: usize, column: Tap) -> u32 {
    let (a, b) = (blend[column.a - lo], blend[column.b - lo]);
    (u32::from(a) * (256 - column.weight) + u32::from(b) * column.weight + 32768) >> 16
}

/// The bytes of a row that taps running from `first` to `last` read. Mirrored
/// pictures run backwards.
fn span(columns: &[Tap]) -> Option<(usize, usize)> {
    let (first, last) = (columns.first()?, columns.last()?);
    Some((first.a.min(last.a), first.b.max(last.b) + 1))
}

/// Adds the `n` samples of every window column at one source row to `sums`.
fn add_row(
    channel: &Channel<'_>,
    row: Tap,
    columns: &[Tap],
    n: usize,
    blend: &mut Vec<u16>,
    sums: &mut [u32],
) {
    let Some((lo, hi)) = span(columns) else {
        return;
    };
    blend_rows(channel, row, lo, hi, blend);
    for (sum, taps) in sums.iter_mut().zip(columns.chunks_exact(n)) {
        for &column in taps {
            *sum += pick(blend, lo, column);
        }
    }
}

fn average(sums: &[u32], count: usize, out: &mut [u8]) {
    let count = count as u32;
    for (out, &sum) in out.iter_mut().zip(sums) {
        *out = ((sum + count / 2) / count) as u8;
    }
}

/// One row when device columns follow picture columns: blend the two source
/// rows first, which the compiler vectorizes, then pick columns.
fn separable_row(
    channel: &Channel<'_>,
    row: Tap,
    columns: &[Tap],
    blend: &mut Vec<u16>,
    out: &mut [u8],
) {
    let Some((lo, hi)) = span(columns) else {
        return;
    };
    // Far more source than output columns: sampling each is cheaper.
    if hi - lo > 2 * columns.len() * channel.step + 16 {
        for (out, &column) in out.iter_mut().zip(columns) {
            *out = channel.sample(row, column) as u8;
        }
        return;
    }
    blend_rows(channel, row, lo, hi, blend);
    for (out, &column) in out.iter_mut().zip(columns) {
        *out = pick(blend, lo, column) as u8;
    }
}

/// The fixed point matrix over a row, written so that it vectorizes.
fn convert(matrix: &YuvMatrix, y: &[u8], u: &[u8], v: &[u8], out: &mut [Pixel]) {
    let n = out.len();
    let (y, u, v) = (&y[..n], &u[..n], &v[..n]);
    for i in 0..n {
        out[i] = matrix.pixel(y[i], u[i], v[i]);
    }
}

fn picture<'a>(op: &'a VideoOp, inverse: Affine) -> Option<Picture<'a>> {
    #[cfg(windows)]
    let frame = op.frame.cpu_frame()?;
    #[cfg(not(windows))]
    let frame = &*op.frame;
    frame.check_planes().ok()?;
    let local = op.frame_from_local()?;
    let map = local * inverse;
    let crop = op.coded_crop()?;
    let (w, h) = frame.size();
    let (cw, ch) = mara_scene::chroma_size(w, h);
    let full = ((1.0, 1.0), (0.0, 0.0));
    // Chroma is co-sited with the left luma column and centred between rows.
    let half = ((0.5, 0.5), (0.25, 0.0));
    let channels = match frame.pixels() {
        VideoPixels::Nv12 { y, uv } => [
            Some(Channel::new(y, (w, h), (1, 0), full, crop)),
            Some(Channel::new(uv, (cw, ch), (2, 0), half, crop)),
            Some(Channel::new(uv, (cw, ch), (2, 1), half, crop)),
        ],
        VideoPixels::I420 { y, u, v } => [
            Some(Channel::new(y, (w, h), (1, 0), full, crop)),
            Some(Channel::new(u, (cw, ch), (1, 0), half, crop)),
            Some(Channel::new(v, (cw, ch), (1, 0), half, crop)),
        ],
        VideoPixels::Bgra { data } => {
            [0, 1, 2].map(|i| Some(Channel::new(data, (w, h), (4, i), full, crop)))
        }
        // A texture on the GPU: the CPU tier cannot read it.
        _ => return None,
    };
    Some(Picture {
        channels,
        matrix: frame.color().fixed(),
        rgb: matches!(frame.pixels(), VideoPixels::Bgra { .. }),
        map,
        taps: VideoOp::taps(map),
    })
}

impl CpuRenderer {
    pub(crate) fn video(&mut self, op: &VideoOp, dst: &mut Surface<'_>, clip: ClipContext<'_>) {
        let Some(geom) = Geometry::new(op.dest, op.transform) else {
            return;
        };
        let visible: IntRect = intersect(clip.rect, geom.bounds);
        let opacity = byte(op.opacity);
        if visible.is_empty() || opacity == 0 {
            return;
        }
        let Some(picture) = picture(op, geom.inverse) else {
            return;
        };
        // A moved box keeps its analytic spans.
        let (placed, inverse) = match op.transform.0 {
            [1.0, 0.0, 0.0, 1.0, x, y] => {
                let mut shape = op.dest;
                shape.rect = shape.rect.translate(mara_types::Point::new(x, y));
                match Geometry::new(shape, Affine::IDENTITY) {
                    Some(moved) => (moved, Affine::IDENTITY),
                    None => return,
                }
            }
            _ => (geom, geom.inverse),
        };
        let width = visible.width as usize;
        let scratch = &mut self.video;
        picture.prepare(visible.x, visible.y, width, scratch);
        let device = placed.device_round();
        let flat = clip.node.is_none() && inverse == Affine::IDENTITY;
        for y in visible.y..visible.bottom() {
            picture.row(visible.x, y, width, scratch);
            let row = dst.row_mut(visible.x, y, visible.width);
            let source = &scratch.out[..width];
            // The covered middle is copied; only the edges need coverage.
            let (left, right) = if flat {
                let (l, r) = placed.round.solid_span(y);
                let left = l.saturating_sub(visible.x).clamp(0, visible.width) as usize;
                let right = r
                    .saturating_sub(visible.x)
                    .clamp(left as i32, visible.width) as usize;
                (left, right)
            } else {
                (width, width)
            };
            if opacity == 255 {
                row[left..right].copy_from_slice(&source[left..right]);
            } else {
                for (d, &s) in row[left..right].iter_mut().zip(&source[left..right]) {
                    *d = over(scale(s, opacity), *d);
                }
            }
            for range in [0..left, right..width] {
                for i in range {
                    let x = visible.x + i as i32;
                    let p = point(x, y);
                    let cover = byte(clip.intersect_cover(x, y, placed.cover(p), device));
                    if cover != 0 {
                        row[i] = over(scale(scale(source[i], opacity), cover), row[i]);
                    }
                }
            }
        }
    }
}
