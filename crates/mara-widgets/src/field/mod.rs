//! Single line and multiline text fields bound to a `Signal<String>`, and the
//! rich one bound to a `Signal<Document>`.

mod area;
mod caret;
mod clipboard;
mod completion;
mod corner;
mod handle;
mod highlight;
mod input;
mod look;
mod methods;
mod model;
mod objects;
mod spelling;
mod view;

pub use area::{TextArea, rich_text_area, text_area};
pub use caret::{Caret, CaretShape};
pub use completion::{Insertion, Suggestion, SuggestionReply, Suggestions};
pub use corner::AreaResize;
pub use handle::{TextHandle, TextHandleExt};
pub(crate) use look::framed;
pub use spelling::SpellCheck;

use crate::menu::{menu_item, menu_items, open_with};
use crate::style::token;
use crate::theme::{Theme, use_theme};
use completion::{Completer, RowView, Source, Taken};
use mara_reactive::{Reactive, Scope, Signal, effect, signal, untrack};
use mara_text::Document;
use mara_types::{CursorIcon, Key, Point, PointerButton, SharedStr};
use mara_ui::{
    Element, Event, FocusExt, FocusHandle, Interactive, IntoElement, NodeRef, Overflow, Overlay,
    OverlayExt, PointerType, Role, StyleParts, Styled, column, leaf, row,
};
use methods::common_methods;
use model::{Field, Options};
use objects::{ObjectItem, ObjectView};
use spelling::{Corrections, Speller};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use view::FieldView;

type TextRun = Rc<RefCell<Option<Box<dyn FnMut(&str)>>>>;
type CaretSource = Rc<dyn Fn() -> Caret>;
type Flag = Rc<RefCell<Option<Box<dyn Fn() -> bool>>>>;

/// What a field reads its content from and writes it to.
#[derive(Clone, Copy)]
enum Bound {
    Text(Signal<String>),
    Document(Signal<Document>),
}

impl Bound {
    /// Plain text, for assistive tools.
    fn plain(self) -> String {
        match self {
            Self::Text(value) => value.get(),
            Self::Document(value) => value.with(Document::plain_text),
        }
    }
}

/// The parts both kinds of field are made of.
struct Parts {
    root: Element,
    theme: Signal<Theme>,
    value: Bound,
    options: Options,
    placeholder: SharedStr,
    rows: (usize, usize),
    resize_min_height: Option<Rc<Cell<f32>>>,
    invalid: Flag,
    is_password: Rc<Cell<bool>>,
    on_change: TextRun,
    on_submit: TextRun,
    object_view: Option<ObjectView>,
    highlight: Option<highlight::Hook>,
    completions: Vec<Source>,
    suggestion_view: Option<RowView>,
    spelling: Option<Arc<dyn SpellCheck>>,
    handle: Option<TextHandle>,
    /// For a caret of its own.
    caret: Option<CaretSource>,
}

/// What makes any element take the keyboard and be read as a text field.
fn behaving(root: Element, value: Bound, multiline: bool, secret: Rc<Cell<bool>>) -> Element {
    root.cursor(CursorIcon::Text)
        .role(Role::TextInput)
        .focusable(true)
        // A password never leaves the field, not even for assistive tools.
        .aria_secret_rx({
            let secret = secret.clone();
            move || secret.get()
        })
        .aria_multiline(multiline)
        .aria_value_rx(move || {
            let text = value.plain();
            SharedStr::from(if secret.get() { String::new() } else { text })
        })
}

/// A field on `root` with everything left at its default and no look.
fn bare(value: Bound, root: Element, multiline: bool) -> Parts {
    let is_password = Rc::new(Cell::new(false));
    Parts {
        root: behaving(root, value, multiline, is_password.clone()),
        theme: use_theme(),
        value,
        options: Options {
            multiline,
            rich: matches!(value, Bound::Document(_)),
            ..Options::default()
        },
        placeholder: SharedStr::default(),
        rows: (3, 8),
        resize_min_height: None,
        invalid: Flag::default(),
        is_password,
        on_change: TextRun::default(),
        on_submit: TextRun::default(),
        object_view: None,
        highlight: None,
        completions: Vec::new(),
        suggestion_view: None,
        spelling: None,
        handle: None,
        caret: None,
    }
}

