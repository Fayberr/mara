use crate::record::{Answer, Check, FILE, Record, STEPS, Status, asked, keep_earlier};
use crate::session::{Session, watch_hidden};
use crate::{shell, win};
use mara::prelude::*;
use mara::types::IntRect;
use mara_testing::lint::LintRule;
use mara_testing::{TestApp, role_name, test_id, text_contains};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// An empty folder of its own, gone at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mara-check-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn result(&self) -> String {
        std::fs::read_to_string(self.0.join(FILE)).expect("the file is there")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Setup {
    size: (f32, f32),
    scale: f32,
    text: f32,
}

const USUAL: Setup = Setup {
    size: (1120.0, 780.0),
    scale: 1.0,
    text: 1.0,
};

fn open(record: Record, folders: Vec<PathBuf>, setup: &Setup) -> (TestApp, Session) {
    let slot = Rc::new(Cell::new(None));
    let out = slot.clone();
    let app = TestApp::builder()
        .size(setup.size.0, setup.size.1)
        .scale(setup.scale)
        .text_scale(setup.text)
        .build(move |cx| {
            let session = Session::new(cx, record, folders);
            cx.provide_context(crate::frames::Frames::default());
            out.set(Some(session));
            shell::view(cx, session)
        });
    (app, slot.take().expect("mounted"))
}

fn say(app: &mut TestApp, name: &str) {
    app.click(role_name(Role::Button, name));
    app.advance(400);
}

#[test]
fn answers_go_into_the_file_and_can_be_changed() {
    let folder = Folder::new("flow");
    let missing = folder.0.join("not there");
    let (mut app, session) = open(Record::default(), vec![missing, folder.0.clone()], &USUAL);
    assert!(app.find("Step 1 of 12").is_some());
    say(&mut app, "Looks right");
    assert!(app.find("Step 2 of 12").is_some());
    say(&mut app, "Something is wrong");
    app.type_text("The taskbar stays \u{fc}ber it");
    app.key("Enter");
    app.type_text("second line");
    say(&mut app, "Save and go on");
    say(&mut app, "Skip");
    let text = folder.result();
    assert!(
        text.contains("1. Title bar and edges\r\n   answer: looks right ("),
        "{text}"
    );
    assert!(text.contains("answer: SOMETHING IS WRONG"), "{text}");
    assert!(
        text.contains("stays \u{fc}ber it\r\n         second line"),
        "{text}"
    );
    assert!(
        text.contains("3. Small window on top\r\n   answer: skipped"),
        "{text}"
    );
    assert!(
        text.contains("1 look right, 1 wrong, 1 skipped, 9 not answered"),
        "{text}"
    );

    // Back to the second one, with the note still there, and another answer.
    say(&mut app, "Back");
    say(&mut app, "Back");
    assert!(app.find("Step 2 of 12").is_some());
    say(&mut app, "Cancel");
    say(&mut app, "Looks right");
    let text = folder.result();
    assert!(
        !text.contains("SOMETHING IS WRONG") && !text.contains("\u{fc}ber it"),
        "{text}"
    );

    // Any step from the list, and the end.
    app.click(test_id("step-12"));
    app.advance(400);
    say(&mut app, "Something is wrong");
    app.type_text("blurred");
    say(&mut app, "Save and go on");
    assert!(app.find("Thank you!").is_some());
    assert!(app.find("blurred").is_some());
    assert!(
        app.find(text_contains("8 steps are still without an answer"))
            .is_some()
    );
    assert_eq!(session.current.get_untracked(), STEPS);
}

#[test]
fn the_last_step_answers_itself_with_one_screen() {
    let folder = Folder::new("one");
    let (mut app, session) = open(Record::default(), vec![folder.0.clone()], &USUAL);
    let screen = MonitorInfo {
        id: mara::types::MonitorId::new("one"),
        name: None,
        bounds_px: IntRect::new(0, 0, 1920, 1080),
        work_area_px: IntRect::new(0, 0, 1920, 1040),
        scale: 1.0,
        primary: true,
    };
    session.screens.set(vec![screen]);
    app.click(test_id("step-11"));
    app.advance(400);
    say(&mut app, "Looks right");
    assert!(app.find("Thank you!").is_some());
    let last = session.record.with_untracked(|r| r.steps[11].answer);
    assert_eq!(last, Answer::Skipped);
}

