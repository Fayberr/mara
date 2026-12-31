//! The text editor: edits, undo, movement, pointer selection and input methods.

mod common;

use common::*;
use mara_text::{
    Constraints, Motion, OBJECT, SpanStyle, TextEditor, TextLayout, TextObject, TextSystem,
};
use mara_types::{ImeEvent, Point, SharedStr};

fn view(system: &mut TextSystem, editor: &TextEditor) -> TextLayout {
    system.layout(&editor.rich_text(), &style(16.0), Constraints::width(400.0))
}

fn typed(editor: &mut TextEditor, text: &str) {
    for c in text.chars() {
        editor.insert(&c.to_string());
    }
}

/// The middle of the grapheme starting at byte `index`.
fn over(layout: &TextLayout, index: usize) -> Point {
    let rect = layout.selection_rects(index..index + 1)[0];
    Point::new(rect.x + rect.width * 0.25, rect.center().y)
}

#[test]
fn typing_undoes_a_word_at_a_time() {
    let mut e = TextEditor::new("");
    typed(&mut e, "hello brave world");
    assert!(e.undo());
    assert_eq!(e.text(), "hello brave ");
    assert!(e.undo());
    assert_eq!(e.text(), "hello ");
    assert!(e.undo());
    assert_eq!(e.text(), "");
    assert!(!e.undo());
    assert!(e.redo() && e.redo());
    assert_eq!((e.text(), e.focus().index), ("hello brave ", 12));
    typed(&mut e, "x");
    assert!(!e.redo(), "a new edit drops what was undone");
}

#[test]
fn deleting_groups_and_moving_breaks_the_group() {
    let mut s = system();
    let mut e = TextEditor::new("abcdef");
    e.delete_backward();
    e.delete_backward();
    let l = view(&mut s, &e);
    e.move_caret(&l, Motion::Left, false);
    e.delete_backward();
    assert_eq!(e.text(), "abd");
    e.undo();
    assert_eq!(e.text(), "abcd");
    e.undo();
    assert_eq!(e.text(), "abcdef");

    e.set_selection(1, 1);
    e.delete_forward();
    e.delete_forward();
    assert_eq!(e.text(), "adef");
    e.undo();
    assert_eq!((e.text(), e.focus().index), ("abcdef", 1));
}

#[test]
fn replacing_a_selection_is_one_step_that_restores_it() {
    let mut e = TextEditor::new("one two three");
    e.set_selection(4, 7);
    assert_eq!(e.selected_text(), "two");
    e.insert("2");
    assert_eq!(e.text(), "one 2 three");
    e.undo();
    assert_eq!((e.text(), e.selection()), ("one two three", 4..7));
    assert_eq!(e.cut().as_deref(), Some("two"));
    assert_eq!(e.text(), "one  three");
    assert_eq!(e.cut(), None);
    e.select_all();
    e.insert("pasted text");
    assert_eq!(e.text(), "pasted text");
    e.undo();
    assert_eq!(e.text(), "one  three");
}

#[test]
fn deletion_takes_whole_graphemes_and_words() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let mut e = TextEditor::new(format!("e\u{301}{family}"));
    e.delete_backward();
    assert_eq!(e.text(), "e\u{301}");
    e.delete_backward();
    assert_eq!(e.text(), "");
    assert!(!e.delete_backward() && !e.delete_forward());

    let mut e = TextEditor::new("let value = compute_it(42);  ");
    e.delete_word_backward();
    assert_eq!(e.text(), "let value = compute_it(");
    e.delete_word_backward();
    assert_eq!(e.text(), "let value = ");
    e.set_selection(0, 0);
    e.delete_word_forward();
    let expected = if cfg!(windows) {
        "value = "
    } else {
        " value = "
    };
    assert_eq!(e.text(), expected);
}

