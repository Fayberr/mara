//! Menus, selects and tooltips of a small window that reach past its edges, on
//! a fake screen larger than the window.

mod common;

use common::*;
use mara_reactive::{Scope, Signal};
use mara_scene::host::{
    AccessActionRequest, AccessNodeAction, AccessNodeRole, AccessTreeUpdate, WindowContent,
};
use mara_testing::{
    Color, HostRequest, Point, PopupKind, Rect, Role, TestApp, role, role_name, text_contains,
};
use mara_types::{DataDropEvent, DragData, DragRequest, WindowEvent};
use mara_ui::{
    Element, Interactive, Styled, VideoFrame, VideoPlane, VideoSource, column, row, video,
};
use mara_widgets::{Theme, button, menu, menu_item, menu_items, select, tooltip};

/// The screen around a window at its usual place, in window coordinates.
const SCREEN: Rect = Rect::new(-300.0, -200.0, 1280.0, 800.0);
const DESKTOP: Color = Color::rgb8(40, 110, 140);
const WINDOW: (f32, f32) = (260.0, 150.0);

#[derive(Clone, Copy)]
struct State {
    picked: Signal<Vec<&'static str>>,
}

fn view(cx: Scope) -> (State, Element) {
    let state = State {
        picked: cx.signal(Vec::new()),
    };
    let pick = move |name: &'static str| move || state.picked.update(|p| p.push(name));
    let file = menu(button("File"))
        .item(menu_item("New").shortcut("Ctrl N").on_select(pick("new")))
        .item(menu_item("Open").on_select(pick("open")))
        .item(menu_item("Save").on_select(pick("save")))
        .item(menu_item("Duplicate").on_select(pick("duplicate")))
        .item(
            menu_item("Share").submenu(
                menu_items()
                    .item(menu_item("Copy link").on_select(pick("link")))
                    .item(menu_item("Email").on_select(pick("email"))),
            ),
        )
        .separator()
        .item(menu_item("Delete").danger().on_select(pick("delete")));
    let view = column().child(row().child(file));
    (state, view)
}

fn app_with(screens: &[Rect], scale: f32) -> Mounted<State> {
    let mut builder = TestApp::builder().size(WINDOW.0, WINDOW.1).scale(scale);
    for &screen in screens {
        builder = builder.screen(screen);
    }
    mount_with(builder, view)
}

fn app() -> Mounted<State> {
    app_with(&[SCREEN], 1.0)
}

fn item(app: &TestApp, label: &str) -> Rect {
    let id = app
        .find(role_name(Role::MenuItem, label))
        .unwrap_or_else(|| panic!("no item {label}\n{}", app.tree()));
    app.ui().bounds(id).expect("laid out")
}

fn menus(app: &TestApp) -> usize {
    app.find_all(role(Role::Menu)).len()
}

/// Writes the screen as a PNG when `MARA_POPUP_SHOTS` names a directory.
fn shot(app: &TestApp, name: &str) {
    if let Ok(dir) = std::env::var("MARA_POPUP_SHOTS") {
        let (pixels, _) = app.screen_pixels(DESKTOP);
        pixels
            .save(&std::path::Path::new(&dir).join(format!("{name}.png")))
            .expect("shot");
    }
}

#[test]
fn a_menu_longer_than_its_window_gets_a_window_of_its_own() {
    let mut m = app();
    m.app.click("File");
    m.app.settle();
    shot(&m.app, "menu");
    let report = m.app.lint();
    assert!(report.is_clean(), "{:?}", report.findings());
    let popups = m.app.popups();
    assert_eq!(popups.len(), 1, "{}", m.app.tree());
    let popup = popups[0];
    assert_eq!(popup.kind, PopupKind::Menu);
    // Every item is there at full height, past the bottom of the window.
    let last = item(&m.app, "Delete");
    assert!(last.bottom() > WINDOW.1, "{last:?}");
    assert!((item(&m.app, "New").height - 28.0).abs() < 0.1);
    assert!(popup.area.bottom() as f32 > last.bottom());
    // The surface is transparent around the panel and opaque on it.
    let pixels = m.app.popup_pixels(popup.id);
    assert_eq!(pixels.rgba_at(0, 0)[3], 0);
    let x = (last.x + 4.0) as i32 - popup.area.x;
    let y = last.center().y as i32 - popup.area.y;
    assert_eq!(pixels.rgba_at(x as u32, y as u32), [255, 255, 255, 255]);
    // Below the panel its shadow fades over the desktop.
    let below = (last.bottom() + 12.0) as i32 - popup.area.y;
    let alpha = pixels.rgba_at(x as u32, below as u32)[3];
    assert!(alpha > 0 && alpha < 128, "shadow alpha {alpha}");
    // The input region is the panel, not its shadow.
    let input = popup.input;
    let panel = m.app.find(role(Role::Menu)).expect("menu");
    let panel = m.app.ui().bounds(panel).expect("laid out");
    assert!(
        (input.width as f32 - panel.width).abs() <= 1.0,
        "{input:?} {panel:?}"
    );
    assert!(
        (input.height as f32 - panel.height).abs() <= 1.0,
        "{input:?} {panel:?}"
    );
    // The window itself no longer draws it.
    let under = Point::new(last.x + 4.0, WINDOW.1 - 4.0);
    let beside = pixel(&m.app, WINDOW.0 - 2.0, WINDOW.1 - 2.0);
    assert!(!differs(pixel(&m.app, under.x, under.y), beside));

    // Clicking past the window edge picks the item and closes the popup.
    m.app.click(role_name(Role::MenuItem, "Delete"));
    m.app.settle();
    assert_eq!(m.state.picked.get_untracked(), ["delete"]);
    assert_eq!(menus(&m.app), 0);
    assert!(m.app.popups().is_empty());
    m.app.assert_idle();
}

