//! Tables: what is mounted, column widths and order, sorting, selection, keys,
//! scrolling and accessibility.

mod common;

use common::{Settled, mount_with};
use mara_reactive::Signal;
use mara_testing::{Damage, Role, TestApp, role, role_name};
use mara_types::{
    Modifiers, Point, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType,
    WindowEvent,
};
use mara_ui::{IntoElement, Justify, ListExt, ListSignal, Rect, Styled, text, text_rx};
use mara_widgets::{ColumnWidth, SelectMode, SortDirection, Table, table, table_column};
use std::collections::HashSet;

#[derive(Clone, PartialEq)]
struct File {
    id: u32,
    name: String,
    size: u32,
}

#[derive(Clone, Copy)]
struct State {
    files: ListSignal<File>,
    selected: Signal<HashSet<u32>>,
    sorted: Signal<Option<(usize, SortDirection)>>,
    asked: Signal<Vec<(usize, SortDirection)>>,
    opened: Signal<Vec<u32>>,
    order: Signal<Vec<usize>>,
    widths: Signal<Vec<ColumnWidth>>,
}

fn file(id: u32) -> File {
    File {
        id,
        name: format!("file {id}"),
        // Every seventh is larger, so that content has something to widen for.
        size: if id % 7 == 3 { 1_000_000 } else { id % 100 },
    }
}

fn state(cx: mara_reactive::Scope, count: u32) -> State {
    State {
        files: cx.list_signal((0..count).map(file).collect()),
        selected: cx.signal(HashSet::new()),
        sorted: cx.signal(None),
        asked: cx.signal(Vec::new()),
        opened: cx.signal(Vec::new()),
        order: cx.signal(vec![0, 1, 2]),
        widths: cx.signal(vec![
            ColumnWidth::Share(1.0),
            ColumnWidth::Px(90.0),
            ColumnWidth::Content,
        ]),
    }
}

/// Name takes what is left, Size is 90 wide and sortable, Kind fits its content.
fn files(s: State) -> Table<File, u32> {
    table(s.files, |f| f.id)
        .column(table_column("Name", |_, f: Signal<File>| {
            text_rx(move || f.with(|f| f.name.clone()))
        }))
        .column(
            table_column("Size", |_, f: Signal<File>| {
                text_rx(move || f.with(|f| f.size.to_string()))
            })
            .width(90.0)
            .justify(Justify::End)
            .sortable(true),
        )
        .column(table_column("Kind", |_, _: Signal<File>| text("plain text")).content())
        .selection(s.selected)
        .select_mode(SelectMode::Multiple)
        .sorting(s.sorted)
        .order(s.order)
        .widths(s.widths)
        .on_sort(move |column, direction| s.asked.update(|a| a.push((column, direction))))
        .on_activate(move |id| s.opened.update(|o| o.push(id)))
}

fn app_of(count: u32, width: f32) -> common::Mounted<State> {
    let mut m = mount_with(TestApp::builder().size(width, 340.0), move |cx| {
        let s = state(cx, count);
        (s, files(s).height(301.0).into_element())
    });
    m.app.render();
    m
}

fn app() -> common::Mounted<State> {
    app_of(100_000, 440.0)
}

fn bounds(app: &TestApp, query: impl Into<mara_testing::Query>) -> Rect {
    let id = app.find(query).expect("element");
    app.ui().bounds(id).expect("laid out")
}

fn header(app: &TestApp, name: &str) -> Rect {
    bounds(app, role_name(Role::ColumnHeader, name))
}

fn widths(app: &TestApp) -> [f32; 3] {
    ["Name", "Size", "Kind"].map(|name| header(app, name).width)
}

fn selection(s: State) -> Vec<u32> {
    let mut keys: Vec<u32> = s.selected.get().into_iter().collect();
    keys.sort_unstable();
    keys
}

