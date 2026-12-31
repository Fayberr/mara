//! Backgrounds with a size, a place and a repetition of their own.

use super::brush::brush_for;
use super::contour::Contour;
use super::layers::round_out;
use super::moved_brush::place_in;
use crate::sizing::Sizing;
use crate::style::{Background, BgLayer, BoxArea, Repeat, TileSize, is_auto};
use mara_scene::{
    BlendMode, Brush, Clip, ColorSpace, ExtendMode, FillRule, GradientStop, Image, ImageId,
    ImageOp, ImagePattern, Layer, Op, RectOp, Sampling, Shape,
};
use mara_types::{Affine, Color, Corners, Point, Rect};
use std::sync::Arc;

/// The parts of a box that backgrounds can fill, in device pixels.
#[derive(Clone, Copy)]
pub(super) struct Areas {
    pub border: Contour,
    /// Where the border area is painted. Under an opaque border it ends in the middle of it.
    pub under: Contour,
    pub padding: Contour,
    pub content: Contour,
}

/// More separate tiles than this are drawn as one pattern.
const MOST_TILES: f32 = 4096.0;

/// The tiles along one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Run {
    /// Where the first one starts, seen from the start of the area.
    pub start: f32,
    pub size: f32,
    /// From the start of one tile to that of the next.
    pub step: f32,
    pub count: f32,
    pub repeat: Repeat,
}

impl Run {
    /// Lays tiles of `size` out in `room`. `place` gives the start of one from the room
    /// that is left beside it.
    pub fn new(room: f32, size: f32, repeat: Repeat, place: impl Fn(f32) -> f32) -> Self {
        let once = |repeat| Self {
            start: place(room - size),
            size,
            step: size,
            count: 1.0,
            repeat,
        };
        match repeat {
            Repeat::Once => once(repeat),
            Repeat::Tile => {
                let start = place(room - size).rem_euclid(size);
                let start = if start > 1e-3 { start - size } else { 0.0 };
                Self {
                    start,
                    count: ((room - start) / size - 1e-3).ceil().max(1.0),
                    ..once(repeat)
                }
            }
            Repeat::Space => {
                let count = (room / size + 1e-3).floor();
                if count < 2.0 {
                    return once(Repeat::Once);
                }
                let step = (room - size) / (count - 1.0);
                Self {
                    start: 0.0,
                    size,
                    step,
                    count,
                    repeat,
                }
            }
            Repeat::Round => {
                let count = (room / size).round().max(1.0);
                let size = room / count;
                Self {
                    start: 0.0,
                    size,
                    step: size,
                    count,
                    repeat,
                }
            }
        }
    }

    /// A lone tile covers whole pixels, as in a browser, so that its edges are sharp.
    fn on_pixels(self, origin: f32) -> Self {
        if self.repeat != Repeat::Once {
            return self;
        }
        let start = (origin + self.start).round();
        let end = (origin + self.start + self.size).round().max(start + 1.0);
        Self {
            start: start - origin,
            size: end - start,
            step: end - start,
            ..self
        }
    }

    /// Whether there is nothing between the tiles.
    fn closed(&self) -> bool {
        self.repeat != Repeat::Space || self.step - self.size < 1e-3
    }

    /// What all tiles together cover, seen from the start of the area.
    fn span(&self) -> (f32, f32) {
        (
            self.start,
            self.start + self.step * (self.count - 1.0) + self.size,
        )
    }
}

pub(super) fn draw(layers: &[BgLayer], areas: &Areas, scale: f32, ops: &mut Vec<Op>) {
    // The last one has nothing below to mix with.
    let last = layers.len().saturating_sub(1);
    if layers
        .iter()
        .take(last)
        .all(|l| l.blend == BlendMode::Normal)
    {
        for layer in layers.iter().rev() {
            draw_one(layer, areas, scale, ops);
        }
        return;
    }
    if areas.under.rect.is_empty() {
        return;
    }
    // They mix only with each other. The group is cut to the outline once: mixed layers that
    // each had a soft edge would show as a fine line.
    let mut group = clip_layer(&areas.under);
    group.isolated = true;
    let bounds = group.bounds;
    let sharp = |contour: Contour| Contour::round(contour.rect, Corners::ZERO, 0.0);
    let inside = Areas {
        under: sharp(areas.under),
        ..*areas
    };
    ops.push(Op::PushLayer(group));
    for (i, layer) in layers.iter().enumerate().rev() {
        let blend = mode_of(layer, i == last);
        blended(blend, bounds, ops, |ops| {
            draw_one(layer, &inside, scale, ops)
        });
    }
    ops.push(Op::PopLayer);
}

