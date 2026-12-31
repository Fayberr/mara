//! What the parts of a slider read.

use super::Range;
use crate::watch::Watch;
use mara_reactive::Signal;

/// The state of a slider, for the views of its parts. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct SliderState {
    value: Signal<f32>,
    upper: Option<Signal<f32>>,
    range: Range,
    dragging: Option<Signal<bool>>,
    watch: Watch,
    vertical: bool,
}

impl SliderState {
    pub(super) fn new(
        value: Signal<f32>,
        upper: Option<Signal<f32>>,
        range: Range,
        dragging: Option<Signal<bool>>,
        watch: Watch,
        vertical: bool,
    ) -> SliderState {
        SliderState {
            value,
            upper,
            range,
            dragging,
            watch,
            vertical,
        }
    }

    pub fn value(&self) -> f32 {
        self.value.get()
    }

    /// Where the value lies in the range, from 0 to 1.
    pub fn share(&self) -> f32 {
        self.share_of(self.value.get())
    }

    pub(super) fn fill_start(&self) -> f32 {
        if self.upper.is_some() {
            self.share()
        } else {
            0.0
        }
    }

    pub(super) fn fill_end(&self) -> f32 {
        self.upper
            .map_or_else(|| self.share(), |v| self.share_of(v.get()))
    }

    pub(super) fn share_of(&self, value: f32) -> f32 {
        self.range.fraction(value)
    }

    pub(super) fn in_range(&self, value: f32) -> bool {
        let (a, b) = (self.range.min, self.range.max);
        (a.min(b)..=a.max(b)).contains(&value)
    }

    /// Whether the pointer is sliding.
    pub fn dragging(&self) -> bool {
        self.dragging.is_some_and(|d| d.get())
    }

    /// Whether the pointer is over the slider.
    pub fn hovered(&self) -> bool {
        self.watch.hovered()
    }

    /// Whether it has the keyboard and should show it.
    pub fn focused(&self) -> bool {
        self.watch.focused()
    }

    pub fn disabled(&self) -> bool {
        self.watch.disabled()
    }

    pub fn vertical(&self) -> bool {
        self.vertical
    }

    pub(super) fn watch(&self) -> Watch {
        self.watch
    }
}

/// One mark on a slider's track, for its view. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct SliderMark {
    value: f32,
    slider: SliderState,
}

impl SliderMark {
    pub(super) fn new(value: f32, slider: SliderState) -> SliderMark {
        SliderMark { value, slider }
    }

    /// The marked value.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Where the mark lies in the range, from 0 to 1.
    pub fn share(&self) -> f32 {
        self.slider.share_of(self.value)
    }

    /// Whether the filled part has reached it.
    pub fn filled(&self) -> bool {
        (self.slider.fill_start()..=self.slider.fill_end()).contains(&self.share())
    }
}
