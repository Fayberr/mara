//! What a user does, and what they should then see.

use super::harness::{Alder, quiet};
use crate::server::{BIG_CHANNEL, Config, Request};
use crate::store::{Mode, Place, Row, RowKey};
use mara::prelude::*;
use mara_testing::{Wakeup, role_name, test_id, text_contains};

fn start() -> Alder {
    Alder::start(1280.0, 820.0, 1.0, false, quiet())
}

fn newest(a: &Alder) -> u32 {
    a.client
        .main
        .data
        .with_untracked(|d| d.messages.last().map_or(0, |m| m.seq))
}

fn body(a: &Alder, seq: u32) -> String {
    a.client.main.data.with_untracked(|d| {
        d.index_of(seq)
            .ok()
            .map_or_else(String::new, |at| d.messages[at].body.to_string())
    })
}

fn pending(a: &Alder) -> usize {
    a.client.pending.with_untracked(Vec::len)
}

#[test]
fn the_big_channel_opens_at_its_end_without_loading_all_of_it() {
    let mut a = start();
    assert_eq!(a.client.main.channel.get_untracked(), BIG_CHANNEL);
    assert!(
        a.app
            .find(text_contains("The kiln is free from ten"))
            .is_some()
    );
    let (loaded, older, newer) = a
        .client
        .main
        .data
        .with_untracked(|d| (d.messages.len(), d.older, d.newer));
    assert!(loaded <= 100, "{loaded}");
    assert!(older && !newer);
    assert_eq!(newest(&a), 199_999);
    a.healthy();
}

#[test]
fn enter_sends_and_the_message_is_shown_while_it_is_on_its_way() {
    let mut a = start();
    let before = newest(&a);
    a.app.click(test_id("composer"));
    a.app.type_text("The clamps are back on the hook.");
    a.app.key("Enter");
    assert_eq!(pending(&a), 1);
    assert!(a.app.find(text_contains("The clamps are back")).is_some());
    a.pass(600);
    assert_eq!(pending(&a), 0);
    assert_eq!(newest(&a), before + 1);
    assert_eq!(body(&a, before + 1), "The clamps are back on the hook.");
    assert!(a.client.main.draft.with_untracked(Document::is_empty));
}

#[test]
fn a_message_that_fails_can_be_sent_again_or_thrown_away() {
    let mut a = start();
    a.app.click(test_id("composer"));
    a.app.type_text("Second coat done /fail");
    a.app.key("Enter");
    a.pass(600);
    assert_eq!(pending(&a), 1);
    assert!(a.app.find(text_contains("Not sent")).is_some());
    a.app.click(role_name(Role::Button, "Try again"));
    a.pass(600);
    assert_eq!(pending(&a), 0);
    assert!(a.app.find(text_contains("Not sent")).is_none());

    a.app.click(test_id("composer"));
    a.app.type_text("Never mind /fail");
    a.app.key("Enter");
    a.pass(600);
    a.app.click(role_name(Role::Button, "Discard"));
    a.pass(100);
    assert_eq!(pending(&a), 0);
}

#[test]
fn the_newest_own_message_can_be_edited_with_arrow_up() {
    let mut a = start();
    a.app.click(test_id("composer"));
    a.app.type_text("Meet at six");
    a.app.key("Enter");
    a.pass(600);
    let seq = newest(&a);
    a.app.key("ArrowUp");
    a.pass(200);
    assert_eq!(a.client.main.mode.get_untracked(), Mode::Edit(seq));
    a.app.type_text(" sharp");
    a.app.key("Enter");
    a.pass(600);
    assert_eq!(body(&a, seq), "Meet at six sharp");
    assert_eq!(a.client.main.mode.get_untracked(), Mode::Write);
    assert!(a.app.find(text_contains("(edited)")).is_some());
}

#[test]
fn deleting_asks_first() {
    let mut a = start();
    let seq = newest(&a);
    a.app.right_click(test_id(format!("message-{seq}")));
    a.pass(300);
    assert!(
        a.app.find(role_name(Role::MenuItem, "Delete")).is_none(),
        "not mine"
    );
    a.app.key("Escape");
    a.app.click(test_id("composer"));
    a.app.type_text("Wrong channel, sorry");
    a.app.key("Enter");
    a.pass(600);
    let seq = newest(&a);
    a.app.right_click(test_id(format!("message-{seq}")));
    a.pass(300);
    a.app.click(role_name(Role::MenuItem, "Delete"));
    a.pass(300);
    assert!(a.app.find(text_contains("cannot be undone")).is_some());
    a.app.click(role_name(Role::Button, "Delete"));
    a.pass(600);
    assert_ne!(newest(&a), seq);
}

