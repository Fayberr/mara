//! The popup windows of a [`TestApp`](crate::TestApp): pixel buffers instead
//! of windows.

use crate::snapshot::{Pixels, unpack_rgba};
use mara_cpu::{CpuRenderer, Damage, Target};
use mara_scene::DamageTracker;
use mara_scene::host::{Popup, WindowContent};
use mara_types::{Color, IntRect};
use mara_ui::Ui;
use std::collections::HashMap;

#[derive(Default)]
pub struct PopupScreens {
    pub list: Vec<Popup>,
    pub surfaces: HashMap<u64, Surface>,
}

impl std::fmt::Debug for PopupScreens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PopupScreens")
            .field("count", &self.list.len())
            .finish_non_exhaustive()
    }
}

pub struct Surface {
    pub pixels: Pixels,
    renderer: CpuRenderer,
    tracker: DamageTracker,
}

impl std::fmt::Debug for Surface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Surface")
            .field("width", &self.pixels.width)
            .field("height", &self.pixels.height)
            .finish_non_exhaustive()
    }
}

impl PopupScreens {
    /// Draws the popups of the frame just made, the way a host does.
    pub fn render(&mut self, ui: &mut Ui, verify: bool) {
        let Some(content) = ui.popup_content() else {
            return;
        };
        self.list = content.popups().to_vec();
        self.surfaces
            .retain(|id, _| self.list.iter().any(|p| p.id == *id));
        for popup in &self.list {
            let Some(frame) = content.popup_frame(popup.id) else {
                continue;
            };
            let (width, height) = frame.scene.size;
            assert_eq!(
                (width as i32, height as i32),
                (popup.area.width, popup.area.height),
                "popup scene and area differ"
            );
            let surface = self.surfaces.entry(popup.id).or_insert_with(|| Surface {
                pixels: Pixels::empty(),
                renderer: CpuRenderer::new(),
                tracker: DamageTracker::new(),
            });
            let mut damage = surface.tracker.update(frame.scene);
            if (surface.pixels.width, surface.pixels.height) != (width, height) {
                surface.pixels.width = width;
                surface.pixels.height = height;
                surface.pixels.data = vec![0; width as usize * height as usize];
                damage = Damage::Full;
            }
            surface.renderer.render(
                frame.scene,
                &damage,
                frame.glyphs,
                &mut Target::new(&mut surface.pixels.data, width, height),
            );
            if verify {
                let mut full = vec![0; surface.pixels.data.len()];
                CpuRenderer::new().render(
                    frame.scene,
                    &Damage::Full,
                    frame.glyphs,
                    &mut Target::new(&mut full, width, height),
                );
                assert!(
                    full == surface.pixels.data,
                    "damage render of popup {} differs from a full one: {damage:?}",
                    popup.id
                );
            }
        }
    }

    pub fn composite(&self, window: &Pixels, desktop: Color) -> (Pixels, (i32, i32)) {
        let own = IntRect::new(0, 0, window.width as i32, window.height as i32);
        let all = self.list.iter().fold(own, |all, popup| {
            IntRect::from_ltrb(
                all.x.min(popup.area.x),
                all.y.min(popup.area.y),
                all.right().max(popup.area.right()),
                all.bottom().max(popup.area.bottom()),
            )
        });
        let mut out = Pixels {
            width: all.width as u32,
            height: all.height as u32,
            data: vec![desktop.to_premul_bgra8(); all.width as usize * all.height as usize],
        };
        over(&mut out, window, (-all.x, -all.y));
        for popup in &self.list {
            if let Some(surface) = self.surfaces.get(&popup.id) {
                let at = (popup.area.x - all.x, popup.area.y - all.y);
                over(&mut out, &surface.pixels, at);
            }
        }
        (out, (-all.x, -all.y))
    }
}

/// Draws premultiplied `top` onto `under`, as the system's compositor does.
fn over(under: &mut Pixels, top: &Pixels, at: (i32, i32)) {
    for y in 0..top.height {
        for x in 0..top.width {
            let (tx, ty) = (at.0 + x as i32, at.1 + y as i32);
            if tx < 0 || ty < 0 || tx >= under.width as i32 || ty >= under.height as i32 {
                continue;
            }
            let [r, g, b, a] = unpack_rgba(top.data[(y * top.width + x) as usize]);
            let at = (ty as u32 * under.width + tx as u32) as usize;
            let [ur, ug, ub, ua] = unpack_rgba(under.data[at]);
            let mix = |s: u8, d: u8| {
                (u32::from(s) + (u32::from(d) * (255 - u32::from(a)) + 127) / 255).min(255) as u8
            };
            under.data[at] = u32::from_le_bytes([mix(b, ub), mix(g, ug), mix(r, ur), mix(a, ua)]);
        }
    }
}
