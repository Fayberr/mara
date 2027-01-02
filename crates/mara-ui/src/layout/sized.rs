//! Sizes that taffy cannot work out from the style alone: ranges, bounds by
//! content, and a width that is limited before an aspect ratio makes a height of
//! it.
//!
//! The few elements with one of those get a second style, made from their own,
//! which layout reads instead.

use super::LayoutTree;
use crate::paint::snap_width;
use crate::sizing::{Asked, Content, Held, asks, named};
use crate::style::{Computed, Shared};
use crate::text::TextSystem;
use crate::tree::{Node, NodeId, Tree};
use mara_types::Size;
use rustc_hash::FxHashMap;
use taffy::geometry::{Line, Size as TSize};
use taffy::style::{
    AvailableSpace, CalcHandle, CompactLength, Dimension, Display, FlexDirection,
    LengthPercentageAuto,
};
use taffy::{LayoutInput, LayoutPartialTree, RequestedAxis, RunMode, SizingMode};

/// The ranges of width, height, their lower and their upper bounds.
pub(crate) type Ranges = [Option<Held>; 6];

/// By the slot part of the node id, which no two living nodes share.
pub(crate) type SizedStyles = FxHashMap<u32, Sized>;

const WIDTH: usize = 0;
const MIN: usize = 2;
const MAX: usize = 4;
/// Asks for the width within its bounds, and one more for the height.
const LIMITED: usize = 6;

pub(crate) struct Sized {
    id: NodeId,
    /// What `style` was made from.
    source: Shared<taffy::Style>,
    ranges: Ranges,
    pub style: taffy::Style,
    /// The bounds by content that were last measured, in the order of `Ranges`.
    content: [Option<f32>; 6],
    /// The content may have changed since.
    stale: bool,
    /// The width of the element and of the room in its parent when it was measured.
    measured: (f32, f32),
}

pub(crate) fn key(id: NodeId) -> u32 {
    id.as_u64() as u32
}

fn lengths(style: &taffy::Style) -> [CompactLength; 6] {
    [
        style.size.width.into_raw(),
        style.size.height.into_raw(),
        style.min_size.width.into_raw(),
        style.min_size.height.into_raw(),
        style.max_size.width.into_raw(),
        style.max_size.height.into_raw(),
    ]
}

fn set_bound(style: &mut taffy::Style, property: usize, value: LengthPercentageAuto) {
    match property {
        2 => style.min_size.width = value,
        3 => style.min_size.height = value,
        4 => style.max_size.width = value,
        _ => style.max_size.height = value,
    }
}

fn set_size(style: &mut taffy::Style, axis: usize, value: Dimension) {
    if axis == 0 {
        style.size.width = value;
    } else {
        style.size.height = value;
    }
}

/// The size of the content a length stands for. Taffy knows those of a width and a
/// height, but goes wrong with the width: a column takes the height an element has
/// when stretched, and text that wraps counts as its longest line. An element out
/// of the flow has none of that, and its room is another.
fn by_content(style: &taffy::Style, property: usize) -> Option<Content> {
    let raw = lengths(style)[property];
    if property >= MIN {
        return match asks(raw) {
            Some(Asked::Content(content)) => Some(content),
            _ => None,
        };
    }
    if property != WIDTH || style.position.is_out_of_flow() {
        return None;
    }
    match raw.tag() {
        CompactLength::MIN_CONTENT_TAG => Some(Content::Min),
        CompactLength::MAX_CONTENT_TAG => Some(Content::Max),
        CompactLength::FIT_CONTENT_KEYWORD_TAG => Some(Content::Fit),
        _ => None,
    }
}

/// Whether layout needs a second style for this one.
pub(super) fn needs_sizing(style: &taffy::Style, relative: bool) -> bool {
    (relative
        && lengths(style)
            .into_iter()
            .any(|raw| asks(raw).is_some_and(|asked| !matches!(asked, Asked::Sum(_))))
        || (relative && by_content(style, WIDTH).is_some()))
        || (style.aspect_ratio.is_some() && lengths(style)[MIN..].iter().any(|raw| !raw.is_auto()))
}

/// What a length is in a parent of this size. `None` for what is no number.
fn value(raw: CompactLength, range: Option<Held>, parent: f32) -> Option<f32> {
    match raw.tag() {
        CompactLength::LENGTH_TAG => Some(raw.value()),
        CompactLength::PERCENT_TAG => Some(raw.value() * parent),
        _ => match asks(raw)? {
            Asked::Sum(sum) => Some(sum.resolve(parent)),
            Asked::Range | Asked::Named(..) => range.map(|range| range.resolve(parent)),
            Asked::Content(_) => None,
            Asked::Whole(share, scale) => Some(whole_width(share, scale, parent)),
        },
    }
}

/// The answer to taffy's question for a length only Mara knows.
pub(super) fn answer(sized: &SizedStyles, handle: CalcHandle, parent: f32) -> f32 {
    match crate::sizing::asked(handle) {
        Asked::Sum(sum) => sum.resolve(parent),
        Asked::Named(key, property) => sized
            .get(&key)
            .and_then(|sized| sized.answer(property, parent))
            .unwrap_or(0.0),
        Asked::Range | Asked::Content(_) => 0.0,
        Asked::Whole(share, scale) => whole_width(share, scale, parent),
    }
}