/// How a layer mixes with those below it, of which the last one has none.
pub(super) fn mode_of(layer: &BgLayer, last: bool) -> BlendMode {
    if last { BlendMode::Normal } else { layer.blend }
}

/// Draws something that mixes with what was drawn before it in the group within `bounds`.
pub(super) fn blended(
    blend: BlendMode,
    bounds: Rect,
    ops: &mut Vec<Op>,
    draw: impl FnOnce(&mut Vec<Op>),
) {
    if blend == BlendMode::Normal {
        return draw(ops);
    }
    let mut layer = Layer::new(bounds);
    layer.blend = blend;
    ops.push(Op::PushLayer(layer));
    draw(ops);
    ops.push(Op::PopLayer);
}

pub(super) fn draw_one(layer: &BgLayer, areas: &Areas, scale: f32, ops: &mut Vec<Op>) {
    let (place, area) = match layer.area {
        BoxArea::Border => (areas.border.rect, &areas.under),
        BoxArea::Padding => (areas.padding.rect, &areas.padding),
        BoxArea::Content => (areas.content.rect, &areas.content),
    };
    if !place.is_empty() && !area.rect.is_empty() {
        one(layer, place, area, scale, ops);
    }
}

/// Draws one background laid out in `place` and seen in `area`.
fn one(layer: &BgLayer, place: Rect, area: &Contour, scale: f32, ops: &mut Vec<Op>) {
    if let Background::Color(color) = layer.paint
        && color.a <= 0.0
    {
        return;
    }
    let Some((width, height)) = tile_size(layer, place, scale) else {
        return;
    };
    let at = |place: Sizing| {
        move |room: f32| {
            place
                .resolved(room / scale)
                .map_or(room * 0.5, |v| v * scale)
        }
    };
    let mut across = Run::new(place.width, width, layer.repeat.0, at(layer.place.0));
    let mut down = Run::new(place.height, height, layer.repeat.1, at(layer.place.1));
    if layer.size != TileSize::Cover {
        across = across.on_pixels(place.x);
        down = down.on_pixels(place.y);
    }
    if across.count * down.count > MOST_TILES {
        // Then the gaps are far thinner than the tiles, and stretching these over them
        // shows no difference.
        for run in [&mut across, &mut down] {
            run.size = run.step;
        }
    }
    let ((left, right), (top, bottom)) = (across.span(), down.span());
    let covered = Rect::from_ltrb(
        place.x + left,
        place.y + top,
        place.x + right,
        place.y + bottom,
    );
    let tile = |i: f32, j: f32| {
        let (x, y) = (
            place.x + across.start + across.step * i,
            place.y + down.start + down.step * j,
        );
        // Tiles with room between them lie on whole pixels too.
        let end = |run: &Run, from: f32| match run.repeat {
            Repeat::Space => (from.round(), (from + run.size).round()),
            _ => (from, from + run.size),
        };
        let ((left, right), (top, bottom)) = (end(&across, x), end(&down, y));
        Rect::from_ltrb(left, top, right, bottom)
    };
    let quality = match layer.sharp {
        true => Sampling::Nearest,
        false => Sampling::Linear,
    };
    let count = across.count * down.count;
    let first = tile(0.0, 0.0);
    let single = |brush: Brush, ops: &mut Vec<Op>| within(area, covered, brush, ops);
    let closed = across.closed() && down.closed();
    let picture = match &layer.paint {
        Background::Color(color) if closed => return single(Brush::Solid(*color), ops),
        Background::Gradient(_) if count == 1.0 => {
            return single(brush_for(&layer.paint, first, scale), ops);
        }
        Background::Color(color) => {
            let boxes = each(&across, &down, tile);
            return clipped(area, covered, ops, |ops| {
                ops.extend(boxes.map(|tile| Op::Rect(RectOp::new(Shape::rect(tile), *color))));
            });
        }
        Background::Gradient(_)
            if closed && count <= 16.0 && first.width * first.height > 16384.0 =>
        {
            // Large tiles stay gradients. They meet on whole pixels, so no seam shows.
            let boxes = each(&across, &down, tile);
            return clipped(area, covered, ops, |ops| {
                for tile in boxes {
                    let shown = Rect::from_ltrb(
                        tile.x.round(),
                        tile.y.round(),
                        tile.right().round(),
                        tile.bottom().round(),
                    );
                    let brush = brush_for(&layer.paint, tile, scale);
                    ops.push(Op::Rect(RectOp::new(Shape::rect(shown), brush)));
                }
            });
        }
        Background::Gradient(_) if closed => {
            let (picture, from) = gradient_tiles(
                &layer.paint,
                (&across, place.x + across.start),
                (&down, place.y + down.start),
                scale,
            );
            let mut pattern = ImagePattern::new(picture);
            pattern.transform = from;
            pattern.extend_x = ExtendMode::Repeat;
            pattern.extend_y = ExtendMode::Repeat;
            return single(Brush::Image(Arc::new(pattern)), ops);
        }
        Background::Gradient(_) => {
            let run = |size: f32| Run::new(size, size, Repeat::Once, |_| 0.0);
            let (across, down) = (run(first.width), run(first.height));
            gradient_tiles(&layer.paint, (&across, 0.0), (&down, 0.0), scale).0
        }
        Background::Image(image) if image.size.0 == 0 || image.size.1 == 0 => return,
        Background::Image(image) => image.clone(),
    };
    if !closed {
        let boxes = each(&across, &down, tile);
        return clipped(area, covered, ops, |ops| {
            for tile in boxes {
                let mut op = ImageOp::new(picture.clone(), Shape::rect(tile));
                op.quality = quality;
                ops.push(Op::Image(op));
            }
        });
    }
    let (kx, ky) = (
        first.width / picture.size.0 as f32,
        first.height / picture.size.1 as f32,
    );
    let mut pattern = ImagePattern::new(picture);
    pattern.transform = Affine::new(kx, 0.0, 0.0, ky, first.x, first.y);
    pattern.quality = quality;
    if across.count > 1.0 {
        pattern.extend_x = ExtendMode::Repeat;
    }
    if down.count > 1.0 {
        pattern.extend_y = ExtendMode::Repeat;
    }
    single(Brush::Image(Arc::new(pattern)), ops);
}

