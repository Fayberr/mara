use crate::tree::NodeId;
use crate::ui::Ui;
use mara_scene::Shape;
use mara_scene::host::native::{MountedView, NativeFocus, Placement};
use mara_types::{Corners, Homography, Insets, Point, Rect};
use slotmap::Key;

impl Ui {
    pub(crate) fn mounted_native_views(&self) -> Vec<MountedView> {
        self.tree
            .leaf
            .native
            .iter()
            .map(|(&id, view)| MountedView {
                id: id.data().as_ffi(),
                view: view.clone(),
                placement: self.native_placement(id),
            })
            .collect()
    }

    fn native_placement(&self, id: NodeId) -> Option<Placement> {
        let node = self.tree.nodes.get(id)?;
        if self.tree.leaf.window_occluded || node.inherited.disabled {
            return None;
        }
        let item = self
            .display
            .items
            .iter()
            .find(|i| i.node == id && i.part.is_none())?;
        let (size, scale) = self.viewport();
        let outer = physical(item.shape, item.forward, scale)?;
        let b = node.layout.border;
        let p = node.layout.padding;
        let content = Shape::rect(item.shape.rect.inset(Insets::new(
            b.top + p.top,
            b.right + p.right,
            b.bottom + p.bottom,
            b.left + p.left,
        )));
        let bounds = physical(content, item.forward, scale)?.rect;
        let viewport = Rect::new(0.0, 0.0, size.width * scale, size.height * scale);
        let mut visible = bounds.intersect(viewport)?;
        let mut rounded_clips = Vec::new();
        if outer.radii != Corners::ZERO {
            rounded_clips.push(outer);
        }
        let mut clip = item.clip;
        while let Some(index) = clip {
            let item = self.display.clips.get(index as usize)?;
            let crate::paint::HitClipGeom::Shape(raw) = &item.geom else {
                return None;
            };
            let shape = physical(*raw, item.inverse.inverse()?, scale)?;
            visible = visible.intersect(shape.rect)?;
            if shape.radii != Corners::ZERO {
                rounded_clips.push(shape);
            }
            clip = item.parent;
        }
        // Only what paints above can cover it. A view inside an overlay is not
        // covered by that overlay, or by the ones under it.
        let overlays = self.tree.overlay_roots();
        let above = self
            .tree
            .path_to(id)
            .iter()
            .find_map(|node| overlays.iter().position(|root| root == node))
            .map_or(0, |own| own + 1);
        let covered = overlays[above..].iter().any(|&overlay| {
            self.tree
                .overlay_state(overlay)
                .is_none_or(|state| !state.popup)
                && self.is_visible(overlay)
                && self.bounds(overlay).is_some_and(|rect| {
                    let rect = Rect::new(
                        rect.x * scale,
                        rect.y * scale,
                        rect.width * scale,
                        rect.height * scale,
                    );
                    rect.intersect(visible).is_some()
                })
        });
        Some(Placement {
            bounds,
            visible,
            rounded_clips,
            covered,
            focused: self.input.focus == Some(id),
            focus_backward: match self.tree.leaf.passed_focus {
                Some((to, backward)) if to == id => backward,
                _ => node.interaction.focus_visible && self.modifiers.shift,
            },
        })
    }

    pub(crate) fn sync_native_focus(&mut self) {
        let event = self
            .tree
            .leaf
            .native
            .iter()
            .find_map(|(&id, view)| view.take_focus().map(|event| (id, event)));
        if let Some((id, event)) = event.filter(|(id, _)| self.focusable(*id)) {
            match event {
                NativeFocus::Entered => self.set_focus(Some(id), false),
                NativeFocus::Next | NativeFocus::Previous => {
                    if self.input.focus == Some(id) {
                        let backward = event == NativeFocus::Previous;
                        self.focus_next(backward);
                        self.tree.leaf.passed_focus = self.input.focus.map(|to| (to, backward));
                    }
                }
            }
        }
    }
}

fn physical(shape: Shape, transform: Homography, scale: f32) -> Option<Shape> {
    let [a, b, _, d, e, _, g, h, i] = transform.0;
    if b != 0.0 || d != 0.0 || g != 0.0 || h != 0.0 || i != 1.0 || a <= 0.0 || e <= 0.0 {
        return None;
    }
    let from = transform.transform_point(shape.rect.origin())?;
    let to = transform.transform_point(Point::new(shape.rect.right(), shape.rect.bottom()))?;
    let rect = Rect::from_ltrb(
        (from.x * scale).round(),
        (from.y * scale).round(),
        (to.x * scale).round(),
        (to.y * scale).round(),
    );
    let r = shape.normalized_radii();
    let radius = scale * a.min(e);
    Some(Shape::new(
        rect,
        Corners::new(
            r.top_left * radius,
            r.top_right * radius,
            r.bottom_right * radius,
            r.bottom_left * radius,
        ),
        shape.smoothing,
    ))
}