#[test]
fn carets_move_by_grapheme_word_line_and_paragraph() {
    let mut s = system();
    let mut e = TextEditor::new("alpha beta\ne\u{301} gamma");
    let l = view(&mut s, &e);
    let go = |e: &mut TextEditor, motion| {
        e.move_caret(&l, motion, false);
        e.focus().index
    };
    assert_eq!(go(&mut e, Motion::TextStart), 0);
    assert_eq!(go(&mut e, Motion::Right), 1);
    let word_end = if cfg!(windows) { 6 } else { 5 };
    assert_eq!(go(&mut e, Motion::WordRight), word_end);
    assert_eq!(go(&mut e, Motion::LineEnd), 10);
    assert_eq!(go(&mut e, Motion::Right), 11, "over the newline");
    assert_eq!(go(&mut e, Motion::Right), 14, "over e with its accent");
    assert_eq!(go(&mut e, Motion::Left), 11);
    assert_eq!(go(&mut e, Motion::Left), 10);
    assert_eq!(go(&mut e, Motion::WordLeft), 6);
    assert_eq!(go(&mut e, Motion::LineStart), 0);
    assert_eq!(go(&mut e, Motion::ParagraphEnd), 10);
    assert_eq!(go(&mut e, Motion::ParagraphEnd), 20);
    assert_eq!(go(&mut e, Motion::ParagraphStart), 11);
    assert_eq!(go(&mut e, Motion::ParagraphStart), 0);
    assert_eq!(go(&mut e, Motion::TextEnd), 20);
}

#[test]
fn extending_selects_and_a_plain_arrow_collapses() {
    let mut s = system();
    let mut e = TextEditor::new("abcdef");
    e.set_selection(2, 2);
    let l = view(&mut s, &e);
    e.move_caret(&l, Motion::Right, true);
    e.move_caret(&l, Motion::Right, true);
    assert_eq!((e.selection(), e.anchor().index), (2..4, 2));
    assert_eq!(e.selection_rects(&l).len(), 1);
    e.move_caret(&l, Motion::Left, false);
    assert_eq!(e.selection(), 2..2);
    e.move_caret(&l, Motion::LineEnd, true);
    e.move_caret(&l, Motion::Right, false);
    assert_eq!(e.selection(), 6..6);
}

#[test]
fn arrows_follow_the_screen_in_right_to_left_text() {
    let mut s = system();
    let mut e = TextEditor::new("\u{5D0}\u{5D1}\u{5D2}");
    e.set_selection(0, 0);
    let l = view(&mut s, &e);
    let x = e.caret_rect(&l).x;
    e.move_caret(&l, Motion::Left, false);
    assert_eq!(e.focus().index, 2, "left is forward here");
    assert!(e.caret_rect(&l).x < x);
    e.move_caret(&l, Motion::Right, false);
    assert_eq!(e.focus().index, 0);
}

#[test]
fn up_and_down_remember_the_column() {
    let mut s = system();
    let mut e = TextEditor::new("a long first line here\nx\nanother long third line");
    let l = view(&mut s, &e);
    e.set_selection(14, 14);
    let column = e.caret_rect(&l).x;
    e.move_caret(&l, Motion::Down, false);
    assert_eq!(e.focus().index, 24, "end of the short line");
    e.move_caret(&l, Motion::Down, false);
    let third = e.caret_rect(&l);
    assert!((third.x - column).abs() < 6.0, "{} {column}", third.x);
    assert!(third.y > 30.0);
    e.move_caret(&l, Motion::Up, false);
    e.move_caret(&l, Motion::Up, false);
    assert_eq!(e.focus().index, 14);
    e.move_caret(&l, Motion::Up, false);
    assert_eq!(e.focus().index, 0, "above the first line");
    e.move_caret(&l, Motion::Down, true);
    e.move_caret(&l, Motion::Down, true);
    e.move_caret(&l, Motion::Down, true);
    assert_eq!(e.selection(), 0..e.text().len());
}

#[test]
fn line_keys_stop_at_soft_wraps() {
    let mut s = system();
    let mut e = TextEditor::new("wrap these words onto several lines of text please");
    let l = s.layout(&e.rich_text(), &style(16.0), Constraints::width(120.0));
    assert!(l.lines().len() > 2);
    let first = l.lines()[0].range.clone();
    e.set_selection(2, 2);
    e.move_caret(&l, Motion::LineEnd, false);
    assert_eq!(e.focus().index, first.end);
    let caret = e.caret_rect(&l);
    assert!(
        caret.y < 1.0 && caret.x > 40.0,
        "still on the first line: {caret:?}"
    );
    e.move_caret(&l, Motion::LineStart, false);
    assert_eq!(e.focus().index, 0);
    e.move_caret(&l, Motion::Down, false);
    assert_eq!(e.focus().index, first.end);
    e.move_caret(&l, Motion::LineStart, false);
    assert_eq!(e.focus().index, first.end);
}

