//! Tables whose columns are as wide as their content. `TestApp` checks on every frame that the
//! partly updated picture equals a full one.

use mara_testing::{TestApp, test_id};
use mara_ui::AccessRole;
use mara_ui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const LINE: Color = Color::hex(0x334155);

fn app(root: impl FnOnce(Scope) -> Element + 'static) -> TestApp {
    TestApp::builder().size(300.0, 200.0).build(root)
}

type Slot<T> = Rc<Cell<Option<T>>>;

fn slot<T: Copy + 'static>() -> (Slot<T>, Slot<T>) {
    let slot = Rc::new(Cell::new(None));
    (slot.clone(), slot)
}

#[track_caller]
fn at(app: &TestApp, id: &str, expected: (f32, f32, f32, f32)) {
    let node = app.find(test_id(id)).expect("mounted");
    let r = app.ui().bounds(node).expect("laid out");
    let (x, y, w, h) = expected;
    for (got, want) in [(r.x, x), (r.y, y), (r.width, w), (r.height, h)] {
        assert!(
            (got - want).abs() < 0.01,
            "{id}: {r:?}, wanted {expected:?}"
        );
    }
}

/// A cell whose content is this large.
fn part(id: &'static str, width: f32, height: f32) -> Element {
    column()
        .test_id(id)
        .align(Align::Start)
        .child(row().width(width).height(height))
}

#[test]
fn a_column_is_as_wide_as_the_widest_cell_of_all_rows() {
    let app = app(|_| {
        column().align(Align::Start).child(
            cell_table()
                .test_id("table")
                .child(
                    cell_row()
                        .test_id("r0")
                        .child(part("a", 30.0, 10.0))
                        .child(part("b", 50.0, 20.0)),
                )
                .child(
                    cell_row()
                        .test_id("r1")
                        .child(part("c", 70.0, 12.0))
                        .child(part("d", 20.0, 8.0)),
                ),
        )
    });
    at(&app, "table", (0.0, 0.0, 120.0, 32.0));
    at(&app, "r0", (0.0, 0.0, 120.0, 20.0));
    at(&app, "r1", (0.0, 20.0, 120.0, 12.0));
    // Cells fill their place.
    at(&app, "a", (0.0, 0.0, 70.0, 20.0));
    at(&app, "b", (70.0, 0.0, 50.0, 20.0));
    at(&app, "d", (70.0, 20.0, 50.0, 12.0));
}

#[test]
fn columns_share_the_room_left_and_can_be_fixed_weighted_or_limited() {
    let line = || {
        cell_row()
            .child(part("a", 30.0, 10.0))
            .child(part("b", 50.0, 10.0))
            .child(part("c", 40.0, 10.0))
    };
    // 300 wide: 180 are left for three columns.
    let shared = app(move |_| column().child(cell_table().child(line())));
    at(&shared, "a", (0.0, 0.0, 90.0, 10.0));
    at(&shared, "b", (90.0, 0.0, 110.0, 10.0));
    let sized = app(move |_| {
        let columns = [
            track_up_to(20.0),
            px(60.0).into(),
            track_between(10.0, fr(1.0)),
        ];
        column().child(cell_table().grid_columns(columns).child(line()))
    });
    // The content of the first cannot get smaller than 30.
    at(&sized, "a", (0.0, 0.0, 30.0, 10.0));
    at(&sized, "b", (30.0, 0.0, 60.0, 10.0));
    at(&sized, "c", (90.0, 0.0, 210.0, 10.0));
    // The size of a cell is the least its column gets, and the cell still fills it.
    let least = app(|_| {
        column().align(Align::Start).child(
            cell_table()
                .child(cell_row().child(row().test_id("a").width(80.0).height(30.0)))
                .child(cell_row().child(part("b", 100.0, 10.0))),
        )
    });
    at(&least, "a", (0.0, 0.0, 100.0, 30.0));
}

