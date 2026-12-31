//! Buttons with a label, an icon, or both.

use crate::display::spinner;
use crate::style::{glyph, interactive, shared, token};
use crate::theme::{Theme, use_theme};
use crate::watch::Watch;
use mara_reactive::{Reactive, Signal, effect, signal};
use mara_types::{Color, SharedStr};
use mara_ui::{
    Element, Interactive, IntoElement, Role, Shadow, StyleParts, Styled, row, show, text, weight,
};
use std::cell::Cell;
use std::rc::Rc;

/// How much a button stands out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// The one main action of a view.
    Primary,
    /// Ordinary actions.
    #[default]
    Secondary,
    /// Quiet actions in toolbars and lists: no fill until hovered.
    Ghost,
    /// Destructive actions.
    Danger,
}

/// The height of buttons and inputs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl ControlSize {
    pub(crate) fn height(self, theme: &Theme) -> f32 {
        match self {
            Self::Small => theme.control.sm,
            Self::Medium => theme.control.md,
            Self::Large => theme.control.lg,
        }
    }

    fn font(self, theme: &Theme) -> f32 {
        match self {
            Self::Small => theme.text.small,
            Self::Medium => theme.text.body - 0.5,
            Self::Large => theme.text.body + 0.5,
        }
    }

    fn padding(self) -> f32 {
        match self {
            Self::Small => 9.0,
            Self::Medium => 13.0,
            Self::Large => 17.0,
        }
    }
}

#[derive(Debug, Default)]
struct Look {
    variant: Cell<ButtonVariant>,
    size: Cell<ControlSize>,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Rest,
    Hover,
    Active,
}

fn fill(theme: &Theme, variant: ButtonVariant, phase: Phase) -> Color {
    let c = &theme.colors;
    let pick = |rest, hover, active| match phase {
        Phase::Rest => rest,
        Phase::Hover => hover,
        Phase::Active => active,
    };
    match variant {
        ButtonVariant::Primary => pick(c.accent, c.accent_hover, c.accent_active),
        ButtonVariant::Secondary => pick(c.control, c.control_hover, c.control_active),
        ButtonVariant::Ghost => pick(Color::TRANSPARENT, c.hover, c.active),
        ButtonVariant::Danger => pick(c.danger, c.danger_hover, c.danger_active),
    }
}

fn ink(theme: &Theme, variant: ButtonVariant) -> Color {
    let c = &theme.colors;
    match variant {
        ButtonVariant::Primary => c.on_accent,
        ButtonVariant::Secondary => c.text,
        ButtonVariant::Ghost => c.text_secondary,
        ButtonVariant::Danger => c.on_danger,
    }
}

type Flag = Rc<dyn Fn() -> bool>;

/// The state of a button of the app's own, for [`custom_button`]. Reactive.
#[derive(Clone, Debug)]
pub struct ButtonState {
    label: SharedStr,
    icon: Signal<Option<&'static str>>,
    loading: Signal<bool>,
    disabled: Signal<bool>,
    watch: Watch,
}

impl ButtonState {
    pub fn label(&self) -> SharedStr {
        self.label.clone()
    }

    /// The path data given to [`Button::icon`].
    pub fn icon(&self) -> Option<&'static str> {
        self.icon.get()
    }

    pub fn loading(&self) -> bool {
        self.loading.get()
    }

    /// Whether it, or anything around it, is disabled. A loading button is
    /// not, though it takes no clicks either.
    pub fn disabled(&self) -> bool {
        self.disabled.get() || (self.watch.disabled() && !self.loading.get())
    }

    pub fn hovered(&self) -> bool {
        self.watch.hovered()
    }

    /// Whether the pointer is holding it down.
    pub fn pressed(&self) -> bool {
        self.watch.pressed()
    }

    /// Whether it has the keyboard and should show it.
    pub fn focused(&self) -> bool {
        self.watch.focused()
    }
}

/// A button. Built by [`button`] and [`icon_button`].
pub struct Button {
    root: Element,
    look: Rc<Look>,
    theme: Signal<Theme>,
    label: Option<SharedStr>,
    icon: Option<&'static str>,
    loading: Option<Flag>,
    disabled: Option<Flag>,
    prefix: Option<Element>,
    suffix: Option<Element>,
    custom: Option<(ButtonState, Own)>,
}

/// [`own`], reached through a pointer so that an app without a
/// [`custom_button`] does not link it.
type Own = fn(
    Element,
    ButtonState,
    Option<&'static str>,
    Option<Flag>,
    Option<Flag>,
    [Option<Element>; 2],
) -> Element;

