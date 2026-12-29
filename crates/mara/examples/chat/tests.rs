use super::*;
use crate::model::{Entry, Kind};
use crate::style::colors;
use mara_testing::{TestApp, test_id};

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
    app.render();
    assert!(app.diagnostics().is_empty(), "{:?}", app.diagnostics());
    (app, state.into_inner().expect("mounted chat"))
}

#[test]
fn enter_sends_and_shift_enter_grows_the_composer() {
    let (mut app, chat) = mount();
    app.click(test_id("composer"));
    let id = app.find(test_id("composer")).expect("composer");
    let height = app.ui().bounds(id).expect("laid out").height;
    app.type_text("The ferry is booked.");
    app.key("Shift+Enter");
    app.type_text("See you at nine.");
    assert!(app.ui().bounds(id).expect("laid out").height > height);
    app.key("Enter");
    assert_eq!(chat.draft.get_untracked(), "");
    assert!(chat.messages.with_untracked(|list| {
        list.last()
            .is_some_and(|m| m.body.as_str() == "The ferry is booked.\nSee you at nine.")
    }));
    assert!(app.find(test_id("message-2000000")).is_some());
}

#[test]
fn a_reaction_can_be_added_and_removed() {
    let (mut app, chat) = mount();
    for (count, reacted) in [(3, true), (2, false)] {
        app.click(test_id("reaction-4999"));
        chat.messages.with_untracked(|list| {
            let item = list.last().expect("last message");
            assert_eq!((item.reactions, item.reacted), (count, reacted));
        });
        let id = app
            .find(test_id("reaction-4999"))
            .expect("visible reaction");
        assert!(app.ui().text_content(id).contains(&count.to_string()));
    }
}

#[test]
fn arrival_keeps_the_users_scroll_position_then_jump_follows() {
    let (mut app, chat) = mount();
    let list = app.find(test_id("timeline")).expect("timeline");
    assert!(chat.scroll.info().at_end(), "{:?}", chat.scroll.info());
    app.scroll(test_id("timeline"), Point::new(0.0, 430.0));
    let before = app.ui().scroll_offset(list).expect("scroll position");
    assert!(!chat.scroll.info().at_end());
    chat.receive(1);
    app.render();
    assert_eq!(app.ui().scroll_offset(list), Some(before));
    app.click(test_id("jump"));
    assert!(chat.scroll.info().at_end(), "{:?}", chat.scroll.info());
    assert!(app.find(test_id("message-2000000")).is_some());
    assert!(app.find(test_id("jump")).is_none());
    chat.receive(2);
    app.render();
    assert!(chat.scroll.info().at_end());
    assert!(app.find(test_id("message-2000001")).is_some());
}

#[test]
fn switching_channels_clears_the_badge_and_keeps_history_separate() {
    let (mut app, chat) = mount();
    app.click(test_id("survey-log"));
    assert_eq!(chat.channel.get_untracked(), 1);
    assert_eq!(chat.unread.get_untracked()[1], 0);
    assert!(app.find(test_id("message-10022")).is_some());
    assert!(app.find(test_id("message-4999")).is_none());
    app.click(test_id("field-notes"));
    assert!(app.find(test_id("message-4999")).is_some());
}

#[test]
fn the_quiet_workspace_is_idle() {
    let (mut app, _) = mount();
    app.advance(1500);
    app.assert_idle();
    let stats = app.stats();
    app.advance(10_000);
    assert_eq!(app.stats(), stats);
}

#[test]
fn selecting_across_messages_copies_clean_text_and_survives_theme_switch() {
    let (mut app, chat) = mount();
    let first = app.find(test_id("message-4995")).expect("rich message");
    let last = app.find(test_id("message-4999")).expect("code message");
    let r1 = app.ui().bounds(first).expect("first bounds");
    let r2 = app.ui().bounds(last).expect("last bounds");
    let from = Point::new(r1.x + 80.0, r1.y + 12.0);
    let to = Point::new(r2.x + 300.0, r2.bottom() - 12.0);

    app.drag(from, to);
    let selected = app.ui_mut().selected_text().expect("selected text");
    assert!(selected.contains("The harbor route"), "got:\n{selected}");
    assert!(selected.contains("@Sam"), "got:\n{selected}");
    assert!(selected.contains("survey log"), "got:\n{selected}");
    assert!(
        selected.contains("Keep an eye on the wind"),
        "got:\n{selected}"
    );
    assert!(
        selected.contains("station  = \"north\""),
        "got:\n{selected}"
    );
    assert!(
        !selected.contains("MC\n"),
        "avatar initials leaked:\n{selected}"
    );

    app.key("Ctrl+C");
    assert_eq!(app.clipboard(), Some(selected.as_str()));

    // Switching theme must preserve the selection.
    chat.dark.set(true);
    app.render();
    assert_eq!(
        app.ui_mut().selected_text().as_deref(),
        Some(selected.as_str())
    );
}

