//! Text-on-a-path drawings reuse the path sampler used by animation routes.

use super::text::DrawText;
use super::{Painter, ops};
use crate::text::{RichText, TextAlign, TextWrap};
use crate::{Element, Role, Route, Styled, canvas};
use mara_scene::{Path, Scene};
use mara_types::{Affine, Color};
use std::sync::Arc;

/// Which direction along a path to set the type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PathTextSide {
    /// Follow the path from its first point.
    #[default]
    Forward,
    /// Start at the other end and turn the baseline to follow the reversed path.
    Reverse,
}

/// The appearance and placement of text on a path. Coordinates are logical
/// pixels in the element or canvas, and distances are measured along the path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathText {
    draw: DrawText,
    offset: f32,
    side: PathTextSide,
    spacing: f32,
}

impl PathText {
    /// Starts at the beginning of the path in the current text style.
    pub fn new() -> Self {
        Self::default()
    }

    /// The font size in logical pixels.
    pub fn size(mut self, size: f32) -> Self {
        self.draw = self.draw.size(size);
        self
    }

    /// The font weight.
    pub fn weight(mut self, weight: u16) -> Self {
        self.draw = self.draw.weight(weight);
        self
    }

    /// The base text color. A rich span can still set its own.
    pub fn color(mut self, color: Color) -> Self {
        self.draw = self.draw.fill(color);
        self
    }

    /// Which part of the text sits at the start offset.
    pub fn align(mut self, align: TextAlign) -> Self {
        self.draw = self.draw.align(align);
        self
    }

    /// Moves the anchor from the beginning of the oriented path.
    pub fn start_offset(mut self, offset: f32) -> Self {
        self.offset = offset;
        self
    }

    /// Selects the path direction.
    pub fn side(mut self, side: PathTextSide) -> Self {
        self.side = side;
        self
    }

    /// Extra space between shaped letter groups.
    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }
}

/// Draws the first line along a path and exposes that line as the element's
/// accessible name. As drawing content it has no selection or inline links.
/// Set the element size to leave room for the letters around the path.
pub fn text_on_path(
    text: impl Into<RichText>,
    path: impl Into<Arc<Path>>,
    options: PathText,
) -> Element {
    let path = path.into();
    let text = text.into();
    let label = text.text.lines().next().unwrap_or_default().to_owned();
    let bounds = path.bounds().unwrap_or_default();
    let route = Route::new(&path);
    canvas(move |p, _| p.text_on_route(&text, &route, &options))
        .width(bounds.right().max(0.0))
        .height(bounds.bottom().max(0.0))
        .role(Role::Image)
        .aria_label(label)
}

impl Painter {
    /// Draws the first line along a path. Letter groups whose centers fall
    /// beyond either end are skipped. Provide an accessible name on the
    /// canvas when the drawing conveys text. Drawing text cannot be selected.
    pub fn text_on_path(&mut self, text: impl Into<RichText>, path: &Path, options: &PathText) {
        self.text_on_route(&text.into(), &Route::new(path), options);
    }

    fn text_on_route(&mut self, text: &RichText, route: &Route, options: &PathText) {
        let length = route.length();
        if length <= 0.0 || !length.is_finite() || !options.offset.is_finite() {
            return;
        }
        let mut draw = options.draw.clone();
        let mut style = draw.style.clone().unwrap_or_else(|| self.text_style());
        style.wrap = TextWrap::NoWrap;
        style.ellipsis = false;
        style.max_lines = Some(1);
        if let Some(extra) = &mut style.options {
            let extra = Arc::make_mut(extra);
            extra.columns = None;
            extra.indent = None;
        }
        draw.style = Some(style);
        draw.width = None;
        let Some(shaped) = self.shape(text, &draw) else {
            return;
        };
        let anchor = match (draw.align, shaped.layout.is_rtl()) {
            (Some(TextAlign::Center), _) => 0.5,
            (Some(TextAlign::Right), _)
            | (Some(TextAlign::End), false)
            | (None | Some(TextAlign::Start | TextAlign::Justify), true) => 1.0,
            _ => 0.0,
        };
        let reversed = options.side == PathTextSide::Reverse;
        let place = |center: f32, advance: f32| {
            let distance = options.offset + center - anchor * advance;
            if !(0.0..=length).contains(&distance) {
                return None;
            }
            let t = if reversed {
                1.0 - distance / length
            } else {
                distance / length
            };
            let (x, y) = route.at(t);
            let angle =
                route.direction(t).to_radians() + if reversed { std::f32::consts::PI } else { 0.0 };
            Some(Affine::translate(x, y) * Affine::rotate(angle))
        };
        let mut scene = Scene::new((0, 0), Color::TRANSPARENT);
        let Some((engine, _)) = self.text.find() else {
            return;
        };
        let Some(mut system) = engine.try_lock() else {
            self.text.starved = true;
            return;
        };
        let bounds = system.paint_on_curve(&shaped.layout, options.spacing, place, &mut scene);
        drop(system);
        let mut letters = scene.into_ops();
        if self.transform != Affine::IDENTITY {
            for op in &mut letters {
                ops::transform(op, self.transform);
            }
        }
        self.ops.extend(letters);
        self.area = self.area.union(self.transform.transform_rect(bounds));
    }
}