/// The first of the cells showing `text`.
fn first(app: &TestApp, text: &str) -> Rect {
    let id = app.find_all(text)[0];
    app.ui().bounds(id).expect("laid out")
}

/// A click with modifier keys held.
fn click_holding(app: &mut TestApp, on: &str, control: bool, shift: bool) {
    let r = bounds(app, on);
    let at = Point::new(r.x + r.width / 2.0, r.y + r.height / 2.0);
    let held = Modifiers {
        control,
        shift,
        ..Modifiers::default()
    };
    app.ui_mut().reset_click_count();
    for kind in [
        PointerEventKind::Move,
        PointerEventKind::Down(PointerButton::Primary),
        PointerEventKind::Up(PointerButton::Primary),
    ] {
        app.window_event(WindowEvent::Pointer(PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            at,
            held,
        )));
    }
    app.render();
}

#[test]
fn only_the_rows_in_view_exist_however_many_there_are() {
    let few = app_of(100, 440.0);
    let many = app_of(100_000, 440.0);
    // Less the header.
    let rows = many.app.find_all(role(Role::Row)).len() - 1;
    assert!((9..=16).contains(&rows), "{rows} rows");
    assert_eq!(few.app.ui().stats().nodes, many.app.ui().stats().nodes);
    assert!(
        many.app.diagnostics().is_empty(),
        "{:?}",
        many.app.diagnostics()
    );
}

#[test]
fn columns_are_fixed_shared_or_as_wide_as_their_content() {
    let m = app();
    let [name, size, kind] = widths(&m.app);
    assert_eq!(size, 90.0);
    // "plain text" and the padding of the cell.
    assert!((70.0..100.0).contains(&kind), "{kind}");
    // The share takes the rest of the table.
    // Less the border on each side.
    assert_eq!(name + size + kind, 398.0);
    assert_eq!(header(&m.app, "Size").x, header(&m.app, "Name").right());
    // The cell of a row is under its header.
    let cell = first(&m.app, "plain text");
    assert_eq!(cell.x, header(&m.app, "Kind").x + 10.0);
}

#[test]
fn content_columns_widen_for_what_comes_into_view_and_refit() {
    let mut m = mount_with(TestApp::builder().size(440.0, 200.0), |cx| {
        let s = state(cx, 0);
        s.files.set(
            (0..1000)
                .map(|id| File {
                    id,
                    name: if id == 500 {
                        "a much longer name than the others".into()
                    } else {
                        "short".into()
                    },
                    size: id,
                })
                .collect(),
        );
        let view = table(s.files, |f| f.id)
            .column(
                table_column("N", |_, f: Signal<File>| {
                    text_rx(move || f.with(|f| f.name.clone()))
                })
                .content(),
            )
            .height(151.0)
            .into_element();
        (s, view)
    });
    m.app.render();
    let narrow = header(&m.app, "N").width;
    assert!(narrow < 70.0, "{narrow}");
    // End puts the cursor on the last row; row 500 is reached by paging.
    m.app.scroll(role(Role::Group), -(500.0 * 30.0 - 30.0));
    common::settle(&mut m.app);
    let wide = header(&m.app, "N").width;
    assert!(wide > 200.0, "{wide}");
    // Scrolling away does not make it jump back.
    m.app.scroll(role(Role::Group), 500.0 * 30.0);
    common::settle(&mut m.app);
    assert_eq!(header(&m.app, "N").width, wide);
    // A double click on the edge measures what is in view now.
    let h = header(&m.app, "N");
    m.app.click_at(1.0, 1.0);
    m.app.ui_mut().reset_click_count();
    for _ in 0..2 {
        common::mouse(
            &mut m.app,
            PointerEventKind::Move,
            h.right() - 4.0,
            h.y + 15.0,
        );
        common::mouse(
            &mut m.app,
            PointerEventKind::Down(PointerButton::Primary),
            h.right() - 4.0,
            h.y + 15.0,
        );
        common::mouse(
            &mut m.app,
            PointerEventKind::Up(PointerButton::Primary),
            h.right() - 4.0,
            h.y + 15.0,
        );
    }
    common::settle(&mut m.app);
    assert_eq!(header(&m.app, "N").width, narrow);
}

