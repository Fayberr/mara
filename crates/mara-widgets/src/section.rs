//! A section under a title that opens and closes it.

use crate::icons;
use crate::part::{Part, part};
use crate::style::{glyph, symbol, token};
use crate::theme::{Theme, use_theme};
use mara_reactive::{Scope, Signal, memo, signal, untrack};
use mara_scene::Scene;
use mara_types::{Color, CursorIcon, Rect, SharedStr, Size};
use mara_ui::{
    AccessDetail, Align, Ease, Element, Interactive, IntoElement, Leaf, LeafCx, Length, Overflow,
    Role, StyleParts, Styled, animated, auto, column, leaf, row, show, text, weight,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// The state of a section's header, for its view. Reactive.
#[derive(Clone, Debug)]
pub struct SectionHeader {
    title: SharedStr,
    open: Signal<bool>,
    progress: mara_ui::Animated<f32>,
    hovered: Signal<bool>,
    focused: Signal<bool>,
}

impl SectionHeader {
    pub fn title(&self) -> SharedStr {
        self.title.clone()
    }

    pub fn open(&self) -> bool {
        self.open.get()
    }

    /// How far the section is open, from 0 to 1, as it moves.
    pub fn progress(&self) -> f32 {
        self.progress.get().clamp(0.0, 1.0)
    }

    pub fn hovered(&self) -> bool {
        self.hovered.get()
    }

    /// Whether it has the focus.
    pub fn focused(&self) -> bool {
        self.focused.get()
    }
}

type Toggled = Rc<RefCell<Option<Box<dyn FnMut(bool)>>>>;

/// A section that opens and closes. Built by [`section`].
pub struct Section {
    root: Element,
    title: SharedStr,
    content: Rc<dyn Fn(Scope) -> Element>,
    open: Option<Signal<bool>>,
    group: Option<(Signal<Option<usize>>, usize)>,
    on_toggle: Toggled,
    header_view: Option<Part<SectionHeader>>,
}

impl std::fmt::Debug for Section {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Section")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// `content` under a header called `title` that opens and closes it. Closed at
/// first; the content is built when it opens and taken down once it has
/// closed. The height moves unless the system asks for less motion.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::text;
/// use mara_widgets::section;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// // Sections that share a signal close one another.
/// let shown = cx.signal(Some(0));
/// let first = section("Name", |_| text("Ada")).grouped(shown, 0);
/// let second = section("Address", |_| text("London")).grouped(shown, 1);
/// # });
/// ```
pub fn section<E: IntoElement + 'static>(
    title: impl Into<SharedStr>,
    content: impl Fn(Scope) -> E + 'static,
) -> Section {
    Section {
        root: column().shrink(0.0).min_width(0.0),
        title: title.into(),
        content: Rc::new(move |cx| content(cx).into_element()),
        open: None,
        group: None,
        on_toggle: Toggled::default(),
        header_view: None,
    }
}

impl Section {
    /// Keeps whether the section is open in `open`, to read or set.
    pub fn open(mut self, open: Signal<bool>) -> Self {
        self.open = Some(open);
        self
    }

    /// Makes this one of a group of which at most one is open: the section is
    /// open while `shown` holds its `number`. Replaces [`open`](Self::open).
    pub fn grouped(mut self, shown: Signal<Option<usize>>, number: usize) -> Self {
        self.group = Some((shown, number));
        self
    }

    /// Runs when the user opens or closes the section.
    pub fn on_toggle<R>(self, mut run: impl FnMut(bool) -> R + 'static) -> Self {
        *self.on_toggle.borrow_mut() = Some(Box::new(move |open| {
            run(open);
        }));
        self
    }

    /// Replaces the header's look. The section gives it its clicks and keys.
    pub fn header_view<E: IntoElement>(
        mut self,
        view: impl Fn(SectionHeader) -> E + 'static,
    ) -> Self {
        self.header_view = Some(part(view));
        self
    }
}

impl Styled for Section {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

fn header_look(theme: Signal<Theme>, state: SectionHeader) -> Element {
    let (lit, ringed, turned) = (state.clone(), state.clone(), state.clone());
    let turned_rtl = turned.clone();
    row()
        .height_rx(token(theme, |t| t.row(32.0)))
        .align(Align::Center)
        .gap(6.0)
        .padding_x(8.0)
        .radius_rx(token(theme, |t| t.radius.sm))
        .bg_rx(move || {
            let hovered = lit.hovered();
            theme.with(|t| {
                if hovered {
                    t.colors.hover
                } else {
                    Color::TRANSPARENT
                }
            })
        })
        .border_width(1.0)
        .border_color_rx(move || {
            let focused = ringed.focused();
            theme.with(|t| {
                mara_ui::BorderColors(
                    [if focused {
                        t.colors.focus_ring
                    } else {
                        Color::TRANSPARENT
                    }; 4],
                )
            })
        })
        .child(
            column()
                .size_rx(symbol(theme, 16.0))
                .shrink(0.0)
                .center()
                .color_rx(token(theme, |t| t.colors.text_secondary))
                .rotate_rx(move || -90.0 * (1.0 - turned.progress()))
                .in_rtl(|s| s.rotate_rx(move || 90.0 * (1.0 - turned_rtl.progress())))
                .child(glyph(icons::CHEVRON_DOWN, 12.0)),
        )
        .child(
            text(state.title())
                .min_width(0.0)
                .font_weight(weight::MEDIUM)
                .text_wrap(false)
                .max_lines(1)
                .ellipsis(true),
        )
}

/// Reports the height of its parent.
struct Height(Signal<f32>);

impl Leaf for Height {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::ZERO
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, _out: &mut Scene) {
        let height = rect.height / cx.scale;
        if self.0.try_with(|&seen| (seen - height).abs() > 0.1) == Some(true) {
            self.0.set(height);
        }
    }
}

impl IntoElement for Section {
    fn into_element(self) -> Element {
        let Section {
            root,
            title,
            content,
            open,
            group,
            on_toggle,
            header_view,
        } = self;
        let cx = Scope::current().expect("section requires an active scope");
        let theme = use_theme();
        // A grouped section is open while the group shows its number.
        let open = match group {
            Some((shown, number)) => {
                let own = cx.signal(untrack(|| shown.get()) == Some(number));
                cx.effect(move || {
                    let is = shown.get() == Some(number);
                    if untrack(|| own.get()) != is {
                        own.set(is);
                    }
                });
                own
            }
            None => open.unwrap_or_else(|| signal(false)),
        };
        let toggle = move || {
            let now = !untrack(|| open.get());
            match group {
                Some((shown, number)) => {
                    shown.set(now.then_some(number));
                }
                None => {
                    open.set(now);
                }
            }
            if let Some(run) = on_toggle.borrow_mut().as_mut() {
                run(now);
            }
        };
        let length = theme.with_untracked(|t| t.motion.normal);
        let progress = animated(
            move || if open.get() { 1.0_f32 } else { 0.0 },
            (length, Ease::OUT),
        );
        let state = SectionHeader {
            title: title.clone(),
            open,
            progress,
            hovered: cx.signal(false),
            focused: cx.signal(false),
        };
        let (hovered, focused) = (state.hovered, state.focused);
        let header = match &header_view {
            Some(view) => view(state.clone()),
            None => header_look(theme, state.clone()),
        };
        let header = header
            .role(Role::Button)
            .aria_label(title.clone())
            .aria_detail_rx(move || {
                let mut detail = AccessDetail::default();
                detail.expanded = Some(open.get());
                Arc::new(detail)
            })
            .focusable(true)
            .cursor(CursorIcon::Pointer)
            .on_pointer_enter(move |_| hovered.set(true))
            .on_pointer_leave(move |_| hovered.set(false))
            .on_focus(move || focused.set(true))
            .on_blur(move || focused.set(false))
            .on_click(toggle);

        let measured = cx.signal(0.0_f32);
        let moving = state.clone();
        let present = memo(move || open.get() || moving.progress() > 0.0);
        let body = show(present, move |cx| {
            let sized = state.clone();
            let inner = column().shrink(0.0).child((content)(cx)).child(
                leaf(Height(measured), || ())
                    .absolute()
                    .inset(0.0)
                    .pointer_events(false),
            );
            column()
                .shrink(0.0)
                .overflow(Overflow::Hidden)
                .role(Role::Group)
                .aria_label(sized.title())
                .height_rx(move || {
                    let done = sized.progress();
                    if done >= 1.0 {
                        auto()
                    } else {
                        // At least a pixel until the content has been seen.
                        let full = measured.get();
                        let height = if full > 0.0 { full * done } else { 1.0 };
                        Length::from(height)
                    }
                })
                .child(inner)
        });
        root.child(header.shrink(0.0)).child(body)
    }
}
