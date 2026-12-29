//! The rich message field through real events: objects as elements that the caret,
//! deletion, the clipboard, the pointer and input methods treat as one letter.

mod common;

use common::*;
use mara_reactive::{Scope, Signal};
use mara_testing::{Point, Query, Rect, Role, TestApp, role};
use mara_ui::{Interactive, Key, Styled, column, row};
use mara_widgets::{Document, TextObject, rich_text_area, text_area};

#[derive(Clone, Copy)]
struct State {
    draft: Signal<Document>,
    other: Signal<Document>,
    plain: Signal<String>,
    submitted: Signal<Vec<String>>,
}

fn sam() -> TextObject {
    TextObject::new(1, 7, "@Sam")
}

fn greeting() -> Document {
    let mut d = Document::from("Hi ");
    d.push_object(sam());
    d.push_str(" there");
    d
}

fn state(cx: Scope, draft: Document) -> State {
    State {
        draft: cx.signal(draft),
        other: cx.signal(Document::default()),
        plain: cx.signal(String::new()),
        submitted: cx.signal(Vec::new()),
    }
}

/// Three fields: rich, rich and plain.
fn fields(draft: Document) -> Mounted<State> {
    mount(move |cx| {
        let s = state(cx, draft.clone());
        let view = column()
            .width(260.0)
            .gap(8.0)
            .child(
                rich_text_area(s.draft)
                    .rows(1, 3)
                    .submit_on_enter(true)
                    .on_submit(move |v| s.submitted.update(|all| all.push(v.to_owned()))),
            )
            .child(rich_text_area(s.other).rows(1, 3))
            .child(text_area(s.plain).rows(1, 3));
        (s, view)
    })
}

fn field(app: &TestApp, n: usize) -> Rect {
    let id = app.find_all(role(Role::TextInput))[n];
    app.ui().bounds(id).expect("laid out")
}

fn focus(app: &mut TestApp, n: usize) {
    let b = field(app, n);
    app.click_at(b.right() - 4.0, b.bottom() - 4.0);
}

fn pill(app: &TestApp) -> Rect {
    let id = app.find(Query::text("@Sam")).expect("the mention is shown");
    app.ui().bounds(id).expect("laid out")
}

fn plain(document: Signal<Document>) -> String {
    document.with_untracked(Document::plain_text)
}

#[test]
fn an_object_shows_as_an_element_inside_the_line() {
    let m = fields(greeting());
    let inside = field(&m.app, 0);
    let pill = pill(&m.app);
    assert!(
        inside.contains(pill.center()) && pill.x > inside.x + 20.0,
        "{pill:?} in {inside:?}"
    );
    // One line: the pill does not make the field taller than plain text would.
    let other = field(&m.app, 1);
    assert_eq!(inside.height, other.height);
    // Assistive tools read the plain form.
    let id = m.app.find_all(role(Role::TextInput))[0];
    assert_eq!(value(&m.app, id), "Hi @Sam there");
}

#[test]
fn caret_and_deletion_take_an_object_whole() {
    let mut m = fields(greeting());
    let s = m.state;
    focus(&mut m.app, 0);
    m.app.key("Home");
    for _ in 0..4 {
        m.app.key("Right");
    }
    m.app.type_text("!");
    assert_eq!(plain(s.draft), "Hi @Sam! there");
    m.app.key("Backspace");
    m.app.key("Backspace");
    assert_eq!(plain(s.draft), "Hi  there");
    assert!(
        m.app.find(Query::text("@Sam")).is_none(),
        "the element goes too"
    );
    // Consecutive backspaces undo together, as in plain text.
    m.app.key("Ctrl+Z");
    assert_eq!(plain(s.draft), "Hi @Sam! there");
    assert!(
        m.app.find(Query::text("@Sam")).is_some(),
        "undo brings it back"
    );
    assert_eq!(s.draft.with_untracked(|d| d.objects().count()), 1);
}

#[test]
fn an_object_copies_as_text_and_pastes_back_as_itself() {
    let mut m = fields(greeting());
    let s = m.state;
    focus(&mut m.app, 0);
    m.app.key("Ctrl+A");
    m.app.key("Ctrl+C");
    assert_eq!(m.app.clipboard(), Some("Hi @Sam there"));

    focus(&mut m.app, 1);
    m.app.paste("Hi @Sam there");
    assert_eq!(s.other.get_untracked(), s.draft.get_untracked());

    // A plain field gets the plain text.
    focus(&mut m.app, 2);
    m.app.paste("Hi @Sam there");
    assert_eq!(s.plain.get_untracked(), "Hi @Sam there");

    // The same words copied elsewhere stay words.
    s.other.set(Document::default());
    focus(&mut m.app, 1);
    m.app.paste("Hi @Sam");
    assert_eq!(s.other.with_untracked(|d| d.objects().count()), 0);

    // Cut takes it out and paste puts it back.
    focus(&mut m.app, 0);
    m.app.key("Ctrl+A");
    m.app.key("Ctrl+X");
    assert!(s.draft.with_untracked(Document::is_empty));
    m.app.paste("Hi @Sam there");
    assert_eq!(s.draft.get_untracked(), greeting());
}

