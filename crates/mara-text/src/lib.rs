//! Text for Mara: layout through Parley, glyph bitmaps through FreeType or DirectWrite, and the
//! editing state of text fields.
//!
//! Lengths are logical pixels unless a name says otherwise; [`TextSystem`] shapes at the scale
//! given in [`Constraints`], so scenes receive physical pixels.
//!
//! ```
//! use mara_scene::Scene;
//! use mara_text::{Constraints, TextStyle, TextSystem};
//! use mara_types::{Color, Point};
//!
//! let mut system = TextSystem::new();
//! let layout = system.layout(&"Hello".into(), &TextStyle::default(), Constraints::width(200.0));
//! let mut scene = Scene::new((200, 40), Color::WHITE);
//! layout.paint(Point::new(4.0, 4.0), &mut scene);
//! ```

mod annotation;
mod boxes;
mod cache;
mod casing;
mod curve;
mod decoration;
mod editor;
mod ellipsis;
mod emphasis;
mod families;
mod fit;
mod font_style;
#[cfg(target_os = "linux")]
mod fontconfig;
mod fonts;
mod frame;
mod highlight;
mod hyphenation;
mod layout;
mod lines;
mod options;
mod outline;
mod paint;
mod paragraphs;
mod raster;
#[cfg(feature = "pdf")]
mod recorded;
mod relayout;
mod ruby;
mod shape;
mod source;
mod spacing;
mod system;
mod types;

pub use editor::{Document, Motion, OBJECT, Piece, TextEditor, TextObject, word_at};
pub use emphasis::{EmphasisMark, TextEmphasis};
pub use fit::TextFit;
pub use font_style::{EmojiPresentation, FontPalette, FontSizeAdjust};
pub use hyphenation::Hyphenator;
pub use layout::{PaintLayer, TextLayout};
pub use lines::{find_in_text, without_soft_hyphens};
pub use options::*;
pub use outline::GlyphShape;
pub use paint::SpanPaint;
#[cfg(feature = "pdf")]
pub use recorded::{FaceMetrics, FontFace, RunText};
pub use ruby::{Ruby, RubyPosition};
pub use spacing::HangingPunctuation;
pub use system::TextSystem;
pub use types::*;
