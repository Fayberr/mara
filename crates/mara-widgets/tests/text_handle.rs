//! Reaching a text field from code: its caret, its selection and typing there.

mod common;

use common::*;
use mara_reactive::{Scope, Signal, on_cleanup};
use mara_ui::{Element, Interactive, Styled, column, dynamic, text_rx};
use mara_widgets::{
    Document, TextHandle, TextHandleExt, TextObject, button, rich_text_area, text_area, text_input,
};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy)]
struct State {
    value: Signal<String>,
    field: TextHandle,
    changes: Signal<u32>,
}

fn line(initial: &'static str) -> Mounted<State> {
    mount(move |cx: Scope| {
        let state = State {
            value: cx.signal(initial.to_owned()),
            field: cx.text_handle(),
            changes: cx.signal(0),
        };
        let view = column()
            .width(300.0)
            .child(
                text_input(state.value)
                    .handle(state.field)
                    .max_length(20)
                    .on_change(move |_| state.changes.update(|n| *n += 1)),
            )
            .child(text_rx(move || format!("{:?}", state.field.selection())))
            .child(button("Set then insert").on_click(move || {
                state.value.set("ab".to_owned());
                state.field.set_selection(1..1);
                state.field.insert("-");
            }));
        (state, view)
    })
}

#[test]
fn text_is_inserted_at_the_caret_and_replaces_the_selection() {
    let mut m = line("Hello world");
    let s = m.state;
    // Never focused: the caret is at the end.
    assert!(s.field.insert("!"));
    assert_eq!(s.value.get_untracked(), "Hello world!");
    assert_eq!(s.changes.get_untracked(), 1);

    s.field.set_selection(5..5);
    assert!(s.field.insert(","));
    assert_eq!(s.value.get_untracked(), "Hello, world!");
    assert_eq!(s.field.selection(), 6..6);

    s.field.set_selection(7..12);
    assert!(s.field.insert("you"));
    assert_eq!(s.value.get_untracked(), "Hello, you!");
    assert_eq!(s.field.selection(), 10..10);

    // What code typed can be undone like anything else.
    s.field.focus();
    m.app.advance(16);
    m.app.key("Ctrl+Z");
    assert_eq!(s.value.get_untracked(), "Hello, world!");
}

#[test]
fn the_selection_follows_the_caret_and_stays_on_characters() {
    let mut m = line("a\u{1F389}b");
    let s = m.state;
    assert_eq!(s.field.selection(), 6..6);
    s.field.focus();
    m.app.advance(16);
    m.app.key("End");
    m.app.key("Shift+ArrowLeft");
    assert_eq!(s.field.selection(), 5..6);
    assert!(m.app.find("5..6").is_some(), "{}", m.app.tree());
    // Inside the emoji: back to its start. Past the end: the end.
    s.field.set_selection(3..99);
    assert_eq!(s.field.selection(), 1..6);
    m.app.advance(16);
    assert!(m.app.find("1..6").is_some(), "{}", m.app.tree());
}

#[test]
fn a_value_set_in_the_same_event_is_what_gets_edited() {
    let mut m = line("something long");
    m.app.click("Set then insert");
    m.app.settle();
    assert_eq!(m.state.value.get_untracked(), "a-b");
}

#[test]
fn the_length_limit_holds() {
    let m = line("123456789012345678");
    assert!(m.state.field.insert("abcdef"));
    assert_eq!(m.state.value.get_untracked(), "123456789012345678ab");
    assert!(!m.state.field.insert("x"));
}

#[test]
fn an_insert_from_on_change_is_applied_without_calling_it_again() {
    let calls = Rc::new(Cell::new(0));
    let counted = calls.clone();
    let m = mount(move |cx: Scope| {
        let value = cx.signal(String::new());
        let field = cx.text_handle();
        let calls = counted.clone();
        let view = column().child(text_area(value).handle(field).on_change(move |text| {
            calls.set(calls.get() + 1);
            if text.ends_with(":)") {
                field.insert(" ");
            }
        }));
        ((value, field), view)
    });
    let (value, field) = m.state;
    field.insert(":)");
    assert_eq!(value.get_untracked(), ":) ");
    assert_eq!(calls.get(), 1);
}

#[test]
fn a_rich_field_counts_objects_by_their_text() {
    let m = mount(|cx: Scope| {
        let mut draft = Document::from("hi ");
        draft.push_object(TextObject::new(1, 7, "@Ada"));
        draft.push_str(" there");
        let value = cx.signal(draft);
        let field = cx.text_handle();
        let view = column()
            .width(300.0)
            .child(rich_text_area(value).handle(field));
        ((value, field), view)
    });
    let (value, field) = m.state;
    assert_eq!(value.with_untracked(Document::plain_text), "hi @Ada there");
    // Inside the mention: after it.
    field.set_selection(5..5);
    assert_eq!(field.selection(), 7..7);
    assert!(field.insert_object(TextObject::new(1, 8, "@Bo")));
    assert_eq!(
        value.with_untracked(Document::plain_text),
        "hi @Ada@Bo there"
    );
    assert_eq!(value.with_untracked(|d| d.objects().count()), 2);
    assert_eq!(field.selection(), 10..10);
    field.set_selection(3..10);
    assert!(field.insert("all"));
    assert_eq!(value.with_untracked(Document::plain_text), "hi all there");
}

#[test]
fn the_handle_follows_a_field_that_is_built_again_and_lets_go_of_a_gone_one() {
    let m = mount(|cx: Scope| {
        let value = cx.signal("x".to_owned());
        let field = cx.text_handle();
        // 0 and 1 show a field, 2 shows none.
        let which = cx.signal(0);
        let gone = cx.signal(false);
        let view: Element = column().child(dynamic(move |_| match which.get() {
            2 => {
                on_cleanup(move || {
                    gone.set(true);
                });
                column()
            }
            _ => column().child(text_input(value).handle(field)),
        }));
        ((value, field, which), view)
    });
    let mut m = m;
    let (value, field, which) = m.state;
    which.set(1);
    m.app.settle();
    assert!(field.insert("y"));
    assert_eq!(value.get_untracked(), "xy");
    which.set(2);
    m.app.settle();
    assert!(!field.insert("z"));
    assert_eq!(field.selection(), 0..0);
    assert_eq!(value.get_untracked(), "xy");
}
