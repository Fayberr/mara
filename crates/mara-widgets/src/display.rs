//! Widgets that mostly show things: progress, spinner, badge, avatar, card,
//! divider, label and link.

use crate::style::{STATE_PROPS, hug, motion, symbol, token};
use crate::theme::{Theme, use_theme};
use mara_reactive::Reactive;
use mara_scene::{LineCap, Op, Path, PathOp, PathPaint, Scene, Stroke};
use mara_types::{Color, CursorIcon, Point, Rect, SharedStr, Size};
use mara_ui::{
    Element, Image, ImageFit, Interactive, IntoElement, Leaf, LeafCx, Prop, Role, Shadow,
    StyleParts, Styled, column, image, leaf, pct, row, text, weight,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// A bar showing how much of a task is done, from 0 to 1.
///
/// ```
/// use mara_widgets::progress;
/// let half = progress(|| 0.5);
/// ```
pub fn progress(done: impl Reactive<f32>) -> Element {
    let theme = use_theme();
    let done = Rc::new(done);
    let amount = move || {
        let v = done.get();
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let amount = Rc::new(amount);
    let (width, value) = (amount.clone(), amount);
    column()
        .height_rx(symbol(theme, 6.0))
        .min_width(80.0)
        .rounded_full()
        .role(Role::ProgressBar)
        .aria_value_rx(move || SharedStr::from(format!("{:.0}%", value() * 100.0)))
        .bg_rx(token(theme, |t| t.colors.sunken))
        .child(
            column()
                .height_rx(symbol(theme, 6.0))
                .rounded_full()
                .width_rx(move || pct(width() * 100.0))
                .transition(motion(theme, [Prop::Width]))
                .bg_rx(token(theme, |t| t.colors.accent)),
        )
}

/// One turn of the spinner.
const TURN: f32 = 0.9;

struct Arc {
    size: Rc<Cell<f32>>,
    started: Option<Instant>,
}

impl Leaf for Arc {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::new(self.size.get(), self.size.get())
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
        let started = *self.started.get_or_insert(cx.now);
        let turns = cx.now.saturating_duration_since(started).as_secs_f32() / TURN;
        if cx.window_focused {
            cx.animate();
        }
        let side = rect.width.min(rect.height);
        let width = (side / 8.0).max(1.0);
        let radius = (side - width) / 2.0;
        if radius <= 0.0 {
            return;
        }
        let color = cx.style.color;
        // At the start, not the middle, of a column that stretches it.
        let center = Point::new(rect.x + side / 2.0, rect.center().y);
        let ring = |from: f32, sweep: f32, color: Color| {
            let path = arc(center, radius, from, sweep);
            let mut stroke = Stroke::new(width);
            stroke.cap = LineCap::Round;
            Op::Path(PathOp::new(path, PathPaint::Stroke(stroke), color))
        };
        use std::f32::consts::TAU;
        out.push(ring(0.0, TAU, color.with_alpha(color.a * 0.2)));
        out.push(ring(turns.fract() * TAU, TAU * 0.28, color));
    }
}

/// An arc as cubic curves, clockwise from `from` radians.
fn arc(center: Point, radius: f32, from: f32, sweep: f32) -> Path {
    let pieces = (sweep / std::f32::consts::FRAC_PI_2).ceil().max(1.0);
    let step = sweep / pieces;
    let reach = 4.0 / 3.0 * (step / 4.0).tan() * radius;
    let at = |angle: f32| {
        let (sin, cos) = angle.sin_cos();
        (
            Point::new(center.x + radius * cos, center.y + radius * sin),
            Point::new(-sin, cos),
        )
    };
    let mut path = Path::new();
    path.move_to(at(from).0);
    for i in 0..pieces as u32 {
        let (a, ta) = at(from + step * i as f32);
        let (b, tb) = at(from + step * (i + 1) as f32);
        path.cubic_to(
            Point::new(a.x + ta.x * reach, a.y + ta.y * reach),
            Point::new(b.x - tb.x * reach, b.y - tb.y * reach),
            b,
        );
    }
    path
}

/// A turning arc for work of unknown length. Built by [`spinner`].
pub struct Spinner {
    size: Rc<Cell<f32>>,
    root: Element,
}

impl std::fmt::Debug for Spinner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spinner").finish_non_exhaustive()
    }
}

