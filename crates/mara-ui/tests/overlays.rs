//! Popovers, dialogs, nested menus and tooltips, driven through mara-testing.

use mara_testing::{TestApp, Wakeup, test_id};
use mara_ui::prelude::*;
use mara_ui::{Point, Rect};
use std::cell::Cell;
use std::rc::Rc;

const RED: Color = Color::hex(0xff0000);

fn bounds(app: &TestApp, id: &str) -> Rect {
    let node = app
        .ui()
        .find(id)
        .unwrap_or_else(|| panic!("no {id}\n{}", app.tree()));
    app.ui().bounds(node).expect("mounted")
}

fn gone(app: &TestApp, id: &str) -> bool {
    app.ui().find(id).is_none()
}

fn app(view: impl FnOnce(Scope) -> Element) -> TestApp {
    TestApp::builder().size(400.0, 300.0).build(view)
}

fn button<R>(name: &'static str, run: impl FnMut() -> R + 'static) -> Element {
    row()
        .height(20.0)
        .width(80.0)
        .test_id(name)
        .on_click(run)
        .child(name)
}

fn panel(id: &'static str, width: f32, height: f32) -> Element {
    column()
        .width(width)
        .height(height)
        .bg(Color::WHITE)
        .test_id(id)
}

fn menu_at(x: f32, y: f32, options: Overlay) -> TestApp {
    app(move |cx| {
        let open = cx.signal(false);
        column().child(
            row()
                .absolute()
                .left(x)
                .top(y)
                .child(button("file", move || open.update(|o| *o = !*o)))
                .child(overlay(open, options, |_| panel("menu", 120.0, 100.0))),
        )
    })
}

#[test]
fn popovers_open_beside_their_anchor_and_stay_inside_the_window() {
    let mut app = menu_at(
        40.0,
        50.0,
        Overlay::popover().placement(Placement::BottomStart),
    );
    assert!(gone(&app, "menu"));
    app.click(test_id("file"));
    assert_eq!(bounds(&app, "menu"), Rect::new(40.0, 74.0, 120.0, 100.0));

    // Near the bottom right corner it flips up and slides left.
    let mut app = menu_at(310.0, 260.0, Overlay::popover());
    app.click(test_id("file"));
    assert_eq!(bounds(&app, "menu"), Rect::new(272.0, 156.0, 120.0, 100.0));
    app.advance(500);
    app.assert_idle();
}

#[test]
fn overlays_are_above_everything_in_the_window() {
    let hits = Rc::new(Cell::new(0));
    let under = hits.clone();
    let mut app = app(move |cx| {
        let open = cx.signal(true);
        column()
            .child(
                row()
                    .height(200.0)
                    .z_index(1000)
                    .bg(RED)
                    .on_click(move || under.set(under.get() + 1)),
            )
            .child(overlay(
                open,
                Overlay::at(Point::new(20.0, 20.0)).dismiss_on_outside_press(false),
                |_| panel("top", 50.0, 50.0),
            ))
    });
    app.click_at(30.0, 30.0);
    assert_eq!(hits.get(), 0, "the overlay takes it");
    app.click_at(100.0, 30.0);
    assert_eq!(hits.get(), 1);
    let pixel = app.pixels().rgba_at(30, 30);
    assert_eq!(pixel, [255, 255, 255, 255], "drawn above the raised row");
}

#[test]
fn outside_presses_and_escape_dismiss_but_the_anchor_only_toggles() {
    let mut app = menu_at(40.0, 50.0, Overlay::popover());
    app.click(test_id("file"));
    app.click_at(300.0, 250.0);
    assert!(gone(&app, "menu"));
    app.click(test_id("file"));
    app.click_at(bounds(&app, "menu").x + 5.0, bounds(&app, "menu").y + 5.0);
    assert!(!gone(&app, "menu"), "inside is not outside");
    app.click(test_id("file"));
    assert!(gone(&app, "menu"), "the anchor toggles it closed");
    app.click(test_id("file"));
    app.key("Escape");
    assert!(gone(&app, "menu"));
    app.click(test_id("file"));
    assert!(!gone(&app, "menu"), "the signal followed the dismissal");
}