#[test]
fn a_zoomed_popup_passes_lint_and_accepts_a_click_outside_the_window() {
    let mut m = mount_with(
        TestApp::builder()
            .size(WINDOW.0, WINDOW.1)
            .scale(1.25)
            .screen(SCREEN),
        |cx| {
            mara_ui::set_zoom(1.25);
            view(cx)
        },
    );
    m.app.click("File");
    m.app.settle();
    assert_eq!(m.app.popups().len(), 1);
    assert!(item(&m.app, "Delete").center().y * m.app.ui().zoom() > WINDOW.1);
    assert!(m.app.lint().is_clean(), "{}", m.app.lint());

    m.app.click(role_name(Role::MenuItem, "Delete"));
    m.app.settle();
    assert_eq!(m.state.picked.get_untracked(), ["delete"]);
    assert!(m.app.popups().is_empty());
    m.app.assert_idle();
}

#[test]
fn without_a_screen_or_when_told_to_it_stays_inside() {
    let mut m = app_with(&[], 1.0);
    m.app.click("File");
    m.app.settle();
    assert!(m.app.popups().is_empty());
    assert!(item(&m.app, "New").y >= 0.0);
    // Drawn by the window, over its background.
    let new = item(&m.app, "New");
    assert_eq!(pixel(&m.app, new.x + 2.0, new.center().y), [255, 255, 255]);

    let mut m = mount_with(
        TestApp::builder().size(WINDOW.0, WINDOW.1).screen(SCREEN),
        |cx| {
            let open = cx.signal(false);
            let view = column()
                .child(button("Open").on_click(move || open.set(true)))
                .child(mara_ui::overlay(
                    open,
                    mara_ui::Overlay::popover().inside_window(),
                    |_| column().width(100.0).height(400.0),
                ));
            ((), view)
        },
    );
    m.app.click("Open");
    m.app.settle();
    assert!(m.app.popups().is_empty());
}

#[test]
fn a_menu_that_fits_costs_no_window() {
    let mut m = mount_with(TestApp::builder().size(600.0, 440.0).screen(SCREEN), view);
    m.app.click("File");
    m.app.settle();
    assert_eq!(menus(&m.app), 1);
    assert!(m.app.popups().is_empty());
}

#[test]
fn keys_work_in_a_popup_and_escape_closes_it() {
    let mut m = app();
    m.app.click("File");
    m.app.settle();
    for _ in 0..5 {
        m.app.key("ArrowDown");
    }
    m.app.key("ArrowRight");
    m.app.settle();
    assert_eq!(menus(&m.app), 2);
    assert_eq!(m.app.popups().len(), 2, "the submenu too");
    shot(&m.app, "submenu");
    let report = m.app.lint();
    assert!(report.is_clean(), "{:?}", report.findings());
    m.theme.set(Theme::dark());
    m.app.settle();
    shot(&m.app, "submenu-dark");
    let report = m.app.lint();
    assert!(report.is_clean(), "{:?}", report.findings());
    m.theme.set(Theme::light());
    m.app.settle();
    let share = item(&m.app, "Share");
    let email = item(&m.app, "Email");
    assert!(email.x > share.right(), "beside its parent: {email:?}");
    assert!(email.right() > WINDOW.0, "past the edge: {email:?}");
    m.app.key("Escape");
    m.app.settle();
    assert_eq!(m.app.popups().len(), 1);
    m.app.key("Escape");
    m.app.settle();
    assert!(m.app.popups().is_empty());
}

