//! One open menu panel: what it shows and how keys and the pointer move in it.
//! A submenu is another panel in an overlay of its own, anchored to its item.

use super::pointing::{TypeAhead, heading_toward};
use super::{Entry, MenuIcon, MenuItem};
use crate::icons;
use crate::style::{glyph, token};
use crate::surface::{countdown, probe, surface};
use crate::theme::{Theme, use_theme};
use mara_reactive::{Scope, Signal, effect, signal, untrack};
use mara_types::{Color, Key, KeyEvent, Point, Rect, SharedStr};
use mara_ui::{
    Align, Element, Event, FocusExt, FocusHandle, Interactive, NodeRef, Overlay, OverlayExt,
    OverlayHandle, Placement, Role, Styled, column, dynamic, row, text,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// The panel's border and padding, by which a submenu is raised so that its
/// first item is level with the item that opened it.
const PANEL_EDGE: f32 = 5.0;
/// How long the pointer must rest on another item, after heading for a
/// submenu, before the highlight follows it.
const REST: Duration = Duration::from_millis(300);
const ROW_HEIGHT: f32 = 28.0;

/// What a submenu knows of the menu it came from.
#[derive(Clone)]
pub(super) struct Parent {
    /// Closes this submenu alone.
    close_self: Rc<dyn Fn()>,
    /// The pointer arrived here: stop switching away.
    entered: Rc<dyn Fn()>,
}

struct Submenu {
    index: usize,
    handle: OverlayHandle,
    rect: Rc<Cell<Option<Rect>>>,
}

struct Panel {
    entries: Rc<Vec<Entry>>,
    /// The highlighted entry.
    active: Signal<Option<usize>>,
    /// The entry the pointer would switch to once it rests.
    pending: Signal<Option<usize>>,
    open: RefCell<Option<Submenu>>,
    typed: RefCell<TypeAhead>,
    last_pointer: Cell<Option<Point>>,
    anchors: Vec<NodeRef>,
    focus: FocusHandle,
    scope: Scope,
    close_all: Rc<dyn Fn()>,
    bar: Bar,
}

/// What a menu bar wants to know from its menus and their submenus, which are
/// overlays that keys do not leave.
pub(super) struct BarKeys {
    /// Goes to the next (`true`) or previous menu; `None` where there is none.
    pub go: Option<Box<dyn Fn(bool)>>,
    /// Sees every key on its way in.
    pub watch: Box<dyn Fn(&Event)>,
    /// Gets the keys the menu has no use for.
    pub unused: Box<dyn Fn(&mut Event)>,
    pub released: Box<dyn Fn(&mut Event)>,
}

pub(super) type Bar = Option<Rc<BarKeys>>;

/// Indices of the entries that can be highlighted, with their labels.
fn labels(entries: &[Entry]) -> Vec<Option<&str>> {
    entries
        .iter()
        .map(|e| match e {
            Entry::Item(item) if !item.is_disabled() => Some(item.label.as_str()),
            _ => None,
        })
        .collect()
}

/// The next highlightable entry from `from`, `step` at a time, wrapping.
fn step(entries: &[Entry], from: Option<usize>, forward: bool) -> Option<usize> {
    let labels = labels(entries);
    let count = labels.len();
    let start = match (from, forward) {
        (Some(i), true) => i + 1,
        (Some(i), false) => i + count - 1,
        (None, true) => 0,
        (None, false) => count.checked_sub(1)?,
    };
    (0..count)
        .map(|n| {
            if forward {
                (start + n) % count
            } else {
                (start + count - n) % count
            }
        })
        .find(|&i| labels[i].is_some())
}

impl Panel {
    fn item(&self, index: usize) -> Option<&MenuItem> {
        match self.entries.get(index) {
            Some(Entry::Item(item)) if !item.is_disabled() => Some(item),
            _ => None,
        }
    }

    fn close_submenu(&self) {
        if let Some(sub) = self.open.borrow_mut().take() {
            sub.handle.close();
        }
    }

    fn submenu_open_at(&self) -> Option<usize> {
        self.open
            .borrow()
            .as_ref()
            .filter(|s| s.handle.is_open())
            .map(|s| s.index)
    }

    /// Opens the submenu of `index`. From the keyboard it takes the focus and
    /// starts on its first item.
    fn open_submenu(self: &Rc<Self>, index: usize, by_key: bool) {
        if !by_key && self.submenu_open_at() == Some(index) {
            return;
        }
        let Some(entries) = self.item(index).and_then(|i| i.submenu.clone()) else {
            return;
        };
        self.close_submenu();
        let Some(&anchor) = self.anchors.get(index) else {
            return;
        };
        let rect = Rc::new(Cell::new(None));
        let parent = {
            let (own, closer) = (Rc::downgrade(self), Rc::downgrade(self));
            Parent {
                entered: Rc::new(move || {
                    if let Some(panel) = own.upgrade() {
                        panel.pending.set(None);
                        panel.active.set(Some(index));
                    }
                }),
                close_self: Rc::new(move || {
                    if let Some(panel) = closer.upgrade() {
                        panel.close_submenu();
                    }
                }),
            }
        };
        let options = Overlay::popover()
            .anchor(anchor)
            .placement(Placement::RightStart)
            .gap(5.0)
            .take_focus(by_key);
        let close_all = self.close_all.clone();
        let bar = self.bar.clone();
        let report = rect.clone();
        let handle = self.scope.overlay(options, move |cx| {
            let entries = entries.clone();
            panel(
                cx,
                entries,
                close_all.clone(),
                Some(parent.clone()),
                by_key,
                Some(report.clone()),
                bar.clone(),
            )
        });
        *self.open.borrow_mut() = Some(Submenu {
            index,
            handle,
            rect,
        });
    }

    fn activate(self: &Rc<Self>, index: usize) {
        let Some(item) = self.item(index) else {
            return;
        };
        if item.submenu.is_some() {
            self.open_submenu(index, true);
            return;
        }
        let action = item.action.clone();
        (self.close_all)();
        // After closing, so that what the action opens gets the focus.
        if let Some(action) = action {
            action.borrow_mut()();
        }
    }

    /// Highlights `index` and shows its submenu, if it has one.
    fn switch_to(self: &Rc<Self>, index: usize) {
        self.pending.set(None);
        self.active.set(self.item(index).map(|_| index));
        if self.item(index).is_some_and(|i| i.submenu.is_some()) {
            self.open_submenu(index, false);
        } else {
            self.close_submenu();
        }
    }

    fn pointer_over(self: &Rc<Self>, index: usize, at: Point) {
        let last = self.last_pointer.replace(Some(at));
        if last == Some(at) {
            return;
        }
        let aiming = self.submenu_open_at().filter(|&open| open != index).and(
            self.open
                .borrow()
                .as_ref()
                .and_then(|s| s.rect.get())
                .zip(last),
        );
        if aiming.is_some_and(|(submenu, last)| heading_toward(last, at, submenu)) {
            self.pending.set(Some(index));
        } else {
            self.switch_to(index);
        }
    }

    fn pointer_left(&self) {
        self.pending.set(None);
        self.last_pointer.set(None);
        // Keep pointing at the item whose submenu is showing.
        self.active.set(self.submenu_open_at());
    }

    fn move_by(&self, forward: bool) {
        self.close_submenu();
        let from = self.active.get_untracked();
        self.active.set(step(&self.entries, from, forward));
    }

    fn jump(&self, to_end: bool) {
        self.close_submenu();
        self.active.set(step(&self.entries, None, !to_end));
    }

    /// Returns whether the key was for the menu.
    fn key(self: &Rc<Self>, event: &KeyEvent, e: &Event, parent: Option<&Parent>) -> bool {
        let m = event.modifiers;
        if (m.control && !m.alt) || m.super_key {
            return false;
        }
        let active = self.active.get_untracked();
        let typing = self.typed.borrow().typing(e.time());
        match event.key {
            Key::ArrowDown => self.move_by(true),
            Key::ArrowUp => self.move_by(false),
            Key::Home | Key::PageUp => self.jump(false),
            Key::End | Key::PageDown => self.jump(true),
            Key::ArrowRight => {
                let deeper = active.filter(|&i| self.item(i).is_some_and(|i| i.submenu.is_some()));
                match (deeper, self.bar.as_ref().and_then(|b| b.go.as_ref())) {
                    (Some(i), _) => self.open_submenu(i, true),
                    (None, Some(go)) => go(true),
                    (None, None) => {}
                }
            }
            Key::ArrowLeft => match (parent, self.bar.as_ref().and_then(|b| b.go.as_ref())) {
                (Some(parent), _) => (parent.close_self)(),
                (None, Some(go)) => go(false),
                (None, None) => {}
            },
            Key::Tab => (self.close_all)(),
            Key::Enter => {
                if let Some(i) = active {
                    self.activate(i);
                }
            }
            Key::Space if !typing => {
                if let Some(i) = active {
                    self.activate(i);
                }
            }
            _ => {
                let Some(text) = &event.text else {
                    return false;
                };
                let found =
                    self.typed
                        .borrow_mut()
                        .press(text, e.time(), active, &labels(&self.entries));
                if found.is_some() {
                    self.close_submenu();
                    self.active.set(found);
                }
            }
        }
        true
    }
}

fn mark(theme: Signal<Theme>, item: &MenuItem) -> Element {
    let slot = column().width(16.0).height(16.0).shrink(0.0).center();
    match (&item.checked, &item.icon) {
        (Some(checked), _) => {
            let checked = checked.clone();
            slot.child(
                glyph(icons::CHECK, 15.0).opacity_rx(move || if checked() { 1.0 } else { 0.0 }),
            )
        }
        (None, Some(icon)) => {
            let slot = slot.color_rx(token(theme, |t| t.colors.text_secondary));
            match icon {
                MenuIcon::Path(path) => slot.child(glyph(path, 15.0)),
                MenuIcon::View(view) => slot.child(view()),
            }
        }
        (None, None) => slot,
    }
}

fn item_row(
    panel: &Rc<Panel>,
    theme: Signal<Theme>,
    index: usize,
    item: &MenuItem,
    marked: bool,
) -> Element {
    let active = panel.active;
    let danger = item.danger;
    let checked = item.checked.clone();
    let (over, clicked) = (Rc::downgrade(panel), Rc::downgrade(panel));
    let mut line = row()
        .gap(9.0)
        .align(Align::Center)
        .height(ROW_HEIGHT)
        .shrink(0.0)
        .padding_x(8.0)
        .radius_rx(token(theme, |t| t.radius.sm + 1.0))
        .role(Role::MenuItem)
        .focusable(false)
        .aria_label(item.label.clone())
        .aria_value_rx(move || {
            SharedStr::from(match &checked {
                Some(c) if c() => "checked",
                Some(_) => "unchecked",
                None => "",
            })
        })
        .bg_rx(move || {
            let on = active.get() == Some(index);
            theme.with(|t| match (on, danger) {
                (false, _) => Color::TRANSPARENT,
                (true, false) => t.colors.active,
                (true, true) => t.colors.danger_subtle,
            })
        })
        .color_rx(token(theme, move |t| {
            if danger {
                t.colors.danger_text
            } else {
                t.colors.text
            }
        }))
        .node_ref(panel.anchors[index])
        .on_pointer_move(move |e| {
            if let Some(panel) = over.upgrade() {
                panel.pointer_over(index, e.position());
            }
        })
        .on_click(move || {
            if let Some(panel) = clicked.upgrade() {
                panel.activate(index);
            }
        })
        .disabled_style(|s| s.opacity(0.45));
    if let Some(disabled) = item.disabled.clone() {
        line = line.disabled_rx(move || disabled());
    }
    if marked {
        line = line.child(mark(theme, item));
    }
    line.child(text(item.label.clone()).grow(1.0).text_wrap(false))
        .child(item.keys.clone().map(|keys| {
            text(keys)
                .text_wrap(false)
                .margin_left(16.0)
                .font_size_rx(token(theme, |t| t.text.small))
                .color_rx(token(theme, |t| t.colors.text_muted))
        }))
        .child(item.submenu.is_some().then(|| {
            glyph(icons::CHEVRON_RIGHT, 14.0)
                .margin_right(-3.0)
                .color_rx(token(theme, |t| t.colors.text_muted))
        }))
}

/// The panel for `entries`. `first` highlights its first item, as when the
/// menu was opened from the keyboard. A submenu reports its rectangle into
/// `report`, for the safe pointer path.
pub(super) fn panel(
    cx: Scope,
    entries: Rc<Vec<Entry>>,
    close_all: Rc<dyn Fn()>,
    parent: Option<Parent>,
    first: bool,
    report: Option<Rc<Cell<Option<Rect>>>>,
    bar: Bar,
) -> Element {
    let theme = use_theme();
    let start = if first {
        step(&entries, None, true)
    } else {
        None
    };
    let panel = Rc::new(Panel {
        active: signal(start),
        pending: signal(None),
        open: RefCell::new(None),
        typed: RefCell::default(),
        last_pointer: Cell::new(None),
        anchors: entries.iter().map(|_| cx.node_ref()).collect(),
        focus: cx.focus_handle(),
        scope: cx,
        close_all,
        bar: bar.clone(),
        entries: entries.clone(),
    });

    // The countdown only says that the pointer rested; switching happens here,
    // outside painting.
    let rested = signal(None::<usize>);
    let switcher = panel.clone();
    effect(move || {
        if let Some(index) = rested.get() {
            untrack(|| {
                if switcher.pending.get_untracked() == Some(index) {
                    switcher.switch_to(index);
                }
                rested.set(None);
            });
        }
    });

    let submenu = parent.is_some();
    let marked = entries
        .iter()
        .any(|e| matches!(e, Entry::Item(i) if i.icon.is_some() || i.checked.is_some()));
    let (keys, leave) = (panel.clone(), panel.clone());
    let entered = parent.clone();
    let own = panel.focus;
    let named = panel.clone();
    let mut root = surface(column(), theme)
        .padding(PANEL_EDGE - 1.0)
        .min_width(188.0)
        .max_width(320.0)
        .role(Role::Menu)
        .focusable(true)
        .focus_handle(panel.focus)
        .aria_value_rx(move || {
            let label = named
                .active
                .get()
                .and_then(|i| named.item(i).map(|item| item.label.clone()));
            label.unwrap_or_default()
        })
        .on_key_down(move |e| {
            let Some(event) = e.key().cloned() else {
                return;
            };
            if keys.key(&event, e, parent.as_ref()) {
                e.prevent_default();
                e.stop_propagation();
            } else if let Some(bar) = &keys.bar {
                (bar.unused)(e);
            }
        })
        .on_pointer_leave(move |_| leave.pointer_left())
        .on_pointer_enter(move |e| {
            if let Some(parent) = &entered {
                (parent.entered)();
                // Keys follow the pointer into the submenu.
                e.focus(own);
            }
        });

    if let Some(bar) = bar {
        let up = bar.clone();
        root = root
            .on_key_down_capture(move |e| (bar.watch)(e))
            .on_key_up(move |e| (up.released)(e));
    }
    if submenu {
        root = root.translate(0.0, -PANEL_EDGE);
    }
    for (index, entry) in entries.iter().enumerate() {
        root = root.child(match entry {
            Entry::Item(item) => item_row(&panel, theme, index, item, marked),
            Entry::Separator => column()
                .shrink(0.0)
                .margin((4.0, 2.0))
                .border_top_rx(move || (1.0, theme.with(|t| t.colors.border))),
            Entry::Heading(title) => row()
                .padding((5.0, 8.0, 3.0, 8.0))
                .font_size_rx(token(theme, |t| t.text.caption))
                .font_weight(mara_ui::weight::SEMIBOLD)
                .color_rx(token(theme, |t| t.colors.text_muted))
                .child(title.clone()),
        });
    }
    if let Some(report) = report {
        root = root.child(probe(report));
    }
    let waiting = panel.pending;
    root.child(dynamic(move |_| match waiting.get() {
        Some(index) => countdown(
            REST,
            || false,
            move || {
                rested.set(Some(index));
            },
        ),
        None => column().absolute(),
    }))
}