fn parts(value: Bound, root: Element, multiline: bool) -> Parts {
    let mut parts = bare(value, root, multiline);
    parts.root = look::framed(parts.root, parts.theme, parts.invalid.clone());
    parts
}

/// One line of editable text on any element, for controls that are built around
/// a text: the element gets the field's focus, keys and pointer. Returns it,
/// the element drawing the text (to be put inside it) and its focus.
pub(crate) fn edit_on(
    root: Element,
    text: Signal<String>,
    mut submit: impl FnMut() + 'static,
) -> (Element, Element, Option<FocusHandle>) {
    let parts = bare(Bound::Text(text), root, false);
    *parts.on_submit.borrow_mut() = Some(Box::new(move |_| submit()));
    let (root, text, link) = parts.build();
    (root, clip(text, Caret::new()), link.focus)
}

/// [`edit_on`] with a placeholder, telling `changed` about what the user did.
pub(crate) fn edit_with(
    root: Element,
    text: Signal<String>,
    placeholder: SharedStr,
    mut changed: impl FnMut() + 'static,
) -> (Element, Element, Option<FocusHandle>) {
    let mut parts = bare(Bound::Text(text), root, false);
    parts.placeholder = placeholder;
    *parts.on_change.borrow_mut() = Some(Box::new(move |_| changed()));
    let (root, text, link) = parts.build();
    (root, clip(text, Caret::new()), link.focus)
}

/// Everything a handler needs to act on the field.
#[derive(Clone)]
struct Link {
    field: Rc<RefCell<Field>>,
    field_ref: Option<NodeRef>,
    value: Bound,
    revision: Signal<u64>,
    /// The elements of a rich field's objects.
    objects: Signal<Vec<ObjectItem>>,
    on_change: TextRun,
    on_submit: TextRun,
    completer: Option<Rc<Completer>>,
    speller: Option<Rc<Speller>>,
    /// Where menus opened on demand live.
    scope: Option<Scope>,
    /// The field's own way to take the keyboard.
    focus: Option<FocusHandle>,
}

impl Link {
    fn redraw(&self) {
        let field = self.field.borrow();
        if field.options.rich {
            let items = objects::items(&field);
            if self.objects.with_untracked(|shown| *shown != items) {
                drop(field);
                self.objects.set(items);
            }
        }
        self.revision.update(|r| *r = r.wrapping_add(1));
        if let Some(completer) = &self.completer {
            completer.update(&self.field.borrow());
        }
    }

    /// Puts the suggestion at `position` in place of what was typed for it.
    fn accept(&self, position: usize) {
        let chosen = self.completer.as_ref().and_then(|c| c.choose(position));
        if let Some((range, insertion)) = chosen {
            self.edit(|f| {
                // A click can choose while an input method composes; its text stays,
                // after the choice.
                f.commit_composition();
                f.complete(range, insertion);
                f.touched();
            });
        }
    }

    /// Runs `edit`, then tells the app if the value changed.
    fn edit<R>(&self, edit: impl FnOnce(&mut Field) -> R) -> R {
        let (out, change) = {
            let mut field = self.field.borrow_mut();
            let out = edit(&mut field);
            (out, field.take_change())
        };
        self.redraw();
        // Without the borrow, so that the app may set the value in turn.
        if let Some(document) = change {
            let text = document.plain_text();
            match self.value {
                Bound::Text(value) => value.set(text.clone()),
                Bound::Document(value) => value.set(document),
            };
            // An edit made from inside `on_change` does not run it again: it is
            // already running and knows what it inserted.
            if let Ok(mut run) = self.on_change.try_borrow_mut()
                && let Some(run) = run.as_mut()
            {
                run(&text);
            }
        }
        out
    }

