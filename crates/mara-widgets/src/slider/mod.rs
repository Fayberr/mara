//! A slider over a range of numbers.

mod input;
mod parts;
mod state;

pub use state::{SliderMark, SliderState};

use crate::part::part;
use crate::style::{focus_ring, symbol, token};
use crate::theme::{Theme, use_theme};
use crate::watch::Watch;
use mara_reactive::{Signal, signal};
use mara_types::{Color, SharedStr};
use mara_ui::{Element, Interactive, IntoElement, Shadow, StyleParts, Styled, column, pct};
type Changed = Box<dyn FnMut(f32, f32)>;

const KNOB: f32 = 16.0;
/// How thick the themed track is.
const THICK: f32 = 4.0;
/// How much room a slider takes across.
const ACROSS: f32 = 20.0;

#[derive(Clone, Copy, Debug)]
struct Range {
    min: f32,
    max: f32,
    step: f32,
}

impl Range {
    fn snap(self, value: f32) -> f32 {
        let (low, high) = (self.min.min(self.max), self.min.max(self.max));
        if !value.is_finite() {
            return low;
        }
        let stepped = if self.step > 0.0 {
            low + ((value - low) / self.step).round() * self.step
        } else {
            value
        };
        stepped.clamp(low, high)
    }

    fn fraction(self, value: f32) -> f32 {
        let span = self.max - self.min;
        if span.abs() > f32::EPSILON && value.is_finite() {
            ((value - self.min) / span).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn key_step(self) -> f32 {
        if self.step > 0.0 {
            self.step
        } else {
            (self.max - self.min).abs() / 100.0
        }
    }
}

/// A slider. Built by [`slider`].
pub struct Slider<const TWO_HANDLES: bool = false> {
    root: Element,
    value: Signal<f32>,
    range: Range,
    to: Option<Signal<f32>>,
    min_distance: f32,
    changed: Option<Changed>,
    looks: parts::Looks,
    marks: Vec<(f32, Option<SharedStr>)>,
    thumb: Option<f32>,
    vertical: bool,
}

impl<const TWO: bool> std::fmt::Debug for Slider<TWO> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slider").finish_non_exhaustive()
    }
}

/// A slider from 0 to 1 bound to `value`. Drag it, or focus it and use the
/// arrow keys, Page Up and Down, Home and End.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::slider;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let volume = cx.signal(40.0);
/// let control = slider(volume).range(0.0, 100.0).step(5.0);
/// # });
/// ```
pub fn slider(value: Signal<f32>) -> Slider {
    make_slider(value, None)
}

/// A slider with independently focusable lower and upper handles.
/// Initialize the signals in ascending order, within the configured range.
pub fn range_slider(from: Signal<f32>, to: Signal<f32>) -> RangeSlider {
    make_slider(from, Some(to))
}

/// The two-handle slider built by [`range_slider`].
pub type RangeSlider = Slider<true>;

fn make_slider<const TWO: bool>(value: Signal<f32>, to: Option<Signal<f32>>) -> Slider<TWO> {
    Slider {
        root: column()
            .height_rx(symbol(use_theme(), ACROSS))
            .min_width(120.0),
        value,
        range: Range {
            min: 0.0,
            max: 1.0,
            step: 0.0,
        },
        to,
        min_distance: 0.0,
        changed: None,
        looks: parts::Looks::default(),
        marks: Vec::new(),
        thumb: None,
        vertical: false,
    }
}

impl Slider {
    /// Runs after the user changed the value.
    pub fn on_change<R>(mut self, mut run: impl FnMut(f32) -> R + 'static) -> Self {
        self.changed = Some(Box::new(move |value, _| {
            run(value);
        }));
        self
    }
}

impl RangeSlider {
    /// Runs after either handle changes, with the current lower and upper values.
    pub fn on_change<R>(mut self, mut run: impl FnMut(f32, f32) -> R + 'static) -> Self {
        self.changed = Some(Box::new(move |from, to| {
            run(from, to);
        }));
        self
    }

    /// The minimum gap between handles, capped at the span of the slider.
    pub fn min_distance(mut self, distance: f32) -> Self {
        self.min_distance = distance.max(0.0);
        self
    }
}

