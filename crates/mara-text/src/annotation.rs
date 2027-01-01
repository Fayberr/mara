//! Annotations use the content em box. Only the space they need beyond the
//! paragraph's existing leading is added to the stack of lines.

use crate::RubyPosition;
use crate::shape::{Ink, ParleyLayout};
use skrifa::FontRef;
use skrifa::raw::TableProvider;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Extents {
    over: f32,
    under: f32,
}

impl Extents {
    pub fn include(&mut self, side: RubyPosition, extent: f32) {
        let edge = match side {
            RubyPosition::Over => &mut self.over,
            RubyPosition::Under => &mut self.under,
        };
        *edge = edge.max(extent);
    }
}

pub(crate) fn normalized_em(run: &parley::layout::Run<'_, Ink>) -> (f32, f32) {
    let font = run.font();
    let metrics = run.font_metrics();
    let fallback = (metrics.ascent, metrics.descent);
    let Some(table) = FontRef::from_index(font.data.as_ref(), font.index)
        .ok()
        .and_then(|face| face.os2().ok())
    else {
        return fallback;
    };
    let ascent = f32::from(table.s_typo_ascender());
    let descent = -f32::from(table.s_typo_descender());
    if ascent <= 0.0 || descent < 0.0 {
        return fallback;
    }
    let factor = run.font_size() / (ascent + descent);
    (ascent * factor, descent * factor)
}

pub(crate) fn em_box_for_run(run: &parley::layout::Run<'_, Ink>) -> (f32, f32) {
    let (a, d) = normalized_em(run);
    let metrics = run.font_metrics();
    (
        a.ceil().min(metrics.ascent.round()),
        d.ceil().min(metrics.descent.round()),
    )
}

pub(crate) fn em_box(line: parley::layout::Line<'_, Ink>) -> (f32, f32) {
    line.runs().fold((0.0_f32, 0.0_f32), |(over, under), run| {
        let (a, d) = em_box_for_run(&run);
        (over.max(a), under.max(d))
    })
}

/// Where an annotated line shows, relative to Parley's stack, and how far the
/// final annotation reaches below that line.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Shift {
    pub by: f32,
    pub top: f32,
    pub bottom: f32,
    pub over: f32,
    pub under: f32,
}

pub(crate) fn shifts(layout: &ParleyLayout, extents: &[Extents]) -> Vec<Shift> {
    let mut by = 0.0;
    let mut previous = 0.0_f32;
    layout
        .lines()
        .zip(extents)
        .map(|(line, ext)| {
            let m = line.metrics();
            let top = m.baseline - m.block_min_coord;
            let bottom = m.block_max_coord - m.baseline;
            let (a, d) = em_box(line);
            // Positive values are available leading. Negative values are overflow
            // from an annotation and may borrow leading from the adjacent line.
            let over = if ext.over > 0.0 {
                top - ext.over
            } else {
                (top - a).max(0.0)
            };
            let under = if ext.under > 0.0 {
                bottom - ext.under
            } else {
                (bottom - d).max(0.0)
            };
            if over < 0.0 || previous < 0.0 {
                by += (-over - previous).max(0.0);
            }
            previous = under;
            Shift {
                by,
                top: m.block_min_coord,
                bottom: m.block_max_coord,
                over: (-over).max(0.0),
                under: (-under).max(0.0),
            }
        })
        .collect()
}
