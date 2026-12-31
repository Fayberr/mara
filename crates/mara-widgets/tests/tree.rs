//! Trees: what is mounted, opening and closing, loading, selection, keys,
//! dragging and accessibility.

mod common;

use common::{Settled, mount_with, mouse, settle};
use mara_reactive::Signal;
use mara_testing::{NodeId, Role, TestApp, role, role_name, test_id};
use mara_types::{
    Modifiers, Point, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType,
    WindowEvent,
};
use mara_ui::{AccessNode, AccessRole, IntoElement, Rect, Styled};
use mara_widgets::{DropPlace, SelectMode, Tree, TreeData, tree, tree_data};
use std::collections::HashSet;

#[derive(Clone, Copy)]
struct State {
    data: TreeData<String, String>,
    selected: Signal<HashSet<String>>,
    opened: Signal<Vec<String>>,
    asked: Signal<Vec<String>>,
    moved: Signal<Vec<(String, String, DropPlace)>>,
}

fn key(name: &str) -> String {
    name.to_string()
}

fn state(cx: mara_reactive::Scope) -> State {
    State {
        data: tree_data(cx, |name: &String| name.clone()),
        selected: cx.signal(HashSet::new()),
        opened: cx.signal(Vec::new()),
        asked: cx.signal(Vec::new()),
        moved: cx.signal(Vec::new()),
    }
}

/// apples/{gala,fuji}, pears/{bosc}, later (unloaded), zucchini.
fn fruit(data: TreeData<String, String>) {
    data.add(None, key("apples"));
    data.extend(Some(&key("apples")), [key("gala"), key("fuji")]);
    data.add(None, key("pears"));
    data.add(Some(&key("pears")), key("bosc"));
    data.add_later(None, key("later"));
    data.add(None, key("zucchini"));
}

fn view(s: State) -> Tree<String, String> {
    tree(s.data, String::clone)
        .select_mode(SelectMode::Multiple)
        .selection(s.selected)
        .on_activate(move |name| s.opened.update(|o| o.push(name)))
        .on_load(move |name| s.asked.update(|a| a.push(name)))
        .on_move(move |source: String, target: String, place| {
            s.data.move_to(&source, &target, place);
            s.moved.update(|m| m.push((source, target, place)));
        })
}

fn app_with(fill: impl Fn(TreeData<String, String>) + 'static) -> common::Mounted<State> {
    let mut m = mount_with(TestApp::builder().size(340.0, 340.0), move |cx| {
        let s = state(cx);
        fill(s.data);
        (s, view(s).height(282.0).into_element())
    });
    m.app.render();
    m
}

fn app() -> common::Mounted<State> {
    app_with(fruit)
}

/// The names of the rows in the order they are shown.
fn rows(app: &TestApp) -> Vec<String> {
    let tree = app.ui().access_tree();
    let mut found: Vec<&AccessNode> = tree
        .iter()
        .filter(|n| n.role == AccessRole::Widget(Role::TreeItem))
        .collect();
    found.sort_by(|a, b| a.bounds.y.total_cmp(&b.bounds.y));
    found.iter().map(|n| n.name.to_string()).collect()
}

fn item(app: &TestApp, name: &str) -> AccessNode {
    let id = app.find(role_name(Role::TreeItem, name)).expect("a row");
    app.ui()
        .access_tree()
        .iter()
        .find(|n| n.id == id)
        .expect("in the tree")
        .clone()
}

fn bounds(app: &TestApp, name: &str) -> Rect {
    item(app, name).bounds
}

/// The middle of the open button of a row, at `depth`.
fn toggle(app: &TestApp, name: &str, depth: f32) -> (f32, f32) {
    let r = bounds(app, name);
    (r.x + 4.0 + 16.0 * depth + 8.0, r.y + r.height / 2.0)
}

fn selection(s: State) -> Vec<String> {
    let mut keys: Vec<String> = s.selected.get().into_iter().collect();
    keys.sort_unstable();
    keys
}

