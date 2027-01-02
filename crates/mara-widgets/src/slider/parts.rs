//! A slider made of separate layers: track, filled part, marks, thumb and
//! value bubble. The slider places them; their views give them their look.

use super::{SliderMark, SliderState, THICK, Thumb};
use crate::part::Part;
use crate::style::{motion, symbol, token};
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_types::SharedStr;
use mara_ui::{Align, Element, Justify, Prop, Shadow, Styled, column, pct, row, text, text_rx};

/// The views an app replaced; `None` is the themed look.
#[derive(Default)]
pub(super) struct Looks {
    pub track: Option<Part<SliderState>>,
    pub fill: Option<Part<SliderState>>,
    pub thumb: Option<Part<SliderState>>,
    pub mark: Option<Part<SliderMark>>,
    pub bubble: Option<Part<SliderState>>,
    pub themed_bubble: bool,
}

impl Looks {
    pub fn any(&self) -> bool {
        self.themed_bubble
            || self.track.is_some()
            || self.fill.is_some()
            || self.thumb.is_some()
            || self.mark.is_some()
            || self.bubble.is_some()
    }
}

/// How wide the box of a bubble may get.
const BUBBLE: f32 = 200.0;

pub(super) struct Layers<'a> {
    pub theme: Signal<Theme>,
    pub state: SliderState,
    pub looks: &'a Looks,
    pub marks: &'a [(f32, Option<SharedStr>)],
    pub thumb: Thumb,
}