#[test]
fn the_edge_of_a_header_resizes_its_column() {
    let mut m = app();
    let size = header(&m.app, "Size");
    let (x, y) = (size.right() - 4.0, size.y + 15.0);
    m.app.drag((x, y), (x + 40.0, y));
    assert_eq!(m.state.widths.get()[1], ColumnWidth::Px(130.0));
    assert_eq!(widths(&m.app)[1], 130.0);
    // Not below the minimum, and a resize is neither a sort nor a move.
    let size = header(&m.app, "Size");
    let x = size.right() - 4.0;
    m.app.drag((x, y), (x - 500.0, y));
    assert_eq!(widths(&m.app)[1], 40.0);
    assert!(m.state.asked.get().is_empty());
    assert_eq!(m.state.order.get(), [0, 1, 2]);
    // What the app sets is shown.
    m.state.widths.set(vec![ColumnWidth::Px(200.0); 3]);
    m.app.render();
    assert_eq!(widths(&m.app), [200.0; 3]);
}

#[test]
fn dragging_a_header_moves_its_column_and_a_click_sorts() {
    let mut m = app();
    m.app.click(role_name(Role::ColumnHeader, "Size"));
    m.app.click(role_name(Role::ColumnHeader, "Size"));
    assert_eq!(
        m.state.asked.get(),
        [
            (1, SortDirection::Ascending),
            (1, SortDirection::Descending)
        ]
    );
    assert_eq!(m.state.sorted.get(), Some((1, SortDirection::Descending)));
    // A column that is not sortable asks for nothing.
    m.app.click(role_name(Role::ColumnHeader, "Name"));
    assert_eq!(m.state.asked.get().len(), 2);

    let size = header(&m.app, "Size");
    let y = size.y + 15.0;
    m.app.drag((size.x + 20.0, y), (30.0, y));
    assert_eq!(m.state.order.get(), [1, 0, 2]);
    assert_eq!(m.state.asked.get().len(), 2, "a drag is no click");
    assert_eq!(header(&m.app, "Size").x, 21.0);
    // Rows follow the header.
    assert_eq!(header(&m.app, "Name").x, 111.0);
    assert_eq!(bounds(&m.app, "file 0").x, 121.0);
}

#[test]
fn headers_move_resize_and_sort_by_keyboard() {
    let mut m = app();
    m.app.key("Tab");
    let focused = |app: &TestApp| {
        let tree = app.ui().access_tree();
        let id = tree.focus().expect("a focus");
        tree.get(id).expect("node").name.to_string()
    };
    assert_eq!(focused(&m.app), "Name");
    m.app.key("Right");
    assert_eq!(focused(&m.app), "Size");
    m.app.key("Enter");
    assert_eq!(m.state.asked.get(), [(1, SortDirection::Ascending)]);
    m.app.key("Shift+Right");
    assert_eq!(widths(&m.app)[1], 100.0);
    m.app.key("Ctrl+Left");
    assert_eq!(m.state.order.get(), [1, 0, 2]);
    assert_eq!(focused(&m.app), "Size");
    // One stop for the header, one for the rows.
    m.app.key("Tab");
    let tree = m.app.ui().access_tree();
    let id = tree.focus().expect("a focus");
    assert_eq!(Some(id), m.app.find(role(Role::Group)));
}

#[test]
fn clicks_select_rows_toggle_them_and_take_ranges() {
    let mut m = app();
    m.app.click("file 2");
    assert_eq!(selection(m.state), [2]);
    click_holding(&mut m.app, "file 4", true, false);
    assert_eq!(selection(m.state), [2, 4]);
    click_holding(&mut m.app, "file 2", true, false);
    assert_eq!(selection(m.state), [4]);
    click_holding(&mut m.app, "file 6", false, true);
    assert_eq!(selection(m.state), [2, 3, 4, 5, 6]);
    m.app.click("file 1");
    assert_eq!(selection(m.state), [1]);
    m.app.double_click("file 1");
    assert_eq!(m.state.opened.get(), [1]);
}