fn filled() -> Record {
    let mut record = Record::default();
    record.set_fact("System", "Windows 11, build 1".into());
    let long = "The window jumped to the left when I let go of it, and the line at the bottom was \
                gray instead of black. "
        .repeat(8);
    for (i, step) in record.steps.iter_mut().enumerate() {
        (step.answer, step.note) = match i % 4 {
            0 => (Answer::Right, String::new()),
            1 => (Answer::Wrong, format!("{long}\nback\\slash")),
            2 => (Answer::Skipped, String::new()),
            _ => (Answer::Open, String::new()),
        };
    }
    record.set_check(
        1,
        Check {
            key: "back".into(),
            label: "Afterwards the window is where it was".into(),
            status: Status::Differs,
            detail: "1200 x 800 at 10, 20, before 1200 x 800 at 8, 20".into(),
        },
    );
    record.set_check(
        1,
        Check {
            key: "button".into(),
            label: "Full screen with the button covers the whole screen".into(),
            status: Status::Ok,
            detail: "content 2560 x 1440 at 0, 0".into(),
        },
    );
    record.event(1, "on by F11".into());
    record
}

#[test]
fn a_record_survives_the_way_to_a_new_process() {
    let mut record = filled();
    record.steps[1].note.push_str("\ta tab \\t");
    record.steps[3]
        .errors
        .push("index out of bounds (files.rs:7)".into());
    record.current = 3;
    let line = record.pack();
    assert!(!line.contains('\n'));
    assert_eq!(Record::unpack(&line), Some(record.clone()));
    assert_eq!(Record::unpack(&line[..line.len() / 2]), None);
    assert_eq!(Record::unpack(""), None);

    // The step that failed says so and waits to be asked before it runs again.
    let (mut app, _) = open(record, vec![], &USUAL);
    assert!(app.find(text_contains("index out of bounds")).is_some());
    assert!(app.find("Open one file").is_none());
    say(&mut app, "Try this step again");
    assert!(app.find("Open one file").is_some());
}

#[test]
fn an_earlier_file_gets_another_name() {
    let folder = Folder::new("earlier");
    for text in ["first", "second"] {
        std::fs::write(folder.0.join(FILE), text).expect("writes");
        keep_earlier(std::slice::from_ref(&folder.0));
    }
    let read = |n: u32| {
        let name = format!("mara-check-result-earlier-{n}.txt");
        std::fs::read_to_string(folder.0.join(name)).expect("kept")
    };
    assert_eq!((read(1).as_str(), read(2).as_str()), ("first", "second"));
    assert!(!folder.0.join(FILE).exists());
}

#[test]
fn settings_that_are_not_back_are_named() {
    let mut record = Record::default();
    record.set_fact("Text size at the start", "100 %".into());
    record.set_fact("Text size now", "120 %".into());
    record.set_fact("Transparency at the start", "on".into());
    record.set_fact("Transparency now", "on".into());
    assert_eq!(
        crate::steps::system::not_back(&record),
        ["the text size (100 %)"]
    );
    let (app, _) = open(record, vec![], &USUAL);
    assert!(
        app.find(text_contains("set back in Windows: the text size (100 %)"))
            .is_some()
    );
}

#[test]
fn windows_are_told_apart_by_how_they_changed() {
    use crate::steps::window::{pulled, snapped};
    let start = IntRect::new(100, 100, 800, 600);
    let right = IntRect::new(100, 100, 900, 600);
    let corner = IntRect::new(60, 80, 840, 620);
    assert_eq!(pulled(start, right), ["right"]);
    assert_eq!(pulled(start, corner), ["left", "top"]);
    assert!(pulled(start, IntRect::new(90, 90, 830, 640)).is_empty());
    let place = |window| win::Place {
        window,
        work: IntRect::new(0, 0, 1920, 1040),
        scale: 1.0,
        ..win::Place::default()
    };
    assert_eq!(
        snapped(&place(IntRect::new(-7, 0, 974, 1047))),
        Some("left")
    );
    assert_eq!(
        snapped(&place(IntRect::new(960, 0, 960, 1040))),
        Some("right")
    );
    assert_eq!(snapped(&place(IntRect::new(0, 0, 1920, 1040))), None);
    assert_eq!(snapped(&place(start)), None);
}

/// Every page in light and dark. `MARA_LOOK=folder` keeps the pictures to look at.
fn draw_all(setup: Setup) {
    let folder = std::env::var_os("MARA_LOOK").map(PathBuf::from);
    for dark in [false, true] {
        let (mut app, session) = open(filled(), vec![], &setup);
        session.dark.set(dark);
        for step in 0..=STEPS {
            session.go(step);
            app.advance(700);
            let title = match step {
                STEPS => "Thank you!".to_owned(),
                _ => format!("Step {} of {STEPS}", step + 1),
            };
            assert!(app.find(title.as_str()).is_some(), "{title}");
            // At twice the size a name of two long words leaves one of them alone, which is fine.
            let report = match setup.text > 1.0 {
                true => app
                    .lint_builder()
                    .allow_rule(LintRule::OrphanWord, "large text")
                    .run(),
                false => app.lint(),
            };
            assert!(
                report.is_clean(),
                "step {}: {:#?}",
                step + 1,
                report.findings()
            );
            if let Some(folder) = &folder {
                let theme = if dark { "dark" } else { "light" };
                let file = format!(
                    "{:02}-{theme}-{}-text{}.png",
                    step + 1,
                    setup.scale * 100.0,
                    setup.text * 100.0
                );
                let path = Path::new(folder).join(file);
                app.pixels().save(&path).expect("writes");
            }
        }
    }
}

