//! The names of the fonts a window was given, and the ones it asked for in vain.

use crate::ui::Ui;
use mara_reactive::Scope;
use mara_types::SharedStr;

#[derive(Clone)]
pub(crate) struct Registered(pub Vec<SharedStr>);

/// The family names of the fonts given to this window
/// ([`UiConfig::fonts`](crate::UiConfig::fonts)), as `font_family` takes them.
/// A font file names its family itself, and not always as its file name says.
/// Empty outside a window.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_reactive::Scope;
///
/// fn view(_cx: Scope) -> Element {
///     let names = font_families().join(", ");
///     text(format!("This window brought: {names}"))
/// }
/// # let ui = Ui::new(view, UiConfig::default());
/// ```
pub fn font_families() -> Vec<SharedStr> {
    Scope::current()
        .and_then(|cx| cx.use_context::<Registered>())
        .map_or_else(Vec::new, |registered| registered.0)
}

impl Ui {
    /// The family names of the fonts given to this window.
    pub fn font_families(&self) -> &[SharedStr] {
        &self.families
    }

    /// Says once for each font family name that no font has.
    pub(crate) fn report_unknown_families(&mut self) {
        let unknown = self.text.lock().take_unknown_families();
        for name in unknown {
            let known = self.families.join("\", \"");
            let given = if known.is_empty() {
                String::new()
            } else {
                format!("; the window's own fonts are \"{known}\"")
            };
            let message = format!("font family \"{name}\" matches no font{given}");
            #[cfg(debug_assertions)]
            eprintln!("mara-ui warning: {message}");
            self.tree.diagnostics.push(message.into());
        }
    }
}
