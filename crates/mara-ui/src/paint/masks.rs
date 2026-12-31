//! Masks with sizes, places and repetitions of their own.
//!
//! They are drawn as backgrounds are, on a layer that keeps what is below it only as far as
//! it is covered. One that goes by brightness is drawn on black and then has its brightness
//! turned into alpha.

use super::contour::Contour;
use super::tiles::{Areas, blended, draw_one, mode_of};
use crate::style::BgLayer;
use mara_scene::{BlendMode, Filter, Layer, Op, RectOp, RgbaMatrix, Shape};
use mara_types::{Affine, Color, Corners, Insets, Rect};

/// Draws the masks of a box, given in device pixels before transforms. `inner` is how far
/// its padding area and its content area lie inside.
pub(super) fn build(layers: &[BgLayer], rect: Rect, inner: [Insets; 2], s: f32, ops: &mut Vec<Op>) {
    if rect.is_empty() {
        return;
    }
    // The box itself already has round corners. Cutting them again would thin their edge.
    let whole = Contour::round(rect, Corners::ZERO, 0.0);
    let areas = Areas {
        border: whole,
        under: whole,
        padding: whole.inset(inner[0]),
        content: whole.inset(inner[1]),
    };
    for (i, layer) in layers.iter().enumerate().rev() {
        let blend = mode_of(layer, i + 1 == layers.len());
        if !layer.by_brightness {
            blended(blend, rect, ops, |ops| draw_one(layer, &areas, s, ops));
            continue;
        }
        let mut bright = Layer::new(rect);
        bright.filters = [Filter::Matrix(RgbaMatrix::LUMINANCE_TO_ALPHA)].into();
        bright.blend = blend;
        ops.push(Op::PushLayer(bright));
        ops.push(Op::Rect(RectOp::new(Shape::rect(rect), Color::BLACK)));
        draw_one(layer, &areas, s, ops);
        ops.push(Op::PopLayer);
    }
}

/// Ends the layer of an element that began at `at` with its masks, which `to` moves there.
/// Its bounds are known by now.
pub(super) fn apply(masks: &[Op], to: Affine, at: usize, ops: &mut Vec<Op>) {
    if !keep(at, ops) {
        return;
    }
    let from = ops.len();
    ops.extend_from_slice(masks);
    if to != Affine::IDENTITY {
        for op in &mut ops[from..] {
            super::ops::transform(op, to);
        }
    }
    ops.push(Op::PopLayer);
}

/// Opens a layer at the end of the one that began at `at`. Of what is in that one, only what
/// is covered by what is drawn from here on stays.
pub(super) fn keep(at: usize, ops: &mut Vec<Op>) -> bool {
    let Some(Op::PushLayer(layer)) = ops.get_mut(at) else {
        return false;
    };
    let bounds = layer.bounds;
    layer.isolated = true;
    // Filters come first, so that a blur does not soften the mask.
    if !layer.filters.is_empty() {
        let mut inner = Layer::new(bounds);
        inner.filters = std::mem::take(&mut layer.filters);
        inner.backdrop = layer.backdrop.take();
        ops.insert(at + 1, Op::PushLayer(inner));
        ops.push(Op::PopLayer);
    }
    let mut keep = Layer::new(bounds);
    keep.blend = BlendMode::Keep;
    ops.push(Op::PushLayer(keep));
    true
}
