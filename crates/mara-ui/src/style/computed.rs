//! The result of applying an element's properties: what layout and paint read.

use super::backgrounds::{Backgrounds, BgLayer, Paints};
use super::clip::ClipShape;
use super::edges::{BorderStyle, Decor, GapLine, Outline, OvalCorners};
use super::frame::FrameParts;
use super::shared::Shared;
use super::types::{Background, Filters, Role, Shadows, TextStroke, TouchAction};
use crate::anim::Transition;
#[cfg(feature = "effects")]
use crate::effect::{Effect, EffectSlot};
use crate::layout::Ranges;
use crate::paint::Contour;
use crate::scroll::{ScrollbarStyle, Snap, SnapAlign};
use crate::sizing::Held;
use crate::sticky::Sticky;
use crate::text::{Direction, LineHeight, TextAlign, TextStyle, TextWrap, WrapStyle};
use crate::tree::NodeId;
use mara_scene::{BlendMode, Cursor, Glass};
use mara_text::TextOptions;
use mara_types::{Affine, Color, Corners, Point, Rect, SharedStr, Transform3d};
use std::rc::Rc;

/// Properties of one node after states are applied.
#[derive(Clone, Debug)]
pub(crate) struct Computed {
    pub layout: Shared<taffy::Style>,
    pub paint: Shared<PaintStyle>,
    pub text: Shared<TextProps>,
    pub visible: Option<bool>,
    pub pointer_events: Option<bool>,
    pub disabled: bool,
    pub focusable: Option<bool>,
    pub tab_stop: Option<bool>,
    pub cursor: Option<Cursor>,
    pub touch_action: Option<TouchAction>,
    pub selectable: Option<bool>,
    /// The direction set here, resolved once the style is complete.
    pub direction: Option<Direction>,
    /// Whether it is laid out right to left, for properties that name a start or an end.
    pub rtl: bool,
    pub look: Shared<Look>,
    pub meta: Shared<Meta>,
    pub transitions: Shared<Vec<Transition>>,
}

thread_local! {
    static UNSET: Computed = Computed {
        layout: Shared::new(taffy::Style {
            position: taffy::Position::Relative,
            ..taffy::Style::DEFAULT
        }),
        paint: Shared::new(PaintStyle::default()),
        text: Shared::default(),
        visible: None,
        pointer_events: None,
        disabled: false,
        focusable: None,
        tab_stop: None,
        cursor: None,
        touch_action: None,
        selectable: None,
        direction: None,
        rtl: false,
        look: Shared::default(),
        meta: Shared::default(),
        transitions: Shared::default(),
    };
}

impl Default for Computed {
    fn default() -> Self {
        UNSET.with(Clone::clone)
    }
}

/// Paint properties set on few elements, boxed so common styles stay smaller.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RarePaint {
    pub mask: Option<Backgrounds>,
    /// None unless it cuts something.
    pub clip: ClipShape,
    pub sticky: Option<Sticky>,
    extra_transform: Option<Box<ExtraTransform>>,
    /// Sizes held between two others, which the layout style has no room for.
    pub ranges: Option<Box<Ranges>>,
    pub scroll: Option<Box<ScrollPaint>>,
    pub decor: Option<Box<Decor>>,
    hide_backface: bool,
    isolate: bool,
    /// Where it stands among its siblings, 0 for its place in the code.
    order: i32,
}

/// What only some scroll containers and their items say about themselves.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScrollPaint {
    /// How the scrollbars look, unless as usual.
    pub bar: Option<Rc<ScrollbarStyle>>,
    /// Room is kept free for the scrollbars.
    pub gutter: bool,
    /// Scrolling that has reached its end here does not go on outside.
    pub contain: bool,
    /// Its content can be pulled past its end.
    pub bounce: bool,
    pub snap: Option<Snap>,
    /// This one is about an item of a container that snaps.
    pub snap_to: Option<SnapAlign>,
}

impl ScrollPaint {
    const DEFAULT: Self = Self {
        bar: None,
        gutter: false,
        contain: false,
        bounce: false,
        snap: None,
        snap_to: None,
    };
}

/// What the `add_*` setters have put on top of the element's own transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Added {
    pub translate: Point,
    pub scale: f32,
    pub rotate: f32,
}

