//! Menus with the app's own rows and panel keep their behaviour.

mod common;

use common::{Settled, looks, mount_with, settle, sheet, value};
use mara_reactive::{Scope, Signal};
use mara_testing::{Role, TestApp, role, role_name};
use mara_ui::{Align, BorderColors, Color, Element, IntoElement, Styled, column, row, text};
use mara_widgets::{MenuRow, button, context_menu, icons, menu, menu_bar, menu_item, menu_items};
use std::cell::RefCell;

thread_local! {
    static ROWS: RefCell<Vec<MenuRow>> = const { RefCell::new(Vec::new()) };
}

const MOSS: u32 = 0x3b5d38;

fn line(item: MenuRow) -> Element {
    ROWS.with_borrow_mut(|r| r.push(item.clone()));
    let (lit, checked, ink) = (item.clone(), item.clone(), item.clone());
    row()
        .align(Align::Center)
        .height(30.0)
        .gap(8.0)
        .padding_x(14.0)
        .bg_rx(move || {
            if lit.highlighted() {
                Color::hex(MOSS)
            } else {
                Color::TRANSPARENT
            }
        })
        .color_rx(move || {
            if ink.disabled() {
                Color::hex(0x8a8a8a)
            } else if ink.danger() {
                Color::hex(0xffa8a8)
            } else {
                Color::WHITE
            }
        })
        .child(column().size(16.0).center().children(item.icon()))
        .child(text(item.label()).grow(1.0))
        .child(item.keys().map(|keys| text(keys).font_size(11.0)))
        .child(item.checked().map(|_| {
            column()
                .size(10.0)
                .rounded_full()
                .border_width(1.0)
                .border_color(BorderColors([Color::WHITE; 4]))
                .bg_rx(move || {
                    if checked.checked() == Some(true) {
                        Color::WHITE
                    } else {
                        Color::TRANSPARENT
                    }
                })
        }))
        .child(item.submenu().then(|| text("more").font_size(11.0)))
}

fn panel(rows: Element) -> Element {
    column()
        .width(220.0)
        .padding((8.0, 0.0))
        .bg(Color::hex(0x1c2b1a))
        .color(Color::WHITE)
        .border_width(2.0)
        .border_color(BorderColors([Color::hex(MOSS); 4]))
        .child(rows)
}

fn divider() -> Element {
    column()
        .margin((4.0, 14.0))
        .border_bottom(1.0, Color::hex(0x8a8a8a))
}

fn title(title: mara_types::SharedStr) -> Element {
    row()
        .padding((2.0, 14.0))
        .font_size(10.0)
        .child(text(title))
}

macro_rules! own {
    ($menu:expr) => {
        $menu
            .row_view(line)
            .popup_view(panel)
            .separator_view(divider)
            .heading_view(title)
            .popup_inset(10.0)
    };
}

#[derive(Clone, Copy)]
struct Signals {
    picked: Signal<Vec<&'static str>>,
    hidden: Signal<bool>,
}

fn items(s: Signals) -> mara_widgets::MenuItems {
    let pick = move |name: &'static str| move || s.picked.update(|p| p.push(name));
    menu_items()
        .heading("Project")
        .item(menu_item("New").shortcut("Ctrl+N").on_select(pick("new")))
        .item(
            menu_item("Open")
                .icon(icons::FOLDER)
                .on_select(pick("open")),
        )
        .item(menu_item("Print").disabled(true).on_select(pick("print")))
        .separator()
        .item(
            menu_item("Show hidden")
                .checked(s.hidden)
                .on_select(move || s.hidden.update(|h| *h = !*h)),
        )
        .item(
            menu_item("Share").submenu(
                menu_items()
                    .item(menu_item("Copy link").on_select(pick("link")))
                    .item(menu_item("Email").on_select(pick("email"))),
            ),
        )
        .item(menu_item("Delete").danger().on_select(pick("delete")))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Menu,
    Context,
    Bar,
}

fn screen(cx: Scope, kind: Kind, replaced: bool) -> (Signals, Element) {
    let s = Signals {
        picked: cx.signal(Vec::new()),
        hidden: cx.signal(false),
    };
    let pick = move |name: &'static str| move || s.picked.update(|p| p.push(name));
    // The same entries for each kind, through each kind's own builder.
    macro_rules! filled {
        ($menu:expr) => {
            $menu
                .heading("Project")
                .item(menu_item("New").shortcut("Ctrl+N").on_select(pick("new")))
                .item(
                    menu_item("Open")
                        .icon(icons::FOLDER)
                        .on_select(pick("open")),
                )
                .item(menu_item("Print").disabled(true).on_select(pick("print")))
                .separator()
                .item(
                    menu_item("Show hidden")
                        .checked(s.hidden)
                        .on_select(move || s.hidden.update(|h| *h = !*h)),
                )
                .item(
                    menu_item("Share").submenu(
                        menu_items()
                            .item(menu_item("Copy link").on_select(pick("link")))
                            .item(menu_item("Email").on_select(pick("email"))),
                    ),
                )
                .item(menu_item("Delete").danger().on_select(pick("delete")))
        };
    }
    let element = match kind {
        Kind::Menu => {
            let control = filled!(menu(button("File")));
            let control = if replaced { own!(control) } else { control };
            control.into_element()
        }
        Kind::Context => {
            let area = column().size(120.0).child(text("notes.txt"));
            let control = filled!(context_menu(area));
            let control = if replaced { own!(control) } else { control };
            control.into_element()
        }
        Kind::Bar => {
            let control = menu_bar().menu("File", items(s));
            let control = if replaced { own!(control) } else { control };
            control.into_element()
        }
    };
    (s, column().align(Align::Start).child(element))
}

