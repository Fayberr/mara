//! Every widget: the controls light and dark side by side, and a second page
//! for everything that floats.
//!
//! `cargo run -p mara --example widgets` opens a window.
//! `cargo run -p mara --example widgets -- --snapshot widgets.png [scale]` renders it
//! to PNGs without one: the controls, then the overlay page and a dialog in
//! each theme.

mod overlays;

use mara::prelude::*;
use mara_testing::{TestApp, test_id};
use std::error::Error;

const WIDTH: f32 = 1240.0;
const HEIGHT: f32 = 968.0;

fn section(title: &'static str) -> Element {
    let theme = use_theme();
    text(title)
        .font_weight(weight::SEMIBOLD)
        .font_size_rx(move || theme.with(|t| t.text.body))
}

fn muted(content: &'static str) -> Element {
    let theme = use_theme();
    text(content)
        .font_size_rx(move || theme.with(|t| t.text.small))
        .color_rx(move || theme.with(|t| t.colors.text_muted))
}

fn field(name: &'static str, control: impl IntoElement) -> Element {
    column().gap(5.0).child(label(name)).child(control)
}

fn buttons(cx: Scope) -> impl IntoElement {
    let saving = cx.signal(true);
    card()
        .child(section("Buttons"))
        .child(
            row()
                .gap(8.0)
                .align(Align::Center)
                .child(button("Save changes").primary())
                .child(button("Cancel"))
                .child(button("Discard").ghost())
                .child(button("Delete").danger().icon(icons::TRASH))
                .child(spacer())
                .child(icon_button(icons::PLUS, "Add"))
                .child(icon_button(icons::SEARCH, "Search")),
        )
        .child(
            row()
                .gap(8.0)
                .align(Align::Center)
                .child(button("Saving").primary().loading(saving))
                .child(button("Disabled").disabled(true))
                .child(button("Disabled").primary().disabled(true))
                .child(spacer())
                .child(button("Small").small().icon(icons::CHECK))
                .child(button("Large").large().primary()),
        )
}

fn selection(cx: Scope) -> impl IntoElement {
    let (mail, push, some) = (cx.signal(true), cx.signal(false), cx.signal(false));
    let (wifi, sound) = (cx.signal(true), cx.signal(false));
    let plan = cx.signal(1);
    let group = || column().gap(6.0).align(Align::Start);
    card().child(section("Selection")).child(
        row()
            .gap(28.0)
            .align(Align::Start)
            .child(
                group()
                    .child(checkbox(mail).label("Email updates"))
                    .child(checkbox(push).label("Push messages"))
                    .child(
                        checkbox(some)
                            .label("All channels")
                            .mixed(move || !some.get()),
                    )
                    .child(checkbox(mail).label("Locked").disabled(true)),
            )
            .child(
                group()
                    .child(switch(wifi).label("Wi-Fi"))
                    .child(switch(sound).label("Sounds"))
                    .child(switch(wifi).label("Locked").disabled(true)),
            )
            .child(radio_group(plan, ["Free", "Team", "Business"])),
    )
}

fn inputs(cx: Scope) -> impl IntoElement {
    let name = cx.signal(String::from("Ada Lovelace"));
    let empty = cx.signal(String::new());
    let secret = cx.signal(String::from("correct horse"));
    let email = cx.signal(String::from("ada@"));
    let notes = cx.signal(String::from(
        "Text areas grow with their content up to a limit and then scroll. \
         Enter starts a new line.",
    ));
    let column_of = || column().gap(10.0).grow(1.0).basis(0.0);
    card().child(section("Inputs")).child(
        row()
            .gap(14.0)
            .align(Align::Start)
            .child(
                column_of()
                    .child(field("Name", text_input(name).test_id("name")))
                    .child(field(
                        "Search",
                        text_input(empty)
                            .placeholder("Search projects")
                            .prefix(
                                svg_path(icons::SEARCH)
                                    .view_box(0.0, 0.0, 16.0, 16.0)
                                    .size(14.0),
                            )
                            .suffix(muted("Ctrl K")),
                    ))
                    .child(field("Password", text_input(secret).password())),
            )
            .child(
                column_of()
                    .child(
                        field(
                            "Email",
                            text_input(email).invalid(move || !email.get().contains('.')),
                        )
                        .child({
                            let theme = use_theme();
                            text("Enter a complete address.")
                                .font_size_rx(move || theme.with(|t| t.text.small))
                                .color_rx(move || theme.with(|t| t.colors.danger_text))
                        }),
                    )
                    .child(field("Notes", text_area(notes).rows(3, 5))),
            ),
    )
}

fn values(cx: Scope) -> impl IntoElement {
    let volume = cx.signal(64.0);
    card()
        .child(section("Values and status"))
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(slider(volume).range(0.0, 100.0).grow(1.0))
                .child(text_rx(move || format!("{:.0}%", volume.get())).width(36.0))
                .child(progress(move || volume.get() / 100.0).width(150.0))
                .child(spinner()),
        )
        .child(
            row()
                .gap(8.0)
                .align(Align::Center)
                .child(avatar("Ada Lovelace"))
                .child(avatar("Grace Hopper"))
                .child(avatar("Linus"))
                .child(spacer())
                .child(badge("Draft"))
                .child(badge("New").tone(Tone::Accent))
                .child(badge("Online").tone(Tone::Success))
                .child(badge("Failed").tone(Tone::Danger)),
        )
}

