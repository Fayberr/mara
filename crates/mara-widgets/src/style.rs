//! What widgets share: reading theme tokens reactively, the look of interactive
//! surfaces, and a few small parts.

use crate::theme::{Theme, use_theme};
use mara_reactive::{Reactive, Signal};
use mara_types::CursorIcon;
use mara_ui::{
    Align, Ease, Element, Interactive, Prop, Shadow, Styled, Transition, column, row, svg_path,
};
use std::rc::Rc;

/// A property value taken from the theme, following theme switches.
pub(crate) fn token<T: 'static>(
    theme: Signal<Theme>,
    pick: impl Fn(&Theme) -> T + 'static,
) -> impl Fn() -> T {
    move || theme.with(&pick)
}

/// A length of something small beside text, which grows with it.
pub(crate) fn symbol(theme: Signal<Theme>, length: f32) -> impl Fn() -> f32 + Copy {
    move || theme.with(|t| t.symbol(length))
}

/// A shared, clonable source, so one condition can drive several properties.
pub(crate) fn shared<T: 'static>(source: impl Reactive<T>) -> Rc<dyn Fn() -> T> {
    Rc::new(move || source.get())
}

/// The keyboard focus ring.
pub(crate) fn focus_ring<T: Interactive>(element: T, theme: Signal<Theme>) -> T {
    element.focus_visible(move |s| s.shadow_rx(token(theme, |t| t.focus_ring(t.colors.focus_ring))))
}

/// How widgets move: short and quiet. Under reduced motion `mara-ui` applies
/// changes at once, so nothing here has to check for it.
pub(crate) fn motion(theme: Signal<Theme>, props: impl IntoIterator<Item = Prop>) -> Transition {
    let fast = theme.with_untracked(|t| t.motion.fast);
    Transition::new(props, fast, Ease::OUT)
}

/// The properties that change between the states of a control.
pub(crate) const STATE_PROPS: [Prop; 6] = [
    Prop::Bg,
    Prop::Color,
    Prop::Border,
    Prop::Shadow,
    Prop::Opacity,
    Prop::Transform,
];

/// Behavior every clickable or focusable surface shares.
pub(crate) fn interactive<T: Interactive>(element: T, theme: Signal<Theme>) -> T {
    focus_ring(
        element
            .cursor(CursorIcon::Pointer)
            .transition(motion(theme, STATE_PROPS))
            .disabled_style(|s| s.opacity(0.45).cursor(CursorIcon::Default)),
        theme,
    )
}

/// The soft shadow under raised parts such as knobs and selected segments.
pub(crate) fn lift(theme: Signal<Theme>) -> impl Fn() -> [Shadow; 2] {
    token(theme, |t| {
        [
            Shadow::new(0.0, 1.0, 2.0, t.colors.shadow),
            Shadow::new(0.0, 0.0, 0.0, t.colors.border).spread(0.5),
        ]
    })
}

/// A 16 by 16 icon from filled path data, in the inherited text color. It is `size` large
/// beside text of the usual size.
pub(crate) fn glyph(data: &str, size: f32) -> Element {
    let icon = svg_path(data)
        .view_box(0.0, 0.0, 16.0, 16.0)
        .size_rx(symbol(use_theme(), size))
        .shrink(0.0);
    match data {
        crate::icons::ARROW_RIGHT | crate::icons::CHEVRON_LEFT | crate::icons::CHEVRON_RIGHT => {
            icon.in_rtl(|s| s.scale_xy(-1.0, 1.0))
        }
        _ => icon,
    }
}

/// Turns the physical horizontal arrows into reading-order arrows.
pub(crate) fn reading_key(key: &mara_types::Key, rtl: bool) -> &mara_types::Key {
    use mara_types::Key;
    match (key, rtl) {
        (Key::ArrowLeft, true) => &Key::ArrowRight,
        (Key::ArrowRight, true) => &Key::ArrowLeft,
        _ => key,
    }
}

/// Keeps a widget at its own width inside a column while it still follows the
/// alignment of a row, which `align_self` alone cannot do for both.
pub(crate) fn hug(element: Element) -> Element {
    row().align(Align::Center).child(element)
}

/// The icon button inside a field that opens a picker.
pub(crate) fn picker_button(theme: Signal<Theme>, icon: &str) -> Element {
    column()
        .size_rx(token(theme, |t| t.control.md - 8.0))
        .shrink(0.0)
        .center()
        .cursor(CursorIcon::Pointer)
        .radius_rx(token(theme, |t| t.radius.sm + 1.0))
        .color_rx(token(theme, |t| t.colors.text_secondary))
        .transition(motion(theme, STATE_PROPS))
        .hover(move |s| s.bg_rx(token(theme, |t| t.colors.hover)))
        .active(move |s| s.bg_rx(token(theme, |t| t.colors.active)))
        .child(glyph(icon, 14.0))
}
