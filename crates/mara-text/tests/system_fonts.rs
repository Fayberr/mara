//! Fonts resolved through fontconfig on demand. A private fontconfig setup holds only the test
//! fonts, so the result does not depend on the machine.
#![cfg(target_os = "linux")]

mod common;

use common::{glyph_ids, layout, system};
use mara_scene::{Op, Scene};
use mara_text::{Constraints, TextStyle, TextSystem};
use mara_types::{Color, Point, SharedStr};
use std::path::PathBuf;

/// Points fontconfig at the test fonts only, with the preferences a desktop would have.
fn private_fontconfig() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mara-fontconfig-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fonts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/test-fonts");
    let alias = |generic: &str, family: &str| {
        format!(
            "<alias><family>{generic}</family><prefer><family>{family}</family></prefer></alias>"
        )
    };
    let config = format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"fonts.dtd\">\n<fontconfig>\
         <dir>{}</dir><cachedir>{}</cachedir>{}{}{}{}</fontconfig>\n",
        fonts.display(),
        dir.join("cache").display(),
        alias("sans-serif", "Inter"),
        alias("system-ui", "Inter"),
        alias("monospace", "JetBrains Mono"),
        alias("emoji", "Noto Color Emoji"),
    );
    let file = dir.join("fonts.conf");
    std::fs::write(&file, config).expect("config");
    file
}

/// Whether any character of the text was drawn as the hollow missing-glyph box.
fn has_missing_box(system: &mut TextSystem, text: &'static str) -> bool {
    let mut scene = Scene::new((400, 60), Color::WHITE);
    let style = common::style(16.0);
    let laid = system.layout(&text.into(), &style, Constraints::default());
    laid.paint(Point::new(4.0, 4.0), &mut scene);
    scene.ops().iter().any(|op| matches!(op, Op::Rect(_)))
}

fn mono(system: &mut TextSystem, text: &'static str) -> Vec<u32> {
    let style = TextStyle {
        family: SharedStr::from("monospace"),
        ..common::style(16.0)
    };
    glyph_ids(&system.layout(&text.into(), &style, Constraints::default()))
}

#[test]
fn fonts_are_found_as_text_needs_them() {
    let config = private_fontconfig();
    // SAFETY: this binary has only this test, and nothing has read the variable yet.
    unsafe { std::env::set_var("FONTCONFIG_FILE", &config) };

    let mut found = TextSystem::new();
    let mut given = system();

    // The generic family is the preferred one.
    assert_eq!(
        glyph_ids(&layout(&mut found, "Hamburgefons", 16.0)),
        glyph_ids(&layout(&mut given, "Hamburgefons", 16.0)),
    );
    assert_eq!(mono(&mut found, "il1O0"), mono(&mut given, "il1O0"));
    // A family nobody has falls back to the sans serif one instead of vanishing.
    let style = TextStyle {
        family: SharedStr::from("No Such Family"),
        ..common::style(16.0)
    };
    let text = found.layout(&"Hamburgefons".into(), &style, Constraints::default());
    assert_eq!(
        glyph_ids(&text),
        glyph_ids(&layout(&mut given, "Hamburgefons", 16.0))
    );

    // Characters the sans serif family lacks come from another installed font, also after the
    // database has been released.
    for text in ["\u{5E9}\u{5DC}\u{5D5}\u{5DD}", "a \u{1F600} b"] {
        assert!(!has_missing_box(&mut found, text), "{text:?}");
    }
    found.release_font_database();
    assert!(!has_missing_box(
        &mut found,
        "\u{645}\u{631}\u{62D}\u{628}\u{627}"
    ));

    // Nothing installed has this: a box, and asking again does not fail.
    found.release_font_database();
    assert!(has_missing_box(&mut found, "x \u{4E00}"));
    assert!(has_missing_box(&mut found, "y \u{4E00}"));

    std::fs::remove_dir_all(config.parent().expect("parent")).ok();
}