pub(super) fn each(
    across: &Run,
    down: &Run,
    tile: impl Fn(f32, f32) -> Rect,
) -> impl Iterator<Item = Rect> {
    let (columns, rows) = (across.count as u32, down.count as u32);
    (0..rows).flat_map(move |j| {
        (0..columns)
            .map(|i| tile(i as f32, j as f32))
            .collect::<Vec<_>>()
    })
}

/// The size of a tile in device pixels, before it is fitted to a whole number.
fn tile_size(layer: &BgLayer, place: Rect, scale: f32) -> Option<(f32, f32)> {
    let natural = match &layer.paint {
        Background::Image(image) if image.size.0 > 0 && image.size.1 > 0 => {
            Some((image.size.0 as f32, image.size.1 as f32))
        }
        _ => None,
    };
    let (room_x, room_y) = (place.width, place.height);
    let given = |size: Sizing, room: f32| size.resolved(room / scale).map(|v| v * scale);
    let (mut width, mut height) = match (layer.size, natural) {
        (TileSize::Cover | TileSize::Contain, None) => (room_x, room_y),
        (TileSize::Cover, Some((w, h))) => {
            let k = (room_x / w).max(room_y / h);
            (w * k, h * k)
        }
        (TileSize::Contain, Some((w, h))) => {
            let k = (room_x / w).min(room_y / h);
            (w * k, h * k)
        }
        (TileSize::Fixed(x, y), natural) => {
            let (x, y) = (given(x, room_x), given(y, room_y));
            match (x, y, natural) {
                (Some(x), Some(y), _) => (x, y),
                (Some(x), None, Some((w, h))) => (x, x * h / w),
                (None, Some(y), Some((w, h))) => (y * w / h, y),
                (None, None, Some((w, h))) => (w * scale, h * scale),
                (x, y, None) => (x.unwrap_or(room_x), y.unwrap_or(room_y)),
            }
        }
    };
    // A side left to the picture follows the other one when that is made to fit.
    if let (TileSize::Fixed(x, y), Some((w, h))) = (layer.size, natural) {
        let round = |room: f32, size: f32| room / (room / size).round().max(1.0);
        if layer.repeat.0 == Repeat::Round && layer.repeat.1 != Repeat::Round && is_auto(y) {
            width = round(room_x, width);
            height = width * h / w;
        } else if layer.repeat.1 == Repeat::Round && layer.repeat.0 != Repeat::Round && is_auto(x) {
            height = round(room_y, height);
            width = height * w / h;
        }
    }
    let usable = |v: f32| v.is_finite() && v > 0.0;
    if !usable(width) || !usable(height) {
        return None;
    }
    // Thinner tiles than a pixel are a mix of all their colors in any case.
    let least = |size: f32, repeat| {
        if repeat == Repeat::Once {
            size
        } else {
            size.max(1.0)
        }
    };
    Some((least(width, layer.repeat.0), least(height, layer.repeat.1)))
}

