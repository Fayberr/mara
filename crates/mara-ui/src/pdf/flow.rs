//! Puts blocks on pages, one after the other, and writes each page when it is full.

use super::block::{Block, Press};
use super::breaks::{Cut, Rank, Span};
use super::canvas::{Canvas, Resources};
use super::file::{self, File, Num, Ref, matrix};
use super::painter::{Painter, Shared};
use super::{Document, Error, Mark, Page, Summary};
use crate::element::{Element, IntoElement};
use crate::style::Styled;
use crate::views::column;
use mara_reactive::with_owner;
use mara_scene::{FillRule, Image};
use mara_types::{Affine, Rect, Size};
use std::fmt::Write as _;
use std::io::Write;
use std::sync::Arc;

/// Points per logical pixel.
const POINT: f32 = 0.75;
/// The least room for content, in logical pixels.
const LEAST: f32 = 16.0;

/// The page that is being filled.
struct Open {
    canvas: Canvas,
    header: f32,
    footer: f32,
    /// Room for content.
    body: f32,
    /// Where the next block goes, from the top of that room.
    cursor: f32,
    /// Where the content starts, below a repeated table heading.
    start: f32,
    links: Vec<Ref>,
    needs_paper: bool,
}

/// A page that is in the file, apart from its header and footer.
struct Done {
    content: Ref,
    resources: Resources,
    header: f32,
    footer: f32,
    links: Vec<Ref>,
}

/// Takes the content of a document, block by block. See [`Document::write`].
pub struct Flow<'a> {
    document: &'a Document,
    press: Press,
    shared: Shared<'a>,
    scale: f32,
    open: Option<Open>,
    done: Vec<Done>,
    /// Waiting for what they stay with.
    headings: Vec<Element>,
}

impl std::fmt::Debug for Flow<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Flow")
            .field("pages", &self.done.len())
            .finish_non_exhaustive()
    }
}

pub(super) fn write(
    document: &Document,
    out: &mut dyn Write,
    content: Content<'_>,
) -> Result<Summary, Error> {
    let scale = document.resolution / 96.0;
    let body = document.body()?;
    let press = Press::new(document.ui.clone(), body, scale);
    let shared = Shared::new(File::new(out)?, press.text());
    let mut flow = Flow {
        document,
        press,
        shared,
        scale,
        open: None,
        done: Vec::new(),
        headings: Vec::new(),
    };
    with_owner(flow.press.scope(), || content(&mut flow))?;
    flow.finish()
}