impl Added {
    const NONE: Added = Added {
        translate: Point::ZERO,
        scale: 1.0,
        rotate: 0.0,
    };
}

/// Optional transforms that share storage with the additive setters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ExtraTransform {
    pub added: Added,
    pub skew: (f32, f32),
    pub affine: Affine,
    pub perspective_origin: Option<(f32, f32)>,
}

impl ExtraTransform {
    fn moves(&self) -> bool {
        self.added != Added::NONE || self.skew != (0.0, 0.0) || self.affine != Affine::IDENTITY
    }
}

impl Default for Added {
    fn default() -> Self {
        Self::NONE
    }
}

/// Everything that changes pixels but not sizes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PaintStyle {
    pub bg: Option<Background>,
    pub radius: Corners,
    pub smoothing: f32,
    /// Sides without a color use the text color.
    pub border_colors: [Option<Color>; 4],
    pub border_style: BorderStyle,
    pub shadows: Shadows,
    pub opacity: f32,
    pub blend: BlendMode,
    pub filters: Filters,
    pub backdrop_filters: Filters,
    pub backdrop_blur: f32,
    pub glass: Option<Glass>,
    pub rare: Option<Box<RarePaint>>,
    pub translate: Point,
    pub scale: (f32, f32),
    /// Degrees, clockwise.
    pub rotate: f32,
    /// Degrees around the horizontal and vertical axes.
    pub rotate_x: f32,
    pub rotate_y: f32,
    /// Camera distance for the 3D rotations; zero means none.
    pub perspective: f32,
    pub transform: Option<Transform3d>,
    /// Fractions of the box.
    pub origin: (f32, f32),
    pub z_index: Option<i32>,
    pub scrollbar: bool,
    pub stick_to_end: bool,
}

impl Default for PaintStyle {
    fn default() -> Self {
        Self {
            bg: None,
            radius: Corners::ZERO,
            smoothing: 0.0,
            border_colors: [None; 4],
            border_style: BorderStyle::Solid,
            shadows: Shadows::default(),
            opacity: 1.0,
            blend: BlendMode::Normal,
            filters: Filters::default(),
            backdrop_filters: Filters::default(),
            backdrop_blur: 0.0,
            glass: None,
            rare: None,
            translate: Point::ZERO,
            scale: (1.0, 1.0),
            rotate: 0.0,
            rotate_x: 0.0,
            rotate_y: 0.0,
            perspective: 0.0,
            transform: None,
            origin: (0.5, 0.5),
            z_index: None,
            scrollbar: true,
            stick_to_end: false,
        }
    }
}

impl Computed {
    pub fn set_scroll(&mut self, set: impl FnOnce(&mut ScrollPaint)) {
        let before = self.paint.scroll();
        let mut scroll = before.clone();
        set(&mut scroll);
        if scroll == *before {
            return;
        }
        let scroll = (scroll != ScrollPaint::DEFAULT).then(|| Box::new(scroll));
        let paint = &mut *self.paint;
        paint.rare.get_or_insert_with(Box::default).scroll = scroll;
        paint.drop_unused_rare();
        self.keep_scrollbar_room();
    }

    /// Tells layout how much room to leave beside the content.
    pub fn keep_scrollbar_room(&mut self) {
        let paint = &self.paint;
        let room = match paint.scrollbar && paint.scroll().gutter {
            true => paint.scrollbar_style().room(),
            false => 0.0,
        };
        if self.layout.scrollbar_width != room {
            self.layout.scrollbar_width = room;
        }
    }
}

impl PaintStyle {
    pub fn has_transform(&self) -> bool {
        self.translate != Point::ZERO
            || self.scale != (1.0, 1.0)
            || self.rotate != 0.0
            || self.rotate_x != 0.0
            || self.rotate_y != 0.0
            || self.transform.is_some()
            || self
                .rare
                .as_ref()
                .and_then(|r| r.extra_transform.as_deref())
                .is_some_and(|extra| extra.moves())
    }

    pub fn extra_transform(&self) -> ExtraTransform {
        self.rare
            .as_ref()
            .and_then(|r| r.extra_transform.as_deref())
            .copied()
            .unwrap_or_default()
    }

