//! Suggestions while typing: a popup at the caret after a sign such as `@`, filtered as the
//! user types. Answers may come later, from a thread or a task, and stale ones are dropped.

use super::model::Field;
use crate::style::token;
use crate::surface::surface;
use crate::theme::{Theme, use_theme};
use mara_reactive::{Scope, Signal, SignalSender, effect, signal, untrack};
use mara_scene::Scene;
use mara_text::{OBJECT, TextObject};
use mara_types::{Color, Key, KeyEvent, Point, Rect, SharedStr, Size};
use mara_ui::{
    Align, Element, Interactive, IntoElement, Leaf, LeafCx, NodeId, NodeRef, Overlay, OverlayExt,
    Placement, Role, ScrollExt, ScrollHandle, Styled, column, leaf, overlay, row, text,
    virtual_list,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const ROW: f32 = 32.0;
const VISIBLE: usize = 8;
const WIDTH: f32 = 280.0;
/// A longer word after a sign is not taken for a query.
const MAX_QUERY: usize = 64;

/// One choice in a completion popup.
///
/// ```
/// use mara_widgets::{Suggestion, TextObject};
/// let sam = Suggestion::new("Sam Rivera")
///     .detail("Available")
///     .object(TextObject::new(1, 7, "@Sam"));
/// let smile = Suggestion::new("smile").text("\u{1F604}");
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub label: SharedStr,
    /// Shown muted at the end of the row.
    pub detail: SharedStr,
    pub insert: Insertion,
}

/// What choosing a [`Suggestion`] puts into the field, in place of the sign and query.
#[derive(Clone, Debug, PartialEq)]
pub enum Insertion {
    Text(SharedStr),
    /// An object in a [`rich_text_area`](crate::rich_text_area); its plain text elsewhere.
    Object(TextObject),
}

impl Suggestion {
    /// Inserts its label as text unless told otherwise.
    pub fn new(label: impl Into<SharedStr>) -> Self {
        let label = label.into();
        Self {
            insert: Insertion::Text(label.clone()),
            label,
            detail: SharedStr::default(),
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedStr>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn text(mut self, text: impl Into<SharedStr>) -> Self {
        self.insert = Insertion::Text(text.into());
        self
    }

    pub fn object(mut self, object: TextObject) -> Self {
        self.insert = Insertion::Object(object);
        self
    }
}

/// The answer of a completion provider: now, or later.
pub enum Suggestions {
    Ready(Vec<Suggestion>),
    Later(Box<dyn FnOnce(SuggestionReply)>),
}

impl Suggestions {
    /// Answers later. `start` hands the reply to whatever finds the suggestions, a thread
    /// or a task; until it answers, the popup keeps what it showed.
    ///
    /// ```
    /// use mara_widgets::{Suggestion, Suggestions};
    /// let search = |query: &str| {
    ///     let query = query.to_owned();
    ///     Suggestions::later(move |reply| {
    ///         std::thread::spawn(move || reply.send(vec![Suggestion::new(query)]));
    ///     })
    /// };
    /// # let _ = search("a");
    /// ```
    pub fn later(start: impl FnOnce(SuggestionReply) + 'static) -> Self {
        Self::Later(Box::new(start))
    }
}

impl From<Vec<Suggestion>> for Suggestions {
    fn from(suggestions: Vec<Suggestion>) -> Self {
        Self::Ready(suggestions)
    }
}

impl std::fmt::Debug for Suggestions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready(all) => f.debug_tuple("Ready").field(all).finish(),
            Self::Later(_) => f.write_str("Later"),
        }
    }
}

type Inbox = (u64, Vec<Suggestion>);

/// Where a late answer goes. `Send`, so a thread may answer.
pub struct SuggestionReply {
    sender: SignalSender<Inbox>,
    ticket: u64,
}

impl SuggestionReply {
    /// Shows these suggestions, unless the user has typed on since the question. May be
    /// called again with more. Returns `false` once the app is gone.
    pub fn send(&self, suggestions: Vec<Suggestion>) -> bool {
        let ticket = self.ticket;
        self.sender.update(move |inbox| {
            // An older answer arriving late must not replace a newer one.
            if ticket >= inbox.0 {
                *inbox = (ticket, suggestions);
            }
        })
    }
}

impl std::fmt::Debug for SuggestionReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SuggestionReply")
            .field("ticket", &self.ticket)
            .finish_non_exhaustive()
    }
}

pub(super) type Provider = Box<dyn Fn(&str) -> Suggestions>;
pub(super) type RowView = Rc<dyn Fn(&Suggestion) -> Element>;

