//! How a table looks: rows at rest, hovered, selected and under the keyboard,
//! headers sorted and focused, and a frozen column over scrolled ones.

mod common;

use common::{looks, mount_with, settle, sheet};
use mara_reactive::Signal;
use mara_testing::{Role, TestApp, role_name};
use mara_ui::{Element, IntoElement, Justify, ListExt, Styled, text_rx};
use mara_widgets::{SelectMode, table, table_column};

type File = (u32, &'static str, &'static str, u32);

const FILES: [(&str, &str); 6] = [
    ("Cargo.toml", "Manifest"),
    ("main.rs", "Rust source"),
    ("a file with a name too long for its column.md", "Markdown"),
    ("photo.png", "Image"),
    ("notes.txt", "Text"),
    ("build.log", "Log"),
];

fn files(cx: mara_reactive::Scope) -> ((), Element) {
    let rows = cx.list_signal(
        (0..40_u32)
            .map(|id| {
                let (name, kind) = FILES[id as usize % FILES.len()];
                (id, name, kind, id * 137 % 1000 + 1)
            })
            .collect::<Vec<File>>(),
    );
    let view = table(rows, |f| f.0)
        .column(
            table_column("Name", |_, f: Signal<File>| {
                text_rx(move || f.with(|f| f.1))
            })
            .width(150.0)
            .sortable(true),
        )
        .column(
            table_column("Size", |_, f: Signal<File>| {
                text_rx(move || f.with(|f| format!("{} kB", f.3)))
            })
            .width(80.0)
            .justify(Justify::End)
            .sortable(true),
        )
        .column(
            table_column("Kind", |_, f: Signal<File>| {
                text_rx(move || f.with(|f| f.2))
            })
            .content(),
        )
        .column(table_column("Owner", |_, _: Signal<File>| "Mara").width(120.0))
        .frozen(1)
        .select_mode(SelectMode::Multiple)
        .height(182.0)
        .width(340.0);
    ((), view.into_element())
}

#[test]
fn tables_look_right_in_every_state() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(380.0, 222.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            files,
        );
        m.theme.set(theme);
        settle(&mut m.app);
        sheet(&mut m.app, &format!("table_{name}_rest"));
        // The first row with a text; the names repeat.
        let first = |app: &TestApp, text: &str| {
            let r = app.ui().bounds(app.find_all(text)[0]).expect("laid out");
            (r.x + 4.0, r.y + r.height / 2.0)
        };
        let (x, y) = first(&m.app, "main.rs");
        m.app.click_at(x, y);
        m.app.key("Down");
        let (x, y) = first(&m.app, "notes.txt");
        m.app.move_to(x, y);
        sheet(&mut m.app, &format!("table_{name}_rows"));
        m.app.click(role_name(Role::ColumnHeader, "Size"));
        sheet(&mut m.app, &format!("table_{name}_sorted"));
        m.app.snapshot(&format!("table_{name}"));
        m.app.key("Tab");
        m.app.key("Shift+Tab");
        m.app.key("Right");
        sheet(&mut m.app, &format!("table_{name}_header"));
        m.app.key("Tab");
        for _ in 0..3 {
            m.app.key("Right");
        }
        settle(&mut m.app);
        sheet(&mut m.app, &format!("table_{name}_across"));
    }
}