    fn set_extra_transform(&mut self, extra: ExtraTransform) {
        if extra != ExtraTransform::default() {
            **self
                .rare
                .get_or_insert_with(Box::default)
                .extra_transform
                .get_or_insert_with(Box::default) = extra;
        } else if let Some(rare) = &mut self.rare {
            rare.extra_transform = None;
            self.drop_unused_rare();
        }
    }

    pub fn set_skew(&mut self, skew: (f32, f32)) {
        let mut extra = self.extra_transform();
        extra.skew = skew;
        self.set_extra_transform(extra);
    }

    pub fn set_affine(&mut self, affine: Affine) {
        let mut extra = self.extra_transform();
        extra.affine = affine;
        self.set_extra_transform(extra);
    }

    pub fn perspective_origin(&self) -> (f32, f32) {
        self.extra_transform()
            .perspective_origin
            .unwrap_or(self.origin)
    }

    pub fn set_perspective_origin(&mut self, origin: (f32, f32)) {
        let mut extra = self.extra_transform();
        extra.perspective_origin = Some(origin);
        self.set_extra_transform(extra);
    }

    /// Puts more on top of what earlier calls have added.
    pub fn add(&mut self, translate: Point, scale: f32, rotate: f32) {
        let mut extra = self.extra_transform();
        extra.added.translate.x += translate.x;
        extra.added.translate.y += translate.y;
        extra.added.scale *= scale;
        extra.added.rotate += rotate;
        self.set_extra_transform(extra);
    }

    pub fn backface_hidden(&self) -> bool {
        self.rare.as_ref().is_some_and(|r| r.hide_backface)
    }

    pub fn set_backface_hidden(&mut self, hidden: bool) {
        if hidden || self.rare.is_some() {
            self.rare.get_or_insert_with(Box::default).hide_backface = hidden;
            self.drop_unused_rare();
        }
    }

    pub fn isolated(&self) -> bool {
        self.rare.as_ref().is_some_and(|r| r.isolate)
    }

    pub fn set_isolated(&mut self, isolated: bool) {
        if isolated || self.rare.is_some() {
            self.rare.get_or_insert_with(Box::default).isolate = isolated;
            self.drop_unused_rare();
        }
    }

    pub fn order(&self) -> i32 {
        self.rare.as_ref().map_or(0, |r| r.order)
    }

    pub fn set_order(&mut self, order: i32) {
        if order != 0 || self.rare.is_some() {
            self.rare.get_or_insert_with(Box::default).order = order;
            self.drop_unused_rare();
        }
    }

    #[cfg(feature = "effects")]
    pub fn effect(&self, slot: EffectSlot) -> Option<&Effect> {
        self.decor()?.effects.as_ref()?.get(slot)
    }

    #[cfg(feature = "effects")]
    pub fn set_effect(&mut self, slot: EffectSlot, effect: Option<Effect>) {
        if effect.is_some() || self.effect(slot).is_some() {
            self.set_decor(|decor| {
                let effects = decor.effects.get_or_insert_default();
                effects.set(slot, effect);
                if **effects == crate::effect::Effects::default() {
                    decor.effects = None;
                }
            });
        }
    }

    /// Replaces the background and whatever shows or changes what is behind.
    pub fn make_solid(&mut self, color: Color) {
        self.set_background(color.into());
        self.backdrop_blur = 0.0;
        self.backdrop_filters = Filters::default();
        self.glass = None;
        #[cfg(feature = "effects")]
        self.set_effect(EffectSlot::Behind, None);
    }

    pub fn has_backdrop(&self) -> bool {
        #[cfg(feature = "effects")]
        if self.effect(EffectSlot::Behind).is_some() {
            return true;
        }
        self.backdrop_blur > 0.0 || !self.backdrop_filters.0.is_empty() || self.glass.is_some()
    }

    pub fn mask(&self) -> Option<&Backgrounds> {
        self.rare.as_ref().and_then(|r| r.mask.as_ref())
    }

    /// The masks, if there are several or one does not simply fade the box.
    pub fn mask_layers(&self) -> Option<&[BgLayer]> {
        match &self.mask()?.0 {
            Paints::One(_) => None,
            Paints::Many(layers) => Some(layers),
        }
    }

    pub fn clip(&self) -> Option<&ClipShape> {
        let clip = &self.rare.as_ref()?.clip;
        (!clip.is_none()).then_some(clip)
    }