    /// Asks for corrections of the misspelled word under `point`, to show them at
    /// `at`, and selects it. False if there is none there.
    fn correct_at(&self, point: Point, at: Point) -> bool {
        let Some(speller) = &self.speller else {
            return false;
        };
        let found = {
            let field = self.field.borrow();
            field.layout.as_ref().and_then(|layout| {
                speller.marks(None, None).into_iter().find(|mark| {
                    let rects = layout.selection_rects(mark.clone());
                    rects.iter().any(|r| r.contains(point))
                })
            })
        };
        let Some((range, word)) = found.and_then(|m| speller.word_at(m.start)) else {
            return false;
        };
        self.edit(|f| f.editor.set_selection(range.start, range.end));
        speller.suggest(range, word, at, false);
        true
    }

    /// The same for the word at the caret, for the keyboard.
    fn correct_at_caret(&self) -> bool {
        let Some(speller) = &self.speller else {
            return false;
        };
        let (found, at) = {
            let field = self.field.borrow();
            let at = field.layout.as_ref().map(|layout| {
                let caret = field.caret_rect(layout);
                Point::new(
                    field.origin.x + caret.x - field.scroll.x,
                    field.origin.y + caret.bottom() - field.scroll.y,
                )
            });
            (speller.word_at(field.editor.focus().index), at)
        };
        let (Some((range, word)), Some(at)) = (found, at) else {
            return false;
        };
        speller.suggest(range, word, at, true);
        true
    }

    fn spelling_menu(&self, found: Corrections) {
        let (Some(scope), Some(speller)) = (self.scope, &self.speller) else {
            return;
        };
        let mut items = menu_items();
        for suggestion in &found.suggestions {
            let (link, range, word) = (self.clone(), found.range.clone(), found.word.clone());
            let replacement = suggestion.clone();
            items = items.item(menu_item(suggestion.clone()).on_select(move || {
                link.edit(|f| {
                    f.correct(range.clone(), &word, &replacement);
                    f.touched();
                });
            }));
        }
        if found.suggestions.is_empty() {
            items = items.item(menu_item("No suggestions").disabled(true));
        }
        let (link, speller, word) = (self.clone(), speller.clone(), found.word.clone());
        items = items
            .separator()
            .item(menu_item("Ignore word").on_select(move || {
                speller.ignore(&word);
                link.redraw();
            }));
        let mut options = Overlay::at(found.at);
        if let Some(field_ref) = self.field_ref {
            options = options.direction_from(field_ref);
            if found.by_key {
                options = options.vertical_anchor(field_ref).gap(6.0);
            }
        }
        open_with(scope, items, options, found.by_key);
    }

    fn submit(&self) {
        let text = self.field.borrow().editor.document().plain_text();
        if let Some(run) = self.on_submit.borrow_mut().as_mut() {
            run(&text);
        }
    }

    /// The pointer position in the coordinates of the unscrolled text.
    fn point(&self, e: &Event) -> Point {
        let scroll = self.field.borrow().scroll;
        let at = e.local_position();
        Point::new(at.x + scroll.x, at.y + scroll.y)
    }
}

