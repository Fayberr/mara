//! The operations one node draws by itself, in untransformed physical pixels.

use super::brush::brush_for;
use super::contour::Contour;
use super::geom::{snap_rect, snap_width, snap_widths};
use super::layers::half;
use super::rim::Rim;
use super::text::TextPaint;
use super::tiles::Areas;
use crate::layout::{Notch, fit_image};
use crate::leaf::{LeafCx, LeafState};
use crate::style::{Background, BorderStyle, ImageFit, Inherited, PaintStyle};
use crate::text::TextSystem;
use crate::tree::{Node, NodeId, NodeKind};
use mara_scene::{
    Brush, FillRule, Image, ImageOp, Op, PathOp, PathPaint, RectOp, Scene, ShadowOp, Shape,
};
use mara_types::{Affine, Color, Corners, Insets, Point, Rect, Size};

/// What a fragment was built from, apart from style and content. A node whose
/// geometry is unchanged and that is not marked dirty keeps its operations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geometry {
    /// The border box, snapped, in physical pixels.
    pub rect: Rect,
    /// Snapped border widths in physical pixels.
    pub border: Insets,
    /// The content box in logical window pixels, before transforms.
    pub content: Rect,
    pub scale: f32,
    /// False while the node is being moved: text then keeps fractional baselines.
    pub snap: bool,
    /// Nearest background color behind a selected text node, used to check contrast.
    pub selection_surface: Option<Color>,
    /// True when an ancestor `rich_text` already painted the selection band behind
    /// this node (an inline element inside a selected paragraph).
    pub covered_by_text: bool,
    /// True when an inline text pill's own background, shadows and border are
    /// omitted so the ancestor text selection reads as one seamless rectangle.
    pub suppress_chrome: bool,
    /// Where the upper border has a gap for a caption: from and to, in physical pixels.
    pub gap: Option<(f32, f32)>,
    /// The box is where it is, between pixels, as it changes its size from frame to frame.
    pub exact: bool,
}

impl Geometry {
    pub fn new(
        rect: Rect,
        layout: &taffy::Layout,
        scale: f32,
        snap: bool,
        selection_surface: Option<Color>,
        covered_by_text: bool,
        suppress_chrome: bool,
    ) -> Self {
        let b = layout.border;
        let p = layout.padding;
        let content = rect.inset(Insets::new(
            b.top + p.top,
            b.right + p.right,
            b.bottom + p.bottom,
            b.left + p.left,
        ));
        Self {
            rect: snap_rect(rect, scale),
            border: snap_widths(Insets::new(b.top, b.right, b.bottom, b.left), scale),
            content,
            scale,
            snap,
            selection_surface,
            covered_by_text,
            suppress_chrome,
            gap: None,
            exact: false,
        }
    }

    /// The box at `unscrolled` with what is in it laid out for a content box of its own.
    pub fn exactly(mut self, unscrolled: Rect, content: Rect) -> Self {
        self.rect = scaled(unscrolled, self.scale);
        self.content = content;
        self.snap = true;
        self.exact = true;
        self
    }

    /// The content box in physical pixels.
    fn content_area(&self) -> Rect {
        match self.exact {
            true => scaled(self.content, self.scale),
            false => snap_rect(self.content, self.scale),
        }
    }

    /// Makes room for a caption in the upper border of a box at `unscrolled`.
    pub fn notched(mut self, unscrolled: Rect, notch: Notch) -> Self {
        let s = self.scale;
        let top = ((unscrolled.y + notch.lower) * s).round();
        self.rect.height = (self.rect.bottom() - top).max(0.0);
        self.rect.y = top;
        let at = |x: f32| ((unscrolled.x + x) * s).round();
        self.gap = Some((at(notch.from), at(notch.to)));
        self
    }
}

fn scaled(rect: Rect, s: f32) -> Rect {
    Rect::new(rect.x * s, rect.y * s, rect.width * s, rect.height * s)
}

