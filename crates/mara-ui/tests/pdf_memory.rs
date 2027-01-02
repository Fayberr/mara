//! A long document must not hold its pages in memory.

use mara_ui::pdf::{Document, Paper};
use mara_ui::prelude::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes to the system allocator unchanged; only sizes are counted.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let now = NOW.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        MOST.fetch_max(now, Ordering::Relaxed);
        // SAFETY: the caller keeps the contract of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller keeps the contract of `dealloc`.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// Counts what is written and keeps nothing.
struct Nowhere(usize);

impl Write for Nowhere {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The most memory taken while writing rows, the pages and the size of the file.
fn write(rows: usize) -> (usize, usize, usize) {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/test-fonts/");
    let font = std::fs::read(format!("{folder}Inter-Regular.ttf")).expect("test font");
    let before = NOW.load(Ordering::Relaxed);
    MOST.store(before, Ordering::Relaxed);
    let mut file = Nowhere(0);
    let summary = Document::new(Paper::A4)
        .ui(UiConfig {
            fonts: vec![font],
            system_fonts: false,
            ..UiConfig::default()
        })
        .footer(|page| text(format!("{} of {}", page.number, page.count)))
        .write(&mut file, |flow| {
            flow.table(
                || row().bg(Color::hex(0xdddddd)).child("Number").child("Name"),
                (0..rows).map(|n| {
                    row()
                        .padding(4.0)
                        .child(text(format!("{n}")).width(80.0))
                        .child(text(format!("The name of row {n}")))
                }),
            )
        })
        .expect("document");
    (MOST.load(Ordering::Relaxed) - before, summary.pages, file.0)
}

#[test]
fn five_hundred_pages_take_hardly_more_memory_than_a_hundred() {
    let (few, short, _) = write(3_700);
    let (many, long, size) = write(18_500);
    eprintln!("{short} pages: {few} bytes, {long} pages: {many} bytes, file: {size} bytes");
    assert!(short >= 100 && long >= 500, "{short} {long}");
    // Each page leaves a few numbers behind, far less than its content.
    assert!(many < few + (long - short) * 3 * 1024, "{few} {many}");
}
