//! Where an element is on screen, for code that has to place things beside it
//! or work out which one the pointer is between.

use crate::tree::NodeId;
use crate::tree::Tree;
use mara_types::Rect;
use std::cell::Cell;
use std::rc::Rc;

/// The place of an element in its window, as last painted. Attach it with
/// [`bounds_into`](crate::Interactive::bounds_into) and read it in handlers.
///
/// It is `None` until the element has been painted, and again once it is gone
/// or culled because nothing of it can show. Scrolling is included, so a row
/// scrolled partly out of its list reports coordinates outside the list.
///
/// ```
/// use mara_ui::prelude::*;
/// let place = BoundsRef::default();
/// let card = row().bounds_into(&place).on_click({
///     let place = place.clone();
///     move || println!("{:?}", place.get())
/// });
/// ```
#[derive(Clone, Debug, Default)]
pub struct BoundsRef(Rc<Cell<Option<Rect>>>);

impl BoundsRef {
    /// The border box in logical window pixels.
    pub fn get(&self) -> Option<Rect> {
        self.0.get()
    }

    pub(crate) fn set(&self, rect: Option<Rect>) {
        self.0.set(rect);
    }
}

impl Tree {
    /// Forgets every tracked place, before painting sets those still there.
    pub(crate) fn forget_bounds(&mut self) {
        for &id in &self.bounded {
            if let Some(node) = self.nodes.get(id) {
                node.bounds.iter().for_each(|b| b.set(None));
            }
        }
    }

    pub(crate) fn track_bounds(&mut self, id: NodeId, bounds: Vec<BoundsRef>) {
        if bounds.is_empty() {
            return;
        }
        self.bounded.insert(id);
        if let Some(node) = self.nodes.get_mut(id) {
            node.bounds = bounds;
        }
    }
}