impl Parts {
    /// Creates the state and wires the events; returns the root, the element
    /// that draws the text and the state.
    fn build(self) -> (Element, Element, Link) {
        let Parts {
            root,
            theme,
            value,
            options,
            placeholder,
            rows,
            resize_min_height,
            invalid: _,
            is_password: _,
            on_change,
            on_submit,
            object_view: _,
            highlight,
            completions,
            suggestion_view,
            spelling,
            handle: app_handle,
            caret,
        } = self;
        let document = match value {
            Bound::Text(value) => Document::from(value.get_untracked()),
            Bound::Document(value) => value.get_untracked(),
        };
        let completer = (!completions.is_empty() && !options.password)
            .then(|| Completer::new(completions))
            .flatten();
        let speller = spelling
            .filter(|_| !options.password)
            .map(|checker| Rc::new(Speller::new(checker)));
        let mut field = Field::new(document, options);
        field.highlighter = highlight.map(highlight::Highlighter::new);
        field.placeholder = placeholder;
        field.rows = rows;
        field.caret = caret
            .as_ref()
            .map(|caret| untrack(|| caret()))
            .unwrap_or_default();
        let scope = Scope::current();
        let needs_ref = completer.is_some() || speller.is_some();
        let field_ref = scope.map(OverlayExt::node_ref).filter(|_| needs_ref);
        let link = Link {
            field: Rc::new(RefCell::new(field)),
            field_ref,
            value,
            revision: signal(0),
            objects: signal(Vec::new()),
            on_change,
            on_submit,
            completer,
            speller,
            scope,
            focus: scope.map(FocusExt::focus_handle),
        };
        if let Some(speller) = &link.speller {
            let (checked, revision) = (speller.clone(), link.revision);
            effect(move || {
                if checked.receive() {
                    revision.update(|r| *r = r.wrapping_add(1));
                }
            });
            let (asked, menus) = (speller.clone(), link.clone());
            effect(move || {
                // The menu gives the keyboard back to whoever had it when it opened,
                // so it waits until that is the field. A fast checker can answer
                // before a right click has moved the focus.
                menus.revision.get();
                if let Some(found) = asked.corrections.get()
                    && menus.field.borrow().focused
                {
                    asked.corrections.set(None);
                    untrack(|| menus.spelling_menu(found));
                }
            });
        }
        let from_app = link.clone();
        effect(move || {
            let changed = match from_app.value {
                Bound::Text(value) => value.with(|v| from_app.field.borrow_mut().set_text(v)),
                Bound::Document(value) => {
                    value.with(|d| from_app.field.borrow_mut().set_document(d))
                }
            };
            if changed {
                from_app.redraw();
            }
        });
        if let Some(caret) = caret {
            let (field, revision) = (link.field.clone(), link.revision);
            effect(move || {
                let caret = caret();
                if std::mem::replace(&mut field.borrow_mut().caret, caret) != caret {
                    revision.update(|r| *r = r.wrapping_add(1));
                }
            });
        }
        link.redraw();
        // Highlight colors may come from the theme, so a new one asks again.
        // Created before the leaf, so that it has run when that redraws.
        if link.field.borrow().highlighter.is_some() {
            let themed = link.field.clone();
            effect(move || {
                theme.with(|_| ());
                if let Some(highlighter) = &themed.borrow().highlighter {
                    highlighter.clear();
                }
            });
        }

        let view = FieldView {
            resize_min_height,
            colors: theme.with_untracked(|t| t.colors),
            field: link.field.clone(),
            theme,
            completer: link.completer.clone(),
            speller: link.speller.clone(),
        };
        let revision = link.revision;
        let sel_field = link.field.clone();
        let root = root.aria_selection_rx(move || {
            let _ = revision.get();
            let field = sel_field.borrow();
            if field.options.password {
                None
            } else {
                let doc = field.editor.document();
                let anchor = editor_to_plain_offset(doc, field.editor.anchor().index);
                let focus = editor_to_plain_offset(doc, field.editor.focus().index);
                Some((anchor, focus))
            }
        });
        let root = if let Some(speller) = &link.speller {
            let sp_field = link.field.clone();
            let speller = speller.clone();
            root.aria_invalid_ranges_rx(move || {
                let _ = revision.get();
                let field = sp_field.borrow();
                if field.options.password {
                    return Vec::new();
                }
                let doc = field.editor.document();
                speller
                    .marks(None, None)
                    .into_iter()
                    .map(|r| {
                        (
                            editor_to_plain_offset(doc, r.start),
                            editor_to_plain_offset(doc, r.end),
                        )
                    })
                    .collect()
            })
        } else {
            root
        };
        let root = if let Some(completer) = &link.completer {
            let c_open = completer.open;
            let c_popup = completer.popup_ref;
            let c_active = completer.active_node;
            root.aria_controls_rx(move || c_open.get().then(|| c_popup.get()).flatten())
                .aria_active_descendant_rx(move || c_open.get().then(|| c_active.get()).flatten())
        } else {
            root
        };
        // For a right click on a misspelling, which does not focus by itself.
        let handle = link.focus;
        if let Some(app) = app_handle {
            app.attach(&link);
        }
        let (down, drag, up, held) = (link.clone(), link.clone(), link.clone(), link.clone());
        let cancelled = link.clone();
        let text = leaf(view, move || {
            theme.with(|_| ());
            revision.get()
        })
        .on_pointer_down(move |e| {
            if e.button() == Some(PointerButton::Secondary) {
                // Only on a misspelling; elsewhere an app's own menu may open.
                if down.correct_at(down.point(e), e.position()) {
                    // So that the menu gives the keyboard back to the field.
                    if let Some(handle) = handle {
                        e.focus(handle);
                    }
                    e.stop_propagation();
                }
                return;
            }
            if e.button() != Some(PointerButton::Primary) {
                return;
            }
            // Handled here; the box's own handler is for its padding.
            e.stop_propagation();
            // A finger may be about to scroll: the caret moves on the tap.
            if e.pointer_type() != PointerType::Mouse {
                return;
            }
            e.capture_pointer();
            let (point, clicks) = (down.point(e), e.click_count());
            let extend = e.modifiers().shift;
            down.edit(|f| {
                f.selecting = true;
                f.touched();
                f.press(point, clicks, extend);
            });
        })
        .on_pointer_move(move |e| {
            if drag.field.borrow().selecting {
                let point = drag.point(e);
                drag.edit(|f| {
                    f.touched();
                    f.drag(point);
                });
            }
        })
        .on_pointer_up(move |e| {
            if e.button() != Some(PointerButton::Primary) {
                return;
            }
            let selecting = std::mem::replace(&mut up.field.borrow_mut().selecting, false);
            if e.pointer_type() != PointerType::Mouse && !selecting {
                let (point, clicks) = (up.point(e), e.click_count());
                up.edit(|f| {
                    f.touched();
                    f.press(point, clicks, false);
                });
            }
        })
        .on_long_press(move |e| {
            if let Some(handle) = handle {
                e.focus(handle);
            }
            e.stop_propagation();
            let point = held.point(e);
            if held.correct_at(point, e.position()) {
                return;
            }
            // The word under the finger; dragging on extends it.
            e.capture_pointer();
            held.edit(|f| {
                f.selecting = true;
                f.touched();
                f.press(point, 2, false);
            });
        })
        .on_pointer_cancel(move |_| cancelled.field.borrow_mut().selecting = false);
        let text = match &link.completer {
            Some(completer) => text.child(completer.anchor_element()),
            None => text,
        };
        let field_ref = link.field_ref;
        let popup = link.completer.as_ref().map(|completer| {
            let link = link.clone();
            let accept = Rc::new(move |position| link.accept(position));
            completer.popup(accept, suggestion_view, field_ref)
        });

        let (keys, composing, pasting, selecting) =
            (link.clone(), link.clone(), link.clone(), link.clone());
        let (focused, blurred) = (link.clone(), link.clone());
        let (padding, wheel, state) = (link.clone(), link.clone(), link);
        let root = match field_ref {
            Some(field_ref) => root.node_ref(field_ref),
            None => root,
        };
        let root = match handle {
            Some(handle) => root.focus_handle(handle),
            None => root,
        };
        let root = root
            .on_key_down(move |e| {
                // The app's handlers run first; one of them may have taken it.
                if e.default_prevented() {
                    return;
                }
                let Some(event) = e.key().cloned() else {
                    return;
                };
                let menu = event.key == Key::ContextMenu
                    || (event.key == Key::Function(10) && event.modifiers.shift);
                if menu && keys.correct_at_caret() {
                    e.prevent_default();
                    e.stop_propagation();
                    return;
                }
                // The popup takes its keys first, unless they are composing.
                let composing = keys.field.borrow().editor.preedit().is_some();
                if let Some(completer) = keys.completer.as_ref().filter(|_| !composing) {
                    let taken = completer.key(&event);
                    if let Taken::Accept(position) = taken {
                        keys.accept(position);
                    }
                    if !matches!(taken, Taken::No) {
                        e.prevent_default();
                        e.stop_propagation();
                        return;
                    }
                }
                let response = keys.edit(|f| {
                    f.selecting = false;
                    let response = input::key(f, &event);
                    if response.used {
                        f.touched();
                    }
                    response
                });
                if !response.used {
                    // As in a browser, Up and Down never scroll the page from
                    // inside a field. They still bubble to lists around it.
                    if matches!(event.key, Key::ArrowUp | Key::ArrowDown) {
                        e.prevent_default();
                    }
                    return;
                }
                e.prevent_default();
                e.stop_propagation();
                if let Some(text) = response.copy {
                    e.copy_to_clipboard(text);
                }
                if response.paste {
                    e.request_paste();
                }
                if response.submit {
                    keys.submit();
                }
            })
            .on_ime(move |e| {
                if let Some(event) = e.ime().cloned() {
                    composing.edit(|f| {
                        if input::ime(f, &event) {
                            f.touched();
                        }
                    });
                    e.stop_propagation();
                }
            })
            .on_paste(move |e| {
                if let Some(text) = e.pasted().map(str::to_owned) {
                    pasting.edit(|f| {
                        f.paste(&text);
                        f.touched();
                    });
                    e.stop_propagation();
                }
            })
            .on_select_text(move |e| {
                if let Some((anchor_ch, focus_ch)) = e.text_selection_request() {
                    selecting.edit(|f| {
                        if f.options.password {
                            return;
                        }
                        let doc = f.editor.document();
                        let a = plain_char_to_editor_offset(doc, anchor_ch);
                        let b = plain_char_to_editor_offset(doc, focus_ch);
                        f.editor.set_selection(a, b);
                        f.touched();
                    });
                    e.stop_propagation();
                }
            })
            .on_focus(move || {
                focused.edit(|f| {
                    f.focused = true;
                    f.touched();
                });
            })
            .on_blur(move || {
                // Corrections asked for before the user went elsewhere are not wanted.
                if let Some(speller) = &blurred.speller
                    && speller.corrections.with_untracked(Option::is_some)
                {
                    speller.corrections.set(None);
                }
                blurred.edit(|f| {
                    f.focused = false;
                    f.selecting = false;
                    f.commit_composition();
                });
            })
            .on_pointer_down(move |e| {
                if e.button() != Some(PointerButton::Primary)
                    || e.pointer_type() != PointerType::Mouse
                {
                    return;
                }
                // A press beside the text goes to the nearer end.
                let start = e.local_position().x < e.size().width / 2.0;
                let extend = e.modifiers().shift;
                padding.edit(|f| {
                    if e.is_rtl() {
                        let x = e.position().x - f.origin.x + f.scroll.x;
                        let y = e.position().y - f.origin.y + f.scroll.y;
                        f.press(Point::new(x, y), 1, extend);
                        f.touched();
                        return;
                    }
                    let at = if start { 0 } else { f.editor.text().len() };
                    let anchor = if extend { f.editor.anchor().index } else { at };
                    f.editor.set_selection(anchor, at);
                    f.touched();
                });
            })
            .on_wheel(move |e| {
                let delta = e.delta().y;
                let moved = {
                    let mut f = wheel.field.borrow_mut();
                    let content = f.layout.as_ref().map_or(0.0, |l| l.size().height);
                    let max = (content - f.view.height).max(0.0);
                    let next = (f.scroll.y - delta).clamp(0.0, max);
                    let moved = next != f.scroll.y;
                    f.scroll.y = next;
                    f.follow_caret = false;
                    moved
                };
                if moved {
                    wheel.redraw();
                    e.prevent_default();
                }
            });
        let root = match popup {
            Some(popup) => root.child(popup),
            None => root,
        };
        (root, text, state)
    }
}

