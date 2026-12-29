//! Headless Mara pictures and their checked-in visual references.

pub mod cases;
#[doc(hidden)]
pub mod image;
#[doc(hidden)]
pub mod reference;
#[doc(hidden)]
pub mod runner;

use mara_testing::TestApp;
use mara_ui::prelude::{Element, Scope};

/// Browser tolerances. The off-pixel share is between 0 and 1, and mean is in byte levels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// Share of pixels with any channel more than 32 levels away.
    pub off_pixels: f32,
    /// Mean absolute difference over all four channels and pixels.
    pub mean: f32,
}

impl Limits {
    /// Default for cases without text.
    pub const GRAPHICS: Self = Self {
        off_pixels: 0.001,
        mean: 0.36,
    };
    /// Default for text, allowing for rasterizer and hinting differences.
    pub const TEXT: Self = Self {
        off_pixels: 0.004,
        mean: 0.65,
    };
}

/// What to compare the prepared frame with.
#[derive(Clone, Copy, Debug)]
pub enum Check {
    /// A checked-in Chromium screenshot.
    Browser(Limits),
    /// A checked-in Mara snapshot, with the reason there is no browser equivalent.
    Own(&'static str),
}

/// One picture at a fixed logical size, scale and UI state.
#[derive(Clone, Copy, Debug)]
pub struct Case {
    pub id: &'static str,
    pub size: (u32, u32),
    pub scale: f32,
    pub view: fn(Scope) -> Element,
    pub html: &'static str,
    pub prepare: Option<fn(&mut TestApp)>,
    pub check: Check,
    animation: bool,
    default_limits: Limits,
    allowance: Option<&'static str>,
}

/// Starts a 240 by 160 visual case at scale 1, using graphics limits.
pub const fn case(id: &'static str, view: fn(Scope) -> Element, html: &'static str) -> Case {
    Case {
        id,
        size: (240, 160),
        scale: 1.0,
        view,
        html,
        prepare: None,
        check: Check::Browser(Limits::GRAPHICS),
        animation: false,
        default_limits: Limits::GRAPHICS,
        allowance: None,
    }
}

impl Case {
    /// Sets the logical viewport.
    pub const fn size(mut self, width: u32, height: u32) -> Self {
        self.size = (width, height);
        self
    }

    /// Sets the device scale.
    pub const fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Sets input or fake time before capture.
    pub const fn prepare(mut self, prepare: fn(&mut TestApp)) -> Self {
        self.prepare = Some(prepare);
        self
    }

    /// Marks a case intentionally captured during animation.
    pub const fn animation(mut self) -> Self {
        self.animation = true;
        self
    }

    /// Uses the measured defaults for text.
    pub const fn text(mut self) -> Self {
        self.default_limits = Limits::TEXT;
        if matches!(self.check, Check::Browser(_)) && self.allowance.is_none() {
            self.check = Check::Browser(Limits::TEXT);
        }
        self
    }

    /// Overrides browser limits with a case-specific written reason.
    pub const fn loosen(mut self, limits: Limits, reason: &'static str) -> Self {
        self.check = Check::Browser(limits);
        self.allowance = Some(reason);
        self
    }

    /// Uses a Mara snapshot for a picture with no browser equivalent.
    pub const fn own(mut self, reason: &'static str) -> Self {
        self.check = Check::Own(reason);
        self.allowance = None;
        self
    }

    /// Shows a case's written tolerance allowance, if any.
    pub const fn allowance(&self) -> Option<&'static str> {
        self.allowance
    }

    /// Mounts the picture with the bundled test fonts and applies its setup.
    pub fn mount(&self) -> TestApp {
        let mut app = TestApp::builder()
            .size(self.size.0 as f32, self.size.1 as f32)
            .scale(self.scale)
            .build(self.view);
        if let Some(prepare) = self.prepare {
            prepare(&mut app);
        }
        app
    }

    /// Checks that a still picture has no pending work.
    pub fn assert_idle(&self, app: &mut TestApp) {
        if !self.animation {
            app.assert_idle();
        }
    }

    fn validate(&self) -> Result<(), String> {
        if !valid_id(self.id) {
            return Err(format!("invalid case id {:?}", self.id));
        }
        if self.size.0 == 0 || self.size.1 == 0 || !self.scale.is_finite() || self.scale <= 0.0 {
            return Err(format!("{}: invalid viewport or scale", self.id));
        }
        match self.check {
            Check::Browser(limits) => {
                if !(0.0..=1.0).contains(&limits.off_pixels)
                    || !(0.0..=255.0).contains(&limits.mean)
                {
                    return Err(format!("{}: invalid browser limits", self.id));
                }
                if (limits.off_pixels > self.default_limits.off_pixels
                    || limits.mean > self.default_limits.mean
                    || self.allowance.is_some())
                    && self.allowance.is_none_or(|reason| reason.trim().is_empty())
                {
                    return Err(format!(
                        "{}: loosened limits need a written reason",
                        self.id
                    ));
                }
            }
            Check::Own(reason) if reason.trim().is_empty() => {
                return Err(format!("{}: own snapshot needs a written reason", self.id));
            }
            Check::Own(_) => {}
        }
        Ok(())
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.split('-').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}
