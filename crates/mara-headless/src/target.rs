//! Trait abstracting a mounted window target driven by [`crate::HeadlessSession`].

use mara_scene::host::WindowContent;
use mara_ui::Ui;

/// A mounted window whose UI tree and events can be driven headlessly.
///
/// Implemented for [`mara_ui::Ui`] directly and for the facade's `WindowHost`
/// so real apps using `use_window()` and `titlebar_*()` work unchanged.
pub trait HeadlessTarget: WindowContent {
    /// Immutable access to the underlying [`Ui`].
    fn ui(&self) -> &Ui;

    /// Mutable access to the underlying [`Ui`].
    fn ui_mut(&mut self) -> &mut Ui;

    /// Current window title (used for `--window <title>` and `--list-windows`).
    fn title(&self) -> &str;

    /// Updates the cached title when the app emits `HostRequest::SetTitle`.
    fn set_title_cache(&mut self, _title: &str) {}

    /// Polls live-reload state (e.g. `mara-dev` tweaks). Returns `true` if a
    /// reload or tweak changed since the previous call.
    fn dev_poll(&mut self) -> bool {
        false
    }
}

impl HeadlessTarget for Ui {
    fn ui(&self) -> &Ui {
        self
    }

    fn ui_mut(&mut self) -> &mut Ui {
        self
    }

    fn title(&self) -> &str {
        ""
    }
}