    pub fn sticky(&self) -> Option<Sticky> {
        self.rare.as_ref().and_then(|r| r.sticky)
    }

    pub fn scrollbar_style(&self) -> &ScrollbarStyle {
        let own = self.scroll().bar.as_deref();
        own.unwrap_or(&ScrollbarStyle::DEFAULT)
    }

    pub fn scroll(&self) -> &ScrollPaint {
        let own = self.rare.as_ref().and_then(|r| r.scroll.as_deref());
        own.unwrap_or(&ScrollPaint::DEFAULT)
    }

    /// The ranges of the width, the height and their bounds.
    pub fn ranges(&self) -> Option<&Ranges> {
        self.rare.as_ref()?.ranges.as_deref()
    }

    /// The range of one of them.
    pub fn range(&self, property: usize) -> Option<Held> {
        self.ranges()?[property]
    }

    pub fn set_range(&mut self, property: usize, range: Held) {
        let rare = self.rare.get_or_insert_with(Box::default);
        rare.ranges.get_or_insert_default()[property] = Some(range);
    }

    pub fn decor(&self) -> Option<&Decor> {
        self.rare.as_ref()?.decor.as_deref()
    }

    pub fn outline(&self) -> Option<&Outline> {
        self.decor()?.outline.as_ref()
    }

    pub fn oval(&self) -> Option<&OvalCorners> {
        self.decor()?.oval.as_ref()
    }

    /// The outline of the box, given in pixels `scale` times as fine as logical ones.
    pub fn contour(&self, rect: Rect, scale: f32) -> Contour {
        self.odd_contour(rect, scale).unwrap_or_else(|| {
            let radii = crate::paint::scale_corners(self.radius, scale);
            Contour::round(rect, radii, self.smoothing)
        })
    }

    /// The same if the corners are others than the renderers know.
    pub fn odd_contour(&self, rect: Rect, scale: f32) -> Option<Contour> {
        let decor = self.decor()?;
        let bends = decor
            .bends
            .filter(|_| decor.oval.is_some() || self.radius != Corners::ZERO);
        let contour = match &decor.oval {
            Some(oval) => oval.contour(rect, self.smoothing, scale),
            None => {
                bends?;
                let radii = crate::paint::scale_corners(self.radius, scale);
                Contour::round(rect, radii, self.smoothing)
            }
        };
        Some(bends.map_or(contour, |bends| contour.bent(bends)))
    }

    /// Whether a corner has another shape than round, so that it cannot be told with radii.
    pub fn is_bent(&self) -> bool {
        self.decor().is_some_and(|decor| decor.bends.is_some())
    }

    pub fn border_fill(&self) -> Option<&Background> {
        self.decor()?.border_fill.as_ref()
    }

    pub fn frame(&self) -> Option<&FrameParts> {
        Some(self.decor()?.frame.as_ref()?.get())
    }

    /// The lines between rows and between columns, if there are any.
    pub fn gap_lines(&self) -> Option<[Option<GapLine>; 2]> {
        let lines = self.decor()?.gap_lines;
        (lines != [None; 2]).then_some(lines)
    }

    pub fn dash_offset(&self) -> Option<f32> {
        self.decor()?.dash_offset
    }

    pub fn layers(&self) -> Option<&[BgLayer]> {
        self.decor()?.layers.as_deref()
    }

    pub fn set_background(&mut self, paint: Backgrounds) {
        let layers = match paint.0 {
            Paints::One(paint) => {
                self.bg = Some(paint);
                None
            }
            Paints::Many(layers) => {
                self.bg = None;
                (!layers.is_empty()).then_some(layers)
            }
        };
        if layers.is_some() || self.layers().is_some() {
            self.set_decor(|decor| decor.layers = layers);
        }
    }

    pub fn set_decor(&mut self, set: impl FnOnce(&mut Decor)) {
        let mut decor = self.decor().cloned().unwrap_or_default();
        set(&mut decor);
        let decor = (decor != Decor::default()).then(|| Box::new(decor));
        if decor.is_some() || self.rare.is_some() {
            self.rare.get_or_insert_with(Box::default).decor = decor;
            self.drop_unused_rare();
        }
    }