#[test]
fn a_reaction_is_added_and_taken_back() {
    let mut a = start();
    let seq = newest(&a);
    let mine = |a: &Alder| {
        a.client.main.data.with_untracked(|d| {
            let at = d.index_of(seq).expect("loaded");
            d.messages[at]
                .reactions
                .iter()
                .find(|r| &*r.emoji == "👍")
                .map(|r| (r.count, r.mine))
        })
    };
    assert_eq!(mine(&a), Some((4, false)));
    a.app.click(test_id(format!("reaction-{seq}-👍")));
    a.pass(400);
    assert_eq!(mine(&a), Some((5, true)));
    a.app.click(test_id(format!("reaction-{seq}-👍")));
    a.pass(400);
    assert_eq!(mine(&a), Some((4, false)));
}

#[test]
fn drafts_stay_with_their_channel() {
    let mut a = start();
    a.app.click(test_id("composer"));
    a.app.type_text("half a thought");
    let laser = a
        .client
        .channels
        .with_untracked(|c| {
            c.values()
                .find(|c| &*c.name == "laser" && c.community == Some(0))
                .map(|c| c.id)
        })
        .expect("a laser channel");
    a.client.open(a.client.main, laser);
    a.pass(400);
    assert!(a.client.main.draft.with_untracked(Document::is_empty));
    a.client.open(a.client.main, BIG_CHANNEL);
    a.pass(400);
    assert_eq!(
        a.client.main.draft.with_untracked(Document::plain_text),
        "half a thought"
    );
}

#[test]
fn ctrl_k_goes_to_a_channel_by_name() {
    let mut a = start();
    a.app.key("Ctrl+K");
    a.pass(300);
    a.app.type_text("laser");
    a.pass(200);
    a.app.key("Enter");
    a.pass(500);
    let channel = a
        .client
        .channel(a.client.main.channel.get_untracked())
        .expect("open");
    assert_eq!(&*channel.name, "laser");
    assert_eq!(channel.community, Some(0));
    assert!(a.app.find(test_id("switcher")).is_none());
}

#[test]
fn search_jumps_to_a_message_far_back() {
    let mut a = start();
    a.app.key("Ctrl+F");
    a.pass(300);
    a.app.type_text("G28");
    a.app.key("Enter");
    a.pass(800);
    let hits = a
        .client
        .found
        .with_untracked(|f| f.as_ref().map_or(0, |f| f.1.len()));
    assert!(hits > 0);
    let oldest = a
        .client
        .found
        .with_untracked(|f| {
            f.as_ref().and_then(|(_, hits)| {
                hits.iter()
                    .filter(|h| h.message.channel == BIG_CHANNEL)
                    .map(|h| h.message.seq)
                    .min()
            })
        })
        .expect("a hit in the big channel");
    a.client.main.reveal(a.client, oldest);
    a.pass(800);
    let found = a
        .app
        .find(test_id(format!("message-{oldest}")))
        .expect("the message that was jumped to");
    let list = a.app.find(test_id("timeline")).expect("the timeline");
    let (found, list) = (a.app.ui().bounds(found), a.app.ui().bounds(list));
    let (found, list) = (found.expect("laid out"), list.expect("laid out"));
    let off = (found.y + found.height / 2.0) - (list.y + list.height / 2.0);
    // Its row may start with a day line, and the list has room below.
    assert!(off.abs() < 40.0, "not in the middle: {off}");
    let newer = a.client.main.data.with_untracked(|d| d.newer);
    assert!(newer, "history after it is not loaded");
    a.app.click(test_id("jump-latest"));
    a.pass(800);
    assert_eq!(newest(&a), 199_999);
}

