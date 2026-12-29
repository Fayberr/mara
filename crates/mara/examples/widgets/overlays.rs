//! The second page: menus, selects, popovers, tooltips, dialogs, toasts and
//! the list pieces an app is built from.

use mara::prelude::*;
use mara_testing::{TestApp, test_id};
use std::cell::Cell;
use std::error::Error;
use std::rc::Rc;

/// What can be opened from outside, so that a snapshot can show it open.
#[derive(Clone, Copy)]
pub struct Shown {
    menu: Signal<bool>,
    select: Signal<bool>,
    popover: Signal<bool>,
    confirm: Signal<bool>,
    dialog: Signal<bool>,
    toasts: Toasts,
}

impl Shown {
    pub fn new(cx: Scope) -> Shown {
        Shown {
            menu: cx.signal(false),
            select: cx.signal(false),
            popover: cx.signal(false),
            confirm: cx.signal(false),
            dialog: cx.signal(false),
            toasts: Toasts::new(cx),
        }
    }

    fn save_toast(self) {
        self.toasts.show(
            toast("Project saved")
                .description("All changes are on disk.")
                .success(),
        );
    }

    fn archive_toast(self) {
        self.toasts
            .show(toast("3 files archived").action("Undo", || {}));
    }
}

fn heading(title: &'static str) -> Element {
    text(title).font_weight(weight::SEMIBOLD)
}

fn muted(content: &'static str) -> Element {
    let theme = use_theme();
    text(content)
        .font_size_rx(move || theme.with(|t| t.text.small))
        .color_rx(move || theme.with(|t| t.colors.text_muted))
}

fn sidebar(cx: Scope) -> Element {
    let theme = use_theme();
    let at = cx.signal(1);
    let entry = move |i: usize, icon, title| {
        sidebar_item(icon, title)
            .selected(move || at.get() == i)
            .on_click(move || at.set(i))
    };
    let member = |name: &'static str, detail: &'static str| {
        list_item(name).detail(detail).leading(avatar(name))
    };
    column()
        .width(256.0)
        .padding(10.0)
        .gap(2.0)
        .border_right_rx(move || theme.with(|t| (1.0, t.colors.border)))
        .bg_rx(move || theme.with(|t| t.colors.surface))
        .child(entry(0, icons::INBOX, "Inbox").trailing(badge("4")))
        .child(entry(1, icons::FOLDER, "Projects"))
        .child(entry(2, icons::SEARCH, "Search").trailing(kbd("Ctrl K")))
        .child(entry(3, icons::TRASH, "Archive"))
        .child(divider().margin_y(8.0))
        .child(member("Ada Lovelace", "Owner"))
        .child(member("Grace Hopper", "Can edit"))
        .child(member("Linus", "Can view").trailing(badge("Invited")))
        .child(spacer())
        .child(
            row()
                .padding(8.0)
                .gap(8.0)
                .justify(Justify::SpaceBetween)
                .align(Align::Center)
                .child(muted("Command menu"))
                .child(kbd("Ctrl+Shift+P")),
        )
}

fn menus(cx: Scope, shown: Shown) -> impl IntoElement {
    let theme = use_theme();
    let team = cx.signal(0);
    let hidden = cx.signal(true);
    let in_team = move |i: usize, name| {
        menu_item(name)
            .checked(move || team.get() == i)
            .on_select(move || team.set(i))
    };
    card()
        .height(370.0)
        .grow(1.0)
        .child(heading("Menus"))
        .child(
            row()
                .gap(16.0)
                .align(Align::Start)
                .child(
                    menu(button("Project").icon(icons::FOLDER))
                        .open(shown.menu)
                        .item(menu_item("Rename").icon(icons::PENCIL).shortcut("F2"))
                        .item(menu_item("Duplicate").icon(icons::COPY).shortcut("Ctrl+D"))
                        .item(
                            menu_item("Move to").icon(icons::ARROW_RIGHT).submenu(
                                menu_items()
                                    .heading("Teams")
                                    .item(in_team(0, "Design"))
                                    .item(in_team(1, "Engineering"))
                                    .item(in_team(2, "Marketing"))
                                    .separator()
                                    .item(menu_item("New team…").icon(icons::PLUS)),
                            ),
                        )
                        .separator()
                        .item(
                            menu_item("Show hidden files")
                                .checked(hidden)
                                .on_select(move || hidden.update(|h| *h = !*h)),
                        )
                        .item(menu_item("Sync now").disabled(true))
                        .separator()
                        .item(
                            menu_item("Delete")
                                .icon(icons::TRASH)
                                .danger()
                                .shortcut("Del"),
                        ),
                )
                .child(spacer())
                .child(
                    context_menu(
                        column()
                            .width(150.0)
                            .height(84.0)
                            .align(Align::Center)
                            .justify(Justify::Center)
                            .gap(4.0)
                            .radius(8.0)
                            .border_width(1.0)
                            .border_color_rx(move || theme.with(|t| t.colors.border_strong))
                            .focusable(true)
                            .child("notes.txt")
                            .child(muted("Right click")),
                    )
                    .item(menu_item("Open"))
                    .item(menu_item("Copy path").icon(icons::COPY))
                    .separator()
                    .item(menu_item("Move to trash").danger().icon(icons::TRASH)),
                ),
        )
}

