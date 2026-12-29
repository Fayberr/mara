#![cfg(feature = "headless")]

use mara::headless::cli::run_cli_with_args;
use mara::headless::{Backend, HeadlessConfig, HeadlessSession};
use mara::prelude::*;
use mara::ui::UiConfig;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn app_headless_supports_use_window_and_open_close_window() {
    let seen_scheme = Rc::new(RefCell::new(None));
    let opened_id = Rc::new(RefCell::new(None));
    let capture_scheme = seen_scheme.clone();
    let capture_id = opened_id.clone();

    let mut session = App::new()
        .window(
            Window::new("Main").size(480.0, 320.0).system_fonts(false),
            move |cx| {
                let win = use_window();
                capture_scheme.replace(Some(win.color_scheme().get_untracked()));
                let count = cx.signal(0);
                let id_for_open = capture_id.clone();
                let id_for_close = capture_id.clone();
                column()
                    .gap(8.0)
                    .padding(16.0)
                    .child(text_rx(move || {
                        format!(
                            "Count: {} Size: {}x{}",
                            count.get(),
                            win.size().get().width,
                            win.size().get().height
                        )
                    }))
                    .child(
                        button("Add")
                            .test_id("add")
                            .on_click(move || count.update(|n| *n += 1)),
                    )
                    .child(button("Open").test_id("open").on_click(move || {
                        if let Ok(id) = open_window(
                            Window::new("Child").size(300.0, 200.0).system_fonts(false),
                            |_| column().padding(12.0).child("Child window"),
                        ) {
                            id_for_open.replace(Some(id));
                        }
                    }))
                    .child(button("Close").test_id("close").on_click(move || {
                        if let Some(id) = id_for_close.borrow_mut().take() {
                            let _ = mara::close_window(id);
                        }
                    }))
            },
        )
        .headless();

    assert!(seen_scheme.borrow().is_some());
    assert_eq!(session.window_count(), 1);
    let win_list = session.list_windows();
    assert_eq!(win_list[0].2, "Main");

    // Click "Add" via target_center.
    let add_pt = session
        .target_center(0, &mara::headless::Query::test_id("add"))
        .expect("find add");
    session.click_at(0, add_pt.x, add_pt.y).expect("click add");
    let tree = session.tree_json(0, false).expect("tree json");
    assert!(tree.contains("Count: 1 Size: 480x320"), "got tree: {tree}");

    // Click "Open" to spawn a second headless window.
    let open_pt = session
        .target_center(0, &mara::headless::Query::test_id("open"))
        .expect("find open");
    session
        .click_at(0, open_pt.x, open_pt.y)
        .expect("click open");
    assert_eq!(session.window_count(), 2);
    assert_eq!(session.resolve_window("Child").expect("resolve Child"), 1);

    // Click "Close" to dismiss it.
    let close_pt = session
        .target_center(0, &mara::headless::Query::test_id("close"))
        .expect("find close");
    session
        .click_at(0, close_pt.x, close_pt.y)
        .expect("click close");
    assert_eq!(session.window_count(), 1);
}

