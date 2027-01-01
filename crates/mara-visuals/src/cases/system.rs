//! Looks that follow what the user set in the system.

use crate::{Case, case};
use mara_testing::TestApp;
use mara_types::WindowEvent;
use mara_ui::{accent_color, less_transparency, prelude::*, safe_area, text_scale};
use mara_widgets::{
    Theme, Tone, badge, button, card, checkbox, color_picker, link, switch, text_input, themed,
    use_theme,
};

const SYSTEM: &str = "the reference browser cannot be told about this setting of the system";

pub const CASES: &[Case] = &[
    case("system-accent-orange", widgets, "")
        .size(360, 290)
        .prepare(|app| accent(app, 0xed5b00))
        .own(SYSTEM),
    case("system-accent-pale-125", widgets, "")
        .size(360, 290)
        .scale(1.25)
        .prepare(|app| accent(app, 0xf5e6a8))
        .own(SYSTEM),
    case("system-text-size", widgets, "")
        .size(440, 400)
        .prepare(larger_text)
        .own(SYSTEM),
    case("system-text-size-125", widgets, "")
        .size(440, 400)
        .scale(1.25)
        .prepare(larger_text)
        .own(SYSTEM),
    case("system-glass", glass, "").size(220, 120).own(SYSTEM),
    case("system-glass-plain", glass, "")
        .size(220, 120)
        .prepare(plain)
        .own(SYSTEM),
    case("system-glass-plain-125", glass, "")
        .size(220, 120)
        .scale(1.25)
        .prepare(plain)
        .own(SYSTEM),
    case("system-keyboard-area", form, "")
        .size(260, 240)
        .prepare(keyboard)
        .own("the reference browser has no keyboard on the screen"),
    case("system-keyboard-area-125", form, "")
        .size(260, 240)
        .scale(1.25)
        .prepare(keyboard)
        .own("the reference browser has no keyboard on the screen"),
    case("system-pipette", pipettes, "")
        .size(560, 330)
        .own(WIDGET),
    case("system-pipette-125", pipettes, "")
        .size(560, 330)
        .scale(1.25)
        .own(WIDGET),
];

const WIDGET: &str = "a control of Mara's own look";

/// The color picker with the button that takes a color from the screen.
fn pipettes(cx: Scope) -> Element {
    let side = |dark: bool| {
        let color = cx.signal(Color::hex(0x3465d9));
        themed(
            cx.signal(if dark { Theme::dark() } else { Theme::light() }),
            move |_| {
                let theme = use_theme();
                column()
                    .width(280.0)
                    .padding(13.0)
                    .height(330.0)
                    .bg_rx(move || theme.with(|t| t.colors.surface))
                    .color_rx(move || theme.with(|t| t.colors.text))
                    .child(color_picker(color).pipette("Pick from the screen", || async { None }))
            },
        )
    };
    row().child(side(false)).child(side(true))
}

/// Writes in the last field, with a keyboard over the lower 100 pixels. The blue part is what
/// it covers.
fn keyboard(app: &mut TestApp) {
    app.scroll(mara_testing::test_id("fields"), (0.0, -1000.0));
    app.click(mara_testing::test_id("field 7"));
    app.screen_keyboard(100.0);
    app.advance(12_000); // the scrollbar fades, the caret rests
}

fn form(cx: Scope) -> Element {
    let fields = column()
        .test_id("fields")
        .grow(1.0)
        .basis(0.0)
        .padding(12.0)
        .gap(8.0)
        .bg(Color::WHITE)
        .overflow(Overflow::Scroll)
        .children((0..8).map(|i| {
            let line = cx.signal(format!("Field {i}"));
            text_input(line)
                .test_id(format!("field {i}"))
                .height(34.0)
                .shrink(0.0)
        }));
    column()
        .full()
        .bg(Color::hex(0x93c5fd))
        .padding_rx(safe_area)
        .child(fields)
}

fn accent(app: &mut TestApp, rgb: u32) {
    app.window_event(WindowEvent::AccentColorChanged(Some(Color::hex(rgb))));
    app.settle();
}

fn larger_text(app: &mut TestApp) {
    app.window_event(WindowEvent::TextScaleChanged(1.5));
    app.settle();
}

fn plain(app: &mut TestApp) {
    app.window_event(WindowEvent::LessTransparencyChanged(true));
    app.settle();
}

fn widgets(cx: Scope) -> Element {
    let side = |dark: bool| {
        let base = move || if dark { Theme::dark() } else { Theme::light() };
        let theme = cx.signal(base());
        cx.effect(move || {
            let sized = base().with_text_scale(text_scale());
            theme.set(match accent_color() {
                Some(color) => sized.with_accent(color),
                None => sized,
            });
        });
        themed(theme, move |cx| {
            let on = cx.signal(true);
            let name = cx.signal(String::from("Ada"));
            let t = use_theme();
            let marked = row()
                .align_self(Align::Start)
                .bg_rx(move || t.with(|t| t.colors.selection))
                .color_rx(move || t.with(|t| t.colors.selection_text))
                .child("Selected");
            card()
                .child(text(if dark { "Dark" } else { "Light" }))
                .child(text_input(name))
                .child(checkbox(on).label("Checked"))
                .child(switch(on).label("On"))
                .child(
                    row()
                        .gap(8.0)
                        .align(Align::Center)
                        .child(link("A link").on_click(|| {}))
                        .child(badge("New").tone(Tone::Accent)),
                )
                .child(marked)
                .child(button("Save").primary())
        })
    };
    row()
        .full()
        .child(side(false).basis(0.0))
        .child(side(true).basis(0.0))
}

fn glass(_: Scope) -> Element {
    let stripe = |rgb| row().grow(1.0).bg(Color::hex(rgb));
    row()
        .full()
        .children([0xef4444, 0xf59e0b, 0x22c55e, 0x3b82f6, 0xa855f7].map(stripe))
        .child(
            row()
                .absolute()
                .inset(24.0)
                .center()
                .radius(16.0)
                .backdrop_blur(12.0)
                .bg(Color::WHITE.with_alpha(0.45))
                .border(1.0, Color::WHITE.with_alpha(0.7))
                .solid_rx(|| less_transparency().then_some(Color::hex(0xf4f4f5)))
                .child("A pane of glass"),
        )
}