#[test]
fn keys_move_through_rows_select_them_and_bring_them_into_view() {
    let mut m = app();
    m.app.click("file 1");
    m.app.key("Down");
    assert_eq!(selection(m.state), [2]);
    m.app.key("Shift+Down");
    m.app.key("Shift+Down");
    assert_eq!(selection(m.state), [2, 3, 4]);
    m.app.key("Ctrl+Down");
    assert_eq!(selection(m.state), [2, 3, 4]);
    m.app.key("Space");
    assert_eq!(selection(m.state), [2, 3, 4, 5]);
    m.app.key("Enter");
    assert_eq!(m.state.opened.get(), [5]);
    m.app.key("End");
    common::settle(&mut m.app);
    assert_eq!(selection(m.state), [99_999]);
    let list = bounds(&m.app, role(Role::Group));
    let last = bounds(&m.app, "file 99999");
    assert!(
        last.bottom() <= list.bottom() && last.y >= list.y,
        "{last:?} {list:?}"
    );
    m.app.key("PageUp");
    let chosen = selection(m.state)[0];
    assert!((99_985..99_999).contains(&chosen), "{chosen}");
    m.app.key("Home");
    common::settle(&mut m.app);
    assert_eq!(selection(m.state), [0]);
    assert_eq!(bounds(&m.app, "file 0").y, {
        let r = bounds(&m.app, role(Role::Group));
        r.y + (30.0 - bounds(&m.app, "file 0").height) / 2.0
    });
    m.app.key("Ctrl+A");
    assert_eq!(m.state.selected.get().len(), 100_000);
}

#[test]
fn the_cursor_stays_with_its_row_when_the_list_changes() {
    let mut m = app_of(1000, 440.0);
    m.app.click("file 3");
    m.state.files.update(|files| files.reverse());
    m.app.render();
    m.app.key("Down");
    // Row 3 is now third from the end; the next one down is file 2.
    assert_eq!(selection(m.state), [2]);
    m.state.files.update_at(997, |f| f.name = "renamed".into());
    m.app.render();
    assert!(m.app.find("renamed").is_some());
}

#[test]
fn the_header_stays_and_follows_sideways_and_frozen_columns_stay() {
    let mut m = mount_with(TestApp::builder().size(300.0, 340.0), |cx| {
        let s = state(cx, 100_000);
        s.widths.set(vec![ColumnWidth::Px(150.0); 3]);
        (s, files(s).frozen(1).height(301.0).into_element())
    });
    m.app.render();
    let top = header(&m.app, "Name");
    m.app.scroll(role(Role::Group), -900.0);
    common::settle(&mut m.app);
    assert!(m.app.find("file 0").is_none(), "scrolled down");
    assert_eq!(header(&m.app, "Name"), top, "the header stays");

    // Row 30: its name is frozen, its size scrolls under its header.
    let (frozen, moving) = (bounds(&m.app, "file 30"), header(&m.app, "Size"));
    let under = |app: &TestApp| header(app, "Size").right() - bounds(app, "30").right();
    assert_eq!(under(&m.app), 10.0);
    // Sideways by keys on the rows.
    m.app.click("file 30");
    m.app.key("Right");
    m.app.key("Right");
    common::settle(&mut m.app);
    assert_eq!(bounds(&m.app, "file 30"), frozen, "a frozen column stays");
    assert!(header(&m.app, "Size").x < moving.x, "the others move");
    assert_eq!(header(&m.app, "Name"), top);
    assert_eq!(under(&m.app), 10.0, "header and cells move together");
    // The wheel over the header scrolls sideways too.
    let at = header(&m.app, "Size").x;
    m.app.window_event(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        PointerEventKind::Wheel(mara_types::WheelDelta::Pixels(-40.0, 0.0)),
        PointerType::Mouse,
        Point::new(250.0, top.y + 10.0),
        Modifiers::default(),
    )));
    common::settle(&mut m.app);
    assert_eq!(header(&m.app, "Size").x, at - 40.0);
    assert_eq!(under(&m.app), 10.0);
}