fn nested() -> TestApp {
    app(|cx| {
        let menu = cx.signal(false);
        let sub = cx.signal(false);
        column()
            .align(Align::Start)
            .child(button("file", move || menu.set(true)).child(overlay(
                menu,
                Overlay::popover(),
                move |_| {
                    column()
                        .width(100.0)
                        .test_id("menu")
                        .child(button("open-sub", move || sub.set(true)).child(overlay(
                            sub,
                            Overlay::popover().placement(Placement::RightStart),
                            |_| panel("submenu", 60.0, 60.0),
                        )))
                        .child(button("other", || {}))
                },
            )))
    })
}

#[test]
fn nested_overlays_close_from_the_top() {
    let mut app = nested();
    app.click(test_id("file"));
    app.click(test_id("open-sub"));
    let (item, sub) = (bounds(&app, "open-sub"), bounds(&app, "submenu"));
    assert_eq!((sub.x, sub.y), (item.right() + 4.0, item.y));

    app.key("Escape");
    assert!(gone(&app, "submenu") && !gone(&app, "menu"));
    app.key("Escape");
    assert!(gone(&app, "menu"));

    app.click(test_id("file"));
    app.click(test_id("open-sub"));
    // A press in the parent menu closes only what is above it.
    app.click(test_id("other"));
    assert!(gone(&app, "submenu") && !gone(&app, "menu"));
    app.click(test_id("open-sub"));
    app.click_at(390.0, 290.0);
    assert!(gone(&app, "submenu") && gone(&app, "menu"));
}

fn dialog(behind: Rc<Cell<u32>>) -> TestApp {
    app(move |cx| {
        let open = cx.signal(false);
        column()
            .align(Align::Start)
            .child(button("delete", move || open.set(true)))
            .child(button("behind", move || behind.set(behind.get() + 1)))
            .child(overlay(
                open,
                Overlay::dialog().dismiss_on_outside_press(false),
                move |_| {
                    column()
                        .padding(10.0)
                        .gap(5.0)
                        .bg(Color::WHITE)
                        .test_id("dialog")
                        .child(button("keep", move || open.set(false)))
                        .child(button("sure", move || open.set(false)))
                },
            ))
    })
}

#[test]
fn dialogs_center_block_what_is_behind_trap_focus_and_give_it_back() {
    let behind = Rc::new(Cell::new(0));
    let mut app = dialog(behind.clone());
    app.key("Tab");
    let opener = app.find(test_id("delete"));
    assert_eq!(app.ui().focused(), opener);
    app.key("Enter");
    app.advance(500);

    let d = bounds(&app, "dialog");
    assert_eq!((d.width, d.height), (100.0, 65.0));
    assert_eq!((d.x, d.y), (150.0, 117.5));
    assert_eq!(
        app.ui().focused(),
        app.find(test_id("keep")),
        "moved inside"
    );
    let keep = app.find(test_id("keep")).expect("keep");
    assert!(app.ui().is_focus_visible(keep), "opened by keyboard");
    app.key("Tab");
    assert_eq!(app.ui().focused(), app.find(test_id("sure")));
    app.key("Tab");
    assert_eq!(
        app.ui().focused(),
        app.find(test_id("keep")),
        "stays inside"
    );
    app.key("Shift+Tab");
    assert_eq!(app.ui().focused(), app.find(test_id("sure")));

    // The button behind is under the scrim.
    let p = bounds(&app, "behind").center();
    app.click_at(p.x, p.y);
    assert_eq!(behind.get(), 0);
    assert!(!gone(&app, "dialog"), "this one ignores outside presses");
    // The scrim darkens the window.
    assert!(app.pixels().rgb_at(390, 290)[0] < 200);

    app.key("Escape");
    app.advance(500);
    assert!(gone(&app, "dialog"));
    assert_eq!(app.ui().focused(), opener, "focus is back");
    assert!(app.pixels().rgb_at(390, 290)[0] > 250);
    app.assert_idle();
}