impl std::fmt::Debug for Button {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Button")
            .field("label", &self.label)
            .field("look", &self.look)
            .finish_non_exhaustive()
    }
}

fn base(label: Option<SharedStr>, icon: Option<&'static str>, variant: ButtonVariant) -> Button {
    let theme = use_theme();
    let look = Rc::new(Look {
        variant: Cell::new(variant),
        size: Cell::default(),
    });
    let paint = |phase: Phase| {
        let look = look.clone();
        token(theme, move |t| fill(t, look.variant.get(), phase))
    };
    let (rest, hover, active) = (
        paint(Phase::Rest),
        paint(Phase::Hover),
        paint(Phase::Active),
    );
    let (a, b, c, d, e) = (
        look.clone(),
        look.clone(),
        look.clone(),
        look.clone(),
        look.clone(),
    );
    let root = row()
        .center()
        .shrink(0.0)
        .gap(6.0)
        .font_weight(weight::MEDIUM)
        .role(Role::Button)
        .focusable(true)
        .radius_rx(token(theme, |t| t.radius.md))
        .height_rx(token(theme, move |t| a.size.get().height(t)))
        .font_size_rx(token(theme, move |t| b.size.get().font(t)))
        .bg_rx(rest)
        .color_rx(token(theme, move |t| ink(t, c.variant.get())))
        // Every variant has the same border width so that they line up.
        .border_width(1.0)
        .border_color_rx(token(theme, move |t| match d.variant.get() {
            ButtonVariant::Secondary => t.colors.border_strong,
            _ => Color::TRANSPARENT,
        }))
        .shadow_rx(token(theme, move |t| match e.variant.get() {
            ButtonVariant::Ghost => Shadow::new(0.0, 0.0, 0.0, Color::TRANSPARENT),
            _ => Shadow::new(0.0, 1.0, 1.5, t.colors.shadow),
        }))
        .hover(move |s| s.bg_rx(hover))
        // A slight give under the pointer.
        .active(move |s| s.bg_rx(active).scale(0.98));
    Button {
        root: interactive(root, theme),
        look,
        theme,
        label,
        icon,
        loading: None,
        disabled: None,
        prefix: None,
        suffix: None,
        custom: None,
    }
}

/// A button with a text label.
///
/// ```
/// use mara_widgets::button;
/// let save = button("Save").primary().on_click(|| println!("saved"));
/// # use mara_ui::Interactive;
/// ```
pub fn button(label: impl Into<SharedStr>) -> Button {
    base(Some(label.into()), None, ButtonVariant::Secondary)
}

/// A button that looks as `view` says and behaves like any other: clicks,
/// keys, [`loading`](Button::loading) and [`disabled`](Button::disabled).
/// The view's element gets the button's role, focus and name, and has to be a
/// container. It gets no look, so show the keyboard focus yourself. Variants
/// and sizes do not apply to it.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// use mara_widgets::custom_button;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let save = custom_button("Save", |state| {
///     let name = state.label();
///     row()
///         .padding(8.0)
///         .bg_rx(move || {
///             if state.pressed() {
///                 Color::hex(0x1b5e20)
///             } else {
///                 Color::hex(0x2b8a3e)
///             }
///         })
///         .color(Color::WHITE)
///         .child(text(name))
/// })
/// .on_click(|| println!("saved"));
/// # });
/// ```
pub fn custom_button<E: IntoElement>(
    label: impl Into<SharedStr>,
    view: impl FnOnce(ButtonState) -> E,
) -> Button {
    let label = label.into();
    let state = ButtonState {
        label: label.clone(),
        icon: signal(None),
        loading: signal(false),
        disabled: signal(false),
        watch: Watch::new(),
    };
    let root = view(state.clone()).into_element();
    Button {
        root,
        look: Rc::default(),
        theme: use_theme(),
        label: Some(label),
        icon: None,
        loading: None,
        disabled: None,
        prefix: None,
        suffix: None,
        custom: Some((state, own)),
    }
}

/// A square ghost button showing only an icon. `name` is what assistive
/// technology and tests call it.
pub fn icon_button(icon: &'static str, name: impl Into<SharedStr>) -> Button {
    let button = base(None, Some(icon), ButtonVariant::Ghost);
    let look = button.look.clone();
    let theme = button.theme;
    let mut button = button;
    button.root = button
        .root
        .aria_label(name)
        .width_rx(token(theme, move |t| look.size.get().height(t)));
    button
}

impl Button {
    pub fn variant(self, variant: ButtonVariant) -> Self {
        self.look.variant.set(variant);
        self
    }

    pub fn primary(self) -> Self {
        self.variant(ButtonVariant::Primary)
    }