#[test]
fn the_pointer_opens_a_submenu_across_two_popups() {
    let mut m = app();
    m.app.click("File");
    m.app.settle();
    m.app.hover(role_name(Role::MenuItem, "Share"));
    m.app.settle();
    assert_eq!(m.app.popups().len(), 2);
    m.app.hover(role_name(Role::MenuItem, "Email"));
    m.app.settle();
    m.app.click(role_name(Role::MenuItem, "Email"));
    m.app.settle();
    assert_eq!(m.state.picked.get_untracked(), ["email"]);
    assert!(m.app.popups().is_empty());
}

#[test]
fn a_press_in_the_window_closes_the_popup() {
    let mut m = app();
    m.app.click("File");
    m.app.settle();
    m.app.click_at(WINDOW.0 - 4.0, WINDOW.1 - 4.0);
    m.app.settle();
    assert_eq!(menus(&m.app), 0);
    assert!(m.app.popups().is_empty());
}

#[test]
fn losing_focus_or_moving_the_window_closes_popups_at_once() {
    for moved in [false, true] {
        let mut m = app();
        m.app.click("File");
        m.app.settle();
        assert_eq!(m.app.popups().len(), 1);
        if moved {
            m.app.move_window();
        } else {
            m.app.focus_window(false);
        }
        // No exit animation: gone in this very frame.
        assert!(m.app.popups().is_empty(), "moved {moved}");
        m.app.settle();
        assert_eq!(menus(&m.app), 0, "moved {moved}");
    }
}

#[test]
fn a_popup_stays_on_the_screen_that_holds_its_anchor() {
    // The window hangs over the bottom of the first screen onto a second one.
    let upper = Rect::new(-300.0, -500.0, 1280.0, 560.0);
    let lower = Rect::new(-300.0, 60.0, 1280.0, 800.0);
    let mut m = app_with(&[upper, lower], 1.0);
    m.app.click("File");
    m.app.settle();
    // The button is on the upper screen, which has no room below: it opens up.
    let new = item(&m.app, "New");
    let last = item(&m.app, "Delete");
    assert!(last.bottom() <= upper.bottom(), "{last:?}");
    assert!(new.y < 0.0, "{new:?}");
}

#[test]
fn a_scaled_window_gets_popups_at_its_scale() {
    let mut m = app_with(&[SCREEN], 1.25);
    m.app.click("File");
    m.app.settle();
    let popup = m.app.popups()[0];
    let panel = m.app.find(role(Role::Menu)).expect("menu");
    let panel = m.app.ui().bounds(panel).expect("laid out");
    assert!((popup.input.width as f32 - panel.width * 1.25).abs() <= 1.0);
    assert!((popup.input.x + popup.area.x) as f32 - panel.x * 1.25 <= 1.0);
    shot(&m.app, "menu-125");
    let report = m.app.lint();
    assert!(report.is_clean(), "{:?}", report.findings());
}

#[test]
fn a_select_and_a_tooltip_leave_the_window_too() {
    let mut m = mount_with(
        TestApp::builder().size(WINDOW.0, 110.0).screen(SCREEN),
        |cx| {
            let choice = cx.signal(0_usize);
            let fruit = ["Apple", "Banana", "Cherry", "Date", "Elderberry", "Fig"];
            let view = column().child(row().child(select(choice, fruit)));
            ((), view)
        },
    );
    m.app.click(role(Role::ComboBox));
    m.app.settle();
    assert_eq!(m.app.popups().len(), 1, "{}", m.app.tree());
    shot(&m.app, "select");
    let report = m.app.lint();
    assert!(report.is_clean(), "{:?}", report.findings());

    let mut m = mount_with(TestApp::builder().size(120.0, 90.0).screen(SCREEN), |_| {
        let view = column().child(
            row().child(button("Hi").tooltip(tooltip("Says hello to everyone in the room"))),
        );
        ((), view)
    });
    m.app.hover("Hi");
    m.app.advance(1200);
    let popups = m.app.popups();
    assert_eq!(popups.len(), 1, "{}", m.app.tree());
    assert_eq!(popups[0].kind, PopupKind::Tooltip);
    assert!(popups[0].input.is_empty(), "clicks pass through");
    // One line of text, not folded up to the window's width.
    assert!(popups[0].area.width > 200, "{:?}", popups[0].area);
    shot(&m.app, "tooltip");
    let report = m.app.lint();
    assert!(report.is_clean(), "{:?}", report.findings());
    // The pointer leaving closes it.
    m.app.move_to(110.0, 80.0);
    m.app.settle();
    assert!(m.app.popups().is_empty());
}