fn open(m: &mut common::Mounted<Signals>, kind: Kind) {
    match kind {
        Kind::Menu => m.app.click(role_name(Role::Button, "File")),
        Kind::Context => m.app.right_click("notes.txt"),
        Kind::Bar => m.app.click("File"),
    }
    settle(&mut m.app);
}

fn pair(kind: Kind, replaced: bool) -> common::Mounted<Signals> {
    ROWS.with_borrow_mut(Vec::clear);
    mount_with(TestApp::builder().size(600.0, 400.0), move |cx| {
        screen(cx, kind, replaced)
    })
}

fn told(app: &TestApp) -> String {
    let mut out = Vec::new();
    for r in [Role::Menu, Role::MenuItem] {
        for id in app.find_all(role(r)) {
            let name = app.ui().aria_label(id).map(|s| s.to_string());
            out.push(format!(
                "{r:?} {name:?} {} {}",
                value(app, id),
                app.ui().is_disabled(id)
            ));
        }
    }
    out.join("; ")
}

#[test]
fn keys_pointer_and_accessibility_are_those_of_the_themed_menus() {
    for kind in [Kind::Menu, Kind::Context, Kind::Bar] {
        let mut runs = Vec::new();
        for replaced in [false, true] {
            let mut m = pair(kind, replaced);
            let mut run = Vec::new();
            let step = |app: &TestApp, s: &Signals| {
                format!(
                    "{} | {:?} {}",
                    told(app),
                    s.picked.get_untracked(),
                    s.hidden.get_untracked()
                )
            };
            open(&mut m, kind);
            run.push(step(&m.app, &m.state));
            for key in [
                "ArrowDown",
                "ArrowDown",
                "ArrowDown",
                "ArrowDown",
                "ArrowRight",
                "ArrowDown",
                "ArrowLeft",
                "ArrowUp",
                "Enter",
            ] {
                m.app.key(key);
                settle(&mut m.app);
                run.push(step(&m.app, &m.state));
            }
            open(&mut m, kind);
            m.app.hover("Share");
            settle(&mut m.app);
            run.push(step(&m.app, &m.state));
            m.app.click("Email");
            settle(&mut m.app);
            run.push(step(&m.app, &m.state));
            open(&mut m, kind);
            m.app.click("Print");
            run.push(step(&m.app, &m.state));
            m.app.key("Escape");
            settle(&mut m.app);
            run.push(step(&m.app, &m.state));
            runs.push(run);
        }
        for (i, (a, b)) in runs[0].iter().zip(&runs[1]).enumerate() {
            assert_eq!(a, b, "{kind:?} step {i}");
        }
        assert!(
            runs[0].last().is_some_and(|s| s.contains("email")),
            "{kind:?}"
        );
    }
}

#[test]
fn rows_read_their_state_and_a_submenu_lines_up() {
    let mut m = pair(Kind::Menu, true);
    open(&mut m, Kind::Menu);
    let rows = ROWS.with_borrow(Clone::clone);
    let named = |name: &str| {
        rows.iter()
            .find(|r| r.label().as_str() == name)
            .cloned()
            .expect("row")
    };
    let (new, print, hidden, share, delete) = (
        named("New"),
        named("Print"),
        named("Show hidden"),
        named("Share"),
        named("Delete"),
    );
    assert_eq!(new.keys().as_deref(), Some("Ctrl+N"));
    assert!(print.disabled() && !new.disabled());
    assert_eq!((hidden.checked(), new.checked()), (Some(false), None));
    assert!(share.submenu() && !new.submenu());
    assert!(delete.danger());
    assert!(named("Open").icon().is_some() && new.icon().is_none());
    m.app.hover("Share");
    settle(&mut m.app);
    assert!(share.highlighted() && !new.highlighted());
    let top = |name: &str| {
        let id = m.app.find(role_name(Role::MenuItem, name)).expect("item");
        m.app.ui().bounds(id).expect("laid out").y
    };
    assert_eq!(top("Copy link"), top("Share"), "level with its opener");
    m.state.hidden.set(true);
    assert_eq!(hidden.checked(), Some(true));
    m.app.assert_idle_after_settling();
}

#[test]
fn menus_of_the_apps_own_parts() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(520.0, 300.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            |cx| screen(cx, Kind::Menu, true),
        );
        m.theme.set(theme);
        m.app.render();
        open(&mut m, Kind::Menu);
        m.app.hover("Share");
        settle(&mut m.app);
        sheet(&mut m.app, &format!("menu_own_{name}"));
        m.app.snapshot(&format!("menu_own_{name}"));
    }
}