#[test]
fn long_texts_wrap_instead_of_making_the_table_too_wide() {
    let app = app(|_| {
        let long = "words that need far more room than the window has in one single line of it";
        column().child(
            cell_table()
                .test_id("table")
                .child(cell_row().child(text("Name").test_id("a")).child(long)),
        )
    });
    let bounds = |id| {
        let node = app.find(test_id(id)).expect("mounted");
        app.ui().bounds(node).expect("laid out")
    };
    assert_eq!(bounds("table").width, 300.0);
    assert!(bounds("a").height > 30.0, "{:?}", bounds("a"));
}

#[test]
fn cells_over_several_rows_push_later_ones_aside() {
    for rtl in [false, true] {
        let app = app(move |_| {
            column()
                .direction(match rtl {
                    true => Direction::RightToLeft,
                    false => Direction::LeftToRight,
                })
                .align(Align::Start)
                .child(
                    cell_table()
                        .child(
                            cell_row()
                                .child(part("tall", 40.0, 50.0).grid_row(grid_span(2)))
                                .child(part("b", 30.0, 10.0))
                                .child(part("c", 20.0, 10.0)),
                        )
                        .child(
                            cell_row()
                                .test_id("r1")
                                .child(part("wide", 60.0, 10.0).grid_column(grid_span(2))),
                        )
                        .child(text("all").test_id("all"))
                        .child(cell_row().child(part("last", 10.0, 10.0).grid_column(3))),
                )
        });
        // The table is 100 wide and stands at the side where reading starts.
        let x = |start: f32, width: f32| if rtl { 300.0 - start - width } else { start };
        at(&app, "tall", (x(0.0, 40.0), 0.0, 40.0, 50.0));
        at(&app, "b", (x(40.0, 35.0), 0.0, 35.0, 25.0));
        at(&app, "wide", (x(40.0, 60.0), 25.0, 60.0, 25.0));
        at(&app, "r1", (x(0.0, 100.0), 25.0, 100.0, 25.0));
        let all = app.find(test_id("all")).expect("mounted");
        let all = app.ui().bounds(all).expect("laid out");
        assert_eq!((all.x, all.y, all.width), (x(0.0, 100.0), 50.0, 100.0));
        at(&app, "last", (x(75.0, 25.0), all.bottom(), 25.0, 10.0));
    }
}

#[test]
fn neighbours_share_one_line_and_the_wider_one_wins() {
    let app = app(|_| {
        column().align(Align::Start).child(
            cell_table()
                .test_id("table")
                .cell_lines(1.0, LINE)
                .child(
                    cell_row()
                        .child(part("a", 20.0, 10.0).border_bottom(3.0, Color::BLACK))
                        .child(part("b", 20.0, 10.0)),
                )
                .child(
                    cell_row()
                        .child(part("c", 20.0, 10.0))
                        .child(part("d", 20.0, 10.0)),
                ),
        )
    });
    // Three lines across, and down one, the thick one and one.
    at(&app, "table", (0.0, 0.0, 43.0, 25.0));
    let border = |id| {
        let node = app.find(test_id(id)).expect("mounted");
        let border = app.ui().inspect(node).expect("inspected").border;
        (border.top, border.right, border.bottom, border.left)
    };
    assert_eq!(border("a"), (1.0, 0.0, 0.0, 1.0));
    assert_eq!(border("b"), (1.0, 1.0, 0.0, 1.0));
    assert_eq!(border("c"), (3.0, 0.0, 1.0, 1.0));
    assert_eq!(border("d"), (1.0, 1.0, 1.0, 1.0));
}

#[test]
fn a_border_of_the_table_is_its_outer_line() {
    let app = app(|_| {
        column().align(Align::Start).child(
            cell_table()
                .test_id("table")
                .border(2.0, LINE)
                .cell_lines(1.0, LINE)
                .child(
                    cell_row()
                        .child(part("a", 20.0, 10.0))
                        .child(part("b", 20.0, 10.0)),
                ),
        )
    });
    at(&app, "table", (0.0, 0.0, 45.0, 14.0));
}