/// How far the light glyphs keep from the left and right edge of a dark box.
fn dark_margins(pixels: &mara_testing::Pixels) -> (u32, u32) {
    let dark = |x, y| {
        let [r, g, b, a] = pixels.rgba_at(x, y);
        a == 255 && r < 90 && g < 90 && b < 90
    };
    let light = |x, y| pixels.rgba_at(x, y)[..3].iter().all(|&c| c > 180);
    let row_of_box = |y| (0..pixels.width).filter(|&x| dark(x, y)).count() > 40;
    let rows: Vec<u32> = (0..pixels.height).filter(|&y| row_of_box(y)).collect();
    let (mut left, mut right, mut first, mut last) = (u32::MAX, 0, u32::MAX, 0);
    for &y in &rows {
        let inked: Vec<u32> = (0..pixels.width).filter(|&x| dark(x, y)).collect();
        let (Some(&start), Some(&end)) = (inked.first(), inked.last()) else {
            continue;
        };
        (left, right) = (left.min(start), right.max(end));
        for x in start..=end {
            if light(x, y) {
                (first, last) = (first.min(x), last.max(x));
            }
        }
    }
    (first - left, right - last)
}

#[test]
fn a_long_tooltip_wraps_into_even_lines() {
    let mut m = mount_with(TestApp::builder().size(260.0, 90.0).screen(SCREEN), |_| {
        let view = column().child(row().child(
            button("Hi").tooltip(tooltip("Says a great deal about this very small window")),
        ));
        ((), view)
    });
    m.app.hover("Hi");
    m.app.advance(1200);
    assert_eq!(m.app.popups().len(), 1, "{}", m.app.tree());
    // The box fits its two even lines: as much room right of them as left.
    let popup = m.app.popups()[0];
    let (empty_left, empty_right) = dark_margins(m.app.popup_pixels(popup.id));
    assert!(
        empty_left.abs_diff(empty_right) <= 4,
        "{empty_left} {empty_right}"
    );
    // Neither a single word left over nor anything flagged as outside.
    let report = m.app.lint();
    assert!(report.is_clean(), "{:?}", report.findings());
}

#[test]
fn an_open_popup_takes_the_new_scale() {
    let mut fresh = app_with(&[SCREEN], 1.0);
    fresh.app.click("File");
    fresh.app.settle();
    let wanted = fresh.app.popups()[0].area;

    let mut m = app_with(&[SCREEN], 2.0);
    m.app.click("File");
    m.app.settle();
    assert!(m.app.popups()[0].area.width > wanted.width * 3 / 2);
    m.app.set_scale(1.0);
    m.app.settle();
    // Not the old, larger surface around a smaller menu. A fresh one also
    // covered the few pixels its entrance moved through.
    let area = m.app.popups()[0].area;
    assert_eq!((area.x, area.width), (wanted.x, wanted.width));
    assert!(
        (wanted.height - 4..=wanted.height).contains(&area.height),
        "{area:?} {wanted:?}"
    );
}

/// What a screen reader asks for, the way the platform hands it on.
fn request(ui: &mut mara_ui::Ui, request: AccessActionRequest) -> bool {
    WindowContent::perform_access_action(ui, request)
}

#[test]
fn an_open_popup_is_in_the_accessibility_tree() {
    let mut m = app();
    m.app.click("File");
    m.app.settle();
    assert_eq!(m.app.popups().len(), 1);
    let ui = m.app.ui_mut();
    ui.set_access_active(true);
    let tree = ui.take_access_update(true).expect("a tree");
    let named = |name: &str| {
        tree.nodes
            .iter()
            .find(|n| n.role == AccessNodeRole::MenuItem && n.name.starts_with(name))
            .unwrap_or_else(|| panic!("no {name} in {:?}", tree.nodes))
    };
    // Past the edge of the window, yet shown and usable.
    let delete = named("Delete");
    assert!(delete.bounds.bottom() > WINDOW.1, "{:?}", delete.bounds);
    assert!(!delete.state.hidden);
    assert!(delete.actions.contains(&AccessNodeAction::Click));
    let id = delete.id;
    // A menu keeps the focus on itself and highlights items.
    let menu = tree
        .nodes
        .iter()
        .find(|n| n.role == AccessNodeRole::Menu)
        .expect("menu");
    assert_eq!(tree.focus, menu.id);

    assert!(request(m.app.ui_mut(), AccessActionRequest::Click(id)));
    m.app.settle();
    assert_eq!(m.state.picked.get_untracked(), ["delete"]);
    assert!(m.app.popups().is_empty());
    // And gone from the tree with its window.
    let after = m.app.ui_mut().take_access_update(true).expect("a tree");
    assert!(
        after
            .nodes
            .iter()
            .all(|n| n.role != AccessNodeRole::MenuItem)
    );
}

