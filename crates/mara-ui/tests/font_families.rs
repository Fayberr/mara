//! Font family names that match nothing are said aloud.

mod common;

use common::{Harness, fonts};
use mara_ui::UiConfig;
use mara_ui::prelude::*;

fn said(ui: &Harness) -> Vec<String> {
    ui.ui
        .diagnostics()
        .iter()
        .filter(|d| d.contains("font family"))
        .map(|d| d.to_string())
        .collect()
}

fn config() -> UiConfig {
    UiConfig {
        fonts: fonts(),
        system_fonts: false,
        ..UiConfig::default()
    }
}

#[test]
fn a_family_no_font_has_is_reported_once_with_the_names_that_exist() {
    let mut ui = Harness::with(
        |_| {
            column()
                .child(text("one").font_family("Inter, Noto Color Emoji"))
                .child(text("two").font_family("Inter, Noto Color Emoji"))
        },
        config(),
    );
    ui.advance(16);
    ui.frame();
    let said = said(&ui);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("\"Inter\""), "{said:?}");
    assert!(said[0].contains("\"Inter Variable\""), "{said:?}");
}

#[test]
fn a_chain_of_fallbacks_and_names_that_exist_are_quiet() {
    let mut ui = Harness::with(
        |_| {
            column()
                .child(text("a").font_family("Inter Variable, Noto Color Emoji"))
                .child(text("b").font_family("JetBrains Mono"))
                .child(text("c").font_family("SF Pro, Segoe UI, sans-serif"))
                .child(text(font_families().join("|")).test_id("names"))
        },
        config(),
    );
    ui.advance(16);
    ui.frame();
    assert_eq!(said(&ui), Vec::<String>::new());
    let names = ui.ui.font_families().join("|");
    assert_eq!(names, "Inter Variable|JetBrains Mono|Noto Color Emoji");
}