#[test]
fn clicks_select_characters_words_and_paragraphs() {
    let mut s = system();
    let mut e = TextEditor::new("first words here\nsecond paragraph");
    let l = view(&mut s, &e);
    e.click(&l, over(&l, 8), 1, false);
    assert_eq!(e.selection(), 8..8);
    e.click(&l, over(&l, 14), 1, true);
    assert_eq!(e.selection(), 8..14, "shift click extends");
    e.click(&l, over(&l, 8), 2, false);
    assert_eq!(e.selected_text(), "words");
    e.click(&l, over(&l, 5), 2, false);
    assert_eq!(e.selected_text(), " ");
    e.click(&l, over(&l, 2), 3, false);
    assert_eq!(e.selected_text(), "first words here\n");
    e.click(&l, over(&l, 20), 3, false);
    assert_eq!(e.selected_text(), "second paragraph");
}

#[test]
fn dragging_extends_in_the_unit_that_was_clicked() {
    let mut s = system();
    let mut e = TextEditor::new("first words here");
    let l = view(&mut s, &e);
    e.click(&l, over(&l, 2), 1, false);
    e.drag(&l, over(&l, 9));
    assert_eq!(e.selection(), 2..9);

    e.click(&l, over(&l, 8), 2, false);
    e.drag(&l, over(&l, 13));
    assert_eq!(e.selected_text(), "words here");
    e.drag(&l, over(&l, 1));
    assert_eq!(e.selected_text(), "first words");
    assert_eq!(e.focus().index, 0);
    e.drag(&l, over(&l, 7));
    assert_eq!(e.selected_text(), "words");
}

#[test]
fn composing_shows_underlined_text_and_commits_it() {
    let mut s = system();
    let mut e = TextEditor::new("say  now");
    e.set_selection(4, 4);
    let update = |e: &mut TextEditor, text: &str, cursor| {
        e.ime(&ImeEvent::Preedit(SharedStr::from(text.to_owned()), cursor))
    };
    assert!(update(&mut e, "ni", Some(2..2)));
    assert!(update(&mut e, "nih", Some(1..3)));
    assert_eq!(e.text(), "say  now", "not committed yet");
    assert_eq!(e.display_text(), "say nih now");
    assert_eq!(e.preedit_range(), Some(4..7));
    assert_eq!(e.display_caret().index, 7);
    assert_eq!(e.display_selection(), 5..7);
    let rich = e.rich_text();
    assert_eq!(rich.spans[0].range, 4..7);
    assert_eq!(rich.spans[0].style.underline, Some(true));
    let l = view(&mut s, &e);
    assert!(e.caret_rect(&l).x > 30.0);

    update(&mut e, "", None);
    assert!(e.ime(&ImeEvent::Commit(SharedStr::from("\u{4F60}\u{597D}"))));
    assert_eq!(e.text(), "say \u{4F60}\u{597D} now");
    assert_eq!(e.preedit(), None);
    e.undo();
    assert_eq!(e.text(), "say  now");
}

#[test]
fn composing_replaces_the_selection_and_can_be_abandoned() {
    let mut e = TextEditor::new("abc");
    e.set_selection(1, 2);
    e.set_preedit("xy", None);
    assert_eq!(e.display_text(), "axyc");
    e.ime(&ImeEvent::Disabled);
    assert_eq!(e.text(), "abc");
    assert_eq!(e.display_text(), "abc");
}

#[test]
fn single_line_editors_never_hold_a_newline() {
    let mut e = TextEditor::single_line("a\nb");
    assert_eq!(e.text(), "a b");
    e.insert("\r\nc\r");
    assert_eq!(e.text(), "a b c ");
    assert!(
        !e.insert("\u{8}"),
        "control characters from keys are ignored"
    );
    let mut m = TextEditor::new("a\r\nb");
    assert_eq!(m.text(), "a\nb");
    assert!(m.insert("\n\t"));
    assert_eq!(m.text(), "a\nb\n\t");
}

#[test]
fn setting_text_from_outside_resets_history() {
    let mut e = TextEditor::new("abc");
    e.insert("d");
    e.set_text("abcd");
    assert!(e.undo(), "setting the same text keeps history");
    e.set_text("new");
    assert!(!e.undo());
    assert_eq!(e.focus().index, 3);
    e.set_selection(99, 2);
    assert_eq!(e.selection(), 2..3);
}