impl Layers<'_> {
    pub fn build(&self, knob: Element, upper: Option<(SliderState, Element)>) -> Vec<Element> {
        let mut layers = vec![
            self.state.watch().probe(),
            self.track(),
            self.fill(upper.is_some()),
        ];
        layers.extend(self.marks());
        let state = self.state;
        layers.push(self.at_thumb(state, knob));
        if let Some((state, knob)) = upper {
            layers.push(state.watch().probe());
            layers.push(self.at_thumb(state, knob));
            layers.extend(self.bubble(state));
        }
        if let Some(bubble) = self.bubble(state) {
            layers.push(bubble);
        }
        layers
    }

    /// A bar across the slider with `content` in the middle of its thickness.
    fn across(&self, content: Element) -> Element {
        let bar = if self.state.vertical() {
            row().justify(Justify::Center)
        } else {
            column().justify(Justify::Center)
        };
        bar.absolute().inset(0.0).child(content)
    }

    fn themed_bar(&self) -> Element {
        let bar = column().rounded_full();
        if self.state.vertical() {
            bar.width_rx(symbol(self.theme, THICK))
        } else {
            bar.height_rx(symbol(self.theme, THICK))
        }
    }

    fn track(&self) -> Element {
        let theme = self.theme;
        let track = match &self.looks.track {
            Some(view) => view(self.state),
            None => self
                .themed_bar()
                .bg_rx(token(theme, |t| t.colors.border_strong)),
        };
        self.across(track)
    }

    /// From the start to the thumb's middle: the two boxes share the travel
    /// after half a thumb each.
    fn fill(&self, two: bool) -> Element {
        let theme = self.theme;
        let state = self.state;
        let vertical = state.vertical();
        let fill = match &self.looks.fill {
            Some(view) => view(state),
            None => self.themed_bar().bg_rx(token(theme, |t| t.colors.accent)),
        };
        let thumb = self.thumb;
        let half = move || thumb.size() / 2.0;
        let filled = self
            .across_box(fill)
            .grow_rx(move || (state.fill_end() - state.fill_start()).max(0.0));
        let rest = column()
            .grow_rx(move || 1.0 - state.fill_end())
            .basis_rx(half);
        let mut sections = Vec::new();
        if two {
            sections.push(column().grow_rx(move || state.fill_start()).basis_rx(half));
            sections.push(filled.basis(0.0));
        } else {
            sections.push(filled.basis_rx(half));
        }
        sections.push(rest);
        let both = if vertical {
            column().children(sections.into_iter().rev().collect::<Vec<_>>())
        } else {
            row().children(sections)
        };
        both.absolute().inset(0.0).pointer_events(false)
    }

    /// Like [`across`](Self::across), for a box that shares a length.
    fn across_box(&self, content: Element) -> Element {
        let bar = if self.state.vertical() {
            row().justify(Justify::Center)
        } else {
            column().justify(Justify::Center)
        };
        bar.min_width(0.0).min_height(0.0).child(content)
    }

    /// The length the thumb's middle travels.
    fn travel(&self) -> Element {
        let thumb = self.thumb;
        let half = move || thumb.size() / 2.0;
        let travel = column().absolute().pointer_events(false);
        if self.state.vertical() {
            travel.left(0.0).right(0.0).top_rx(half).bottom_rx(half)
        } else {
            travel.left_rx(half).right_rx(half).top(0.0).bottom(0.0)
        }
    }

    /// A point on the travel at the share `at` gives, with `content` around it.
    fn point(&self, at: impl Fn() -> f32 + 'static, content: Element) -> Element {
        let point = column().absolute().size(0.0);
        let point = if self.state.vertical() {
            point
                .left(pct(50.0))
                .top_rx(move || pct((1.0 - at()) * 100.0))
        } else {
            point.top(pct(50.0)).start_rx(move || pct(at() * 100.0))
        };
        point.child(content)
    }

    /// A box centered on a point, so that what is in it is placed by its middle.
    fn centered(&self, content: Element) -> Element {
        let thumb = self.thumb;
        column()
            .absolute()
            .left_rx(move || -thumb.side() / 2.0)
            .top_rx(move || -thumb.side() / 2.0)
            .size_rx(move || thumb.side())
            .center()
            .child(content)
    }

    fn marks(&self) -> Option<Element> {
        if self.marks.is_empty() {
            return None;
        }
        let theme = self.theme;
        let state = self.state;
        let marks = self.marks.iter().filter_map(|(value, label)| {
            let value = *value;
            let inside = state.share_of(value);
            let mark = SliderMark::new(value, state);
            // A value outside the range would sit on an end it is not at.
            if !(value.is_finite() && state.in_range(value)) {
                return None;
            }
            let element = match &self.looks.mark {
                Some(view) => view(mark),
                None => column()
                    .size_rx(symbol(theme, THICK))
                    .rounded_full()
                    .bg_rx(move || {
                        let filled = mark.filled();
                        theme.with(|t| {
                            if filled {
                                t.colors.on_accent
                            } else {
                                t.colors.text_muted
                            }
                        })
                    }),
            };
            let point = self.point(move || inside, self.centered(element));
            Some(match label {
                Some(label) => point.child(self.mark_label(label.clone())),
                None => point,
            })
        });
        Some(self.travel().children(marks.collect::<Vec<_>>()))
    }

    fn mark_label(&self, label: SharedStr) -> Element {
        let thumb = self.thumb;
        let away = move || thumb.side() / 2.0 + 4.0;
        let theme = self.theme;
        let holder = if self.state.vertical() {
            row()
                .end_rx(away)
                .top(-BUBBLE / 2.0)
                .height(BUBBLE)
                .align(Align::Center)
                .justify(Justify::End)
        } else {
            column()
                .left(-BUBBLE / 2.0)
                .top_rx(away)
                .align(Align::Center)
        };
        holder.absolute().width(BUBBLE).child(
            text(label)
                .text_wrap(false)
                .font_size_rx(token(theme, |t| t.text.small))
                .color_rx(token(theme, |t| t.colors.text_muted)),
        )
    }

    fn at_thumb(&self, state: SliderState, knob: Element) -> Element {
        self.travel()
            .child(self.point(move || state.share(), self.centered(knob)))
    }

    fn bubble(&self, state: SliderState) -> Option<Element> {
        let theme = self.theme;
        let bubble = match &self.looks.bubble {
            Some(view) => view(state),
            None if self.looks.themed_bubble => themed_bubble(theme, state),
            None => return None,
        };
        let thumb = self.thumb;
        let away = move || thumb.size() / 2.0 + 6.0;
        let holder = if state.vertical() {
            row()
                .absolute()
                .start_rx(away)
                .top(-BUBBLE / 2.0)
                .height(BUBBLE)
                .width(BUBBLE)
                .align(Align::Center)
        } else {
            column()
                .absolute()
                .bottom_rx(away)
                .left(-BUBBLE / 2.0)
                .width(BUBBLE)
                .align(Align::Center)
        };
        let holder = holder.pointer_events(false).child(bubble);
        Some(
            self.travel()
                .child(self.point(move || state.share(), holder)),
        )
    }
}

/// The value with at most two decimals.
fn written(value: f32) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_owned()
}

fn themed_bubble(theme: Signal<Theme>, state: SliderState) -> Element {
    column()
        .padding((3.0, 8.0))
        .border_width(1.0)
        .radius_rx(token(theme, |t| t.radius.md))
        .bg_rx(token(theme, |t| t.colors.raised))
        .border_color_rx(token(theme, |t| t.colors.border))
        // Small, so that it does not darken the thumb below it.
        .shadow_rx(token(theme, |t| {
            Shadow::new(0.0, 1.0, 4.0, t.colors.shadow)
        }))
        .color_rx(token(theme, |t| t.colors.text))
        .font_size_rx(token(theme, |t| t.text.small))
        .transition(motion(theme, [Prop::Opacity]))
        .opacity_rx(move || {
            let shown = state.dragging() || state.hovered() || state.focused();
            if shown { 1.0 } else { 0.0 }
        })
        .child(text_rx(move || SharedStr::from(written(state.value()))).text_wrap(false))
}
