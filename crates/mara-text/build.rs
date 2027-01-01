use icu_properties::{CodePointMapData, props::GeneralCategory};
use std::io::{BufWriter, Write};
use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let file = std::fs::File::create(out.join("hanging_punctuation.rs"))?;
    let mut out = BufWriter::new(file);
    let category = CodePointMapData::<GeneralCategory>::new();
    for (name, categories) in [
        ("OPEN", &[GeneralCategory::OpenPunctuation][..]),
        ("CLOSE", &[GeneralCategory::ClosePunctuation][..]),
        (
            "QUOTES",
            &[
                GeneralCategory::InitialPunctuation,
                GeneralCategory::FinalPunctuation,
            ][..],
        ),
    ] {
        let mut ranges: Vec<_> = categories
            .iter()
            .flat_map(|&value| category.iter_ranges_for_value(value))
            .collect();
        ranges.sort_unstable_by_key(|range| *range.start());
        writeln!(out, "static {name}: &[(u32, u32)] = &[")?;
        for range in ranges {
            writeln!(out, "    ({:#x}, {:#x}),", range.start(), range.end())?;
        }
        writeln!(out, "];")?;
    }
    out.flush()
}
