//! Tabs and segments of the app's own elements keep their behaviour.

mod common;

use common::{Settled, looks, mount_with, settle, sheet, value};
use mara_reactive::{Scope, Signal};
use mara_testing::{Rect, Role, TestApp, role, role_name, test_id};
use mara_ui::{Align, Color, Element, Interactive, Prop, Styled, Transition, column, row, text};
use mara_widgets::{TabState, segmented, tabs, use_theme};
use std::cell::RefCell;
use std::time::Duration;

thread_local! {
    static SEEN: RefCell<Vec<TabState>> = const { RefCell::new(Vec::new()) };
}

const PLUM: u32 = 0x862e9c;

fn pill(state: TabState) -> Element {
    SEEN.with_borrow_mut(|s| s.push(state.clone()));
    let theme = use_theme();
    let name = state.title();
    let ring = state.clone();
    row()
        .padding((4.0, 12.0))
        .radius(12.0)
        .border_width(2.0)
        .border_color_rx(move || {
            let shown = if ring.focused() {
                Color::hex(0xd9480f)
            } else {
                Color::TRANSPARENT
            };
            mara_ui::BorderColors([shown; 4])
        })
        .color_rx(move || {
            let (on, over) = (state.selected(), state.hovered());
            theme.with(|t| {
                if on {
                    Color::WHITE
                } else if over && t.dark {
                    Color::hex(0xda9ee8)
                } else if over {
                    Color::hex(PLUM)
                } else {
                    t.colors.text
                }
            })
        })
        .child(text(name).text_wrap(false))
}

fn slab(id: &'static str) -> Element {
    column()
        .test_id(id)
        .radius(12.0)
        .bg(Color::hex(PLUM))
        .transition(Transition::new(
            [Prop::Inset, Prop::Width],
            Duration::from_millis(120),
            mara_ui::Ease::OUT,
        ))
}

#[derive(Clone, Copy)]
struct Signals {
    open: Signal<usize>,
    range: Signal<usize>,
    off: Signal<bool>,
}

fn controls(cx: Scope, replaced: bool) -> (Signals, Element) {
    let s = Signals {
        open: cx.signal(0),
        range: cx.signal(1),
        off: cx.signal(false),
    };
    let theme = use_theme();
    let mut pages = tabs(s.open)
        .tab("General", |_| text("General settings"))
        .tab("Privacy", |_| text("Privacy settings"))
        .tab("About", |_| text("About this app"));
    let mut spans = segmented(s.range, ["Day", "Week", "Month"]);
    if replaced {
        pages = pages
            .tab_view(pill)
            .indicator_view(|_| slab("tab mark"))
            .bar_view(move |bar| {
                column()
                    .padding_bottom(6.0)
                    .border_bottom_rx(move || (1.0, theme.with(|t| t.colors.text)))
                    .child(bar.gap(8.0))
            })
            .panel_view(|panel, content| {
                let from = match panel.previous() {
                    Some(before) if before > panel.index() => -16.0,
                    Some(_) => 16.0,
                    None => 0.0,
                };
                row()
                    .test_id("panel")
                    .padding(8.0)
                    .enter(move |s| s.opacity(0.0).translate(from, 0.0))
                    .child(content)
            });
        spans = spans
            .tab_view(pill)
            .indicator_view(|_| slab("range mark"))
            .bar_view(move |bar| {
                bar.padding(3.0)
                    .gap(4.0)
                    .radius(16.0)
                    .border_width(1.0)
                    .border_color_rx(move || {
                        mara_ui::BorderColors([theme.with(|t| t.colors.text); 4])
                    })
            });
    }
    let view = column()
        .gap(16.0)
        .align(Align::Start)
        .color_rx(move || theme.with(|t| t.colors.text))
        .disabled_rx(move || s.off.get())
        .child(pages)
        .child(spans);
    (s, view)
}

fn pair(replaced: bool) -> common::Mounted<Signals> {
    SEEN.with_borrow_mut(Vec::clear);
    let mut m = mount_with(TestApp::builder().size(360.0, 220.0), move |cx| {
        controls(cx, replaced)
    });
    settle(&mut m.app);
    m
}