#[test]
fn a_control_in_a_popup_takes_focus_from_a_screen_reader() {
    let mut m = mount_with(
        TestApp::builder().size(WINDOW.0, WINDOW.1).screen(SCREEN),
        |cx| {
            let open = cx.signal(false);
            let pressed = cx.signal(0);
            let view = column()
                .child(button("Open").on_click(move || open.set(true)))
                .child(mara_ui::overlay(
                    open,
                    mara_ui::Overlay::popover(),
                    move |_| {
                        column()
                            .child(button("First"))
                            .child(column().height(240.0))
                            .child(button("Last").on_click(move || pressed.update(|n| *n += 1)))
                    },
                ));
            (pressed, view)
        },
    );
    m.app.click("Open");
    m.app.settle();
    assert_eq!(m.app.popups().len(), 1, "{}", m.app.tree());
    let ui = m.app.ui_mut();
    ui.set_access_active(true);
    let tree = ui.take_access_update(true).expect("a tree");
    let last = tree
        .nodes
        .iter()
        .find(|n| n.role == AccessNodeRole::Button && n.name.as_str() == "Last")
        .expect("Last");
    assert!(last.bounds.y > WINDOW.1, "{:?}", last.bounds);
    let id = last.id;
    assert!(request(ui, AccessActionRequest::Focus(id)));
    m.app.settle();
    let focused = m.app.ui_mut().take_access_update(true).expect("a tree");
    assert_eq!(focused.focus, id);
    assert_eq!(m.app.popups().len(), 1, "focusing keeps the popup open");
    assert!(request(m.app.ui_mut(), AccessActionRequest::Click(id)));
    m.app.settle();
    assert_eq!(m.state.get_untracked(), 1);
}

#[test]
fn a_drag_starts_and_ends_on_controls_in_a_popup() {
    let mut m = mount_with(
        TestApp::builder().size(WINDOW.0, WINDOW.1).screen(SCREEN),
        |cx| {
            let open = cx.signal(false);
            let dropped = cx.signal(Vec::new());
            let view = column()
                .child(button("Open").on_click(move || open.set(true)))
                .child(mara_ui::overlay(
                    open,
                    mara_ui::Overlay::popover(),
                    move |_| {
                        column()
                            .width(160.0)
                            .child(column().height(200.0))
                            .child(
                                button("Source")
                                    .on_pointer_down(|e| e.start_drag(DragRequest::text("cargo"))),
                            )
                            .child(button("Target").on_data_drop(move |e| {
                                if let Some(DragData::Text(text)) = e.drag_data() {
                                    dropped.update(|d| d.push(text.to_string()));
                                }
                            }))
                    },
                ));
            (dropped, view)
        },
    );
    m.app.click("Open");
    m.app.settle();
    let at = |app: &TestApp, label: &str| {
        let id = app.find(role_name(Role::Button, label)).expect("button");
        app.ui().bounds(id).expect("laid out").center()
    };
    let (source, target) = (at(&m.app, "Source"), at(&m.app, "Target"));
    assert!(source.y > WINDOW.1, "{source:?}");
    m.app.clear_requests();
    m.app.click(role_name(Role::Button, "Source"));
    let drags = m.app.requests().iter();
    let drags = drags.filter(|r| matches!(r, HostRequest::StartDrag(_)));
    assert_eq!(drags.count(), 1);
    // What the platform sends for a release over the popup: coordinates of
    // the window, past its edge.
    let data = DragData::Text("cargo".into());
    m.app
        .ui_mut()
        .handle(WindowEvent::DataDrop(DataDropEvent::Drop {
            position: target,
            data,
        }));
    m.app.settle();
    assert_eq!(m.state.get_untracked(), ["cargo"]);
    assert_eq!(m.app.popups().len(), 1);
}

