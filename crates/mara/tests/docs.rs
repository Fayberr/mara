//! Verifies that docs/GUIDE.md and docs/AGENT_GUIDE.md stay in sync with
//! compiled examples, and runs every guide example headless.

use mara_testing::{Damage, Role, TestApp, role_name, test_id, text_contains};
use std::fs;
use std::path::Path;

#[cfg(feature = "3d")]
#[allow(dead_code)]
#[path = "../examples/guide_3d.rs"]
mod guide_3d;
#[allow(dead_code)]
#[path = "../examples/guide_animation.rs"]
mod guide_animation;
#[allow(dead_code)]
#[path = "../examples/guide_async.rs"]
mod guide_async;
#[allow(dead_code)]
#[path = "../examples/guide_box_details.rs"]
mod guide_box_details;
#[allow(dead_code)]
#[path = "../examples/guide_boxes.rs"]
mod guide_boxes;
#[allow(dead_code)]
#[path = "../examples/guide_canvas.rs"]
mod guide_canvas;
#[allow(dead_code)]
#[path = "../examples/guide_cells.rs"]
mod guide_cells;
#[allow(dead_code)]
#[path = "../examples/guide_color.rs"]
mod guide_color;
#[allow(dead_code)]
#[path = "../examples/guide_container.rs"]
mod guide_container;
#[allow(dead_code)]
#[path = "../examples/guide_date.rs"]
mod guide_date;
#[allow(dead_code)]
#[path = "../examples/guide_direction.rs"]
mod guide_direction;
#[allow(dead_code)]
#[path = "../examples/guide_drawing.rs"]
mod guide_drawing;
#[allow(dead_code)]
#[path = "../examples/guide_effects.rs"]
mod guide_effects;
#[cfg(feature = "export")]
#[allow(dead_code)]
#[path = "../examples/guide_export.rs"]
mod guide_export;
#[allow(dead_code)]
#[path = "../examples/guide_flip_card.rs"]
mod guide_flip_card;
#[allow(dead_code)]
#[path = "../examples/guide_flow.rs"]
mod guide_flow;
#[allow(dead_code)]
#[path = "../examples/guide_input.rs"]
mod guide_input;
#[allow(dead_code)]
#[path = "../examples/guide_layout.rs"]
mod guide_layout;
#[allow(dead_code)]
#[path = "../examples/guide_lists.rs"]
mod guide_lists;
#[cfg(feature = "gltf")]
#[allow(dead_code)]
#[path = "../examples/guide_model.rs"]
mod guide_model;
#[allow(dead_code)]
#[path = "../examples/guide_movement.rs"]
mod guide_movement;
#[allow(dead_code)]
#[path = "../examples/guide_number.rs"]
mod guide_number;
#[allow(dead_code)]
#[path = "../examples/guide_overlays.rs"]
mod guide_overlays;
#[cfg(feature = "effects")]
#[allow(dead_code)]
#[path = "../examples/guide_own_effects.rs"]
mod guide_own_effects;
#[allow(dead_code)]
#[path = "../examples/guide_own_look.rs"]
mod guide_own_look;
#[allow(dead_code)]
#[path = "../examples/guide_perf.rs"]
mod guide_perf;
#[allow(dead_code)]
#[path = "../examples/guide_pointer.rs"]
mod guide_pointer;
#[allow(dead_code)]
#[path = "../examples/guide_reading_list.rs"]
mod guide_reading_list;
#[allow(dead_code)]
#[path = "../examples/guide_safe_area.rs"]
mod guide_safe_area;
#[allow(dead_code)]
#[path = "../examples/guide_scrollbar.rs"]
mod guide_scrollbar;
#[allow(dead_code)]
#[path = "../examples/guide_select.rs"]
mod guide_select;
#[allow(dead_code)]
#[path = "../examples/guide_shared.rs"]
mod guide_shared;
#[allow(dead_code)]
#[path = "../examples/guide_signals.rs"]
mod guide_signals;
#[allow(dead_code)]
#[path = "../examples/guide_sizes.rs"]
mod guide_sizes;
#[allow(dead_code)]
#[path = "../examples/guide_snap.rs"]
mod guide_snap;
#[allow(dead_code)]
#[path = "../examples/guide_split.rs"]
mod guide_split;
#[allow(dead_code)]
#[path = "../examples/guide_styling.rs"]
mod guide_styling;
#[allow(dead_code)]
#[path = "../examples/guide_system_look.rs"]
mod guide_system_look;
#[allow(dead_code)]
#[path = "../examples/guide_table.rs"]
mod guide_table;
#[allow(dead_code)]
#[path = "../examples/guide_testing.rs"]
mod guide_testing;
#[allow(dead_code)]
#[path = "../examples/guide_text.rs"]
mod guide_text;
#[allow(dead_code)]
#[path = "../examples/guide_theme.rs"]
mod guide_theme;
#[allow(dead_code)]
#[path = "../examples/guide_video.rs"]
mod guide_video;
#[allow(dead_code)]
#[path = "../examples/guide_window_bar.rs"]
mod guide_window_bar;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
}

