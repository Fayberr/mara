//! Fonts an app brings itself. A case cannot register a font, so these mount
//! their own window, with symbol fonts whose shapes are known exactly.

use mara_testing::TestApp;
use mara_ui::prelude::*;

const REGULAR: &[u8] = include_bytes!("../assets/fonts-shapes-regular.ttf");
const ITALIC: &[u8] = include_bytes!("../assets/fonts-shapes-italic.ttf");
const SBIX: &[u8] = include_bytes!("../../../assets/test-fonts/MaraSbixTest.ttf");

fn show(content: &'static str, family: &'static str, italic: bool) -> TestApp {
    let mut app = TestApp::builder()
        .size(100.0, 60.0)
        .font(REGULAR.to_vec())
        .font(ITALIC.to_vec())
        .font(SBIX.to_vec())
        .build(move |_| {
            column().padding(10.0).align(Align::Start).child(
                text(content)
                    .font_family(family)
                    .font_size(40.0)
                    .line_height(LineHeight::Px(40.0))
                    .italic(italic)
                    .color(Color::hex(0x0000ff)),
            )
        });
    app.render();
    app
}

/// Black enough blue pixels in a row of the picture.
fn inked(app: &TestApp, y: u32) -> usize {
    let pixels = app.pixels();
    (0..pixels.width)
        .filter(|x| pixels.raw()[(y * pixels.width + x) as usize] == 0xff00_00ff)
        .count()
}

#[test]
fn an_own_icon_font_draws_its_shapes() {
    // At 40 px the square is 32 px wide, from 14 to 46 across and 10 to 42 down.
    let square = show("A", "MaraShapes", false);
    assert!(inked(&square, 15) >= 30 && inked(&square, 38) >= 30);
    let triangle = show("\u{e000}", "MaraShapes", false);
    assert!(inked(&triangle, 15) < 12 && inked(&triangle, 38) > 24);
    let frame = show("\u{e001}", "MaraShapes", false);
    let middle = frame.pixels().raw()[(26 * 100 + 30) as usize];
    assert_eq!(middle, 0xffff_ffff, "the hole of the frame stays empty");
}

#[test]
fn italic_takes_the_real_italic_face_when_the_app_brings_one() {
    // The italic face draws 'A' as a triangle, a made-up slant would keep a
    // slanted square with a wide top.
    let italic = show("A", "MaraShapes", true);
    assert!(
        inked(&italic, 15) < 12,
        "top is {} wide",
        inked(&italic, 15)
    );
    assert!(inked(&italic, 38) > 24);
}

#[test]
fn a_color_bitmap_font_keeps_its_own_colors() {
    let app = show("\u{e000}", "Mara Sbix Test", false);
    let red = app
        .pixels()
        .raw()
        .iter()
        .filter(|p| {
            let [_, r, g, b] = p.to_be_bytes();
            r > 200 && g < 60 && b < 60
        })
        .count();
    assert!(red > 200, "{red} red pixels, {:?}", app.diagnostics());
}

#[test]
fn letters_the_named_font_lacks_come_from_another_font() {
    let draw = |family: &'static str| {
        let mut app = TestApp::builder()
            .size(120.0, 40.0)
            .build(move |_| row().child(text("שלום مرحبا 😀").font_family(family).font_size(18.0)));
        app.render();
        (app.pixels().raw().to_vec(), app.diagnostics().to_vec())
    };
    // Naming only a font without these letters draws the same as naming the
    // fonts that have them.
    let (unnamed, warnings) = draw("JetBrains Mono");
    let (named, _) = draw("JetBrains Mono, Noto Sans Hebrew, Noto Sans Arabic, Noto Color Emoji");
    assert!(unnamed == named && warnings.is_empty(), "{warnings:?}");
    assert!(unnamed.iter().any(|&p| p != 0xffff_ffff));
}

/// The test copy of Inter has no `tnum` feature, so this needs a system font
/// that has it.
#[test]
fn equal_width_digits_line_up_in_a_column() {
    let Ok(lato) = std::fs::read("/usr/share/fonts/truetype/lato/Lato-Regular.ttf") else {
        eprintln!("skipped: no Lato on this system");
        return;
    };
    let widths = |tabular: bool| {
        let app = TestApp::builder()
            .size(200.0, 80.0)
            .font(lato.clone())
            .build(move |_| {
                column()
                    .align(Align::Start)
                    .font_family("Lato")
                    .font_size(24.0)
                    .tabular_nums(tabular)
                    .child(text("111111").test_id("ones"))
                    .child(text("888888").test_id("eights"))
            });
        let tree = app.tree();
        ["ones", "eights"].map(|id| {
            let line = tree
                .lines()
                .find(|line| line.contains(&format!("id=\"{id}\"")))
                .expect("the text");
            let size = line.rsplit(' ').next().expect("a rect");
            size.split('x').next().expect("a width").to_owned()
        })
    };
    let [ones, eights] = widths(true);
    assert_eq!(ones, eights);
}

#[test]
fn condensed_and_normal_faces_match_by_width_when_available() {
    let dir = std::path::Path::new("/usr/share/fonts/truetype/dejavu");
    let (Ok(normal), Ok(narrow)) = (
        std::fs::read(dir.join("DejaVuSans.ttf")),
        std::fs::read(dir.join("DejaVuSansCondensed.ttf")),
    ) else {
        eprintln!("skipped: no regular and condensed DejaVu Sans");
        return;
    };
    let measure = |ratio| {
        let mut app = TestApp::builder()
            .size(320.0, 75.0)
            .font(normal.clone())
            .font(narrow.clone())
            .build(move |_| {
                row().child(
                    text("Hamburgefonts")
                        .font_family("DejaVu Sans")
                        .font_size(28.0)
                        .font_width(ratio)
                        .test_id("sample"),
                )
            });
        app.render();
        app.ui()
            .access_tree()
            .iter()
            .find(|n| n.test_id.as_deref() == Some("sample"))
            .expect("text")
            .bounds
            .width
    };
    assert!(measure(0.875) + 10.0 < measure(1.0));
}

#[test]
fn native_small_capitals_keep_the_font_size_when_available() {
    let Ok(face) = std::fs::read("/usr/share/fonts/truetype/freefont/FreeSerif.ttf") else {
        eprintln!("skipped: no FreeSerif");
        return;
    };
    let draw = |feature| {
        let mut app = TestApp::builder()
            .size(160.0, 70.0)
            .font(face.clone())
            .build(move |_| {
                let text = text("Small capitals")
                    .font_family("FreeSerif")
                    .font_size(24.0);
                if feature {
                    text.font_features([(*b"smcp", 1)])
                } else {
                    text.small_caps(true)
                }
            });
        app.render();
        app.pixels().raw().to_vec()
    };
    assert_eq!(draw(false), draw(true));
}