pub(crate) struct Fragment {
    pub geometry: Geometry,
    /// Built from the geometry before scrolling, then moved by `-shift`.
    pub ops: Vec<Op>,
    /// Device pixels of scrolling the operations have been moved by.
    pub shift: Point,
    /// Where in `ops` those of the masks begin, which end the layer of the element.
    masks: u32,
    /// Where those of the content begin, after the box itself.
    content: u32,
}

impl Fragment {
    /// The box itself, and what is in it.
    pub fn parts(&self) -> (&[Op], &[Op]) {
        self.own().split_at(self.content_start())
    }

    pub fn content_start(&self) -> usize {
        self.content as usize
    }

    /// What the element draws itself.
    pub fn own(&self) -> &[Op] {
        &self.ops[..self.masks as usize]
    }

    pub fn masks(&self) -> &[Op] {
        &self.ops[self.masks as usize..]
    }
}

pub(crate) fn scale_corners(radii: Corners, scale: f32) -> Corners {
    Corners::new(
        radii.top_left * scale,
        radii.top_right * scale,
        radii.bottom_right * scale,
        radii.bottom_left * scale,
    )
}

/// The radii just inside a border.
pub(crate) fn inner_radii(radii: Corners, border: Insets) -> Corners {
    let inner = |r: f32, x: f32, y: f32| (r - x.max(y)).max(0.0);
    Corners::new(
        inner(radii.top_left, border.left, border.top),
        inner(radii.top_right, border.right, border.top),
        inner(radii.bottom_right, border.right, border.bottom),
        inner(radii.bottom_left, border.left, border.bottom),
    )
}

/// Everything a node's own operations may touch, in logical window pixels before
/// transforms. It decides culling, so it must never be too small.
pub(crate) fn visual_bounds(
    node: &mut Node,
    rect: Rect,
    content: Rect,
    system: &mut TextSystem,
    scale: f32,
) -> Rect {
    let Node {
        computed,
        inherited,
        kind,
        ..
    } = node;
    let mut bounds =
        computed
            .paint
            .shadows
            .0
            .iter()
            .filter(|s| !s.inset)
            .fold(rect, |bounds, s| {
                // Three times the radius covers a renderer that reads it as sigma.
                let grow = (s.spread + 3.0 * s.blur).max(0.0);
                bounds.union(rect.translate(s.offset).outset(grow))
            });
    if let Some(outline) = computed.paint.outline() {
        bounds = bounds.union(rect.outset(outline.reach()));
    }
    if let Some(frame) = computed.paint.frame() {
        // It is moved to whole pixels.
        bounds = bounds.union(rect.outset(frame.outset.max(0.0) + 1.0 / scale));
    }
    match kind {
        NodeKind::Text(text) => {
            let layout = text.fit_in(system, &inherited.text, content.size(), scale);
            let size = layout.size();
            // Glyphs can overhang their advance boxes a little, and an outline more.
            let slack = inherited.text.size * 0.25
                + inherited
                    .look
                    .stroke
                    .as_ref()
                    .map_or(0.0, |stroke| stroke.width.max(0.0) * 0.5);
            // Aligned lines may sit anywhere across the content box.
            let width = size.width.max(content.width);
            let block = Rect::new(content.x, content.y, width, size.height)
                .outset(slack)
                .union(layout.ink_overflow_bounds().translate(content.origin()));
            bounds = bounds.union(block);
            for shadow in inherited.look.shadows.iter().flat_map(|list| list.0.iter()) {
                // Three times sigma, which is half the radius.
                let grow = 1.5 * shadow.blur.max(0.0) + 1.0;
                bounds = bounds.union(block.translate(shadow.offset).outset(grow));
            }
        }
        NodeKind::Path(data) => {
            if let Some((stroke, _)) = &data.stroke {
                let view = data.view_box.or_else(|| data.path.bounds());
                if let Some(view) = view.filter(|v| !v.is_empty()) {
                    let k = (content.width / view.width).max(content.height / view.height);
                    bounds = bounds.union(content.outset(stroke.width * k));
                }
            }
        }
        // Carets and overhanging glyphs may leave the box.
        NodeKind::Leaf(_) => bounds = bounds.union(content.outset(inherited.text.size * 0.5)),
        NodeKind::Canvas { area, .. } if !area.is_empty() => {
            // It is painted from a whole pixel, up to half a one away.
            let slack = 0.5 / scale;
            bounds = bounds.union(area.translate(content.origin()).outset(slack));
        }
        _ => {}
    }
    bounds
}