/// One sign and who answers for it.
pub(super) struct Source {
    pub sign: char,
    /// Only at the very start of the text, as slash commands are.
    pub at_start: bool,
    pub provide: Provider,
}

/// What the user is completing: a sign and the word after it, up to the caret.
#[derive(Clone, Debug, PartialEq)]
struct Query {
    source: usize,
    /// Where the sign stands.
    at: usize,
    word: String,
}

/// The query ending at `caret`, if there is one.
fn query_at(text: &str, caret: usize, signs: &[(char, bool)]) -> Option<Query> {
    let before = text.get(..caret)?;
    for (count, (at, c)) in before.char_indices().rev().enumerate() {
        if c.is_whitespace() || c == OBJECT || count > MAX_QUERY {
            return None;
        }
        let Some(source) = signs.iter().position(|&(sign, _)| sign == c) else {
            continue;
        };
        let opens = match before[..at].chars().next_back() {
            None => true,
            Some(c) => !signs[source].1 && (c.is_whitespace() || c == OBJECT || c == '('),
        };
        if opens {
            return Some(Query {
                source,
                at,
                word: before[at + c.len_utf8()..].to_owned(),
            });
        }
    }
    None
}

/// The popup of one field.
pub(super) struct Completer {
    sources: Vec<Source>,
    signs: Vec<(char, bool)>,
    current: RefCell<Option<Query>>,
    /// The sign whose popup the user closed; it stays closed.
    dismissed: Cell<Option<usize>>,
    ticket: Cell<u64>,
    inbox: Signal<Inbox>,
    shown: Signal<Rc<Vec<Suggestion>>>,
    highlight: Signal<usize>,
    pub open: Signal<bool>,
    /// Whether the popup was opened here and nobody else has closed it.
    expected_open: Cell<bool>,
    /// Bumped to place the anchor again.
    moved: Signal<u64>,
    scroll: ScrollHandle,
    /// The line height, for the anchor.
    pub line: Rc<Cell<f32>>,
    pub anchor: NodeRef,
    /// The open popup list box node, exposed as `aria-controls` on the field.
    pub popup_ref: NodeRef,
    /// The currently highlighted option node, exposed as `aria-activedescendant`.
    pub active_node: Signal<Option<NodeId>>,
}

/// How a key was taken.
pub(super) enum Taken {
    No,
    Yes,
    /// Choose the suggestion at this position.
    Accept(usize),
}

impl Completer {
    /// Call while building the field, since it makes signals.
    pub fn new(sources: Vec<Source>) -> Option<Rc<Self>> {
        let cx = Scope::current()?;
        let completer = Rc::new(Self {
            signs: sources.iter().map(|s| (s.sign, s.at_start)).collect(),
            sources,
            current: RefCell::default(),
            dismissed: Cell::new(None),
            ticket: Cell::new(0),
            inbox: signal((0, Vec::new())),
            shown: signal(Rc::default()),
            highlight: signal(0),
            open: signal(false),
            expected_open: Cell::new(false),
            moved: signal(0),
            scroll: cx.scroll_handle(),
            line: Rc::default(),
            anchor: cx.node_ref(),
            popup_ref: cx.node_ref(),
            active_node: signal(None),
        });
        let late = completer.clone();
        effect(move || {
            late.inbox.with(|(ticket, all)| {
                let wanted = late.current.borrow().is_some();
                if wanted && *ticket == late.ticket.get() {
                    untrack(|| late.show(all.clone()));
                }
            });
        });
        // Closed from outside, by a press elsewhere.
        let outside = completer.clone();
        effect(move || {
            if !outside.open.get() && outside.expected_open.replace(false) {
                outside.dismiss();
            }
        });
        Some(completer)
    }

    /// Where the popup belongs: the byte of the sign.
    pub fn at(&self) -> Option<usize> {
        self.current.borrow().as_ref().map(|q| q.at)
    }

    /// Reads the field after a change and asks the provider about a new query.
    pub fn update(&self, field: &Field) {
        let editor = &field.editor;
        // While composing, the keys and the text belong to the input method.
        if editor.preedit().is_some() {
            return;
        }
        let query = (field.focused && editor.selection().is_empty())
            .then(|| query_at(editor.text(), editor.focus().index, &self.signs))
            .flatten();
        if query.as_ref().map(|q| q.at) != self.dismissed.get() {
            self.dismissed.set(None);
        }
        let query = query.filter(|q| self.dismissed.get() != Some(q.at));
        if *self.current.borrow() == query {
            return;
        }
        let Some(query) = query else {
            self.current.replace(None);
            self.show(Vec::new());
            return;
        };
        let same_sign = self
            .current
            .borrow()
            .as_ref()
            .is_some_and(|q| q.at == query.at && q.source == query.source);
        self.current.replace(Some(query.clone()));
        if !same_sign {
            self.show(Vec::new());
        }
        self.moved.update(|m| *m += 1);
        self.ticket.set(self.ticket.get() + 1);
        let Some(source) = self.sources.get(query.source) else {
            return;
        };
        // Signals the provider reads are its business, not a dependency of ours.
        match untrack(|| (source.provide)(&query.word)) {
            Suggestions::Ready(all) => self.show(all),
            Suggestions::Later(start) => untrack(|| {
                start(SuggestionReply {
                    sender: self.inbox.sender(),
                    ticket: self.ticket.get(),
                });
            }),
        }
    }

