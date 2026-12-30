//! How a tree looks: closed, open and waiting nodes, rows hovered, selected
//! and under the keyboard, guides, and the three places a drag can land.

mod common;

use common::{looks, mount_with, mouse, settle, sheet};
use mara_testing::{Role, TestApp, role_name};
use mara_types::{PointerButton, PointerEventKind};
use mara_ui::{Element, IntoElement, Rect, Styled};
use mara_widgets::{DropPlace, SelectMode, TreeData, tree, tree_data};

fn key(name: &str) -> String {
    name.to_string()
}

fn files(cx: mara_reactive::Scope) -> (TreeData<String, String>, Element) {
    let data = tree_data(cx, |name: &String| name.clone());
    data.add(None, key("src"));
    data.extend(Some(&key("src")), [key("widgets"), key("lib.rs")]);
    data.extend(
        Some(&key("widgets")),
        [
            key("tree.rs"),
            key("a file with a name too long for this tree.rs"),
        ],
    );
    data.add_later(None, key("target"));
    data.add(None, key("docs"));
    data.add(Some(&key("docs")), key("GUIDE.md"));
    data.add(None, key("Cargo.toml"));
    for open in ["src", "widgets", "target"] {
        data.open(&key(open));
    }
    let view = tree(data, String::clone)
        .guides(true)
        .select_mode(SelectMode::Multiple)
        .on_move(move |_: String, _, _: DropPlace| {})
        .height(254.0)
        .width(260.0);
    (data, view.into_element())
}

fn row(app: &TestApp, name: &str) -> Rect {
    let id = app.find(role_name(Role::TreeItem, name)).expect("a row");
    app.ui().bounds(id).expect("laid out")
}

#[test]
fn trees_look_right_in_every_state() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(300.0, 294.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            files,
        );
        m.theme.set(theme);
        // The waiting row turns for as long as it is there.
        m.app.advance(500);
        m.app.render();
        let r = row(&m.app, "lib.rs");
        m.app.click_at(r.x + 120.0, r.y + 14.0);
        m.app.key("Up");
        let r = row(&m.app, "docs");
        m.app.move_to(r.x + 120.0, r.y + 14.0);
        m.app.advance(500);
        m.app.snapshot(&format!("tree_{name}"));
        sheet_now(&mut m.app, &format!("tree_{name}_rows"));
        // A drag, over the three places.
        for (place, part) in [("before", 0.1), ("into", 0.5), ("after", 0.9)] {
            let from = row(&m.app, "Cargo.toml");
            let to = row(&m.app, "lib.rs");
            mouse(
                &mut m.app,
                PointerEventKind::Move,
                from.x + 120.0,
                from.y + 14.0,
            );
            mouse(
                &mut m.app,
                PointerEventKind::Down(PointerButton::Primary),
                from.x + 120.0,
                from.y + 14.0,
            );
            mouse(
                &mut m.app,
                PointerEventKind::Move,
                to.x + 120.0,
                to.y + to.height * part,
            );
            m.app.advance(100);
            sheet_now(&mut m.app, &format!("tree_{name}_drag_{place}"));
            m.app.key("Escape");
            mouse(
                &mut m.app,
                PointerEventKind::Up(PointerButton::Primary),
                to.x + 120.0,
                to.y + to.height * part,
            );
        }
        m.state.close(&key("target"));
        settle(&mut m.app);
        sheet(&mut m.app, &format!("tree_{name}_closed"));
    }
}

/// [`sheet`] without waiting for the waiting row to stop turning.
fn sheet_now(app: &mut TestApp, name: &str) {
    app.render();
    if let Some(directory) = std::env::var_os("MARA_SHEET_DIR") {
        let path = std::path::PathBuf::from(directory).join(format!("{name}.png"));
        app.pixels().save(&path).expect("save the frame");
    }
}