#[test]
fn scrolling_up_loads_older_pages_and_keeps_memory_bounded() {
    let mut a = start();
    let first = |a: &Alder| {
        a.client
            .main
            .data
            .with_untracked(|d| d.messages.first().map_or(0, |m| m.seq))
    };
    let at_start = first(&a);
    for _ in 0..40 {
        a.app.scroll(test_id("timeline"), Point::new(0.0, 2000.0));
        a.pass(200);
    }
    let loaded = a.client.main.data.with_untracked(|d| d.messages.len());
    assert!(first(&a) + 500 < at_start, "{} {at_start}", first(&a));
    assert!(loaded <= crate::store::MOST, "{loaded}");
    assert!(
        a.client.main.data.with_untracked(|d| d.newer),
        "the newest end was let go"
    );
    for _ in 0..60 {
        a.app.scroll(test_id("timeline"), Point::new(0.0, -2000.0));
        a.pass(200);
    }
    assert_eq!(newest(&a), 199_999);
}

#[test]
fn what_is_typed_offline_waits_and_the_channel_catches_up() {
    let mut a = start();
    a.client.send(Request::Unplug(true));
    a.pass(500);
    assert!(!a.client.connected.get_untracked());
    assert!(a.app.find(text_contains("Connection lost")).is_some());
    a.app.click(test_id("composer"));
    a.app.type_text("sent into the void");
    a.app.key("Enter");
    assert_eq!(pending(&a), 1);
    // Nobody answers, so it is marked after a while.
    a.pass(13_000);
    assert!(a.app.find(text_contains("Not sent")).is_some());
    a.client.send(Request::Unplug(false));
    a.pass(2000);
    assert!(a.client.connected.get_untracked());
    assert!(a.app.find(text_contains("Connection lost")).is_none());
    a.app.click(role_name(Role::Button, "Try again"));
    a.pass(800);
    assert_eq!(pending(&a), 0);
}

#[test]
fn made_up_traffic_arrives_and_counts() {
    let config = Config {
        traffic: true,
        pace: 300,
        ..quiet()
    };
    let mut a = Alder::start(1280.0, 820.0, 1.0, false, config);
    let before = newest(&a);
    a.pass(20_000);
    assert!(newest(&a) > before);
    let (unread, mentions) = a.client.place_badge(Place::Community(0));
    let _ = mentions;
    assert!(unread);
}

#[test]
fn a_quiet_app_sleeps() {
    let mut a = start();
    a.app.click(test_id("composer"));
    a.pass(2000);
    a.app.click(test_id(format!("message-{}", newest(&a))));
    a.pass(20_000);
    assert!(
        matches!(a.app.wakeup(), Wakeup::Idle),
        "{:?}",
        a.app.wakeup()
    );
    let frames = a.app.stats();
    a.app.advance(30_000);
    assert_eq!(a.app.stats(), frames);
}

#[test]
fn arrows_move_between_messages_and_r_replies() {
    let mut a = start();
    let seq = newest(&a);
    let row = a
        .app
        .find(test_id(format!("message-{seq}")))
        .expect("newest");
    let handle = a
        .client
        .main
        .rows_focus
        .get_untracked()
        .borrow()
        .get(&seq)
        .copied()
        .expect("registered");
    mara::reactive::batch(|| {});
    let _ = (row, handle);
    a.app.click(test_id("composer"));
    // Back from the composer: the newest message is the one Tab stop.
    a.app.key("Shift+Tab");
    a.app.key("Shift+Tab");
    for _ in 0..6 {
        if a.app.ui().focused() == Some(row) {
            break;
        }
        a.app.key("Shift+Tab");
    }
    assert_eq!(
        a.app.ui().focused(),
        Some(row),
        "newest message reached by Tab"
    );
    a.app.key("ArrowUp");
    a.app.key("r");
    a.pass(200);
    let target = match a.client.main.mode.get_untracked() {
        Mode::Reply(seq) => seq,
        other => panic!("{other:?}"),
    };
    assert!(target < seq);
}