fn normalize(src: &str) -> String {
    src.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn extract_rust_blocks(markdown: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut lines = markdown.lines().enumerate();
    while let Some((line_no, line)) = lines.next() {
        let trimmed = line.trim();
        if trimmed == "```rust" {
            let mut body = Vec::new();
            for (_, inner) in lines.by_ref() {
                if inner.trim() == "```" {
                    break;
                }
                body.push(inner);
            }
            blocks.push((format!("line {}", line_no + 1), body.join("\n")));
        }
    }
    blocks
}

#[test]
fn guide_rust_blocks_match_compiled_examples() {
    let root = repo_root();
    let guide = fs::read_to_string(root.join("docs/GUIDE.md")).expect("read GUIDE.md");
    let blocks = extract_rust_blocks(&guide);
    assert!(
        blocks.len() >= 14,
        "expected at least 14 compiled rust blocks in GUIDE.md, found {}",
        blocks.len()
    );

    let examples_dir = root.join("crates/mara/examples");
    let mut examples = Vec::new();
    for entry in fs::read_dir(&examples_dir).expect("read examples dir") {
        let path = entry.expect("dir entry").path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && name.starts_with("guide_")
            && name.ends_with(".rs")
        {
            let text = fs::read_to_string(&path).expect("read example");
            examples.push((name.to_string(), normalize(&text)));
        }
    }

    for (loc, code) in blocks {
        let norm = normalize(&code);
        let matched = examples.iter().any(|(_, src)| src.contains(&norm));
        assert!(
            matched,
            "GUIDE.md block at {loc} does not match any crates/mara/examples/guide_*.rs file:\n{norm}"
        );
    }
}

#[test]
fn docs_style_and_size_checks() {
    let root = repo_root();
    let guide = fs::read_to_string(root.join("docs/GUIDE.md")).expect("read GUIDE.md");
    let agent = fs::read_to_string(root.join("docs/AGENT_GUIDE.md")).expect("read AGENT_GUIDE.md");
    assert!(!guide.contains('\u{2014}'), "em-dash found in GUIDE.md");
    assert!(
        !agent.contains('\u{2014}'),
        "em-dash found in AGENT_GUIDE.md"
    );
    let agent_lines = agent.lines().count();
    assert!(
        agent_lines < 250,
        "AGENT_GUIDE.md must be under 250 lines, has {agent_lines}"
    );
}

#[test]
fn reading_list_persistence_roundtrip() {
    use guide_reading_list::{Book, format_books, parse_books};
    let books = vec![
        Book {
            id: 1,
            title: "A \"Quoted\" \\ Book\nLine 2".into(),
            author: "Ada\tLovelace".into(),
            done: true,
        },
        Book {
            id: 42,
            title: "Simple".into(),
            author: String::new(),
            done: false,
        },
    ];
    let text = format_books(&books);
    assert_eq!(parse_books(&text), books);
    assert!(parse_books("not json at all\n{\"id\":\"bad\"}").is_empty());
}

#[test]
fn reading_list_app_headless_flow() {
    let mut app = TestApp::builder()
        .size(720.0, 560.0)
        .build(guide_reading_list::view);
    assert!(app.diagnostics().is_empty());
    assert!(app.find("Crafting Interpreters").is_some());
    assert!(app.find("1 of 3 finished").is_some());

    // Add a new book.
    app.click(test_id("new-title"));
    app.type_text("Structure and Interpretation");
    app.click(test_id("new-author"));
    app.type_text("Abelson & Sussman");
    app.click(role_name(Role::Button, "Add"));
    assert!(app.find("Structure and Interpretation").is_some());
    assert!(app.find("1 of 4 finished").is_some());

    // Edit an existing book and save.
    app.click(test_id("edit-4"));
    app.key("Ctrl+A");
    app.type_text("SICP");
    app.click(role_name(Role::Button, "Save"));
    assert!(app.find("SICP").is_some());

    // Cancel edit with Escape.
    app.click(test_id("edit-4"));
    app.key("Escape");
    assert!(app.find(test_id("edit-title")).is_none());

    // Filter by search query.
    app.click(test_id("filter-input"));
    app.type_text("SICP");
    assert!(app.find("SICP").is_some());
    assert!(app.find("Crafting Interpreters").is_none());

    // Clear filter and check segments.
    app.key("Ctrl+A");
    app.key("Backspace");
    app.click(role_name(Role::Tab, "Done"));
    assert!(app.find("Crafting Interpreters").is_some());
    assert!(app.find("SICP").is_none());
    app.click(role_name(Role::Tab, "All"));

    // Delete the added book.
    app.click(test_id("delete-4"));
    assert!(app.find("SICP").is_none());
    assert!(app.find("1 of 3 finished").is_some());

    // Switch theme in place.
    app.click(test_id("theme-switch"));
    app.advance(400);
    app.assert_idle();
}

#[test]
fn chapter_examples_run_headless() {
    guide_signals::run_headless();
    guide_testing::run_headless();
    guide_perf::run_headless();

    let mut color = TestApp::builder()
        .size(290.0, 440.0)
        .build(guide_color::view);
    assert!(color.diagnostics().is_empty());
    color.assert_idle();

    let mut date = TestApp::builder()
        .size(320.0, 380.0)
        .build(guide_date::view);
    assert!(date.diagnostics().is_empty());
    assert!(date.find("December 2026").is_some());
    date.assert_idle();

    let mut layout = TestApp::builder()
        .size(520.0, 420.0)
        .build(guide_layout::view);
    assert!(layout.diagnostics().is_empty());
    assert!(layout.find("Main area spanning two columns").is_some());
    layout.assert_idle();

    let mut container = TestApp::builder()
        .size(560.0, 120.0)
        .build(guide_container::view);
    assert!(container.diagnostics().is_empty());
    assert_eq!(container.find_all("Updated today").len(), 1);
    container.assert_idle();

    let mut cells = TestApp::builder()
        .size(420.0, 260.0)
        .build(guide_cells::view);
    assert!(cells.diagnostics().is_empty());
    let bounds = |text: &str| {
        let id = cells.find(text).expect("cell");
        cells.ui().bounds(id).expect("mounted")
    };
    // The limit and the line before the cell.
    assert!(bounds("What").width <= 180.0);
    assert_eq!(bounds("What").width, bounds("Seat").width);
    assert_eq!(
        bounds("Station").height,
        bounds("48.00").height + bounds("5.50").height
    );
    cells.assert_idle();

    let mut direction = TestApp::builder()
        .size(420.0, 220.0)
        .build(guide_direction::view);
    assert!(direction.diagnostics().is_empty());
    let sender = |app: &TestApp| {
        let id = app.find("Sam").expect("sender");
        app.ui().bounds(id).expect("mounted").x
    };
    // The arrow is on the left, then the picture and the bar.
    assert_eq!(sender(&direction), 52.0);
    direction.click(role_name(Role::Switch, "עברית"));
    direction.settle();
    assert_eq!(sender(&direction), 76.0);

    let mut boxes = TestApp::builder()
        .size(520.0, 260.0)
        .build(guide_boxes::view);
    assert!(boxes.diagnostics().is_empty());
    boxes.click("0 clicks");
    assert!(boxes.find("1 clicks").is_some());
    boxes.settle();
    boxes.assert_idle();
    boxes.hover("Drop here");
    let before = boxes.render().raw().to_vec();
    boxes.advance(200);
    assert_ne!(before, boxes.render().raw(), "the dashes move");

    let mut effects = TestApp::builder()
        .size(440.0, 170.0)
        .build(guide_effects::view);
    assert!(effects.diagnostics().is_empty());
    let before = effects.render().rgb_at(130, 40);
    effects.click("Swap red and blue");
    effects.settle();
    let after = effects.render().rgb_at(130, 40);
    assert_eq!(before, [after[2], after[1], after[0]]);
    effects.assert_idle();

    let mut sizes = TestApp::builder()
        .size(520.0, 200.0)
        .build(guide_sizes::view);
    assert!(sizes.diagnostics().is_empty());
    assert!(sizes.find("Fits its text").is_some());
    sizes.assert_idle();

    let mut snap = TestApp::builder()
        .size(360.0, 240.0)
        .build(guide_snap::view);
    assert!(snap.diagnostics().is_empty());
    let left = |app: &TestApp| {
        let page = app.find("Noon").expect("page");
        app.ui().bounds(page).expect("mounted").x
    };
    let before = left(&snap);
    snap.click("Next");
    snap.settle();
    assert_eq!(before - left(&snap), 328.0, "one page");
    snap.assert_idle();

    let mut scrollbar = TestApp::builder()
        .size(320.0, 260.0)
        .build(guide_scrollbar::view);
    assert!(scrollbar.diagnostics().is_empty());
    assert!(scrollbar.find("Measurement 1").is_some());
    scrollbar.assert_idle();

    let mut flow = TestApp::builder()
        .size(260.0, 320.0)
        .build(guide_flow::view);
    assert!(flow.diagnostics().is_empty());
    let top = |app: &TestApp, text: &str| {
        let node = app.find(text).expect("tile");
        app.ui().bounds(node).expect("mounted").y
    };
    assert_eq!(top(&flow, "3"), top(&flow, "1"), "in the hole beside it");
    assert!(top(&flow, "food") < top(&flow, "sea"));
    flow.assert_idle();

    let mut details = TestApp::builder()
        .size(380.0, 260.0)
        .build(guide_box_details::view);
    assert!(details.diagnostics().is_empty());
    let left = |app: &TestApp, text: &str| {
        let node = app.find(text).expect("fact");
        app.ui().bounds(node).expect("mounted").x
    };
    assert!(left(&details, "Price") > left(&details, "Departs"));
    details.click("Move the price");
    assert!(left(&details, "Price") < left(&details, "From"));
    details.assert_idle();

    let mut styling = TestApp::builder()
        .size(480.0, 320.0)
        .build(guide_styling::view);
    assert!(styling.diagnostics().is_empty());
    styling.click("Lock action");
    styling.assert_idle();

    let mut theme = TestApp::builder()
        .size(460.0, 260.0)
        .build(guide_theme::view);
    assert!(theme.diagnostics().is_empty());
    theme.click("Dark mode");
    theme.advance(400);
    theme.assert_idle();

    let mut look = TestApp::builder()
        .size(360.0, 220.0)
        .build(guide_system_look::view);
    assert!(look.diagnostics().is_empty());
    let corner = |app: &mut TestApp| {
        let button = app.find(role_name(Role::Button, "Save")).expect("button");
        let at = app.ui().bounds(button).expect("mounted");
        app.render().rgb_at(at.x as u32 + 6, at.y as u32 + 6)
    };
    assert_ne!(corner(&mut look), [0x0f, 0x76, 0x6e]);
    look.window_event(mara_types::WindowEvent::AccentColorChanged(Some(
        mara_types::Color::hex(0x0f766e),
    )));
    look.settle();
    assert_eq!(corner(&mut look), [0x0f, 0x76, 0x6e]);
    look.assert_idle();

    let mut pointer = TestApp::builder()
        .size(320.0, 200.0)
        .build(guide_pointer::view);
    assert!(pointer.diagnostics().is_empty());
    pointer.move_to(100.0, 50.0);
    let asked = pointer.requests().iter().any(|request| {
        matches!(request, mara_testing::HostRequest::SetCursorPicture(p) if p.image_for(1.25).size == (30, 30))
    });
    assert!(asked, "the ring is the pointer");

    let mut form = TestApp::builder()
        .size(360.0, 480.0)
        .build(guide_safe_area::view);
    assert!(form.diagnostics().is_empty());
    form.click(mara_testing::test_id("answer 8"));
    form.screen_keyboard(220.0);
    form.advance(400);
    let field = form.find(mara_testing::test_id("answer 8"));
    let field = form.ui().bounds(field.expect("mounted")).expect("placed");
    assert!(field.bottom() <= 260.0, "above the keyboard: {field:?}");
    assert!(form.find("Twelve questions").is_none());

    let mut lists = TestApp::builder()
        .size(500.0, 440.0)
        .build(guide_lists::view);
    assert!(lists.diagnostics().is_empty());
    assert!(lists.find("Write docs").is_some());
    lists.click("Jump to #500");
    lists.advance(2500);
    lists.assert_idle();

    let mut text_app = TestApp::builder()
        .size(460.0, 240.0)
        .build(guide_text::view);
    assert!(text_app.diagnostics().is_empty());
    assert!(text_app.find("Last link: none").is_some());
    text_app.assert_idle();

    let mut input = TestApp::builder()
        .size(460.0, 260.0)
        .build(guide_input::view);
    assert!(input.diagnostics().is_empty());
    input.key("Ctrl+K");
    assert!(input.find("Focused input with Ctrl+K").is_some());
    input.key("Escape");
    assert!(input.find("Cleared on Escape").is_some());
    input.scroll("Drag or scroll pad", 40.0);
    assert!(input.find(text_contains("Wheel dy=40")).is_some());
    input.click("Drag or scroll pad");
    assert!(input.find(text_contains("Pointer down at")).is_some());
    input.advance(500);
    input.assert_idle();

    let mut anim = TestApp::builder()
        .size(460.0, 280.0)
        .build(guide_animation::view);
    assert!(anim.diagnostics().is_empty());
    anim.click("Toggle panel");
    assert!(anim.find("Animated panel content").is_some());
    anim.advance(300);
    assert_ne!(*anim.last_damage(), Damage::None);

    let mut movement = TestApp::builder()
        .size(420.0, 460.0)
        .build(guide_movement::view);
    assert!(movement.diagnostics().is_empty());
    movement.click("Details");
    movement.advance(1300);
    assert!(movement.find("Step 6 of 12").is_some());
    movement.click("Pause");
    movement.advance(2000);
    assert!(movement.find("Step 6 of 12").is_some());
    movement.click("Go on");
    movement.advance(1300);
    assert!(movement.find("Step 12 of 12").is_some());
    assert!(movement.find("Arrived").is_some());

    let mut overlays = TestApp::builder()
        .size(480.0, 320.0)
        .build(guide_overlays::view);
    assert!(overlays.diagnostics().is_empty());
    overlays.click("Actions");
    assert!(overlays.find("Rename").is_some());
    overlays.click("Rename");
    assert!(overlays.find("Action: Rename").is_some());
    overlays.click("Delete...");
    assert!(overlays.find("Confirm delete").is_some());
    overlays.key("Escape");
    overlays.advance(400);
    assert!(overlays.find("Confirm delete").is_none());
    overlays.assert_idle();

    let mut async_app = TestApp::builder()
        .size(420.0, 240.0)
        .build(guide_async::view);
    assert!(async_app.diagnostics().is_empty());
    async_app.click("Run worker thread");
    async_app.click("Run UI task");
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        async_app.advance(16);
        if async_app.find("Thread result: 5050").is_some()
            && async_app.find("Async result: 42").is_some()
        {
            break;
        }
    }
    assert!(async_app.find("Thread result: 5050").is_some());
    assert!(async_app.find("Async result: 42").is_some());

    let mut video = TestApp::builder()
        .size(368.0, 320.0)
        .build(guide_video::view);
    assert!(video.diagnostics().is_empty());
    assert!(video.find("Camera off").is_some());
    assert!(guide_video::frame(100).is_some());
    video.click("Start camera");
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        video.advance(16);
    }
    assert!(!video.scene().ops().is_empty());
    // Dispose the video subscription before asking another app on this thread
    // to be idle. The example's background producer still has frames to send.
    drop(video);

    let mut parts = TestApp::builder()
        .size(320.0, 280.0)
        .build(guide_select::view);
    assert!(parts.diagnostics().is_empty());
    parts.click(role_name(Role::ComboBox, "Source"));
    parts.click("Remote");
    parts.advance(400);
    assert!(parts.find("Remote").is_some());
    parts.assert_idle();

    let mut split = TestApp::builder()
        .size(480.0, 300.0)
        .build(guide_split::view);
    assert!(split.diagnostics().is_empty());
    split.click("Toggle files");
    assert!(split.find("Files").is_none());
    split.click("Toggle files");
    assert!(split.find("Files").is_some());
    split.advance(400);
    split.assert_idle();

    let mut number = TestApp::builder()
        .size(320.0, 220.0)
        .build(guide_number::view);
    assert!(number.diagnostics().is_empty());
    let width = number
        .find(role_name(Role::SpinButton, "Width"))
        .expect("width field");
    number.click(role_name(Role::SpinButton, "Width"));
    number.key("Up");
    let heard = number
        .ui()
        .access_tree()
        .get(width)
        .and_then(|n| n.value.clone());
    assert_eq!(heard.as_deref(), Some("241 px"));

    let mut tracks = TestApp::builder()
        .size(420.0, 320.0)
        .build(guide_table::view);
    assert!(tracks.diagnostics().is_empty());
    tracks.click("Track 2");
    tracks.key("Shift+Down");
    assert!(tracks.find("2 selected").is_some());
    tracks.click(role_name(Role::ColumnHeader, "Length"));
    tracks.advance(400);
    tracks.assert_idle();

    let mut canvas = TestApp::builder()
        .size(400.0, 220.0)
        .build(guide_canvas::view);
    assert!(canvas.diagnostics().is_empty());
    canvas.assert_idle();
}