#[test]
fn overlays_fade_out_before_they_go() {
    let mut app = dialog(Rc::default());
    app.click(test_id("delete"));
    app.advance(500);
    let nodes = app.stats().nodes;
    app.click(test_id("keep"));
    assert!(!gone(&app, "dialog"), "still fading");
    assert!(app.wakeup() == Wakeup::NextFrame);
    app.advance(500);
    assert!(gone(&app, "dialog"));
    app.assert_idle();
    assert!(app.stats().nodes < nodes);
}

#[test]
fn event_handlers_can_open_overlays_that_clean_up_after_themselves() {
    let mut app = app(|cx| {
        let anchor = cx.node_ref();
        let extra = cx.signal(true);
        column()
            .align(Align::Start)
            .child(show(extra, move |cx| {
                row().node_ref(anchor).child(button("open", move || {
                    cx.overlay(Overlay::popover().anchor(anchor), |cx| {
                        let handle = cx.use_context::<OverlayHandle>().expect("inside");
                        column()
                            .test_id("menu")
                            .child(button("done", move || handle.close()))
                    });
                }))
            }))
            .child(button("remove", move || extra.set(false)))
    });
    let nodes = app.stats().nodes;
    for _ in 0..3 {
        app.click(test_id("open"));
        assert_eq!(bounds(&app, "menu").y, 24.0);
        app.click(test_id("done"));
        assert!(gone(&app, "menu"));
        assert_eq!(app.stats().nodes, nodes);
    }
    // Removing the view that opened it closes it too.
    app.click(test_id("open"));
    app.key("Escape");
    app.click(test_id("open"));
    let remove = bounds(&app, "remove").center();
    app.click_at(remove.x, remove.y);
    assert!(gone(&app, "menu"));
}

#[test]
fn a_popover_follows_its_anchor_and_is_as_tall_as_there_is_room() {
    let mut app =
        app(|cx| {
            let open = cx.signal(true);
            column()
                .height(300.0)
                .overflow(Overflow::Scroll)
                .align(Align::Start)
                .test_id("page")
                .child(row().height(100.0).width(10.0).shrink(0.0))
                .child(
                    row()
                        .shrink(0.0)
                        .child(button("select", || {}))
                        .child(overlay(
                            open,
                            Overlay::popover()
                                .dismiss_on_outside_press(false)
                                .match_anchor_width(true),
                            |_| {
                                column()
                                    .overflow(Overflow::Scroll)
                                    .test_id("list")
                                    .children((0..40).map(|i| {
                                        row().height(20.0).shrink(0.0).child(format!("{i}"))
                                    }))
                            },
                        )),
                )
                .child(row().height(600.0).width(10.0).shrink(0.0))
        });
    let list = bounds(&app, "list");
    assert_eq!((list.y, list.height), (124.0, 300.0 - 124.0 - 8.0));
    assert_eq!(list.width, 80.0, "as wide as the anchor");
    app.scroll(test_id("page"), Point::new(0.0, -60.0));
    app.advance(1000);
    let moved = bounds(&app, "list");
    assert_eq!(moved.y, 64.0);
    assert_eq!(moved.height, 300.0 - 64.0 - 8.0);
}

#[test]
fn tooltips_wait_then_show_and_leave_with_the_pointer() {
    let mut app = app(|_| {
        column()
            .align(Align::Start)
            .padding(100.0)
            .child(button("save", || {}).tooltip(|_| panel("tip", 60.0, 16.0)))
    });
    app.hover(test_id("save"));
    assert!(gone(&app, "tip"));
    assert!(matches!(app.wakeup(), Wakeup::At(_)), "sleeps until due");
    app.advance(499);
    assert!(gone(&app, "tip"));
    app.advance(2);
    let tip = bounds(&app, "tip");
    assert_eq!(tip, Rect::new(110.0, 78.0, 60.0, 16.0), "centered above");
    app.assert_idle();
    app.move_to(5.0, 5.0);
    assert!(gone(&app, "tip"));

    // A press hides it until the pointer comes back.
    app.hover(test_id("save"));
    app.advance(600);
    app.click(test_id("save"));
    app.advance(600);
    assert!(gone(&app, "tip"));

    // Keyboard focus shows it as well, and Escape hides it.
    app.click_at(5.0, 5.0);
    app.key("Tab");
    app.advance(600);
    assert!(!gone(&app, "tip"));
    app.key("Escape");
    assert!(gone(&app, "tip"));
}

