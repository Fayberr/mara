//! Frame times of the processor renderer, per page. Run it in release:
//! `scripts/cargo test --release -p mara --example showcase frame_times -- --ignored --nocapture`

use std::time::Instant;

use mara_testing::{TestApp, test_id};

use crate::shell::Page;
use crate::tests::mount;

const SAMPLES: usize = 30;

fn timed(scene: &mut TestApp, act: impl FnOnce(&mut TestApp)) -> f64 {
    let at = Instant::now();
    act(scene);
    at.elapsed().as_secs_f64() * 1000.0
}

/// Median and worst in milliseconds, or a dash when nothing had to be drawn.
fn summary(mut samples: Vec<f64>) -> String {
    samples.retain(|&ms| ms > 0.03);
    if samples.is_empty() {
        return "none".into();
    }
    samples.sort_by(f64::total_cmp);
    format!(
        "{:6.2} {:7.2}",
        samples[samples.len() / 2],
        samples[samples.len() - 1]
    )
}

fn open(page: Page) -> TestApp {
    let source = if page == Page::Home {
        Page::Windows
    } else {
        Page::Home
    };
    let mut scene = mount(source, false, 1.0, 1280.0, 800.0, false, false);
    scene.settle();
    scene
}

/// Starts whatever moves on the page.
fn animate(scene: &mut TestApp, page: Page) {
    let id = match page {
        Page::Music => "music-play",
        Page::TypeMotion => "motion-replay",
        _ => return,
    };
    scene.click(test_id(id));
}

#[test]
#[ignore = "times the processor renderer, meaningful only in release"]
fn frame_times() {
    println!(
        "page            first open       change        scroll       animation (median, worst, ms)"
    );
    for &page in Page::ALL {
        if std::env::var("MARA_SHOWCASE_PAGE").is_ok_and(|wanted| wanted != page.slug()) {
            continue;
        }
        let tab = format!("page-{}", page.label());
        let first: Vec<_> = (0..5)
            .map(|_| {
                let mut scene = open(page);
                timed(&mut scene, |s| s.click(test_id(tab.clone())))
            })
            .collect();

        let away = if page == Page::Windows {
            "page-Home"
        } else {
            "page-Windows"
        };
        let mut scene = open(page);
        scene.click(test_id(tab.clone()));
        scene.advance(500);
        let mut change = Vec::new();
        for _ in 0..SAMPLES {
            scene.click(test_id(away));
            scene.advance(500);
            let mut worst = timed(&mut scene, |s| s.click(test_id(tab.clone())));
            for _ in 0..20 {
                worst = worst.max(timed(&mut scene, |s| s.advance(16)));
            }
            change.push(worst);
        }

        scene.move_to(0.0, 0.0);
        scene.advance(1000);
        let scroll: Vec<_> = (0..SAMPLES * 2)
            .map(|i| {
                let delta = if (i / 8) % 2 == 0 { -54.0 } else { 54.0 };
                timed(&mut scene, |s| s.scroll(test_id(page.scroll_id()), delta))
            })
            .collect();

        scene.move_to(0.0, 0.0);
        scene.advance(1000);
        animate(&mut scene, page);
        let moving: Vec<_> = (0..90)
            .map(|_| timed(&mut scene, |s| s.advance(16)))
            .collect();

        println!(
            "{:14} {} | {} | {} | {}",
            page.slug(),
            summary(first),
            summary(change),
            summary(scroll),
            summary(moving)
        );
    }
}