#[test]
fn own_look_example_behaves_like_the_themed_controls() {
    let mut app = TestApp::builder()
        .size(320.0, 320.0)
        .build(guide_own_look::view);
    assert!(app.diagnostics().is_empty());
    app.key("Tab");
    app.key("ArrowRight");
    app.click("Quiet");
    app.click("SOUND");
    app.click(role_name(Role::Button, "Save"));
    app.advance(400);
    assert!(app.find("Saved").is_some());
    app.click(role_name(Role::Button, "Dismiss"));
    app.click("ABOUT");
    app.advance(400);
    assert!(app.find("Version 1").is_some());
    assert!(app.find("Saved").is_none());
    assert!(app.diagnostics().is_empty());
}

#[test]
fn guide_window_bar_gives_way_to_full_screen() {
    for scale in [1.0, 1.25] {
        let mut app = TestApp::builder()
            .size(760.0, 420.0)
            .scale(scale)
            .verify_damage(true)
            .build(guide_window_bar::view);
        assert!(app.diagnostics().is_empty());
        let close = role_name(Role::Button, "Close");
        let at = app.ui().bounds(app.find(close.clone()).expect("button"));
        assert_eq!(at.expect("placed").right(), 760.0);
        app.hover(close.clone());
        let corner = (716.0 * scale) as u32;
        assert_eq!(app.render().rgb_at(corner, 4), [0xc4, 0x2b, 0x1c]);

        app.click(role_name(Role::TextInput, "Search"));
        app.type_text("tea");
        assert!(app.find("Notes with \"tea\"").is_some());
        app.key("F11");
        assert!(app.find(close.clone()).is_none(), "no bar in full screen");
        app.key("Escape");
        assert!(app.find(close).is_some(), "the bar is back");
        assert!(app.find("Notes with \"tea\"").is_some());
        app.settle();
        app.assert_idle();
    }
}

