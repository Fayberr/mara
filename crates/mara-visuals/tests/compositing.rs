//! Effects with no browser picture to compare with.

use mara_visuals::{cases, image::Picture};

fn draw(id: &str) -> Picture {
    let case = cases::all()
        .expect("valid cases")
        .into_iter()
        .find(|case| case.id == id)
        .expect("case exists");
    let mut app = case.mount();
    Picture::from(app.render())
}

fn pixel(picture: &Picture, x: u32, y: u32) -> [u8; 4] {
    picture.pixels[(y * picture.size.0 + x) as usize].to_le_bytes()
}

#[test]
fn glass_bends_what_is_behind_it_near_its_edge_only() {
    let glass = draw("compositing-glass");
    // Below the pane the bars are untouched; (8 + 48, ..) starts a bar.
    // The pane spans 30..210; 70..170 keeps clear of its rounded ends.
    let changed = |y: u32| {
        (70..170)
            .filter(|&x| pixel(&glass, x, y) != pixel(&glass, x, 150))
            .count()
    };
    assert_eq!(changed(10), 0, "nothing changes outside");
    assert_eq!(changed(80), 0, "the flat middle shows it unchanged");
    assert!(changed(36) > 30, "the rim bends the bars");
}

#[test]
fn noise_grains_the_pane_more_when_it_is_stronger() {
    let grain = draw("compositing-noise");
    let spread = |left: u32| {
        let values: Vec<u8> = (left..left + 80)
            .flat_map(|x| (26..74).map(move |y| (x, y)))
            .map(|(x, y)| pixel(&grain, x, y)[0])
            .collect();
        let max = values.iter().max().copied().unwrap_or(0);
        max - values.iter().min().copied().unwrap_or(0)
    };
    let (weak, strong) = (spread(24), spread(134));
    assert!(weak > 4 && strong > weak * 2, "{weak} and {strong}");
    assert_eq!(pixel(&grain, 5, 50), pixel(&grain, 120, 50));
}

#[test]
fn switching_isolation_repaints_the_pixels_that_change_blending() {
    use mara_testing::TestApp;
    use mara_ui::prelude::*;

    for scale in [1.0, 1.25] {
        let color = Color::hex(0x80c0e0);
        let mut app = TestApp::builder()
            .size(120.0, 80.0)
            .scale(scale)
            .verify_damage(true)
            .build(|cx| {
                let isolated = cx.signal(false);
                column()
                    .bg(Color::hex(0x804020))
                    .child(
                        row()
                            .size(64.0)
                            .isolate_rx(isolated)
                            .child(row().size(40.0).bg(color).blend(BlendMode::Multiply)),
                    )
                    .on_click(move || isolated.update(|current| *current = !*current))
            });
        let at = (20.0 * scale) as u32;
        let outside = (90.0 * scale) as u32;
        assert_eq!(app.render().rgb_at(at, at), [64, 48, 28]);
        app.click_at(90.0, 20.0);
        assert_eq!(app.render().rgb_at(at, at), [128, 192, 224]);
        assert_eq!(app.render().rgb_at(outside, at), [128, 64, 32]);
        app.click_at(90.0, 20.0);
        assert_eq!(app.render().rgb_at(at, at), [64, 48, 28]);
    }
}