/// Fills the part of `area` that `covered` covers.
fn within(area: &Contour, covered: Rect, brush: Brush, ops: &mut Vec<Op>) {
    let r = area.rect;
    let slack = 1e-2;
    if covered.x <= r.x + slack
        && covered.y <= r.y + slack
        && covered.right() >= r.right() - slack
        && covered.bottom() >= r.bottom() - slack
    {
        ops.push(area.fill(brush));
        return;
    }
    clipped(area, covered, ops, |ops| {
        if let Some(shown) = covered.intersect(r) {
            ops.push(Op::Rect(RectOp::new(Shape::rect(shown), brush)));
        }
    });
}

/// Cuts what is drawn within `covered` to `area`, if any of it can lie outside.
pub(super) fn clipped(
    area: &Contour,
    covered: Rect,
    ops: &mut Vec<Op>,
    draw: impl FnOnce(&mut Vec<Op>),
) {
    let r = area.rect;
    let slack = 1e-2;
    let inside = covered.x >= r.x - slack
        && covered.y >= r.y - slack
        && covered.right() <= r.right() + slack
        && covered.bottom() <= r.bottom() + slack;
    let from_left = [covered.x - r.x, r.right() - covered.right()];
    let from_top = [covered.y - r.y, r.bottom() - covered.bottom()];
    // Each corner: far enough in on one axis, the curve is not reached.
    let clear = [(0, 0), (1, 0), (1, 1), (0, 1)]
        .into_iter()
        .enumerate()
        .all(|(i, (x, y))| {
            let (across, down) = area.corner(i);
            area.rx[i] <= 0.0 || from_left[x] >= across || from_top[y] >= down
        });
    if inside && clear {
        return draw(ops);
    }
    ops.push(Op::PushLayer(clip_layer(area)));
    draw(ops);
    ops.push(Op::PopLayer);
}

/// A layer that cuts to an outline.
pub(super) fn clip_layer(area: &Contour) -> Layer {
    let sharp = area.rx == [0.0; 4];
    let mut layer = Layer::new(match sharp {
        true => area.rect,
        false => round_out(area.rect),
    });
    if !sharp {
        layer.clip = Some(match area.shape() {
            Some(shape) => Clip::Shape(shape),
            None => Clip::Path(Arc::new(area.path()), FillRule::NonZero),
        });
    }
    layer
}

/// Pixels across the largest picture of a repeated gradient.
const LARGEST: f32 = 512.0;

/// As many tiles along an axis as it takes to come back to a whole pixel.
struct Cells {
    /// Where the picture starts, on a whole pixel.
    from: f32,
    /// Pixels of the picture.
    count: u32,
    /// How far into a tile the start of the picture is, below zero if before it.
    phase: f32,
    /// Device pixels for each pixel of the picture.
    stretch: f32,
}

impl Cells {
    fn new(run: &Run, start: f32) -> Self {
        let whole = |length: f32| (length - length.round()).abs() < 5e-3;
        let from = start.floor();
        let phase = from - start;
        let tiles = (1..=16).map(|n| n as f32).find(|n| whole(n * run.size));
        let length = match tiles.filter(|&n| n < run.count) {
            Some(tiles) => (tiles * run.size).round(),
            None => (run.count * run.size - phase).ceil(),
        };
        if length <= LARGEST {
            return Self {
                from,
                count: length.max(1.0) as u32,
                phase,
                stretch: 1.0,
            };
        }
        // Too long for that: one tile, stretched to its width.
        let count = run.size.round().clamp(1.0, LARGEST);
        Self {
            from: start,
            count: count as u32,
            phase: 0.0,
            stretch: run.size / count,
        }
    }
}

