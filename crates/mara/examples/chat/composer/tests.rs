use super::*;
use crate::{fonts, view};
use mara::prelude::Point;
use mara_testing::{Role, TestApp, role, role_name, test_id};
use std::cell::RefCell;

fn mount() -> (TestApp, Chat) {
    let state = RefCell::new(None);
    let builder = fonts()
        .into_iter()
        .fold(TestApp::builder().size(1280.0, 820.0), |b, f| b.font(f));
    let mut app = builder.build(|cx| {
        let chat = Chat::new(cx, false, 1280.0, false);
        state.replace(Some(chat.clone()));
        view::chat_view(cx, chat)
    });
    app.click(test_id("composer"));
    (app, state.into_inner().expect("mounted chat"))
}

fn last(chat: &Chat) -> String {
    chat.messages
        .with_untracked(|list| list.last().map(|m| m.body.to_string()))
        .unwrap_or_default()
}

fn suggestions(app: &TestApp) -> usize {
    app.find_all(role(Role::ListOption)).len()
}

#[test]
fn people_channels_emoji_and_commands_complete_and_send() {
    let (mut app, chat) = mount();
    app.type_text("@ri");
    app.advance(300);
    assert_eq!(suggestions(&app), 1);
    app.key("Enter");
    app.type_text("see #trail");
    app.key("Tab");
    app.type_text(":smi");
    app.key("Enter");
    app.type_text(":sun");
    app.key("Enter");
    assert_eq!(
        chat.draft.get_untracked(),
        "@Sam see #trail-conditions \u{1F600} :sunny: "
    );
    // One in the history, one in the field.
    assert_eq!(app.find_all("@Sam").len(), 2, "shown as a pill");
    app.key("Enter");
    assert_eq!(last(&chat), "@Sam see #trail-conditions \u{1F600} :sunny:");
    assert_eq!(chat.draft.get_untracked(), "");

    app.type_text("/kett");
    app.key("Enter");
    app.key("Enter");
    assert_eq!(last(&chat), "The kettle is on.");
}

#[test]
fn switching_channels_clears_the_draft_in_the_field_too() {
    let (mut app, chat) = mount();
    app.type_text("@ma");
    app.key("Enter");
    chat.select(1);
    app.render();
    assert_eq!(chat.draft.get_untracked(), "");
    app.click(test_id("composer"));
    app.type_text("ok");
    assert_eq!(chat.draft.get_untracked(), "ok");
}

#[test]
fn a_slip_is_underlined_and_corrected_from_the_keyboard() {
    let (mut app, chat) = mount();
    app.type_text("Teh tide ");
    app.key("Home");
    app.advance(500);
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.advance(20);
        app.key("Shift+F10");
        if app.find(role_name(Role::MenuItem, "The")).is_some() {
            break;
        }
    }
    app.click(role_name(Role::MenuItem, "The"));
    assert_eq!(chat.draft.get_untracked(), "The tide ");
}

#[test]
fn a_click_on_a_suggestion_chooses_it() {
    let (mut app, chat) = mount();
    app.type_text("@");
    app.advance(300);
    app.click(role_name(Role::ListOption, "Nora Bell"));
    assert_eq!(chat.draft.get_untracked(), "@Nora ");
    // Scrolling the timeline does not disturb the draft.
    app.scroll(test_id("timeline"), Point::new(0.0, 200.0));
    assert_eq!(chat.draft.get_untracked(), "@Nora ");
}

/// The styled stretches of `text` that satisfy `wanted`.
fn styled(text: &str, wanted: impl Fn(&SpanStyle) -> bool) -> Vec<&str> {
    markdown(text, colors(false))
        .into_iter()
        .filter(|s| wanted(&s.style))
        .map(|s| &text[s.range])
        .collect()
}

