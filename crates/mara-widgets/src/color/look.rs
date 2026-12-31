//! The themed look of a color picker.

use super::{PickerPart, SwatchState, ThumbState, TrackState};
use crate::style::token;
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_types::{Color, CursorIcon, Rect, Size};
use mara_ui::{
    ClipShape, Element, Interactive, Painter, Shadow, Shadows, Styled, canvas, column,
    linear_gradient, stack,
};

const SQUARE: f32 = 6.0;

/// The gray squares that show what lets something through.
fn checks() -> Element {
    canvas(|painter: &mut Painter, size: Size| {
        painter.fill_rect(Rect::new(0.0, 0.0, size.width, size.height), Color::WHITE);
        let gray = Color::hex(0xc4c6cc);
        let (mut row, mut y) = (0_u32, 0.0);
        while y < size.height {
            let mut x = if row % 2 == 0 { 0.0 } else { SQUARE };
            while x < size.width {
                let w = SQUARE.min(size.width - x);
                let h = SQUARE.min(size.height - y);
                painter.fill_rect(Rect::new(x, y, w, h), gray);
                x += SQUARE * 2.0;
            }
            (row, y) = (row + 1, y + SQUARE);
        }
    })
    .absolute()
    .inset(0.0)
    .pointer_events(false)
}

/// A line just outside, so that white does not run into a white page.
fn outline(theme: Signal<Theme>) -> impl Fn() -> Shadows {
    move || {
        theme.with(|t| {
            Shadow::new(0.0, 0.0, 0.0, t.colors.border)
                .spread(1.0)
                .into()
        })
    }
}

/// The line around a shown color: the quiet one, or one that carries the edge
/// alone when the color is that of what lies around it.
fn edge(theme: &Theme, color: Color) -> Color {
    let near = |other: Color| {
        let over = |c: f32, under: f32| c * color.a + under * (1.0 - color.a);
        [
            over(color.r, other.r) - other.r,
            over(color.g, other.g) - other.g,
            over(color.b, other.b) - other.b,
        ]
        .iter()
        .all(|d| d.abs() < 0.08)
    };
    let c = &theme.colors;
    if near(c.surface) || near(c.canvas) || near(c.raised) {
        c.border_control
    } else {
        c.border
    }
}

fn hues(angle: f32) -> mara_ui::Gradient {
    linear_gradient(
        angle,
        [
            Color::hex(0xff0000),
            Color::hex(0xffff00),
            Color::hex(0x00ff00),
            Color::hex(0x00ffff),
            Color::hex(0x0000ff),
            Color::hex(0xff00ff),
            Color::hex(0xff0000),
        ],
    )
}

/// The area or a slider, without its thumb.
pub(super) fn track(theme: Signal<Theme>, state: TrackState) -> Element {
    let alpha = move |angle| {
        let color = state.color();
        linear_gradient(angle, [color.with_alpha(0.0), color.with_alpha(1.0)])
    };
    match state.part() {
        PickerPart::Area => {
            let black = Color::BLACK;
            // One clip over two square layers: rounding each on its own would
            // leave the hue shining through at the black corners.
            let round = move || ClipShape::inset(0.0).radius(theme.with(|t| t.radius.md));
            column()
                .height(160.0)
                .radius_rx(token(theme, |t| t.radius.md))
                .shadow_rx(outline(theme))
                .child(
                    column()
                        .absolute()
                        .inset(0.0)
                        .pointer_events(false)
                        .clip_rx(round)
                        .bg_rx(move || linear_gradient(90.0, [Color::WHITE, state.color()]))
                        .child(
                            column()
                                .absolute()
                                .inset(0.0)
                                .bg(linear_gradient(180.0, [black.with_alpha(0.0), black])),
                        ),
                )
        }
        PickerPart::Hue => column()
            .height(12.0)
            .radius(6.0)
            .shadow_rx(outline(theme))
            .bg(hues(90.0))
            .in_rtl(|s| s.bg(hues(270.0))),
        PickerPart::Alpha => column()
            .height(12.0)
            .radius(6.0)
            .shadow_rx(outline(theme))
            .child(
                stack()
                    .absolute()
                    .inset(0.0)
                    .pointer_events(false)
                    .clip(ClipShape::inset(0.0).radius(6.0))
                    .child(checks())
                    .child(
                        column()
                            .absolute()
                            .inset(0.0)
                            .bg_rx(move || alpha(90.0))
                            .in_rtl(|s| s.bg_rx(move || alpha(270.0))),
                    ),
            ),
    }
}

pub(super) fn thumb(theme: Signal<Theme>, state: ThumbState) -> Element {
    let ring = state;
    column()
        .size(16.0)
        .rounded_full()
        .border(2.0, Color::WHITE)
        .bg_rx(move || state.color())
        .shadow_rx(move || {
            let dark = Color::rgba8(0, 0, 0, 110);
            if ring.focused() {
                Shadows::from(theme.with(|t| t.focus_ring(t.colors.focus_ring)))
            } else {
                Shadow::new(0.0, 0.0, 0.0, dark).spread(1.0).into()
            }
        })
}

/// The color chosen now, over the squares.
pub(super) fn preview(theme: Signal<Theme>, color: Signal<Color>) -> Element {
    stack()
        .size_rx(token(theme, |t| t.control.md))
        .shrink(0.0)
        .radius_rx(token(theme, |t| t.radius.md))
        .shadow_rx(move || {
            let color = color.get();
            theme.with(|t| Shadows::from(Shadow::new(0.0, 0.0, 0.0, edge(t, color)).spread(1.0)))
        })
        .clip_rx(move || ClipShape::inset(0.0).radius(theme.with(|t| t.radius.md)))
        .child(checks())
        .child(column().absolute().inset(0.0).bg_rx(move || color.get()))
}

pub(super) fn swatch(theme: Signal<Theme>, state: SwatchState) -> Element {
    let color = state.color();
    let ring = state;
    stack()
        .size(24.0)
        .radius_rx(token(theme, |t| t.radius.sm + 1.0))
        .cursor(CursorIcon::Pointer)
        .shadow_rx(move || {
            let (focused, chosen) = (ring.focused(), ring.selected());
            theme.with(|t| {
                if focused {
                    t.focus_ring(t.colors.focus_ring).into()
                } else if chosen {
                    // A gap of the page's color, then a dark line.
                    [
                        Shadow::new(0.0, 0.0, 0.0, t.colors.surface).spread(1.0),
                        Shadow::new(0.0, 0.0, 0.0, t.colors.text).spread(3.0),
                    ]
                    .into()
                } else {
                    Shadows::from(Shadow::new(0.0, 0.0, 0.0, edge(t, color)).spread(1.0))
                }
            })
        })
        .child(
            column()
                .absolute()
                .inset(0.0)
                .clip_rx(move || ClipShape::inset(0.0).radius(theme.with(|t| t.radius.sm + 1.0)))
                .child((color.a < 1.0).then(checks))
                .child(column().absolute().inset(0.0).bg(color)),
        )
}
