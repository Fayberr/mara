//! The text engine of one window, within reach of its canvases.

use super::TextSystem;
use mara_scene::{GlyphBitmap, GlyphKey, GlyphSource};
use std::cell::{Cell, RefCell, RefMut};
use std::rc::Rc;

/// Layout and painting lock it for as long as they run. The closure of a canvas runs in an
/// effect, normally between those, and locks it for one text at a time.
#[derive(Clone)]
pub(crate) struct SharedText(Rc<Engine>);

struct Engine {
    system: RefCell<TextSystem>,
    /// Physical pixels per logical pixel, for whoever has no tree to ask.
    scale: Cell<f32>,
    /// The revision of the fonts that canvases were last drawn with.
    fonts: Cell<u32>,
}

impl SharedText {
    pub fn new(system: TextSystem, scale: f32) -> Self {
        Self(Rc::new(Engine {
            fonts: Cell::new(system.font_revision()),
            system: RefCell::new(system),
            scale: Cell::new(scale),
        }))
    }

    /// For the window itself, which never locks it twice.
    pub fn lock(&self) -> RefMut<'_, TextSystem> {
        self.0.system.borrow_mut()
    }

    /// For code that effects run, which a leaf can set off in the middle of layout.
    pub fn try_lock(&self) -> Option<RefMut<'_, TextSystem>> {
        self.0.system.try_borrow_mut().ok()
    }

    pub fn scale(&self) -> f32 {
        self.0.scale.get()
    }

    pub fn set_scale(&self, scale: f32) {
        self.0.scale.set(scale);
    }

    /// Whether fonts were added since this was last asked.
    pub fn fonts_changed(&self) -> bool {
        let now = self.lock().font_revision();
        self.0.fonts.replace(now) != now
    }
}

impl GlyphSource for SharedText {
    fn rasterize(&mut self, key: &GlyphKey) -> Option<GlyphBitmap> {
        self.lock().rasterize(key)
    }
}
