//! Rows of lists and sidebars, empty states and keyboard shortcut hints.

use crate::style::{STATE_PROPS, focus_ring, glyph, motion, shared, token};
use crate::theme::use_theme;
use mara_reactive::Reactive;
use mara_types::{Color, CursorIcon, SharedStr};
use mara_ui::{
    Align, Element, Interactive, IntoElement, Role, StyleParts, Styled, column, row, text, weight,
};
use std::rc::Rc;

/// A row of a list or sidebar. Built by [`list_item`] and [`sidebar_item`].
pub struct ListItem {
    root: Element,
    title: SharedStr,
    icon: Option<&'static str>,
    leading: Option<Element>,
    detail: Option<SharedStr>,
    trailing: Option<Element>,
    selected: Option<Rc<dyn Fn() -> bool>>,
    compact: bool,
}

impl std::fmt::Debug for ListItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListItem")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// A clickable row with a title, and optionally an icon or picture, a second
/// line and something at the end. Attach the action with `on_click`.
///
/// ```
/// use mara_ui::Interactive;
/// use mara_widgets::{avatar, list_item};
/// let row = list_item("Ada Lovelace")
///     .leading(avatar("Ada Lovelace"))
///     .detail("Sent the notes")
///     .on_click(|| println!("open"));
/// ```
pub fn list_item(title: impl Into<SharedStr>) -> ListItem {
    let title = title.into();
    ListItem {
        root: row()
            .gap(10.0)
            .align(Align::Center)
            .shrink(0.0)
            .padding((7.0, 10.0))
            .role(Role::ListItem)
            .focusable(true)
            .cursor(CursorIcon::Pointer)
            .aria_label(title.clone()),
        title,
        icon: None,
        leading: None,
        detail: None,
        trailing: None,
        selected: None,
        compact: false,
    }
}

/// A compact row for a sidebar: an icon and a label.
///
/// ```
/// use mara_widgets::{icons, sidebar_item};
/// let inbox = sidebar_item(icons::INBOX, "Inbox").selected(|| true);
/// ```
pub fn sidebar_item(icon: &'static str, title: impl Into<SharedStr>) -> ListItem {
    let mut item = list_item(title).icon(icon);
    item.compact = true;
    item
}

impl ListItem {
    /// An icon before the title, from [`icons`](crate::icons).
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Something before the title, such as an avatar.
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_element());
        self
    }

    /// A second, quieter line.
    pub fn detail(mut self, detail: impl Into<SharedStr>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Something at the end of the row, such as a badge or a time.
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_element());
        self
    }

    /// Highlights the row while true.
    pub fn selected(mut self, selected: impl Reactive<bool>) -> Self {
        self.selected = Some(shared(selected));
        self
    }
}

