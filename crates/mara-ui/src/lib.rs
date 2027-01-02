//! Mara's UI layer: elements, the retained node tree, style, layout, painting
//! and input. It draws into a [`mara_scene::Scene`] and knows nothing about
//! windows or renderers.
//!
//! A view is a plain function that returns an [`Element`]. It runs once; later
//! changes reach the tree through signals.
//!
//! ```
//! use mara_reactive::Scope;
//! use mara_ui::prelude::*;
//!
//! fn counter(cx: Scope) -> Element {
//!     let count = cx.signal(0);
//!     column()
//!         .padding(16.0)
//!         .gap(8.0)
//!         .child(text_rx(move || format!("Count: {}", count.get())).font_size(24.0))
//!         .child(
//!             row()
//!                 .padding((8.0, 12.0))
//!                 .radius(8.0)
//!                 .bg(Color::hex(0x2563eb))
//!                 .color(Color::WHITE)
//!                 .hover(|s| s.bg(Color::hex(0x1d4ed8)))
//!                 .on_click(move || count.update(|c| *c += 1))
//!                 .child("Increment"),
//!         )
//! }
//!
//! let ui = Ui::new(counter, UiConfig::default());
//! assert!(ui.find_text("Count: 0").is_some());
//! ```

mod access;
mod anim;
mod bounds;
mod cells;
mod container;
#[cfg(feature = "effects")]
mod effect;
#[cfg(feature = "effects")]
pub mod effects;
mod element;
mod events;
#[cfg(feature = "export")]
pub mod export;
mod file_drop;
mod focus_restore;
mod fonts;
mod host;
mod input;
mod inspect;
mod layout;
mod leaf;
mod list;
#[cfg(feature = "native-view")]
mod native_view;
mod overlay;
mod paint;
#[cfg(feature = "pdf")]
pub mod pdf;
mod port;
mod query;
mod safe_area;
mod scroll;
mod selection;
mod sizing;
mod sticky;
mod style;
mod text;
mod tree;
mod ui;
mod units;
mod views;
mod virtual_list;

pub use access::{AccessAction, AccessNode, AccessRole, AccessScroll, AccessState, AccessTree};
pub use anim::{
    Animatable, Animated, Ease, Keyframes, Playback, PlaybackExt, Prop, Route, Spring, Timing,
    Transition, animated, ms,
};
pub use bounds::BoundsRef;
pub use cells::{cell_row, cell_table, header_row};
pub use container::{by_size, by_width};
#[cfg(feature = "effects")]
pub use effect::{Effect, EffectValue};
pub use element::{Element, Interactive, IntoElement};
pub use events::{Event, FocusExt, FocusHandle};
pub use fonts::font_families;
pub use inspect::{NodeInspect, NodeKindInfo, TextLayoutInfo, TextLineInfo};
pub use leaf::{Leaf, LeafCx, leaf};
pub use list::{ListExt, ListSignal};
#[cfg(feature = "effects")]
pub use mara_scene::effect::{EffectImage, EffectPixel};
pub use mara_scene::host::{AccessDetail, AccessSort};
pub use overlay::{NodeRef, Overlay, OverlayExt, OverlayHandle, Placement, overlay, popover};
pub use paint::{
    DrawGroup, DrawImage, DrawText, Fill, Painter, PathText, PathTextSide, Pattern, TextSide,
    TextSize, text_on_path,
};
#[cfg(feature = "3d")]
pub use port::graphics_card;
pub use port::{
    accent_color, copy_to_clipboard, focus, high_contrast, less_transparency, reduced_motion,
    set_direction, set_reduced_motion, set_zoom, text_scale,
};
pub use safe_area::{keyboard_area, safe_area};
pub use scroll::{ScrollExt, ScrollHandle, ScrollInfo, ScrollbarStyle, Snap, SnapAlign};
pub use sizing::{Sizing, fit_content, max_content, min_content};
pub use style::{
    Background, Backgrounds, BgLayer, BorderColors, BorderStyle, BoxArea, ClipShape, CornerShape,
    CornerShapes, Filters, Frame, GapLine, Gradient, HueArc, ImageFit, Outline, OvalCorners,
    RadialExtent, Repeat, Role, Shadow, Shadows, SideRadius, StateStyle, Stops, StyleParts, Styled,
    TextStroke, TouchAction, conic_gradient, linear_gradient, radial_gradient, weight,
};
pub use text::{
    BoxAlign, DecorationStyle, Direction, EmojiPresentation, EmphasisMark, FeatureSettings,
    FontPalette, FontSizeAdjust, HangingPunctuation, Hyphenator, InlineBox, LineBreaks, LineHeight,
    RichText, Ruby, RubyPosition, Span, SpanStyle, TextAlign, TextBaseline, TextCase, TextColumns,
    TextDecoration, TextEmphasis, TextEnding, TextFit, TextIndent, TextOptions, TextStyle,
    TextTrim, TextWrap, VariationSettings, WrapStyle, find_in_text, without_soft_hyphens,
};
pub use tree::NodeId;
pub use ui::{Ui, UiConfig, UiStats};
pub use units::{
    Align, Edges, GridAreas, GridSpan, Justify, Length, Overflow, Position, TrackSize, Tracks,
    track_between, track_up_to,
};
pub use units::{auto, fr, grid_span, pct, px};
pub use views::*;
pub use virtual_list::{RowAlign, RowsInView, virtual_list};

