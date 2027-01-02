//! The highlight behind selected text, in whole physical pixels.

use crate::TextLayout;
use mara_types::{Point, Rect};
use std::ops::Range;

/// The whole pixel an edge falls on. Two sums for one edge can miss half a pixel
/// by a hair on one of them, so they are rounded to 1/256 first.
fn pixel(edge: f32) -> f32 {
    ((edge * 256.0).round() / 256.0 + 0.5).floor()
}

impl TextLayout {
    /// What to fill behind the selected `range`, in physical pixels, for a layout
    /// whose top left corner is at `origin`, also in physical pixels. Lines that
    /// follow each other share an edge: a translucent highlight shows neither a gap
    /// nor a darker stripe between them, however tight they are.
    pub fn selection_bands(&self, range: Range<usize>, origin: Point, scale: f32) -> Vec<Rect> {
        let lines = self.lines();
        let mut line = 0;
        // Each with where it was before rounding, from top to bottom.
        let mut bands: Vec<(Rect, [f32; 2])> = Vec::new();
        for rect in self.selection_rects(range) {
            let middle = rect.y + rect.height * 0.5;
            let holds = |l: &crate::LineInfo| middle >= l.top && middle < l.top + l.height;
            if !lines.get(line).is_some_and(holds) {
                line = lines.iter().position(holds).unwrap_or(line);
            }
            // Letters can be higher than their line, and then reach into the next one.
            let (mut top, mut bottom) = (rect.y, rect.bottom());
            if let Some(l) = lines.get(line).filter(|l| holds(l)) {
                top = top.max(l.top);
                bottom = bottom.min(l.top + l.height);
            }
            let across = |x: f32| pixel(origin.x + x * scale);
            let down = |y: f32| pixel(origin.y + y * scale);
            let band = Rect::from_ltrb(
                across(rect.x),
                down(top),
                across(rect.right()),
                down(bottom),
            );
            bands.push((band, [top * scale, bottom * scale]));
        }
        // One line can have several, where it runs both ways.
        let mut before = 0..0;
        let mut start = 0;
        while start < bands.len() {
            let [top, _] = bands[start].1;
            let same = bands[start..]
                .iter()
                .take_while(|b| (b.1[0] - top).abs() < 0.5);
            let these = start..start + same.count();
            if let Some(&(_, [above, end])) = bands[before.clone()].first()
                && top > above
                && (top - end).abs() <= 1.5
            {
                let edge = pixel(origin.y + (top + end) * 0.5);
                for (band, _) in &mut bands[before] {
                    band.height = (edge - band.y).max(0.0);
                }
                for (band, _) in &mut bands[these.clone()] {
                    band.height = (band.bottom() - edge).max(0.0);
                    band.y = edge;
                }
            }
            (before, start) = (these.clone(), these.end);
        }
        bands.into_iter().map(|(band, _)| band).collect()
    }
}