fn border_colors(style: &PaintStyle, inherited: &Inherited) -> [Color; 4] {
    std::array::from_fn(|i| style.border_colors[i].unwrap_or(inherited.text.color))
}

/// Whether the border is opaque and solid all around, which hides whatever
/// stops at its middle.
fn rimmed(style: &PaintStyle, colors: &[Color; 4], geometry: &Geometry) -> bool {
    let border = geometry.border;
    geometry.gap.is_none()
        && style.border_fill().is_none()
        && style.frame().is_none()
        && style.border_style == BorderStyle::Solid
        && [border.top, border.right, border.bottom, border.left]
            .into_iter()
            .all(|w| w >= 1.0)
        && colors.iter().all(|c| c.a >= 1.0)
}

/// How many operations before those of the content draw the border of a node
/// that hides what stops at its middle. 0 for any other.
pub(crate) fn rim_ops(node: &Node, geometry: &Geometry) -> usize {
    let style = &node.computed.paint;
    let colors = border_colors(style, &node.inherited);
    if geometry.suppress_chrome || geometry.rect.is_empty() || !rimmed(style, &colors, geometry) {
        return 0;
    }
    let sides = (0..4)
        .filter(|&i| !colors[..i].contains(&colors[i]))
        .count();
    // Other corners have no border operation: each color is a path in a clip.
    let odd = style.odd_contour(geometry.rect, geometry.scale);
    match odd.is_some_and(|contour| contour.shape().is_none()) && sides > 1 {
        true => sides * 3,
        false => 1,
    }
}