fn navigation(cx: Scope) -> impl IntoElement {
    let tab = cx.signal(0);
    let range = cx.signal(1);
    card()
        .child(
            row()
                .align(Align::Center)
                .justify(Justify::SpaceBetween)
                .child(section("Navigation"))
                .child(segmented(range, ["Day", "Week", "Month"])),
        )
        .child(
            tabs(tab)
                .tab("Overview", |_| {
                    row()
                        .gap(6.0)
                        .child(muted("Nothing needs your attention."))
                        .child(link("View activity").font_size(12.5))
                })
                .tab("Members", |_| muted("Three people have access."))
                .tab("Billing", |_| muted("Next invoice on the first.")),
        )
        .child(divider())
        .child(
            row()
                .justify(Justify::SpaceBetween)
                .child(muted("Arrow keys move inside groups and tab bars."))
                .child(link("Keyboard shortcuts").font_size(12.5)),
        )
}

fn panel(cx: Scope) -> Element {
    column()
        .padding(16.0)
        .gap(12.0)
        .child(buttons(cx))
        .child(selection(cx))
        .child(inputs(cx))
        .child(values(cx))
        .child(navigation(cx))
}

fn side(theme: Signal<Theme>) -> Element {
    column()
        .grow(1.0)
        .basis(0.0)
        .child(themed(theme, panel).test_id("side"))
}

fn controls(cx: Scope) -> Element {
    let light = cx.signal(Theme::light());
    let dark = cx.signal(Theme::dark());
    row().child(side(light)).child(side(dark))
}

fn view(cx: Scope) -> Element {
    let page = cx.signal(0);
    let dark = cx.signal(false);
    let theme = cx.signal(Theme::light());
    cx.effect(move || {
        theme.set(if dark.get() {
            Theme::dark()
        } else {
            Theme::light()
        });
    });
    column()
        .child(themed(theme, move |_| {
            let theme = use_theme();
            row()
                .padding(10.0)
                .gap(16.0)
                .align(Align::Center)
                .bg_rx(move || theme.with(|t| t.colors.canvas))
                .child(segmented(page, ["Controls", "Overlays"]))
                .child(switch(dark).label("Dark"))
        }))
        .child(dynamic(move |cx| match page.get() {
            0 => controls(cx),
            _ => {
                let shown = overlays::Shown::new(cx);
                themed(theme, move |cx| overlays::page(cx, shown))
            }
        }))
}

fn snapshot(path: &str, scale: f32) -> Result<(), Box<dyn Error>> {
    let mut app = TestApp::builder()
        .size(WIDTH, HEIGHT)
        .scale(scale)
        .verify_damage(false)
        .build(controls);
    // A selection and focus in the light half, so both can be judged.
    let names = app.find_all(test_id("name"));
    let first = names.first().copied().ok_or("no name field")?;
    let at = app.ui().bounds(first).ok_or("the field has no bounds")?;
    app.click_at(at.right() - 8.0, at.center().y);
    app.key("Ctrl+Shift+Left");
    app.advance(3000);
    save(&app, path)?;
    for (suffix, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
        let base = path.strip_suffix(".png").unwrap_or(path);
        overlays::snapshot(base, suffix, theme, scale)?;
    }
    Ok(())
}

fn save(app: &TestApp, path: &str) -> Result<(), Box<dyn Error>> {
    app.pixels().save(std::path::Path::new(path))?;
    println!("wrote {path}");
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--snapshot") {
        let path = args.next().unwrap_or_else(|| "widgets.png".into());
        let scale = args.next().map_or(Ok(1.0), |s| s.parse())?;
        return snapshot(&path, scale);
    }
    let window = Window::new("Mara widgets").size(WIDTH, HEIGHT + 52.0);
    App::new().window(window, view).run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_lint_passes_for_controls_and_overlays() {
        for scale in [1.0_f32, 1.25_f32] {
            let mut app = TestApp::builder()
                .size(WIDTH, HEIGHT)
                .scale(scale)
                .build(controls);
            app.advance(300);
            app.render();
            let report = app.lint();
            assert!(
                report.is_clean(),
                "widgets controls lint failed ({scale}x):\n{report}"
            );
            for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
                let mut app =
                    TestApp::builder()
                        .size(WIDTH, HEIGHT)
                        .scale(scale)
                        .build(move |cx| {
                            let shown = overlays::Shown::new(cx);
                            let theme = cx.signal(theme.clone());
                            themed(theme, move |cx| overlays::page(cx, shown))
                        });
                app.advance(300);
                app.render();
                let report = app.lint();
                assert!(
                    report.is_clean(),
                    "widgets overlays lint failed ({mode} {scale}x):\n{report}"
                );
            }
        }
    }
}
