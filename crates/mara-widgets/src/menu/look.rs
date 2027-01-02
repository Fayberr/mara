//! The replaceable parts of an open menu and their themed look.

use super::{Flag, MenuIcon};
use crate::icons;
use crate::part::Part;
use crate::style::{glyph, symbol, token};
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_types::{Color, SharedStr};
use mara_ui::{Align, Element, Interactive, Styled, column, row, text};

/// The height of a themed row.
const ROW_HEIGHT: f32 = 28.0;
/// The themed panel's border and padding, by which a submenu is raised so that
/// its first item is level with the item that opened it.
const PANEL_EDGE: f32 = 5.0;

/// One item of a menu, for its view.
#[derive(Clone)]
pub struct MenuRow {
    pub(super) label: SharedStr,
    pub(super) keys: Option<SharedStr>,
    pub(super) icon: Option<MenuIcon>,
    pub(super) checked: Option<Flag>,
    pub(super) disabled: Option<Flag>,
    pub(super) danger: bool,
    pub(super) submenu: bool,
    pub(super) index: usize,
    pub(super) active: Signal<Option<usize>>,
}

impl std::fmt::Debug for MenuRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuRow")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl MenuRow {
    pub fn label(&self) -> SharedStr {
        self.label.clone()
    }

    /// The keyboard shortcut to show.
    pub fn keys(&self) -> Option<SharedStr> {
        self.keys.clone()
    }

    /// The item's icon, built anew by each call; a path takes the text color.
    pub fn icon(&self) -> Option<Element> {
        match self.icon.as_ref()? {
            MenuIcon::Path(path) => Some(glyph(path, 15.0)),
            MenuIcon::View(view) => Some(view()),
        }
    }

    /// Whether it is checked, `None` for an item without a check mark. Reactive.
    pub fn checked(&self) -> Option<bool> {
        self.checked.as_ref().map(|c| c())
    }

    /// Whether the keyboard or pointer is on it. Reactive.
    pub fn highlighted(&self) -> bool {
        self.active.get() == Some(self.index)
    }

    /// Reactive.
    pub fn disabled(&self) -> bool {
        self.disabled.as_ref().is_some_and(|d| d())
    }

    /// Whether it is a destructive choice.
    pub fn danger(&self) -> bool {
        self.danger
    }

    /// Whether it opens another menu.
    pub fn submenu(&self) -> bool {
        self.submenu
    }
}

/// The views an app replaced; `None` is the themed look.
#[derive(Clone, Default)]
pub(super) struct Looks {
    pub row: Option<Part<MenuRow>>,
    pub popup: Option<Part<Element>>,
    pub separator: Option<Part<()>>,
    pub heading: Option<Part<SharedStr>>,
    pub inset: Option<f32>,
}

impl Looks {
    pub fn inset(&self) -> f32 {
        self.inset.unwrap_or(PANEL_EDGE)
    }
}

