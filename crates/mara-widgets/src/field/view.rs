//! Lays out and paints a field's text, selection and caret, and keeps the
//! caret in view.

use super::completion::Completer;
use super::model::Field;
use super::spelling::{Speller, underline};
use super::{Caret, CaretShape};
use crate::theme::{Palette, Theme};
use icu_segmenter::GraphemeClusterSegmenter;
use mara_reactive::Signal;
use mara_scene::{Clip, Layer, Op, RectOp, Scene, Shape};
use mara_text::{Constraints, PaintLayer, TextLayout, TextPosition, TextStyle, TextWrap};
use mara_types::{Color, Point, Rect, Size};
use mara_ui::{Leaf, LeafCx};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

/// After this long without input the caret stops blinking, and the app sleeps.
pub(super) const BLINK_FOR: Duration = Duration::from_secs(10);
/// Width of a single line field that nothing stretches.
const PREFERRED_WIDTH: f32 = 180.0;

pub(super) struct FieldView {
    pub field: Rc<RefCell<Field>>,
    pub theme: Signal<Theme>,
    /// As last read. A field fading out still paints after its theme is gone.
    pub colors: Palette,
    /// Its anchor is the first element held.
    pub completer: Option<Rc<Completer>>,
    pub speller: Option<Rc<Speller>>,
    pub resize_min_height: Option<Rc<Cell<f32>>>,
}

fn style_for(cx: &LeafCx<'_>, multiline: bool) -> TextStyle {
    let options = cx.style.options.as_ref();
    TextStyle {
        // Typing goes on downwards, in lines of their full height.
        options: options.map(|o| o.unframed().map_or_else(|| o.clone(), Into::into)),
        wrap: if multiline {
            TextWrap::Wrap
        } else {
            TextWrap::NoWrap
        },
        max_lines: None,
        ellipsis: false,
        ..cx.style.clone()
    }
}

/// Lays out what the field shows, or its placeholder while it is empty.
fn lay_out(cx: &mut LeafCx<'_>, field: &Field, width: Option<f32>) -> (TextLayout, bool) {
    let style = style_for(cx, field.options.multiline);
    let constraints = Constraints {
        max_width: width.filter(|_| field.options.multiline || style.direction.is_rtl()),
        scale: cx.scale,
    };
    let shown = field.shown();
    let empty = shown.text.is_empty();
    let layout = if field.options.multiline {
        // Typing shapes only the paragraph it is in.
        cx.text.layout_paragraphs(&shown, &style, constraints)
    } else {
        cx.text.layout(&shown, &style, constraints)
    };
    (layout, empty)
}

impl Leaf for FieldView {
    fn measure(&mut self, cx: &mut LeafCx<'_>, width: Option<f32>) -> Size {
        let field = self.field.borrow();
        if !field.options.multiline {
            let line = cx.text.layout(
                &"Ag".into(),
                &style_for(cx, false),
                Constraints::default().scaled(cx.scale),
            );
            if let Some(completer) = &self.completer {
                completer.line.set(line.size().height);
            }
            return Size::new(width.unwrap_or(PREFERRED_WIDTH), line.size().height);
        }
        // A minimum content query must not count one line per letter.
        let at = width.filter(|w| *w >= 1.0).unwrap_or(PREFERRED_WIDTH);
        let (mut layout, empty) = lay_out(cx, &field, Some(at));
        if empty && !field.placeholder.is_empty() {
            let style = style_for(cx, true);
            let constraints = Constraints::width(at).scaled(cx.scale);
            layout = cx
                .text
                .layout(&field.placeholder.clone().into(), &style, constraints);
        }
        // Rows are lines of the plain style; a line with a tall object counts for more.
        let plain = cx.text.layout(
            &"Ag".into(),
            &style_for(cx, true),
            Constraints::default().scaled(cx.scale),
        );
        let line = plain.lines().first().map_or(0.0, |l| l.height);
        if let Some(completer) = &self.completer {
            completer.line.set(line);
        }
        let (min, max) = field.rows;
        if let Some(height) = &self.resize_min_height {
            height.set(min as f32 * line);
        }
        let content: f32 = layout.lines().iter().map(|l| l.height).sum();
        let height = content.clamp(min as f32 * line, max.max(min) as f32 * line);
        Size::new(width.unwrap_or(PREFERRED_WIDTH), height)
    }

    fn holds_elements(&self) -> bool {
        self.field.borrow().options.rich || self.completer.is_some()
    }

