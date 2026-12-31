//! Finding the sizes that elements glide to when `auto` is involved.

use crate::anim::NodeAnim;
use crate::text::TextSystem;
use crate::tree::{NodeId, Tree};
use mara_types::Size;
use std::time::Instant;

/// What gliding to the size of the content needs to know between layouts.
#[derive(Default)]
pub(crate) struct Fits {
    /// Something may be on its way to a size layout decides.
    pub any: bool,
    /// Something that decides such sizes may have changed since they were found.
    pub stale: bool,
    /// Elements whose size follows their content, with the size they had.
    pub following: rustc_hash::FxHashMap<NodeId, Option<Size>>,
    /// The window the last layout was for.
    viewport: Size,
}

impl Tree {
    /// Lays everything out once with each moving element where it is heading,
    /// and points those that glide to a size of the content there. Returns
    /// whether that took a layout.
    pub(super) fn aim_fits(
        &mut self,
        text: &mut TextSystem,
        viewport: Size,
        scale: f32,
        now: Option<Instant>,
    ) -> bool {
        if !self.fits.any {
            return false;
        }
        let fitting = |tree: &Self, id: &NodeId| {
            let node = tree.nodes.get(*id);
            node.and_then(|n| n.anim.as_ref())
                .is_some_and(|a| !a.fits.is_empty())
        };
        self.fits.any = self.animating.iter().any(|id| fitting(self, id));
        if !self.fits.any || !self.fits.stale {
            return false;
        }
        let mut shown = Vec::new();
        for id in self.animating.iter().copied().collect::<Vec<_>>() {
            if let Some(node) = self.nodes.get_mut(id)
                && let Some(anim) = &node.anim
                && node.computed.layout != anim.target.layout
            {
                let goal = anim.target.layout.clone();
                shown.push((id, std::mem::replace(&mut node.computed.layout, goal)));
                self.mark_layout(id);
            }
        }
        self.layout_once(text, viewport, scale);
        for (id, layout) in shown {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            node.computed.layout = layout;
            if let Some(anim) = &mut node.anim
                && !anim.fits.is_empty()
            {
                let size = node.layout.size;
                let count = anim.fits.len();
                anim.fits
                    .retain_mut(|fit| fit.aim((size.width, size.height), now));
                for fit in &anim.fits {
                    fit.hold(&mut node.computed);
                }
                if anim.fits.len() < count {
                    // There already: the next look at the style lets go of it.
                    self.mark_style(id);
                }
            }
            self.mark_layout(id);
        }
        self.fits.stale = false;
        true
    }

    /// Starts a glide where the content has made an element that follows it
    /// larger or smaller. Returns whether layout has to run again for it.
    pub(super) fn follow_content(&mut self, viewport: Size, now: Option<Instant>) -> bool {
        let resized = std::mem::replace(&mut self.fits.viewport, viewport) != viewport;
        if self.fits.following.is_empty() {
            return false;
        }
        let calm = resized || self.reduced_motion;
        let mut following = std::mem::take(&mut self.fits.following);
        let mut moved = Vec::new();
        following.retain(|&id, last| {
            let Some(node) = self.nodes.get_mut(id) else {
                return false;
            };
            let Some(timing) = crate::anim::follows(&node.computed.transitions) else {
                return false;
            };
            let size = Size::new(node.layout.size.width, node.layout.size.height);
            let before = last.replace(size).filter(|_| !calm);
            let slot = &mut node.anim;
            let (goal, started) =
                NodeAnim::follow(slot, &mut node.computed, before, size, timing, now);
            *last = Some(goal);
            if started {
                moved.push(id);
            }
            true
        });
        self.fits.following = following;
        for &id in &moved {
            self.animating.insert(id);
            self.fits.any = true;
            self.mark_layout(id);
        }
        !moved.is_empty()
    }
}
