//! How the themed controls look, in both themes and at two scales. These
//! pictures were taken before the controls got replaceable parts.

mod common;

use common::{looks, mount_with, settle, sheet};
use mara_reactive::{Scope, Signal};
use mara_testing::{Role, TestApp, role_name};
use mara_ui::{Element, Interactive, IntoElement, Styled, column, row, text};
use mara_widgets::{
    Date, button, checkbox, combobox, confirm, context_menu, date_field, icon_button, icons,
    menu, menu_item, menu_items, popover, radio_group, segmented, slider, switch, tabs, text_input,
    toast, toaster, tooltip_with_keys,
};

/// A themed column whose text follows the theme.
fn page(children: Vec<Element>) -> Element {
    let theme = mara_widgets::use_theme();
    column()
        .gap(14.0)
        .align(mara_ui::Align::Start)
        .color_rx(move || theme.with(|t| t.colors.text))
        .children(children)
}

fn pictures<T: Copy + 'static>(
    name: &str,
    size: (f32, f32),
    view: impl Fn(Scope) -> (T, Element) + Clone + 'static,
    act: impl Fn(&mut TestApp, T),
) {
    for (look, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(size.0, size.1)
                .scale(scale)
                .clear(theme.colors.canvas),
            view.clone(),
        );
        m.theme.set(theme);
        m.app.render();
        act(&mut m.app, m.state);
        sheet(&mut m.app, &format!("{name}_{look}"));
        m.app.snapshot(&format!("{name}_{look}"));
    }
}

#[test]
fn sliders_and_toggles() {
    pictures(
        "toggles",
        (420.0, 400.0),
        |cx| {
            let on = cx.signal(true);
            let off = cx.signal(false);
            let low = cx.signal(0.0);
            let mid = cx.signal(0.37);
            let high = cx.signal(1.0);
            let plan = cx.signal(1);
            let view = page(vec![
                slider(mid).width(220.0).into_element(),
                row()
                    .gap(16.0)
                    .child(slider(low).width(120.0))
                    .child(slider(high).width(120.0))
                    .into_element(),
                slider(mid).width(220.0).disabled(true).into_element(),
                row()
                    .gap(16.0)
                    .child(switch(off).label("Off"))
                    .child(switch(on).label("On"))
                    .child(switch(on).label("Disabled").disabled(true))
                    .into_element(),
                row()
                    .gap(16.0)
                    .child(checkbox(off).label("Unchecked"))
                    .child(checkbox(on).label("Checked"))
                    .into_element(),
                row()
                    .gap(16.0)
                    .child(checkbox(off).label("Mixed").mixed(|| true))
                    .child(checkbox(on).label("Disabled").disabled(true))
                    .into_element(),
                radio_group(plan, ["Free", "Team", "Business"]).into_element(),
            ]);
            ((), view)
        },
        |app, ()| {
            app.key("Tab");
            app.hover("Unchecked");
        },
    );
}

#[test]
fn tabs_and_segments() {
    pictures(
        "tabs",
        (360.0, 200.0),
        |cx| {
            let open = cx.signal(1);
            let range = cx.signal(0);
            let view = page(vec![
                tabs(open)
                    .tab("General", |_| text("General settings"))
                    .tab("Privacy", |_| text("Privacy settings"))
                    .tab("About", |_| text("About this app"))
                    .width(300.0)
                    .into_element(),
                segmented(range, ["Day", "Week", "Month"]).into_element(),
            ]);
            ((), view)
        },
        |app, ()| {
            app.key("Tab");
            app.key("Tab");
            app.hover("About");
        },
    );
}

#[test]
fn toasts() {
    pictures(
        "toasts",
        (420.0, 320.0),
        |cx| {
            let toasts = mara_widgets::Toasts::new(cx);
            let view = column()
                .child(button("Show").on_click(move || {
                    toasts.show(toast("Copied").persistent());
                    toasts.show(toast("Saved").success().persistent());
                    toasts.show(
                        toast("Upload failed")
                            .description("The file is larger than the limit.")
                            .danger()
                            .action("Retry", || ())
                            .persistent(),
                    );
                }))
                .child(toaster(toasts));
            ((), view)
        },
        |app, ()| {
            app.click("Show");
            app.move_to(1.0, 1.0);
        },
    );
}