#[test]
fn a_press_on_an_object_puts_the_caret_beside_it_and_a_drag_selects_it() {
    let mut m = fields(greeting());
    let s = m.state;
    let object = pill(&m.app);
    let middle = object.center().y;
    m.app.click_at(object.x + 3.0, middle);
    m.app.type_text("<");
    assert_eq!(plain(s.draft), "Hi <@Sam there");
    let object = pill(&m.app);
    m.app.click_at(object.right() - 3.0, middle);
    m.app.type_text(">");
    assert_eq!(plain(s.draft), "Hi <@Sam> there");

    s.draft.set(greeting());
    m.app.render();
    let object = pill(&m.app);
    let sample = Point::new(object.x + 2.0, object.y + 2.0);
    let before = pixel(&m.app, sample.x, sample.y);
    m.app.drag(
        Point::new(object.x - 1.0, middle),
        Point::new(object.right() + 1.0, middle),
    );
    assert!(
        differs(before, pixel(&m.app, sample.x, sample.y)),
        "a selected object is tinted"
    );
    m.app.key("Ctrl+C");
    assert_eq!(m.app.clipboard(), Some("@Sam"));
    m.app.key("Backspace");
    assert_eq!(plain(s.draft), "Hi  there");
}

#[test]
fn input_methods_compose_beside_objects() {
    let mut m = fields(greeting());
    let s = m.state;
    focus(&mut m.app, 0);
    m.app.key("Home");
    let before = pill(&m.app);
    m.app.ime_preedit("にほん", Some(0..9));
    let during = pill(&m.app);
    assert!(during.x > before.x + 20.0, "the object moves with the text");
    assert_eq!(plain(s.draft), "Hi @Sam there");
    m.app.key("Enter");
    assert!(s.submitted.get_untracked().is_empty());
    m.app.ime_commit("日本");
    assert_eq!(plain(s.draft), "日本Hi @Sam there");
    assert_eq!(
        s.draft
            .with_untracked(|d| d.objects().next().map(|(at, _)| at)),
        Some(9)
    );
    m.app.key("Enter");
    assert_eq!(s.submitted.get_untracked(), ["日本Hi @Sam there"]);
}

#[test]
fn objects_sit_in_right_to_left_text() {
    let mut d = Document::from("שלום ");
    d.push_object(sam());
    d.push_str(" לכולם");
    let mut m = fields(d);
    let s = m.state;
    let object = pill(&m.app);
    let inside = field(&m.app, 0);
    assert!(inside.contains(object.center()), "{object:?} in {inside:?}");
    // The paragraph runs from the right, so the object follows the first word leftwards.
    assert!(object.right() < inside.right() - 30.0, "{object:?}");
    focus(&mut m.app, 0);
    m.app.key("Home");
    for _ in 0..5 {
        // Left is forward here.
        m.app.key("Left");
    }
    m.app.key("Left");
    m.app.key("Backspace");
    assert_eq!(plain(s.draft), "שלום  לכולם");
}

#[test]
fn the_app_sets_and_clears_the_document() {
    let mut m = fields(Document::default());
    let s = m.state;
    assert!(m.app.find(Query::text("@Sam")).is_none());
    s.draft.set(greeting());
    m.app.render();
    assert!(m.app.find(Query::text("@Sam")).is_some());
    s.draft.set(Document::default());
    m.app.render();
    assert!(m.app.find(Query::text("@Sam")).is_none());
    assert!(m.app.diagnostics().is_empty(), "{:?}", m.app.diagnostics());
}

#[test]
fn any_element_can_show_an_object_and_tall_ones_grow_the_line() {
    let mut m = mount(|cx| {
        let s = state(cx, greeting());
        let view = column().width(260.0).child(
            rich_text_area(s.draft)
                .rows(1, 4)
                .object_view(|_| row().size(40.0).bg(mara_ui::Color::hex(0x00ff00))),
        );
        (s, view)
    });
    let grown = field(&m.app, 0).height;
    assert!(grown >= 40.0, "{grown}");
    let inside = field(&m.app, 0);
    let green = (inside.x as u32..inside.right() as u32)
        .flat_map(|x| (inside.y as u32..inside.bottom() as u32).map(move |y| (x, y)))
        .filter(|&(x, y)| m.app.pixels().rgb_at(x, y) == [0, 255, 0])
        .count();
    assert_eq!(green, 1600, "the whole element shows");
    m.state.draft.set(Document::from("plain"));
    m.app.render();
    assert!(field(&m.app, 0).height < grown);
}

#[test]
fn a_key_the_app_took_is_not_typed_into_the_field() {
    let mut m = mount(|cx| {
        let s = state(cx, Document::default());
        let view = column()
            .width(260.0)
            .child(rich_text_area(s.draft).on_key_down(move |e| {
                if e.key().is_some_and(|k| k.key == Key::ArrowUp) {
                    e.prevent_default();
                    s.draft.set(Document::from("Meet at six"));
                }
            }));
        (s, view)
    });
    focus(&mut m.app, 0);
    m.app.key("ArrowUp");
    m.app.type_text(" sharp");
    assert_eq!(plain(m.state.draft), "Meet at six sharp");
}

#[test]
fn text_the_app_puts_in_is_continued_at_its_end() {
    let mut m = fields(Document::default());
    focus(&mut m.app, 0);
    // As when a message is opened for editing.
    m.state.draft.set(Document::from("Meet at six"));
    m.app.advance(16);
    m.app.type_text(" sharp");
    assert_eq!(plain(m.state.draft), "Meet at six sharp");
}
