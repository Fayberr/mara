//! Counts plain-text layout and paint work. Build this example in release mode,
//! then measure user instructions with 20000 rounds and with zero to subtract startup.

use mara_scene::Scene;
use mara_text::{Constraints, RichText, SpanStyle, TextLayout, TextStyle, TextSystem};
use mara_types::{Color, Point};
use std::hint::black_box;

fn main() {
    println!(
        "TextStyle {}, SpanStyle {}, TextLayout {}",
        size_of::<TextStyle>(),
        size_of::<SpanStyle>(),
        size_of::<TextLayout>()
    );
    let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
    let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
    let style = TextStyle::default();
    let rounds = std::env::args()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    for n in 0..rounds {
        let text = RichText::from(format!("Plain text measurement, shape and paint {n}"));
        let layout = system.layout(&text, &style, Constraints::width(160.0));
        black_box(layout.size());
        let mut scene = Scene::new((160, 70), Color::WHITE);
        layout.paint(Point::ZERO, &mut scene);
        black_box(scene);
    }
}
