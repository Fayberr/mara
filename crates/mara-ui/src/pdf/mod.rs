//! Documents made of elements, written as PDF files. Available with `pdf`.
//!
//! Text stays text and shapes stay sharp. A page is written as soon as it is full, so a long
//! document takes no more memory than its largest block.
//!
//! ```
//! use mara_ui::pdf::{self, Document, Paper, mm};
//! use mara_ui::prelude::*;
//!
//! # fn main() -> Result<(), pdf::Error> {
//! let mut file = Vec::new();
//! let summary = Document::new(Paper::A4)
//!     .margins(mm(20.0))
//!     .title("Notes")
//!     .footer(|page| text(format!("Page {} of {}", page.number, page.count)))
//!     .write(&mut file, |flow| {
//!         flow.heading(text("Notes").font_size(28.0))?;
//!         flow.add(text("A paragraph goes on on the next page where it has to."))?;
//!         flow.add(pdf::link("https://example.com", text("More")))
//!     })?;
//! assert_eq!(summary.pages, 1);
//! # Ok(())
//! # }
//! ```

mod block;
mod border;
mod breaks;
mod canvas;
mod cff;
mod file;
mod flow;
mod font;
mod glyphs;
mod layers;
mod painter;
mod picture;
mod shade;

pub use flow::Flow;

use crate::bounds::BoundsRef;
use crate::element::{Element, Interactive, IntoElement};
use crate::ui::UiConfig;
use mara_reactive::Scope;
use mara_types::{Insets, SharedStr, Size};
use std::cell::RefCell;
use std::fmt;
use std::io::Write;
use std::rc::Rc;

/// Logical pixels in a length on paper. 96 of them are an inch.
pub const fn mm(length: f32) -> f32 {
    length * 96.0 / 25.4
}

/// The size of a page in logical pixels.
///
/// ```
/// use mara_ui::pdf::{Paper, mm};
/// let ticket = Paper::new(mm(80.0), mm(200.0));
/// assert!(Paper::A4.landscape().width > Paper::A4.width);
/// # let _ = ticket;
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paper {
    pub width: f32,
    pub height: f32,
}

impl Paper {
    pub const A3: Self = Self::new(mm(297.0), mm(420.0));
    pub const A4: Self = Self::new(mm(210.0), mm(297.0));
    pub const A5: Self = Self::new(mm(148.0), mm(210.0));
    pub const LETTER: Self = Self::new(816.0, 1056.0);
    pub const LEGAL: Self = Self::new(816.0, 1344.0);

    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }

    /// The same paper with its long side across.
    pub fn landscape(self) -> Self {
        Self::new(self.width.max(self.height), self.width.min(self.height))
    }

    fn size(self) -> Size {
        Size::new(self.width, self.height)
    }
}

/// Which page a header or footer is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    /// Counted from 1.
    pub number: usize,
    /// How many there are.
    pub count: usize,
}

/// What was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub pages: usize,
}

/// A document could not be written.
#[derive(Debug)]
pub enum Error {
    /// The paper or its margins are no usable size, or larger than the 200 inches a file
    /// can state.
    Paper,
    /// Header, footer and repeated headings leave no room on a page, or a header or footer
    /// needs more than it did before the number of pages was known.
    NoRoom { page: usize },
    /// Nothing was added.
    Empty,
    /// A block, a picture or the file is too large.
    TooLarge,
    /// A picture could not be stored.
    Picture(crate::export::Error),
    /// The file could not be written.
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Paper => out.write_str("paper size or margins are out of range"),
            Self::NoRoom { page } => write!(out, "no room for content on page {page}"),
            Self::Empty => out.write_str("the document has no content"),
            Self::TooLarge => out.write_str("the document or a part of it is too large"),
            Self::Picture(error) => write!(out, "could not store a picture: {error}"),
            Self::Io(error) => write!(out, "could not write the document: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Picture(error) => Some(error),
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

type EdgeFn = Box<dyn Fn(Page) -> Element>;
type AddressFn = Box<dyn Fn(u64) -> Option<SharedStr>>;

/// Paper, margins and everything else that is the same on all pages.
pub struct Document {
    paper: Paper,
    margins: Insets,
    header: Option<EdgeFn>,
    footer: Option<EdgeFn>,
    gap: f32,
    title: Option<SharedStr>,
    author: Option<SharedStr>,
    language: Option<SharedStr>,
    address: Option<AddressFn>,
    resolution: f32,
    ui: UiConfig,
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document")
            .field("paper", &self.paper)
            .field("margins", &self.margins)
            .finish_non_exhaustive()
    }
}

impl Document {
    /// Pages with margins of 20 mm.
    pub fn new(paper: Paper) -> Self {
        Self {
            paper,
            margins: mm(20.0).into(),
            header: None,
            footer: None,
            gap: 0.0,
            title: None,
            author: None,
            language: None,
            address: None,
            resolution: 300.0,
            ui: UiConfig::default(),
        }
    }