#[test]
fn guide_drawing_click_finds_the_shape() {
    let mut app = TestApp::builder()
        .size(300.0, 270.0)
        .build(guide_drawing::view);
    // The canvas starts at 16, the plan 20 further in, at a zoom of 1.5.
    let at = |x: f32, y: f32| (36.0 + 1.5 * x, 36.0 + 1.5 * y);
    for ((x, y), name) in [
        (at(20.0, 10.0), "Hall"),
        (at(110.0, 20.0), "Studio"),
        // In the box of the hall, but not in the hall.
        (at(45.0, 62.0), "Studio"),
        (at(62.0, 5.0), "Nothing"),
        // Beside the line, still close enough.
        (at(50.0, 25.0), "Pipe"),
        (at(20.0, 90.0), "Nothing"),
    ] {
        app.click_at(x, y);
        let shown = format!("Picked: {name}");
        assert!(app.find(shown.as_str()).is_some(), "{shown}");
    }
}

#[test]
fn guide_card_flips_at_both_scales() {
    for scale in [1.0, 1.25] {
        let mut app = TestApp::builder()
            .size(224.0, 240.0)
            .scale(scale)
            .verify_damage(true)
            .build(guide_flip_card::view);
        let sample = (40.0 * scale) as u32;
        assert_eq!(app.render().rgb_at(sample, sample), [21, 94, 117]);
        app.click("Flip card");
        for _ in 0..30 {
            app.advance(16);
            app.render();
        }
        assert_eq!(app.render().rgb_at(sample, sample), [133, 77, 14]);
    }
}