#[test]
fn a_screen_reader_hears_rows_headers_and_where_the_keyboard_is() {
    let mut m = app();
    m.app.click("file 2");
    m.app.key("Down");
    let tree = m.app.ui().access_tree();
    let list = m.app.find(role(Role::Group)).expect("rows");
    assert_eq!(tree.focus(), Some(list));
    let selected: Vec<_> = m
        .app
        .find_all(role(Role::Row))
        .into_iter()
        .filter(|&id| tree.get(id).is_some_and(|n| n.state.selected))
        .collect();
    assert_eq!(selected.len(), 1);
    assert_eq!(
        tree.get(list).and_then(|n| n.active_descendant),
        Some(selected[0])
    );
    m.app.click(role_name(Role::ColumnHeader, "Size"));
    let id = m
        .app
        .find(role_name(Role::ColumnHeader, "Size"))
        .expect("header");
    let value = m
        .app
        .ui()
        .access_tree()
        .get(id)
        .and_then(|n| n.value.clone());
    assert_eq!(value.as_deref(), Some("sorted ascending"));
}

#[test]
fn hovering_a_row_repaints_only_that_row_and_the_app_goes_idle() {
    let mut m = app();
    let r = bounds(&m.app, "file 3");
    m.app.move_to(r.x + 5.0, r.y + 5.0);
    let Damage::Rects(rects) = m.app.last_damage() else {
        panic!("{:?}", m.app.last_damage());
    };
    assert!(rects.iter().all(|r| r.height <= 32), "{rects:?}");
    m.app.assert_idle_after_settling();
}

#[test]
fn an_empty_table_says_so_and_takes_new_rows() {
    let mut m = app_of(0, 440.0);
    assert!(m.app.find("No rows").is_some());
    m.app.key("Tab");
    m.app.key("Tab");
    m.app.key("Down");
    m.app.key("Ctrl+A");
    assert!(m.state.selected.get().is_empty());
    m.state.files.push(file(7));
    m.app.render();
    assert!(m.app.find("No rows").is_none());
    assert!(m.app.find("file 7").is_some());
}

#[test]
fn own_parts_keep_the_behaviour() {
    let mut m = mount_with(TestApp::builder().size(440.0, 340.0), |cx| {
        let s = state(cx, 50);
        let view = files(s)
            .height(301.0)
            .row_view(|row_state, cells| {
                mara_ui::row()
                    .bg_rx(move || {
                        if row_state.selected() {
                            mara_ui::Color::hex(0x2255aa)
                        } else {
                            mara_ui::Color::TRANSPARENT
                        }
                    })
                    .child(cells)
            })
            .header_view(|h| {
                let title = h.title();
                text_rx(move || match h.sort() {
                    Some(SortDirection::Ascending) => format!("{title} up"),
                    Some(SortDirection::Descending) => format!("{title} down"),
                    None => title.to_string(),
                })
            })
            .grip_view(|_| mara_ui::column().test_id("edge"))
            .empty_view(|| text("Nothing here"))
            .into_element();
        (s, view)
    });
    m.app.render();
    m.app.click(role_name(Role::ColumnHeader, "Size"));
    assert!(m.app.find("Size up").is_some());
    m.app.click("file 2");
    assert_eq!(selection(m.state), [2]);
    assert_eq!(
        m.app.find_all(mara_testing::test_id("edge")).len(),
        3,
        "one edge per column"
    );
    m.state.files.set(Vec::new());
    m.app.render();
    assert!(m.app.find("Nothing here").is_some());
}