/// A single line text field. Built by [`text_input`].
pub struct TextInput {
    parts: Parts,
    prefix: Option<Element>,
    suffix: Option<Element>,
}
common_methods!(TextInput);

/// A single line text field showing and editing `value`. Call it while building
/// a view.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::text_input;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let name = cx.signal(String::new());
/// let field = text_input(name)
///     .placeholder("Your name")
///     .on_submit(|name| println!("hello {name}"));
/// # });
/// ```
pub fn text_input(value: Signal<String>) -> TextInput {
    let theme = use_theme();
    let root = row()
        .align(mara_ui::Align::Center)
        .gap(7.0)
        .padding_x(9.0)
        .min_width(120.0)
        .height_rx(token(theme, |t| t.control.md));
    TextInput {
        parts: parts(Bound::Text(value), root, false),
        prefix: None,
        suffix: None,
    }
}

impl TextInput {
    /// Shows bullets instead of the text. The text cannot be copied out.
    pub fn password(mut self) -> Self {
        self.parts.options.password = true;
        self.parts.is_password.set(true);
        self
    }

    /// Something before the text, such as an icon.
    pub fn prefix(mut self, element: impl IntoElement) -> Self {
        self.prefix = Some(element.into_element());
        self
    }

    /// Something after the text, such as a unit or a button.
    pub fn suffix(mut self, element: impl IntoElement) -> Self {
        self.suffix = Some(element.into_element());
        self
    }
}