/// The same where only borders are calculated.
pub(super) fn border(handle: CalcHandle, parent: f32) -> f32 {
    match crate::sizing::asked(handle) {
        Asked::Whole(share, scale) => whole_width(share, scale, parent),
        _ => 0.0,
    }
}

/// A border as wide as painting draws it.
fn whole_width(share: f32, scale: f32, parent: f32) -> f32 {
    snap_width(share * parent, scale) / scale
}

impl Sized {
    fn new(id: NodeId) -> Self {
        Self {
            id,
            source: Computed::default().layout,
            ranges: Ranges::default(),
            style: taffy::Style::default(),
            content: [None; 6],
            stale: true,
            measured: (f32::NAN, f32::NAN),
        }
    }

    fn answer(&self, property: usize, parent: f32) -> Option<f32> {
        let Some(axis) = property.checked_sub(LIMITED) else {
            return self.ranges.get(property)?.map(|held| held.resolve(parent));
        };
        // The size from the element's own style, the bounds as they are in use.
        let bounds = lengths(&self.style);
        let value = |raw, at: usize| value(raw, self.ranges[at], parent);
        let size = value(lengths(&self.source)[axis], axis)?;
        let size = value(bounds[MAX + axis], MAX + axis).map_or(size, |max| size.min(max));
        Some(value(bounds[MIN + axis], MIN + axis).map_or(size, |min| size.max(min)))
    }

    /// Makes the style from the element's own. `across` is the axis across the
    /// row or column it stands in.
    fn build(&mut self, across: Option<usize>) {
        let key = key(self.id);
        self.style = (*self.source).clone();
        if let Some(width) = self.content[WIDTH] {
            self.style.size.width = Dimension::length(width);
        }
        let own = lengths(&self.source);
        for (property, raw) in own.into_iter().enumerate() {
            match asks(raw) {
                Some(Asked::Range) if property < MIN => {
                    let size = Dimension::calc(named(key, property));
                    set_size(&mut self.style, property, size);
                }
                Some(Asked::Range) => {
                    let bound = LengthPercentageAuto::calc(named(key, property));
                    set_bound(&mut self.style, property, bound);
                }
                Some(Asked::Content(_)) => {
                    let bound = self.content[property]
                        .map_or(LengthPercentageAuto::auto(), LengthPercentageAuto::length);
                    set_bound(&mut self.style, property, bound);
                }
                _ => {}
            }
        }
        // Taffy turns the size across a row or column into the one along it before
        // it looks at the bounds, and adds up the container from that. So it gets
        // the size with the bounds already in it.
        let Some(axis) = across
            .filter(|_| self.style.aspect_ratio.is_some() && !self.style.position.is_out_of_flow())
        else {
            return;
        };
        let bounds = lengths(&self.style);
        let limits = [bounds[MIN + axis], bounds[MAX + axis]];
        if !own[1 - axis].is_auto() || limits.iter().all(|raw| raw.is_auto()) {
            return;
        }
        if own[axis].tag() == CompactLength::LENGTH_TAG {
            // Known without the parent, so only bounds that are as well count here.
            let pixels =
                |raw: CompactLength| (raw.tag() == CompactLength::LENGTH_TAG).then(|| raw.value());
            let size =
                pixels(limits[1]).map_or(own[axis].value(), |max| own[axis].value().min(max));
            let size = pixels(limits[0]).map_or(size, |min| size.max(min));
            set_size(&mut self.style, axis, Dimension::length(size));
        } else if own[axis].tag() == CompactLength::PERCENT_TAG || asks(own[axis]).is_some() {
            let size = Dimension::calc(named(key, LIMITED + axis));
            set_size(&mut self.style, axis, size);
        }
    }
}