impl<const TWO: bool> Slider<TWO> {
    /// Sets the limits. A two-handle slider orders the limits from low to high.
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.range.min = min;
        self.range.max = max;
        self
    }

    /// Values snap to the lower limit plus a multiple of this. 0 is continuous.
    pub fn step(mut self, step: f32) -> Self {
        self.range.step = if step.is_finite() { step.max(0.0) } else { 0.0 };
        self
    }

    /// Stands the slider upright, with the smallest value at the bottom. It is
    /// then 20 wide and at least 120 high, so set sizes after this call.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self.root = self
            .root
            .width_rx(symbol(use_theme(), ACROSS))
            .height(mara_ui::auto())
            .min_width(0.0)
            .min_height(120.0);
        self
    }

    /// Values marked along the track. Marks outside the range are left out.
    pub fn marks(mut self, values: impl IntoIterator<Item = f32>) -> Self {
        self.marks = values.into_iter().map(|value| (value, None)).collect();
        self
    }

    /// Replaces the marks with values and text labels, below the track or to
    /// its left when vertical. Leave room around the slider for the labels.
    pub fn labeled_marks<L: Into<SharedStr>>(
        mut self,
        marks: impl IntoIterator<Item = (f32, L)>,
    ) -> Self {
        self.marks = marks
            .into_iter()
            .map(|(value, text)| (value, Some(text.into())))
            .collect();
        self
    }

    /// Shows the value beside the thumb while it is dragged, hovered or has
    /// the keyboard.
    pub fn bubble(mut self) -> Self {
        self.looks.themed_bubble = true;
        self
    }

    /// The thumb's size along the track, 16 by default. The thumb's middle
    /// travels between the margins this leaves. A size that is not a number
    /// of zero or more is ignored.
    pub fn thumb_size(mut self, size: f32) -> Self {
        if size >= 0.0 && size.is_finite() {
            self.thumb = Some(size);
        }
        self
    }

    /// Replaces the track, which spans the slider. Give it a thickness.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::{Color, Styled, column};
    /// use mara_widgets::slider;
    /// let cx = Scope::new_root();
    /// # mara_reactive::with_owner(cx, || {
    /// let volume = cx.signal(0.5);
    /// let control = slider(volume)
    ///     .track_view(|_| column().height(2.0).bg(Color::hex(0x888888)))
    ///     .fill_view(|_| column().height(2.0).bg(Color::hex(0xff8800)))
    ///     .thumb_view(|state| {
    ///         let size = move || if state.dragging() { 14.0 } else { 10.0 };
    ///         column()
    ///             .width_rx(size)
    ///             .height_rx(size)
    ///             .rounded_full()
    ///             .bg(Color::hex(0xff8800))
    ///     });
    /// # });
    /// ```
    pub fn track_view<E: IntoElement>(mut self, view: impl Fn(SliderState) -> E + 'static) -> Self {
        self.looks.track = Some(part(view));
        self
    }

    /// Replaces the filled part. It spans the selected range on a two-handle
    /// slider. The slider sets its length; give it a thickness.
    pub fn fill_view<E: IntoElement>(mut self, view: impl Fn(SliderState) -> E + 'static) -> Self {
        self.looks.fill = Some(part(view));
        self
    }

    /// Replaces the thumb, which is placed by its middle. The slider gives it
    /// its role, focus and value.
    pub fn thumb_view<E: IntoElement>(mut self, view: impl Fn(SliderState) -> E + 'static) -> Self {
        self.looks.thumb = Some(part(view));
        self
    }

    /// Replaces a mark, which is placed by its middle.
    pub fn mark_view<E: IntoElement>(mut self, view: impl Fn(SliderMark) -> E + 'static) -> Self {
        self.looks.mark = Some(part(view));
        self
    }

    /// Replaces the value bubble, which sits above the thumb (to its right on
    /// a vertical slider). It is always there; let its state say when it shows.
    pub fn bubble_view<E: IntoElement>(
        mut self,
        view: impl Fn(SliderState) -> E + 'static,
    ) -> Self {
        self.looks.bubble = Some(part(view));
        self
    }
}

/// The themed knob, without a place.
fn knob_look(thumb: Thumb) -> Element {
    let theme = thumb.theme;
    column()
        .size_rx(move || thumb.size())
        .rounded_full()
        .bg_rx(token(theme, |t| t.colors.knob))
        .border_width(1.0)
        .border_color_rx(token(theme, |t| t.colors.border_strong))
        .shadow(Shadow::new(0.0, 1.0, 3.0, Color::rgba8(0, 0, 0, 60)))
}

