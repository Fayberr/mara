//! Writes documents as PDF files: an invoice, a long table, a page of shapes and effects, and
//! a page in several scripts.
//!
//! ```sh
//! cargo run -p mara --features pdf --example document -- out/
//! ```

mod invoice;
mod scripts;
mod shapes;
mod stock;

use mara::pdf::Error;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::PathBuf;

fn main() -> Result<(), Error> {
    let folder = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "out".into()));
    fs::create_dir_all(&folder)?;
    for (name, document) in [
        (
            "invoice",
            invoice::write as fn(&mut dyn std::io::Write) -> _,
        ),
        ("table", stock::write),
        ("shapes", shapes::write),
        ("scripts", scripts::write),
    ] {
        let path = folder.join(name).with_extension("pdf");
        let mut file = BufWriter::new(File::create(&path)?);
        let summary: mara::pdf::Summary = document(&mut file)?;
        println!("{}: {} page(s)", path.display(), summary.pages);
    }
    Ok(())
}

/// The fonts of the repository, so that the files are the same on every computer.
fn fonts() -> mara::ui::UiConfig {
    let font = |name: &str| {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/test-fonts/");
        fs::read(format!("{folder}{name}")).unwrap_or_default()
    };
    mara::ui::UiConfig {
        fonts: [
            "InterVariable.ttf",
            "NotoSansArabic-Regular.ttf",
            "NotoSansHebrew-Regular.ttf",
            "JetBrainsMono-Regular.ttf",
            "NotoColorEmoji-COLRv1.ttf",
        ]
        .map(font)
        .to_vec(),
        system_fonts: false,
        text_color: mara::prelude::Color::hex(0x1f2937),
        ..mara::ui::UiConfig::default()
    }
}

#[cfg(test)]
mod tests {
    type Write = fn(&mut dyn std::io::Write) -> Result<mara::pdf::Summary, mara::pdf::Error>;

    #[test]
    fn every_document_is_written_the_same_way_twice() {
        let documents: [(Write, usize); 4] = [
            (super::invoice::write, 1),
            (super::stock::write, 6),
            (super::shapes::write, 1),
            (super::scripts::write, 1),
        ];
        for (write, pages) in documents {
            let (mut first, mut second) = (Vec::new(), Vec::new());
            let summary = write(&mut first).expect("document");
            write(&mut second).expect("document again");
            assert_eq!(summary.pages, pages);
            assert!(first == second);
        }
    }
}
