//! The completion popup through real events.

mod common;

use common::*;
use mara_reactive::{Scope, Signal};
use mara_testing::{Rect, Role, TestApp, role, role_name};
use mara_ui::{Styled, column};
use mara_widgets::{
    Document, Suggestion, SuggestionReply, Suggestions, TextObject, rich_text_area, text_area,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;

const PEOPLE: [&str; 12] = [
    "Alex", "Bo", "Cleo", "Dana", "Eli", "Femi", "Gale", "Hana", "Ira", "Jo", "Sam", "Sasha",
];

fn people(query: &str) -> Vec<Suggestion> {
    PEOPLE
        .iter()
        .enumerate()
        .filter(|(_, name)| name.to_lowercase().starts_with(&query.to_lowercase()))
        .map(|(id, name)| {
            Suggestion::new(*name)
                .detail("here")
                .object(TextObject::new(1, id as u64, format!("@{name}")))
        })
        .collect()
}

type Replies = Rc<RefCell<Vec<SuggestionReply>>>;

#[derive(Clone, Copy)]
struct State {
    draft: Signal<Document>,
    submitted: Signal<Vec<String>>,
}

/// A composer low in the window, with people after `@`, commands after `/` at the start and
/// slow channels after `#`.
fn composer(top: f32, replies: Replies) -> Mounted<State> {
    mount_with(TestApp::builder().size(420.0, 480.0), move |cx: Scope| {
        let s = State {
            draft: cx.signal(Document::default()),
            submitted: cx.signal(Vec::new()),
        };
        let replies = replies.clone();
        let view = column().padding_top(top).width(340.0).child(
            rich_text_area(s.draft)
                .rows(1, 4)
                .submit_on_enter(true)
                .on_submit(move |v| s.submitted.update(|all| all.push(v.to_owned())))
                .completion('@', people)
                .completion_at_start('/', |query| {
                    ["shrug", "away"]
                        .iter()
                        .filter(|c| c.starts_with(query))
                        .map(|c| Suggestion::new(format!("/{c}")))
                        .collect::<Vec<_>>()
                })
                .completion('#', move |_| {
                    let replies = replies.clone();
                    Suggestions::later(move |reply| replies.borrow_mut().push(reply))
                }),
        );
        (s, view)
    })
}

fn setup() -> (Mounted<State>, Replies) {
    let replies = Replies::default();
    let mut m = composer(300.0, replies.clone());
    focus(&mut m.app);
    (m, replies)
}

fn field(app: &TestApp) -> Rect {
    let id = app.find(role(Role::TextInput)).expect("field");
    app.ui().bounds(id).expect("laid out")
}

fn focus(app: &mut TestApp) {
    let b = field(app);
    app.click_at(b.right() - 4.0, b.bottom() - 4.0);
}

fn popup(app: &TestApp) -> Option<Rect> {
    let id = app.find(role(Role::ListBox))?;
    app.ui().bounds(id)
}

fn options(app: &TestApp) -> Vec<String> {
    app.find_all(role(Role::ListOption))
        .into_iter()
        .map(|id| {
            app.ui()
                .aria_label(id)
                .map(|l| l.to_string())
                .unwrap_or_default()
        })
        .collect()
}

fn highlighted(app: &TestApp) -> Option<String> {
    app.find_all(role(Role::ListOption))
        .into_iter()
        .find(|&id| value(app, id) == "highlighted")
        .and_then(|id| app.ui().aria_label(id))
        .map(|l| l.to_string())
}

fn plain(m: &Mounted<State>) -> String {
    m.state.draft.with_untracked(Document::plain_text)
}

#[test]
fn typing_after_a_sign_filters_and_enter_inserts_the_object() {
    let (mut m, _) = setup();
    m.app.type_text("hi ");
    assert!(popup(&m.app).is_none());
    m.app.type_text("@");
    settle(&mut m.app);
    assert_eq!(options(&m.app)[..2], ["Alex", "Bo"]);
    m.app.type_text("sa");
    assert_eq!(options(&m.app), ["Sam", "Sasha"]);
    assert_eq!(highlighted(&m.app).as_deref(), Some("Sam"));
    let above = popup(&m.app).expect("open");
    assert!(
        above.bottom() <= field(&m.app).y - 5.5 && above.y >= 0.0,
        "popup did not leave popover gap above field: {above:?} {:?}",
        field(&m.app)
    );
    m.app.key("Down");
    assert_eq!(highlighted(&m.app).as_deref(), Some("Sasha"));
    m.app.key("Down");
    assert_eq!(highlighted(&m.app).as_deref(), Some("Sam"), "wraps");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(plain(&m), "hi @Sam ");
    assert_eq!(m.state.draft.with_untracked(|d| d.objects().count()), 1);
    assert!(popup(&m.app).is_none());
    assert!(m.state.submitted.get_untracked().is_empty(), "Enter chose");
    m.app.type_text("there");
    m.app.key("Enter");
    assert_eq!(m.state.submitted.get_untracked(), ["hi @Sam there"]);
    // Once the caret stops blinking, the app sleeps.
    m.app.advance(11_000);
    m.app.assert_idle();
}

#[test]
fn one_undo_takes_a_choice_back_and_tab_chooses_too() {
    let (mut m, _) = setup();
    m.app.type_text("@bo");
    m.app.key("Tab");
    assert_eq!(plain(&m), "@Bo ");
    m.app.key("Ctrl+Z");
    assert_eq!(plain(&m), "@bo");
    assert_eq!(options(&m.app), ["Bo"], "back where the choice was made");
}

#[test]
fn escape_closes_it_for_this_sign_only() {
    let (mut m, _) = setup();
    m.app.type_text("@s");
    assert!(popup(&m.app).is_some());
    m.app.key("Escape");
    settle(&mut m.app);
    assert!(popup(&m.app).is_none());
    m.app.type_text("a");
    assert!(popup(&m.app).is_none(), "stays closed");
    m.app.type_text(" @e");
    assert_eq!(options(&m.app), ["Eli"]);
}

#[test]
fn no_matches_no_popup_and_keys_work_as_usual() {
    let (mut m, _) = setup();
    m.app.type_text("@zz");
    settle(&mut m.app);
    assert!(popup(&m.app).is_none());
    m.app.key("Enter");
    assert_eq!(m.state.submitted.get_untracked(), ["@zz"]);
}

#[test]
fn a_click_chooses_and_the_field_keeps_the_focus() {
    let (mut m, _) = setup();
    m.app.type_text("@s");
    settle(&mut m.app);
    m.app.click(role_name(Role::ListOption, "Sasha"));
    assert_eq!(plain(&m), "@Sasha ");
    m.app.type_text("!");
    assert_eq!(plain(&m), "@Sasha !");
}

#[test]
fn leaving_the_field_or_the_word_closes_it() {
    let (mut m, _) = setup();
    m.app.type_text("@s");
    m.app.key("Left");
    m.app.key("Left");
    settle(&mut m.app);
    assert!(popup(&m.app).is_none(), "the caret left the word");
    m.app.key("End");
    assert!(popup(&m.app).is_some());
    m.app.click_at(5.0, 5.0);
    settle(&mut m.app);
    assert!(popup(&m.app).is_none(), "a press elsewhere");
}

#[test]
fn commands_only_at_the_start() {
    let (mut m, _) = setup();
    m.app.type_text("a /s");
    assert!(popup(&m.app).is_none());
    m.app.key("Ctrl+A");
    m.app.type_text("/s");
    assert_eq!(options(&m.app), ["/shrug"]);
    m.app.key("Enter");
    assert_eq!(plain(&m), "/shrug ");
}

#[test]
fn a_late_answer_for_an_old_query_is_dropped() {
    let (mut m, replies) = setup();
    m.app.type_text("#g");
    assert!(popup(&m.app).is_none(), "nothing to show yet");
    m.app.type_text("e");
    let mut all = replies.borrow_mut().split_off(0);
    assert_eq!(all.len(), 3, "asked for '', 'g' and 'ge'");
    let newest = all.pop().expect("newest");
    let older = all.pop().expect("older");
    // The newest answers from another thread, then an older one arrives late.
    let (done, wait) = mpsc::channel();
    std::thread::spawn(move || {
        newest.send(vec![Suggestion::new("general")]);
        older.send(vec![Suggestion::new("stale")]);
        done.send(())
    });
    wait.recv().expect("the thread answered");
    settle(&mut m.app);
    assert_eq!(options(&m.app), ["general"]);
    // While the next query is pending, the list keeps what it had.
    m.app.type_text("n");
    assert_eq!(options(&m.app), ["general"]);
    let next = replies.borrow_mut().pop().expect("asked again");
    next.send(Vec::new());
    settle(&mut m.app);
    assert!(popup(&m.app).is_none());
}

#[test]
fn input_methods_keep_their_keys_and_commit_into_the_query() {
    let (mut m, _) = setup();
    m.app.type_text("@");
    m.app.ime_preedit("sa", Some(2..2));
    m.app.key("Enter");
    assert_eq!(plain(&m), "@", "Enter belongs to the input method");
    m.app.ime_commit("sa");
    assert_eq!(options(&m.app), ["Sam", "Sasha"]);
}

#[test]
fn it_opens_below_near_the_top_and_beside_right_to_left_text() {
    let replies = Replies::default();
    let mut m = composer(0.0, replies);
    focus(&mut m.app);
    m.app.type_text("שלום @s");
    settle(&mut m.app);
    let below = popup(&m.app).expect("open");
    let inside = field(&m.app);
    assert!(
        below.y >= inside.bottom() + 5.5,
        "popup did not leave popover gap below field: {below:?} {inside:?}"
    );
    assert!(below.x >= 0.0 && below.right() <= 420.0, "{below:?}");
    m.app.key("Enter");
    assert_eq!(plain(&m), "שלום @Sam ");
}

#[test]
fn a_plain_field_completes_with_text() {
    let mut m = mount(|cx| {
        let draft = cx.signal(String::new());
        let view = column()
            .padding_top(150.0)
            .width(260.0)
            .child(text_area(draft).rows(1, 2).completion('@', people));
        (draft, view)
    });
    let b = field(&m.app);
    m.app.click_at(b.right() - 4.0, b.bottom() - 4.0);
    m.app.type_text("@ja");
    settle(&mut m.app);
    assert!(popup(&m.app).is_none());
    m.app.key("Ctrl+A");
    m.app.type_text("@sa");
    m.app.key("Enter");
    assert_eq!(m.state.get_untracked(), "@Sam ");
}

#[test]
fn a_long_list_mounts_only_the_rows_in_view() {
    let mut m = mount(|cx| {
        let draft = cx.signal(String::new());
        let view = column()
            .padding_top(150.0)
            .width(260.0)
            .child(text_area(draft).completion('@', |_| {
                (0..10_000)
                    .map(|n| Suggestion::new(format!("Person {n}")))
                    .collect::<Vec<_>>()
            }));
        (draft, view)
    });
    let b = field(&m.app);
    m.app.click_at(b.right() - 4.0, b.bottom() - 4.0);
    m.app.type_text("@");
    settle(&mut m.app);
    assert!(options(&m.app).len() < 40, "{}", options(&m.app).len());
    // Up from the first goes to the last, which scrolls into view.
    m.app.key("Up");
    settle(&mut m.app);
    assert_eq!(highlighted(&m.app).as_deref(), Some("Person 9999"));
    m.app.key("Enter");
    assert_eq!(m.state.get_untracked(), "Person 9999 ");
}

#[test]
fn choosing_with_the_pointer_keeps_what_is_being_composed() {
    let (mut m, _) = setup();
    m.app.type_text("@s");
    settle(&mut m.app);
    m.app.ime_preedit("にほん", Some(9..9));
    m.app.click(role_name(Role::ListOption, "Sasha"));
    assert_eq!(plain(&m), "@Sasha にほん");
}

#[test]
fn popup_is_owned_by_field_and_active_option_is_announced() {
    let (mut m, _) = setup();
    m.app.type_text("@s");
    settle(&mut m.app);

    let tree = m.app.ui().access_tree();
    let input = tree
        .iter()
        .find(|n| n.role == mara_ui::AccessRole::Widget(Role::TextInput))
        .expect("composer field");
    let listbox = tree
        .iter()
        .find(|n| n.role == mara_ui::AccessRole::Widget(Role::ListBox))
        .expect("suggestions list box");
    assert_eq!(input.controls, Some(listbox.id));
    let first_id = input.active_descendant.expect("active option on field");
    assert_eq!(listbox.active_descendant, Some(first_id));
    assert!(tree.get(first_id).expect("first option").state.selected);
    assert_eq!(tree.get(first_id).unwrap().name.as_str(), "Sam");

    m.app.key("Down");
    settle(&mut m.app);
    let tree = m.app.ui().access_tree();
    let input = tree
        .iter()
        .find(|n| n.role == mara_ui::AccessRole::Widget(Role::TextInput))
        .expect("composer field");
    let next_id = input.active_descendant.expect("updated active option");
    assert_ne!(next_id, first_id);
    assert!(tree.get(next_id).expect("second option").state.selected);
    assert_eq!(tree.get(next_id).unwrap().name.as_str(), "Sasha");
    assert!(!tree.get(first_id).unwrap().state.selected);

    m.app.key("Enter");
    settle(&mut m.app);
    let tree = m.app.ui().access_tree();
    let input = tree
        .iter()
        .find(|n| n.role == mara_ui::AccessRole::Widget(Role::TextInput))
        .expect("composer field");
    assert_eq!(input.controls, None);
    assert_eq!(input.active_descendant, None);
    assert_eq!(input.value.as_deref(), Some("@Sasha "));
}

#[test]
fn set_text_selection_maps_plain_char_indices_around_objects() {
    use mara_scene::host::{AccessActionRequest, AccessNodeAction, WindowContent};

    let (mut m, _) = setup();
    let mut doc = Document::from("Hi ");
    doc.push_object(TextObject::new(1, 0, "@Sam"));
    doc.push_str(" ok");
    m.state.draft.set(doc);
    settle(&mut m.app);

    m.app.ui_mut().set_access_active(true);
    let full = m.app.ui_mut().take_access_update(true).expect("full");
    let input = full
        .nodes
        .iter()
        .find(|n| n.role == mara_scene::host::AccessNodeRole::MultilineTextInput)
        .expect("composer");
    assert_eq!(input.value.as_deref(), Some("Hi @Sam ok"));
    assert!(input.actions.contains(&AccessNodeAction::SetTextSelection));

    // Select "ok" (plain chars 8..10, after the 3-char "Hi " and 4-char "@Sam").
    assert!(WindowContent::perform_access_action(
        m.app.ui_mut(),
        AccessActionRequest::SetTextSelection {
            target: input.id,
            anchor: 8,
            focus: 10,
        },
    ));
    settle(&mut m.app);
    let updated = m
        .app
        .ui_mut()
        .take_access_update(false)
        .expect("selection update");
    let field = updated
        .nodes
        .iter()
        .find(|n| n.id == input.id)
        .expect("updated field");
    let sel = field.text_selection.expect("selection set");
    assert_eq!((sel.anchor, sel.focus), (8, 10));
}