#[test]
fn selection_positions_stay_on_graphemes() {
    let mut e = TextEditor::new("e\u{301}\u{1F1E9}\u{1F1EA}");
    e.set_selection(2, 7);
    assert_eq!(e.selection(), 0..3);
}

#[test]
fn clicks_commit_a_composition_and_arrows_leave_it_alone() {
    let mut s = system();
    let mut e = TextEditor::new("ab cd");
    e.set_selection(2, 2);
    e.set_preedit("XYZ", None);
    let l = view(&mut s, &e);
    e.move_caret(&l, Motion::Right, false);
    assert_eq!((e.preedit(), e.text()), (Some("XYZ"), "ab cd"));
    // "d" is at byte 7 of what is on screen.
    e.click(&l, over(&l, 7), 1, false);
    assert_eq!((e.preedit(), e.text()), (None, "abXYZ cd"));
    assert_eq!(e.focus().index, 7);
}

#[test]
fn an_outdated_layout_cannot_push_the_caret_out_of_the_text() {
    let mut s = system();
    let mut e = TextEditor::new("a much longer text than what follows\nsecond line");
    let stale = view(&mut s, &e);
    e.click(&stale, Point::new(5.0, 5.0), 2, false);
    e.set_text("\u{E9}");
    for motion in [Motion::Down, Motion::LineEnd, Motion::Right, Motion::Left] {
        e.move_caret(&stale, motion, true);
        assert!(!e.selected_text().contains('x'));
    }
    e.drag(&stale, Point::new(500.0, 500.0));
    e.click(&stale, Point::new(500.0, 500.0), 3, false);
    e.insert("!");
    assert!(e.text().ends_with('!'));
}

#[test]
fn ime_preedit_leaves_selected_committed_text_intact_until_commit() {
    let mut e = TextEditor::new("abc");
    e.set_selection(2, 1);
    assert!(e.set_preedit("xy", Some(1..2)));
    assert_eq!(e.display_text(), "axyc");
    assert_eq!(e.text(), "abc");
    assert_eq!(e.preedit_range(), Some(1..3));
    assert_eq!(e.display_selection(), 2..3);

    assert!(e.ime(&ImeEvent::Disabled));
    assert_eq!(e.selection(), 1..2);
    assert_eq!(e.display_text(), "abc");
    assert!(!e.undo());

    e.set_preedit("xy", None);
    assert!(e.ime(&ImeEvent::Commit(SharedStr::from("XY"))));
    assert_eq!(e.text(), "aXYc");
    assert!(e.undo());
    assert_eq!(e.text(), "abc");
    assert_eq!(e.selection(), 1..2);
}

fn mention(name: &'static str) -> TextObject {
    TextObject::new(1, 7, name)
}

#[test]
fn an_object_is_one_letter_to_the_editor() {
    let mut system = system();
    let mut e = TextEditor::new("hi ");
    e.insert_object(mention("@Sam"));
    e.insert(" there");
    assert_eq!(e.text(), format!("hi {OBJECT} there"));
    assert_eq!(e.document().plain_text(), "hi @Sam there");
    let layout = |e: &TextEditor, system: &mut TextSystem| {
        let mut text = e.rich_text();
        for (n, (at, _)) in e.display_document().objects().enumerate() {
            text = text.with_box(at, n as u64, 30.0, 14.0);
        }
        system.layout(&text, &style(16.0), Constraints::default())
    };

    // One step over it, in both directions.
    e.set_selection(3, 3);
    let l = layout(&e, &mut system);
    assert_eq!(l.boxes().len(), 1);
    e.move_caret(&l, Motion::Right, false);
    assert_eq!(e.focus().index, 3 + OBJECT.len_utf8());
    e.move_caret(&l, Motion::Left, false);
    assert_eq!(e.focus().index, 3);
    // The caret on either side of it is on either side of its box.
    let rect = l.boxes()[0].rect;
    assert!((e.caret_rect(&l).x - rect.x).abs() < 0.5);
    e.move_caret(&l, Motion::Right, false);
    assert!((e.caret_rect(&l).x - rect.right()).abs() < 0.5);

    // Clicking a half of it puts the caret before or after it.
    for (x, index) in [(rect.x + 2.0, 3), (rect.right() - 2.0, 6)] {
        e.click(&l, Point::new(x, rect.center().y), 1, false);
        assert_eq!(e.focus().index, index);
    }
    e.click(&l, rect.center(), 2, false);
    assert_eq!(e.selection(), 3..6, "a double click selects it");

    // One unit for deletion, and undo brings the object back.
    e.set_selection(6, 6);
    assert!(e.delete_backward());
    assert_eq!(e.document().plain_text(), "hi  there");
    assert!(e.undo());
    assert_eq!(e.document().plain_text(), "hi @Sam there");
    assert_eq!(e.document().objects().count(), 1);
    assert!(e.redo());
    assert_eq!(e.document().objects().count(), 0);
}

