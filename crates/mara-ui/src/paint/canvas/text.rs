//! Text in a drawing.
//!
//! It is shaped while the closure runs, at the size it has on screen, and kept as glyphs in
//! device pixels. A drawing with text is therefore drawn again when the scale, the inherited
//! style or the fonts change; one without does not notice.

use super::fill::{Fill, Kind};
use super::{Painter, ops};
use crate::paint::brush::brush_for;
use crate::style::{Background, Inherited};
use crate::text::{RichText, SharedText, TextAlign, TextLayout, TextStyle};
use crate::tree::CanvasBox;
use mara_reactive::{Scope, Signal};
use mara_scene::{Brush, Op, Scene};
use mara_text::{Constraints, SpanPaint};
use mara_types::{Affine, Color, Point, Rect, Size};
use std::rc::Rc;

/// The part of a text that [`Painter::text_with`] puts on the height of its point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextSide {
    /// The top of the first line.
    #[default]
    Top,
    /// Halfway between top and bottom.
    Middle,
    /// What the letters of the first line stand on.
    Baseline,
    /// The bottom of the last line.
    Bottom,
}

/// How [`Painter::text_with`] draws a text, and [`Painter::measure`] measures it. Without
/// any option it is drawn in the text style of the canvas element, to the right of its point
/// and below it.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::DrawText;
///
/// let gauge = canvas(|p, size| {
///     let middle = Point::new(size.width / 2.0, size.height / 2.0);
///     let gold = linear_gradient(180.0, [Color::hex(0xfacc15), Color::hex(0xb45309)]);
///     p.text_with("72 %", middle, DrawText::new().size(28.0).center().middle().fill(gold));
/// })
/// .size(120.0)
/// .bold();
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawText {
    pub(super) style: Option<TextStyle>,
    size: Option<f32>,
    weight: Option<u16>,
    fill: Option<Fill>,
    pub(super) align: Option<TextAlign>,
    side: TextSide,
    pub(super) width: Option<f32>,
}

impl DrawText {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the style of the element. Start from [`Painter::text_style`] to change only
    /// parts of it.
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// The font size.
    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }

    pub fn weight(mut self, weight: u16) -> Self {
        self.weight = Some(weight);
        self
    }

    /// A color, or a gradient or picture that fits itself to the whole text. Parts of a
    /// [`RichText`] with a color of their own keep it.
    pub fn fill(mut self, fill: impl Into<Fill>) -> Self {
        self.fill = Some(fill.into());
        self
    }

    /// Which side of the text is at the point, and how its lines are aligned with each other.
    /// `Start` is the left of text that runs to the right, and the right of text that runs to
    /// the left.
    pub fn align(mut self, align: TextAlign) -> Self {
        self.align = Some(align);
        self
    }

    /// The point is halfway across.
    pub fn center(self) -> Self {
        self.align(TextAlign::Center)
    }

    /// The text ends at the point.
    pub fn end(self) -> Self {
        self.align(TextAlign::End)
    }

    /// Which height of the text is at the point.
    pub fn side(mut self, side: TextSide) -> Self {
        self.side = side;
        self
    }

    /// The point is halfway down.
    pub fn middle(self) -> Self {
        self.side(TextSide::Middle)
    }

    /// The first line stands on the point.
    pub fn baseline(self) -> Self {
        self.side(TextSide::Baseline)
    }

    /// The text ends above the point.
    pub fn bottom(self) -> Self {
        self.side(TextSide::Bottom)
    }

    /// Breaks lines at this width, which then is also the width that is aligned to the point.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
}

/// The size of a text in a drawing, from [`Painter::measure`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextSize {
    pub width: f32,
    /// Of all its lines.
    pub height: f32,
    /// From the top down to where the letters of the first line stand.
    pub baseline: f32,
}

/// What a painter needs for text. Nothing is looked up before the first text.
#[derive(Default)]
pub(super) struct Letters {
    canvas: Option<(Signal<CanvasBox>, Scope)>,
    found: Option<(SharedText, Rc<Inherited>)>,
    pub starved: bool,
}