fn hidden(app: &TestApp, id: &str) -> bool {
    app.find(test_id(id)).is_none()
}

#[test]
fn overlays_hide_when_their_opener_is_hidden_and_return_with_it() {
    let shown = std::cell::Cell::new(None);
    let mut app = app(|cx| {
        let visible = cx.signal(true);
        shown.set(Some(visible));
        let open = cx.signal(true);
        column().padding(20.0).child(
            row()
                .visible_rx(visible)
                .child(button("opener", || {}))
                .child(overlay(
                    open,
                    Overlay::popover().dismiss_on_outside_press(false),
                    |_| button("inside", || {}),
                )),
        )
    });
    let visible = shown.get().expect("signal");
    assert!(!hidden(&app, "inside"));
    let inside = app.find(test_id("inside")).expect("inside");
    assert_eq!(app.ui().focused(), Some(inside));

    // Hiding the opener hides the overlay and releases its focus.
    visible.set(false);
    app.render();
    assert!(hidden(&app, "inside"));
    assert_eq!(app.ui().focused(), None);

    // Showing it again brings the overlay back beside its opener.
    visible.set(true);
    app.render();
    assert!(!hidden(&app, "inside"));
    assert_eq!(
        bounds(&app, "inside").y,
        bounds(&app, "opener").bottom() + 4.0
    );
}

#[test]
fn overlays_hide_when_their_opener_is_scrolled_away_or_clipped() {
    // Scrolled away.
    let mut scrolled = app(|cx| {
        let open = cx.signal(true);
        column()
            .height(200.0)
            .overflow(Overflow::Scroll)
            .align(Align::Start)
            .test_id("scroller")
            .child(row().height(40.0).width(10.0).shrink(0.0))
            .child(
                row()
                    .shrink(0.0)
                    .child(button("anchor", || {}))
                    .child(overlay(
                        open,
                        Overlay::popover().dismiss_on_outside_press(false),
                        |_| panel("pop", 60.0, 24.0),
                    )),
            )
            .child(row().height(600.0).width(10.0).shrink(0.0))
    });
    assert!(!hidden(&scrolled, "pop"));
    scrolled.scroll(test_id("scroller"), Point::new(0.0, -120.0));
    scrolled.advance(1000);
    assert!(hidden(&scrolled, "pop"), "scrolled out of view");
    scrolled.scroll(test_id("scroller"), Point::new(0.0, 120.0));
    scrolled.advance(1000);
    assert!(!hidden(&scrolled, "pop"), "scrolled back into view");

    // Clipped by an overflow: hidden ancestor.
    let push = std::cell::Cell::new(None);
    let mut clipped = app(|cx| {
        let offset = cx.signal(0.0_f32);
        push.set(Some(offset));
        let open = cx.signal(true);
        column()
            .width(200.0)
            .height(100.0)
            .overflow(Overflow::Hidden)
            .align(Align::Start)
            .child(row().height_rx(offset).width(10.0).shrink(0.0))
            .child(
                row()
                    .shrink(0.0)
                    .child(button("clipped-anchor", || {}))
                    .child(overlay(
                        open,
                        Overlay::popover().dismiss_on_outside_press(false),
                        |_| panel("clipped-pop", 60.0, 24.0),
                    )),
            )
    });
    let offset = push.get().expect("signal");
    assert!(!hidden(&clipped, "clipped-pop"));
    offset.set(140.0);
    clipped.render();
    assert!(hidden(&clipped, "clipped-pop"), "pushed past clip edge");
    offset.set(10.0);
    clipped.render();
    assert!(!hidden(&clipped, "clipped-pop"), "back inside clip");
}