    pub fn set_mask(&mut self, mask: Option<Backgrounds>) {
        // An empty list is no mask.
        let mask = mask.filter(|m| !matches!(&m.0, Paints::Many(list) if list.is_empty()));
        if mask.is_some() || self.rare.is_some() {
            self.rare.get_or_insert_with(Box::default).mask = mask;
            self.drop_unused_rare();
        }
    }

    pub fn set_clip(&mut self, clip: Option<ClipShape>) {
        if clip.is_some() || self.rare.is_some() {
            self.rare.get_or_insert_with(Box::default).clip = clip.unwrap_or_default();
            self.drop_unused_rare();
        }
    }

    /// Sets the inset of one edge: top, right, bottom, left. A value that is not
    /// finite clears it.
    pub fn set_sticky(&mut self, edge: usize, value: f32) {
        let value = value.is_finite().then_some(value);
        if value.is_some() || self.rare.is_some() {
            let rare = self.rare.get_or_insert_with(Box::default);
            let mut sticky = rare.sticky.unwrap_or_default();
            sticky.0[edge] = value;
            rare.sticky = (sticky != Sticky::default()).then_some(sticky);
            self.drop_unused_rare();
        }
    }

    fn drop_unused_rare(&mut self) {
        if self.rare.as_deref() == Some(&RarePaint::default()) {
            self.rare = None;
        }
    }
}

/// Text properties set on this node. Unset ones are inherited.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TextProps {
    pub color: Option<Color>,
    pub size: Option<f32>,
    pub weight: Option<u16>,
    pub family: Option<SharedStr>,
    pub italic: Option<bool>,
    pub line_height: Option<LineHeight>,
    pub letter_spacing: Option<f32>,
    pub align: Option<TextAlign>,
    pub wrap: Option<bool>,
    pub wrap_style: Option<WrapStyle>,
    pub tabular_nums: Option<bool>,
    pub max_lines: Option<u32>,
    pub ellipsis: Option<bool>,
    pub options: Option<std::sync::Arc<TextOptions>>,
}

/// Inherited properties that few elements set, kept apart so that the others share one.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub selection_color: Option<Color>,
    pub selection_text: Option<Color>,
    pub fill: Option<Background>,
    pub stroke: Option<TextStroke>,
    pub shadows: Option<Shadows>,
}

impl Look {
    fn is_unset(&self) -> bool {
        self.selection_color.is_none()
            && self.selection_text.is_none()
            && self.fill.is_none()
            && self.stroke.is_none()
            && self.shadows.is_none()
    }

    pub fn selection_color(&self) -> Color {
        self.selection_color
            .unwrap_or(Color::rgba8(0x25, 0x63, 0xeb, 0x4c))
    }

    pub fn selection_text(&self) -> Color {
        self.selection_text.unwrap_or(Color::hex(0x111827))
    }

    /// Whether text has to be painted in any other way than with its color.
    pub fn styles_text(&self) -> bool {
        self.fill.is_some() || self.stroke.is_some() || self.shadows.is_some()
    }

    /// What the children of an element with `own` see, under `parent`. A color of its
    /// own takes an inherited fill away.
    fn extend(parent: &Shared<Look>, own: &Look, own_color: bool) -> Shared<Look> {
        if own.is_unset() && !(own_color && parent.fill.is_some()) {
            return parent.clone();
        }
        Shared::new(Look {
            selection_color: own.selection_color.or(parent.selection_color),
            selection_text: own.selection_text.or(parent.selection_text),
            fill: own
                .fill
                .clone()
                .or_else(|| if own_color { None } else { parent.fill.clone() }),
            stroke: own.stroke.clone().or_else(|| parent.stroke.clone()),
            shadows: own.shadows.clone().or_else(|| parent.shadows.clone()),
        })
    }
}

/// Values a node passes on to its children.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Inherited {
    pub text: TextStyle,
    pub visible: bool,
    pub pointer_events: bool,
    pub disabled: bool,
    pub cursor: Option<Cursor>,
    pub selectable: bool,
    pub look: Shared<Look>,
}

impl Default for Inherited {
    fn default() -> Self {
        Self {
            text: TextStyle::default(),
            visible: true,
            pointer_events: true,
            disabled: false,
            cursor: None,
            selectable: false,
            look: Shared::default(),
        }
    }
}