impl Letters {
    pub fn new(canvas: Signal<CanvasBox>, scope: Option<Scope>) -> Self {
        Self {
            canvas: scope.map(|scope| (canvas, scope)),
            ..Self::default()
        }
    }

    pub fn used(&self) -> bool {
        self.found.is_some()
    }

    pub(super) fn find(&mut self) -> Option<&(SharedText, Rc<Inherited>)> {
        if self.found.is_none() {
            let (canvas, scope) = self.canvas?;
            let engine = scope.use_context::<SharedText>()?;
            let inherited = canvas.with_untracked(|canvas| canvas.inherited.clone())?;
            self.found = Some((engine, inherited));
        }
        self.found.as_ref()
    }
}

/// A text ready to be put somewhere.
pub(super) struct Shaped {
    pub(super) layout: TextLayout,
    /// Device pixels per unit of the current coordinates.
    unit: f32,
    /// Whether the text is only moved and scaled, so that its letters can keep to the grid of
    /// the screen.
    upright: bool,
    largest: f32,
}

impl Painter {
    /// Draws text in the style of the canvas element, with its top left corner at `at`.
    ///
    /// It turns and scales with the drawing, and is as sharp as a [`text`](crate::text)
    /// element unless it is turned or slanted. The outlines and shadows an element can give
    /// its text are not applied. Assistive technology does not see it: describe the canvas
    /// with `aria_label`.
    pub fn text(&mut self, text: impl Into<RichText>, at: Point) {
        self.draw_text(&text.into(), at, &DrawText::default());
    }

    /// Draws text at a point with the size, fill, alignment and width given.
    pub fn text_with(&mut self, text: impl Into<RichText>, at: Point, options: DrawText) {
        self.draw_text(&text.into(), at, &options);
    }

    /// How large [`text_with`](Self::text_with) would draw a text here.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// use mara_ui::DrawText;
    ///
    /// let label = canvas(|p, _| {
    ///     let look = DrawText::new().size(12.0);
    ///     let size = p.measure("Total", &look);
    ///     let plate = Rect::new(10.0, 10.0, size.width + 12.0, size.height + 6.0);
    ///     p.fill_rounded(plate, 6.0, Color::hex(0xe2e8f0));
    ///     p.text_with("Total", Point::new(16.0, 13.0), look);
    /// });
    /// ```
    pub fn measure(&mut self, text: impl Into<RichText>, options: &DrawText) -> TextSize {
        self.shape(&text.into(), options)
            .map_or_else(TextSize::default, |shaped| {
                let Size { width, height } = shaped.layout.size();
                TextSize {
                    width,
                    height,
                    baseline: shaped.layout.first_baseline(),
                }
            })
    }

    /// The text style of the canvas element.
    pub fn text_style(&mut self) -> TextStyle {
        self.text
            .find()
            .map_or_else(TextStyle::default, |(_, inherited)| inherited.text.clone())
    }

    pub(super) fn shape(&mut self, text: &RichText, options: &DrawText) -> Option<Shaped> {
        let [a, b, c, d, _, _] = self.transform.0;
        let (engine, inherited) = self.text.find()?;
        let mut style = match &options.style {
            Some(style) => style.clone(),
            None => inherited.text.clone(),
        };
        style.size = options.size.unwrap_or(style.size);
        style.weight = options.weight.unwrap_or(style.weight);
        style.align = options.align.unwrap_or(style.align);
        if let Some(Fill(Kind::Fitted(Background::Color(color)))) = &options.fill {
            style.color = *color;
        }
        let upright = b == 0.0 && c == 0.0 && a > 0.0 && a == d;
        let unit = if upright {
            engine.scale() * a
        } else {
            // In steps, so that something turning does not shape its text for every angle.
            let grown = engine.scale() * a.hypot(b).max(c.hypot(d));
            (grown * 256.0).ceil() / 256.0
        };
        if unit <= 0.0 || !unit.is_finite() {
            return None;
        }
        let constraints = Constraints {
            max_width: options.width,
            scale: unit,
        };
        let layout = engine
            .try_lock()
            .map(|mut system| system.layout(text, &style, constraints));
        let Some(layout) = layout else {
            self.text.starved = true;
            return None;
        };
        let spans = text.spans.iter().filter_map(|span| span.style.size);
        Some(Shaped {
            layout,
            unit,
            upright,
            largest: spans.fold(style.size, f32::max),
        })
    }