fn told(app: &TestApp) -> Vec<(Role, Option<String>, String)> {
    [Role::TabList, Role::Tab]
        .into_iter()
        .flat_map(|r| {
            app.find_all(role(r)).into_iter().map(move |id| {
                // A themed tab is named by its text, a replaced one also says so.
                let name = (r == Role::Tab)
                    .then(|| app.ui().aria_label(id).map(|s| s.to_string()))
                    .flatten();
                (r, name, value(app, id))
            })
        })
        .collect()
}

fn bounds(app: &TestApp, id: &'static str) -> Rect {
    let node = app.find(test_id(id)).expect("present");
    app.ui().bounds(node).expect("laid out")
}

fn tab_bounds(app: &TestApp, name: &str) -> Rect {
    let node = app.find(role_name(Role::Tab, name)).expect("tab");
    app.ui().bounds(node).expect("laid out")
}

#[test]
fn keys_clicks_and_focus_are_those_of_the_themed_controls() {
    let mut runs = Vec::new();
    for replaced in [false, true] {
        let mut m = pair(replaced);
        let mut run = Vec::new();
        for step in [
            "Tab",
            "ArrowRight",
            "ArrowRight",
            "ArrowRight",
            "End",
            "Home",
            "Tab",
            "ArrowLeft",
            "click Privacy",
            "click Month",
        ] {
            match step.strip_prefix("click ") {
                Some(name) => m.app.click(name),
                None => m.app.key(step),
            }
            let focused = m.app.ui().focused().map(|id| value(&m.app, id));
            run.push((
                step,
                m.state.open.get_untracked(),
                m.state.range.get_untracked(),
                focused,
            ));
        }
        let values: Vec<String> = told(&m.app).into_iter().map(|t| t.2).collect();
        runs.push((run, values));
    }
    assert_eq!(runs[0], runs[1]);
}

#[test]
fn the_indicator_moves_to_the_selected_tab() {
    let mut m = pair(true);
    let close = |a: Rect, b: Rect| {
        // Over the tab inside its two pixel border.
        (a.x - b.x - 2.0).abs() < 1.0
            && (a.width - b.width + 4.0).abs() < 1.0
            && (a.y - b.y - 2.0).abs() < 1.0
    };
    let check = |app: &TestApp, id, name| {
        let (mark, tab) = (bounds(app, id), tab_bounds(app, name));
        assert!(close(mark, tab), "{id} {mark:?} is not over {name} {tab:?}");
    };
    check(&m.app, "tab mark", "General");
    check(&m.app, "range mark", "Week");
    m.app.click("About");
    m.app.advance(60);
    let halfway = bounds(&m.app, "tab mark").x;
    settle(&mut m.app);
    check(&m.app, "tab mark", "About");
    assert!(halfway < bounds(&m.app, "tab mark").x, "it glides");
    m.state.range.set(2);
    settle(&mut m.app);
    check(&m.app, "range mark", "Month");
    // Nothing is selected: no indicator.
    m.state.range.set(9);
    settle(&mut m.app);
    assert!(m.app.find(test_id("range mark")).is_none());
    m.app.assert_idle_after_settling();
}

#[test]
fn the_tabs_and_the_panel_read_their_state() {
    let mut m = pair(true);
    let seen = SEEN.with_borrow(Clone::clone);
    let (general, about, week) = (&seen[0], &seen[2], &seen[4]);
    assert!(general.selected() && week.selected() && !about.selected());
    assert_eq!((about.index(), about.title().as_str()), (2, "About"));
    m.app.hover("About");
    assert!(about.hovered() && !general.hovered());
    m.app.click("About");
    assert!(about.selected() && !about.focused());
    m.app.key("ArrowLeft");
    assert!(seen[1].focused() && seen[1].selected() && !about.focused());
    assert!(m.app.find(test_id("panel")).is_some());
    assert!(m.app.find("Privacy settings").is_some());
    m.state.off.set(true);
    settle(&mut m.app);
    assert!(general.disabled() && week.disabled());
    m.app.click("General");
    assert_eq!(m.state.open.get_untracked(), 1);
    m.app.assert_idle_after_settling();
}

#[test]
fn tabs_of_the_apps_own_parts() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(300.0, 180.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            |cx| controls(cx, true),
        );
        m.theme.set(theme);
        m.app.render();
        m.app.key("Tab");
        m.app.key("ArrowRight");
        m.app.hover("About");
        sheet(&mut m.app, &format!("tabs_own_{name}"));
        m.app.snapshot(&format!("tabs_own_{name}"));
    }
}