pub(crate) fn build(
    node: &mut Node,
    id: NodeId,
    geometry: Geometry,
    system: &mut TextSystem,
    leaves: &mut LeafState,
    span_fills: &[Background],
) -> Fragment {
    let Node {
        computed,
        inherited,
        kind,
        selected,
        ..
    } = node;
    let style = &computed.paint;
    let s = geometry.scale;
    let mut rect = geometry.rect;
    if matches!(kind, NodeKind::Divider) {
        // A hairline is as thick everywhere, like a border, not as thick as
        // the pixel grid happens to make it where it lands.
        let size = geometry.content.size();
        if size.height <= size.width {
            rect.height = snap_width(size.height, s);
        } else {
            rect.width = snap_width(size.width, s);
        }
    }
    let radii =
        Shape::new(rect, scale_corners(style.radius, s), style.smoothing).normalized_radii();
    let outer = Shape::new(rect, radii, style.smoothing);
    let corners = [
        radii.top_left,
        radii.top_right,
        radii.bottom_right,
        radii.bottom_left,
    ];
    let oval = style.odd_contour(rect, s);
    let mut ops = Vec::new();
    let colors = border_colors(style, inherited);
    let border = geometry.border;
    let border_fill = style.border_fill();
    let rimmed = rimmed(style, &colors, &geometry);

    if !geometry.suppress_chrome {
        let shadow = |shape: Shape, sh: &crate::style::Shadow| {
            let mut op = ShadowOp::new(
                shape,
                sh.color,
                Point::new(sh.offset.x * s, sh.offset.y * s),
                sh.blur * s,
            );
            op.spread = sh.spread * s;
            op.inset = sh.inset;
            Op::Shadow(op)
        };
        let around = style.shadows.0.iter().rev().filter(|sh| !sh.inset);
        match oval {
            Some(oval) => {
                let opaque = matches!(&style.bg, Some(Background::Color(c)) if c.a >= 1.0);
                for sh in around {
                    super::oval::shadow(oval, sh, opaque || rimmed, s, &mut ops);
                }
            }
            None => ops.extend(around.map(|sh| shadow(outer, sh))),
        }

        let under = oval.map(|oval| match rimmed {
            true => oval.inset(half(border)),
            false => oval,
        });
        let background_shape = if rimmed {
            let inset = half(border);
            // Keep the fill behind the middle of the opaque rim. Brush coordinates
            // still describe the full box, including image crops and gradient stops.
            Shape::new(
                rect.inset(inset),
                inner_radii(radii, inset),
                style.smoothing,
            )
        } else {
            outer
        };
        let layers = style.layers().filter(|_| !rect.is_empty());
        if let Some(layers) = layers {
            let round = |shape: Shape| Contour::round(shape.rect, shape.radii, shape.smoothing);
            let border = oval.unwrap_or_else(|| round(outer));
            let c = snap_rect(geometry.content, s);
            let areas = Areas {
                border,
                under: under.unwrap_or_else(|| round(background_shape)),
                padding: border.inset(geometry.border),
                content: border.inset(Insets::new(
                    c.y - rect.y,
                    rect.right() - c.right(),
                    rect.bottom() - c.bottom(),
                    c.x - rect.x,
                )),
            };
            super::tiles::draw(layers, &areas, s, &mut ops);
        }
        let background = match &style.bg {
            Some(bg) => Some(bg.clone()),
            None if matches!(kind, NodeKind::Divider) => {
                let color = inherited.text.color;
                Some(Background::Color(color.with_alpha(color.a * 0.12)))
            }
            None => None,
        };
        if !rect.is_empty() {
            match background {
                Some(Background::Color(color)) if color.a <= 0.0 => {}
                Some(bg) => {
                    let brush = brush_for(&bg, rect, s);
                    ops.push(match &under {
                        Some(under) => under.fill(brush),
                        None => Op::Rect(RectOp::new(background_shape, brush)),
                    });
                }
                None => {}
            }
        }
        #[cfg(feature = "effects")]
        if let Some(effect) = style.effect(crate::effect::EffectSlot::Background)
            && !rect.is_empty()
        {
            let live = leaves.live;
            let from = ops.len();
            match &under {
                Some(under) => {
                    let all = Shape::rect(rect);
                    ops.push(super::effects::background(
                        effect,
                        all,
                        Insets::ZERO,
                        s,
                        live,
                    ));
                    super::oval::cut(under, from, &mut ops);
                }
                None => {
                    let inset = if rimmed { half(border) } else { Insets::ZERO };
                    ops.push(super::effects::background(
                        effect,
                        background_shape,
                        inset,
                        s,
                        live,
                    ));
                }
            }
        }

        let padding_box = Shape::new(
            rect.inset(geometry.border),
            inner_radii(radii, geometry.border),
            style.smoothing,
        );
        let inside = style.shadows.0.iter().rev().filter(|sh| sh.inset);
        match oval {
            Some(oval) => {
                for sh in inside {
                    super::oval::inset_shadow(oval.inset(border), sh, s, &mut ops);
                }
            }
            None => ops.extend(inside.map(|sh| shadow(padding_box, sh))),
        }
    }

    // Under the border, so the border covers the edge of the picture. A picture
    // is content, not chrome, so a selection band never hides it.
    if let NodeKind::Video(video) = kind
        && !rect.is_empty()
    {
        let from = ops.len();
        super::video::build(video, geometry, radii, style.smoothing, rimmed, &mut ops);
        if let Some(oval) = oval {
            let content = snap_rect(geometry.content, s);
            let gap = Insets::new(
                content.y - rect.y,
                rect.right() - content.right(),
                rect.bottom() - content.bottom(),
                content.x - rect.x,
            );
            // Without padding the picture goes on beneath the border.
            let shown = match gap == border {
                true if rimmed => oval.inset(half(border)),
                true => oval,
                false => oval.inset(gap),
            };
            super::oval::cut(&shown, from, &mut ops);
        }
    }

    let frame = style.frame().filter(|_| !geometry.suppress_chrome);
    if let Some(frame) = frame {
        super::frame::draw(frame, rect, border, s, &mut ops);
    }
    if !geometry.suppress_chrome
        && frame.is_none()
        && border != Insets::ZERO
        && !rect.is_empty()
        && (border_fill.is_some() || colors.iter().any(|c| c.a > 0.0))
    {
        let from = ops.len();
        Rim {
            outer: oval.unwrap_or(Contour {
                rect,
                rx: corners,
                ry: corners,
                smoothing: style.smoothing,
                bends: [1.0; 4],
                moved: Insets::ZERO,
            }),
            widths: border,
            brushes: match border_fill {
                Some(fill) => {
                    let brush = brush_for(fill, rect, s);
                    std::array::from_fn(|_| brush.clone())
                }
                None => colors.map(Brush::Solid),
            },
            style: style.border_style,
            dash_offset: style.dash_offset(),
        }
        .draw(&mut ops);
        if let Some((left, right)) = geometry.gap {
            super::rim::leave_gap(rect, (left, right, border.top), from, &mut ops);
        }
    }

    let content = geometry.content;
    let content_start = ops.len() as u32;
    match kind {
        NodeKind::Text(text) => {
            let layout = text.fit_in(system, &inherited.text, content.size(), s);
            let selected = selected
                .filter(|_| computed.meta.copy_text.is_none())
                .map(|(from, to)| (from as usize, to as usize));
            let paint = TextPaint {
                system,
                layout,
                inherited,
                geometry,
                span_fills,
            };
            paint.build(selected, &mut ops);
        }
        NodeKind::Image { image, fit } => {
            picture(image, *fit, &geometry, style, &mut ops);
        }
        NodeKind::Path(data) => {
            if let Some(view) = data.view_box.or_else(|| data.path.bounds())
                && !content.is_empty()
                && view.width.max(view.height) > 0.0
            {
                // Fit inside the content box, keeping proportions, centered.
                let k = if view.width <= 0.0 {
                    content.height / view.height
                } else if view.height <= 0.0 {
                    content.width / view.width
                } else {
                    (content.width / view.width).min(content.height / view.height)
                };
                let x = content.x + (content.width - view.width * k) * 0.5 - view.x * k;
                let y = content.y + (content.height - view.height * k) * 0.5 - view.y * k;
                let transform =
                    Affine::new(k * s, 0.0, 0.0, k * s, (x * s).round(), (y * s).round());
                if data.filled {
                    let mut op = PathOp::new(
                        data.path.clone(),
                        PathPaint::Fill(FillRule::NonZero),
                        data.fill.unwrap_or(inherited.text.color),
                    );
                    op.transform = transform;
                    ops.push(Op::Path(op));
                }
                if let Some((stroke, color)) = &data.stroke {
                    let mut op =
                        PathOp::new(data.path.clone(), PathPaint::Stroke(stroke.clone()), *color);
                    op.transform = transform;
                    ops.push(Op::Path(op));
                }
            }
        }
        NodeKind::Leaf(view) => {
            let mut cx = LeafCx::new(system, &inherited.text, s, leaves);
            cx.disabled = inherited.disabled;
            let mut scene = Scene::new((0, 0), Color::TRANSPARENT);
            view.paint(&mut cx, snap_rect(content, s), &mut scene);
            if geometry.covered_by_text {
                if let Some(surface) = geometry.selection_surface {
                    let sel_bg = blend_over(inherited.look.selection_color(), surface);
                    let alt = inherited.look.selection_text();
                    let low = |brush: &Brush| match brush {
                        Brush::Solid(fg) => {
                            let fg_eff = blend_over(*fg, sel_bg);
                            contrast_ratio(fg_eff, sel_bg) < 4.5
                                && contrast_ratio(alt, sel_bg) > contrast_ratio(fg_eff, sel_bg)
                        }
                        _ => false,
                    };
                    for op in scene.ops() {
                        match op {
                            Op::Glyphs(g) if low(&g.brush) => {
                                let mut g = g.clone();
                                g.brush = Brush::Solid(alt);
                                ops.push(Op::Glyphs(g));
                            }
                            Op::Rect(r) if low(&r.brush) => {
                                let mut r = r.clone();
                                r.brush = Brush::Solid(alt);
                                ops.push(Op::Rect(r));
                            }
                            other => ops.push(other.clone()),
                        }
                    }
                } else {
                    ops.extend_from_slice(scene.ops());
                }
            } else {
                ops.extend_from_slice(scene.ops());
            }
            let (wake, animate, ime_area) = (cx.wake, cx.animate, cx.ime_area);
            leaves.record(id, wake, animate, ime_area);
        }
        NodeKind::Canvas {
            ops: drawn, canvas, ..
        } => {
            // Drawn for its final size, and stretched while it is in a box that glides to its own.
            let size = canvas.try_with(|c| c.size).unwrap_or(content.size());
            let stretch = |now: f32, drawn: f32| match drawn > 0.0 && (now - drawn).abs() > 0.01 {
                true => now / drawn,
                false => 1.0,
            };
            let place = Affine::new(
                s * stretch(content.width, size.width),
                0.0,
                0.0,
                s * stretch(content.height, size.height),
                (content.x * s).round(),
                (content.y * s).round(),
            );
            super::ops::place_drawing(drawn, place, &mut ops);
        }
        _ => {}
    }

    if geometry.snap {
        super::ops::quantize(&mut ops);
    }
    let masks = ops.len() as u32;
    if let Some(layers) = style.mask_layers() {
        let c = snap_rect(content, s);
        let gap = Insets::new(
            c.y - geometry.rect.y,
            geometry.rect.right() - c.right(),
            geometry.rect.bottom() - c.bottom(),
            c.x - geometry.rect.x,
        );
        super::masks::build(layers, geometry.rect, [border, gap], s, &mut ops);
    }
    Fragment {
        geometry,
        ops,
        shift: Point::ZERO,
        masks,
        content: content_start,
    }
}