fn click_holding(app: &mut TestApp, name: &str, control: bool, shift: bool) {
    let r = bounds(app, name);
    let at = Point::new(r.x + 100.0, r.y + r.height / 2.0);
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

fn click(app: &mut TestApp, name: &str) {
    click_holding(app, name, false, false);
}

/// The row the keyboard is on.
fn cursor(app: &TestApp) -> String {
    let tree = app.ui().access_tree();
    let list = tree
        .iter()
        .find(|n| n.role == AccessRole::Widget(Role::Tree))
        .expect("the tree");
    let active: Option<NodeId> = list.active_descendant;
    tree.iter()
        .find(|n| Some(n.id) == active)
        .map(|n| n.name.to_string())
        .unwrap_or_default()
}

#[test]
fn only_the_rows_in_view_exist_however_many_nodes_there_are() {
    let mut m = app_with(|data| {
        data.extend(None, (0..1000).map(|i| format!("folder {i}")));
        for i in 0..1000 {
            let parent = format!("folder {i}");
            data.extend(Some(&parent), (0..99).map(|j| format!("file {i}.{j}")));
            data.open(&parent);
        }
    });
    assert_eq!(m.state.data.len(), 100_000);
    let shown = rows(&m.app);
    assert!(shown.len() >= 10 && shown.len() < 30, "{}", shown.len());
    assert_eq!(shown[0], "folder 0");
    click(&mut m.app, "folder 0");
    m.app.key("End");
    settle(&mut m.app);
    assert_eq!(cursor(&m.app), "file 999.98");
    assert!(rows(&m.app).len() < 30);
    m.app.key("Home");
    settle(&mut m.app);
    assert_eq!(cursor(&m.app), "folder 0");
}

#[test]
fn the_arrow_opens_and_closes_without_selecting() {
    let mut m = app();
    assert_eq!(rows(&m.app), ["apples", "pears", "later", "zucchini"]);
    let (x, y) = toggle(&m.app, "apples", 0.0);
    m.app.click_at(x, y);
    assert_eq!(
        rows(&m.app),
        ["apples", "gala", "fuji", "pears", "later", "zucchini"]
    );
    assert!(selection(m.state).is_empty());
    assert!(m.state.data.is_open(&key("apples")));
    // Twice in a row opens and closes, and activates nothing.
    let (x, y) = toggle(&m.app, "apples", 0.0);
    m.app.click_at(x, y);
    assert_eq!(rows(&m.app), ["apples", "pears", "later", "zucchini"]);
    assert!(m.state.opened.get().is_empty());
}

#[test]
fn left_and_right_open_close_and_move_between_parent_and_child() {
    let mut m = app();
    click(&mut m.app, "apples");
    m.app.key("Right");
    assert_eq!(rows(&m.app)[1], "gala");
    assert_eq!(cursor(&m.app), "apples");
    m.app.key("Right");
    assert_eq!(cursor(&m.app), "gala");
    assert_eq!(selection(m.state), ["gala"]);
    // Nothing to open on a leaf.
    m.app.key("Right");
    assert_eq!(cursor(&m.app), "gala");
    m.app.key("Down");
    m.app.key("Left");
    assert_eq!(cursor(&m.app), "apples");
    assert_eq!(selection(m.state), ["apples"]);
    m.app.key("Left");
    assert_eq!(rows(&m.app)[1], "pears");
    // A closed root has nowhere to go.
    m.app.key("Left");
    assert_eq!(cursor(&m.app), "apples");
}

#[test]
fn children_are_asked_for_once_and_a_row_waits_for_them() {
    let mut m = app();
    assert!(m.state.asked.get().is_empty());
    click(&mut m.app, "later");
    m.app.key("Right");
    m.app.render();
    assert_eq!(m.state.asked.get(), ["later"]);
    assert!(m.app.find(role_name(Role::Status, "Loading")).is_some());
    assert_eq!(item(&m.app, "later").detail.expanded, Some(true));
    // Arrows step over the waiting row.
    m.app.key("Down");
    assert_eq!(cursor(&m.app), "zucchini");
    m.app.key("Up");
    assert_eq!(cursor(&m.app), "later");
    m.app.key("Right");
    assert_eq!(cursor(&m.app), "later");
    m.app.key("Left");
    m.app.key("Right");
    assert_eq!(m.state.asked.get(), ["later"]);
    m.state.data.load(&key("later"), [key("kiwi")]);
    m.app.render();
    assert!(m.app.find(role(Role::Status)).is_none());
    m.app.key("Right");
    assert_eq!(cursor(&m.app), "kiwi");
    m.app.assert_idle_after_settling();
}

#[test]
fn closing_over_the_cursor_moves_it_to_the_closed_node() {
    let mut m = app();
    m.state.data.open(&key("apples"));
    m.app.render();
    click(&mut m.app, "fuji");
    m.state.data.close(&key("apples"));
    m.app.render();
    assert_eq!(cursor(&m.app), "apples");
    // The selection is the app's; hidden rows stay in it.
    assert_eq!(selection(m.state), ["fuji"]);
    m.app.key("Down");
    assert_eq!(cursor(&m.app), "pears");
    m.state.data.remove(&key("pears"));
    m.app.render();
    assert_eq!(cursor(&m.app), "later");
}

#[test]
fn ranges_and_toggling_work_across_levels() {
    let mut m = app();
    m.state.data.open(&key("apples"));
    m.app.render();
    click(&mut m.app, "gala");
    click_holding(&mut m.app, "pears", false, true);
    assert_eq!(selection(m.state), ["fuji", "gala", "pears"]);
    click_holding(&mut m.app, "fuji", true, false);
    assert_eq!(selection(m.state), ["gala", "pears"]);
    m.app.key("Ctrl+A");
    assert_eq!(selection(m.state).len(), 6);
    click(&mut m.app, "apples");
    m.app.key("Shift+Down");
    m.app.key("Shift+Down");
    assert_eq!(selection(m.state), ["apples", "fuji", "gala"]);
    m.app.key("Enter");
    assert_eq!(m.state.opened.get(), ["fuji"]);
}

#[test]
fn a_double_click_opens_a_node_and_activates_it() {
    let mut m = app();
    m.app.double_click(role_name(Role::TreeItem, "pears"));
    assert_eq!(rows(&m.app)[2], "bosc");
    assert_eq!(m.state.opened.get(), ["pears"]);
}

#[test]
fn typing_jumps_to_a_name_that_is_shown() {
    let mut m = app();
    click(&mut m.app, "apples");
    m.app.type_text("z");
    assert_eq!(cursor(&m.app), "zucchini");
    m.app.advance(1000);
    m.app.type_text("pe");
    assert_eq!(cursor(&m.app), "pears");
    // Children of closed nodes are not found.
    m.app.advance(1000);
    m.app.type_text("bo");
    assert_eq!(cursor(&m.app), "pears");
}

#[test]
fn a_screen_reader_hears_levels_places_and_what_is_open() {
    let mut m = app();
    m.state.data.open(&key("apples"));
    m.app.render();
    let apples = item(&m.app, "apples");
    assert_eq!(apples.detail.level, Some(1));
    assert_eq!(apples.detail.expanded, Some(true));
    assert_eq!(
        (apples.position_in_set, apples.size_of_set),
        (Some(1), Some(4))
    );
    let fuji = item(&m.app, "fuji");
    assert_eq!(fuji.detail.level, Some(2));
    assert_eq!(fuji.detail.expanded, None);
    assert_eq!((fuji.position_in_set, fuji.size_of_set), (Some(2), Some(2)));
    click(&mut m.app, "fuji");
    assert!(item(&m.app, "fuji").state.selected);
    assert_eq!(cursor(&m.app), "fuji");
}

/// Drags the row `from` to a height within the row `to`: 0 its top, 1 its
/// bottom.
fn drag(app: &mut TestApp, from: &str, to: &str, part: f32) {
    let (a, b) = (bounds(app, from), bounds(app, to));
    app.drag(
        Point::new(a.x + 100.0, a.y + a.height / 2.0),
        Point::new(b.x + 100.0, b.y + b.height * part),
    );
    app.render();
}

#[test]
fn dragging_moves_a_node_before_into_or_after_another() {
    let mut m = app();
    drag(&mut m.app, "zucchini", "apples", 0.1);
    assert_eq!(rows(&m.app), ["zucchini", "apples", "pears", "later"]);
    drag(&mut m.app, "zucchini", "pears", 0.9);
    assert_eq!(rows(&m.app), ["apples", "pears", "zucchini", "later"]);
    drag(&mut m.app, "zucchini", "pears", 0.5);
    assert_eq!(rows(&m.app), ["apples", "pears", "later"]);
    assert_eq!(m.state.data.parent(&key("zucchini")), Some(key("pears")));
    let places: Vec<DropPlace> = m.state.moved.get().iter().map(|m| m.2).collect();
    assert_eq!(
        places,
        [DropPlace::Before, DropPlace::After, DropPlace::Into]
    );
}

#[test]
fn a_node_cannot_be_dropped_into_itself_and_escape_takes_the_drag_back() {
    let mut m = app();
    m.state.data.open(&key("apples"));
    m.app.render();
    drag(&mut m.app, "apples", "fuji", 0.5);
    assert!(m.state.moved.get().is_empty());
    let (a, b) = (bounds(&m.app, "zucchini"), bounds(&m.app, "apples"));
    mouse(&mut m.app, PointerEventKind::Move, a.x + 100.0, a.y + 14.0);
    mouse(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        a.x + 100.0,
        a.y + 14.0,
    );
    mouse(&mut m.app, PointerEventKind::Move, b.x + 100.0, b.y + 3.0);
    m.app.key("Escape");
    mouse(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        b.x + 100.0,
        b.y + 3.0,
    );
    assert!(m.state.moved.get().is_empty());
}

#[test]
fn resting_on_a_closed_node_while_dragging_opens_it() {
    let mut m = app();
    let (a, b) = (bounds(&m.app, "zucchini"), bounds(&m.app, "pears"));
    mouse(&mut m.app, PointerEventKind::Move, a.x + 100.0, a.y + 14.0);
    mouse(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        a.x + 100.0,
        a.y + 14.0,
    );
    mouse(&mut m.app, PointerEventKind::Move, b.x + 100.0, b.y + 14.0);
    m.app.advance(400);
    assert!(!m.state.data.is_open(&key("pears")));
    m.app.advance(600);
    assert!(m.state.data.is_open(&key("pears")));
    mouse(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        b.x + 100.0,
        b.y + 14.0,
    );
}

#[test]
fn the_list_scrolls_while_a_drag_rests_at_its_edge() {
    let mut m = app_with(|data| {
        data.extend(None, (0..200).map(|i| format!("row {i}")));
    });
    let a = bounds(&m.app, "row 0");
    mouse(&mut m.app, PointerEventKind::Move, a.x + 100.0, a.y + 14.0);
    mouse(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        a.x + 100.0,
        a.y + 14.0,
    );
    mouse(&mut m.app, PointerEventKind::Move, a.x + 100.0, 299.0);
    m.app.advance(1000);
    assert!(
        m.app.find(role_name(Role::TreeItem, "row 0")).is_none(),
        "scrolled away"
    );
    // The drag goes on although its row is gone.
    mouse(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        a.x + 100.0,
        299.0,
    );
    assert_eq!(m.state.moved.get().len(), 1);
    m.app.assert_idle_after_settling();
}

#[test]
fn an_item_change_redraws_its_row_and_an_empty_tree_says_so() {
    #[derive(Clone, PartialEq)]
    struct File {
        id: u32,
        size: u32,
    }
    let mut m = mount_with(TestApp::builder().size(340.0, 340.0), |cx| {
        let data = tree_data(cx, |f: &File| f.id);
        let view = tree(data, |f: &File| format!("{} is {} kB", f.id, f.size))
            .height(200.0)
            .into_element();
        (data, view)
    });
    assert!(m.app.find("Nothing here").is_some());
    m.state.add(None, File { id: 7, size: 1 });
    m.app.render();
    assert!(m.app.find("Nothing here").is_none());
    m.state.update(&7, |f| f.size = 2);
    m.app.render();
    assert!(m.app.find("7 is 2 kB").is_some());
    m.app.assert_idle_after_settling();
}

#[test]
fn a_whole_tree_of_parts_can_be_the_apps_own() {
    use mara_ui::{Styled as _, column, text, text_rx};
    let mut m = mount_with(TestApp::builder().size(340.0, 340.0), |cx| {
        let data = tree_data(cx, |name: &String| name.clone());
        fruit(data);
        let view = tree(data, String::clone)
            .item_view(|_, name: Signal<String>| text_rx(move || name.get().to_uppercase()))
            .row_view(|row, parts| {
                mara_ui::row()
                    .child(parts)
                    .child(text_rx(move || format!("d{}", row.depth())))
            })
            .toggle_view(|row| text_rx(move || if row.open() { "-" } else { "+" }).test_id("t"))
            .guide_view(|| column().test_id("guide"))
            .waiting_view(|| text("hold on"))
            .height(282.0)
            .into_element();
        (data, view)
    });
    assert!(m.app.find("APPLES").is_some());
    assert_eq!(m.app.find_all(test_id("t")).len(), 3);
    m.state.open(&key("later"));
    m.state.open(&key("apples"));
    m.app.render();
    assert!(m.app.find("hold on").is_some());
    assert!(!m.app.find_all("d1").is_empty());
    assert!(!m.app.find_all(test_id("guide")).is_empty());
}

#[test]
fn rtl_tree_arrows_move_toward_children_and_back_to_parents() {
    use mara_ui::Direction;

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(340.0, 340.0), move |cx| {
            let s = state(cx);
            fruit(s.data);
            let dir = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            (s, view(s).height(282.0).direction(dir).into_element())
        });
        click(&mut m.app, "apples");
        let (open, close) = if rtl {
            ("Left", "Right")
        } else {
            ("Right", "Left")
        };
        m.app.key(open);
        m.app.key(open);
        assert_eq!(cursor(&m.app), "gala");
        let parent = m
            .app
            .ui()
            .bounds(m.app.find("apples").expect("parent label"))
            .expect("parent");
        let child = m
            .app
            .ui()
            .bounds(m.app.find("gala").expect("child label"))
            .expect("child");
        if rtl {
            assert!(child.right() < parent.right(), "{child:?} {parent:?}");
        } else {
            assert!(child.x > parent.x, "{child:?} {parent:?}");
        }
        m.app.key(close);
        assert_eq!(cursor(&m.app), "apples");
        m.app.key(close);
        assert!(m.app.find("gala").is_none());
    }
}