    fn show(&self, all: Vec<Suggestion>) {
        let changed = self.shown.with_untracked(|shown| **shown != all);
        if changed {
            let open = !all.is_empty();
            self.shown.set(Rc::new(all));
            self.highlight.set(0);
            self.scroll.scroll_to(Point::ZERO);
            self.expected_open.set(open);
            self.open.set(open);
        }
    }

    /// Closes the popup for the current sign.
    pub fn dismiss(&self) {
        self.dismissed.set(self.at());
        self.current.replace(None);
        self.expected_open.set(false);
        self.active_node.set(None);
        self.shown.set(Rc::default());
        self.open.set(false);
    }

    /// The range the chosen suggestion replaces, and what goes there.
    pub fn choose(&self, position: usize) -> Option<(std::ops::Range<usize>, Insertion)> {
        let query = self.current.borrow().clone()?;
        let sign = self.signs.get(query.source)?.0;
        let insert = self
            .shown
            .with_untracked(|shown| shown.get(position).map(|s| s.insert.clone()))?;
        Some((
            query.at..query.at + sign.len_utf8() + query.word.len(),
            insert,
        ))
    }

    pub fn key(&self, event: &KeyEvent) -> Taken {
        let count = self.shown.with_untracked(|s| s.len());
        if count == 0 || !self.open.get_untracked() {
            return Taken::No;
        }
        let m = event.modifiers;
        if m.control || m.alt || m.super_key {
            return Taken::No;
        }
        let at = self.highlight.get_untracked().min(count - 1);
        match event.key {
            Key::ArrowDown => self.highlight_at((at + 1) % count),
            Key::ArrowUp => self.highlight_at((at + count - 1) % count),
            Key::PageDown => self.highlight_at((at + VISIBLE - 1).min(count - 1)),
            Key::PageUp => self.highlight_at(at.saturating_sub(VISIBLE - 1)),
            Key::Enter | Key::Tab if !m.shift => return Taken::Accept(at),
            Key::Escape => self.dismiss(),
            _ => return Taken::No,
        }
        Taken::Yes
    }

    fn highlight_at(&self, position: usize) {
        self.highlight.set(position);
        let info = untrack(|| self.scroll.info());
        let top = position as f32 * ROW;
        if top < info.offset.y {
            self.scroll.scroll_to(Point::new(0.0, top));
        } else if info.viewport.height > 0.0 && top + ROW > info.offset.y + info.viewport.height {
            self.scroll
                .scroll_to(Point::new(0.0, top + ROW - info.viewport.height));
        }
    }

    /// The invisible element the popup is placed against. The field puts it at the sign.
    pub fn anchor_element(&self) -> Element {
        let line = self.line.clone();
        let moved = self.moved;
        leaf(Anchor(line), move || moved.get())
            .node_ref(self.anchor)
            .pointer_events(false)
    }

    /// The popup, which `accept` is told the chosen position of. `field` supplies
    /// the vertical edges so the popover gap clears the field border and focus ring.
    pub fn popup(
        self: &Rc<Self>,
        accept: Rc<dyn Fn(usize)>,
        view: Option<RowView>,
        field: Option<NodeRef>,
    ) -> Element {
        let mut options = Overlay::popover()
            .anchor(self.anchor)
            .placement(Placement::TopStart)
            .gap(6.0)
            .take_focus(false)
            .dismiss_on_escape(false);
        if let Some(field) = field {
            options = options.vertical_anchor(field);
        }
        let completer = self.clone();
        overlay(self.open, options, move |_| {
            panel(use_theme(), &completer, accept.clone(), view.clone())
        })
    }
}

struct Anchor(Rc<Cell<f32>>);

impl Leaf for Anchor {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::new(1.0, self.0.get())
    }

    fn paint(&mut self, _cx: &mut LeafCx<'_>, _rect: Rect, _out: &mut Scene) {}
}

