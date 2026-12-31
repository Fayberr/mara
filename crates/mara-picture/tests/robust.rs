//! Icon files can come from anywhere: any damage gives an icon or an error.

use mara_picture::SvgIcon;
use std::time::{Duration, Instant};

const ICON: &str = r##"<?xml version="1.0"?><!-- c --><svg viewBox="0 0 24 24" width="24px">
<g stroke="#f00" stroke-width="2" stroke-linejoin="round" fill="none">
<path d="M2 2L10 10c1 1 2 2 3 3s4 4 5 5q1 1 2 2t3 3a5 5 30 0 1 4 4H8V9z"/>
<circle cx="12" cy="12" r="5"/><rect x="1" y="2" width="10" height="8" rx="2"/>
<line x1="0" y1="0" x2="24" y2="24"/><polygon points="12,2 22,22 2,22"/></g>
<symbol id="s" viewBox="0 0 9 9"><circle cx="4" cy="4" r="6"/></symbol><use href="#s" x="2" width="50%" height="8"/>
<marker id="m" viewBox="0 0 9 9" refX="4" orient="auto"><path d="M0 0L9 4L0 9z" fill="context-stroke"/></marker>
<pattern id="p" width=".25" height=".25" patternTransform="rotate(20) scale(2)"><path d="M-1 1l2-2"/></pattern>
<path d="M2 2L9 9Q1 2 3 4z" fill="url(#p) red" stroke="#00f" marker-mid="url(#m)" marker-end="url(#m)"/></svg>"##;

/// Pseudo-random, the same on every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }
}

#[test]
fn damaged_icons_parse_or_fail_without_a_crash() {
    SvgIcon::parse(ICON).expect("the sample itself parses");
    let pieces = [
        "<",
        ">",
        "/",
        "\"",
        "'",
        "=",
        " ",
        "-",
        ".",
        "e",
        "9999999999999999999999999999999999999999",
        "1e39",
        "nan",
        "inf",
        "é",
        "💥",
        "<!--",
        "<?",
        "<!",
        "</g>",
        "<g>",
        "#",
        "a",
        "A",
        "M",
        "z",
    ];
    let chars: Vec<char> = ICON.chars().collect();
    let mut rng = Rng(0x1234_5678_9abc_def1);
    let start = Instant::now();
    let mut cases = 0;
    while cases < 20_000 && start.elapsed() < Duration::from_secs(5) {
        let mut text = chars.clone();
        for _ in 0..=rng.below(4) {
            let at = rng.below(text.len());
            match rng.below(3) {
                0 => {
                    let piece = pieces[rng.below(pieces.len())];
                    text.splice(at..at, piece.chars());
                }
                1 => {
                    let end = (at + 1 + rng.below(12)).min(text.len());
                    text.drain(at..end);
                }
                _ => text.truncate(at + 1),
            }
        }
        let text: String = text.into_iter().collect();
        let _ = SvgIcon::parse(&text);
        let _ = SvgIcon::from_path_data(&text);
        if let Some(d) = text.split("d=\"").nth(1) {
            let _ = SvgIcon::from_path_data(d.split('"').next().unwrap_or(d));
        }
        cases += 1;
    }
    assert!(cases > 1000, "{cases}");
}

#[test]
fn a_large_icon_parses_in_time_proportional_to_its_size() {
    let groups = "<g>".repeat(100_000);
    let attrs = " a=''".repeat(200_000);
    let points = "1,2 ".repeat(500_000);
    let svg = format!("<svg{attrs}>{groups}<polyline points='{points}'/></svg>");
    let start = Instant::now();
    let icon = SvgIcon::parse(&svg).expect("parse");
    assert_eq!(icon.shapes.len(), 1);
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
}