/// A repeated gradient as a picture with a pixel for every device pixel, and where that
/// lies. Hard edges in it are smoothed.
fn gradient_tiles(
    paint: &Background,
    across: (&Run, f32),
    down: (&Run, f32),
    scale: f32,
) -> (Image, Affine) {
    let (x, y) = (Cells::new(across.0, across.1), Cells::new(down.0, down.1));
    let (width, height) = (across.0.size, down.0.size);
    let brush = brush_for(paint, Rect::new(0.0, 0.0, width, height), scale);
    let fine = match x.count * y.count {
        0..=16384 => 4,
        _ => 2,
    };
    let places = |cells: &Cells, size: f32| -> Vec<f32> {
        (0..cells.count * fine)
            .map(|i| {
                let at = (i as f32 + 0.5) / fine as f32 * cells.stretch + cells.phase;
                at.rem_euclid(size)
            })
            .collect()
    };
    let (columns, rows) = (places(&x, width), places(&y, height));
    let mut pixels = Vec::with_capacity((x.count * y.count) as usize);
    for rows in rows.chunks_exact(fine as usize) {
        for columns in columns.chunks_exact(fine as usize) {
            let mut sum = [0.0; 4];
            for &y in rows {
                for &x in columns {
                    for (sum, v) in sum.iter_mut().zip(color_at(&brush, Point::new(x, y))) {
                        *sum += v;
                    }
                }
            }
            let byte = |v: f32| (v / (fine * fine) as f32 * 255.0).round().clamp(0.0, 255.0) as u8;
            let [r, g, b, a] = sum.map(byte);
            pixels.push(u32::from_le_bytes([b, g, r, a]));
        }
    }
    let image = Image::new(ImageId::unique(), (x.count, y.count), 0, pixels);
    (
        image,
        Affine::new(x.stretch, 0.0, 0.0, y.stretch, x.from, y.from),
    )
}

/// The premultiplied color of a gradient at a point.
fn color_at(brush: &Brush, at: Point) -> [f32; 4] {
    let premultiplied = |c: Color| [c.r * c.a, c.g * c.a, c.b * c.a, c.a];
    if let Brush::Solid(color) = brush {
        return premultiplied(*color);
    }
    let Some((stops, space, t)) = place_in(brush, at) else {
        return [0.0; 4];
    };
    let after = stops.partition_point(|stop: &GradientStop| stop.offset <= t);
    let before = after.checked_sub(1).and_then(|i| stops.get(i));
    let (a, b) = match (before, stops.get(after)) {
        (Some(a), Some(b)) => (a, b),
        (Some(only), None) | (None, Some(only)) => return premultiplied(only.color),
        (None, None) => return [0.0; 4],
    };
    let share = (t - a.offset) / (b.offset - a.offset);
    if space == ColorSpace::Oklch {
        return premultiplied(a.color.mix_oklch(b.color, share));
    }
    let (a, b) = (premultiplied(a.color), premultiplied(b.color));
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_are_laid_out_as_in_css() {
        let middle = |room: f32| room * 0.5;
        let run = Run::new(100.0, 30.0, Repeat::Tile, middle);
        assert_eq!((run.start, run.count), (-25.0, 5.0));
        let run = Run::new(100.0, 25.0, Repeat::Tile, |_| 0.0);
        assert_eq!((run.start, run.count), (0.0, 4.0));
        let run = Run::new(103.0, 10.0, Repeat::Space, middle);
        assert_eq!((run.start, run.count, run.size), (0.0, 10.0, 10.0));
        assert_eq!(run.span(), (0.0, 103.0));
        // Room for only one: it lies where it was placed.
        let run = Run::new(50.0, 30.0, Repeat::Space, middle);
        assert_eq!(
            (run.start, run.count, run.repeat),
            (10.0, 1.0, Repeat::Once)
        );
        let run = Run::new(100.0, 30.0, Repeat::Round, middle);
        assert_eq!((run.start, run.count), (0.0, 3.0));
        assert!((run.size - 100.0 / 3.0).abs() < 1e-4);
    }
}