    pub fn secondary(self) -> Self {
        self.variant(ButtonVariant::Secondary)
    }

    pub fn ghost(self) -> Self {
        self.variant(ButtonVariant::Ghost)
    }

    pub fn danger(self) -> Self {
        self.variant(ButtonVariant::Danger)
    }

    pub fn size_class(self, size: ControlSize) -> Self {
        self.look.size.set(size);
        self
    }

    pub fn small(self) -> Self {
        self.size_class(ControlSize::Small)
    }

    pub fn large(self) -> Self {
        self.size_class(ControlSize::Large)
    }

    /// An icon before the label, from [`icons`](crate::icons) or your own path
    /// data on a 16 by 16 grid.
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Something of your own before the icon and label, such as a picture or a
    /// count.
    pub fn prefix(mut self, content: impl IntoElement) -> Self {
        self.prefix = Some(content.into_element());
        self
    }

    /// Something of your own after the label.
    pub fn suffix(mut self, content: impl IntoElement) -> Self {
        self.suffix = Some(content.into_element());
        self
    }

    /// Shows a spinner in place of the icon and ignores clicks while true.
    pub fn loading(mut self, loading: impl Reactive<bool>) -> Self {
        self.loading = Some(shared(loading));
        self
    }

    /// A disabled button is dimmed and ignores input.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = Some(Rc::new(move || disabled));
        self
    }

    /// Reactive [`disabled`](Self::disabled).
    pub fn disabled_rx(mut self, disabled: impl Reactive<bool>) -> Self {
        self.disabled = Some(shared(disabled));
        self
    }
}

impl Styled for Button {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl Interactive for Button {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

impl IntoElement for Button {
    fn into_element(self) -> Element {
        let Button {
            mut root,
            look,
            theme: _,
            label,
            icon,
            loading,
            disabled,
            prefix,
            suffix,
            custom,
        } = self;
        if let Some((state, finish)) = custom {
            return finish(root, state, icon, loading, disabled, [prefix, suffix]);
        }
        if label.is_some() {
            root = root.padding_x(look.size.get().padding());
        }
        if loading.is_some() || disabled.is_some() {
            let (l, d) = (loading.clone(), disabled.clone());
            root = root.disabled_rx(move || {
                l.as_ref().is_some_and(|f| f()) || d.as_ref().is_some_and(|f| f())
            });
        }
        // Not even an empty child without one: apps pay for every node.
        if let Some(prefix) = prefix {
            root = root.child(prefix);
        }
        let symbol = move || icon.map(|data| glyph(data, 16.0));
        match loading {
            Some(busy) => {
                // Loading is not the same as unavailable, so it is not dimmed.
                let dimmed = busy.clone();
                let off = disabled.clone();
                root = root.disabled_style(move |s| {
                    s.opacity_rx(move || {
                        let only_busy = dimmed() && !off.as_ref().is_some_and(|f| f());
                        if only_busy { 0.8 } else { 0.45 }
                    })
                });
                let idle = busy.clone();
                root = root.child(show(move || busy(), |_| spinner().size(14.0)));
                if icon.is_some() {
                    root = root.child(show(move || !idle(), move |_| symbol()));
                }
            }
            None => {
                root = root.child(symbol());
            }
        }
        root = root.child(label.map(|label| text(label).text_wrap(false)));
        match suffix {
            Some(suffix) => root.child(suffix),
            None => root,
        }
    }
}

/// The behaviour of a button on the app's own element.
fn own(
    root: Element,
    state: ButtonState,
    icon: Option<&'static str>,
    loading: Option<Flag>,
    disabled: Option<Flag>,
    content: [Option<Element>; 2],
) -> Element {
    state.icon.set(icon);
    let watch = state.watch;
    let mut root = root
        .role(Role::Button)
        .focusable(true)
        .aria_label(state.label.clone());
    if loading.is_some() || disabled.is_some() {
        let (busy, off) = (loading.clone(), disabled.clone());
        root = root.disabled_rx(move || {
            busy.as_ref().is_some_and(|f| f()) || off.as_ref().is_some_and(|f| f())
        });
    }
    let (busy, off) = (state.loading, state.disabled);
    effect(move || {
        busy.set(loading.as_ref().is_some_and(|f| f()));
        off.set(disabled.as_ref().is_some_and(|f| f()));
    });
    let [prefix, suffix] = content;
    if let Some(prefix) = prefix {
        root = root.child(prefix);
    }
    if let Some(suffix) = suffix {
        root = root.child(suffix);
    }
    watch.keyboard(watch.pointer(root)).child(watch.probe())
}