fn panel(
    theme: Signal<Theme>,
    completer: &Rc<Completer>,
    accept: Rc<dyn Fn(usize)>,
    view: Option<RowView>,
) -> Element {
    let (shown, highlight, active_node) =
        (completer.shown, completer.highlight, completer.active_node);
    // Rows are keyed by position and content, so that a new list shows new rows.
    let items = move || {
        let all = shown.get();
        (0..all.len())
            .map(|i| (i, all[i].clone()))
            .collect::<Vec<_>>()
    };
    let row_view = move |cx: Scope, item: Signal<(usize, Suggestion)>| {
        let (position, suggestion) = item.get_untracked();
        suggestion_row(
            cx,
            theme,
            highlight,
            active_node,
            position,
            &suggestion,
            &accept,
            view.as_ref(),
        )
    };
    let key = |item: &(usize, Suggestion)| (item.0, item.1.label.clone(), item.1.detail.clone());
    surface(column(), theme)
        .width(WIDTH)
        .padding(4.0)
        .node_ref(completer.popup_ref)
        .role(Role::ListBox)
        .aria_label("Suggestions")
        .aria_active_descendant_rx(move || active_node.get())
        // The focus stays where the typing happens.
        .on_pointer_down(|e| e.prevent_default())
        .child(
            virtual_list(items, ROW, key, row_view)
                .scroll_handle(completer.scroll)
                .height_rx(move || shown.with(|s| s.len().min(VISIBLE)) as f32 * ROW),
        )
}

#[allow(clippy::too_many_arguments)]
fn suggestion_row(
    cx: Scope,
    theme: Signal<Theme>,
    highlight: Signal<usize>,
    active_node: Signal<Option<NodeId>>,
    position: usize,
    suggestion: &Suggestion,
    accept: &Rc<dyn Fn(usize)>,
    view: Option<&RowView>,
) -> Element {
    let content = match view {
        Some(view) => view(suggestion),
        None => row()
            .align(Align::Center)
            .gap(8.0)
            .grow(1.0)
            .min_width(0.0)
            .child(
                text(suggestion.label.clone())
                    .grow(1.0)
                    .min_width(0.0)
                    .max_lines(1)
                    .ellipsis(true),
            )
            .child(
                text(suggestion.detail.clone())
                    .shrink(0.0)
                    .max_width(WIDTH / 2.0)
                    .max_lines(1)
                    .ellipsis(true)
                    .color_rx(token(theme, |t| t.colors.text_muted)),
            )
            .into_element(),
    };
    let lit = move || highlight.get() == position;
    let row_ref = cx.node_ref();
    effect(move || {
        if lit()
            && let Some(id) = row_ref.get()
        {
            active_node.set(Some(id));
        }
    });
    let accept = accept.clone();
    row()
        .height(ROW)
        .align(Align::Center)
        .padding_x(8.0)
        .radius_rx(token(theme, |t| t.radius.sm + 1.0))
        .node_ref(row_ref)
        .role(Role::ListOption)
        .focusable(false)
        .aria_label(suggestion.label.clone())
        .aria_selected_rx(lit)
        .aria_value_rx(move || SharedStr::from(if lit() { "highlighted" } else { "" }))
        .bg_rx(move || {
            let on = lit();
            theme.with(|t| {
                if on {
                    t.colors.active
                } else {
                    Color::TRANSPARENT
                }
            })
        })
        .on_pointer_move(move |_| {
            if highlight.get_untracked() != position {
                highlight.set(position);
            }
        })
        .on_pointer_down(|e| e.prevent_default())
        .on_click(move || accept(position))
        .child(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_is_a_sign_at_a_word_start_and_the_word_after_it() {
        let signs = [('@', false), ('/', true), (':', false)];
        let query =
            |text: &str| query_at(text, text.len(), &signs).map(|q| (q.source, q.at, q.word));
        assert_eq!(query("@"), Some((0, 0, String::new())));
        assert_eq!(query("hi @sam"), Some((0, 3, "sam".into())));
        assert_eq!(query("(@sam"), Some((0, 1, "sam".into())));
        assert_eq!(query("\u{FFFC}@s"), Some((0, 3, "s".into())));
        assert_eq!(query("mail@example"), None);
        assert_eq!(query("@sam "), None);
        assert_eq!(query("http:"), None);
        assert_eq!(query("@a:b"), Some((0, 0, "a:b".into())));
        assert_eq!(query("/shr"), Some((1, 0, "shr".into())));
        assert_eq!(query("a /shr"), None, "only at the start");
        assert_eq!(query(&format!("@{}", "a".repeat(80))), None);
        assert_eq!(
            query_at("@sam there", 4, &signs).map(|q| q.word),
            Some("sam".into())
        );
    }
}
