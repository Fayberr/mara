//! Queries for locating elements in a mounted [`Ui`].

use crate::tree::{format_node_summary, format_tree};
use mara_types::Point;
use mara_ui::{NodeId, Role, Ui, find_in_text, without_soft_hyphens};
use std::fmt;

/// A selector passed to `TestApp` interaction methods.
///
/// Plain strings match exact text (`"Save"`). Use the constructors for other
/// selectors: [`text_contains`], [`role`], [`role_name`], and [`test_id`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Query {
    /// Exact match on a text node's text.
    Text(String),
    /// Substring match on a text node's text.
    TextContains(String),
    /// Match on accessibility role, with optional exact accessible name.
    ///
    /// The accessible name is `aria_label` if set, otherwise concatenated descendant text.
    Role { role: Role, name: Option<String> },
    /// Exact match on `test_id`.
    TestId(String),
}

impl Query {
    /// Matches a text node whose text equals `value`.
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    /// Matches a text node whose text contains `needle`.
    pub fn text_contains(needle: impl Into<String>) -> Self {
        Self::TextContains(needle.into())
    }

    /// Matches a node with the given accessibility `role`.
    pub fn role(role: Role) -> Self {
        Self::Role { role, name: None }
    }

    /// Matches a node with the given accessibility `role` and accessible `name`.
    pub fn role_name(role: Role, name: impl Into<String>) -> Self {
        Self::Role {
            role,
            name: Some(name.into()),
        }
    }

    /// Constrains a [`Query::Role`] to an exact accessible name.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        if let Self::Role {
            name: ref mut slot, ..
        } = self
        {
            *slot = Some(name.into());
        }
        self
    }

    /// Matches a node with the given `test_id`.
    pub fn test_id(id: impl Into<String>) -> Self {
        Self::TestId(id.into())
    }
}

impl fmt::Display for Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(t) => write!(f, "text({t:?})"),
            Self::TextContains(t) => write!(f, "text_contains({t:?})"),
            Self::Role { role, name: None } => write!(f, "role({role:?})"),
            Self::Role {
                role,
                name: Some(name),
            } => write!(f, "role({role:?}, name={name:?})"),
            Self::TestId(id) => write!(f, "test_id({id:?})"),
        }
    }
}

impl From<&str> for Query {
    fn from(value: &str) -> Self {
        Self::Text(value.to_string())
    }
}