fn choosing(cx: Scope, shown: Shown) -> impl IntoElement {
    let zone = cx.signal(2);
    let city = cx.signal(String::new());
    let cities = [
        "Amsterdam",
        "Athens",
        "Berlin",
        "Brussels",
        "Budapest",
        "Copenhagen",
        "Dublin",
        "Helsinki",
        "Lisbon",
        "Ljubljana",
        "London",
        "Madrid",
        "Oslo",
        "Paris",
        "Prague",
        "Reykjavik",
        "Rome",
        "Stockholm",
        "Vienna",
        "Warsaw",
        "Zurich",
    ];
    card()
        .width(330.0)
        .height(370.0)
        .child(heading("Choosing"))
        .child(label("City"))
        .child(combobox(city, cities).placeholder("Type to filter"))
        .child(label("Time zone"))
        .child(select(zone, cities).open(shown.select))
}

fn floating(shown: Shown) -> impl IntoElement {
    let open = shown.popover;
    card()
        .width(300.0)
        .grow(1.0)
        .child(heading("Popover and tooltip"))
        .child(
            row()
                .gap(8.0)
                .child(
                    row()
                        .child(button("Share").on_click(move || open.update(|o| *o = !*o)))
                        .child(popover(open, |cx| {
                            let public = cx.signal(true);
                            column()
                                .width(230.0)
                                .gap(8.0)
                                .child(heading("Share this project"))
                                .child(muted("Anyone with the link can read it."))
                                .child(switch(public).label("Public link"))
                                .child(button("Copy link").primary().icon(icons::COPY))
                        })),
                )
                .child(spacer())
                .child(
                    icon_button(icons::PENCIL, "Rename")
                        .test_id("tip")
                        .tooltip(tooltip_with_keys("Rename", "F2")),
                )
                .child(icon_button(icons::TRASH, "Delete").tooltip(tooltip("Delete"))),
        )
}

fn empty(shown: Shown) -> impl IntoElement {
    card().width(300.0).grow(1.0).child(
        empty_state(icons::INBOX, "No invoices yet")
            .description("They appear here after the first billing period.")
            .action(button("Set up billing").on_click(move || shown.dialog.set(true))),
    )
}

fn asking(cx: Scope, shown: Shown) -> impl IntoElement {
    let name = cx.signal(String::from("Acme GmbH"));
    card()
        .width(300.0)
        .grow(1.0)
        .child(heading("Dialogs and toasts"))
        .child(
            row()
                .gap(8.0)
                .child(button("Dialog").on_click(move || shown.dialog.set(true)))
                .child(
                    button("Delete…")
                        .danger()
                        .on_click(move || shown.confirm.set(true)),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .child(button("Saved").on_click(move || shown.save_toast()))
                .child(button("Archive").on_click(move || shown.archive_toast())),
        )
        .child(
            dialog(shown.dialog, "Set up billing")
                .description("Invoices are sent to this company.")
                .body(move |_| {
                    column()
                        .gap(5.0)
                        .child(label("Company"))
                        .child(text_input(name).autofocus())
                })
                .actions(move |_| {
                    row()
                        .gap(8.0)
                        .child(button("Cancel").on_click(move || shown.dialog.set(false)))
                        .child(
                            button("Continue")
                                .primary()
                                .on_click(move || shown.dialog.set(false)),
                        )
                }),
        )
        .child(
            confirm(shown.confirm, "Delete “Atlas”?")
                .description(
                    "Its 214 files and their history are removed for everyone. \
                     This cannot be undone.",
                )
                .confirm_label("Delete project")
                .destructive(),
        )
}

pub fn page(cx: Scope, shown: Shown) -> Element {
    let theme = use_theme();
    row()
        .height(super::HEIGHT)
        .align(Align::Stretch)
        .bg_rx(move || theme.with(|t| t.colors.canvas))
        .child(sidebar(cx))
        .child(
            column()
                .grow(1.0)
                .padding(16.0)
                .gap(12.0)
                .child(
                    row()
                        .gap(12.0)
                        .child(menus(cx, shown))
                        .child(choosing(cx, shown)),
                )
                .child(
                    row()
                        .gap(12.0)
                        .grow(1.0)
                        .align(Align::Stretch)
                        .child(floating(shown))
                        .child(empty(shown))
                        .child(asking(cx, shown)),
                ),
        )
        .child(toaster(shown.toasts))
}

fn open_page(theme: Theme, scale: f32) -> Result<(TestApp, Shown), Box<dyn Error>> {
    let out = Rc::new(Cell::new(None));
    let report = out.clone();
    let app = TestApp::builder()
        .size(super::WIDTH, super::HEIGHT)
        .scale(scale)
        .verify_damage(false)
        .build(move |cx| {
            let shown = Shown::new(cx);
            report.set(Some(shown));
            let theme = cx.signal(theme);
            themed(theme, move |cx| page(cx, shown))
        });
    let shown = out.get().ok_or("the page was not built")?;
    Ok((app, shown))
}

/// Writes the page with its overlays open, and a confirmation over it.
pub fn snapshot(base: &str, suffix: &str, theme: Theme, scale: f32) -> Result<(), Box<dyn Error>> {
    let (mut app, shown) = open_page(theme.clone(), scale)?;
    shown.save_toast();
    shown.archive_toast();
    shown.select.set(true);
    app.advance(100);
    shown.popover.set(true);
    app.advance(100);
    // Last, so that the keys go to it.
    shown.menu.set(true);
    app.advance(100);
    for key in ["Down", "Down", "Down", "Right"] {
        app.key(key);
    }
    let tip = app.find(test_id("tip")).ok_or("no tooltip button")?;
    let at = app.ui().bounds(tip).ok_or("no bounds")?.center();
    app.move_to(at.x, at.y);
    app.advance(900);
    app.advance(600);
    super::save(&app, &format!("{base}-overlays-{suffix}.png"))?;

    let (mut app, shown) = open_page(theme, scale)?;
    shown.confirm.set(true);
    app.advance(100);
    app.advance(600);
    super::save(&app, &format!("{base}-dialog-{suffix}.png"))
}