#[test]
fn without_translucency_the_panel_is_painted_with_square_corners() {
    for scale in [1.0, 1.25, 2.0] {
        let mut m = app_with(&[SCREEN], scale);
        m.app.click("File");
        m.app.settle();
        let corner = |app: &TestApp| {
            let popup = app.popups()[0];
            let pixels = app.popup_pixels(popup.id);
            let c = popup.content;
            [
                (c.x, c.y),
                (c.right() - 1, c.y),
                (c.x, c.bottom() - 1),
                (c.right() - 1, c.bottom() - 1),
            ]
            .map(|(x, y)| pixels.rgba_at(x as u32, y as u32))
        };
        // Rounded: the corner pixel is the shadow at most.
        for pixel in corner(&m.app) {
            assert!(pixel[3] < 128, "{scale} {pixel:?}");
        }
        let popups = m.app.ui_mut().popup_content().expect("popups");
        popups.set_popup_translucency(false);
        m.app.settle();
        // The panel's border runs into the corners.
        let square = corner(&m.app);
        for pixel in square {
            assert_eq!(pixel[3], 255, "{scale} {pixel:?}");
            assert_eq!(pixel, square[0], "{scale} {square:?}");
        }
        // Items keep their own round highlight and the menu still works.
        m.app.hover(role_name(Role::MenuItem, "Open"));
        m.app.click(role_name(Role::MenuItem, "Open"));
        m.app.settle();
        assert_eq!(m.state.picked.get_untracked(), ["open"]);
    }
}

#[test]
fn work_areas_are_asked_for_only_when_an_overlay_needs_them() {
    fn needs(app: &mut TestApp) -> bool {
        let now = app.now();
        let popups = app.ui_mut().popup_content().expect("popups");
        popups.needs_popup_areas(now)
    }
    // A menu that fits its window never asks.
    let mut m = mount_with(TestApp::builder().size(600.0, 440.0), view);
    assert!(!needs(&mut m.app));
    m.app.click("File");
    m.app.settle();
    assert_eq!(menus(&m.app), 1);
    assert!(!needs(&mut m.app));

    // One that does not fit asks, and leaves once told.
    let mut m = mount_with(TestApp::builder().size(WINDOW.0, WINDOW.1), view);
    assert!(!needs(&mut m.app));
    m.app.click("File");
    assert!(needs(&mut m.app));
    m.app.set_screens(&[SCREEN]);
    m.app.settle();
    assert!(!needs(&mut m.app));
    assert_eq!(m.app.popups().len(), 1);

    // A tooltip in a narrow window asks even though it can be folded to fit:
    // as a popup it is as wide as it likes.
    let mut m = mount_with(TestApp::builder().size(200.0, 300.0), |_| {
        let view = column().padding(20.0).child(
            row().child(button("Hi").tooltip(tooltip("Says a lot about this small window"))),
        );
        ((), view)
    });
    m.app.hover("Hi");
    m.app.advance(1200);
    let height = |app: &TestApp| {
        let id = app.find(text_contains("Says a lot")).expect("tooltip");
        app.ui().bounds(id).expect("laid out").height
    };
    let folded = height(&m.app);
    assert!(needs(&mut m.app));
    m.app.set_screens(&[SCREEN]);
    m.app.settle();
    // Unfolded onto one line, which takes a popup.
    assert!(height(&m.app) < folded * 0.75, "{folded}");
    assert_eq!(m.app.popups().len(), 1, "{}", m.app.tree());
}

