//! Map shaped text into a curved coordinate system without changing its glyphs.

use crate::layout::Repr;
use crate::{TextLayout, TextSystem};
use mara_scene::{Glyph, GlyphRun, Op, Scene};
use mara_types::{Affine, Rect};
use parley::PositionedLayoutItem;

struct Cluster {
    width: f32,
    glyphs: GlyphRun,
}

impl TextSystem {
    /// Paints the first line as groups of glyphs that share one tangent. `place`
    /// receives each group's center and the total advance, in logical pixels.
    /// Its transform maps the group's baseline center from the origin to the
    /// drawing. Returning `None` skips that group. Use the same text system
    /// that made the layout.
    ///
    /// Spacing is in logical pixels between shaped groups. A joined glyph
    /// group, such as a ligature or an emoji sequence, stays together.
    /// The returned bounds are logical pixels in the drawing.
    pub fn paint_on_curve(
        &mut self,
        layout: &TextLayout,
        spacing: f32,
        mut place: impl FnMut(f32, f32) -> Option<Affine>,
        scene: &mut Scene,
    ) -> Rect {
        let mut part = layout;
        let data = loop {
            match &part.0 {
                Repr::One(data) => break data,
                Repr::Stack(stack) => {
                    let Some(first) = stack.parts.first() else {
                        return Rect::default();
                    };
                    part = &first.layout;
                }
            }
        };
        let Some(line) = data.layout.get(0).filter(|_| !data.hidden && !data.empty) else {
            return Rect::default();
        };
        let clusters = self.curve_clusters(&line);
        let unit = layout.scale();
        let spacing = if spacing.is_finite() {
            spacing * unit
        } else {
            0.0
        };
        let total = clusters.iter().map(|c| c.width).sum::<f32>()
            + spacing * clusters.len().saturating_sub(1) as f32;
        let mut x = 0.0;
        let mut bounds = Rect::default();
        for Cluster { width, mut glyphs } in clusters {
            let center = x + width * 0.5;
            x += width + spacing;
            let Some(to) = place(center / unit, total / unit) else {
                continue;
            };
            if glyphs.glyphs.is_empty() {
                continue;
            }
            glyphs.transform = to * Affine::scale(1.0 / unit, 1.0 / unit);
            let reach = glyphs.size * 1.5;
            let ink = Rect::new(-width * 0.5, 0.0, width, 0.0).outset(reach);
            bounds = bounds.union(glyphs.transform.transform_rect(ink));
            scene.push(Op::Glyphs(glyphs));
        }
        bounds
    }

    fn curve_clusters(&mut self, line: &parley::Line<'_, crate::shape::Ink>) -> Vec<Cluster> {
        let mut result = Vec::new();
        for run in line.runs() {
            let synthesis = run.synthesis();
            let font = self.registry.id(run.font());
            let mut letters = run.visual_clusters().peekable();
            while let Some(first) = letters.next() {
                let mut width = first.advance();
                let mut owner = first;
                if run.is_rtl() {
                    while owner.is_ligature_continuation() {
                        let Some(next) = letters.next() else { break };
                        width += next.advance();
                        owner = next;
                    }
                } else {
                    while letters.peek().is_some_and(|c| c.is_ligature_continuation()) {
                        if let Some(next) = letters.next() {
                            width += next.advance();
                        }
                    }
                }
                let baseline = line
                    .items()
                    .find_map(|item| match item {
                        PositionedLayoutItem::GlyphRun(g)
                            if g.run().index() == run.index()
                                && g.style_index() == owner.style_index() =>
                        {
                            Some(g.baseline() - line.metrics().baseline)
                        }
                        _ => None,
                    })
                    .unwrap_or(0.0);
                let mut x = -width * 0.5;
                let glyphs: Vec<_> = owner
                    .glyphs()
                    .filter_map(|g| {
                        let at = x + g.x;
                        x += g.advance;
                        (g.id != 0).then(|| Glyph::new(g.id, at, baseline + g.y))
                    })
                    .collect();
                let mut glyphs =
                    GlyphRun::new(font, run.font_size(), owner.style().brush.color, glyphs);
                glyphs.coords = run
                    .normalized_coords()
                    .iter()
                    .map(|c| c.to_bits())
                    .collect();
                glyphs.skew = synthesis
                    .skew()
                    .map_or(0.0, |degrees| degrees.to_radians().tan());
                glyphs.embolden = synthesis.embolden();
                result.push(Cluster { width, glyphs });
            }
        }
        result
    }
}