#[test]
fn a_table_without_selection_still_moves_its_cursor() {
    let mut m = mount_with(TestApp::builder().size(440.0, 340.0), |cx| {
        let s = state(cx, 100);
        let view = files(s)
            .select_mode(SelectMode::None)
            .height(301.0)
            .into_element();
        (s, view)
    });
    m.app.render();
    m.app.click("file 1");
    m.app.key("Down");
    m.app.key("Enter");
    assert!(m.state.selected.get().is_empty());
    assert_eq!(m.state.opened.get(), [2]);
}

#[test]
fn a_column_moved_into_the_frozen_part_keeps_the_focus() {
    let mut m = mount_with(TestApp::builder().size(440.0, 340.0), |cx| {
        let s = state(cx, 100);
        (s, files(s).frozen(1).height(301.0).into_element())
    });
    m.app.render();
    m.app.key("Tab");
    m.app.key("Right");
    let focused = |app: &TestApp| {
        let tree = app.ui().access_tree();
        let id = tree.focus()?;
        tree.get(id).map(|n| n.name.to_string())
    };
    m.app.key("Ctrl+Left");
    assert_eq!(m.state.order.get(), [1, 0, 2]);
    assert_eq!(focused(&m.app).as_deref(), Some("Size"));
    m.app.key("Ctrl+Right");
    assert_eq!(m.state.order.get(), [0, 1, 2]);
    assert_eq!(focused(&m.app).as_deref(), Some("Size"));
}

#[test]
fn rtl_columns_resize_and_reorder_from_the_reading_start() {
    use mara_ui::Direction;

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(440.0, 340.0), move |cx| {
            let s = state(cx, 10);
            let dir = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            (s, files(s).height(301.0).direction(dir).into_element())
        });
        let size = header(&m.app, "Size");
        let kind = header(&m.app, "Kind");
        assert_eq!(size.x > kind.x, rtl);
        let x = if rtl {
            size.x + 3.0
        } else {
            size.right() - 3.0
        };
        let y = size.center().y;
        let forward = if rtl { -1.0 } else { 1.0 };
        m.app.drag((x, y), (x + 20.0 * forward, y));
        assert_eq!(header(&m.app, "Size").width, size.width + 20.0);
        let size = header(&m.app, "Size").center();
        let kind = header(&m.app, "Kind");
        m.app.drag(size, (kind.center().x + 8.0 * forward, y));
        assert_eq!(m.state.order.get(), vec![0, 2, 1]);
        m.app.key("Tab");
        let forward = if rtl { "Left" } else { "Right" };
        m.app.key(forward);
        m.app.key(forward);
        let focus = m.app.ui().focused().expect("focused header");
        assert_eq!(m.app.ui().aria_label(focus).as_deref(), Some("Size"));
    }
}

#[test]
fn rtl_frozen_columns_stay_while_the_header_and_rows_scroll_together() {
    use mara_ui::Direction;

    let mut m = mount_with(TestApp::builder().size(300.0, 340.0), |cx| {
        let s = state(cx, 50);
        s.widths.set(vec![ColumnWidth::Px(150.0); 3]);
        (
            s,
            files(s)
                .frozen(1)
                .height(301.0)
                .direction(Direction::RightToLeft)
                .into_element(),
        )
    });
    let top = header(&m.app, "Name");
    let frozen = bounds(&m.app, "file 0");
    let start = header(&m.app, "Size").x;
    let under = |app: &TestApp| bounds(app, "0").x - header(app, "Size").x;
    assert_eq!(under(&m.app), 10.0);
    m.app.click("file 0");
    m.app.key("Left");
    m.app.key("Left");
    common::settle(&mut m.app);
    assert_eq!(bounds(&m.app, "file 0"), frozen);
    assert_eq!(header(&m.app, "Name"), top);
    assert!(header(&m.app, "Size").x > start);
    assert_eq!(under(&m.app), 10.0);
}