#[test]
fn split_trees_give_every_popup_its_own() {
    let mut m = app();
    let popups = m.app.ui_mut().popup_content().expect("popups");
    popups.split_access();
    m.app.ui_mut().set_access_active(true);
    let window = m.app.ui_mut().take_access_update(true).expect("a tree");
    let named = |tree: &AccessTreeUpdate, role: AccessNodeRole| {
        let of_role = tree.nodes.iter().filter(|n| n.role == role);
        of_role.map(|n| n.name.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(named(&window, AccessNodeRole::Button), ["File"]);

    m.app.click("File");
    m.app.settle();
    m.app.hover(role_name(Role::MenuItem, "Share"));
    m.app.settle();
    let open: Vec<u64> = m.app.popups().iter().map(|p| p.id).collect();
    assert_eq!(open.len(), 2);
    let ui = m.app.ui_mut();
    let window = ui.take_access_update(true).expect("a tree");
    let take = |ui: &mut mara_ui::Ui, id| {
        let popups = ui.popup_content().expect("popups");
        popups.take_popup_access_update(id, true).expect("its tree")
    };
    let (menu, sub) = (take(ui, open[0]), take(ui, open[1]));
    // Every node is in one tree only.
    let mut ids = std::collections::HashSet::new();
    for node in window.nodes.iter().chain(&menu.nodes).chain(&sub.nodes) {
        assert!(ids.insert(node.id), "{node:?} twice");
    }
    for tree in [&window, &menu, &sub] {
        let mine: std::collections::HashSet<_> = tree.nodes.iter().map(|n| n.id).collect();
        let children = tree.nodes.iter().flat_map(|n| &n.children);
        assert!(
            children.into_iter().all(|c| mine.contains(c)),
            "a child is elsewhere"
        );
    }
    assert!(named(&window, AccessNodeRole::MenuItem).is_empty());
    assert!(
        named(&menu, AccessNodeRole::MenuItem)
            .iter()
            .any(|n| n.starts_with("Delete"))
    );
    assert_eq!(
        named(&sub, AccessNodeRole::MenuItem),
        ["Copy link", "Email"]
    );
    let root = menu.nodes.iter().find(|n| n.id == menu.root).expect("root");
    assert_eq!((root.role, root.parent), (AccessNodeRole::Window, None));
    // The focus is in the submenu the pointer is over, or its parent: in one
    // popup, and the window says it is on itself.
    assert_eq!(window.focus, window.root);
    let focused = [&menu, &sub]
        .into_iter()
        .filter(|t| t.focus != t.root)
        .count();
    assert_eq!(focused, 1);

    // Nothing changed, nothing to send.
    let popups = ui.popup_content().expect("popups");
    assert!(popups.take_popup_access_update(open[0], false).is_none());

    let email = sub
        .nodes
        .iter()
        .find(|n| n.name.as_str() == "Email")
        .expect("Email");
    assert!(request(ui, AccessActionRequest::Click(email.id)));
    m.app.settle();
    assert_eq!(m.state.picked.get_untracked(), ["email"]);
    let ui = m.app.ui_mut();
    let popups = ui.popup_content().expect("popups");
    assert!(
        popups.take_popup_access_update(open[0], true).is_none(),
        "closed"
    );
    let window = ui.take_access_update(true).expect("a tree");
    assert!(named(&window, AccessNodeRole::MenuItem).is_empty());
}

#[test]
fn a_video_in_a_popup_plays_there_and_stops_with_it() {
    let source = VideoSource::new();
    let shown = source.clone();
    let mut m = mount_with(
        TestApp::builder().size(WINDOW.0, WINDOW.1).screen(SCREEN),
        move |cx| {
            let open = cx.signal(true);
            let shown = shown.clone();
            let view = column().child(mara_ui::overlay(
                open,
                mara_ui::Overlay::popover(),
                move |_| video(&shown).width(100.0).height(400.0).test_id("video"),
            ));
            (open, view)
        },
    );
    let solid = |color: [u8; 3]| {
        let [r, g, b] = color;
        VideoFrame::bgra(2, 2, VideoPlane::new([b, g, r, 255].repeat(4), 8)).expect("fits")
    };
    m.app.settle();
    for color in [[200, 0, 0], [0, 0, 200]] {
        assert!(source.push(solid(color)));
        m.app.settle();
        let popups = m.app.popups();
        assert_eq!(popups.len(), 1, "{}", m.app.tree());
        let at = m.app.find(mara_testing::test_id("video")).expect("mounted");
        let at = m.app.ui().bounds(at).expect("laid out").center();
        let pixels = m.app.popup_pixels(popups[0].id);
        let [r, g, b, _] = pixels.rgba_at(
            (at.x as i32 - popups[0].area.x) as u32,
            (at.y as i32 - popups[0].area.y) as u32,
        );
        assert_eq!([r, g, b], color);
    }
    assert!(source.is_visible());
    m.state.set(false);
    m.app.advance(1000);
    m.app.settle();
    assert!(m.app.popups().is_empty());
    assert!(!source.is_visible());
}

/// What shows of a popup, in the window's logical pixels.
fn shown(app: &TestApp, scale: f32) -> Rect {
    let popup = &app.popups()[0];
    Rect::new(
        (popup.area.x + popup.content.x) as f32 / scale,
        (popup.area.y + popup.content.y) as f32 / scale,
        popup.content.width as f32 / scale,
        popup.content.height as f32 / scale,
    )
}

#[test]
fn a_popup_stays_on_the_monitor_its_button_is_on() {
    // A window straddling two monitors, the border right of or left of its
    // File button, at the scales a second monitor may have.
    for scale in [1.0, 1.5, 2.0] {
        for border in [100.0, 8.0] {
            let left = Rect::new(border - 800.0, -100.0, 800.0, 700.0);
            // Shorter, as with a taller panel.
            let right = Rect::new(border, -100.0, 900.0, 600.0);
            let mut m = app_with(&[left, right], scale);
            m.app.click("File");
            m.app.settle();
            let button = {
                let id = m.app.find(role_name(Role::Button, "File")).expect("button");
                m.app.ui().bounds(id).expect("laid out")
            };
            let (own, other) = match button.center().x < border {
                true => (left, right),
                false => (right, left),
            };
            let menu = shown(&m.app, scale);
            let slack = 1.0;
            assert!(
                menu.x >= own.x - slack
                    && menu.right() <= own.right() + slack
                    && menu.y >= own.y - slack
                    && menu.bottom() <= own.bottom() + slack,
                "{menu:?} is not inside {own:?} (border {border}, scale {scale})"
            );
            assert!(menu.intersect(other).is_none_or(|i| i.width <= slack));
        }
    }
}

#[test]
fn a_zoomed_menu_judges_the_room_on_the_screen_in_window_pixels() {
    // Much room above the window, and 360 window pixels down from its top. At
    // 1.5 that is 240 of the view's pixels: too little below the button.
    let mut m = mount_with(
        TestApp::builder()
            .size(WINDOW.0, WINDOW.1)
            .screen(Rect::new(-300.0, -400.0, 1280.0, 760.0)),
        |cx| {
            cx.effect(|| mara_ui::set_zoom(1.5));
            view(cx)
        },
    );
    m.app.click("File");
    m.app.settle();
    assert_eq!(m.app.popups().len(), 1);
    let popup = m.app.popups()[0];
    let bottom = popup.area.y + popup.content.y + popup.content.height;
    let button = m.app.find(role_name(Role::Button, "File")).expect("File");
    let button = m.app.ui().bounds(button).expect("laid out");
    assert!(
        bottom as f32 <= button.y * 1.5,
        "not above the button at {button:?}: {popup:?}"
    );
    let target = item(&m.app, "Delete");
    m.app.click_at(target.center().x, target.center().y);
    m.app.settle();
    assert_eq!(m.state.picked.get_untracked(), ["delete"]);
}

#[test]
fn rtl_submenu_opens_and_closes_in_reading_order() {
    use mara_ui::Direction;

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(600.0, 440.0), move |cx| {
            let (state, view) = view(cx);
            let direction = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            (state, view.direction(direction))
        });
        m.app.click("File");
        for _ in 0..5 {
            m.app.key("Down");
        }
        let (open, close) = if rtl {
            ("Left", "Right")
        } else {
            ("Right", "Left")
        };
        m.app.key(open);
        m.app.settle();
        let parent = item(&m.app, "Share");
        let child = item(&m.app, "Email");
        assert!(if rtl {
            child.right() < parent.x
        } else {
            child.x > parent.right()
        });
        m.app.key(close);
        m.app.settle();
        assert_eq!(menus(&m.app), 1);
        m.app.hover(role_name(Role::MenuItem, "New"));
        m.app.hover(role_name(Role::MenuItem, "Share"));
        m.app.settle();
        assert_eq!(menus(&m.app), 2);
    }
}