impl Styled for ListItem {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl Interactive for ListItem {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

impl IntoElement for ListItem {
    fn into_element(self) -> Element {
        let ListItem {
            root,
            title,
            icon,
            leading,
            detail,
            trailing,
            selected,
            compact,
        } = self;
        let theme = use_theme();
        let selected = selected.unwrap_or_else(|| Rc::new(|| false));
        let (bg, value, ink, hover) = (
            selected.clone(),
            selected.clone(),
            selected.clone(),
            selected.clone(),
        );
        let mut root = root
            .radius_rx(token(theme, |t| t.radius.md))
            .transition(motion(theme, STATE_PROPS))
            .aria_value_rx(move || SharedStr::from(if value() { "selected" } else { "" }))
            .bg_rx(move || {
                let on = bg();
                theme.with(|t| {
                    if on {
                        t.colors.accent_subtle
                    } else {
                        Color::TRANSPARENT
                    }
                })
            })
            .hover(move |s| {
                s.bg_rx(move || {
                    let on = hover();
                    theme.with(|t| {
                        if on {
                            t.colors.accent_subtle
                        } else {
                            t.colors.hover
                        }
                    })
                })
            });
        if compact {
            root = root.padding((5.0, 8.0)).gap(9.0);
        }
        root = focus_ring(root, theme);
        let symbol = icon.map(|data| {
            let on = ink.clone();
            glyph(data, 16.0).color_rx(move || {
                let on = on();
                theme.with(|t| {
                    if on {
                        t.colors.accent_text
                    } else {
                        t.colors.text_muted
                    }
                })
            })
        });
        let heading = text(title)
            .max_lines(1)
            .ellipsis(true)
            .font_weight(if detail.is_some() {
                weight::MEDIUM
            } else {
                weight::NORMAL
            });
        let words = column().grow(1.0).min_width(0.0).gap(1.0).child(heading);
        let words = words.child(detail.map(|detail| {
            text(detail)
                .max_lines(1)
                .ellipsis(true)
                .font_size_rx(token(theme, |t| t.text.small))
                .color_rx(token(theme, |t| t.colors.text_muted))
        }));
        root.child(symbol)
            .child(leading)
            .child(words)
            .child(trailing.map(|t| {
                row()
                    .shrink(0.0)
                    .align(Align::Center)
                    .font_size_rx(token(theme, |t| t.text.small))
                    .color_rx(token(theme, |t| t.colors.text_muted))
                    .child(t)
            }))
    }
}

/// What to show where a list or view has nothing yet. Built by [`empty_state`].
pub struct EmptyState {
    root: Element,
    icon: &'static str,
    title: SharedStr,
    description: Option<SharedStr>,
    action: Option<Element>,
}

impl std::fmt::Debug for EmptyState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmptyState")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// A centered icon and message.
///
/// ```
/// use mara_widgets::{button, empty_state, icons};
/// let none = empty_state(icons::INBOX, "No messages")
///     .description("New messages show up here.")
///     .action(button("Refresh"));
/// ```
pub fn empty_state(icon: &'static str, title: impl Into<SharedStr>) -> EmptyState {
    EmptyState {
        root: column()
            .align(Align::Center)
            .justify(mara_ui::Justify::Center)
            .padding((28.0, 20.0))
            .gap(4.0),
        icon,
        title: title.into(),
        description: None,
        action: None,
    }
}

impl EmptyState {
    pub fn description(mut self, description: impl Into<SharedStr>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The way out, usually a button.
    pub fn action(mut self, element: impl IntoElement) -> Self {
        self.action = Some(element.into_element());
        self
    }
}

impl Styled for EmptyState {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl IntoElement for EmptyState {
    fn into_element(self) -> Element {
        let theme = use_theme();
        let badge = column()
            .size(40.0)
            .center()
            .rounded_full()
            .margin_bottom(8.0)
            .bg_rx(token(theme, |t| t.colors.hover))
            .color_rx(token(theme, |t| t.colors.text_muted))
            .child(glyph(self.icon, 18.0));
        self.root
            .child(badge)
            .child(
                text(self.title)
                    .font_weight(weight::SEMIBOLD)
                    .text_align(mara_ui::TextAlign::Center)
                    .wrap_balance(),
            )
            .child(self.description.map(|d| {
                text(d)
                    .max_width(280.0)
                    .text_align(mara_ui::TextAlign::Center)
                    .wrap_balance()
                    .font_size_rx(token(theme, |t| t.text.small))
                    .color_rx(token(theme, |t| t.colors.text_muted))
            }))
            .child(
                self.action
                    .map(|action| row().margin_top(10.0).child(action)),
            )
    }
}

/// The keys of a shortcut as small caps, such as `"Ctrl K"` or `"Ctrl+Shift+P"`.
///
/// ```
/// use mara_widgets::kbd;
/// let hint = kbd("Ctrl K");
/// ```
pub fn kbd(keys: impl Into<SharedStr>) -> Element {
    let theme = use_theme();
    let keys = keys.into();
    let caps = key_names(&keys);
    row()
        .gap(3.0)
        .shrink(0.0)
        .align(Align::Center)
        .aria_label(keys.clone())
        .children(caps.into_iter().map(|name| {
            row()
                .center()
                .height_rx(token(theme, |t| t.row(18.0)))
                .min_width_rx(token(theme, |t| t.row(18.0)))
                .padding_x(5.0)
                .border_width((1.0, 1.0, 2.0, 1.0))
                .radius_rx(token(theme, |t| t.radius.sm + 1.0))
                .bg_rx(token(theme, |t| t.colors.surface))
                .border_color_rx(token(theme, |t| t.colors.border_strong))
                .color_rx(token(theme, |t| t.colors.text_muted))
                .font_size_rx(token(theme, |t| t.text.caption))
                .font_weight(weight::MEDIUM)
                .child(text(name).text_wrap(false))
        }))
}

/// Splits `"Ctrl+K"` or `"Ctrl K"` into its keys; a lone `+` is a key.
fn key_names(keys: &str) -> Vec<String> {
    keys.split(' ')
        .flat_map(|part| {
            if part == "+" {
                return vec!["+".to_owned()];
            }
            let mut names: Vec<String> = part
                .split('+')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            if part.ends_with("++") {
                names.push("+".to_owned());
            }
            names
        })
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::key_names;

    #[test]
    fn shortcuts_split_into_keys() {
        assert_eq!(key_names("Ctrl+Shift+P"), ["Ctrl", "Shift", "P"]);
        assert_eq!(key_names("Ctrl K"), ["Ctrl", "K"]);
        assert_eq!(key_names("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(key_names("+"), ["+"]);
        assert!(key_names("").is_empty());
    }
}