    fn draw_text(&mut self, text: &RichText, at: Point, options: &DrawText) {
        let Some(shaped) = self.shape(text, options) else {
            return;
        };
        let Shaped { layout, unit, .. } = &shaped;
        let unit = *unit;
        let size = layout.size();
        let width = options.width.unwrap_or(size.width);
        let across = match (options.align, layout.is_rtl()) {
            (Some(TextAlign::Center), _) => 0.5,
            (Some(TextAlign::Right), _)
            | (Some(TextAlign::End), false)
            | (Some(TextAlign::Start | TextAlign::Justify), true) => 1.0,
            _ => 0.0,
        };
        let down = match options.side {
            TextSide::Top => 0.0,
            TextSide::Middle => size.height * 0.5,
            TextSide::Baseline => layout.first_baseline(),
            TextSide::Bottom => size.height,
        };
        let origin = Point::new(at.x - width * across, at.y - down);

        // From the coordinates the glyphs are in to those of the canvas: both are in device
        // pixels unless something is turned.
        let to = if shaped.upright {
            Affine::scale(1.0 / self.text_scale(), 1.0 / self.text_scale())
        } else {
            self.transform * Affine::scale(1.0 / unit, 1.0 / unit)
        };
        let start = if shaped.upright {
            let placed = self.transform.transform_point(origin);
            let scale = self.text_scale();
            Point::new(placed.x * scale, placed.y * scale)
        } else {
            Point::new(origin.x * unit, origin.y * unit)
        };
        let first = self.ops.len();
        let mut scene = Scene::from_ops((0, 0), Color::TRANSPARENT, std::mem::take(&mut self.ops));
        let brush = options.fill.as_ref().and_then(|fill| {
            let from = Affine::new(unit, 0.0, 0.0, unit, start.x, start.y)
                * Affine::translate(-origin.x, -origin.y);
            let block = Rect::new(start.x, start.y, width * unit, size.height * unit);
            match &fill.0 {
                Kind::Fitted(Background::Color(_)) => None,
                Kind::Fitted(background) => Some(brush_for(background, block, unit)),
                Kind::Pattern(pattern) => Some(pattern.brush(from)),
            }
        });
        match &brush {
            Some(brush) => {
                let mut marks = Vec::new();
                layout.paint_marked(start, shaped.upright, &mut scene, &mut marks);
                self.ops = scene.into_ops();
                for (op, mark) in self.ops[first..].iter_mut().zip(marks) {
                    if mark == SpanPaint::Base {
                        paint_with(op, brush);
                    }
                }
            }
            None => {
                if shaped.upright {
                    layout.paint(start, &mut scene);
                } else {
                    layout.paint_unsnapped(start, &mut scene);
                }
                self.ops = scene.into_ops();
            }
        }
        if to != Affine::IDENTITY {
            for op in &mut self.ops[first..] {
                ops::transform(op, to);
            }
        }

        // Letters overhang their lines a little, and more where the lines are set tight.
        let lines = layout.lines().len().max(1) as f32;
        let tight = (shaped.largest * 1.25 - size.height / lines).max(0.0);
        let block = Rect::new(origin.x, origin.y, width.max(size.width), size.height);
        let block = block
            .outset(shaped.largest * 0.25 + tight)
            .union(layout.ink_overflow_bounds().translate(origin));
        self.area = self.area.union(self.transform.transform_rect(block));
    }

    fn text_scale(&self) -> f32 {
        self.text
            .found
            .as_ref()
            .map_or(1.0, |(engine, _)| engine.scale())
    }
}

fn paint_with(op: &mut Op, brush: &Brush) {
    match op {
        Op::Glyphs(run) => run.brush = brush.clone(),
        Op::Rect(rect) => rect.brush = brush.clone(),
        Op::Path(path) => path.brush = brush.clone(),
        _ => {}
    }
}