#[test]
fn consecutive_same_author_messages_have_equal_baseline_steps() {
    for scale in [1.0_f32, 1.25_f32, 1.5_f32, 2.0_f32] {
        let state = RefCell::new(None);
        let builder = fonts().into_iter().fold(
            TestApp::builder().size(1280.0, 820.0).scale(scale),
            |b, f| b.font(f),
        );
        let mut app = builder.build(|cx| {
            let chat = Chat::new(cx, false, 1280.0, false);
            state.replace(Some(chat.clone()));
            view::chat_view(cx, chat)
        });
        let chat = state.into_inner().expect("chat");
        // Replace channel 0 tail with three plain consecutive messages by June Park (author 4).
        chat.messages.update(|list| {
            list.push(Entry {
                id: 99_001,
                author: 4,
                time: "10:01".into(),
                body: "First message from June.".into(),
                quote: None,
                kind: Kind::Note,
                grouped: false,
                edited: false,
                reactions: 0,
                reacted: false,
            });
            list.push(Entry {
                id: 99_002,
                author: 4,
                time: "10:02".into(),
                body: "Second message from June.".into(),
                quote: None,
                kind: Kind::Note,
                grouped: true,
                edited: false,
                reactions: 0,
                reacted: false,
            });
            list.push(Entry {
                id: 99_003,
                author: 4,
                time: "10:03".into(),
                body: "Third message from June.".into(),
                quote: None,
                kind: Kind::Note,
                grouped: true,
                edited: false,
                reactions: 0,
                reacted: false,
            });
        });
        app.advance(200);
        chat.scroll.jump_to_end();
        app.advance(200);
        app.render();

        let body_baseline = |txt: &str| {
            let id = app.find(mara_testing::Query::text(txt)).expect(txt);
            let b = app.ui().bounds(id).expect("bounds");
            let info = app.ui().inspect(id).expect("inspect");
            let layout = info.text_layout.expect("text layout");
            (b.y + info.border.top + info.padding.top + layout.first_baseline) * scale
        };
        let b1 = body_baseline("First message from June.");
        let b2 = body_baseline("Second message from June.");
        let b3 = body_baseline("Third message from June.");
        let s1 = b2 - b1;
        let s2 = b3 - b2;
        assert!(
            (s1 - s2).abs() <= 0.1,
            "scale {scale}: uneven baselines {b1:.2}, {b2:.2}, {b3:.2} (steps {s1:.2} vs {s2:.2})"
        );
    }
}

#[test]
fn chat_selection_is_visible_and_readable_in_both_themes() {
    let contrast = |a: Color, b: Color| {
        let (la, lb) = (a.luminance(), b.luminance());
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    };
    let over = |top: Color, below: Color| {
        let a = top.a;
        Color::new(
            top.r * a + below.r * (1.0 - a),
            top.g * a + below.g * (1.0 - a),
            top.b * a + below.b * (1.0 - a),
            1.0,
        )
    };
    for dark in [false, true] {
        let p = colors(dark);
        for (name, bg) in [
            ("paper", p.paper),
            ("sidebar", p.sidebar),
            ("hover", p.hover),
        ] {
            let sel = over(p.selection, bg);
            let vis = contrast(sel, bg);
            assert!(
                vis >= 1.25,
                "dark={dark} selection visibility on {name}: {vis:.2} < 1.25"
            );
            for (what, fg) in [("ink", p.ink), ("muted", p.muted), ("accent", p.accent)] {
                let eff = if contrast(fg, sel) >= 4.5 {
                    fg
                } else {
                    p.selection_text
                };
                let ratio = contrast(eff, sel);
                assert!(
                    ratio >= 4.5,
                    "dark={dark} {what} on {name} selection: {ratio:.2} < 4.5"
                );
            }
        }
    }
}

#[test]
#[ignore = "writes screenshots to /tmp/mara-polish/after3 for visual inspection"]
fn save_selection_shots() {
    let dir = std::path::Path::new("/tmp/mara-polish/after3");
    std::fs::create_dir_all(dir).expect("create shot dir");
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        for scale in [1.0_f32, 1.25_f32] {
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
            app.render();
            let first = app.find(test_id("message-4995")).expect("rich message");
            let last = app.find(test_id("message-4999")).expect("code message");
            let r1 = app.ui().bounds(first).expect("first bounds");
            let r2 = app.ui().bounds(last).expect("last bounds");
            app.drag(
                Point::new(r1.x + 80.0, r1.y + 12.0),
                Point::new(r2.x + 300.0, r2.bottom() - 12.0),
            );
            app.render();
            let path = dir.join(format!("chat-select-{mode}-{scale}.png"));
            app.pixels().save(&path).expect("save screenshot");
            println!("saved {}", path.display());
        }
    }
}

#[test]
fn focus_ring_bands_meet_nine_to_one_contrast() {
    let contrast = |a: Color, b: Color| {
        let lum = |c: Color| {
            let ch = |v: f32| {
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
        };
        let (hi, lo) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (hi + 0.05) / (lo + 0.05)
    };
    for dark in [false, true] {
        let t = crate::style::tokens(dark);
        let [inner, outer] = t.focus_ring(t.colors.focus_ring);
        let ratio = contrast(inner.color, outer.color);
        assert!(
            ratio >= 9.0,
            "chat dark={dark} focus ring band contrast {ratio:.2} < 9.0"
        );
    }
}

#[test]
fn visual_lint_passes_in_light_and_dark() {
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        for scale in [1.0_f32, 1.25_f32] {
            let builder = fonts().into_iter().fold(
                TestApp::builder().size(1280.0, 820.0).scale(scale),
                |b, f| b.font(f),
            );
            let mut app = builder.build(|cx| {
                let chat = Chat::new(cx, dark, 1280.0, false);
                view::chat_view(cx, chat)
            });
            app.render();
            let report = app
                .lint_builder()
                .allow(
                    mara_testing::LintRule::LowBorderOrIconContrast,
                    test_id("composer"),
                    "message composer is owned by a separate pass and has its own surface/placeholder",
                )
                .run();
            assert!(
                report.is_clean(),
                "chat lint failed ({mode} {scale}x):\n{report}"
            );
        }
    }
}

#[path = "../support/box_bench.rs"]
mod box_bench;

#[test]
#[ignore = "release CPU instruction benchmark"]
fn box_frame_instructions() {
    box_bench::replay(mount().0, "reaction-4999", "timeline", 180.0);
}