#[test]
fn word_jumps_and_cut_treat_objects_as_words() {
    let mut system = system();
    let mut e = TextEditor::new("a ");
    e.insert_object(mention("@Sam"));
    e.insert_object(mention("@Kim"));
    e.insert(" b");
    let l = system.layout(&e.rich_text(), &style(16.0), Constraints::default());
    e.set_selection(e.text().len(), e.text().len());
    e.delete_word_backward();
    e.delete_word_backward();
    assert_eq!(e.document().plain_text(), "a @Sam");
    e.select_all();
    let fragment = e.selected_document();
    assert_eq!(e.cut().as_deref(), Some("a @Sam"));
    assert!(e.document().is_empty());
    e.insert_document(&fragment);
    assert_eq!(
        e.document().objects().next().map(|(_, o)| o.text.as_str()),
        Some("@Sam")
    );
    drop(l);
}

#[test]
fn objects_survive_a_composition_beside_them() {
    let mut e = TextEditor::new("");
    e.insert_object(mention("@Sam"));
    e.set_selection(0, 0);
    e.set_preedit("にほ", Some(0..6));
    let shown = e.display_document();
    assert_eq!(shown.plain_text(), "にほ@Sam");
    assert_eq!(e.document().plain_text(), "@Sam");
    e.ime(&ImeEvent::Commit("日本".into()));
    assert_eq!(e.document().plain_text(), "日本@Sam");
    assert_eq!(e.document().objects().next().map(|(at, _)| at), Some(6));
}

#[test]
fn formatting_is_a_step_and_follows_typing() {
    let mut e = TextEditor::new("plain bold");
    let bold = SpanStyle {
        weight: Some(700),
        ..SpanStyle::default()
    };
    assert!(e.format(6..10, bold.clone()));
    e.insert("er");
    assert_eq!(e.document().styles()[0].range, 6..12);
    e.undo();
    e.undo();
    assert!(e.document().styles().is_empty());
    e.redo();
    assert_eq!(e.document().styles()[0].style, bold);
}

#[test]
fn typed_object_characters_are_dropped() {
    let mut e = TextEditor::new("");
    e.insert(&format!("a{OBJECT}b"));
    assert_eq!(e.text(), "ab");
}

#[test]
fn editor_selection_crosses_a_tab_and_a_raised_span() {
    use mara_text::{Document, Motion, SpanStyle, TextBaseline, TextOptions};
    use std::sync::Arc;
    let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
    let mut system = mara_text::TextSystem::with_fonts_only(vec![font.to_vec()]);
    let mut editor = mara_text::TextEditor::new("");
    let mut document = Document::from("a\tX");
    document.push_style(
        2..3,
        SpanStyle {
            options: Some(Arc::new(TextOptions {
                baseline: Some(TextBaseline::Shift(9.0)),
                ..Default::default()
            })),
            ..Default::default()
        },
    );
    editor.set_document(document);
    let rich = editor.rich_text();
    let style = mara_text::TextStyle {
        options: Some(Arc::new(TextOptions {
            tab_width: Some(64.0),
            ..Default::default()
        })),
        ..Default::default()
    };
    let layout = system.layout_paragraphs(&rich, &style, mara_text::Constraints::default());
    editor.set_selection(1, 1);
    editor.move_caret(&layout, Motion::Right, true);
    assert_eq!(editor.selected_text(), "\t");
    assert!((editor.caret_rect(&layout).x - 64.0).abs() < 0.1);
    assert!(editor.selection_rects(&layout)[0].width > 45.0);
    editor.move_caret(&layout, Motion::Right, true);
    assert_eq!(editor.selected_text(), "\tX");
}