impl Inherited {
    /// What the children of a node with these properties see. A node that sets
    /// none of them shares its parent's values.
    pub fn extend(self: &Rc<Self>, own: &Computed) -> Rc<Inherited> {
        if *own.text == TextProps::default()
            && own.visible.is_none()
            && own.pointer_events.is_none()
            && !own.disabled
            && own.cursor.is_none()
            && own.selectable.is_none()
            && own.direction.is_none()
            && own.look.is_unset()
        {
            return self.clone();
        }
        let t = &own.text;
        let parent = &self.text;
        let text = TextStyle {
            family: t.family.clone().unwrap_or_else(|| parent.family.clone()),
            size: t.size.unwrap_or(parent.size),
            weight: t.weight.unwrap_or(parent.weight),
            italic: t.italic.unwrap_or(parent.italic),
            line_height: t.line_height.unwrap_or(parent.line_height),
            letter_spacing: t.letter_spacing.unwrap_or(parent.letter_spacing),
            color: t.color.unwrap_or(parent.color),
            align: t.align.unwrap_or(parent.align),
            direction: own.direction.unwrap_or(parent.direction),
            wrap: t.wrap.map_or(parent.wrap, |wrap| {
                if wrap {
                    TextWrap::Wrap
                } else {
                    TextWrap::NoWrap
                }
            }),
            wrap_style: t.wrap_style.unwrap_or(parent.wrap_style),
            tabular_nums: t.tabular_nums.unwrap_or(parent.tabular_nums),
            max_lines: t.max_lines.or(parent.max_lines),
            ellipsis: t.ellipsis.unwrap_or(parent.ellipsis),
            options: TextOptions::inherit(&parent.options, &t.options),
        };
        Rc::new(Inherited {
            text,
            visible: own.visible.unwrap_or(self.visible),
            pointer_events: own.pointer_events.unwrap_or(self.pointer_events),
            disabled: self.disabled || own.disabled,
            cursor: own.cursor.clone().or_else(|| self.cursor.clone()),
            selectable: own.selectable.unwrap_or(self.selectable),
            look: Look::extend(&self.look, &own.look, t.color.is_some()),
        })
    }
}

/// Names and roles for tests and assistive technology.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Meta {
    pub test_id: Option<SharedStr>,
    /// What a rebuilt element is recognized by, over its `test_id`.
    pub focus_key: Option<SharedStr>,
    pub role: Option<Role>,
    pub label: Option<SharedStr>,
    pub value: Option<SharedStr>,
    pub secret: bool,
    /// Whether an editable control accepts multiple lines.
    pub multiline: bool,
    /// Whether an option/item is currently highlighted or selected.
    pub selected: bool,
    /// Caret/selection byte offsets `(anchor, focus)` for assistive technology.
    pub selection: Option<(usize, usize)>,
    /// Owned/controlled element (such as an autocomplete popup list box).
    pub controls: Option<NodeId>,
    /// Active descendant option within a list box or owned popup.
    pub active_descendant: Option<NodeId>,
    /// Misspelled byte ranges `(start, end)` within `value`.
    pub invalid_ranges: Vec<(usize, usize)>,
    /// What is copied for the whole element, when it is selected.
    pub copy_text: Option<SharedStr>,
    /// Table positions, sort direction and numeric range.
    pub detail: Option<std::sync::Arc<mara_scene::host::AccessDetail>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rare_paint_keeps_common_style_small() {
        eprintln!(
            "sizes: Node={} Computed={} PaintStyle={} Setting={} RarePaint={}",
            std::mem::size_of::<crate::tree::Node>(),
            std::mem::size_of::<Computed>(),
            std::mem::size_of::<PaintStyle>(),
            std::mem::size_of::<crate::style::Setting>(),
            std::mem::size_of::<RarePaint>(),
        );
        assert_eq!(std::mem::size_of::<Option<Box<RarePaint>>>(), 8);
        // Every element pays for these, whether it uses a new property or not.
        assert!(std::mem::size_of::<crate::style::Setting>() <= 72);
        assert!(std::mem::size_of::<PaintStyle>() <= 360);
        assert!(std::mem::size_of::<RarePaint>() <= 136);
    }
}