#[cfg(unix)]
pub use mara_scene::DmaBufPlane;
pub use mara_scene::{
    BlendMode, ColorMatrix, ColorRange, Cursor, CursorPicture, FillRule, Filter, Glass, Image,
    ImageId, LineCap, LineJoin, Path, RgbaMatrix, SharedFormat, SharedHandle, SharedSync,
    SharedTexture, Stroke, VideoColor, VideoError, VideoFrame, VideoPixels, VideoPlane,
    VideoRotation, VideoSource, VideoStats,
};
pub use mara_types::{
    Affine, ClipboardImage, Color, Corners, CursorIcon, DataDropEvent, DragData, DragRequest,
    DragResult, FileDropEvent, ImeEvent, Key, KeyCode, KeyEvent, Modifiers, Point, PointerButton,
    PointerType, Rect, SharedStr, Size, Transform3d, WheelDelta,
};

/// Everything a view function usually needs.
pub mod prelude {
    pub use crate::BoundsRef;
    pub use crate::TextStroke;
    pub use crate::font_families;
    pub use crate::{
        Affine, DrawGroup, DrawImage, DrawText, PathText, PathTextSide, Pattern, TextSide,
        text_on_path,
    };
    pub use crate::{
        Align, Background, BlendMode, BorderStyle, ClipShape, ClipboardImage, Color, Corners,
        CursorIcon, DataDropEvent, DragData, DragRequest, DragResult, Edges, Element, Event,
        FileDropEvent, FillRule, Filter, Glass, HueArc, Image, ImageFit, ImageId, ImeEvent,
        Interactive, IntoElement, Justify, Key, KeyCode, KeyEvent, Length, LineHeight, Modifiers,
        NodeId, Overflow, Point, PointerButton, PointerType, Position, RadialExtent, Rect, Role,
        Shadow, Shadows, SharedStr, Size, StateStyle, Styled, TextAlign, TouchAction, Tracks,
        Transform3d, Ui, UiConfig, WheelDelta, auto, canvas, column, conic_gradient, divider,
        dynamic, each, fr, grid, grid_span, image, image_rx, inline, linear_gradient, path, pct,
        px, radial_gradient, rich_text, rich_text_rx, row, show, show_else, spacer, span, stack,
        svg_path, text, text_rx, video, video_rx, weight,
    };
    pub use crate::{
        Animated, Ease, FocusExt, FocusHandle, Keyframes, Playback, PlaybackExt, Prop, Route,
        Spring, Timing, Transition, animated, ms,
    };
    pub use crate::{
        Backgrounds, BgLayer, BoxArea, CornerShape, Frame, GapLine, Outline, OvalCorners, Repeat,
    };
    pub use crate::{
        DecorationStyle, Direction, EmojiPresentation, EmphasisMark, FeatureSettings, FontPalette,
        FontSizeAdjust, HangingPunctuation, Hyphenator, RichText, Ruby, RubyPosition, Span,
        SpanStyle, TextBaseline, TextCase, TextDecoration, TextIndent, TextOptions, TextStyle,
        TextWrap, VariationSettings, WrapStyle,
    };
    pub use crate::{Filters, RgbaMatrix};
    pub use crate::{GridAreas, cell_row, cell_table, header_row, track_between, track_up_to};
    pub use crate::{
        InlineAlign, LineBreaks, TextColumns, TextEmphasis, TextEnding, TextFit, TextTrim,
        fade_out, find_in_text,
    };
    pub use crate::{Leaf, LeafCx, leaf};
    pub use crate::{LineCap, LineJoin, Painter, Path, Stroke};
    pub use crate::{ListExt, ListSignal};
    pub use crate::{NodeRef, Overlay, OverlayExt, OverlayHandle, Placement, overlay, popover};
    pub use crate::{
        RowAlign, RowsInView, ScrollExt, ScrollHandle, ScrollInfo, ScrollbarStyle, Snap, SnapAlign,
        virtual_list,
    };
    pub use crate::{Sizing, fit_content, max_content, min_content};
    pub use crate::{VideoFrame, VideoPlane, VideoSource};
    pub use crate::{by_size, by_width};
    pub use mara_reactive::{
        Memo, Reactive, Scope, Signal, SignalSender, TimerHandle, batch, channel, effect, memo,
        on_cleanup, oneshot, provide_context, signal, sleep, spawn, untrack, use_context,
        with_owner,
    };
}