#[test]
fn markdown_is_styled_with_its_signs_left_in() {
    let text = "**bold** and *slanted* and _also_ but 2 * 3 * 4 and snake_case_name";
    assert_eq!(styled(text, |s| s.weight == Some(700)), ["bold"]);
    assert_eq!(
        styled(text, |s| s.italic == Some(true)),
        ["slanted", "also"]
    );
    let text = "`a **b** c` ~~gone~~ ||secret|| see https://example.org/a_b_c, ok";
    assert!(styled(text, |s| s.weight.is_some()).is_empty());
    assert_eq!(styled(text, |s| s.family.is_some()), ["`a **b** c`"]);
    assert_eq!(styled(text, |s| s.strikethrough == Some(true)), ["gone"]);
    assert_eq!(
        styled(text, |s| s.underline == Some(true)),
        ["https://example.org/a_b_c"]
    );
    assert!(styled(text, |s| s.italic == Some(true)).is_empty());
    assert_eq!(styled("**", |_| true), Vec::<&str>::new());
    assert_eq!(styled("né **é** ü", |s| s.weight == Some(700)), ["é"]);
}

#[test]
fn the_checker_keeps_capitals_and_skips_code() {
    let text = "Teh `teh` wich";
    assert_eq!(Typos.check(text), [0..3, 10..14]);
    assert_eq!(Typos.suggestions("Teh"), ["The"]);
}

#[test]
fn sent_messages_hide_markdown_signs_and_preserve_literal_punctuation() {
    let (mut app, chat) = mount();
    app.type_text(
        "**bold** *slanted* _also_ ~~gone~~ `a **b** c` ||secret|| 2 * 3 snake_case_name",
    );
    app.key("Enter");
    app.advance(200);
    let sent_id = chat
        .messages
        .with_untracked(|list| list.last().expect("sent message").id);
    let node = app
        .find(test_id(format!("message-{sent_id}")))
        .expect("rendered sent message");
    let shown = app.ui().text_content(node);
    assert!(shown.contains("bold"), "{shown}");
    assert!(shown.contains("slanted"), "{shown}");
    assert!(shown.contains("also"), "{shown}");
    assert!(shown.contains("gone"), "{shown}");
    assert!(shown.contains("a **b** c"), "{shown}");
    assert!(shown.contains("secret"), "{shown}");
    assert!(shown.contains("2 * 3"), "{shown}");
    assert!(shown.contains("snake_case_name"), "{shown}");
    assert!(!shown.contains("**bold**"), "{shown}");
    assert!(!shown.contains("*slanted*"), "{shown}");
    assert!(!shown.contains("_also_"), "{shown}");
    assert!(!shown.contains("~~gone~~"), "{shown}");
    assert!(!shown.contains("||secret||"), "{shown}");
}

#[test]
fn completion_popup_clears_focus_ring_and_passes_lint() {
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        let builder = fonts().into_iter().fold(
            TestApp::builder().size(1280.0, 820.0).scale(1.25),
            |b, f| b.font(f),
        );
        let mut app = builder.build(|cx| {
            let chat = Chat::new(cx, dark, 1280.0, false);
            view::chat_view(cx, chat)
        });
        app.click(test_id("composer"));
        app.type_text("@");
        app.advance(300);
        let composer = app.find(test_id("composer")).expect("composer");
        let field_box = app.ui().bounds(composer).expect("field bounds");
        let list = app.find(role(Role::ListBox)).expect("completion popup");
        let popup_box = app.ui().bounds(list).expect("popup bounds");
        assert!(
            popup_box.bottom() <= field_box.y - 5.5,
            "{mode}: popup touches composer/focus ring: popup={popup_box:?} field={field_box:?}"
        );
        let report = app
            .lint_builder()
            .allow(
                mara_testing::LintRule::LowBorderOrIconContrast,
                test_id("composer"),
                "composer border uses subtle fieldnote line token over paper background",
            )
            .run();
        assert!(
            report.is_clean(),
            "composer popup lint failed ({mode}):\n{report}"
        );
    }
}