/// A spinner in the text color. It only animates while visible in a focused window.
pub fn spinner() -> Spinner {
    let size = Rc::new(Cell::new(16.0));
    let view = Arc {
        size: size.clone(),
        started: None,
    };
    Spinner {
        size,
        root: leaf(view, || ()).shrink(0.0),
    }
}

impl Spinner {
    /// Diameter in logical pixels.
    pub fn size(self, size: f32) -> Self {
        self.size.set(size);
        self
    }
}

impl Styled for Spinner {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl IntoElement for Spinner {
    fn into_element(self) -> Element {
        self.root
    }
}

/// The meaning of a [`badge`], shown by its color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Success,
    Danger,
}

impl Tone {
    fn colors(self, theme: &Theme) -> (Color, Color) {
        let c = &theme.colors;
        match self {
            Self::Neutral => (c.hover, c.text_secondary),
            Self::Accent => (c.accent_subtle, c.accent_text),
            Self::Success => (c.success_subtle, c.success_text),
            Self::Danger => (c.danger_subtle, c.danger_text),
        }
    }
}

/// A short status or count. Built by [`badge`].
pub struct Badge {
    root: Element,
    tone: Rc<Cell<Tone>>,
}

impl std::fmt::Debug for Badge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Badge").finish_non_exhaustive()
    }
}

/// A small pill of text, neutral unless given a tone.
///
/// ```
/// use mara_widgets::{Tone, badge};
/// let state = badge("Online").tone(Tone::Success);
/// ```
pub fn badge(label: impl Into<SharedStr>) -> Badge {
    let theme = use_theme();
    let tone = Rc::new(Cell::new(Tone::default()));
    let (bg, ink) = (tone.clone(), tone.clone());
    let root = row()
        .center()
        .shrink(0.0)
        .height_rx(token(theme, |t| t.row(20.0)))
        .padding_x(8.0)
        .rounded_full()
        .font_weight(weight::MEDIUM)
        .font_size_rx(token(theme, |t| t.text.caption))
        .bg_rx(token(theme, move |t| bg.get().colors(t).0))
        .color_rx(token(theme, move |t| ink.get().colors(t).1))
        .child(text(label).text_wrap(false));
    Badge { root, tone }
}

impl Badge {
    pub fn tone(self, tone: Tone) -> Self {
        self.tone.set(tone);
        self
    }
}

impl Styled for Badge {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl IntoElement for Badge {
    fn into_element(self) -> Element {
        hug(self.root)
    }
}

/// The first letters of the first and last words.
fn initials(name: &str) -> String {
    let mut words = name.split_whitespace().filter_map(|w| w.chars().next());
    let first = words.next();
    let last = words.next_back();
    first
        .into_iter()
        .chain(last)
        .flat_map(char::to_uppercase)
        .collect()
}

/// A person or thing as a round picture. Built by [`avatar`].
pub struct Avatar {
    root: Element,
    name: SharedStr,
    image: Option<Image>,
    size: Rc<Cell<f32>>,
}

impl std::fmt::Debug for Avatar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Avatar").finish_non_exhaustive()
    }
}

/// A round avatar with the initials of `name`, or a picture.
pub fn avatar(name: impl Into<SharedStr>) -> Avatar {
    Avatar {
        root: column(),
        name: name.into(),
        image: None,
        size: Rc::new(Cell::new(32.0)),
    }
}

impl Avatar {
    pub fn image(mut self, image: Image) -> Self {
        self.image = Some(image);
        self
    }

    /// Diameter in logical pixels.
    pub fn size(self, size: f32) -> Self {
        self.size.set(size);
        self
    }
}

impl Styled for Avatar {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

/// Muted hues for initials, picked by the name so a person keeps theirs.
const HUES: [f32; 6] = [25.0, 85.0, 150.0, 220.0, 285.0, 340.0];

impl IntoElement for Avatar {
    fn into_element(self) -> Element {
        let Avatar {
            root,
            name,
            image: picture,
            size,
        } = self;
        let theme = use_theme();
        let size = size.get();
        let hue = HUES[name
            .bytes()
            .fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(b.into()))
            % HUES.len()];
        let root = root
            .size(size)
            .shrink(0.0)
            .center()
            .rounded_full()
            .role(Role::Image)
            .aria_label(name.clone());
        match picture {
            Some(picture) => root.child(
                image(picture)
                    .fit(ImageFit::Cover)
                    .size(size)
                    .rounded_full(),
            ),
            None => root
                .font_size((size * 0.38).round())
                .font_weight(weight::SEMIBOLD)
                .bg_rx(token(theme, move |t| {
                    if t.dark {
                        Color::oklch(0.43, 0.085, hue)
                    } else {
                        Color::oklch(0.90, 0.05, hue)
                    }
                }))
                .color_rx(token(theme, move |t| {
                    if t.dark {
                        Color::oklch(0.96, 0.03, hue)
                    } else {
                        Color::oklch(0.38, 0.09, hue)
                    }
                }))
                .child(text(initials(&name)).text_wrap(false)),
        }
    }
}