impl IntoElement for TextInput {
    fn into_element(self) -> Element {
        let TextInput {
            parts,
            prefix,
            suffix,
        } = self;
        let theme = parts.theme;
        let (root, text, link) = parts.build();
        let caret = link.field.borrow().caret;
        let beside = |element: Option<Element>| {
            element.map(|element| {
                row()
                    .shrink(0.0)
                    .color_rx(token(theme, |t| t.colors.text_muted))
                    .child(element)
            })
        };
        root.child(beside(prefix))
            // Clips the text while it scrolls sideways.
            .child(clip(text, caret).grow(1.0).min_width(0.0))
            .child(beside(suffix))
    }
}

/// The box that hides scrolled away text. It is wider than the text by the
/// room the caret needs, without moving anything.
fn clip(text: Element, caret: Caret) -> Element {
    column()
        .padding_x(caret.room())
        .margin_x(-caret.room())
        .overflow(Overflow::Hidden)
        .child(text)
}

/// The same in a field that can be dragged to a size of its own, which the text then fills.
fn filling_clip(text: Element, caret: Caret) -> Element {
    clip(text.grow(1.0).min_height(0.0), caret)
        .grow(1.0)
        .min_height(0.0)
}

/// Maps a UTF-8 byte offset in `doc`'s editor buffer (where each atomic object
/// is a single 3-byte `OBJECT` placeholder) to the matching offset in `doc.plain_text()`.
fn editor_to_plain_offset(doc: &Document, editor_offset: usize) -> usize {
    let mut ed = 0usize;
    let mut plain = 0usize;
    let obj_len = mara_text::OBJECT.len_utf8();
    for piece in doc.pieces() {
        match piece {
            mara_text::Piece::Text(t) => {
                if editor_offset <= ed + t.len() {
                    return plain + (editor_offset - ed);
                }
                ed += t.len();
                plain += t.len();
            }
            mara_text::Piece::Object(o) => {
                if editor_offset <= ed {
                    return plain;
                }
                if editor_offset < ed + obj_len {
                    return plain + o.text.len();
                }
                ed += obj_len;
                plain += o.text.len();
            }
        }
    }
    plain
}