impl<const TWO: bool> Styled for Slider<TWO> {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl<const TWO: bool> Interactive for Slider<TWO> {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

impl<const TWO: bool> IntoElement for Slider<TWO> {
    fn into_element(self) -> Element {
        let Slider {
            root,
            value,
            mut range,
            to,
            min_distance,
            changed,
            looks,
            marks,
            thumb,
            vertical,
        } = self;
        if to.is_some() && range.min > range.max {
            std::mem::swap(&mut range.min, &mut range.max);
        }
        let theme = use_theme();
        let layered = TWO || vertical || !marks.is_empty() || looks.any() || thumb.is_some();
        let thumb = Thumb {
            theme,
            given: thumb,
        };
        let lower_dragging = layered.then(|| signal(false));
        let upper_dragging = to.map(|_| signal(false));
        let input = input::Input::new(
            range,
            value,
            to,
            min_distance,
            changed,
            [lower_dragging, upper_dragging],
        );
        let root = input.pointer(root, vertical, thumb);
        if !layered {
            let thick = symbol(theme, THICK);
            let place = move || pct(range.fraction(value.get()) * 100.0);
            let knob = input.knob(
                0,
                false,
                knob_look(thumb)
                    .absolute()
                    .top_rx(move || (thick() - thumb.size()) / 2.0)
                    .margin_start_rx(move || -thumb.size() / 2.0)
                    .start_rx(place),
            );
            return root.child(themed_track(thumb, knob, place));
        }

        let watch = Watch::new();
        let state = SliderState::new(value, to, range, lower_dragging, watch, vertical);
        let layers = parts::Layers {
            theme,
            state,
            looks: &looks,
            marks: &marks,
            thumb,
        };
        let knob = |index, state: SliderState| {
            let watch = state.watch();
            let element = match &looks.thumb {
                Some(view) => view(state),
                None => focus_ring(knob_look(thumb), theme),
            };
            let element = input.knob(index, vertical, watch.keyboard(element));
            if TWO { watch.pointer(element) } else { element }
        };
        let upper = to.map(|upper| {
            let state =
                SliderState::new(upper, None, range, upper_dragging, Watch::new(), vertical);
            (state, knob(1, state))
        });
        let content = layers.build(knob(0, state), upper);
        let root = if TWO { root } else { watch.pointer(root) };
        root.children(content)
    }
}

/// The size of the thumb: the one an app gave, or that of the theme.
#[derive(Clone, Copy)]
struct Thumb {
    theme: Signal<Theme>,
    given: Option<f32>,
}

impl Thumb {
    /// Reactive.
    fn size(self) -> f32 {
        self.given.unwrap_or_else(symbol(self.theme, KNOB))
    }

    /// Its size, or that of the track if it is smaller.
    fn side(self) -> f32 {
        self.size().max(symbol(self.theme, THICK)())
    }
}

/// The themed horizontal track with its knob.
fn themed_track(
    thumb: Thumb,
    knob: Element,
    place: impl Fn() -> mara_ui::Length + Copy + 'static,
) -> Element {
    let theme = thumb.theme;
    let thick = symbol(theme, THICK);
    let across = symbol(theme, ACROSS);
    let accent = move || {
        column()
            .absolute()
            .top(0.0)
            .height_rx(thick)
            .bg_rx(token(theme, |t| t.colors.accent))
    };
    // The knob's centre travels between the margins, so it never leaves
    // the slider, while the track runs the full width.
    let travel = column()
        .height_rx(thick)
        .margin_x_rx(move || thumb.size() / 2.0)
        .child(accent().start(0.0).width_rx(place))
        .child(focus_ring(knob, theme));
    column()
        .height_rx(thick)
        .margin_top_rx(move || (across() - thick()) / 2.0)
        .rounded_full()
        .bg_rx(token(theme, |t| t.colors.border_strong))
        .child(
            accent()
                .start(0.0)
                .width_rx(move || thumb.size() / 2.0 + 1.0)
                .radius_start_rx(move || thick() / 2.0),
        )
        .child(travel)
}
