//! Copying moved pixels and repainting the rest equals a full redraw, pixel by
//! pixel, on random scenes shaped like scrolling user interfaces.

#[path = "scroll/scene.rs"]
mod scene;

use mara_cpu::{CpuRenderer, Target, shift};
use mara_scene::*;
use scene::{Font, Look, Rng, State, build};

fn full(renderer: &mut CpuRenderer, scene: &Scene) -> Vec<u32> {
    let (w, h) = scene.size;
    let mut pixels = vec![0; (w * h) as usize];
    renderer.render(
        scene,
        &Damage::Full,
        &mut Font,
        &mut Target::new(&mut pixels, w, h),
    );
    pixels
}

#[derive(Default)]
struct Tally {
    frames: u32,
    /// Short scroll steps over a plain color, which have to be copied.
    steps: u32,
    moved: u32,
    painted: u64,
    total: u64,
}

fn sequence(seed: u64, frames: u32, tally: &mut Tally) {
    let mut rng = Rng(seed);
    let look = Look::random(&mut rng, seed);
    let mut state = State::at(rng.below(200) as i32);
    let mut renderer = CpuRenderer::new();
    let mut partial = CpuRenderer::new();
    let mut tracker = DamageTracker::new();
    // The frames shown so far, newest last, with what each changed.
    let mut history: Vec<(Vec<u32>, Update)> = Vec::new();
    let mut shown = state.scroll;
    for frame in 0..frames {
        if frame > 0 {
            state.step(&mut rng, &look, frame);
        }
        let scene = build(&look, &state);
        let (w, h) = scene.size;
        let update = tracker.update_scrolling(&scene);
        let expected = full(&mut renderer, &scene);
        tally.frames += 1;
        let step = state.scroll.abs_diff(shown);
        shown = state.scroll;
        if step > 0 && step < 80 && !look.gradient_panel {
            tally.steps += 1;
            tally.moved += u32::from(update.moved.is_some());
        }
        tally.total += u64::from(w * h);
        tally.painted += update
            .damage
            .rects((w, h))
            .map(|r| (r.width * r.height) as u64)
            .sum::<u64>()
            .min(u64::from(w * h));

        for age in 0..=3usize {
            if age > history.len() {
                continue;
            }
            // A buffer of age 0 holds garbage; of age n, the nth frame back.
            let (mut pixels, plan) = if age == 0 {
                (
                    vec![0xdead_beef; expected.len()],
                    Update::repaint(Damage::Full),
                )
            } else {
                let missed = &history[history.len() - age + 1..];
                let mut plan = None::<Update>;
                for (_, past) in missed {
                    plan = Some(plan.map_or(*past, |p| p.then(past)));
                }
                let plan = plan.map_or(update, |p| p.then(&update));
                (history[history.len() - age].0.clone(), plan)
            };
            let mut target = Target::new(&mut pixels, w, h);
            if let Some(moved) = plan.moved {
                assert!(
                    shift(&mut target, &moved),
                    "seed {seed}: bad move {moved:?}"
                );
            }
            partial.render(&scene, &plan.damage, &mut Font, &mut target);
            if let Some(at) = pixels.iter().zip(&expected).position(|(a, b)| a != b) {
                panic!(
                    "seed {seed} frame {frame} age {age}: ({}, {}) is {:08x}, full redraw {:08x}\n{plan:?}",
                    at % w as usize,
                    at / w as usize,
                    pixels[at],
                    expected[at],
                );
            }
        }
        history.push((expected, update));
        if history.len() > 4 {
            history.remove(0);
        }
    }
}

#[test]
fn moved_pixels_and_repaints_equal_a_full_redraw_at_every_buffer_age() {
    let mut tally = Tally::default();
    let count = std::env::var("MARA_SCROLL_SEEDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(120);
    for seed in 1..=count {
        sequence(seed, 14, &mut tally);
    }
    let share = tally.painted as f64 / tally.total as f64;
    println!(
        "{} frames, {} of {} scroll steps copied, {:.1}% repainted",
        tally.frames,
        tally.moved,
        tally.steps,
        share * 100.0
    );
    // Without this the test would pass with a tracker that never moves anything.
    // Not every step is a move: where overlays leave nearly all of the list
    // to be painted anyway, the tracker repaints it.
    assert!(tally.moved * 10 > tally.steps * 9, "too few moves found");
    assert!(share < 0.6, "too much repainted");
}

#[test]
fn a_scrolled_list_repaints_little_more_than_the_new_strip() {
    let look = Look {
        seed: 7,
        scale: 1.0,
        faded: false,
        gradient_panel: false,
        rounded_list: false,
        sticky: false,
        glass: false,
        nested: false,
        translucent_panel: false,
        fractional_glyphs: false,
        framed: false,
        split: false,
        second: false,
    };
    let mut state = State::at(100);
    let mut tracker = DamageTracker::new();
    tracker.update_scrolling(&build(&look, &state));
    state.scroll += 24;
    let scene = build(&look, &state);
    let update = tracker.update_scrolling(&scene);
    let moved = update.moved.expect("the list moved");
    assert_eq!((moved.dx, moved.dy), (0, -24));
    let list = 260 * 208;
    let painted: i32 = update
        .damage
        .rects(scene.size)
        .map(|r| r.width * r.height)
        .sum();
    assert!(painted * 3 < list, "painted {painted} of {list}");
}