/// Maps a byte offset in `doc.plain_text()` back to one in `doc`'s editor
/// buffer, at a character boundary and outside every object.
fn plain_to_editor_offset(doc: &Document, plain: usize) -> usize {
    let text = doc.plain_text();
    let mut at = plain.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    plain_char_to_editor_offset(doc, text[..at].chars().count())
}

/// Maps a Unicode scalar value index in `doc.plain_text()` back to a byte offset
/// in `doc`'s editor buffer (snapping inside an atomic object to its boundary).
fn plain_char_to_editor_offset(doc: &Document, plain_char: usize) -> usize {
    let mut ed = 0usize;
    let mut chars = 0usize;
    let obj_len = mara_text::OBJECT.len_utf8();
    for piece in doc.pieces() {
        match piece {
            mara_text::Piece::Text(t) => {
                for (local_byte, _) in t.char_indices() {
                    if chars == plain_char {
                        return ed + local_byte;
                    }
                    chars += 1;
                }
                ed += t.len();
            }
            mara_text::Piece::Object(o) => {
                let count = o.text.chars().count();
                if plain_char <= chars {
                    return ed;
                }
                if plain_char < chars + count {
                    return ed + obj_len;
                }
                chars += count;
                ed += obj_len;
            }
        }
    }
    ed
}