#[cfg(feature = "export")]
#[test]
fn guide_thumbnail_exports_a_transparent_image() {
    let image = guide_export::thumbnail().expect("guide thumbnail");
    assert_eq!(image.size, (70, 70));
    assert_eq!(image.pixels[0], 0);
    assert_eq!(image.pixels[35 * 70 + 35], 0xff155e75);
    let png = mara::export::png(&image).expect("guide PNG");
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
}

#[cfg(feature = "effects")]
#[test]
fn guide_own_effects_wave_and_come_to_rest() {
    let mut app = TestApp::builder()
        .size(260.0, 240.0)
        .verify_damage(true)
        .build(guide_own_effects::view);
    let before = app.render().clone();
    app.click(test_id("card"));
    app.settle();
    assert_ne!(app.pixels().raw(), before.raw());
    app.assert_idle();
    app.click(test_id("card"));
    app.settle();
    assert_eq!(app.pixels().raw(), before.raw());
}

#[cfg(feature = "3d")]
#[test]
fn guide_3d_shows_its_stand_in_on_the_processor() {
    let mut app = TestApp::builder().size(460.0, 520.0).build(guide_3d::view);
    assert!(app.diagnostics().is_empty());
    app.settle();
    assert!(app.find("This picture needs a graphics card.").is_some());
    app.assert_idle();
}

#[cfg(feature = "gltf")]
#[test]
fn guide_model_loads_its_file_and_says_so() {
    let mut app = TestApp::builder()
        .size(460.0, 360.0)
        .build(guide_model::view);
    assert!(app.diagnostics().is_empty());
    let wait = std::time::Instant::now();
    while app.find("This picture needs a graphics card.").is_none() {
        assert!(wait.elapsed().as_secs() < 20, "it never comes");
        app.advance(16);
    }
    app.click("Open or close");
    app.settle();
    app.assert_idle();
}

#[test]
fn guide_places_open_from_their_tile_and_go_back() {
    for scale in [1.0, 1.25] {
        let mut app = TestApp::builder()
            .size(520.0, 400.0)
            .scale(scale)
            .verify_damage(true)
            .build(guide_shared::view);
        let list = app.render().clone();
        app.click("Harbor");
        for _ in 0..8 {
            app.advance(16);
        }
        app.settle();
        assert!(app.find("Lake").is_none());
        app.click("Harbor");
        app.settle();
        app.move_to(1.0, 1.0);
        app.settle();
        assert!(*app.render() == list, "the list is as it was");
        assert!(app.diagnostics().is_empty());
    }
}