impl Tree {
    /// Records whether layout has to read a second style for this node.
    pub(crate) fn note_sizing(&mut self, id: NodeId) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let style = &node.computed.layout;
        node.uses_parent_size = super::uses_parent_size(style);
        node.sized = needs_sizing(style, node.uses_parent_size);
        if node.sized {
            let sized = self.sized.entry(key(id)).or_insert_with(|| Sized::new(id));
            if sized.id != id {
                *sized = Sized::new(id);
            }
        }
    }

    /// Brings the second styles up to date with the elements' own.
    pub(super) fn prepare_sized(&mut self) {
        if self.sized.is_empty() {
            return;
        }
        let mut styles = std::mem::take(&mut self.sized);
        styles.retain(|_, sized| {
            let Some(node) = self.nodes.get(sized.id).filter(|node| node.sized) else {
                return false;
            };
            sized.stale |= node.cache.is_empty();
            let ranges = node.computed.paint.ranges().copied().unwrap_or_default();
            if sized.source == node.computed.layout && sized.ranges == ranges && !sized.stale {
                return true;
            }
            sized.source = node.computed.layout.clone();
            for (at, content) in sized.content.iter_mut().enumerate() {
                if by_content(&sized.source, at).is_none() {
                    *content = None;
                }
            }
            sized.ranges = ranges;
            sized.build(self.across(sized.id));
            true
        });
        self.sized = styles;
    }

    /// The axis across the row or column a node stands in.
    fn across(&self, id: NodeId) -> Option<usize> {
        let parent = &self.box_parent(id)?.computed.layout;
        let row = matches!(
            parent.flex_direction,
            FlexDirection::Row | FlexDirection::RowReverse
        );
        (parent.display == Display::Flex).then(|| usize::from(row))
    }

    /// Measures the content of elements that are bounded by it. Returns whether a
    /// bound is another one than layout has just worked with.
    pub(super) fn measure_bounds(&mut self, text: &mut TextSystem, scale: f32) -> bool {
        if self.sized.is_empty() {
            return false;
        }
        let bounded: Vec<u32> = self
            .sized
            .iter()
            .filter(|(_, sized)| (0..6).any(|at| by_content(&sized.source, at).is_some()))
            .map(|(&key, _)| key)
            .collect();
        let mut changed = false;
        for key in bounded {
            changed |= self.measure_bound(key, text, scale);
        }
        changed
    }

    fn measure_bound(&mut self, key: u32, text: &mut TextSystem, scale: f32) -> bool {
        let Some(sized) = self.sized.get(&key) else {
            return false;
        };
        let id = sized.id;
        let room = self.box_parent(id).map_or(Size::ZERO, |parent| {
            let l = &parent.layout;
            Size::new(l.content_box_width(), l.content_box_height())
        });
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        let width = node.layout.size.width;
        if !sized.stale && sized.measured == (width, room.width) {
            return false;
        }
        let margin = node.layout.margin;
        let free = (room.width - margin.left - margin.right).max(0.0);
        let asked: [Option<Content>; 6] = std::array::from_fn(|at| by_content(&sized.source, at));
        // Its own bounds would get in the way.
        if let Some(sized) = self.sized.get_mut(&key) {
            for at in (MIN..6).filter(|&at| asked[at].is_some()) {
                set_bound(&mut sized.style, at, LengthPercentageAuto::auto());
            }
        }
        self.clear_cache(id);
        let mut measure = |known: Option<f32>, available| {
            let inputs = LayoutInput {
                run_mode: RunMode::ComputeSize,
                sizing_mode: SizingMode::ContentSize,
                axis: match known {
                    Some(_) => RequestedAxis::Vertical,
                    None => RequestedAxis::Horizontal,
                },
                known_dimensions: TSize {
                    width: known,
                    height: None,
                },
                known_dimensions_are_definite: TSize {
                    width: true,
                    height: true,
                },
                parent_size: TSize {
                    width: Some(room.width),
                    height: None,
                },
                available_space: TSize {
                    width: available,
                    height: AvailableSpace::MaxContent,
                },
                vertical_margins_are_collapsible: Line::FALSE,
            };
            let mut layout = LayoutTree {
                tree: self,
                text,
                scale,
            };
            layout.compute_child_layout(id.taffy(), inputs).size
        };
        let mut content = [None; 6];
        for (at, asked) in asked.into_iter().enumerate() {
            let Some(asked) = asked else { continue };
            content[at] = Some(if at % 2 == 1 {
                measure(Some(width), AvailableSpace::Definite(width)).height
            } else {
                let mut wide = |available| measure(None, available).width;
                match asked {
                    Content::Min => wide(AvailableSpace::MinContent),
                    Content::Max => wide(AvailableSpace::MaxContent),
                    Content::Fit => free
                        .min(wide(AvailableSpace::MaxContent))
                        .max(wide(AvailableSpace::MinContent)),
                }
            });
        }
        // Measured without its bounds, so nothing of it may be used again.
        self.clear_cache(id);
        let across = self.across(id);
        let Some(sized) = self.sized.get_mut(&key) else {
            return false;
        };
        let changed = content.iter().zip(&sized.content).any(|(new, old)| {
            new.zip(*old)
                .map_or(new.is_some() != old.is_some(), |(new, old)| {
                    (new - old).abs() > 0.01
                })
        });
        if changed {
            sized.content = content;
        }
        sized.stale = false;
        sized.measured = (width, room.width);
        sized.build(across);
        if changed {
            self.clear_caches_above(id);
        }
        changed
    }

    fn clear_cache(&mut self, id: NodeId) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.cache.clear();
        }
    }

    pub(super) fn clear_caches_above(&mut self, id: NodeId) {
        let mut next = Some(id);
        while let Some(node) = next.and_then(|id| self.nodes.get_mut(id)) {
            node.cache.clear();
            next = node.parent;
        }
    }
}

/// The style layout reads for a node.
pub(super) fn style_of<'a>(sized: &'a SizedStyles, id: NodeId, node: &'a Node) -> &'a taffy::Style {
    if node.sized
        && let Some(sized) = sized.get(&key(id))
    {
        return &sized.style;
    }
    &node.computed.layout
}