#[test]
fn rows_come_and_go_and_lines_and_columns_follow() {
    let (out, rows) = slot::<Signal<Vec<(u32, f32)>>>();
    let mut app = app(move |cx| {
        let rows = cx.signal(vec![(1, 20.0), (2, 60.0)]);
        out.set(Some(rows));
        column().align(Align::Start).child(
            cell_table()
                .test_id("table")
                .cell_lines(1.0, LINE)
                .child(cell_row().child(part("head", 10.0, 10.0)))
                .child(each(
                    rows,
                    |row| row.0,
                    |_, row| cell_row().child(column().child(row_of(row)).bg(Color::hex(0xfde68a))),
                )),
        )
    });
    fn row_of(item: Signal<(u32, f32)>) -> Element {
        row().height(10.0).width_rx(move || item.get().1)
    }
    let rows = rows.get().expect("mounted");
    at(&app, "table", (0.0, 0.0, 62.0, 34.0));
    rows.update(|rows| {
        rows.pop();
    });
    app.settle();
    at(&app, "table", (0.0, 0.0, 22.0, 23.0));
    rows.set(vec![(3, 90.0), (1, 20.0), (4, 5.0)]);
    app.settle();
    at(&app, "table", (0.0, 0.0, 92.0, 45.0));
    rows.set(Vec::new());
    app.settle();
    at(&app, "table", (0.0, 0.0, 12.0, 12.0));
}

#[test]
fn a_changing_span_moves_the_cells_after_it() {
    let (out, wide) = slot::<Signal<bool>>();
    let mut app = app(move |cx| {
        let wide = cx.signal(false);
        out.set(Some(wide));
        column().align(Align::Start).child(
            cell_table()
                .child(
                    cell_row()
                        .child(
                            part("a", 10.0, 10.0)
                                .grid_column_rx(move || grid_span(if wide.get() { 2 } else { 1 })),
                        )
                        .child(part("b", 10.0, 10.0)),
                )
                .child(
                    cell_row()
                        .child(part("c", 30.0, 10.0))
                        .child(part("d", 30.0, 10.0)),
                ),
        )
    });
    at(&app, "b", (30.0, 0.0, 30.0, 10.0));
    wide.get().expect("mounted").set(true);
    app.settle();
    at(&app, "a", (0.0, 0.0, 60.0, 10.0));
    at(&app, "b", (60.0, 0.0, 10.0, 10.0));
}

#[test]
fn a_cell_over_two_rows_lies_above_the_second_row_and_takes_its_clicks() {
    let log: Rc<RefCell<Vec<&str>>> = Rc::default();
    let (tall, second) = (log.clone(), log.clone());
    let mut app = app(move |_| {
        column().align(Align::Start).child(
            cell_table()
                .child(
                    cell_row()
                        .child(
                            part("tall", 40.0, 40.0)
                                .grid_row(grid_span(2))
                                .bg(Color::hex(0x2563eb))
                                .on_click(move || tall.borrow_mut().push("tall")),
                        )
                        .child(part("b", 40.0, 20.0)),
                )
                .child(
                    cell_row()
                        .bg(Color::hex(0xfde68a))
                        .on_click(move || second.borrow_mut().push("second"))
                        .child(part("d", 40.0, 20.0)),
                ),
        )
    });
    app.click_at(10.0, 30.0);
    app.click_at(60.0, 30.0);
    assert_eq!(*log.borrow(), ["tall", "second"]);
    let picture = app.render();
    assert_eq!(picture.rgb_at(10, 30), [0x25, 0x63, 0xeb]);
    assert_eq!(picture.rgb_at(60, 30), [0xfd, 0xe6, 0x8a]);
}