#[test]
fn rtl_context_menu_uses_its_local_direction_in_a_left_to_right_window() {
    use mara_ui::{Direction, IntoElement, text};
    use mara_widgets::context_menu;

    let mut m = mount_with(TestApp::builder().size(600.0, 360.0), |_| {
        let local = context_menu(text("מסמכים").width(200.0))
            .item(menu_item("שיתוף").submenu(menu_items().item(menu_item("העתקת קישור"))))
            .into_element()
            .direction(Direction::RightToLeft);
        ((), column().padding_left(300.0).child(local))
    });
    let text = m.app.find("מסמכים").expect("context target");
    let x = m
        .app
        .ui()
        .bounds(text)
        .expect("context target bounds")
        .center()
        .x;
    m.app.right_click("מסמכים");
    m.app.settle();
    let share = item(&m.app, "שיתוף");
    assert!(share.right() <= x, "{share:?} versus {x}");
    m.app.hover(role_name(Role::MenuItem, "שיתוף"));
    m.app.settle();
    assert!(item(&m.app, "העתקת קישור").right() < share.x);
}

#[test]
fn rtl_menu_bar_keys_follow_the_titles_when_open_and_closed() {
    use mara_ui::{Direction, IntoElement};
    use mara_widgets::menu_bar;

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(600.0, 360.0), move |_| {
            let dir = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            let bar = menu_bar()
                .menu("קובץ", menu_items().item(menu_item("שמירה")))
                .menu("עריכה", menu_items().item(menu_item("העתקה")));
            ((), bar.direction(dir).into_element())
        });
        let (forward, back) = if rtl {
            ("Left", "Right")
        } else {
            ("Right", "Left")
        };
        m.app.key("Tab");
        m.app.key(forward);
        m.app.key("Down");
        assert!(m.app.find(role_name(Role::MenuItem, "העתקה")).is_some());
        m.app.key(back);
        assert!(m.app.find(role_name(Role::MenuItem, "שמירה")).is_some());
    }
}
