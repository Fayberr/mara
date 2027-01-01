//! [`TestAppBuilder`]: configuration for a headless [`TestApp`].

use crate::app::{TestApp, from_parts};
use crate::fonts::default_fonts;
use crate::snapshot::default_snapshot_dir;
use mara_reactive::Scope;
use mara_scene::host::WindowContent;
use mara_types::{Color, Rect, Size, WindowEvent};
use mara_ui::{IntoElement, Ui, UiConfig};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

/// Default per-channel tolerance for PNG snapshot comparisons.
const DEFAULT_SNAPSHOT_TOLERANCE: u8 = 2;

/// Builder for [`TestApp`] with theme-independent defaults, a fake clock, and
/// embedded test fonts (never system fonts).
pub struct TestAppBuilder {
    size: Size,
    scale: f32,
    clear: Color,
    text_color: Color,
    font_size: f32,
    fonts: Vec<Vec<u8>>,
    verify_damage: bool,
    snapshot_dir: PathBuf,
    snapshot_tolerance: u8,
    reduced_motion: bool,
    look: Vec<WindowEvent>,
    screens: Vec<Rect>,
}

impl std::fmt::Debug for TestAppBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestAppBuilder")
            .field("size", &self.size)
            .field("scale", &self.scale)
            .field("verify_damage", &self.verify_damage)
            .field("snapshot_dir", &self.snapshot_dir)
            .field("snapshot_tolerance", &self.snapshot_tolerance)
            .finish_non_exhaustive()
    }
}

impl Default for TestAppBuilder {
    fn default() -> Self {
        Self {
            size: Size::new(800.0, 600.0),
            scale: 1.0,
            clear: Color::WHITE,
            text_color: Color::BLACK,
            font_size: 14.0,
            fonts: default_fonts(),
            verify_damage: true,
            snapshot_dir: default_snapshot_dir(),
            snapshot_tolerance: DEFAULT_SNAPSHOT_TOLERANCE,
            reduced_motion: false,
            look: Vec::new(),
            screens: Vec::new(),
        }
    }
}

impl TestAppBuilder {
    /// Mounts the UI as for a user who asked for less motion.
    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    /// Mounts the UI on a system with this accent color. To change it later, send
    /// `WindowEvent::AccentColorChanged` with [`TestApp::window_event`].
    pub fn accent_color(mut self, color: Color) -> Self {
        self.look.push(WindowEvent::AccentColorChanged(Some(color)));
        self
    }

    /// Mounts the UI on a system whose text is this much larger than normal. To change it
    /// later, send `WindowEvent::TextScaleChanged`.
    pub fn text_scale(mut self, scale: f32) -> Self {
        self.look.push(WindowEvent::TextScaleChanged(scale));
        self
    }

    /// Mounts the UI on a system with transparency effects turned off. To change it later,
    /// send `WindowEvent::LessTransparencyChanged`.
    pub fn less_transparency(mut self, less: bool) -> Self {
        self.look.push(WindowEvent::LessTransparencyChanged(less));
        self
    }

    /// Puts the window on a screen, so that overlays may leave it. `area` is in
    /// logical pixels from the window's top left corner, usually with a
    /// negative origin. Call it once per monitor.
    ///
    /// ```
    /// use mara_testing::{Rect, TestApp};
    /// use mara_ui::prelude::*;
    ///
    /// let app = TestApp::builder()
    ///     .size(200.0, 100.0)
    ///     .screen(Rect::new(-300.0, -200.0, 1280.0, 720.0))
    ///     .build(|_| column());
    /// assert!(app.popups().is_empty());
    /// ```
    pub fn screen(mut self, area: Rect) -> Self {
        self.screens.push(area);
        self
    }

    /// Sets the logical viewport size.
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.size = Size::new(width, height);
        self
    }

    /// Sets the physical pixels per logical pixel.
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Sets the window clear color.
    pub fn clear(mut self, color: Color) -> Self {
        self.clear = color;
        self
    }

    /// Sets the default inherited text color.
    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = color;
        self
    }

    /// Sets the default inherited font size in logical pixels.
    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = size;
        self
    }

    /// Registers an additional font file (TTF, OTF, or collection).
    pub fn font(mut self, data: Vec<u8>) -> Self {
        self.fonts.push(data);
        self
    }

    /// Enables or disables comparing every damage-based render against a full render.
    pub fn verify_damage(mut self, enabled: bool) -> Self {
        self.verify_damage = enabled;
        self
    }

    /// Overrides the directory where snapshots are stored (defaults to
    /// `$CARGO_MANIFEST_DIR/tests/snapshots`).
    pub fn snapshot_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.snapshot_dir = dir.into();
        self
    }

    /// Sets the maximum per-channel byte delta allowed by [`TestApp::snapshot`].
    pub fn snapshot_tolerance(mut self, tolerance: u8) -> Self {
        self.snapshot_tolerance = tolerance;
        self
    }

    /// Mounts `view` and renders the initial frame.
    pub fn build<E: IntoElement>(self, view: impl FnOnce(Scope) -> E) -> TestApp {
        let clock = Rc::new(Cell::new(Instant::now()));
        let read = clock.clone();
        let config = UiConfig {
            size: self.size,
            scale: self.scale,
            clear: self.clear,
            text_color: self.text_color,
            font_size: self.font_size,
            fonts: self.fonts,
            system_fonts: false,
            clock: Some(Rc::new(move || read.get())),
            reduced_motion: self.reduced_motion,
            motion_override: None,
            high_contrast: false,
        };
        let mut ui = Ui::new(view, config);
        for event in self.look {
            let _ = ui.handle(event);
        }
        // What is tested here is painted by the processor.
        #[cfg(feature = "3d")]
        let _ = ui.handle(WindowEvent::GraphicsCard(false));
        let mut app = from_parts(
            ui,
            clock,
            self.verify_damage,
            self.snapshot_dir,
            self.snapshot_tolerance,
        );
        if !self.screens.is_empty() {
            app.set_screens(&self.screens);
        }
        app
    }
}