#[test]
fn a_header_row_stays_in_view_with_the_line_below_it() {
    for scale in [1.0, 1.25] {
        let mut app = TestApp::builder()
            .size(200.0, 100.0)
            .scale(scale)
            .build(|_| {
                column()
                    .test_id("area")
                    .height(100.0)
                    .overflow(Overflow::Scroll)
                    .child(
                        cell_table()
                            .shrink(0.0)
                            .cell_lines(2.0, LINE)
                            .child(
                                header_row()
                                    .test_id("head")
                                    .sticky_top(0.0)
                                    .bg(Color::WHITE)
                                    .child(part("h", 40.0, 16.0)),
                            )
                            .children((0..20).map(|_| {
                                cell_row()
                                    .bg(Color::hex(0xfde68a))
                                    .child(row().height(18.0))
                            })),
                    )
            });
        // Lines are whole device pixels.
        let height = 16.0 + 2.0 * (2.0_f32 * scale).floor() / scale;
        for step in 0..12 {
            app.scroll(test_id("area"), Point::new(0.0, -7.3 * step as f32));
            app.settle();
            at(&app, "head", (0.0, 0.0, 200.0, height));
            // The line below the header goes with it.
            let y = (height * scale) as u32 - 1;
            assert_eq!(app.render().rgb_at(50, y), [0x33, 0x41, 0x55]);
        }
    }
}

#[test]
fn content_stands_where_align_says_while_the_cells_fill_their_place() {
    let app = app(|_| {
        column().align(Align::Start).child(
            cell_table().align(Align::Center).child(
                cell_row()
                    .child(part("tall", 10.0, 60.0))
                    .child(
                        row()
                            .test_id("row")
                            .child(row().test_id("in-row").size(10.0)),
                    )
                    .child(
                        column()
                            .test_id("low")
                            .align_self(Align::End)
                            .child(row().test_id("in-low").size(10.0)),
                    ),
            ),
        )
    });
    at(&app, "row", (10.0, 0.0, 10.0, 60.0));
    at(&app, "in-row", (10.0, 25.0, 10.0, 10.0));
    at(&app, "in-low", (20.0, 50.0, 10.0, 10.0));
}

#[test]
fn screen_readers_get_rows_cells_and_headers() {
    let app = app(|_| {
        column().child(
            cell_table()
                .child(header_row().child("Item").child("Price"))
                .child(
                    cell_row()
                        .child(text("Tea").grid_row(grid_span(2)))
                        .child(row().child(text("2.40"))),
                )
                .child(cell_row().child("2.60")),
        )
    });
    let tree = app.ui().access_tree();
    let all: Vec<_> = tree
        .iter()
        .filter_map(|node| {
            let AccessRole::Widget(role) = node.role else {
                return None;
            };
            let detail = node.detail;
            Some((
                role,
                node.name.as_str().to_owned(),
                detail.row_index,
                detail.column_index,
            ))
        })
        .collect();
    let named = |role, name: &str, row, column| (role, name.to_owned(), Some(row), Some(column));
    let line = |name: &str, row| (Role::Row, name.to_owned(), Some(row), None);
    assert_eq!(
        all,
        [
            (Role::Table, String::new(), None, None),
            line("Item Price", 0),
            named(Role::ColumnHeader, "Item", 0, 0),
            named(Role::ColumnHeader, "Price", 0, 1),
            line("Tea 2.40", 1),
            named(Role::Cell, "Tea", 1, 0),
            named(Role::Cell, "2.40", 1, 1),
            line("2.60", 2),
            // Beside the cell that reaches down from the row above.
            named(Role::Cell, "2.60", 2, 1),
        ]
    );
    let table = tree
        .iter()
        .find(|n| n.role == AccessRole::Widget(Role::Table));
    let detail = table.expect("table").detail;
    assert_eq!((detail.row_count, detail.column_count), (Some(3), Some(2)));
}
