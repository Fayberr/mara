//! The same text area several times in one document, with so much text in between that what was
//! kept to read the text has been freed.

use super::looks::{SCALE, ghostscript_page};
use super::{paper, read, texts};
use mara_ui::pdf::{Document, Error, Flow};
use mara_ui::prelude::*;
use mara_widgets::text_area;

const SIZE: (f32, f32) = (300.0, 200.0);
const AREA: &str = "First line\nSecond line\nThird line";

fn area() -> Element {
    text_area(signal(AREA.to_owned())).rows(3, 3).into_element()
}

/// More runs than a document keeps, on one page of their own.
fn many_runs() -> Element {
    let lines = vec!["x"; 4200].join("\n");
    column()
        .height(20.0)
        .overflow(Overflow::Hidden)
        .child(text(lines).font_size(4.0))
}

/// Dark pixels where the area is, at the top of a page.
fn ink(file: &[u8], page: usize) -> Option<usize> {
    let picture = ghostscript_page(file, page)?;
    let rows = (74.0 * SCALE) as usize;
    let dark = picture.data[..rows * picture.width].iter();
    Some(dark.filter(|p| p.iter().all(|&c| c < 128)).count())
}

/// The area is on the first and on the last page, readable and drawn alike.
fn check(document: &Document, content: fn(&mut Flow<'_>) -> Result<(), Error>) {
    let reader = read(document, content);
    let found = texts(&reader);
    let last = found.len() - 1;
    assert!(last > 0);
    for page in [0, last] {
        for line in AREA.lines() {
            assert!(found[page].contains(line), "{line:?} on page {page}");
        }
    }
    let mut file = Vec::new();
    document.write(&mut file, content).expect("document");
    let Some(first) = ink(&file, 1) else {
        return;
    };
    assert!(first > 100, "{first} dark pixels");
    assert_eq!(ink(&file, last + 1), Some(first));
}

#[test]
fn a_text_area_is_in_two_blocks() {
    check(&paper(SIZE.0, SIZE.1), |flow| {
        flow.add(area())?;
        flow.add(many_runs())?;
        flow.page_break()?;
        flow.add(area())
    });
}

#[test]
fn a_text_area_is_in_the_header_of_two_pages() {
    check(&paper(SIZE.0, SIZE.1).header(|_| area()), |flow| {
        flow.add(many_runs())?;
        flow.page_break()?;
        flow.add(text("end"))
    });
}
