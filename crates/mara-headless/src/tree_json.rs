//! Structured JSON serializers for UI trees and lint reports.

use crate::json::JsonWriter;
use mara_scene::host::Wakeup;
use mara_testing::{LintFinding, LintReport};
use mara_ui::{AccessNode, AccessRole, AccessTree, Ui};

/// Formats a mounted UI tree as JSON matching the headless CLI tree schema.
pub fn tree_to_json(
    window_index: usize,
    title: &str,
    ui: &Ui,
    frame: u64,
    time_ms: f64,
    wakeup: Wakeup,
    pretty: bool,
) -> String {
    let (viewport, scale) = ui.viewport();
    let tree = ui.access_tree();
    let mut w = JsonWriter::new(pretty);
    w.begin_object();

    w.key("window");
    w.begin_object();
    w.key("index");
    w.u64(window_index as u64);
    w.key("title");
    w.str(title);
    w.end_object();

    w.key("viewport");
    w.begin_object();
    w.key("width");
    w.f32(viewport.width);
    w.key("height");
    w.f32(viewport.height);
    w.end_object();

    w.key("scale");
    w.f32(scale);
    w.key("frame");
    w.u64(frame);
    w.key("time_ms");
    w.f64((time_ms * 1000.0).round() / 1000.0);

    w.key("wakeup");
    match wakeup {
        Wakeup::Idle => w.str("idle"),
        Wakeup::NextFrame => w.str("next_frame"),
        Wakeup::At(_) => w.str("at"),
    }

    w.key("root");
    let mut next_id = 1u64;
    if let Some(root) = tree.root() {
        write_node(&mut w, ui, &tree, root, &mut next_id);
    } else {
        w.null();
    }

    w.end_object();
    w.finish()
}

fn role_label(role: AccessRole) -> String {
    match role {
        AccessRole::Window => "Window".to_string(),
        AccessRole::Widget(r) => format!("{r:?}"),
        AccessRole::Text => "Text".to_string(),
        AccessRole::ScrollArea => "ScrollArea".to_string(),
        _ => "Container".to_string(),
    }
}

fn write_node(
    w: &mut JsonWriter,
    ui: &Ui,
    tree: &AccessTree,
    node: &AccessNode,
    next_id: &mut u64,
) {
    let seq_id = *next_id;
    *next_id += 1;

    w.begin_object();
    w.key("id");
    w.u64(seq_id);
    w.key("role");
    w.str(&role_label(node.role));
    w.key("test_id");
    w.opt_str(node.test_id.as_deref());
    w.key("name");
    w.str(node.name.as_str());
    w.key("value");
    w.opt_str(if node.state.protected {
        None
    } else {
        node.value.as_deref()
    });
    let text = ui.node_text(node.id).filter(|_| !node.state.protected);
    w.key("text");
    w.opt_str(text);

    w.key("rect");
    w.begin_object();
    w.key("x");
    w.f32(node.bounds.x);
    w.key("y");
    w.f32(node.bounds.y);
    w.key("width");
    w.f32(node.bounds.width);
    w.key("height");
    w.f32(node.bounds.height);
    w.end_object();

    w.key("state");
    w.begin_object();
    w.key("focused");
    w.bool(node.state.focused);
    w.key("focus_visible");
    w.bool(node.state.focused && ui.is_focus_visible(node.id));
    w.key("hovered");
    w.bool(ui.is_hovered(node.id));
    w.key("disabled");
    w.bool(node.state.disabled);
    w.key("hidden");
    w.bool(node.state.hidden);
    w.key("protected");
    w.bool(node.state.protected);
    w.end_object();

    w.key("scroll");
    if let Some(scroll) = node.scroll {
        w.begin_object();
        w.key("x");
        w.f32(scroll.offset.x);
        w.key("y");
        w.f32(scroll.offset.y);
        w.key("max_x");
        w.f32(scroll.max.x);
        w.key("max_y");
        w.f32(scroll.max.y);
        w.end_object();
    } else {
        w.null();
    }

    w.key("children");
    w.begin_array();
    for child in node.children.iter().filter_map(|&c| tree.get(c)) {
        write_node(w, ui, tree, child, next_id);
    }
    w.end_array();

    w.end_object();
}

/// Formats a [`LintReport`] as structured JSON.
pub fn lint_to_json(report: &LintReport, pretty: bool) -> String {
    let mut w = JsonWriter::new(pretty);
    w.begin_object();
    w.key("clean");
    w.bool(report.is_clean());
    w.key("count");
    w.u64(report.findings().len() as u64);
    w.key("allowed_count");
    w.u64(report.allowed().len() as u64);

    w.key("findings");
    w.begin_array();
    for f in report.findings() {
        write_finding(&mut w, f, None);
    }
    w.end_array();

    w.key("allowed");
    w.begin_array();
    for a in report.allowed() {
        write_finding(&mut w, &a.finding, Some(&a.reason));
    }
    w.end_array();

    w.end_object();
    w.finish()
}

fn write_finding(w: &mut JsonWriter, f: &LintFinding, reason: Option<&str>) {
    w.begin_object();
    w.key("rule");
    w.str(f.rule.as_str());

    w.key("element");
    w.begin_object();
    w.key("test_id");
    w.opt_str(f.element.test_id.as_deref());
    w.key("role");
    match f.element.role {
        Some(r) => w.str(&format!("{r:?}")),
        None => w.null(),
    }
    w.key("text");
    w.opt_str(f.element.text.as_deref());
    w.key("path");
    w.str(&f.element.path);
    w.end_object();

    w.key("bounds");
    w.begin_object();
    w.key("x");
    w.f32(f.element.bounds.x);
    w.key("y");
    w.f32(f.element.bounds.y);
    w.key("width");
    w.f32(f.element.bounds.width);
    w.key("height");
    w.f32(f.element.bounds.height);
    w.end_object();

    w.key("message");
    w.str(&f.message);
    w.key("fix");
    w.str(&f.fix);
    if let Some(reason) = reason {
        w.key("reason");
        w.str(reason);
    }
    w.end_object();
}