#[test]
fn every_page_at_100() {
    draw_all(USUAL);
}

#[test]
fn every_page_at_125() {
    draw_all(Setup {
        scale: 1.25,
        ..USUAL
    });
}

#[test]
fn every_page_at_200_on_a_small_screen() {
    draw_all(Setup {
        size: (912.0, 472.0),
        scale: 2.0,
        text: 1.0,
    });
}

#[test]
fn every_page_with_large_text() {
    draw_all(Setup {
        size: (1120.0, 780.0),
        scale: 1.0,
        text: 2.0,
    });
}

#[test]
fn f11_and_esc_work_while_nothing_has_the_keyboard() {
    let (mut app, session) = open(Record::default(), Vec::new(), &USUAL);
    app.key("F11");
    assert!(session.full.get_untracked(), "before anything was clicked");
    app.advance(400);
    app.key("Escape");
    assert!(!session.full.get_untracked());
    app.advance(400);

    // The button that had the keyboard is gone once full screen begins.
    app.click(test_id("step-2"));
    app.advance(400);
    // The first one with that name is the entry in the list.
    let button = app.find_all(role_name(Role::Button, "Full screen"))[1];
    let at = app.ui().bounds(button).expect("laid out").center();
    app.click_at(at.x, at.y);
    assert!(session.full.get_untracked());
    app.key("Escape");
    assert!(!session.full.get_untracked(), "after the button");
    app.advance(400);
    app.click(text_contains("What you should see"));
    app.key("F11");
    assert!(session.full.get_untracked(), "after a click on plain text");
}

#[test]
fn a_window_that_was_put_away_is_noticed_when_it_is_back() {
    let told = Rc::new(std::cell::RefCell::new(Vec::new()));
    let (out, slot) = (told.clone(), Rc::new(Cell::new(None)));
    let give = slot.clone();
    let mut app = TestApp::builder().build(move |cx| {
        let hidden = cx.signal(false);
        give.set(Some(hidden));
        watch_hidden(cx, hidden, move |hidden| out.borrow_mut().push(hidden));
        column()
    });
    let hidden: Signal<bool> = slot.take().expect("mounted");
    app.advance(100);
    assert!(told.borrow().is_empty());
    // No frame in between, as with a minimized window.
    hidden.set(true);
    hidden.set(false);
    app.advance(100);
    assert_eq!(told.borrow().last(), Some(&false));
}

#[test]
fn a_hidden_taskbar_keeps_one_pixel() {
    use crate::steps::window::room;
    let screen = IntRect::new(0, 0, 2560, 1440);
    assert_eq!(
        room(screen, [false, false, false, true]),
        IntRect::new(0, 0, 2560, 1439)
    );
    assert_eq!(
        room(screen, [true, false, false, false]),
        IntRect::new(1, 0, 2559, 1440)
    );
    assert_eq!(room(screen, [false; 4]), screen);
}

#[test]
fn only_the_steps_asked_for_are_shown_and_written() {
    let of = |words: &[&str]| asked(words.iter().map(|w| (*w).to_owned()));
    assert_eq!(of(&["--steps", "11, 1,2,2"]), Some(vec![0, 1, 10]));
    assert_eq!(of(&["--steps=5"]), Some(vec![4]));
    assert_eq!(of(&["--steps", "0,13,x"]), None);
    assert_eq!(of(&["--steps"]), None);
    assert_eq!(of(&[]), None);

    let folder = Folder::new("asked");
    let record = Record::of(vec![1, 4, 10]);
    assert_eq!(Record::unpack(&record.pack()), Some(record.clone()));
    let (mut app, session) = open(record, vec![folder.0.clone()], &USUAL);
    assert!(app.find("Step 2").is_some());
    assert!(app.find(test_id("step-3")).is_none());
    say(&mut app, "Looks right");
    assert!(app.find("Step 5").is_some());
    say(&mut app, "Back");
    assert!(app.find("Step 2").is_some());
    say(&mut app, "Looks right");
    say(&mut app, "Skip");
    say(&mut app, "Looks right");
    assert_eq!(session.current.get_untracked(), STEPS);
    let text = folder.result();
    assert!(
        text.contains("2 look right, 0 wrong, 1 skipped, 0 not answered"),
        "{text}"
    );
    assert!(
        text.contains("\n11. Movement") && !text.contains("\n3. "),
        "{text}"
    );
}