#[test]
fn imperative_overlay_closes_when_its_anchor_unmounts() {
    let alive = std::cell::Cell::new(None);
    let mut app = app(|cx| {
        let present = cx.signal(true);
        alive.set(Some(present));
        let anchor = cx.node_ref();
        let outer = cx;
        column()
            .padding(20.0)
            .child(show(present, move |_| {
                button("temp", || {}).node_ref(anchor)
            }))
            .child(button("open", move || {
                outer.overlay(Overlay::popover().anchor(anchor), |_| {
                    panel("menu", 80.0, 40.0)
                });
            }))
    });
    let present = alive.get().expect("signal");
    app.click(test_id("open"));
    assert!(!gone(&app, "menu"));
    let open_nodes = app.stats().nodes;
    present.set(false);
    app.render();
    assert!(gone(&app, "menu"), "closed once anchor unmounted");
    assert!(app.stats().nodes < open_nodes, "overlay scope disposed");
}

#[test]
fn nested_overlays_and_tooltips_are_not_clipped_by_the_outer_openers_container() {
    let shown = Cell::new(None);
    let mut app = app(|cx| {
        let visible = cx.signal(true);
        shown.set(Some(visible));
        let menu_open = cx.signal(true);
        let sub_open = cx.signal(true);
        column().child(
            column()
                .width(240.0)
                .height(60.0)
                .overflow(Overflow::Scroll)
                .align(Align::Start)
                .test_id("tiny-scroll")
                .child(row().height(34.0).width(10.0).shrink(0.0))
                .child(
                    row()
                        .shrink(0.0)
                        .visible_rx(visible)
                        .child(button("menu-btn", || {}))
                        .child(overlay(
                            menu_open,
                            Overlay::popover().dismiss_on_outside_press(false),
                            move |_| {
                                column()
                                    .width(120.0)
                                    .bg(Color::WHITE)
                                    .padding(4.0)
                                    .child(
                                        row().child(button("sub-btn", || {})).child(overlay(
                                            sub_open,
                                            Overlay::popover()
                                                .placement(Placement::RightStart)
                                                .dismiss_on_outside_press(false),
                                            |_| panel("sub-pop", 80.0, 40.0),
                                        )),
                                    )
                                    .child(
                                        button("tip-btn", || {})
                                            .tooltip(|_| panel("item-tip", 60.0, 18.0)),
                                    )
                            },
                        )),
                )
                .child(row().height(200.0).width(10.0).shrink(0.0)),
        )
    });
    let visible = shown.get().expect("signal");
    assert!(!hidden(&app, "sub-btn"), "parent popover visible");
    assert!(
        !hidden(&app, "sub-pop"),
        "submenu visible outside 60px scroll container"
    );

    // Tooltip on a button inside that popover is visible too.
    app.hover(test_id("tip-btn"));
    app.advance(600);
    assert!(!hidden(&app, "item-tip"), "tooltip inside popover visible");

    // Hiding the outermost opener hides the whole chain.
    visible.set(false);
    app.render();
    assert!(hidden(&app, "sub-btn"), "parent popover hidden");
    assert!(hidden(&app, "sub-pop"), "submenu hidden");
    assert!(hidden(&app, "item-tip"), "tooltip hidden");

    // Showing it again restores the popovers.
    visible.set(true);
    app.render();
    assert!(!hidden(&app, "sub-btn"));
    assert!(!hidden(&app, "sub-pop"));

    // Scrolling the outermost opener out of the 60px container hides the whole chain.
    app.scroll(test_id("tiny-scroll"), Point::new(0.0, -80.0));
    app.advance(1000);
    assert!(hidden(&app, "sub-btn"), "parent hidden when scrolled out");
    assert!(hidden(&app, "sub-pop"), "submenu hidden when scrolled out");
    app.scroll(test_id("tiny-scroll"), Point::new(0.0, 80.0));
    app.advance(1000);
    assert!(!hidden(&app, "sub-btn"));
    assert!(!hidden(&app, "sub-pop"));
}

