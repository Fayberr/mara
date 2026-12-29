//! Readable tree dumps of what is on screen, written from the accessibility
//! snapshot.

use mara_ui::{AccessNode, AccessRole, AccessTree, NodeId, Rect, Ui};
use std::fmt::Write;

/// Formats the mounted UI tree with role, name, text, rect, focus, and state flags.
///
/// Any node in `highlight` is prefixed with `>>> ` so ambiguous query matches
/// stand out immediately.
pub fn format_tree(ui: &Ui, highlight: &[NodeId]) -> String {
    let mut out = String::new();
    let (viewport, scale) = ui.viewport();
    let _ = writeln!(
        out,
        "viewport: {}x{} logical (scale {scale})",
        fmt_num(viewport.width),
        fmt_num(viewport.height)
    );
    let tree = ui.access_tree();
    if let Some(root) = tree.root() {
        write_node(ui, &tree, root, 0, highlight, &mut out);
    }
    out
}

/// Formats a single node line (without trailing newline) for diagnostics.
pub fn format_node_summary(ui: &Ui, tree: &AccessTree, id: NodeId) -> String {
    let mut out = String::new();
    if let Some(node) = tree.get(id) {
        write_node_fields(ui, node, &mut out);
    }
    out
}

fn write_node(
    ui: &Ui,
    tree: &AccessTree,
    node: &AccessNode,
    depth: usize,
    highlight: &[NodeId],
    out: &mut String,
) {
    if highlight.contains(&node.id) {
        out.push_str(">>> ");
    }
    for _ in 0..depth {
        out.push_str("  ");
    }
    write_node_fields(ui, node, out);
    out.push('\n');

    for child in node.children.iter().filter_map(|&c| tree.get(c)) {
        write_node(ui, tree, child, depth + 1, highlight, out);
    }
}

fn write_node_fields(ui: &Ui, node: &AccessNode, out: &mut String) {
    let id = node.id;
    let _ = match node.role {
        AccessRole::Window => write!(out, "Root"),
        AccessRole::Widget(role) => write!(out, "{role:?}"),
        AccessRole::Text => write!(out, "Text"),
        AccessRole::ScrollArea => write!(out, "Scroll"),
        _ => write!(out, "Box"),
    };

    if let Some(test_id) = &node.test_id {
        let _ = write!(out, " id={test_id:?}");
    }
    let text = ui.node_text(id).filter(|_| !node.state.protected);
    if !node.name.is_empty() && text != Some(node.name.as_str()) {
        let _ = write!(out, " name={:?}", node.name);
    }
    if let Some(value) = &node.value {
        let _ = write!(out, " value={value:?}");
    }
    if let Some(text) = text {
        let _ = write!(out, " text={text:?}");
    }
    write_rect(node.bounds, out);
    if node.state.focused {
        if ui.is_focus_visible(id) {
            out.push_str(" [focus-visible]");
        } else {
            out.push_str(" [focus]");
        }
    }
    if ui.is_hovered(id) {
        out.push_str(" [hover]");
    }
    if node.state.disabled {
        out.push_str(" [disabled]");
    }
    if node.state.hidden {
        out.push_str(" [hidden]");
    }
    if node.state.protected {
        out.push_str(" [secret]");
    }
    if let Some(scroll) = node.scroll {
        let _ = write!(
            out,
            " [scroll {},{}/{},{}]",
            fmt_num(scroll.offset.x),
            fmt_num(scroll.offset.y),
            fmt_num(scroll.max.x),
            fmt_num(scroll.max.y)
        );
    }
}

fn write_rect(rect: Rect, out: &mut String) {
    let _ = write!(
        out,
        " rect=({}, {}, {}x{})",
        fmt_num(rect.x),
        fmt_num(rect.y),
        fmt_num(rect.width),
        fmt_num(rect.height)
    );
}

fn fmt_num(n: f32) -> String {
    if (n - n.round()).abs() < 0.05 {
        format!("{:.0}", n.round())
    } else {
        format!("{n:.1}")
    }
}