/// Fits an image into the content box, with the inner corners of the element.
pub(super) fn picture(
    image: &Image,
    fit: ImageFit,
    geometry: &Geometry,
    style: &PaintStyle,
    ops: &mut Vec<Op>,
) {
    let (s, rect) = (geometry.scale, geometry.rect);
    let natural = Size::new(image.size.0 as f32, image.size.1 as f32);
    let area = geometry.content_area();
    if !image.has_valid_pixel_count() || natural_is_empty(natural) || area.is_empty() {
        return;
    }
    let (src, dest) = fit_image(fit, natural, area.size());
    let radii =
        Shape::new(rect, scale_corners(style.radius, s), style.smoothing).normalized_radii();
    let shape = Shape::new(
        dest.translate(area.origin()),
        inner_radii(radii, geometry.border),
        style.smoothing,
    );
    let mut op = ImageOp::new(image.clone(), shape);
    op.src = src;
    let from = ops.len();
    ops.push(Op::Image(op));
    if let Some(oval) = style.odd_contour(rect, s) {
        let mut corners = oval.inset(geometry.border);
        corners.rect = dest.translate(area.origin());
        super::oval::cut(&corners.fitted(), from, ops);
    }
}

fn natural_is_empty(size: Size) -> bool {
    size.width <= 0.0 || size.height <= 0.0
}

pub(crate) fn blend_over(top: Color, below: Color) -> Color {
    let a = top.a.clamp(0.0, 1.0);
    Color::new(
        top.r * a + below.r * (1.0 - a),
        top.g * a + below.g * (1.0 - a),
        top.b * a + below.b * (1.0 - a),
        1.0,
    )
}

pub(crate) fn contrast_ratio(a: Color, b: Color) -> f32 {
    let (la, lb) = (a.luminance(), b.luminance());
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}