    fn child_sizes(&mut self, sizes: &[(Size, Option<f32>)]) {
        let objects = sizes.get(usize::from(self.completer.is_some())..);
        self.field.borrow_mut().object_sizes = objects.unwrap_or_default().to_vec();
    }

    fn place_children(&mut self, cx: &mut LeafCx<'_>, size: Size) -> Vec<Option<Rect>> {
        let field = self.field.borrow();
        let (layout, _) = lay_out(cx, &field, Some(size.width));
        let scroll = scroll_for(&field, &layout, field.caret_rect(&layout), size);
        let count = field.object_sizes.len();
        let mut places = vec![None; count];
        // Where the popup's sign stands, or the caret while there is none.
        let anchor = self.completer.as_ref().map(|completer| {
            let at = completer
                .at()
                .map_or(field.shown_caret(), TextPosition::downstream);
            let caret = layout.caret_rect(at);
            let x = (caret.x - scroll.x).clamp(0.0, size.width);
            let y = (caret.y - scroll.y).clamp(0.0, size.height);
            Rect::new(x, y, caret.width, caret.height)
        });
        for placed in layout.boxes() {
            let rect = Rect::new(
                placed.rect.x - scroll.x,
                placed.rect.y - scroll.y,
                placed.rect.width,
                placed.rect.height,
            );
            if let Some(place) = usize::try_from(placed.id)
                .ok()
                .and_then(|n| places.get_mut(n))
                && rect.bottom() > 0.0
                && rect.y < size.height
            {
                *place = Some(rect);
            }
        }
        if let Some(anchor) = anchor {
            places.insert(0, Some(anchor));
        }
        places
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
        let mut field = self.field.borrow_mut();
        let scale = cx.scale;
        let view = Size::new(rect.width / scale, rect.height / scale);
        let (layout, empty) = lay_out(cx, &field, Some(view.width));
        let mut caret = field.caret_rect(&layout);
        let scroll = scroll_for(&field, &layout, caret, view);
        let rtl = cx.style.direction.is_rtl();
        if empty && rtl && cx.style.align == mara_text::TextAlign::Start {
            caret.x = view.width;
        }

        field.scroll = scroll;
        field.follow_caret = false;
        field.view = view;
        field.origin = Point::new(rect.x / scale, rect.y / scale);

        // Whole pixels, so that scrolling keeps glyphs sharp.
        let origin = Point::new(
            rect.x - (field.scroll.x * scale).round(),
            rect.y - (field.scroll.y * scale).round(),
        );
        let place = |r: Rect| {
            let left = (origin.x + r.x * scale).round();
            let top = (origin.y + r.y * scale).round();
            let right = (origin.x + r.right() * scale).round();
            let bottom = (origin.y + r.bottom() * scale).round();
            Rect::from_ltrb(left, top, right, bottom)
        };
        if let Some(colors) = self.theme.try_with(|t| t.colors) {
            self.colors = colors;
        }
        let colors = self.colors;
        // A field disabled while focused keeps the focus but takes no input.
        let editing = field.focused && !cx.disabled;
        let focused = editing && cx.window_focused;

        let rows = |layer, layout: &TextLayout, out: &mut Scene| {
            paint_visible(layout, origin, rect, scale, layer, out);
        };
        // Where the caret goes while the placeholder is up, beside its first
        // letter rather than on it.
        let mut beside_hint = None;
        let mut hint_layout = None;
        if !empty {
            rows(PaintLayer::Backgrounds, &layout, out);
        }
        if focused && !empty {
            for band in layout.selection_bands(field.shown_selection(), origin, scale) {
                out.push(Op::Rect(RectOp::new(band, colors.selection)));
            }
        }
        if let Some(speller) = &self.speller {
            if let Some(due) = speller.follow(&field.editor.display_text(), cx.now) {
                cx.wake_at(due);
            }
            let caret_at = field.editor.selection().is_empty();
            let typing = (focused && caret_at).then(|| field.editor.focus().index);
            // Only those in view: each takes a walk through the lines to place.
            let shown = visible_bytes(&layout, field.scroll.y, view.height);
            for mark in speller.marks(typing, field.editor.preedit_range()) {
                if mark.end > shown.start && mark.start < shown.end {
                    underline(&layout, mark, origin, scale, colors.danger, rect, out);
                }
            }
        }
        if empty && !field.placeholder.is_empty() {
            let style = TextStyle {
                color: colors.text_muted,
                ..style_for(cx, field.options.multiline)
            };
            let constraints = Constraints {
                max_width: (field.options.multiline || rtl).then_some(view.width),
                scale,
            };
            let hint = cx
                .text
                .layout(&field.placeholder.clone().into(), &style, constraints);
            rows(PaintLayer::Text, &hint, out);
            let start = hint.caret_rect(TextPosition::downstream(0)).x;
            let rtl = hint
                .lines()
                .first()
                .is_some_and(|l| start > l.x + l.width * 0.5);
            beside_hint = Some(((origin.x + start * scale).round(), rtl));
            hint_layout = Some(hint);
        } else {
            rows(PaintLayer::Text, &layout, out);
        }

        if editing {
            if std::mem::take(&mut field.restart_blink) {
                field.blink_since = Some(cx.now);
            }
            let since = field.blink_since.map_or(cx.now, |s| s.min(cx.now));
            field.blink_since = Some(since);
            let idle = cx.now.saturating_duration_since(since);
            let look = field.caret;
            let turn = look
                .blink
                .filter(|_| cx.window_focused && idle < BLINK_FOR)
                .map(|every| (every, idle.as_nanos() / every.as_nanos().max(1)));
            if let Some((every, phase)) = turn {
                cx.wake_at(since + every * (phase as u32 + 1));
            }
            let lit = cx.window_focused && turn.is_none_or(|(_, phase)| phase.is_multiple_of(2));
            if lit && field.editor.selection().is_empty() || field.editor.preedit().is_some() {
                let color = look.color.unwrap_or(colors.accent_text);
                let thick = (look.width * scale).round().max(1.0);
                if look.shape != CaretShape::Line {
                    let (over, at) = match &hint_layout {
                        Some(hint) => (hint, TextPosition::downstream(0)),
                        None => (&layout, field.shown_caret()),
                    };
                    let mut bar = place(letter_at(over, at, cx.style.size));
                    bar.x = bar.x.min(rect.right() - bar.width).max(rect.x);
                    if look.shape == CaretShape::Block {
                        out.push(Op::Rect(RectOp::new(bar, color)));
                        let on = readable_on(color);
                        letters_in(over, origin, bar, scale, Some(on), out);
                    } else {
                        let line = over.lines().iter().rfind(|l| l.top <= caret.y + 0.5);
                        // Below the tails of the letters where the line is tall enough.
                        let under = line.map_or(bar.bottom(), |l| {
                            let y = l.baseline + cx.style.size * 0.22;
                            (origin.y + y * scale).round()
                        });
                        bar.y = under.min(rect.bottom() - thick);
                        bar.height = thick;
                        out.push(Op::Rect(RectOp::new(bar, color)));
                        // A tail that reaches it stays whole.
                        letters_in(over, origin, bar, scale, None, out);
                    }
                }
                let mut bar = place(caret);
                bar.width = thick;
                // Keep a caret at the very end inside the field.
                bar.x = bar.x.min(rect.right() - bar.width).max(rect.x);
                if let Some((start, rtl)) = beside_hint {
                    // One clear pixel, in the room the clip leaves at the start.
                    bar.x = if rtl {
                        if cx.style.direction.is_rtl() {
                            (start + 1.0).min(rect.right() - bar.width)
                        } else {
                            start + 1.0
                        }
                    } else {
                        (start - bar.width - 1.0).max(rect.x - (look.room() * scale).floor())
                    };
                }
                if look.shape == CaretShape::Line {
                    out.push(Op::Rect(RectOp::new(bar, color)));
                }
            }
            // Passwords are typed without an input method, which would show them.
            if !field.options.password {
                cx.set_ime_area(Rect::new(
                    (caret.x - field.scroll.x).clamp(0.0, view.width),
                    caret.y - field.scroll.y,
                    1.0,
                    caret.height,
                ));
            }
        }
        field.layout = Some(layout);
    }
}