#[test]
fn categories_fold_and_move() {
    let mut a = start();
    let order = |a: &Alder| {
        a.client
            .community(0)
            .map(|c| c.categories.iter().map(|k| k.id).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    let before = order(&a);
    a.app.click(test_id(format!("category-{}", before[1])));
    a.pass(200);
    assert!(a.client.collapsed.get_untracked().contains(&before[1]));
    a.app.key("Ctrl+Alt+ArrowUp");
    a.pass(200);
    assert_eq!(order(&a)[..2], [before[1], before[0]]);
}

#[test]
fn a_popped_out_channel_follows_along() {
    let mut a = start();
    let feeds = |a: &Alder| a.client.feeds.with_untracked(Vec::len);
    assert_eq!(feeds(&a), 1);
    let client = a.client;
    let laser = client
        .channels
        .with_untracked(|c| {
            c.values()
                .find(|c| &*c.name == "laser" && c.community == Some(0))
                .map(|c| c.id)
        })
        .expect("a laser channel");
    let link = a.link.clone();
    let mut popped = mara_testing::TestApp::builder()
        .size(560.0, 720.0)
        .verify_damage(false)
        .build(|cx| crate::desktop::popped(cx, client, laser, 560.0));
    assert_eq!(feeds(&a), 2);
    let events = link.pass(600);
    client.apply(events);
    popped.advance(400);
    assert!(popped.find(test_id("composer")).is_some());
    assert!(popped.find(test_id("timeline")).is_some());
    drop(popped);
    assert_eq!(feeds(&a), 1);
    a.pass(100);
}

#[test]
fn links_parse() {
    use crate::desktop::{Target, parse_link};
    assert_eq!(
        parse_link("alder://message/2/1999"),
        Some(Target {
            channel: 2,
            message: Some(1999)
        })
    );
    assert_eq!(
        parse_link("alder://channel/12/"),
        Some(Target {
            channel: 12,
            message: None
        })
    );
    for bad in [
        "alder://message/2",
        "alder://channel/x",
        "https://channel/1",
        "alder://channel/1/2",
    ] {
        assert_eq!(parse_link(bad), None, "{bad}");
    }
}

#[test]
fn a_thousand_emoji_can_be_searched_and_put_into_the_draft() {
    let mut a = start();
    a.app.click(role_name(Role::Button, "Emoji"));
    a.pass(400);
    assert!(crate::ui::emoji::all().len() > 1500);
    a.app.type_text("honey");
    a.pass(200);
    a.app.key("Enter");
    a.pass(300);
    assert!(
        a.client
            .main
            .draft
            .with_untracked(Document::plain_text)
            .contains('🍯')
    );
}

#[test]
fn the_narrow_window_keeps_the_conversation_and_hides_the_rest() {
    let mut a = Alder::start(480.0, 700.0, 1.0, false, quiet());
    assert!(a.app.find(test_id("members")).is_none());
    assert!(a.app.find(test_id("channel-list")).is_none());
    a.app.click(role_name(Role::Button, "Channels"));
    a.pass(400);
    assert!(a.app.find(test_id("channel-list")).is_some());
    let laser = a
        .client
        .channels
        .with_untracked(|c| {
            c.values()
                .find(|c| &*c.name == "laser" && c.community == Some(0))
                .map(|c| c.id)
        })
        .expect("a laser channel");
    a.app.click(test_id(format!("channel-{laser}")));
    a.pass(500);
    assert_eq!(a.client.main.channel.get_untracked(), laser);
    assert!(
        a.app.find(test_id("channel-list")).is_none(),
        "the drawer closed"
    );
    let rows = a.client.main.rows.with_untracked(Vec::len);
    assert!(rows > 1);
    assert!(
        a.client
            .main
            .rows
            .with_untracked(|r| matches!(r.first(), Some(Row::Top { .. })))
    );
    a.healthy();
}

#[test]
fn the_zoom_setting_scales_the_whole_window_and_clicks_still_land() {
    let mut a = start();
    a.client.settings.zoom.set(1.25);
    a.pass(400);
    assert_eq!(a.app.ui().zoom(), 1.25);
    assert_eq!(a.app.ui().viewport().0.width, 1280.0 / 1.25);
    a.app.click(role_name(Role::Button, "Search"));
    a.pass(400);
    assert!(a.app.find(test_id("search-input")).is_some());
    a.healthy();
}

#[test]
fn a_picker_stands_above_the_composer_and_its_button_closes_it_again() {
    let mut a = start();
    let composer = a.app.find(test_id("composer")).expect("the composer");
    let field = a.app.ui().bounds(composer).expect("laid out");
    for name in ["Emoji", "Stickers"] {
        let dialog = role_name(Role::Dialog, name);
        a.app.click(role_name(Role::Button, name));
        a.pass(400);
        let panel = a.app.find(dialog.clone()).expect("the picker opened");
        let panel = a.app.ui().bounds(panel).expect("laid out");
        let button = a.app.find(role_name(Role::Button, name)).expect("button");
        let button = a.app.ui().bounds(button).expect("laid out");
        // Clear of the card around the field, by the gap of a popover.
        assert!(
            panel.bottom() <= field.y - 6.0,
            "{name}: {panel:?} {field:?}"
        );
        assert!((panel.right() - button.right()).abs() < 1.0, "{name}");
        a.app.click(role_name(Role::Button, name));
        a.pass(400);
        assert!(a.app.find(dialog).is_none(), "{name} stayed open");
    }
    a.healthy();
}

#[test]
fn an_emoji_goes_in_at_the_caret_and_the_composer_keeps_the_keyboard() {
    let mut a = start();
    a.app.click(test_id("composer"));
    a.app.type_text("tea time");
    for _ in 0..5 {
        a.app.key("ArrowLeft");
    }
    a.app.click(role_name(Role::Button, "Emoji"));
    a.pass(300);
    a.app.type_text("coffee");
    a.app.key("Enter");
    a.pass(400);
    a.app.type_text("!");
    assert_eq!(
        a.client.main.draft.with_untracked(Document::plain_text),
        "tea\u{2615}\u{fe0f}! time"
    );
    a.healthy();
}

#[test]
fn a_profile_can_mention_its_person_in_the_draft() {
    let mut a = start();
    a.app.click(test_id("composer"));
    a.app.type_text("ask ");
    a.app.click(text_contains("Ada Falk"));
    a.pass(400);
    a.app.click(role_name(Role::Button, "Mention"));
    a.pass(400);
    a.app.type_text("today");
    let draft = a.client.main.draft.with_untracked(Clone::clone);
    assert_eq!(draft.plain_text(), "ask @Ada Falk today");
    assert_eq!(draft.objects().count(), 1);
    a.healthy();
}

#[test]
fn reacting_with_the_keyboard_keeps_the_keyboard_on_the_reaction() {
    let mut a = start();
    let seq = newest(&a);
    a.app.click(test_id("composer"));
    let chip = test_id(format!("reaction-{seq}-\u{1f44d}"));
    let on_chip = |a: &Alder| a.app.ui().focused() == a.app.find(chip.clone());
    for _ in 0..8 {
        if on_chip(&a) {
            break;
        }
        a.app.key("Shift+Tab");
    }
    assert!(on_chip(&a), "the reaction was not reached by Tab");
    let before = a.app.find(chip.clone());
    // Twice: added, then taken back, the row rebuilt each time.
    for _ in 0..2 {
        a.app.key("Enter");
        a.pass(200);
        assert!(on_chip(&a), "{}", a.app.tree());
    }
    assert_ne!(a.app.find(chip.clone()), before, "nothing was rebuilt");
    a.healthy();
}

fn channel_named(a: &Alder, name: &str) -> u32 {
    a.client
        .channels
        .with_untracked(|c| {
            c.values()
                .find(|c| &*c.name == name && c.community == Some(0))
                .map(|c| c.id)
        })
        .expect("a channel of that name")
}

#[test]
fn a_channel_left_while_reading_further_up_opens_where_it_was() {
    let mut a = start();
    a.app.scroll(test_id("timeline"), Point::new(0.0, 700.0));
    a.pass(600);
    let was = a.client.main.seen.get_untracked().expect("rows in view");
    assert_ne!(was.last, RowKey::Message(199_999), "it is not at its end");

    let laser = channel_named(&a, "laser");
    a.client.open(a.client.main, laser);
    a.pass(600);
    a.client.open(a.client.main, BIG_CHANNEL);
    a.pass(600);
    let is = a.client.main.seen.get_untracked().expect("rows in view");
    assert_eq!(
        (is.first, is.first_top, is.last),
        (was.first, was.first_top, was.last)
    );

    // Left at its end, it opens at its end.
    a.app.click(test_id("jump-latest"));
    a.pass(600);
    a.client.open(a.client.main, laser);
    a.pass(600);
    a.client.open(a.client.main, BIG_CHANNEL);
    a.pass(600);
    let is = a.client.main.seen.get_untracked().expect("rows in view");
    assert_eq!(is.last, RowKey::Message(199_999));
}

#[test]
fn only_what_was_on_screen_is_marked_as_read() {
    let mut a = start();
    let (channel, before) = a
        .client
        .channels
        .with_untracked(|c| {
            c.keys()
                .map(|&id| (id, a.client.badge(id)))
                .filter(|(id, b)| *id != BIG_CHANNEL && b.unread() > 25)
                .min_by_key(|(id, _)| *id)
        })
        .expect("a channel with a screen and more unread");
    a.client.open(a.client.main, channel);
    a.pass(1000);
    let after = a.client.badge(channel);
    assert!(after.read > before.read, "what shows is read");
    assert!(after.unread() > 0, "what is further down is not: {after:?}");

    for _ in 0..40 {
        a.app.scroll(test_id("timeline"), Point::new(0.0, -600.0));
        a.pass(100);
    }
    let end = a.client.badge(channel);
    assert_eq!((end.unread(), end.mentions), (0, 0), "read to the end");
    a.healthy();
}

#[test]
fn a_photo_opens_in_the_viewer_and_closes_with_the_mouse() {
    let mut a = start();
    // Some message in view carries a photo; scroll back until one does.
    // The middle of a photo that is wholly on screen.
    let on_screen = |a: &Alder| {
        a.app
            .find_all(mara_testing::role(Role::Button))
            .into_iter()
            .filter(|&id| {
                a.app
                    .ui()
                    .aria_label(id)
                    .is_some_and(|label| label.starts_with("Open image "))
            })
            .filter_map(|id| a.app.ui().bounds(id))
            .map(|b| b.center())
            .find(|at| at.y > 80.0 && at.y < 700.0)
    };
    let mut found = None;
    for _ in 0..80 {
        found = on_screen(&a);
        if found.is_some() {
            break;
        }
        a.app.scroll(test_id("timeline"), (0.0, 300.0));
        a.pass(100);
    }
    let at = found.expect("a photo in the history");
    a.app.click_at(at.x, at.y);
    // Decoded off the UI thread.
    for _ in 0..200 {
        a.pass(50);
        std::thread::sleep(std::time::Duration::from_millis(2));
        if a.app.find(role_name(Role::Button, "Close")).is_some() {
            break;
        }
    }
    assert!(
        a.app
            .find(role_name(Role::Dialog, "Image viewer"))
            .is_some()
    );
    a.app.click(role_name(Role::Button, "Close"));
    a.pass(400);
    assert!(
        a.app
            .find(role_name(Role::Dialog, "Image viewer"))
            .is_none()
    );
    a.healthy();
}

#[test]
fn channels_and_categories_are_dragged_to_another_place() {
    let mut a = start();
    let layout = |a: &Alder| {
        a.client
            .community(0)
            .map(|c| {
                c.categories
                    .iter()
                    .map(|k| (k.id, k.channels.clone()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    let before = layout(&a);
    let middle = |a: &Alder, id: String| {
        let node = a.app.find(test_id(id)).expect("a row");
        a.app.ui().bounds(node).expect("laid out").center()
    };
    // The second channel of the first category, down into the second.
    let moved = before[0].1[1];
    let target = before[1].1[0];
    let from = middle(&a, format!("channel-{moved}"));
    let to = middle(&a, format!("channel-{target}"));
    a.app.drag((from.x, from.y), (to.x, to.y + 14.0));
    a.pass(200);
    let after = layout(&a);
    assert!(!after[0].1.contains(&moved), "{after:?}");
    assert_eq!(after[1].1[1], moved);
    assert_eq!(
        a.client.main.channel.get_untracked(),
        BIG_CHANNEL,
        "not opened"
    );

    // A category above the first one.
    let first = middle(&a, format!("category-{}", after[0].0));
    let second = middle(&a, format!("category-{}", after[1].0));
    a.app.drag((second.x, second.y), (first.x, first.y - 14.0));
    a.pass(200);
    assert_eq!(layout(&a)[0].0, after[1].0);
    assert_eq!(layout(&a)[1].0, after[0].0);
    a.healthy();
}