/// A surface grouping related content. Built by [`card`].
pub struct Card {
    root: Element,
}

impl std::fmt::Debug for Card {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Card").finish_non_exhaustive()
    }
}

/// A bordered surface with padding and room between its children.
///
/// ```
/// use mara_widgets::{card, label};
/// let settings = card().child(label("Name"));
/// ```
pub fn card() -> Card {
    let theme = use_theme();
    Card {
        root: column()
            .gap(12.0)
            .padding(16.0)
            .border_width(1.0)
            .radius_rx(token(theme, |t| t.radius.lg))
            .bg_rx(token(theme, |t| t.colors.surface))
            .border_color_rx(token(theme, |t| t.colors.border))
            .shadow_rx(token(theme, |t| {
                Shadow::new(0.0, 1.0, 2.0, t.colors.shadow)
            })),
    }
}

impl Card {
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.root = self.root.child(child);
        self
    }

    pub fn children<E: IntoElement>(mut self, children: impl IntoIterator<Item = E>) -> Self {
        self.root = self.root.children(children);
        self
    }
}

impl Styled for Card {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl Interactive for Card {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

impl IntoElement for Card {
    fn into_element(self) -> Element {
        self.root
    }
}

/// A themed hairline between sections.
pub fn divider() -> Element {
    let theme = use_theme();
    mara_ui::divider().bg_rx(token(theme, |t| t.colors.border))
}

/// The name of a form field or section.
pub fn label(content: impl Into<SharedStr>) -> Element {
    let theme = use_theme();
    text(content)
        .font_weight(weight::MEDIUM)
        .font_size_rx(token(theme, |t| t.text.small))
        .color_rx(token(theme, |t| t.colors.text_secondary))
}

/// Text that acts when clicked. Built by [`link`].
pub struct Link {
    root: Element,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link").finish_non_exhaustive()
    }
}

/// A link in the accent color. Attach the action with `on_click`.
///
/// ```
/// use mara_ui::Interactive;
/// use mara_widgets::link;
/// let docs = link("Read the docs").on_click(|| println!("open"));
/// ```
pub fn link(content: impl Into<SharedStr>) -> Link {
    let theme = use_theme();
    let element = text(content)
        .transition(motion(theme, STATE_PROPS))
        .role(Role::Link)
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .radius(3.0)
        // Always there and usually invisible, so hovering moves nothing.
        .border_bottom(1.0, Color::TRANSPARENT)
        .color_rx(token(theme, |t| t.colors.accent_text))
        .hover(move |s| s.border_color_rx(token(theme, |t| t.colors.accent_text)))
        .disabled_style(|s| s.opacity(0.45).cursor(CursorIcon::Default));
    // The box of a link is tight around its letters, so the ring stands a
    // pixel further out than around a control.
    let element = element.focus_visible(move |s| {
        s.shadow_rx(token(theme, |t| {
            t.focus_ring(t.colors.focus_ring).map(|mut band| {
                band.spread += 1.0;
                band
            })
        }))
    });
    Link { root: element }
}

impl Styled for Link {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl Interactive for Link {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

impl IntoElement for Link {
    fn into_element(self) -> Element {
        hug(self.root)
    }
}

#[cfg(test)]
mod tests {
    use super::initials;

    #[test]
    fn initials_take_the_first_and_last_word() {
        assert_eq!(initials("ada lovelace"), "AL");
        assert_eq!(initials("Grace Brewster Murray Hopper"), "GH");
        assert_eq!(initials("plato"), "P");
        assert_eq!(initials("  "), "");
        assert_eq!(initials("\u{e9}mile zola"), "\u{c9}Z");
    }
}