#[test]
#[ignore = "writes enlarged audit screenshots to /tmp/mara-polish/composer"]
fn save_composer_audit_shots() {
    let dir = std::path::Path::new("/tmp/mara-polish/composer");
    std::fs::create_dir_all(dir).expect("create composer shot dir");

    let build_chat = |dark: bool, scale: f32| {
        let state = RefCell::new(None);
        let builder = fonts().into_iter().fold(
            TestApp::builder().size(1280.0, 820.0).scale(scale),
            |b, f| b.font(f),
        );
        let mut app = builder.build(|cx| {
            let chat = Chat::new(cx, dark, 1280.0, false);
            state.replace(Some(chat.clone()));
            view::chat_view(cx, chat)
        });
        app.click(test_id("composer"));
        app.advance(100);
        (app, state.into_inner().expect("chat"))
    };

    // 1. Popup above (light/dark, 1.25x, first row and last row highlighted).
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        let (mut app, _) = build_chat(dark, 1.25);
        app.type_text("@");
        app.advance(300);
        app.render()
            .save(&dir.join(format!("popup-above-first-{mode}-1.25.png")))
            .expect("save");
        app.key("Up");
        app.advance(200);
        app.render()
            .save(&dir.join(format!("popup-above-last-{mode}-1.25.png")))
            .expect("save");
    }

    // 2. Sent Markdown message rendered with signs hidden (light/dark, 1.25x).
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        let (mut app, _) = build_chat(dark, 1.25);
        app.type_text("Check **bold**, *italic*, _note_, ~~old~~, `tide`, ||hidden|| and https://example.org/log.");
        app.key("Enter");
        app.advance(300);
        app.render()
            .save(&dir.join(format!("sent-markdown-{mode}-1.25.png")))
            .expect("save");
    }

    // 3. Wavy underline at 1.0, 1.25, 1.5, 2.0 + correction menu open (1.25x light/dark).
    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
        let (mut app, _) = build_chat(true, scale);
        app.type_text("Teh seperate readings occured untill tommorow");
        app.key("Home");
        app.advance(500);
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            app.advance(20);
            if app.find(role_name(Role::MenuItem, "The")).is_some() {
                break;
            }
        }
        app.render()
            .save(&dir.join(format!("wavy-dark-{scale}.png")))
            .expect("save");
    }
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        let (mut app, _) = build_chat(dark, 1.25);
        app.type_text("Teh tide");
        app.key("Home");
        app.advance(500);
        for _ in 0..120 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            app.advance(20);
            app.key("Shift+F10");
            if app.find(role_name(Role::MenuItem, "The")).is_some() {
                break;
            }
        }
        app.advance(200);
        app.render()
            .save(&dir.join(format!("correction-menu-{mode}-1.25.png")))
            .expect("save");
    }

    // 4. Pill and emoji at start, middle, end of line + pill wrapped across line end + long popup names.
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        let (mut app, _) = build_chat(dark, 1.25);
        app.type_text("@ma");
        app.key("Enter");
        app.type_text(":sun");
        app.key("Enter");
        app.type_text("middle ");
        app.type_text("@sa");
        app.key("Enter");
        app.type_text(":smi");
        app.key("Enter");
        app.type_text("and many extra words so the line wraps cleanly right before the end pill ");
        app.type_text("#trail");
        app.key("Enter");
        app.type_text(":tid");
        app.key("Enter");
        app.advance(300);
        app.render()
            .save(&dir.join(format!("pills-emoji-{mode}-1.25.png")))
            .expect("save");
    }

    // 5. Popup opening below near top + long suggestion names.
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        let long_people = move |q: &str| {
            [
                (
                    "Alexandria Montgomery-Fitzpatrick",
                    "Available right now at the north pier",
                ),
                (
                    "Bartholomew Van Der Berg",
                    "Out surveying the eastern breakwater",
                ),
                ("Catherine O'Sullivan-Clarke", "Reviewing tide logs"),
            ]
            .into_iter()
            .filter(|(n, _)| n.to_lowercase().contains(&q.to_lowercase()))
            .map(|(n, d)| Suggestion::new(n).detail(d).text(n))
            .collect::<Vec<_>>()
        };
        let theme = if dark {
            crate::style::tokens(true)
        } else {
            crate::style::tokens(false)
        };
        let builder = fonts()
            .into_iter()
            .fold(TestApp::builder().size(480.0, 260.0).scale(1.25), |b, f| {
                b.font(f)
            });
        let mut app = builder.build(move |cx| {
            let doc = signal(Document::new());
            let t = cx.signal(theme.clone());
            themed(t, move |_| {
                column().padding(14.0).grow(1.0).child(
                    rich_text_area(doc)
                        .rows(1, 3)
                        .completion('@', long_people)
                        .test_id("top-composer"),
                )
            })
        });
        app.click(test_id("top-composer"));
        app.type_text("@");
        app.advance(300);
        app.render()
            .save(&dir.join(format!("popup-below-long-{mode}-1.25.png")))
            .expect("save");
    }
}