#[test]
fn cli_runs_snap_tree_lint_and_script_on_raw_ui() {
    let dir = std::env::temp_dir().join(format!("mara-headless-it-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");

    let script_path = dir.join("script.json");
    std::fs::write(
        &script_path,
        r#"[
            {"t": 0.0, "type": "tap", "test_id": "inc"},
            {"t": 0.05, "type": "tap", "test_id": "inc"},
            {"t": 0.1, "type": "settle"},
            {"t": 0.1, "type": "mark", "label": "after-two"}
        ]"#,
    )
    .expect("write script");

    let snap_path = dir.join("out.png");
    let tree_path = dir.join("tree.json");
    let lint_path = dir.join("lint.json");

    let make_ui = |clock: Rc<std::cell::Cell<std::time::Instant>>,
                   opts: &mara::headless::MountOptions|
     -> Box<dyn mara::headless::HeadlessTarget> {
        let cfg = UiConfig {
            size: opts.size.unwrap_or(Size::new(320.0, 200.0)),
            scale: opts.scale.unwrap_or(1.0),
            fonts: if opts.test_fonts {
                mara::headless::fonts::default_fonts()
            } else {
                Vec::new()
            },
            system_fonts: !opts.test_fonts,
            clock: Some(Rc::new(move || clock.get())),
            ..UiConfig::default()
        };
        let ui = Ui::new(
            |cx| {
                let count = cx.signal(0);
                column()
                    .padding(24.0)
                    .gap(12.0)
                    .child(text_rx(move || format!("Val: {}", count.get())).test_id("val"))
                    .child(
                        button("Inc")
                            .primary()
                            .test_id("inc")
                            .on_click(move || count.update(|n| *n += 1)),
                    )
            },
            cfg,
        );
        Box::new(ui)
    };

    let code = run_cli_with_args(
        vec![
            "app".into(),
            "--snap".into(),
            snap_path.to_string_lossy().into_owned(),
            "--tree".into(),
            tree_path.to_string_lossy().into_owned(),
            "--lint-json".into(),
            lint_path.to_string_lossy().into_owned(),
            "--script".into(),
            script_path.to_string_lossy().into_owned(),
            "--test-fonts".into(),
        ],
        vec![mara::headless::WindowSpec {
            title: "Demo".into(),
            mount: Box::new(make_ui),
        }],
        Vec::new(),
        None,
    )
    .expect("run_cli");

    assert_eq!(code, 0);
    assert!(snap_path.exists());
    let tree_text = std::fs::read_to_string(&tree_path).expect("read tree");
    assert!(tree_text.contains("Val: 2"), "got tree:\n{tree_text}");
    let lint_text = std::fs::read_to_string(&lint_path).expect("read lint");
    assert!(lint_text.contains("\"findings\""), "got lint:\n{lint_text}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scene_builder_compiles_and_lists_without_gpu() {
    let app = App::new()
        .window(Window::new("Main").size(320.0, 200.0), |_| {
            column().child("m")
        })
        .scene("card", Window::new("Card").size(240.0, 120.0), |_| {
            column().child("c")
        });
    assert!(format!("{app:?}").contains("scene_count: 1"));
    let session = HeadlessSession::with_default_clock(HeadlessConfig {
        backend: Backend::Cpu,
        ..HeadlessConfig::default()
    });
    assert_eq!(session.window_count(), 0);
    let _ = session.elapsed_ms();
}

#[test]
fn strip_crop_scenes_and_daemon_work_end_to_end() {
    let dir = std::env::temp_dir().join(format!("mara-headless-m2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");

    let make_scene_ui = |clock: Rc<std::cell::Cell<std::time::Instant>>,
                         opts: &mara::headless::MountOptions|
     -> Box<dyn mara::headless::HeadlessTarget> {
        let cfg = UiConfig {
            size: opts.size.unwrap_or(Size::new(360.0, 220.0)),
            scale: opts.scale.unwrap_or(1.0),
            fonts: mara::headless::fonts::default_fonts(),
            system_fonts: false,
            clock: Some(Rc::new(move || clock.get())),
            ..UiConfig::default()
        };
        let ui = Ui::new(
            |cx| {
                let count = cx.signal(0);
                column()
                    .padding(16.0)
                    .gap(10.0)
                    .test_id("card")
                    .child(text_rx(move || format!("N={}", count.get())))
                    .child(
                        button("Step")
                            .primary()
                            .test_id("step")
                            .on_click(move || count.update(|n| *n += 1)),
                    )
            },
            cfg,
        );
        Box::new(ui)
    };

    // 1. --list-scenes --json
    let code = run_cli_with_args(
        vec!["app".into(), "--list-scenes".into(), "--json".into()],
        Vec::new(),
        vec![mara::headless::SceneSpec {
            name: "preview".into(),
            mount: Box::new(make_scene_ui),
        }],
        None,
    )
    .expect("list scenes");
    assert_eq!(code, 0);

    // 2. --scene + --strip + --crop + --pointer + --keys + --script
    let script_path = dir.join("s.json");
    std::fs::write(
        &script_path,
        r#"[
            {"t": 0.0, "type": "tap", "test_id": "step"},
            {"t": 0.05, "type": "key", "shortcut": "Tab"},
            {"t": 0.1, "type": "tap", "test_id": "step"}
        ]"#,
    )
    .expect("write script");
    let strip_path = dir.join("strip.png");
    let snap_path = dir.join("crop.png");
    let code = run_cli_with_args(
        vec![
            "app".into(),
            "--scene".into(),
            "preview".into(),
            "--script".into(),
            script_path.to_string_lossy().into_owned(),
            "--strip".into(),
            strip_path.to_string_lossy().into_owned(),
            "--every".into(),
            "1".into(),
            "--crop".into(),
            "card".into(),
            "--pointer".into(),
            "--keys".into(),
            "--snap".into(),
            snap_path.to_string_lossy().into_owned(),
        ],
        Vec::new(),
        vec![mara::headless::SceneSpec {
            name: "preview".into(),
            mount: Box::new(make_scene_ui),
        }],
        None,
    )
    .expect("strip run");
    assert_eq!(code, 0);
    assert!(strip_path.exists());
    assert!(snap_path.exists());

    // 3. Daemon JSONL session: tap -> settle -> tree -> snap -> quit
    let daemon_snap = dir.join("daemon.png");
    let ctrl_path = dir.join("control.json");
    std::fs::write(&ctrl_path, r#"{"id":0,"cmd":"tap","test_id":"step"}"#).expect("write ctrl");

    let mut session = App::new()
        .window(
            Window::new("DaemonWin")
                .size(320.0, 200.0)
                .system_fonts(false),
            |cx| {
                let n = cx.signal(0);
                column()
                    .padding(16.0)
                    .gap(8.0)
                    .child(text_rx(move || format!("Hits: {}", n.get())))
                    .child(
                        button("Tap")
                            .test_id("step")
                            .on_click(move || n.update(|v| *v += 1)),
                    )
            },
        )
        .headless();

    let input = format!(
        "{}\n{}\n{}\n{{\"id\":4,\"cmd\":\"snap\",\"path\":{:?}}}\n{}\n",
        r#"{"id":1,"cmd":"tap","test_id":"step"}"#,
        r#"{"id":2,"cmd":"settle"}"#,
        r#"{"id":3,"cmd":"tree","format":"json"}"#,
        daemon_snap.to_string_lossy(),
        r#"{"id":5,"cmd":"quit"}"#,
    );
    let mut output = Vec::new();
    mara::headless::run_daemon_io(
        &mut session,
        0,
        std::io::Cursor::new(input.as_bytes()),
        &mut output,
        Some(&ctrl_path),
    )
    .expect("daemon run");
    let out_text = String::from_utf8(output).expect("utf8");
    assert!(out_text.contains(r#""ok":true"#), "got:\n{out_text}");
    assert!(
        out_text.contains("Hits: 2"),
        "expected 1 ctrl tap + 1 stdin tap:\n{out_text}"
    );
    assert!(out_text.contains(r#""quit":true"#), "got:\n{out_text}");
    assert!(daemon_snap.exists());

    let _ = std::fs::remove_dir_all(&dir);
}