/// The builder methods of everything that opens menus; it has a field `looks`.
macro_rules! replaces_parts {
    ($type:ident) => {
        impl $type {
            /// Replaces the row of every item, submenus included. The menu
            /// gives the element its role, name, click and pointer handling.
            /// Rows set their own height.
            ///
            /// ```
            /// use mara_reactive::Scope;
            /// use mara_ui::{Color, Styled, row, text};
            /// use mara_widgets::{button, menu, menu_item};
            /// let cx = Scope::new_root();
            /// # mara_reactive::with_owner(cx, || {
            /// let file = menu(button("File"))
            ///     .item(menu_item("New"))
            ///     .row_view(|item| {
            ///         let name = item.label();
            ///         row()
            ///             .padding(6.0)
            ///             .bg_rx(move || {
            ///                 if item.highlighted() {
            ///                     Color::hex(0x2b8a3e)
            ///                 } else {
            ///                     Color::TRANSPARENT
            ///                 }
            ///             })
            ///             .child(text(name))
            ///     });
            /// # });
            /// ```
            pub fn row_view<E: mara_ui::IntoElement>(
                mut self,
                view: impl Fn(crate::MenuRow) -> E + 'static,
            ) -> Self {
                self.looks.row = Some(crate::part::part(view));
                self
            }

            /// Replaces the panel of the menu and its submenus. The view gets
            /// the element holding the rows and must place it inside what it
            /// returns; the menu gives that its focus, keys and role. It is
            /// outside the themed part of the window, so set its text color
            /// and font, and its width.
            pub fn popup_view<E: mara_ui::IntoElement>(
                mut self,
                view: impl Fn(mara_ui::Element) -> E + 'static,
            ) -> Self {
                self.looks.popup = Some(crate::part::part(view));
                self
            }

            /// Replaces the line between groups.
            pub fn separator_view<E: mara_ui::IntoElement>(
                mut self,
                view: impl Fn() -> E + 'static,
            ) -> Self {
                self.looks.separator = Some(crate::part::part(move |()| view()));
                self
            }

            /// Replaces the title over a group.
            pub fn heading_view<E: mara_ui::IntoElement>(
                mut self,
                view: impl Fn(mara_types::SharedStr) -> E + 'static,
            ) -> Self {
                self.looks.heading = Some(crate::part::part(view));
                self
            }

            /// How far the first row of your popup lies below its top, so that
            /// a submenu's first item is level with the item that opened it.
            /// 5 by default, as in the themed panel.
            pub fn popup_inset(mut self, inset: f32) -> Self {
                if inset.is_finite() {
                    self.looks.inset = Some(inset);
                }
                self
            }
        }
    };
}
pub(super) use replaces_parts;

fn mark(theme: Signal<Theme>, row: &MenuRow) -> Element {
    let slot = column().size_rx(symbol(theme, 16.0)).shrink(0.0).center();
    match (&row.checked, &row.icon) {
        (Some(checked), _) => {
            let checked = checked.clone();
            slot.child(
                glyph(icons::CHECK, 15.0).opacity_rx(move || if checked() { 1.0 } else { 0.0 }),
            )
        }
        (None, Some(_)) => slot
            .color_rx(token(theme, |t| t.colors.text_secondary))
            .children(row.icon()),
        (None, None) => slot,
    }
}

/// `marked` when any item of the menu has an icon or a check mark, so that
/// labels line up.
pub(super) fn item(theme: Signal<Theme>, state: MenuRow, marked: bool) -> Element {
    let danger = state.danger;
    let (active, index) = (state.active, state.index);
    let mut line = row()
        .gap(9.0)
        .align(Align::Center)
        .height_rx(token(theme, |t| t.row(ROW_HEIGHT)))
        .shrink(0.0)
        .padding_x(8.0)
        .radius_rx(token(theme, |t| t.radius.sm + 1.0))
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
        .disabled_style(|s| s.opacity(0.45));
    if marked {
        line = line.child(mark(theme, &state));
    }
    line.child(text(state.label.clone()).grow(1.0).text_wrap(false))
        .child(state.keys.clone().map(|keys| {
            text(keys)
                .text_wrap(false)
                .margin_start(16.0)
                .font_size_rx(token(theme, |t| t.text.small))
                .color_rx(token(theme, |t| t.colors.text_muted))
        }))
        .child(state.submenu.then(|| {
            glyph(icons::CHEVRON_RIGHT, 14.0)
                .margin_end(-3.0)
                .color_rx(token(theme, |t| t.colors.text_muted))
        }))
}

pub(super) fn separator(theme: Signal<Theme>) -> Element {
    column()
        .shrink(0.0)
        .margin((4.0, 2.0))
        .border_top_rx(move || (1.0, theme.with(|t| t.colors.border)))
}

pub(super) fn heading(theme: Signal<Theme>, title: SharedStr) -> Element {
    row()
        .padding((5.0, 8.0, 3.0, 8.0))
        .font_size_rx(token(theme, |t| t.text.caption))
        .font_weight(mara_ui::weight::SEMIBOLD)
        .color_rx(token(theme, |t| t.colors.text_muted))
        .child(title)
}
