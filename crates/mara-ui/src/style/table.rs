//! One table drives the property enum, every setter and every `_rx` twin, so
//! they cannot drift apart. To add a property, add one row.
//!
//! Row modes: `val` takes the type itself, `into` takes `impl Into<T>`, and
//! `pair` takes two arguments (its twin takes a tuple).

use super::ClipShape;
use super::backgrounds::Backgrounds;
use super::computed::Computed;
use super::edges::{BorderStyle, CornerShapes, GapLine, Outline, OvalCorners, SideRadius};
use super::frame::Frame;
use super::parts::StyleParts;
use super::types::{Background, BorderColors, Filters, Role, Shadows, TextStroke, TouchAction};
use crate::anim::{Route, Transition};
#[cfg(feature = "effects")]
use crate::effect::{Effect, EffectSlot};
use crate::scroll::{ScrollbarStyle, Snap, SnapAlign};
use crate::sizing::Sizing;
use crate::text::{Direction, LineHeight, TextAlign, WrapStyle};
use crate::units::{
    Align, Edges, GridAreas, GridSpan, Justify, Length, Overflow, Position, Tracks,
};
use mara_reactive::Reactive;
use mara_scene::host::AccessDetail;
use mara_scene::{BlendMode, Glass};
use mara_text::{
    EmojiPresentation, FeatureSettings, FontPalette, FontSizeAdjust, HangingPunctuation,
    Hyphenator, LineBreaks, TextBaseline, TextCase, TextColumns, TextDecoration, TextEmphasis,
    TextEnding, TextFit, TextIndent, TextTrim, VariationSettings,
};
use mara_types::{Affine, Color, Corners, CursorIcon, Point, SharedStr, Transform3d};
use std::rc::Rc;
use std::sync::Arc;
use taffy::style as ts;

type MaybeColor = Option<Color>;

macro_rules! setter_pair {
    (val, [$($doc:tt)*], $variant:ident, $name:ident, $rx:ident, $ty:tt) => {
        $($doc)*
        fn $name(mut self, value: $ty) -> Self {
            self.style_parts().push(Setting::$variant(value));
            self
        }

        #[doc = concat!("Reactive [`", stringify!($name), "`](Self::", stringify!($name), "): follows a signal, memo or closure.")]
        fn $rx(mut self, source: impl Reactive<$ty>) -> Self {
            self.style_parts().bind(source, Setting::$variant);
            self
        }
    };
    (into, [$($doc:tt)*], $variant:ident, $name:ident, $rx:ident, $ty:tt) => {
        $($doc)*
        fn $name(mut self, value: impl Into<$ty>) -> Self {
            self.style_parts().push(Setting::$variant(value.into()));
            self
        }

        #[doc = concat!("Reactive [`", stringify!($name), "`](Self::", stringify!($name), "): follows a signal, memo or closure.")]
        fn $rx<V: Into<$ty> + 'static>(mut self, source: impl Reactive<V>) -> Self {
            self.style_parts()
                .bind(source, |value: V| Setting::$variant(value.into()));
            self
        }
    };
    (pair, [$($doc:tt)*], $variant:ident, $name:ident, $rx:ident, ($a:ty, $b:ty)) => {
        $($doc)*
        fn $name(mut self, first: $a, second: $b) -> Self {
            self.style_parts().push(Setting::$variant((first, second)));
            self
        }

        #[doc = concat!("Reactive [`", stringify!($name), "`](Self::", stringify!($name), "): follows a source of both values as a tuple.")]
        fn $rx(mut self, source: impl Reactive<($a, $b)>) -> Self {
            self.style_parts().bind(source, Setting::$variant);
            self
        }
    };
}