/// The box of the letter behind a caret position, or half a letter's worth of room where a
/// line ends.
fn letter_at(layout: &TextLayout, at: TextPosition, size: f32) -> Rect {
    let mut caret = layout.caret_rect(at);
    let rest = layout.text().get(at.index..).unwrap_or_default();
    let next = GraphemeClusterSegmenter::new().segment_str(rest).nth(1);
    if let Some(end) = next.filter(|_| !rest.starts_with(['\n', '\r'])) {
        let rects = layout.selection_rects(at.index..at.index + end);
        // Not one at the start of the next line, while the caret is at the end of this.
        if let Some(letter) = rects
            .first()
            .filter(|r| (r.y - caret.y).abs() < 1.0 && r.width >= 1.0)
        {
            return *letter;
        }
    }
    caret.width = size * 0.5;
    if layout.is_rtl_at(at.index) {
        caret.x -= caret.width;
    }
    caret
}

/// Black or white, whichever is easier to read on `color`.
fn readable_on(color: Color) -> Color {
    if color.luminance() > 0.179 {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

/// The letters inside `bar` once more, in `color` or their own.
fn letters_in(
    layout: &TextLayout,
    origin: Point,
    bar: Rect,
    scale: f32,
    color: Option<Color>,
    out: &mut Scene,
) {
    let mut clip = Layer::new(bar);
    clip.clip = Some(Clip::Shape(Shape::rect(bar)));
    out.push(Op::PushLayer(clip));
    let mut letters = Scene::new((0, 0), Color::TRANSPARENT);
    paint_visible(layout, origin, bar, scale, PaintLayer::Text, &mut letters);
    for mut op in letters.into_ops() {
        if let Op::Glyphs(run) = &mut op {
            if let Some(color) = color {
                run.brush = color.into();
            }
            out.push(op);
        }
    }
    out.push(Op::PopLayer);
}

/// The bytes of the lines that show in a view `height` tall, scrolled by `top`.
fn visible_bytes(layout: &TextLayout, top: f32, height: f32) -> Range<usize> {
    let lines = layout.lines();
    let first = lines.partition_point(|l| l.top + l.height <= top);
    let end = lines.partition_point(|l| l.top < top + height);
    match lines.get(first..end) {
        Some([first, .., last]) => first.range.start..last.range.end,
        Some([only]) => only.range.clone(),
        _ => 0..0,
    }
}

/// How far the text is scrolled in a view of this size. The same answer before
/// painting, where the objects are placed, and while painting. `caret` is where the
/// field has it.
fn scroll_for(field: &Field, layout: &TextLayout, mut caret: Rect, view: Size) -> Point {
    // At the end of the text there is no letter to stand on, but the caret has a width.
    let width = match field.caret.shape {
        CaretShape::Line => field.caret.width.max(1.0),
        _ => caret.height * 0.5,
    };
    // A thin caret is moved inwards instead, so that text that just fits does not scroll.
    let end = if width > Caret::new().width {
        caret.x + width
    } else {
        caret.right()
    };
    caret.width = width;
    let mut scroll = field.scroll;
    let follow_resize = field.view != view && (!field.options.multiline || field.focused);
    if field.follow_caret || follow_resize {
        keep_visible(&mut scroll, caret, view);
    }
    let content = layout.size();
    let max_x = (content.width.max(end) - view.width).max(0.0);
    let max_y = (content.height - view.height).max(0.0);
    Point::new(
        if field.options.multiline {
            0.0
        } else {
            scroll.x.clamp(0.0, max_x)
        },
        scroll.y.clamp(0.0, max_y),
    )
}

/// Scrolls just far enough that the caret is inside the view.
fn keep_visible(scroll: &mut Point, caret: Rect, view: Size) {
    if caret.x < scroll.x {
        scroll.x = caret.x;
    } else if caret.right() > scroll.x + view.width {
        scroll.x = caret.right() - view.width;
    }
    if caret.y < scroll.y {
        scroll.y = caret.y;
    } else if caret.bottom() > scroll.y + view.height {
        scroll.y = caret.bottom() - view.height;
    }
}

/// Paints the glyphs that can show inside `view`. Scrolled away text would
/// only be clipped later, after costing damage and drawing time.
fn paint_visible(
    layout: &TextLayout,
    origin: Point,
    view: Rect,
    scale: f32,
    layer: PaintLayer,
    out: &mut Scene,
) {
    let mut all = Scene::new((0, 0), Color::TRANSPARENT);
    let top = (view.y - origin.y) / scale;
    layout.paint_rows(origin, top, top + view.height / scale, layer, &mut all);
    for op in all.ops() {
        let Op::Glyphs(run) = op else {
            out.push(op.clone());
            continue;
        };
        // Glyphs reach about their size around the point they are placed at.
        let near = view.outset(run.size * 1.5);
        let glyphs: Vec<_> = run
            .glyphs
            .iter()
            .filter(|g| near.contains(Point::new(g.x, g.y)))
            .copied()
            .collect();
        if !glyphs.is_empty() {
            let mut run = run.clone();
            run.glyphs = glyphs.into();
            out.push(Op::Glyphs(run));
        }
    }
}
