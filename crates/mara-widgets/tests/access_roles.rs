//! What a screen reader is told about tables, movable dividers and number
//! fields.

mod common;

use common::{mount_with, settle};
use mara_testing::{Role, TestApp, role, role_name, test_id};
use mara_types::Point;
use mara_ui::{
    AccessAction, AccessNode, AccessRole, AccessSort, AccessTree, IntoElement, ListExt, Styled,
    column, text, text_rx,
};
use mara_widgets::{number_field, pane, split_row, table, table_column};

fn all(tree: &AccessTree, role: Role) -> Vec<&AccessNode> {
    tree.iter()
        .filter(|n| n.role == AccessRole::Widget(role))
        .collect()
}

/// The role of the closest ancestor that has one.
fn within(tree: &AccessTree, node: &AccessNode) -> Option<Role> {
    let mut at = node.parent;
    while let Some(id) = at {
        let parent = tree.get(id)?;
        if let AccessRole::Widget(role) = parent.role {
            return Some(role);
        }
        at = parent.parent;
    }
    None
}

#[test]
fn a_table_tells_its_size_and_where_each_row_and_cell_is() {
    let mut m = mount_with(TestApp::builder().size(440.0, 300.0), |cx| {
        let rows = cx.list_signal((0..1000_u32).collect());
        let mut view = table(rows, |&id| id);
        for name in ["Name", "Size", "Kind"] {
            view = view.column(
                table_column(name, move |_, id| {
                    text_rx(move || format!("{name} {}", id.get()))
                })
                .sortable(true),
            );
        }
        let view = view.frozen(1).height(200.0).test_id("files");
        ((), view.into_element())
    });
    m.app.click(role_name(Role::ColumnHeader, "Size"));
    settle(&mut m.app);
    let tree = m.app.ui().access_tree();

    let [table] = all(&tree, Role::Table)[..] else {
        panic!("one table");
    };
    assert_eq!(table.detail.row_count, Some(1001));
    assert_eq!(table.detail.column_count, Some(3));

    let headers = all(&tree, Role::ColumnHeader);
    let names: Vec<_> = headers.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["Name", "Size", "Kind"]);
    for (i, header) in headers.iter().enumerate() {
        assert_eq!(header.detail.column_index, Some(i));
        assert_eq!(header.detail.row_index, Some(0));
        assert_eq!(within(&tree, header), Some(Role::Row));
        assert_eq!(
            header.detail.sort,
            (i == 1).then_some(AccessSort::Ascending)
        );
    }

    let rows = all(&tree, Role::Row);
    assert_eq!(rows[0].detail.row_index, Some(0), "the header row");
    for (i, row) in rows.iter().enumerate().skip(1) {
        assert_eq!(row.detail.row_index, Some(i), "{}", row.name);
        assert_eq!(row.position_in_set, Some(i));
        assert_eq!(row.size_of_set, Some(1000));
    }
    let cells = all(&tree, Role::Cell);
    assert_eq!(cells.len(), 3 * (rows.len() - 1));
    for (i, cell) in cells.iter().take(3).enumerate() {
        assert_eq!(cell.detail.column_index, Some(i));
        assert_eq!(cell.name.as_str(), format!("{} 0", names[i]));
        assert_eq!(within(&tree, cell), Some(Role::Row));
    }

    // Further down, the numbers are those of the whole list.
    m.app
        .scroll(test_id("files"), Point::new(0.0, -500.0 * 30.0));
    settle(&mut m.app);
    let tree = m.app.ui().access_tree();
    let row = all(&tree, Role::Row)
        .into_iter()
        .find(|r| r.name.contains("Name 500"))
        .expect("row 500 is in view");
    assert_eq!(row.detail.row_index, Some(501));
}

#[test]
fn a_divider_is_a_separator_with_a_range() {
    let m = mount_with(TestApp::builder().size(400.0, 200.0), |_| {
        let view = split_row()
            .pane(pane(text("left")).size(100.0).min(50.0).max(250.0))
            .pane(pane(text("right")).min(80.0))
            .height(150.0)
            .width(360.0);
        ((), column().child(view).into_element())
    });
    let mut app = m.app;
    let id = app.find(role(Role::Separator)).expect("a divider");
    let node = app.ui().access_tree().get(id).cloned().expect("node");
    assert_eq!(node.detail.now, Some(100.0));
    assert_eq!(node.detail.min, Some(50.0));
    assert_eq!(node.detail.max, Some(250.0));
    assert!(node.actions.contains(&AccessAction::Increment));
    assert!(
        app.ui_mut()
            .perform_access_action(id, AccessAction::Increment)
    );
    settle(&mut app);
    let node = app.ui().access_tree().get(id).cloned().expect("node");
    assert!(node.detail.now > Some(100.0), "{:?}", node.detail.now);
}

#[test]
fn a_number_field_is_a_spin_button_with_a_range() {
    let m = mount_with(TestApp::builder().size(300.0, 100.0), |cx| {
        let value = cx.signal(3.0);
        let open = cx.signal(1.0e6);
        let view = column()
            .child(number_field(value).range(0.0, 10.0).aria_label("Count"))
            .child(number_field(open).aria_label("Anything"));
        ((), view.into_element())
    });
    let mut app = m.app;
    let id = app
        .find(role_name(Role::SpinButton, "Count"))
        .expect("a number field");
    let node = app.ui().access_tree().get(id).cloned().expect("node");
    assert_eq!(node.value.as_deref(), Some("3"));
    let detail = node.detail;
    assert_eq!(
        (detail.min, detail.max, detail.now),
        (Some(0.0), Some(10.0), Some(3.0))
    );
    for action in [
        AccessAction::Increment,
        AccessAction::Decrement,
        AccessAction::SetValue,
    ] {
        assert!(node.actions.contains(&action), "{action:?}");
    }
    assert!(
        app.ui_mut()
            .perform_access_action(id, AccessAction::Increment)
    );
    settle(&mut app);
    let now = app.ui().access_tree().get(id).and_then(|n| n.detail.now);
    assert_eq!(now, Some(4.0));

    // Without limits there is no range to report.
    let id = app
        .find(role_name(Role::SpinButton, "Anything"))
        .expect("the other one");
    let tree = app.ui().access_tree();
    let detail = tree.get(id).expect("node").detail;
    assert_eq!(detail.now, Some(1.0e6));
    assert!(detail.min.is_none_or(f64::is_finite));
    assert!(detail.max.is_none_or(f64::is_finite));
}