macro_rules! style_table {
    ($(
        $(#[$doc:meta])*
        $variant:ident: $mode:ident $name:ident / $rx:ident $ty:tt => |$c:ident, $v:ident| $apply:expr;
    )*) => {
        /// One property with its value.
        #[derive(Clone, Debug, PartialEq)]
        pub(crate) enum Setting {
            $($variant($ty),)*
            #[cfg(feature = "effects")]
            Effect(EffectSlot, Option<Effect>),
            /// A reactive property that has not produced its first value.
            Unset,
        }

        impl Setting {
            pub(crate) fn apply(&self, style: &mut Computed) {
                match self {
                    $(Setting::$variant($v) => {
                        let $v = Clone::clone($v);
                        let $c = style;
                        $apply;
                    })*
                    #[cfg(feature = "effects")]
                    Setting::Effect(slot, effect) => {
                        style.paint.set_effect(*slot, effect.clone());
                    }
                    Setting::Unset => {}
                }
            }
        }

        /// Style setters shared by every element and widget.
        ///
        /// Every setter has an `_rx` twin that follows a signal, memo or closure.
        /// Later calls win over earlier ones, as in CSS.
        ///
        /// ```
        /// use mara_reactive::Scope;
        /// use mara_ui::prelude::*;
        ///
        /// let cx = Scope::new_root();
        /// let selected = cx.signal(false);
        /// let tile = row()
        ///     .size(64.0)
        ///     .radius(12.0)
        ///     .bg_rx(move || if selected.get() { Color::hex(0x3b82f6) } else { Color::WHITE });
        /// ```
        pub trait Styled: Sized {
            #[doc(hidden)]
            fn style_parts(&mut self) -> &mut StyleParts;

            $(setter_pair!($mode, [$(#[$doc])*], $variant, $name, $rx, $ty);)*

            /// A size somebody drags an element to: where there is none, what else was said
            /// about the width and the height counts. For the widgets of Mara.
            #[doc(hidden)]
            fn dragged_size_rx(
                mut self,
                width: impl Reactive<Option<f32>>,
                height: impl Reactive<Option<f32>>,
            ) -> Self {
                let parts = self.style_parts();
                parts.bind(width, |w: Option<f32>| {
                    w.map_or(Setting::Unset, |w| Setting::Width(w.into()))
                });
                parts.bind(height, |h: Option<f32>| {
                    h.map_or(Setting::Unset, |h| Setting::Height(h.into()))
                });
                self
            }

            /// Paints the background with an [`Effect`](crate::Effect), over the color or picture
            /// of [`bg`](Self::bg) and within the rounded corners.
            ///
            /// ```
            /// use mara_ui::prelude::*;
            /// use mara_ui::Effect;
            /// let stripes = Effect::new(
            ///     "fn paint(at: Place) -> vec4<f32> {
            ///         let on = step(0.5, fract(at.pos.x / params.width));
            ///         return mix(vec4<f32>(1.0), params.color, on);
            ///     }",
            /// )
            /// .param("width", 12.0)
            /// .param("color", Color::hex(0x2563eb));
            /// let bar = row().width(200.0).height(24.0).radius(12.0).bg_effect(stripes);
            /// ```
            #[cfg(feature = "effects")]
            fn bg_effect(mut self, effect: impl Into<Option<Effect>>) -> Self {
                set_effect(self.style_parts(), EffectSlot::Background, effect.into());
                self
            }

            /// Reactive [`bg_effect`](Self::bg_effect): follows a signal, memo or closure.
            #[cfg(feature = "effects")]
            fn bg_effect_rx<V: Into<Option<Effect>> + 'static>(
                mut self,
                source: impl Reactive<V>,
            ) -> Self {
                self.style_parts().bind(source, |value: V| {
                    Setting::Effect(EffectSlot::Background, current(value.into()))
                });
                self
            }

            /// Changes how the element and everything in it looks with an
            /// [`Effect`](crate::Effect). It reads their picture and may move it, as far as its
            /// [`reach`](crate::Effect::reach) also outside of the box. Clicks still go where
            /// the element is. Filters, opacity, masks and clips of the element come after it.
            #[cfg(feature = "effects")]
            fn effect(mut self, effect: impl Into<Option<Effect>>) -> Self {
                set_effect(self.style_parts(), EffectSlot::Over, effect.into());
                self
            }

            /// Reactive [`effect`](Self::effect): follows a signal, memo or closure.
            #[cfg(feature = "effects")]
            fn effect_rx<V: Into<Option<Effect>> + 'static>(
                mut self,
                source: impl Reactive<V>,
            ) -> Self {
                self.style_parts().bind(source, |value: V| {
                    Setting::Effect(EffectSlot::Over, current(value.into()))
                });
                self
            }

            /// Changes what is behind the element with an [`Effect`](crate::Effect), within its
            /// rounded corners and after the backdrop filters and the glass.
            #[cfg(feature = "effects")]
            fn backdrop_effect(mut self, effect: impl Into<Option<Effect>>) -> Self {
                set_effect(self.style_parts(), EffectSlot::Behind, effect.into());
                self
            }

            /// Reactive [`backdrop_effect`](Self::backdrop_effect): follows a signal, memo or closure.
            #[cfg(feature = "effects")]
            fn backdrop_effect_rx<V: Into<Option<Effect>> + 'static>(
                mut self,
                source: impl Reactive<V>,
            ) -> Self {
                self.style_parts().bind(source, |value: V| {
                    Setting::Effect(EffectSlot::Behind, current(value.into()))
                });
                self
            }

            /// Lets one drag select the text of this element and everything
            /// in it, in reading order, with double click for words, triple
            /// click for lines, Shift+click, Ctrl+A and Ctrl+C. Elements in one
            /// selectable chain select together, so put it on the container
            /// that holds a conversation, not on each message.
            ///
            /// ```
            /// use mara_ui::prelude::*;
            /// let reply = column()
            ///     .selectable()
            ///     .child(text("Ada"))
            ///     .child(row().copy_text(":tada:").size(16.0));
            /// ```
            fn selectable(self) -> Self {
                self.user_select(true)
            }

            /// Leaves this part out of a selectable element, such as the
            /// buttons under a message.
            fn unselectable(self) -> Self {
                self.user_select(false)
            }

            /// Stand at a fraction of the way along a path, added to the
            /// element's place like [`add_translate`](Self::add_translate).
            fn along(self, route: &Route, fraction: f32) -> Self {
                self.along_rx(route, move || fraction)
            }

            /// Move along a path: `fraction` goes from 0 to 1, for example with
            /// [`Keyframes`](crate::Keyframes) or [`animated`](crate::animated).
            /// A [`turning`](Route::turning) route turns the element as well.
            fn along_rx(self, route: &Route, fraction: impl Reactive<f32>) -> Self {
                let (way, fraction) = (route.clone(), Rc::new(fraction));
                let (turns, at) = (way.clone(), fraction.clone());
                let placed = self.add_translate_rx(move || way.at(at.get()));
                if !turns.turns() {
                    return placed;
                }
                placed.add_rotate_rx(move || turns.direction(fraction.get()))
            }

            /// Width and height 100 percent.
            fn full(self) -> Self {
                self.width(Length::Pct(100.0)).height(Length::Pct(100.0))
            }

            /// Center children on both axes.
            fn center(self) -> Self {
                self.align(Align::Center)
                    .justify(Justify::Center)
                    .justify_items(Align::Center)
            }

            /// Take this element out of the flow and place it with insets.
            fn absolute(self) -> Self {
                self.position(Position::Absolute)
            }

            /// Draws a line below the text.
            fn underline(self) -> Self {
                self.underline_with(TextDecoration::default())
            }

            /// Draws a line through the text.
            fn strikethrough(self) -> Self {
                self.strikethrough_with(TextDecoration::default())
            }

            /// Draws a line above the text.
            fn overline(self) -> Self {
                self.overline_with(TextDecoration::default())
            }

            /// Bold text.
            fn bold(self) -> Self {
                self.font_weight(super::types::weight::BOLD)
            }

            /// Round into a pill or circle.
            fn rounded_full(self) -> Self {
                self.radius(Corners::from(1.0e6))
            }

            /// Round into an ellipse that touches all four sides.
            fn ellipse(self) -> Self {
                self.radius_xy((Length::Pct(50.0), Length::Pct(50.0)))
            }

            /// Balance wrapped line lengths without adding lines.
            fn wrap_balance(self) -> Self {
                self.wrap_style(WrapStyle::Balance)
            }

            /// Avoid a single leftover word on the last wrapped line.
            fn wrap_pretty(self) -> Self {
                self.wrap_style(WrapStyle::Pretty)
            }
        }
    };
}

impl Setting {
    /// Whether it moves the picture without changing its content.
    pub(crate) fn moves(&self) -> bool {
        matches!(
            self,
            Self::Translate(_)
                | Self::TranslateInline(_)
                | Self::Scale(_)
                | Self::ScaleXy(_)
                | Self::Rotate(_)
                | Self::RotateX(_)
                | Self::RotateY(_)
                | Self::Perspective(_)
                | Self::Transform(_)
                | Self::TransformOrigin(_)
                | Self::AddTranslate(_)
                | Self::AddScale(_)
                | Self::AddRotate(_)
        )
    }
}

#[cfg(feature = "effects")]
fn set_effect(style: &mut StyleParts, slot: EffectSlot, effect: Option<Effect>) {
    #[cfg(feature = "dev")]
    if effect.as_ref().is_some_and(Effect::is_followed) {
        // Its file may be saved while it is shown.
        let source = move || effect.clone();
        style.bind(source, move |effect| Setting::Effect(slot, current(effect)));
        return;
    }
    style.push(Setting::Effect(slot, effect));
}

/// An effect from a file as the file is now.
#[cfg(feature = "effects")]
fn current(effect: Option<Effect>) -> Option<Effect> {
    #[cfg(feature = "dev")]
    let effect = effect.map(Effect::current);
    effect
}

/// A color set after a fill wins over it.
fn clear_fill(style: &mut Computed) {
    if style.look.fill.is_some() {
        style.look.fill = None;
    }
}

/// A radius takes oval corners away.
fn clear_oval(style: &mut Computed) {
    if style.paint.oval().is_some() {
        style.paint.set_decor(|decor| decor.oval = None);
    }
}

/// A border color set after the fill of a border wins over it.
fn clear_border_fill(style: &mut Computed) {
    if style.paint.border_fill().is_some() {
        style.paint.set_decor(|decor| decor.border_fill = None);
    }
}

fn border_side(style: &mut Computed, side: usize, (width, color): (f32, Color)) {
    clear_border_fill(style);
    let width = ts::LengthPercentage::length(width);
    let border = &mut style.layout.border;
    match side {
        0 => border.top = width,
        1 => border.right = width,
        2 => border.bottom = width,
        _ => border.left = width,
    }
    style.paint.border_colors[side] = Some(color);
}

/// The side where reading starts, or ends with `rtl` turned around.
fn start<T>(rtl: bool, sides: &mut taffy::geometry::Rect<T>) -> &mut T {
    if rtl {
        &mut sides.right
    } else {
        &mut sides.left
    }
}

fn side_radius(style: &mut Computed, left: bool, SideRadius(top, bottom): SideRadius) {
    clear_oval(style);
    let radius = &mut style.paint.radius;
    if left {
        (radius.top_left, radius.bottom_left) = (top, bottom);
    } else {
        (radius.top_right, radius.bottom_right) = (top, bottom);
    }
}

fn padding(style: &mut Computed, e: Edges) {
    style.layout.padding = taffy::geometry::Rect {
        left: e.left.lp(),
        right: e.right.lp(),
        top: e.top.lp(),
        bottom: e.bottom.lp(),
    };
}

fn margin(style: &mut Computed, e: Edges) {
    style.layout.margin = taffy::geometry::Rect {
        left: e.left.lpa(),
        right: e.right.lpa(),
        top: e.top.lpa(),
        bottom: e.bottom.lpa(),
    };
}

/// Width, height, their lower and their upper bounds, in the order of `Ranges`.
#[inline(always)]
fn sizing(style: &mut Computed, property: usize, value: Sizing) {
    let Some(length) = value.plain() else {
        return calculated(style, property, value);
    };
    let layout = &mut *style.layout;
    match property {
        0 => layout.size.width = length.dimension(),
        1 => layout.size.height = length.dimension(),
        2 => layout.min_size.width = length.lpa(),
        3 => layout.min_size.height = length.lpa(),
        4 => layout.max_size.width = length.lpa(),
        _ => layout.max_size.height = length.lpa(),
    }
}

#[inline(never)]
fn calculated(style: &mut Computed, property: usize, value: Sizing) {
    let range = if property < 2 {
        let (size, range) = value.dimension();
        let layout = &mut style.layout.size;
        *(if property == 0 {
            &mut layout.width
        } else {
            &mut layout.height
        }) = size;
        range
    } else {
        let (bound, range) = value.bound();
        let layout = &mut *style.layout;
        *(match property {
            2 => &mut layout.min_size.width,
            3 => &mut layout.min_size.height,
            4 => &mut layout.max_size.width,
            _ => &mut layout.max_size.height,
        }) = bound;
        range
    };
    if let Some(range) = range {
        style.paint.set_range(property, range);
    }
}

/// Switching it off takes only itself away, not a `wrap` that was set.
fn wrap_reverse(now: ts::FlexWrap, on: bool) -> ts::FlexWrap {
    match (on, now) {
        (true, _) => ts::FlexWrap::WrapReverse,
        (false, ts::FlexWrap::WrapReverse) => ts::FlexWrap::NoWrap,
        (false, now) => now,
    }
}

/// Helper aliases so `style_table!` can match `$ty:tt`.
type SharedBar = Rc<ScrollbarStyle>;
type OptFrame = Option<Frame>;
type OptSnap = Option<Snap>;
type OptSnapAlign = Option<SnapAlign>;
type OptSelection = Option<(usize, usize)>;
type OptNodeId = Option<crate::tree::NodeId>;
type ByteRanges = Vec<(usize, usize)>;
type SharedDetail = Arc<AccessDetail>;

style_table! {
    // Direction

    /// Which way the element and everything in it reads. Rows, grids, wrapped lines, text and
    /// scrolling start on that side, and so do all setters that say `start` or `end`; those
    /// that say `left` or `right` always mean that side. Children inherit it.
    ///
    /// [`Direction::ByText`] takes the direction of the first letter inside that has one, and
    /// that of the parent if none has. Where nothing sets a direction, boxes go from left to
    /// right and each text goes its own way.
    ///
    /// On the outermost element it holds for the whole window: overlays take the direction of
    /// the element they open from, or else of the outermost one.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let row = row()
    ///     .direction(Direction::RightToLeft)
    ///     .padding_start(24.0)
    ///     .child("\u{5e9}\u{5dc}\u{5d5}\u{5dd}");
    /// ```
    Direction: val direction / direction_rx Direction => |s, v| s.direction = Some(v);

    // Size

    /// Width. A number is logical pixels, also `pct(..)`, `auto()`, a sum such as
    /// `pct(100.0) - 48.0`, or the size of the content with `min_content()`,
    /// `max_content()` and `fit_content()`. See [`Sizing`].
    Width: into width / width_rx Sizing => |s, v| sizing(s, 0, v);
    /// Height, given like the [`width`](Self::width).
    Height: into height / height_rx Sizing => |s, v| sizing(s, 1, v);
    /// Width and height to the same value.
    Size: into size / size_rx Sizing => |s, v| { sizing(s, 0, v); sizing(s, 1, v) };
    /// Lower bound of the width.
    MinWidth: into min_width / min_width_rx Sizing => |s, v| sizing(s, 2, v);
    /// Lower bound of the height.
    MinHeight: into min_height / min_height_rx Sizing => |s, v| sizing(s, 3, v);
    /// Upper bound of the width.
    MaxWidth: into max_width / max_width_rx Sizing => |s, v| sizing(s, 4, v);
    /// Upper bound of the height.
    MaxHeight: into max_height / max_height_rx Sizing => |s, v| sizing(s, 5, v);
    /// Width divided by height, used when one of them is `auto`.
    AspectRatio: val aspect_ratio / aspect_ratio_rx f32 => |s, v| s.layout.aspect_ratio = (v > 0.0).then_some(v);

    // Spacing

    /// Space inside the border: one value, `(vertical, horizontal)` or all four sides.
    Padding: into padding / padding_rx Edges => |s, v| padding(s, v);
    /// Left and right padding.
    PaddingX: into padding_x / padding_x_rx Length => |s, v| { s.layout.padding.left = v.lp(); s.layout.padding.right = v.lp() };
    /// Top and bottom padding.
    PaddingY: into padding_y / padding_y_rx Length => |s, v| { s.layout.padding.top = v.lp(); s.layout.padding.bottom = v.lp() };
    /// Top padding.
    PaddingTop: into padding_top / padding_top_rx Length => |s, v| s.layout.padding.top = v.lp();
    /// Right padding.
    PaddingRight: into padding_right / padding_right_rx Length => |s, v| s.layout.padding.right = v.lp();
    /// Bottom padding.
    PaddingBottom: into padding_bottom / padding_bottom_rx Length => |s, v| s.layout.padding.bottom = v.lp();
    /// Left padding.
    PaddingLeft: into padding_left / padding_left_rx Length => |s, v| s.layout.padding.left = v.lp();
    /// Padding on the side where reading starts: left in left to right, right in
    /// right to left. The setters for left and right are always those sides.
    PaddingStart: into padding_start / padding_start_rx Length => |s, v| *start(s.rtl, &mut s.layout.padding) = v.lp();
    /// Padding on the side where reading ends.
    PaddingEnd: into padding_end / padding_end_rx Length => |s, v| *start(!s.rtl, &mut s.layout.padding) = v.lp();
    /// Space outside the border. `auto()` absorbs free space.
    Margin: into margin / margin_rx Edges => |s, v| margin(s, v);
    /// Left and right margin.
    MarginX: into margin_x / margin_x_rx Length => |s, v| { s.layout.margin.left = v.lpa(); s.layout.margin.right = v.lpa() };
    /// Top and bottom margin.
    MarginY: into margin_y / margin_y_rx Length => |s, v| { s.layout.margin.top = v.lpa(); s.layout.margin.bottom = v.lpa() };
    /// Top margin.
    MarginTop: into margin_top / margin_top_rx Length => |s, v| s.layout.margin.top = v.lpa();
    /// Right margin.
    MarginRight: into margin_right / margin_right_rx Length => |s, v| s.layout.margin.right = v.lpa();
    /// Bottom margin.
    MarginBottom: into margin_bottom / margin_bottom_rx Length => |s, v| s.layout.margin.bottom = v.lpa();
    /// Left margin.
    MarginLeft: into margin_left / margin_left_rx Length => |s, v| s.layout.margin.left = v.lpa();
    /// Margin on the side where reading starts.
    MarginStart: into margin_start / margin_start_rx Length => |s, v| *start(s.rtl, &mut s.layout.margin) = v.lpa();
    /// Margin on the side where reading ends.
    MarginEnd: into margin_end / margin_end_rx Length => |s, v| *start(!s.rtl, &mut s.layout.margin) = v.lpa();
    /// Space between children, both axes.
    Gap: into gap / gap_rx Length => |s, v| s.layout.gap = taffy::geometry::Size { width: v.lp(), height: v.lp() };
    /// Space between rows.
    RowGap: into row_gap / row_gap_rx Length => |s, v| s.layout.gap.height = v.lp();
    /// Space between columns.
    ColumnGap: into column_gap / column_gap_rx Length => |s, v| s.layout.gap.width = v.lp();

    /// Lines in the middle of the gaps between children: between the items of a row or column,
    /// between wrapped lines, and between the rows and columns of a grid, also with
    /// [`masonry`](Self::masonry). They are never at the edges, take no room and lie behind the
    /// children. One that is wider than the gap goes on beneath them. An item that covers
    /// several columns or rows of a grid has no line through it. A
    /// [`cell_table`](crate::cell_table) has [`cell_lines`](Self::cell_lines) instead.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let facts = row()
    ///     .gap(16.0)
    ///     .gap_lines(GapLine::new(1.0, Color::hex(0xcbd5e1)).style(BorderStyle::Dashed))
    ///     .child(text("12 km"))
    ///     .child(text("3 h"))
    ///     .child(text("420 m"));
    /// ```
    GapLines: into gap_lines / gap_lines_rx GapLine => |s, v| s.paint.set_decor(|d| d.gap_lines = [v.shown(); 2]);
    /// Like [`gap_lines`](Self::gap_lines), only between rows, where
    /// [`row_gap`](Self::row_gap) is.
    RowLines: into row_lines / row_lines_rx GapLine => |s, v| s.paint.set_decor(|d| d.gap_lines[0] = v.shown());
    /// Like [`gap_lines`](Self::gap_lines), only between columns, where
    /// [`column_gap`](Self::column_gap) is.
    ColumnLines: into column_lines / column_lines_rx GapLine => |s, v| s.paint.set_decor(|d| d.gap_lines[1] = v.shown());

    // Flex and alignment

    /// Share of free space this element takes.
    Grow: val grow / grow_rx f32 => |s, v| s.layout.flex_grow = v;
    /// How readily this element shrinks. 0 keeps its size.
    Shrink: val shrink / shrink_rx f32 => |s, v| s.layout.flex_shrink = v;
    /// Size along the main axis before growing and shrinking.
    Basis: into basis / basis_rx Length => |s, v| s.layout.flex_basis = v.dimension();
    /// Let children flow onto new lines.
    Wrap: val wrap / wrap_rx bool => |s, v| s.layout.flex_wrap = if v { ts::FlexWrap::Wrap } else { ts::FlexWrap::NoWrap };
    /// Lets children flow onto new lines like [`wrap`](Self::wrap), with every
    /// new line on the other side: above the last one in a row, before it in a
    /// column. Focus and reading order stay those of the code.
    WrapReverse: val wrap_reverse / wrap_reverse_rx bool => |s, v| s.layout.flex_wrap = wrap_reverse(s.layout.flex_wrap, v);
    /// Lay a row or column out from its far end.
    Reverse: val reverse / reverse_rx bool => |s, v| s.layout.flex_direction = direction(s.layout.flex_direction, v);
    /// Another place among the siblings than in the code, in rows, columns and grids. Children
    /// stand from the lowest number to the highest, and those with the same one as in the code.
    /// Without it the number is 0, so -1 goes to the front and 1 to the end. Where siblings
    /// overlap, the later one is on top. Focus, screen readers and selected text keep the order
    /// of the code, so use it where that still makes sense. A
    /// [`cell_table`](crate::cell_table) and a virtual list ignore it.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let bar = row()
    ///     .child(text("Title"))
    ///     .child(row().order(-1).child("Back"));
    /// ```
    Order: val order / order_rx i32 => |s, v| s.paint.set_order(v);
    /// Cross axis position of the children.
    AlignChildren: val align / align_rx Align => |s, v| s.layout.align_items = v.taffy();
    /// Main axis distribution of the children.
    JustifyChildren: val justify / justify_rx Justify => |s, v| s.layout.justify_content = v.taffy();
    /// Overrides the parent's `align` for this element.
    AlignSelf: val align_self / align_self_rx Align => |s, v| s.layout.align_self = Some(v.taffy());
    /// Overrides the parent's `justify_items` for this element (grid and stack).
    JustifySelf: val justify_self / justify_self_rx Align => |s, v| s.layout.justify_self = Some(v.taffy());
    /// Horizontal position of children inside grid areas and stacks.
    JustifyItems: val justify_items / justify_items_rx Align => |s, v| s.layout.justify_items = v.taffy();
    /// Distribution of wrapped lines or grid rows.
    AlignContent: val align_content / align_content_rx Justify => |s, v| s.layout.align_content = v.taffy();

    // Grid

    /// Column sizes: a count, a list of lengths or `Tracks::auto_fill`.
    GridColumns: into grid_columns / grid_columns_rx Tracks => |s, v| s.layout.grid_template_columns = v.template();
    /// Row sizes.
    GridRows: into grid_rows / grid_rows_rx Tracks => |s, v| s.layout.grid_template_rows = v.template();
    /// Width of columns created by placement.
    GridAutoColumns: into grid_auto_columns / grid_auto_columns_rx Tracks => |s, v| s.layout.grid_auto_columns = v.implicit();
    /// Height of rows created by placement.
    GridAutoRows: into grid_auto_rows / grid_auto_rows_rx Tracks => |s, v| s.layout.grid_auto_rows = v.implicit();
    /// Fills holes that larger items leave in a grid with later, smaller ones.
    /// They then stand before items that come earlier in the code; focus and
    /// reading order stay those of the code.
    GridDense: val grid_dense / grid_dense_rx bool => |s, v| s.layout.grid_auto_flow = if v { ts::GridAutoFlow::RowDense } else { ts::GridAutoFlow::Row };
    /// Columns this item covers: a start line, `(start, end)` or `grid_span(n)`.
    GridColumn: into grid_column / grid_column_rx GridSpan => |s, v| s.layout.grid_column = v.taffy();
    /// Rows this item covers.
    GridRow: into grid_row / grid_row_rx GridSpan => |s, v| s.layout.grid_row = v.taffy();
    /// Names the places of a grid, one text for each row and one word for each column. The same
    /// word beside or below itself is one larger place, and a dot leaves a place empty. Children
    /// go to their place with [`grid_area`](Self::grid_area); with `grid_areas_rx` they move to
    /// other places without being built again.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let page = grid()
    ///     .grid_areas(["head head", "side main"])
    ///     .grid_columns([160.0.into(), fr(1.0)])
    ///     .child(row().grid_area("main").child("Text"))
    ///     .child(row().grid_area("side").child("Links"))
    ///     .child(row().grid_area("head").child("Title"));
    /// ```
    GridAreas: into grid_areas / grid_areas_rx GridAreas => |s, v| s.layout.grid_template_areas = v.taffy();
    /// The place this item takes in a grid with [`grid_areas`](Self::grid_areas).
    GridArea: into grid_area / grid_area_rx SharedStr => |s, v| { let line = crate::units::named_area(&v); s.layout.grid_column = line.clone(); s.layout.grid_row = line };
    /// Lets the items of a grid keep their own heights (masonry): each one goes to the column
    /// that ends highest so far; between equals it goes on after the last item. The columns are
    /// those of [`grid_columns`](Self::grid_columns), and an item can span some of them. A grid that only
    /// has [`grid_rows`](Self::grid_rows) fills rows to the side instead. Focus and reading order
    /// stay those of the code.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let wall = grid()
    ///     .masonry(true)
    ///     .grid_columns(3)
    ///     .gap(8.0)
    ///     .children([80.0, 140.0, 60.0, 110.0].map(|height| row().height(height)));
    /// ```
    Masonry: val masonry / masonry_rx bool => |s, v| s.layout.display = if v { ts::Display::GridLanes } else { ts::Display::Grid };

    /// Lines of this width and color between the cells of a [`cell_table`](crate::cell_table)
    /// and around it. Two neighbours share one line. A border of a cell's own replaces it, and
    /// where two meet, the wider one is drawn. A side on which the table itself has a border and
    /// no padding gets no second line. With a width of 0 only the cells' own borders are drawn,
    /// and they meet in the same way.
    CellLines: pair cell_lines / cell_lines_rx (f32, Color) => |s, v| s.paint.set_decor(|d| d.cell_lines = Some(crate::cells::CellLines { width: v.0, color: v.1 }));

    // Position, overflow, order

    /// In flow or absolute.
    Position: val position / position_rx Position => |s, v| s.layout.position = v.taffy();
    /// All four insets.
    Inset: into inset / inset_rx Edges => |s, v| s.layout.inset = taffy::geometry::Rect { left: v.left.lpa(), right: v.right.lpa(), top: v.top.lpa(), bottom: v.bottom.lpa() };
    /// Distance from the top edge.
    Top: into top / top_rx Length => |s, v| s.layout.inset.top = v.lpa();
    /// Distance from the right edge.
    Right: into right / right_rx Length => |s, v| s.layout.inset.right = v.lpa();
    /// Distance from the bottom edge.
    Bottom: into bottom / bottom_rx Length => |s, v| s.layout.inset.bottom = v.lpa();
    /// Distance from the left edge.
    Left: into left / left_rx Length => |s, v| s.layout.inset.left = v.lpa();
    /// Distance from the edge where reading starts.
    Start: into start / start_rx Length => |s, v| *start(s.rtl, &mut s.layout.inset) = v.lpa();
    /// Distance from the edge where reading ends.
    End: into end / end_rx Length => |s, v| *start(!s.rtl, &mut s.layout.inset) = v.lpa();
    /// Visible, hidden or scrolling, both axes.
    Overflow: val overflow / overflow_rx Overflow => |s, v| s.layout.overflow = taffy::geometry::Point { x: v.taffy(), y: v.taffy() };
    /// Horizontal overflow.
    OverflowX: val overflow_x / overflow_x_rx Overflow => |s, v| s.layout.overflow.x = v.taffy();
    /// Vertical overflow.
    OverflowY: val overflow_y / overflow_y_rx Overflow => |s, v| s.layout.overflow.y = v.taffy();
    /// Whether a scroll container draws scrollbars. They appear over the content,
    /// unless [`scrollbar_gutter`](Self::scrollbar_gutter) keeps room for them.
    Scrollbar: val scrollbar / scrollbar_rx bool => |s, v| { s.paint.scrollbar = v; s.keep_scrollbar_room() };
    /// How the scrollbars look and when they show, see [`ScrollbarStyle`].
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let log = column()
    ///     .height(200.0)
    ///     .overflow_y(Overflow::Scroll)
    ///     .scrollbar_style(ScrollbarStyle::new().thickness(4.0).always(true));
    /// ```
    ScrollbarStyle: into scrollbar_style / scrollbar_style_rx SharedBar => |s, v| s.set_scroll(|scroll| scroll.bar = Some(v));
    /// Keeps room beside the content for the scrollbars, so that they never lie
    /// over it. The room is there whether or not there is anything to scroll, so
    /// nothing moves when content grows. It belongs to the axes that scroll.
    ScrollbarGutter: val scrollbar_gutter / scrollbar_gutter_rx bool => |s, v| s.set_scroll(|scroll| scroll.gutter = v);
    /// Keeps scrolling to itself: a wheel, touchpad, finger or key that has
    /// reached the end here does not go on to the scroll containers around it,
    /// as CSS `overscroll-behavior: contain` does. It holds for the directions
    /// this element scrolls in, also while there is nothing to scroll.
    ContainScroll: val contain_scroll / contain_scroll_rx bool => |s, v| s.set_scroll(|scroll| scroll.contain = v);
    /// Lets a finger or a touchpad pull the content past its end, against a growing pull, from
    /// where it springs back. Momentum that reaches the end does the same. Off by default.
    ///
    /// Only what there is something to scroll in can be pulled, and a scroll container around
    /// this one that can still move goes first unless [`contain_scroll`](Self::contain_scroll)
    /// is set. Wheel notches, keys, scrollbars and handles stop at the end as ever, and the
    /// offset a [`ScrollHandle`](crate::ScrollHandle) reports never leaves its range. When the
    /// system asks for less motion, nothing is pulled.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let list = column()
    ///     .height(200.0)
    ///     .overflow_y(Overflow::Scroll)
    ///     .bounce(true)
    ///     .children((1..=40).map(|n| format!("Row {n}")));
    /// ```
    Bounce: val bounce / bounce_rx bool => |s, v| s.set_scroll(|scroll| scroll.bounce = v);
    /// Stay at the end while content is added there, as a chat does. Scrolling
    /// away lets go; scrolling back to the end holds on again.
    StickToEnd: val stick_to_end / stick_to_end_rx bool => |s, v| s.paint.stick_to_end = v;
    /// Has a scroll container come to rest on its items, the elements inside
    /// that say [`snap_to`](Self::snap_to): [`Snap::Always`], or [`Snap::Near`]
    /// only where one is near. `None` turns it off.
    ///
    /// A wheel notch, an arrow or page key, a click beside the scrollbar's thumb
    /// and a [`ScrollHandle`](crate::ScrollHandle) go to an item directly.
    /// Touchpad, finger and a dragged thumb move freely and settle after. An
    /// item larger than the view can be read to its end. When sizes change, the
    /// container stays on its item.
    ///
    /// With `Always`, what no item leads to cannot be reached, so let the items
    /// cover the content.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let pages = row()
    ///     .width(300.0)
    ///     .overflow_x(Overflow::Scroll)
    ///     .scroll_snap(Snap::Always)
    ///     .children((1..=5).map(|n| {
    ///         column()
    ///             .width(pct(100.0))
    ///             .shrink(0.0)
    ///             .snap_to(SnapAlign::Start)
    ///             .child(format!("Page {n}"))
    ///     }));
    /// ```
    ScrollSnap: into scroll_snap / scroll_snap_rx OptSnap => |s, v| s.set_scroll(|scroll| scroll.snap = v);
    /// Makes the element an item its scroll container snaps to, with its start,
    /// center or end at that of the view, inside the container's padding. See
    /// [`scroll_snap`](Self::scroll_snap).
    ///
    /// The rows of a [`virtual_list`](crate::virtual_list) are made alike: set
    /// it on the element each row returns, and it counts for all of them.
    SnapTo: into snap_to / snap_to_rx OptSnapAlign => |s, v| s.set_scroll(|scroll| scroll.snap_to = v);
    /// Holds the element at least this many logical pixels below the top edge of
    /// its scrolled view, as CSS `position: sticky` with `top` does.
    ///
    /// Layout places the element as usual. While the nearest ancestor that
    /// scrolls (or hides its overflow) moves it past the edge, it stays, painted
    /// above what scrolls beneath it, until the content box of its own parent
    /// pushes it out. The distance counts from inside the scrolling element's
    /// border, its padding included. Without such an ancestor nothing happens,
    /// and a value that is not finite turns the edge off.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let list = column()
    ///     .height(120.0)
    ///     .overflow_y(Overflow::Scroll)
    ///     .children(["A", "B"].map(|letter| {
    ///         column()
    ///             .shrink(0.0)
    ///             .child(row().sticky_top(0.0).bg(Color::WHITE).child(letter))
    ///             .children((0..9).map(|n| format!("{letter}{n}")))
    ///     }));
    /// ```
    StickyTop: val sticky_top / sticky_top_rx f32 => |s, v| s.paint.set_sticky(0, v);
    /// Like [`sticky_top`](Self::sticky_top), from the right edge of the view.
    StickyRight: val sticky_right / sticky_right_rx f32 => |s, v| s.paint.set_sticky(1, v);
    /// Like [`sticky_top`](Self::sticky_top), from the bottom edge of the view.
    /// Where the view is too small for both, the top wins.
    StickyBottom: val sticky_bottom / sticky_bottom_rx f32 => |s, v| s.paint.set_sticky(2, v);
    /// Like [`sticky_top`](Self::sticky_top), from the left edge of the view.
    /// Where the view is too narrow for left and right, the left wins.
    StickyLeft: val sticky_left / sticky_left_rx f32 => |s, v| s.paint.set_sticky(3, v);
    /// Like [`sticky_top`](Self::sticky_top), from the edge where reading starts.
    StickyStart: val sticky_start / sticky_start_rx f32 => |s, v| s.paint.set_sticky(if s.rtl { 1 } else { 3 }, v);
    /// Like [`sticky_top`](Self::sticky_top), from the edge where reading ends.
    StickyEnd: val sticky_end / sticky_end_rx f32 => |s, v| s.paint.set_sticky(if s.rtl { 3 } else { 1 }, v);
    /// Paint order within the enclosing stacking context. Higher is on top.
    ZIndex: val z_index / z_index_rx i32 => |s, v| s.paint.z_index = Some(v);

    // Fill, border, shadow

    /// Background: a color, gradient or image, or a list of [`BgLayer`]s with their own
    /// sizes and places, the first one on top.
    Bg: into bg / bg_rx Backgrounds => |s, v| s.paint.set_background(v);
    /// Corner radius: one value or `Corners`.
    Radius: into radius / radius_rx Corners => |s, v| { clear_oval(s); s.paint.radius = v };
    /// The two corners on the side where reading starts: one radius, or `(top, bottom)`.
    RadiusStart: into radius_start / radius_start_rx SideRadius => |s, v| side_radius(s, !s.rtl, v);
    /// The two corners on the side where reading ends.
    RadiusEnd: into radius_end / radius_end_rx SideRadius => |s, v| side_radius(s, s.rtl, v);
    /// Oval corners: how far they reach across, then down, in pixels or percent of the box.
    /// Clicks, clipping, shadows, borders and glass follow. A [`radius`](Self::radius) set
    /// later wins again.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let leaf = row().width(120.0).height(60.0).radius_xy((pct(50.0), 24.0.into()));
    /// let ellipse = row().width(120.0).height(60.0).ellipse();
    /// ```
    RadiusXy: into radius_xy / radius_xy_rx OvalCorners => |s, v| s.paint.set_decor(|d| d.oval = Some(v));
    /// What the corners look like within their radius: cut off, scooped out, notched, or any
    /// curve between, one for all or `[top left, top right, bottom right, bottom left]`.
    /// Background, border, outline, shadow, clipping and clicks follow, and so does
    /// [`glass`](Self::glass) or a blur behind the box, which bends light as if the corners were
    /// round. Without a radius there is nothing to see of it. It does not glide.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let ticket = row().radius(10.0).corner_shape(CornerShape::Scoop);
    /// let tag = row()
    ///     .radius(Corners::new(0.0, 14.0, 14.0, 0.0))
    ///     .corner_shape(CornerShape::Cut);
    /// ```
    CornerShape: into corner_shape / corner_shape_rx CornerShapes => |s, v| s.paint.set_decor(|d| d.bends = (v.0 != [1.0; 4]).then_some(v.0));
    /// Corner smoothing: 0 is a circular arc, 1 a squircle.
    Smoothing: val smoothing / smoothing_rx f32 => |s, v| s.paint.smoothing = v;
    /// A border on all sides.
    Border: pair border / border_rx (f32, Color) => |s, v| for side in 0..4 { border_side(s, side, v) };
    /// Top border.
    BorderTop: pair border_top / border_top_rx (f32, Color) => |s, v| border_side(s, 0, v);
    /// Right border.
    BorderRight: pair border_right / border_right_rx (f32, Color) => |s, v| border_side(s, 1, v);
    /// Bottom border.
    BorderBottom: pair border_bottom / border_bottom_rx (f32, Color) => |s, v| border_side(s, 2, v);
    /// Left border.
    BorderLeft: pair border_left / border_left_rx (f32, Color) => |s, v| border_side(s, 3, v);
    /// The border on the side where reading starts.
    BorderStart: pair border_start / border_start_rx (f32, Color) => |s, v| border_side(s, if s.rtl { 1 } else { 3 }, v);
    /// The border on the side where reading ends.
    BorderEnd: pair border_end / border_end_rx (f32, Color) => |s, v| border_side(s, if s.rtl { 3 } else { 1 }, v);
    /// Border widths without touching colors.
    BorderWidth: into border_width / border_width_rx Edges => |s, v| s.layout.border = taffy::geometry::Rect { left: v.left.lp(), right: v.right.lp(), top: v.top.lp(), bottom: v.bottom.lp() };
    /// Border colors: one, or top, right, bottom, left.
    BorderColor: into border_color / border_color_rx BorderColors => |s, v| { clear_border_fill(s); s.paint.border_colors = v.0.map(Some) };
    /// Paints the border with a gradient or picture that runs over all four sides as one
    /// and follows round corners. The widths stay those of [`border_width`](Self::border_width)
    /// or [`border`](Self::border); a border color set later wins again.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let card = column()
    ///     .radius(16.0)
    ///     .border_width(2.0)
    ///     .border_fill(linear_gradient(135.0, [Color::hex(0x22d3ee), Color::hex(0xa855f7)]));
    /// ```
    BorderFill: into border_fill / border_fill_rx Background => |s, v| s.paint.set_decor(|d| d.border_fill = Some(v));
    /// Solid, dashed, dotted, double, or one of the styles that look carved.
    BorderStyle: into border_style / border_style_rx BorderStyle => |s, v| s.paint.border_style = v;
    /// Moves the dashes or dots of a border clockwise. It counts in dashes: 1 puts each one
    /// where the next one was, so a script from 0 to 1 that starts over shows no jump,
    /// whatever the size of the box. With it, even with 0, they run around the box as one
    /// line from its top left corner. Without it every side has its own, so that dashes meet
    /// in the corners. A value that is not finite goes back to that.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::prelude::*;
    ///
    /// fn drop_zone(_: Scope) -> Element {
    ///     let way = Keyframes::new(ms(600), [(0.0, 0.0), (1.0, 1.0)]).forever().play();
    ///     column()
    ///         .size(120.0)
    ///         .border(4.0, Color::hex(0x2563eb))
    ///         .border_style(BorderStyle::Dashed)
    ///         .border_dash_offset_rx(way)
    /// }
    /// # let ui = Ui::new(drop_zone, UiConfig::default());
    /// ```
    BorderDashOffset: val border_dash_offset / border_dash_offset_rx f32 => |s, v| s.paint.set_decor(|d| d.dash_offset = v.is_finite().then_some(v));
    /// A picture cut into nine parts as a frame, in place of the lines of the border. Its
    /// corners keep their size however large the box is. See [`Frame`]. `None` takes it away.
    Frame: into frame / frame_rx OptFrame => |s, v| s.paint.set_decor(|d| d.frame = v);
    /// A line around the outside of the box that takes no room: `(width, color)` or an
    /// [`Outline`] with a distance, a style and any paint. A width of 0 takes it away.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let tile = row()
    ///     .size(64.0)
    ///     .transition(Transition::new([Prop::Outline], ms(120), Ease::OUT))
    ///     .hover(|s| s.outline_with(Outline::new(2.0, Color::hex(0x2563eb)).offset(2.0)));
    /// ```
    Outline: into outline_with / outline_with_rx Outline => |s, v| s.paint.set_decor(|d| d.outline = (v.width > 0.0).then_some(v));
    /// Box shadows, first one on top.
    Shadow: into shadow / shadow_rx Shadows => |s, v| s.paint.shadows = v;

    // Text (inherited by descendants)

    /// Text color.
    Color: val color / color_rx Color => |s, v| { s.text.color = Some(v); clear_fill(s) };
    /// A color, gradient or picture behind the letters' shape, like CSS
    /// `background-clip: text`. Inherited like `color`, and fitted to the box of each
    /// text element. A [`color`](Self::color) set later, or on a descendant, wins again.
    /// Underline and strikethrough take the same fill; color emoji keep their colors.
    /// Editable fields are not filled.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let title = text("Northern lights")
    ///     .font_size(40.0)
    ///     .text_fill(linear_gradient(90.0, [Color::hex(0x22c55e), Color::hex(0x6366f1)]));
    /// ```
    TextFill: into text_fill / text_fill_rx Background => |s, v| s.look.fill = Some(v);
    /// An outline around the letters: `(width, color)` or a [`TextStroke`]. Inherited.
    TextStroke: into text_stroke / text_stroke_rx TextStroke => |s, v| s.look.stroke = Some(v);
    /// Shadows of the letters, first one on top, inherited. They follow the letters and
    /// their outline. `spread` and `inset` do not exist for text and are ignored.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let sign = text("OPEN").text_shadow([
    ///     Shadow::new(0.0, 0.0, 4.0, Color::hex(0xf0abfc)),
    ///     Shadow::new(0.0, 0.0, 12.0, Color::hex(0xd946ef)),
    /// ]);
    /// ```
    TextShadow: into text_shadow / text_shadow_rx Shadows => |s, v| s.look.shadows = Some(v);
    /// Font size in logical pixels.
    FontSize: val font_size / font_size_rx f32 => |s, v| s.text.size = Some(v);
    /// Font weight, 100 to 900. See `weight::BOLD` and friends.
    FontWeight: val font_weight / font_weight_rx u16 => |s, v| s.text.weight = Some(v);
    /// Font family name.
    FontFamily: into font_family / font_family_rx SharedStr => |s, v| s.text.family = Some(v);
    /// Italic text.
    Italic: val italic / italic_rx bool => |s, v| s.text.italic = Some(v);
    /// Line height: a number is a multiple of the font size.
    LineHeight: into line_height / line_height_rx LineHeight => |s, v| s.text.line_height = Some(v);
    /// Extra space between letters.
    LetterSpacing: val letter_spacing / letter_spacing_rx f32 => |s, v| s.text.letter_spacing = Some(v);
    /// Horizontal alignment of lines.
    TextAlign: val text_align / text_align_rx TextAlign => |s, v| s.text.align = Some(v);
    /// Whether long lines wrap.
    TextWrap: val text_wrap / text_wrap_rx bool => |s, v| s.text.wrap = Some(v);
    /// How wrapped lines distribute words (`Normal`, `Balance` or `Pretty`).
    WrapStyle: val wrap_style / wrap_style_rx WrapStyle => |s, v| s.text.wrap_style = Some(v);
    /// Use tabular figures so digits share one advance width in columns and timers.
    TabularNums: val tabular_nums / tabular_nums_rx bool => |s, v| s.text.tabular_nums = Some(v);
    /// Configures the line below text.
    Underline: val underline_with / underline_with_rx TextDecoration => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).underline = Some(v);
    /// Configures the line through text.
    Strikethrough: val strikethrough_with / strikethrough_with_rx TextDecoration => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).strikethrough = Some(v);
    /// Configures the line above text.
    Overline: val overline_with / overline_with_rx TextDecoration => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).overline = Some(v);
    /// Allow opening or closing punctuation in the paragraph margins.
    HangingPunctuation: val hanging_punctuation / hanging_punctuation_rx HangingPunctuation => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).hanging_punctuation = Some(v);
    /// Insert spacing between adjacent Latin and East Asian graphemes.
    TextAutospace: val text_autospace / text_autospace_rx bool => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).autospace = Some(v);
    /// Adjust the size of fallback fonts.
    FontSizeAdjust: val font_size_adjust / font_size_adjust_rx FontSizeAdjust => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).font_size_adjust = Some(v);
    /// Prefer text or color forms of emoji.
    EmojiPresentation: val emoji_presentation / emoji_presentation_rx EmojiPresentation => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).emoji_presentation = Some(v);
    /// Select a color font palette and override its entries.
    FontPalette: val font_palette / font_palette_rx FontPalette => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).font_palette = Some(v);
    /// Choose the largest font size that fits the paragraph.
    /// Supply automatic hyphenation for the words in a paragraph.
    Hyphenator: val hyphenator / hyphenator_rx Hyphenator => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).hyphenator = Some(v);
    TextFit: val text_fit / text_fit_rx TextFit => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).fit = Some(v);
    /// Small marks above or below the letters.
    Emphasis: val text_emphasis / text_emphasis_rx TextEmphasis => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).emphasis = Some(v);
    /// Raises, lowers or scales text relative to the line baseline.
    TextBaseline: val text_baseline / text_baseline_rx TextBaseline => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).baseline = Some(v);
    /// Font width as a ratio, with 1.0 for normal width.
    FontWidth: val font_width / font_width_rx f32 => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).font_width = Some(v);
    /// OpenType feature settings, such as (*b"liga", 0).
    FontFeatures: into font_features / font_features_rx FeatureSettings => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).font_features = Some(v);
    /// Variable font axes, such as (*b"wght", 550.0).
    FontVariations: into font_variations / font_variations_rx VariationSettings => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).font_variations = Some(v);
    /// Whether font size drives the optical size axis.
    OpticalSizing: val optical_sizing / optical_sizing_rx bool => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).optical_sizing = Some(v);
    /// Draw lowercase letters as small capitals.
    SmallCaps: val small_caps / small_caps_rx bool => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).small_caps = Some(v);
    /// Extra space between words in logical pixels.
    WordSpacing: val word_spacing / word_spacing_rx f32 => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).word_spacing = Some(v);
    /// Distance between tab stops in logical pixels.
    TabWidth: val tab_width / tab_width_rx f32 => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).tab_width = Some(v);
    /// First-line or hanging indentation for this paragraph.
    TextIndent: val text_indent / text_indent_rx TextIndent => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).indent = Some(v);
    /// Changes letter case for display while preserving the original text for selection and copying.
    TextCase: val text_case / text_case_rx TextCase => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).case = Some(v);
    /// Where wrapped lines may break: at words, anywhere, or never inside a word.
    LineBreaks: val line_breaks / line_breaks_rx LineBreaks => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).breaks = Some(v);
    /// Cut the text after this many lines.
    MaxLines: val max_lines / max_lines_rx u32 => |s, v| s.text.max_lines = Some(v);
    /// End cut text with an ellipsis.
    Ellipsis: val ellipsis / ellipsis_rx bool => |s, v| s.text.ellipsis = Some(v);
    /// End cut text with this instead of an ellipsis: a few words, a styled
    /// [`span`](crate::span) that may be a link, or a soft [`fade`](crate::fade_out).
    TextEnding: into text_ending / text_ending_rx TextEnding => |s, v| {
        s.text.ellipsis = Some(true);
        Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).ending = Some(v);
    };
    /// Cut the text after the last line that fits the height of the element, instead of
    /// after a number of lines. The first line always stays.
    CutToHeight: val cut_to_height / cut_to_height_rx bool => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).cut_to_height = Some(v);
    /// Take away the blank space above the capitals of the first line, below the baseline
    /// of the last one, or both, so that the letters line up exactly with boxes beside
    /// them. Tails such as in "g" then reach out of the element.
    TextTrim: val text_trim / text_trim_rx TextTrim => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).trim = Some(v);
    /// Run the text through columns, evenly filled unless they have a height.
    TextColumns: val text_columns / text_columns_rx TextColumns => |s, v| Arc::make_mut(s.text.options.get_or_insert_with(Default::default)).columns = Some(v);

    // Compositing

    /// Opacity of the element and its children as a group.
    Opacity: val opacity / opacity_rx f32 => |s, v| s.paint.opacity = v.clamp(0.0, 1.0);
    /// How the element mixes with what is behind it.
    Blend: val blend / blend_rx BlendMode => |s, v| s.paint.blend = v;
    /// Gives descendants a transparent group to blend into before the group
    /// itself is composited over what is behind it.
    Isolate: val isolate / isolate_rx bool => |s, v| s.paint.set_isolated(v);
    /// Filters on the element and its children.
    Filter: into filter / filter_rx Filters => |s, v| s.paint.filters = v;
    /// Filters on what is behind the element.
    BackdropFilter: into backdrop_filter / backdrop_filter_rx Filters => |s, v| s.paint.backdrop_filters = v;
    /// Blur what is behind the element (CSS `backdrop-filter: blur`).
    BackdropBlur: val backdrop_blur / backdrop_blur_rx f32 => |s, v| s.paint.backdrop_blur = v.max(0.0);
    /// Refracting glass over what is behind the element.
    Glass: val glass / glass_rx Glass => |s, v| s.paint.glass = Some(v);
    /// With a color, makes the element a plain area of it: no glass, nothing blurred or changed
    /// behind it, no other background. `None` leaves everything as said before this call, so put
    /// it after the glass it replaces. Made for
    /// [`less_transparency`](crate::less_transparency).
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// use mara_ui::less_transparency;
    /// let panel = column()
    ///     .backdrop_blur(16.0)
    ///     .bg(Color::BLACK.with_alpha(0.4))
    ///     .solid_rx(|| less_transparency().then_some(Color::hex(0x1e1f22)));
    /// ```
    Solid: into solid / solid_rx MaybeColor => |s, v| if let Some(color) = v { s.paint.make_solid(color) };
    /// Fade the element by the alpha of a gradient or image, or by a list of [`BgLayer`]s with
    /// their own sizes, places and repetitions. It shows where any of the list does, and
    /// nothing shows outside the box then.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let fade = |angle| linear_gradient(angle, [Color::BLACK, Color::TRANSPARENT]);
    /// let ticket = row().size(120.0).mask([
    ///     // The left half fades in by brightness, the right one is cut into stripes.
    ///     BgLayer::new(linear_gradient(90.0, [Color::BLACK, Color::WHITE]))
    ///         .size(pct(50.0), pct(100.0))
    ///         .place(0.0, 0.0)
    ///         .by_brightness(),
    ///     BgLayer::new(fade(180.0))
    ///         .size(pct(50.0), 8.0)
    ///         .place(pct(100.0), 0.0)
    ///         .repeat_xy(Repeat::Once, Repeat::Tile),
    /// ]);
    /// ```
    Mask: into mask / mask_rx Backgrounds => |s, v| s.paint.set_mask(Some(v));
    /// Cut the element and everything it draws to a shape (circle, ellipse,
    /// inset with radii, polygon, or a function from size to path). A native
    /// child view under a non-rounded path clip is hidden (`placement: None`).
    Clip: into clip / clip_rx ClipShape => |s, v| s.paint.set_clip(if v.is_none() { None } else { Some(v) });

    // Transforms (paint only, layout does not move)

    /// Shift by logical pixels.
    Translate: pair translate / translate_rx (f32, f32) => |s, v| s.paint.translate = Point::new(v.0, v.1);
    /// Shift towards the reading end by logical pixels, leaving the vertical shift as it is.
    TranslateInline: val translate_inline / translate_inline_rx f32 => |s, v| s.paint.translate.x = if s.rtl { -v } else { v };
    /// Scale around the transform origin.
    Scale: val scale / scale_rx f32 => |s, v| s.paint.scale = (v, v);
    /// Separate horizontal and vertical scale.
    ScaleXy: pair scale_xy / scale_xy_rx (f32, f32) => |s, v| s.paint.scale = v;
    /// Rotate clockwise, in degrees.
    Rotate: val rotate / rotate_rx f32 => |s, v| s.paint.rotate = v;
    /// Tilt around the horizontal axis, in degrees.
    RotateX: val rotate_x / rotate_x_rx f32 => |s, v| s.paint.rotate_x = v;
    /// Turn around the vertical axis, in degrees.
    RotateY: val rotate_y / rotate_y_rx f32 => |s, v| s.paint.rotate_y = v;
    /// Shear both axes in degrees, around the transform origin. The first
    /// angle shifts x with y, and the second shifts y with x.
    Skew: pair skew / skew_rx (f32, f32) => |s, v| s.paint.set_skew(v);
    /// A free 2D matrix, in CSS coefficient order. It acts before skew, scale,
    /// rotation and translation, all around the same transform origin.
    Affine: val affine / affine_rx Affine => |s, v| s.paint.set_affine(v);
    /// Camera distance for `rotate_x` and `rotate_y`; smaller looks deeper.
    Perspective: val perspective / perspective_rx f32 => |s, v| s.paint.perspective = v.max(0.0);
    /// Vanishing point in fractions of the element's box. Defaults to the
    /// transform origin. Values outside 0..=1 place it outside the box.
    PerspectiveOrigin: pair perspective_origin / perspective_origin_rx (f32, f32) => |s, v| s.paint.set_perspective_origin(v);
    /// Hides the element and its contents from drawing and pointer hits when
    /// its 3D transform turns their front away from the viewer.
    BackfaceHidden: val backface_hidden / backface_hidden_rx bool => |s, v| s.paint.set_backface_hidden(v);
    /// A 3D transform applied to points before the other transform setters. A new matrix
    /// takes effect at once; use `rotate_x`, `rotate_y` and `perspective` for
    /// tilts that transitions can animate.
    Transform: val transform / transform_rx Transform3d => |s, v| s.paint.transform = Some(v);
    /// The fixed point of transforms, as fractions of the box. Default 0.5, 0.5.
    TransformOrigin: pair transform_origin / transform_origin_rx (f32, f32) => |s, v| s.paint.origin = v;

    /// Shift by this much more, on top of `translate` and of other `add_translate`
    /// calls.
    ///
    /// [`translate`](Self::translate), [`scale`](Self::scale) and
    /// [`rotate`](Self::rotate) say where the element is, and as with every
    /// setter the last call wins. The `add_` calls all count: shifts and turns
    /// are added up, scales multiplied. Transitions move only the former and
    /// leave what is added alone, so an element can glide and shake at once:
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::prelude::*;
    ///
    /// fn alarm(cx: Scope) -> Element {
    ///     let away = cx.signal(false);
    ///     let shake = Keyframes::new(ms(120), [(0.0, -3.0), (1.0, 3.0)])
    ///         .forever()
    ///         .alternate()
    ///         .play();
    ///     row()
    ///         .size(40.0)
    ///         .translate_rx(move || (if away.get() { 200.0 } else { 0.0 }, 0.0))
    ///         .transition(Transition::new([Prop::Transform], ms(600), Ease::OUT))
    ///         .add_translate_rx(move || (shake.get(), 0.0))
    /// }
    /// # let ui = Ui::new(alarm, UiConfig::default());
    /// ```
    AddTranslate: pair add_translate / add_translate_rx (f32, f32) => |s, v| s.paint.add(Point::new(v.0, v.1), 1.0, 0.0);
    /// Scale by this much more, multiplied with `scale` and other `add_scale`
    /// calls. See [`add_translate`](Self::add_translate).
    AddScale: val add_scale / add_scale_rx f32 => |s, v| s.paint.add(Point::ZERO, v, 0.0);
    /// Turn by this many degrees more, on top of `rotate` and other `add_rotate`
    /// calls. See [`add_translate`](Self::add_translate).
    AddRotate: val add_rotate / add_rotate_rx f32 => |s, v| s.paint.add(Point::ZERO, 1.0, v);

    // Motion

    /// Let properties move smoothly to new values. Several calls add up; for
    /// one property the last one wins.
    Transition: val transition / transition_rx Transition => |s, v| s.transitions.push(v);

    // Behavior

    /// Which finger drags scroll the content around the element instead of
    /// going to it. See [`TouchAction`].
    TouchAction: val touch_action / touch_action_rx TouchAction => |s, v| s.touch_action = Some(v);
    /// Mouse cursor over the element.
    Cursor: val cursor / cursor_rx CursorIcon => |s, v| s.cursor = Some(v);
    /// Hidden elements keep their space but are not drawn or clickable.
    Visible: val visible / visible_rx bool => |s, v| s.visible = Some(v);
    /// Whether the pointer can hit this element. Inherited.
    PointerEvents: val pointer_events / pointer_events_rx bool => |s, v| s.pointer_events = Some(v);
    /// Disabled elements ignore input. Inherited.
    Disabled: val disabled / disabled_rx bool => |s, v| s.disabled = v;
    /// Whether Tab and clicks can focus the element. Clickable elements are by default.
    Focusable: val focusable / focusable_rx bool => |s, v| s.focusable = Some(v);
    /// Whether Tab stops here. `false` keeps a focusable element out of the Tab
    /// order while clicks, arrow keys and focus handles still reach it, as in a
    /// list where only one row is a stop.
    TabStop: val tab_stop / tab_stop_rx bool => |s, v| s.tab_stop = Some(v);

    // Selection

    /// Whether a drag can select the text in here. Inherited, and off until
    /// set, usually with [`selectable`](Self::selectable).
    UserSelect: val user_select / user_select_rx bool => |s, v| s.selectable = Some(v);
    /// The highlight behind selected text. Inherited.
    SelectionColor: val selection_color / selection_color_rx Color => |s, v| s.look.selection_color = Some(v);
    /// Text color used inside a selection when the text's own color falls below 4.5:1 on it. Inherited.
    SelectionText: val selection_text / selection_text_rx Color => |s, v| s.look.selection_text = Some(v);
    /// What copying puts on the clipboard for this element instead of the text
    /// inside, such as `:smile:` for a drawn emoji. It is selected as a whole,
    /// and only takes effect where the element is selectable.
    CopyText: into copy_text / copy_text_rx SharedStr => |s, v| s.meta.copy_text = Some(v);

    // Semantics

    /// Name used by tests to find the element.
    TestId: into test_id / test_id_rx SharedStr => |s, v| s.meta.test_id = Some(v);
    /// What this element is recognized by when it is built again, so that it
    /// keeps the keyboard focus it had, for example through a `dynamic` rebuild
    /// after Enter. `test_id` serves where no key is set. It has to be unique
    /// inside whatever is rebuilt.
    FocusKey: into focus_key / focus_key_rx SharedStr => |s, v| s.meta.focus_key = Some(v);
    /// Accessibility role.
    Role: val role / role_rx Role => |s, v| s.meta.role = Some(v);
    /// Accessible name, when the visible text is not enough.
    AriaLabel: into aria_label / aria_label_rx SharedStr => |s, v| s.meta.label = Some(v);
    /// Accessible value, such as a slider position.
    AriaValue: into aria_value / aria_value_rx SharedStr => |s, v| s.meta.value = Some(v);
    /// The numbers that go with a role: table size and position, sort
    /// direction, or the range of a separator or spin button.
    AriaDetail: into aria_detail / aria_detail_rx SharedDetail => |s, v| s.meta.detail = Some(v);
    /// Holds a secret, such as a password: the accessibility tree withholds its
    /// value and the text inside.
    AriaSecret: val aria_secret / aria_secret_rx bool => |s, v| s.meta.secret = v;
    /// Marks a text input as multiline for assistive technology.
    AriaMultiline: val aria_multiline / aria_multiline_rx bool => |s, v| s.meta.multiline = v;
    /// Caret or selection range `(anchor, focus)` in UTF-8 byte offsets.
    AriaSelection: val aria_selection / aria_selection_rx OptSelection => |s, v| s.meta.selection = v;
    /// Marks an option or item as selected/active for assistive technology.
    AriaSelected: val aria_selected / aria_selected_rx bool => |s, v| s.meta.selected = v;
    /// Associates a control (such as a composer field) with an owned popup (such as suggestions).
    AriaControls: val aria_controls / aria_controls_rx OptNodeId => |s, v| s.meta.controls = v;
    /// Marks the active option inside a list box or controlled popup.
    AriaActiveDescendant: val aria_active_descendant / aria_active_descendant_rx OptNodeId => |s, v| s.meta.active_descendant = v;
    /// Marks misspelled byte ranges `(start, end)` inside the control's accessible value.
    AriaInvalidRanges: val aria_invalid_ranges / aria_invalid_ranges_rx ByteRanges => |s, v| s.meta.invalid_ranges = v;
}

fn direction(current: ts::FlexDirection, reverse: bool) -> ts::FlexDirection {
    use ts::FlexDirection as D;
    match (current, reverse) {
        (D::Row | D::RowReverse, false) => D::Row,
        (D::Row | D::RowReverse, true) => D::RowReverse,
        (D::Column | D::ColumnReverse, false) => D::Column,
        (D::Column | D::ColumnReverse, true) => D::ColumnReverse,
    }
}