    /// The space around header, content and footer, in logical pixels.
    pub fn margins(mut self, margins: impl Into<Insets>) -> Self {
        self.margins = margins.into();
        self
    }

    /// What is above the content of every page.
    ///
    /// It is laid out twice: to find its height when the page starts, with a made up
    /// [`count`](Page::count) of at least 999, and with the real one at the end. If its height
    /// depends on that number, give it a fixed one.
    pub fn header<E: IntoElement>(mut self, header: impl Fn(Page) -> E + 'static) -> Self {
        self.header = Some(Box::new(move |page| header(page).into_element()));
        self
    }

    /// What is below the content of every page. See [`header`](Self::header).
    pub fn footer<E: IntoElement>(mut self, footer: impl Fn(Page) -> E + 'static) -> Self {
        self.footer = Some(Box::new(move |page| footer(page).into_element()));
        self
    }

    /// The space between blocks, in logical pixels.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
        self
    }

    /// The title that viewers show in place of the file name.
    pub fn title(mut self, title: impl Into<SharedStr>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn author(mut self, author: impl Into<SharedStr>) -> Self {
        self.author = Some(author.into());
        self
    }

    /// The language of the text as a tag such as `en` or `de-CH`, for screen readers.
    pub fn language(mut self, language: impl Into<SharedStr>) -> Self {
        self.language = Some(language.into());
        self
    }

    /// Where the links of styled text lead, by the id they have there.
    pub fn link_targets(mut self, to: impl Fn(u64) -> Option<SharedStr> + 'static) -> Self {
        self.address = Some(Box::new(to));
        self
    }

    /// Pixels per inch of what has to become a picture, from 72 to 1200. The default is 300.
    /// Edges of boxes are placed on the same grid.
    pub fn resolution(mut self, pixels: f32) -> Self {
        if pixels.is_finite() {
            self.resolution = pixels.clamp(72.0, 1200.0);
        }
        self
    }

    /// Fonts, text color and font size. Size, scale, background and clock are not used.
    pub fn ui(mut self, config: UiConfig) -> Self {
        self.ui = config;
        self
    }

    /// The room inside the margins.
    fn body(&self) -> Result<Size, Error> {
        // 200 inches, more than which a file cannot state.
        let sound = |v: f32| (1.0..=19_200.0).contains(&v);
        let m = self.margins;
        let margins = [m.top, m.right, m.bottom, m.left];
        let size = Size::new(
            self.paper.width - m.left - m.right,
            self.paper.height - m.top - m.bottom,
        );
        let fits = sound(self.paper.width)
            && sound(self.paper.height)
            && margins.iter().all(|&v| v.is_finite() && v >= 0.0)
            && size.width >= 1.0
            && size.height >= 1.0;
        if fits { Ok(size) } else { Err(Error::Paper) }
    }

    /// Writes the document. `content` adds its blocks in order.
    ///
    /// The same content with the same fonts gives the same bytes. After an error the output
    /// holds the start of a file, which is of no use.
    pub fn write(
        &self,
        mut out: impl Write,
        content: impl FnOnce(&mut Flow<'_>) -> Result<(), Error>,
    ) -> Result<Summary, Error> {
        flow::write(self, &mut out, Box::new(content))
    }
}

/// What the document has to know about an element beyond what it looks like.
#[derive(Clone, Debug)]
pub(crate) enum Mark {
    Link(SharedStr),
    Keep,
    Break,
    WithNext,
}

/// The marked elements of a document, which are found by where they were painted.
#[derive(Clone, Default)]
pub(crate) struct Marks(Rc<RefCell<Vec<(BoundsRef, Mark)>>>);

impl Marks {
    fn mark(&self, element: Element, mark: Mark) -> Element {
        let place = BoundsRef::default();
        self.0.borrow_mut().push((place.clone(), mark));
        element.bounds_into(&place)
    }
}

fn mark(element: impl IntoElement, mark: Mark) -> Element {
    let element = element.into_element();
    match Scope::current().and_then(Scope::use_context::<Marks>) {
        Some(marks) => marks.mark(element, mark),
        None => element,
    }
}

/// Makes an element lead to an address. Outside a document it changes nothing, as do the
/// other functions here.
pub fn link(to: impl Into<SharedStr>, element: impl IntoElement) -> Element {
    mark(element, Mark::Link(to.into()))
}

/// Keeps an element on one page, unless it is higher than one.
pub fn keep(element: impl IntoElement) -> Element {
    mark(element, Mark::Keep)
}

/// Starts a new page before an element inside a block.
pub fn break_before(element: impl IntoElement) -> Element {
    mark(element, Mark::Break)
}

/// Keeps an element on the same page as the start of what is below it in the same block.
pub fn with_next(element: impl IntoElement) -> Element {
    mark(element, Mark::WithNext)
}