#[test]
fn dialogs() {
    pictures(
        "dialog",
        (520.0, 340.0),
        |cx| {
            let open = cx.signal(true);
            let view = column().child(
                confirm(open, "Delete project?")
                    .description("Everything in it goes too. This cannot be undone.")
                    .confirm_label("Delete")
                    .destructive(),
            );
            ((), view)
        },
        |app, ()| settle(app),
    );
}

#[test]
fn popovers_and_tooltips() {
    let view = |cx: Scope| {
        let open = cx.signal(false);
        let trigger = button("Share")
            .on_click(move || open.update(|o| *o = !*o))
            .into_element()
            .child(popover(open, |_| text("Anyone with the link")));
        let view = column()
            .gap(120.0)
            .align(mara_ui::Align::Start)
            .child(trigger)
            .child(
                icon_button(icons::TRASH, "Delete")
                    .tooltip(tooltip_with_keys("Delete the file", "Del")),
            );
        (open, view)
    };
    pictures("popover", (320.0, 240.0), view, |app, open: Signal<bool>| {
        open.set(true);
        app.advance(1000);
    });
    pictures("tooltip", (320.0, 240.0), view, |app, _| {
        app.hover(role_name(Role::Button, "Delete"));
        app.advance(1000);
    });
}

#[test]
fn comboboxes() {
    pictures(
        "combobox",
        (280.0, 260.0),
        |cx| {
            let city = cx.signal(String::from("Ber"));
            let name = cx.signal(String::new());
            let view = page(vec![
                combobox(city, ["Berlin", "Bern", "Lisbon"])
                    .width(200.0)
                    .into_element(),
                text_input(name).placeholder("Name").into_element(),
            ]);
            ((), view)
        },
        |app, ()| {
            app.click(role_name(Role::Button, "Show options"));
        },
    );
}

#[test]
fn menus() {
    pictures(
        "menu",
        (480.0, 300.0),
        |cx| {
            let hidden = cx.signal(true);
            let view = column().align(mara_ui::Align::Start).child(
                menu(button("File"))
                    .heading("File")
                    .item(menu_item("New").shortcut("Ctrl N"))
                    .item(menu_item("Open").icon(icons::FOLDER))
                    .item(menu_item("Print").disabled(true))
                    .separator()
                    .item(menu_item("Show hidden").checked(hidden))
                    .item(
                        menu_item("Share")
                            .submenu(menu_items().item(menu_item("Copy link"))),
                    )
                    .separator()
                    .item(menu_item("Delete").icon(icons::TRASH).danger()),
            );
            ((), view)
        },
        |app, ()| {
            app.click(role_name(Role::Button, "File"));
            app.hover("Share");
            app.advance(1000);
        },
    );
    pictures(
        "context_menu",
        (320.0, 200.0),
        |_| {
            let view = column().child(
                context_menu(column().size(200.0).child(text("notes.txt")))
                    .item(menu_item("Rename").shortcut("F2"))
                    .item(menu_item("Delete").danger()),
            );
            ((), view)
        },
        |app, ()| {
            app.right_click("notes.txt");
            app.hover("Rename");
        },
    );
}

#[test]
fn date_fields() {
    pictures(
        "date_field",
        (360.0, 420.0),
        |cx| {
            let day = cx.signal(Date::new(2026, 12, 24));
            let empty = cx.signal(None);
            let today = Date::new(2026, 12, 31).expect("a date");
            let view = page(vec![
                date_field(empty).today(today).width(180.0).into_element(),
                date_field(day).today(today).width(180.0).into_element(),
            ]);
            ((), view)
        },
        |app, ()| {
            app.click_at(184.0, 70.0);
            app.advance(500);
        },
    );
}

#[test]
fn buttons() {
    pictures(
        "buttons",
        (520.0, 240.0),
        |cx| {
            let busy = cx.signal(true);
            let line = |disabled: bool| {
                row()
                    .gap(8.0)
                    .child(button("Primary").primary().disabled(disabled))
                    .child(button("Secondary").disabled(disabled))
                    .child(button("Ghost").ghost().disabled(disabled))
                    .child(button("Danger").danger().disabled(disabled))
                    .child(icon_button(icons::TRASH, "Delete").disabled(disabled))
                    .into_element()
            };
            let view = page(vec![
                line(false),
                line(true),
                row()
                    .gap(8.0)
                    .child(button("Saving").primary().loading(busy))
                    .child(button("Small").small().icon(icons::PLUS))
                    .child(button("Large").large())
                    .into_element(),
            ]);
            ((), view)
        },
        |app, ()| {
            app.key("Tab");
            app.move_to(150.0, 36.0);
        },
    );
}
