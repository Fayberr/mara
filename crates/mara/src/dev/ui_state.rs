//! Scroll offsets, focus and field contents of elements with a `test_id`,
//! read from and put back into a window through the public API of `mara-ui`.

use mara_dev::proto::{decode, encode};
use mara_scene::host::WindowContent;
use mara_types::{Key, KeyCode, KeyEvent, KeyState, Modifiers, Point, WindowEvent};
use mara_ui::{AccessAction, NodeId, Role, Ui};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const SCROLL: &str = "scroll";
const FOCUS: &str = "focus";
const TEXT: &str = "text";

/// How long content that loads later is waited for.
const PATIENCE: Duration = Duration::from_secs(3);

/// Every node with its `test_id` and which one of that name it is.
fn named(ui: &Ui) -> Vec<(NodeId, String, usize)> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    let mut stack = vec![ui.root()];
    while let Some(id) = stack.pop() {
        if let Some(name) = ui.test_id(id) {
            // Markers of the frame and of this overlay are not app state.
            if !name.starts_with("__mara") && !name.starts_with("mara-dev") {
                let n = counts.entry(name.to_string()).or_default();
                out.push((id, name.to_string(), *n));
                *n += 1;
            }
        }
        stack.extend(ui.children(id).iter().rev());
    }
    out
}

/// The state worth carrying over, one entry per line.
pub(super) fn capture(ui: &Ui) -> Vec<String> {
    let nodes = named(ui);
    let mut entries = Vec::new();
    for (id, name, n) in &nodes {
        let n = n.to_string();
        if ui.is_scrollable(*id)
            && let Some(at) = ui.scroll_offset(*id)
        {
            let (x, y) = (at.x.to_string(), at.y.to_string());
            entries.push(encode(&[SCROLL, name, &n, &x, &y]));
        }
        if matches!(ui.role(*id), Some(Role::TextInput | Role::SpinButton))
            && let Some(value) = ui.aria_value(*id)
            // Empty is also what a password reports.
            && !value.is_empty()
        {
            entries.push(encode(&[TEXT, name, &n, &value]));
        }
    }
    // Focus belongs to the closest ancestor that has a name.
    let mut at = ui.focused();
    while let Some(id) = at {
        if let Some((_, name, n)) = nodes.iter().find(|(node, _, _)| *node == id) {
            entries.push(encode(&[FOCUS, name, &n.to_string()]));
            break;
        }
        at = ui.parent(id);
    }
    entries
}

/// State waiting for its elements to appear.
pub(super) struct Restore {
    pending: Vec<String>,
    until: Instant,
}

impl Restore {
    pub(super) fn new(snapshot: &str) -> Option<Restore> {
        let pending: Vec<String> = snapshot
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        (!pending.is_empty()).then(|| Restore {
            pending,
            until: Instant::now() + PATIENCE,
        })
    }

    /// Entries not yet placed, to be carried on to a later process.
    pub(super) fn pending(&self) -> &[String] {
        &self.pending
    }

    /// Whether there is nothing left to do.
    pub(super) fn done(&self) -> bool {
        self.pending.is_empty() || Instant::now() >= self.until
    }

    /// Puts back what has somewhere to go. The window must be laid out.
    pub(super) fn apply(&mut self, ui: &mut Ui) {
        let nodes = named(ui);
        let find = |name: &str, n: &str| {
            let n: usize = n.parse().ok()?;
            nodes
                .iter()
                .find(|(_, other, i)| other == name && *i == n)
                .map(|(id, _, _)| *id)
        };
        // Typing and focusing move the view, so scrolling comes last.
        let rank = |line: &String| match line.split('\t').next() {
            Some(TEXT) => 0,
            Some(FOCUS) => 1,
            _ => 2,
        };
        let mut pending = std::mem::take(&mut self.pending);
        pending.sort_by_key(rank);
        for line in pending {
            let fields = decode(&line);
            let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
            let placed = match fields.as_slice() {
                [TEXT, name, n, value] => find(name, n).map(|id| set_text(ui, id, value)),
                [FOCUS, name, n] => find(name, n).and_then(|id| focus(ui, id).then_some(())),
                [SCROLL, name, n, x, y] => {
                    let at = x.parse().ok().zip(y.parse().ok());
                    find(name, n)
                        .filter(|&id| ui.is_scrollable(id))
                        .zip(at)
                        .map(|(id, (x, y))| ui.set_scroll_offset(id, Point::new(x, y)))
                }
                _ => Some(()),
            };
            if placed.is_none() {
                self.pending.push(line);
            }
        }
    }
}

/// Focuses the element, or the first thing in it that can be.
fn focus(ui: &mut Ui, id: NodeId) -> bool {
    let mut stack = vec![id];
    while let Some(id) = stack.pop() {
        if ui.is_focusable(id) {
            return ui.focused() == Some(id) || ui.perform_access_action(id, AccessAction::Focus);
        }
        stack.extend(ui.children(id).iter().rev());
    }
    false
}

/// Replaces a field's content by typing it, so that the app hears of it.
fn set_text(ui: &mut Ui, id: NodeId, value: &str) {
    if ui.aria_value(id).is_some_and(|now| now.as_str() == value) {
        return;
    }
    let before = ui.focused();
    if !focus(ui, id) {
        return;
    }
    let select_all = KeyEvent::new(
        Key::Character("a".into()),
        KeyCode::KeyA,
        KeyState::Pressed,
        Modifiers::CONTROL,
    );
    ui.handle(WindowEvent::Key(select_all));
    let mut typed = KeyEvent::new(
        Key::Unidentified,
        KeyCode::Unidentified,
        KeyState::Pressed,
        Modifiers::NONE,
    );
    typed.text = Some(value.to_string().into());
    ui.handle(WindowEvent::Key(typed));
    if let Some(before) = before {
        focus(ui, before);
    }
}