#[test]
fn transformed_anchor_and_recycled_virtual_list_row_behave() {
    // Translated anchor keeps its popover aligned and hides when shifted past clip.
    let shift = Cell::new(None);
    let mut t_app = app(|cx| {
        let dy = cx.signal(0.0_f32);
        shift.set(Some(dy));
        let open = cx.signal(true);
        column()
            .width(200.0)
            .height(100.0)
            .overflow(Overflow::Hidden)
            .align(Align::Start)
            .child(
                row()
                    .translate_rx(move || (0.0, dy.get()))
                    .child(button("t-btn", || {}))
                    .child(overlay(
                        open,
                        Overlay::popover().dismiss_on_outside_press(false),
                        |_| panel("t-pop", 60.0, 24.0),
                    )),
            )
    });
    let dy = shift.get().expect("signal");
    assert_eq!(
        bounds(&t_app, "t-pop").y,
        bounds(&t_app, "t-btn").bottom() + 4.0
    );
    dy.set(40.0);
    t_app.render();
    assert!(!hidden(&t_app, "t-pop"));
    assert_eq!(
        bounds(&t_app, "t-pop").y,
        bounds(&t_app, "t-btn").bottom() + 4.0
    );
    dy.set(140.0);
    t_app.render();
    assert!(hidden(&t_app, "t-pop"), "translated out of clip");
    dy.set(10.0);
    t_app.render();
    assert!(!hidden(&t_app, "t-pop"), "translated back inside clip");

    // Virtual list row with an open imperative menu closes the menu when recycled.
    let rows = (0_usize..100).collect::<Vec<_>>();
    let mut list_app = app(move |cx| {
        let items = cx.signal(rows);
        let scroll = cx.scroll_handle();
        let outer = cx;
        column().height(120.0).child(
            virtual_list(
                items,
                30.0,
                |i| *i,
                move |rcx, item| {
                    let id = item.get_untracked();
                    let anchor = rcx.node_ref();
                    row()
                        .height(30.0)
                        .test_id(format!("row-{id}"))
                        .node_ref(anchor)
                        .on_click(move || {
                            outer.overlay(Overlay::popover().anchor(anchor), |_| {
                                panel("row-menu", 60.0, 24.0)
                            });
                        })
                        .child(format!("Row {id}"))
                },
            )
            .height(120.0)
            .scroll_handle(scroll)
            .test_id("vlist"),
        )
    });
    list_app.click(test_id("row-0"));
    assert!(!hidden(&list_app, "row-menu"));
    list_app.scroll(test_id("vlist"), Point::new(0.0, -900.0));
    list_app.advance(1000);
    assert!(gone(&list_app, "row-menu"), "recycled row closed its menu");
    let without_menu = list_app.stats().nodes;
    list_app.click(test_id("row-30"));
    assert!(!hidden(&list_app, "row-menu"));
    assert!(list_app.stats().nodes > without_menu);
    list_app.key("Escape");
    list_app.advance(400);
    assert!(gone(&list_app, "row-menu"));
    assert_eq!(list_app.stats().nodes, without_menu);
}

#[test]
fn an_attached_overlay_hangs_under_a_text_and_goes_with_it() {
    let mut app = app(|cx| {
        let open = cx.signal(false);
        let shown = cx.signal(true);
        column()
            .padding(20.0)
            .child(button("remove", move || shown.set(false)))
            .child(show(
                move || shown.get(),
                move |_| {
                    // A text has no children, so it could not contain `overlay(..)`.
                    let label = text("word")
                        .align_self(Align::Start)
                        .height(20.0)
                        .test_id("word")
                        .on_click(move || open.set(true));
                    Overlay::popover()
                        .placement(Placement::BottomStart)
                        .dismiss_on_outside_press(false)
                        .attach(label, open, |_| panel("menu", 120.0, 40.0))
                },
            ))
    });
    app.click(test_id("word"));
    let (word, menu) = (bounds(&app, "word"), bounds(&app, "menu"));
    assert_eq!((menu.x, menu.y), (word.x, word.y + word.height + 4.0));
    app.click(test_id("remove"));
    app.advance(500);
    assert!(gone(&app, "menu"));
}
