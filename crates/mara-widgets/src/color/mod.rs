//! A color picker: an area for saturation and brightness, sliders for hue and
//! alpha, fields for the numbers and swatches.

mod fields;
mod look;
mod model;
mod track;

use crate::part::{Part, part};
use crate::theme::use_theme;
use mara_reactive::{Memo, Scope, Signal, untrack};
use mara_types::{Color, SharedStr};
use mara_ui::{Element, IntoElement, Role, StyleParts, Styled, column, row};
use model::Hsv;
use std::cell::{Cell, RefCell};
use std::pin::Pin;
use std::rc::Rc;

/// The state of one text field of a picker, for its view. Reactive.
#[derive(Clone, Debug)]
pub struct ColorFieldState {
    label: SharedStr,
    focused: Signal<bool>,
    invalid: Signal<bool>,
}

impl ColorFieldState {
    /// What a screen reader calls the field.
    pub fn label(&self) -> SharedStr {
        self.label.clone()
    }

    pub fn focused(&self) -> bool {
        self.focused.get()
    }

    /// Whether what is typed is no color or number.
    pub fn invalid(&self) -> bool {
        self.invalid.get()
    }
}

/// What of a picker a track or thumb is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerPart {
    /// Saturation to the right, brightness upward.
    Area,
    Hue,
    Alpha,
}

/// The state of the area or a slider, for its view. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct TrackState {
    part: PickerPart,
    color: Memo<Color>,
}

impl TrackState {
    pub fn part(&self) -> PickerPart {
        self.part
    }

    /// For the area the pure hue, for the alpha slider the chosen color.
    pub fn color(&self) -> Color {
        self.color.get()
    }
}

/// The state of one thumb, for its view. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct ThumbState {
    part: PickerPart,
    color: Memo<Color>,
    ring: Memo<bool>,
}

impl ThumbState {
    pub fn part(&self) -> PickerPart {
        self.part
    }

    /// What lies under the thumb: the chosen color, or for the hue slider the
    /// pure hue. Opaque.
    pub fn color(&self) -> Color {
        self.color.get()
    }

    /// Whether its track has the keyboard and should show it.
    pub fn focused(&self) -> bool {
        self.ring.get()
    }
}

/// The state of one swatch, for its view. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct SwatchState {
    color: Color,
    selected: Memo<bool>,
    focused: Signal<bool>,
}

impl SwatchState {
    pub fn color(&self) -> Color {
        self.color
    }

    /// Whether the chosen color is this one.
    pub fn selected(&self) -> bool {
        self.selected.get()
    }

    pub fn focused(&self) -> bool {
        self.focused.get()
    }
}

/// What a screen reader calls the parts. The default is English.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorNames {
    pub area: SharedStr,
    pub saturation: SharedStr,
    pub brightness: SharedStr,
    pub hue: SharedStr,
    pub alpha: SharedStr,
    pub hex: SharedStr,
    pub red: SharedStr,
    pub green: SharedStr,
    pub blue: SharedStr,
    pub swatches: SharedStr,
}

impl Default for ColorNames {
    fn default() -> Self {
        let word = SharedStr::from_static;
        ColorNames {
            area: word("Saturation and brightness"),
            saturation: word("Saturation"),
            brightness: word("Brightness"),
            hue: word("Hue"),
            alpha: word("Alpha"),
            hex: word("Hex color"),
            red: word("Red"),
            green: word("Green"),
            blue: word("Blue"),
            swatches: word("Swatches"),
        }
    }
}

type Changed = Rc<RefCell<Option<Box<dyn FnMut(Color)>>>>;
type Picked = Pin<Box<dyn Future<Output = Option<Color>>>>;

/// The button that takes a color from elsewhere.
struct Pipette {
    name: SharedStr,
    pick: Box<dyn Fn() -> Picked>,
}

#[derive(Default)]
struct Looks {
    track: Option<Part<TrackState>>,
    thumb: Option<Part<ThumbState>>,
    swatch: Option<Part<SwatchState>>,
    preview: Option<Part<Signal<Color>>>,
    field: Option<Part<ColorFieldState>>,
}

/// A color picker. Built by [`color_picker`].
pub struct ColorPicker {
    root: Element,
    value: Signal<Color>,
    alpha: bool,
    swatches: Vec<Color>,
    names: ColorNames,
    changed: Changed,
    pipette: Option<Pipette>,
    looks: Looks,
}

impl std::fmt::Debug for ColorPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ColorPicker")
            .field("alpha", &self.alpha)
            .field("swatches", &self.swatches.len())
            .finish_non_exhaustive()
    }
}

/// A picker showing and editing `value`.
///
/// The value is written only when the user changes something, so what the app
/// sets is what it reads. While the picker is open it remembers the hue of a
/// gray or black color.
///
/// In the area and on the sliders the arrows step by one percent or degree,
/// ten with Shift or Page Up and Down, and Home and End go to the ends.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_types::Color;
/// use mara_widgets::color_picker;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let color = cx.signal(Color::hex(0x3465d9));
/// let view = color_picker(color).swatches([Color::BLACK, Color::WHITE]);
/// # });
/// ```
pub fn color_picker(value: Signal<Color>) -> ColorPicker {
    ColorPicker {
        // The margin that thumbs at an edge reach into.
        root: column().width(254.0).shrink(0.0).padding(7.0).gap(12.0),
        value,
        alpha: true,
        swatches: Vec::new(),
        names: ColorNames::default(),
        changed: Changed::default(),
        pipette: None,
        looks: Looks::default(),
    }
}

impl ColorPicker {
    /// Whether alpha can be changed, as it can by default. Without it the
    /// value keeps the alpha it has.
    pub fn alpha(mut self, alpha: bool) -> Self {
        self.alpha = alpha;
        self
    }