impl Flow<'_> {
    /// Puts an element below the last one. It goes on on the next page where it does not fit:
    /// between lines of text and between children, but not through them.
    ///
    /// Everything is there at once, so pictures have to be loaded before.
    pub fn add(&mut self, element: impl IntoElement) -> Result<(), Error> {
        let element = element.into_element();
        let element = self.with_headings(element);
        self.block(element)
    }

    /// Puts an element that stays on the same page as the start of what comes next.
    pub fn heading(&mut self, element: impl IntoElement) -> Result<(), Error> {
        self.headings.push(element.into_element());
        Ok(())
    }

    /// Goes on at the top of a new page. Does nothing on a page that is still empty.
    pub fn page_break(&mut self) -> Result<(), Error> {
        self.flush()?;
        match &self.open {
            Some(open) if open.cursor > 0.0 => self.close(),
            _ => Ok(()),
        }
    }

    /// Puts rows below each other, each in one piece if a page is high enough, and repeats
    /// `head` above them on every page. Rows are taken one at a time, so there can be any
    /// number of them.
    ///
    /// Each row is laid out alone. For columns that line up, give the cells of all rows the
    /// same widths, such as with [`grid`](crate::grid) and the same tracks.
    pub fn table<E: IntoElement>(
        &mut self,
        head: impl Fn() -> Element,
        rows: impl IntoIterator<Item = E>,
    ) -> Result<(), Error> {
        let mut rows = rows.into_iter().map(IntoElement::into_element);
        self.rows(&head, &mut rows)
    }

    /// Takes the picture from the bytes of its JPEG file where `image` is shown, instead of
    /// storing its pixels again. Call it before the image is added. Bytes that are not such a
    /// file, or that have another size, are ignored.
    pub fn original(&mut self, image: &Image, file: impl Into<Arc<[u8]>>) {
        self.shared.originals.insert(image.id, file.into());
    }

    /// Pages that are finished so far.
    pub fn finished_pages(&self) -> usize {
        self.done.len()
    }

    fn with_headings(&mut self, element: Element) -> Element {
        if self.headings.is_empty() {
            return element;
        }
        let marks = self.press.marks.clone();
        let headings = std::mem::take(&mut self.headings).into_iter();
        column()
            .gap(self.document.gap)
            .children(headings.map(move |h| marks.mark(h, Mark::WithNext)))
            .child(element)
    }

    /// Puts headings that nothing came after.
    fn flush(&mut self) -> Result<(), Error> {
        match self.headings.pop() {
            Some(last) => {
                let element = self.with_headings(last);
                self.block(element)
            }
            None => Ok(()),
        }
    }

    fn block(&mut self, element: Element) -> Result<(), Error> {
        self.press.forget();
        let block = self.lay_out(element)?;
        self.put(&block, self.document.gap, None)
    }

    fn rows(
        &mut self,
        head: &dyn Fn() -> Element,
        rows: &mut dyn Iterator<Item = Element>,
    ) -> Result<(), Error> {
        self.press.forget();
        let element = self.with_headings(head());
        let first = self.lay_out_whole(element)?;
        let Some(row) = rows.next() else {
            return self.put(&first, self.document.gap, None);
        };
        let row = self.lay_out_whole(row)?;
        let open = self.page()?;
        let (left, body) = (open.body - open.cursor, open.body);
        let fresh = open.cursor <= 0.0;
        // A row higher than a page starts below the heading wherever it is.
        let together = first.breaks.height + row.breaks.height;
        let wanted = if together <= body {
            together
        } else {
            first.breaks.height + LEAST * 3.0
        };
        if !fresh && wanted + self.document.gap > left {
            self.close()?;
        }
        self.put(&first, self.document.gap, None)?;
        self.put(&row, 0.0, Some(head))?;
        for row in rows {
            self.press.forget();
            let row = self.lay_out_whole(row)?;
            self.put(&row, 0.0, Some(head))?;
        }
        Ok(())
    }

    fn lay_out(&mut self, element: Element) -> Result<Block, Error> {
        self.press
            .lay_out(element, self.document.address.as_deref())
    }

    fn lay_out_whole(&mut self, element: Element) -> Result<Block, Error> {
        let mut block = self.lay_out(element)?;
        block.breaks.spans.push(Span {
            top: 0.0,
            bottom: block.breaks.height,
            rank: Rank::Kept,
        });
        Ok(block)
    }

    /// The page to put things on. Its header and footer are measured here and drawn last.
    fn page(&mut self) -> Result<&mut Open, Error> {
        if self.open.is_none() {
            let number = self.done.len() + 1;
            let page = Page {
                number,
                count: number.max(999),
            };
            let header = self.edge_height(self.document.header.as_deref(), page)?;
            let footer = self.edge_height(self.document.footer.as_deref(), page)?;
            let body = self.document.body()?.height - header - footer;
            if body.is_nan() || body < LEAST {
                return Err(Error::NoRoom { page: number });
            }
            self.open = Some(Open {
                canvas: Canvas::new(self.to_paper()),
                header,
                footer,
                body,
                cursor: 0.0,
                start: 0.0,
                links: Vec::new(),
                needs_paper: false,
            });
        }
        self.open.as_mut().ok_or(Error::Empty)
    }

    fn edge_height(&mut self, edge: Edge<'_>, page: Page) -> Result<f32, Error> {
        match edge {
            Some(edge) => {
                let element = with_owner(self.press.scope(), || edge(page));
                Ok(self.lay_out(element)?.breaks.height)
            }
            None => Ok(0.0),
        }
    }

    /// From pixels of a scene, with y down, to points from the bottom left of the paper.
    fn to_paper(&self) -> Affine {
        let unit = POINT / self.scale;
        let height = self.document.paper.height * POINT;
        Affine::new(unit, 0.0, 0.0, -unit, 0.0, height)
    }

    fn put(
        &mut self,
        block: &Block,
        gap: f32,
        head: Option<&dyn Fn() -> Element>,
    ) -> Result<(), Error> {
        let mut from = 0.0;
        loop {
            let number = self.done.len() + 1;
            let open = self.page()?;
            let fresh = open.cursor <= open.start;
            let above = if fresh || from > 0.0 { 0.0 } else { gap };
            let room = open.body - open.cursor - above;
            let whole = open.body - open.start;
            if whole < LEAST {
                return Err(Error::NoRoom { page: number });
            }
            let cut = if room > 0.0 {
                block.breaks.cut(from, room, whole, fresh)
            } else {
                Cut::Later
            };
            match cut {
                Cut::End => {
                    self.draw(block, above, from, block.breaks.height)?;
                    return Ok(());
                }
                Cut::At(to, next) => {
                    self.draw(block, above, from, to)?;
                    from = next;
                }
                Cut::Later => {}
            }
            self.close()?;
            if let Some(head) = head {
                let element = head();
                let head = self.lay_out_whole(element)?;
                let open = self.page()?;
                if head.breaks.height > open.body - LEAST {
                    return Err(Error::NoRoom { page: number + 1 });
                }
                self.draw(&head, 0.0, 0.0, head.breaks.height)?;
                let open = self.page()?;
                open.start = open.cursor;
            }
        }
    }

    /// Draws a stretch of a block where the page goes on.
    fn draw(&mut self, block: &Block, above: f32, from: f32, to: f32) -> Result<(), Error> {
        let margin = self.document.margins.top;
        let open = self.page()?;
        open.cursor += above;
        let top = margin + open.header + open.cursor;
        open.cursor += to - from;
        let mut open = self.open.take().ok_or(Error::Empty)?;
        let drawn = self.draw_at(block, top, (from, to), &mut open);
        self.open = Some(open);
        drawn
    }

    fn draw_at(
        &mut self,
        block: &Block,
        top: f32,
        (from, to): (f32, f32),
        open: &mut Open,
    ) -> Result<(), Error> {
        let (left, paper, s) = (self.document.margins.left, self.document.paper, self.scale);
        let (starts, ends) = (from <= 0.0, to >= block.breaks.height);
        // Shadows may reach into the margins, but nothing goes past a cut.
        let upper = if starts { from - top } else { from };
        let lower = if ends { from - top + paper.height } else { to };
        let region = Rect::new(
            -left * s,
            upper * s,
            paper.width * s,
            (lower - upper).max(0.0) * s,
        );
        let mut canvas = std::mem::take(&mut open.canvas);
        let base = canvas.base;
        let place = Affine::translate(left * s, (top - from) * s);
        canvas.save();
        canvas.transform(place);
        canvas.base = base * place;
        let sliced = !(starts && ends);
        if sliced {
            canvas.rect(region);
            canvas.clip(FillRule::NonZero);
        }
        let mut painter = Painter::new(&mut self.shared, canvas, &block.ops, region, sliced);
        painter.paint(0..block.ops.len())?;
        open.needs_paper |= painter.needs_paper;
        canvas = painter.canvas;
        canvas.restore();
        canvas.base = base;
        open.canvas = canvas;
        for (r, to_address) in &block.links {
            let (y0, y1) = (r.y.max(from), r.bottom().min(to));
            if y1 <= y0 {
                continue;
            }
            let x = |v: f32| Num((left + v) * POINT);
            let y = |v: f32| Num((paper.height - (top + v - from)) * POINT);
            let link = self.shared.file.add(&format!(
                "<</Type/Annot/Subtype/Link/Rect[{} {} {} {}]/Border[0 0 0]/F 4\
                 /A<</S/URI/URI{}>>>>",
                x(r.x),
                y(y1),
                x(r.right()),
                y(y0),
                file::ascii(to_address),
            ))?;
            open.links.push(link);
        }
        Ok(())
    }

    /// Writes the page that is open.
    fn close(&mut self) -> Result<(), Error> {
        let Some(open) = self.open.take() else {
            return Ok(());
        };
        let content = self.stream(&open.canvas, open.needs_paper)?;
        self.done.push(Done {
            content,
            resources: open.canvas.resources,
            header: open.header,
            footer: open.footer,
            links: open.links,
        });
        Ok(())
    }

    fn stream(&mut self, canvas: &Canvas, needs_paper: bool) -> Result<Ref, Error> {
        let Size { width, height } = self.document.paper.size();
        let mut code = String::new();
        if needs_paper {
            let (w, h) = (Num(width * POINT), Num(height * POINT));
            let _ = writeln!(code, "1 1 1 rg 0 0 {w} {h} re f");
        }
        let _ = writeln!(code, "q\n{} cm", matrix(self.to_paper()));
        code.push_str(&canvas.code);
        code.push_str("Q\n");
        let id = self.shared.file.reserve();
        self.shared.file.stream(id, "", code.as_bytes())?;
        Ok(id)
    }

    fn finish(mut self) -> Result<Summary, Error> {
        self.flush()?;
        self.close()?;
        let count = self.done.len();
        if count == 0 {
            return Err(Error::Empty);
        }
        let tree = self.shared.file.reserve();
        let mut pages = String::new();
        let Size { width, height } = self.document.paper.size();
        let (w, h) = (Num(width * POINT), Num(height * POINT));
        for (n, mut done) in std::mem::take(&mut self.done).into_iter().enumerate() {
            let mut contents = done.content.to_string();
            let page = Page {
                number: n + 1,
                count,
            };
            self.press.forget();
            if let Some(edges) = self.edges(page, &mut done)? {
                let _ = write!(contents, " {edges}");
            }
            let mut links = String::new();
            if !done.links.is_empty() {
                links.push_str("/Annots[");
                for link in &done.links {
                    let _ = write!(links, "{link} ");
                }
                links.push(']');
            }
            let page = self.shared.file.add(&format!(
                "<</Type/Page/Parent {tree}/MediaBox[0 0 {w} {h}]/Contents[{contents}]\
                 /Resources{}/Group<</S/Transparency/CS/DeviceRGB/I true>>{links}>>",
                done.resources
            ))?;
            let _ = write!(pages, "{page} ");
        }
        {
            let text = self.press.text();
            let text = text.lock();
            self.shared.fonts.write(&mut self.shared.file, &text)?;
        }
        let file = &mut self.shared.file;
        file.object(
            tree,
            &format!("<</Type/Pages/Count {count}/Kids[{}]>>", pages.trim_end()),
        )?;
        let mut catalog = format!("<</Type/Catalog/Pages {tree}");
        if let Some(language) = &self.document.language {
            let _ = write!(catalog, "/Lang{}", file::ascii(language));
        }
        let mut info = String::from("<</Producer(Mara)");
        if let Some(title) = &self.document.title {
            let _ = write!(info, "/Title{}", file::text(title));
            catalog.push_str("/ViewerPreferences<</DisplayDocTitle true>>");
        }
        if let Some(author) = &self.document.author {
            let _ = write!(info, "/Author{}", file::text(author));
        }
        let catalog = file.add(&(catalog + ">>"))?;
        let info = file.add(&(info + ">>"))?;
        self.shared.file.finish(catalog, info)?;
        Ok(Summary { pages: count })
    }

    /// Draws the header and footer of a page.
    fn edges(&mut self, page: Page, done: &mut Done) -> Result<Option<Ref>, Error> {
        let document = self.document;
        let mut open = Open {
            canvas: Canvas::new(self.to_paper()),
            header: 0.0,
            footer: 0.0,
            body: 0.0,
            cursor: 0.0,
            start: 0.0,
            links: std::mem::take(&mut done.links),
            needs_paper: false,
        };
        let bottom = document.paper.height - document.margins.bottom - done.footer;
        for (edge, top, room) in [
            (&document.header, document.margins.top, done.header),
            (&document.footer, bottom, done.footer),
        ] {
            let Some(edge) = edge else {
                continue;
            };
            let element = with_owner(self.press.scope(), || edge(page));
            let block = self.lay_out(element)?;
            let height = block.breaks.height;
            // The room was given away before the number of pages was known.
            if height > room + 0.5 {
                return Err(Error::NoRoom { page: page.number });
            }
            self.draw_at(&block, top, (0.0, height), &mut open)?;
        }
        done.links = open.links;
        if open.canvas.code.is_empty() {
            return Ok(None);
        }
        done.resources.extend(&open.canvas.resources);
        // Paper painted here would hide the page.
        self.stream(&open.canvas, false).map(Some)
    }
}

type Edge<'a> = Option<&'a dyn Fn(Page) -> Element>;
type Content<'a> = Box<dyn FnOnce(&mut Flow<'_>) -> Result<(), Error> + 'a>;