impl From<String> for Query {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&String> for Query {
    fn from(value: &String) -> Self {
        Self::Text(value.clone())
    }
}

/// Shorthand for [`Query::text`].
pub fn text(value: impl Into<String>) -> Query {
    Query::text(value)
}

/// Shorthand for [`Query::text_contains`].
pub fn text_contains(needle: impl Into<String>) -> Query {
    Query::text_contains(needle)
}

/// Shorthand for [`Query::role`].
pub fn role(role: Role) -> Query {
    Query::role(role)
}

/// Shorthand for [`Query::role_name`].
pub fn role_name(role: Role, name: impl Into<String>) -> Query {
    Query::role_name(role, name)
}

/// Shorthand for [`Query::test_id`].
pub fn test_id(id: impl Into<String>) -> Query {
    Query::test_id(id)
}

/// A position for [`TestApp::drag`](crate::TestApp::drag): either a [`Query`]
/// (resolved to its center) or explicit logical coordinates.
#[derive(Clone, Debug)]
pub enum Target {
    Query(Query),
    Point(Point),
}

impl From<Query> for Target {
    fn from(q: Query) -> Self {
        Self::Query(q)
    }
}

impl From<&str> for Target {
    fn from(s: &str) -> Self {
        Self::Query(Query::from(s))
    }
}

impl From<String> for Target {
    fn from(s: String) -> Self {
        Self::Query(Query::from(s))
    }
}

impl From<Point> for Target {
    fn from(p: Point) -> Self {
        Self::Point(p)
    }
}

impl From<(f32, f32)> for Target {
    fn from((x, y): (f32, f32)) -> Self {
        Self::Point(Point::new(x, y))
    }
}

/// Wheel displacement in logical pixels for [`TestApp::scroll`](crate::TestApp::scroll).
///
/// Follows `WheelDelta::Pixels`: positive `y` scrolls toward the top, negative
/// `y` scrolls down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollDelta(pub Point);

impl From<Point> for ScrollDelta {
    fn from(p: Point) -> Self {
        Self(p)
    }
}

impl From<(f32, f32)> for ScrollDelta {
    fn from((x, y): (f32, f32)) -> Self {
        Self(Point::new(x, y))
    }
}

impl From<f32> for ScrollDelta {
    fn from(dy: f32) -> Self {
        Self(Point::new(0.0, dy))
    }
}

/// Returns every visible node matching `query` in tree order.
pub fn find_all(ui: &Ui, query: &Query) -> Vec<NodeId> {
    let mut matches = Vec::new();
    collect(ui, ui.root(), query, &mut matches);
    matches
}

fn collect(ui: &Ui, id: NodeId, query: &Query, out: &mut Vec<NodeId>) {
    if !ui.is_visible(id) {
        return;
    }
    if !ui.is_fragment(id) && node_matches(ui, id, query) {
        out.push(id);
    }
    for &child in ui.children(id) {
        collect(ui, child, query, out);
    }
}

fn effective_name(ui: &Ui, id: NodeId) -> String {
    if let Some(label) = ui.aria_label(id) {
        label.to_string()
    } else {
        ui.text_content(id)
    }
}

fn node_matches(ui: &Ui, id: NodeId, query: &Query) -> bool {
    match query {
        Query::Text(expected) => ui
            .node_text(id)
            .is_some_and(|t| t == expected || without_soft_hyphens(t) == *expected),
        Query::TextContains(needle) => ui
            .node_text(id)
            .is_some_and(|t| t.contains(needle.as_str()) || !find_in_text(t, needle).is_empty()),
        Query::Role { role, name } => {
            if ui.role(id) != Some(*role) {
                return false;
            }
            match name {
                None => true,
                Some(expected) => effective_name(ui, id) == *expected,
            }
        }
        Query::TestId(expected) => ui.test_id(id).as_deref() == Some(expected.as_str()),
    }
}

/// Resolves `query` to a single visible node, panicking with a readable tree
/// dump when there are zero or multiple matches.
pub fn resolve_one(ui: &Ui, query: &Query) -> NodeId {
    let matches = find_all(ui, query);
    match matches.as_slice() {
        [only] => *only,
        [] => {
            let hint = find_hint(ui, query);
            let tree = format_tree(ui, &[]);
            panic!("query {query} matched no visible elements.{hint}\n\nCurrent tree:\n{tree}");
        }
        many => {
            let mut list = String::new();
            let snapshot = ui.access_tree();
            for &id in many {
                list.push_str("  - ");
                list.push_str(&format_node_summary(ui, &snapshot, id));
                list.push('\n');
            }
            let tree = format_tree(ui, many);
            panic!(
                "query {query} is ambiguous: matched {} elements:\n{list}\nCurrent tree:\n{tree}",
                many.len()
            );
        }
    }
}

fn find_hint(ui: &Ui, query: &Query) -> String {
    let Query::Text(target) = query else {
        return String::new();
    };
    let lower = target.to_ascii_lowercase();
    let mut notes = Vec::new();
    if !find_all(ui, &Query::TestId(target.clone())).is_empty() {
        notes.push(format!(
            "a node has test_id {target:?}; use test_id({target:?})"
        ));
    }
    let mut hidden_match = false;
    let mut partial_match = false;
    let mut stack = vec![ui.root()];
    while let Some(id) = stack.pop() {
        if let Some(t) = ui.node_text(id) {
            if t == target && !ui.is_visible(id) {
                hidden_match = true;
            } else if ui.is_visible(id) && t.to_ascii_lowercase().contains(&lower) {
                partial_match = true;
            }
        }
        stack.extend(ui.children(id).iter().rev().copied());
    }
    if hidden_match {
        notes.push("a hidden element has that exact text".to_string());
    }
    if partial_match {
        notes.push(format!(
            "similar visible text exists; consider text_contains({target:?})"
        ));
    }
    if notes.is_empty() {
        String::new()
    } else {
        format!(" Hint: {}.", notes.join("; "))
    }
}