    /// Colors to take with one click.
    pub fn swatches(mut self, colors: impl IntoIterator<Item = Color>) -> Self {
        self.swatches = colors.into_iter().collect();
        self
    }

    /// Adds a button beside the hex field that takes a color from elsewhere, usually from the
    /// screen: `.pipette("Pick from the screen", mara::pick_screen_color)`. `name` is its
    /// tooltip and what a screen reader calls it. It does nothing more until `pick` is through;
    /// with `None` the color stays. The alpha stays in any case.
    pub fn pipette<F>(mut self, name: impl Into<SharedStr>, pick: impl Fn() -> F + 'static) -> Self
    where
        F: Future<Output = Option<Color>> + 'static,
    {
        self.pipette = Some(Pipette {
            name: name.into(),
            pick: Box::new(move || Box::pin(pick())),
        });
        self
    }

    /// What a screen reader calls the parts.
    pub fn names(mut self, names: ColorNames) -> Self {
        self.names = names;
        self
    }

    /// Runs when the user changed the value.
    pub fn on_change<R>(self, mut run: impl FnMut(Color) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |color| {
            run(color);
        }));
        self
    }

    /// Replaces the area and the sliders. The picker gives each its keys,
    /// pointer and name and puts the thumb into it, so it has to be a
    /// container.
    pub fn track_view<E: IntoElement>(mut self, view: impl Fn(TrackState) -> E + 'static) -> Self {
        self.looks.track = Some(part(view));
        self
    }

    /// Replaces the thumbs, which are placed by their middle.
    pub fn thumb_view<E: IntoElement>(mut self, view: impl Fn(ThumbState) -> E + 'static) -> Self {
        self.looks.thumb = Some(part(view));
        self
    }

    /// Replaces a swatch. The picker gives it its click, keys and name.
    pub fn swatch_view<E: IntoElement>(
        mut self,
        view: impl Fn(SwatchState) -> E + 'static,
    ) -> Self {
        self.looks.swatch = Some(part(view));
        self
    }

    /// Replaces the box of the hex field and of the number fields. The picker
    /// gives it its focus, keys and name and puts the text into it, so it has
    /// to be a container, usually a row.
    pub fn field_view<E: IntoElement>(
        mut self,
        view: impl Fn(ColorFieldState) -> E + 'static,
    ) -> Self {
        self.looks.field = Some(part(view));
        self
    }

    /// Replaces the square showing the chosen color.
    pub fn preview_view<E: IntoElement>(
        mut self,
        view: impl Fn(Signal<Color>) -> E + 'static,
    ) -> Self {
        self.looks.preview = Some(part(view));
        self
    }
}

impl Styled for ColorPicker {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

/// What the parts share.
struct Picker {
    value: Signal<Color>,
    /// Hue, saturation and brightness, which keep more than the value does.
    hsv: Signal<Hsv>,
    /// What the value was when `hsv` last matched it.
    seen: Cell<Color>,
    alpha: bool,
    changed: Changed,
}

impl Picker {
    /// Writes the color the user made, if it is another.
    fn write(&self, color: Color) {
        self.seen.set(color);
        if self.value.get_untracked() != color {
            self.value.set(color);
            if let Some(run) = self.changed.borrow_mut().as_mut() {
                run(color);
            }
        }
    }

    /// Takes what the area or the hue slider was moved to.
    fn set_hsv(&self, hsv: Hsv) {
        if hsv != self.hsv.get_untracked() {
            self.hsv.set(hsv);
            self.write(hsv.color(self.value.get_untracked().a));
        }
    }

    fn set_alpha(&self, alpha: f32) {
        if self.alpha {
            self.write(self.value.get_untracked().with_alpha(alpha.clamp(0.0, 1.0)));
        }
    }

    /// Takes a whole color, from a field or a swatch.
    fn set_color(&self, color: Color) {
        self.hsv.set(Hsv::from(color, self.hsv.get_untracked()));
        self.write(color);
    }
}

impl IntoElement for ColorPicker {
    fn into_element(self) -> Element {
        let ColorPicker {
            root,
            value,
            alpha,
            swatches,
            names,
            changed,
            pipette,
            looks,
        } = self;
        let cx = Scope::current().expect("color_picker requires an active scope");
        let theme = use_theme();
        let first = value.get_untracked();
        let picker = Rc::new(Picker {
            value,
            hsv: cx.signal(Hsv::from(first, Hsv::default())),
            seen: Cell::new(first),
            alpha,
            changed,
        });
        // A color set by the app. The picker's own writes are seen already.
        let follow = picker.clone();
        cx.effect(move || {
            let color = value.get();
            if follow.seen.replace(color) != color {
                untrack(|| {
                    follow.hsv.set(Hsv::from(color, follow.hsv.get_untracked()));
                });
            }
        });
        let parts = track::Parts {
            picker: &picker,
            theme,
            names: &names,
            looks: &looks,
        };
        let area = parts.track(PickerPart::Area);
        let hue = parts.track(PickerPart::Hue);
        let alpha_track = alpha.then(|| parts.track(PickerPart::Alpha));
        let preview = match &looks.preview {
            Some(view) => view(value),
            None => look::preview(theme, value),
        };
        let hex = row()
            .gap(8.0)
            .child(preview)
            .child(fields::hex(&picker, theme, &names, &looks).grow(1.0))
            .child(pipette.map(|pipette| fields::pipette(&picker, pipette)));
        let numbers = fields::channels(&picker, &names, &looks);
        let swatches = (!swatches.is_empty())
            .then(|| track::swatches(&picker, theme, &names, &looks, swatches));
        root.role(Role::Group)
            .child(area)
            .child(hue)
            .child(alpha_track)
            .child(hex)
            .child(numbers)
            .child(swatches)
    }
}
