//! Overlays that leave their window. The host says where the screen has room,
//! placement decides, painting gives each such overlay a scene of its own, and
//! the host shows that scene in a small window. It is still one tree: popups
//! use the window's coordinates, which for them reach past its edges.

use crate::tree::NodeId;
use crate::ui::Ui;
use mara_scene::Scene;
use mara_scene::host::{AccessTreeUpdate, Frame, Popup, PopupContent};
use mara_types::Rect;
use std::time::Instant;

/// What a [`Ui`] knows about the screen around its window.
#[derive(Default)]
pub(crate) struct PopupState {
    /// As the host last reported them.
    areas: Vec<Rect>,
    /// Whether it has reported at all.
    told: bool,
    /// Each popup window has an accessibility tree of its own.
    pub split_access: bool,
    /// Set while nothing may leave the window: it is not the focused one, or
    /// not visible.
    blurred: bool,
    occluded: bool,
    /// What the last paint gave a window of its own, bottom first.
    pub layers: Vec<PopupLayer>,
    list: Vec<Popup>,
}

/// One painted popup.
pub(crate) struct PopupLayer {
    pub info: Popup,
    pub scene: Scene,
    /// The overlay's box in the window when `info.area` was chosen.
    pub anchored: Rect,
    /// The window's scale when it was.
    pub scale: f32,
}

impl PopupState {
    /// The areas popups may use now.
    fn allowed(&self) -> &[Rect] {
        match self.blurred || self.occluded {
            true => &[],
            false => &self.areas,
        }
    }

    pub fn set_layers(&mut self, layers: Vec<PopupLayer>) {
        self.list.clear();
        self.list.extend(layers.iter().map(|l| l.info));
        self.layers = layers;
    }
}

/// The area that holds the middle of `anchor`, or else the nearest one.
pub(crate) fn area_for(areas: &[Rect], anchor: Rect) -> Rect {
    let at = anchor.center();
    let distance = |area: &&Rect| {
        let x = at.x - at.x.clamp(area.x, area.right());
        let y = at.y - at.y.clamp(area.y, area.bottom());
        x * x + y * y
    };
    areas
        .iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .copied()
        .unwrap_or_default()
}

impl Ui {
    /// Lays out again when what popups may use has changed.
    pub(crate) fn refresh_popup_areas(&mut self) {
        // The host measures in window pixels, the tree in zoomed ones.
        let zoom = self.zoom;
        let allowed: Vec<Rect> = self
            .popups
            .allowed()
            .iter()
            .map(|a| Rect::new(a.x / zoom, a.y / zoom, a.width / zoom, a.height / zoom))
            .collect();
        if self.tree.popup_areas == allowed {
            return;
        }
        self.tree.popup_areas = allowed;
        for root in self.tree.overlay_roots() {
            if let Some(state) = self.tree.overlay_state_mut(root)
                && self.popups.allowed().is_empty()
            {
                state.popup = false;
            }
            self.tree.mark_layout(root);
        }
        if !self.tree.overlay_roots().is_empty() {
            self.tree.mark_layout(self.tree.root);
            self.tree.paint_dirty = true;
        }
    }

    /// The open overlays that have windows of their own, and their keys.
    pub(crate) fn popup_roots(&self) -> Vec<(NodeId, u64)> {
        self.tree
            .overlay_roots()
            .into_iter()
            .filter_map(|root| {
                let state = self.tree.overlay_state(root)?;
                (state.popup && !state.vanished).then_some((root, state.key))
            })
            .collect()
    }

    /// Closes, at once, what would close by itself and is in a popup.
    fn vanish_popups(&mut self) {
        let mut tooltip = false;
        for root in self.tree.overlay_roots() {
            let Some(state) = self.tree.overlay_state_mut(root) else {
                continue;
            };
            if !state.popup || !(state.options.dismiss_outside || state.options.passive) {
                continue;
            }
            state.vanished = true;
            tooltip |= state.options.passive;
            let open = state.open;
            open.set(false);
            self.tree.paint_dirty = true;
        }
        if tooltip {
            self.tooltip_close();
        }
    }

    pub(crate) fn popup_window_focused(&mut self, focused: bool) {
        if !focused {
            self.vanish_popups();
        }
        self.popups.blurred = !focused;
        self.refresh_popup_areas();
    }

    pub(crate) fn popup_window_occluded(&mut self, occluded: bool) {
        if occluded {
            self.vanish_popups();
        }
        self.popups.occluded = occluded;
        self.refresh_popup_areas();
    }
}

impl PopupContent for Ui {
    fn needs_popup_areas(&mut self, now: Instant) -> bool {
        if self.popups.told {
            return false;
        }
        self.update(Some(now));
        self.tree.popup_wanted
    }

    fn set_popup_translucency(&mut self, translucent: bool) {
        if self.tree.popup_square == translucent {
            self.tree.popup_square = !translucent;
            self.tree.paint_dirty = true;
        }
    }

    fn set_popup_areas(&mut self, areas: &[Rect]) {
        self.popups.told = true;
        if self.popups.areas != areas {
            self.popups.areas = areas.to_vec();
            self.refresh_popup_areas();
        }
    }

    fn split_access(&mut self) {
        if !self.popups.split_access {
            self.popups.split_access = true;
            self.tree.access_changed.set(true);
        }
    }

    fn take_popup_access_update(&mut self, id: u64, full: bool) -> Option<AccessTreeUpdate> {
        self.access_update(Some(id), full)
    }

    fn dismiss_popups(&mut self) {
        self.vanish_popups();
        self.finish_event(false);
    }

    fn popups(&self) -> &[Popup] {
        &self.popups.list
    }

    fn popup_frame(&mut self, id: u64) -> Option<Frame<'_>> {
        let layer = self.popups.layers.iter().find(|l| l.info.id == id)?;
        Some(Frame {
            scene: &layer.scene,
            glyphs: &mut self.text,
        })
    }
}
