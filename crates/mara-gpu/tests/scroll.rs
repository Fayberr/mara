//! Moving pixels inside the kept canvas and drawing the rest equals drawing
//! the whole frame, byte for byte, on random scrolling scenes.

mod common;
#[path = "../../mara-cpu/tests/scroll/scene.rs"]
mod scene;

use std::error::Error;
use std::sync::Arc;

use common::{adapter, output_directory, save};
use mara_gpu::{Canvas, Gpu};
use mara_scene::*;
use mara_types::{Color, IntRect, Point, Rect};
use scene::{Font, Look, Rng, State, build};

type Outcome = Result<(), Box<dyn Error>>;

fn full(gpu: &mut Gpu, scene: &Scene) -> Result<Vec<u32>, Box<dyn Error>> {
    let mut canvas = Canvas::default();
    gpu.render(&mut canvas, scene, &Damage::Full, &mut Font)?;
    let pixels = gpu.read(&canvas)?;
    gpu.release(canvas);
    Ok(pixels)
}

#[derive(Default)]
struct Tally {
    frames: u32,
    moved: u32,
    painted: u64,
    total: u64,
}

fn sequence(gpu: &mut Gpu, seed: u64, frames: u32, tally: &mut Tally) -> Outcome {
    let mut rng = Rng(seed);
    let look = Look::random(&mut rng, seed);
    let mut state = State::at(rng.below(200) as i32);
    let mut tracker = DamageTracker::new();
    let mut canvas = Canvas::default();
    for frame in 0..frames {
        if frame > 0 {
            state.step(&mut rng, &look, frame);
        }
        let scene = build(&look, &state);
        let (w, h) = scene.size;
        let update = tracker.update_scrolling(&scene);
        gpu.render(&mut canvas, &scene, &update, &mut Font)?;
        let stats = gpu.stats();
        tally.frames += 1;
        tally.moved += u32::from(stats.moved_pixels > 0);
        tally.painted += stats.painted_pixels.min(u64::from(w * h));
        tally.total += u64::from(w * h);
        assert_eq!(stats.moved_pixels > 0, update.moved.is_some());
        let kept = gpu.read(&canvas)?;
        let expected = full(gpu, &scene)?;
        if let Some(at) = kept.iter().zip(&expected).position(|(a, b)| a != b) {
            let out = output_directory();
            save(&out.join("scroll-kept.png"), scene.size, &kept)?;
            save(&out.join("scroll-full.png"), scene.size, &expected)?;
            let wrong = kept.iter().zip(&expected).filter(|(a, b)| a != b).count();
            panic!(
                "seed {seed} frame {frame}: {wrong} pixels, ({}, {}) is {:08x}, full redraw {:08x}\n{update:?}",
                at as u32 % w,
                at as u32 / w,
                kept[at],
                expected[at],
            );
        }
    }
    gpu.release(canvas);
    Ok(())
}

/// `MARA_SCROLL_SEEDS` sequences for each of the four `part`s, which run side
/// by side.
fn sequences(part: u64) -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let mut tally = Tally::default();
    let count = std::env::var("MARA_SCROLL_SEEDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(8);
    for seed in 0..count {
        sequence(&mut gpu, 1 + part + 4 * seed, 24, &mut tally)?;
    }
    let share = tally.painted as f64 / tally.total as f64;
    println!(
        "{} frames, {} moved, {:.1}% painted",
        tally.frames,
        tally.moved,
        share * 100.0
    );
    assert!(tally.moved * 3 > tally.frames, "too few moves");
    assert!(share < 0.75, "too much painted");
    Ok(())
}

#[test]
fn random_scrolling_equals_full_redraws_1() -> Outcome {
    sequences(0)
}

#[test]
fn random_scrolling_equals_full_redraws_2() -> Outcome {
    sequences(1)
}

#[test]
fn random_scrolling_equals_full_redraws_3() -> Outcome {
    sequences(2)
}

#[test]
fn random_scrolling_equals_full_redraws_4() -> Outcome {
    sequences(3)
}

/// Colored rows in a clip, taller than the bands the copy works in.
fn rows(size: (u32, u32), scroll: i32) -> Scene {
    let mut s = Scene::new(size, Color::hex(0x20242c));
    let list = Rect::new(20.0, 10.0, size.0 as f32 - 40.0, size.1 as f32 - 20.0);
    s.push_layer(Layer::new(list));
    for i in 0..200_u32 {
        let y = 10.0 + i as f32 * 11.0 - scroll as f32;
        let shade = i.wrapping_mul(2_654_435_761) >> 8;
        s.push(Op::Rect(RectOp::new(
            Rect::new(24.0, y, 100.0 + (i % 7) as f32 * 9.0, 9.0),
            Color::hex(shade),
        )));
    }
    s.pop_layer();
    s
}

#[test]
fn a_tall_area_moves_in_bands_through_a_small_scratch_texture() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let mut canvas = Canvas::default();
    let mut tracker = DamageTracker::new();
    let mut scroll = 400;
    for step in [0, 1, -1, 255, -256, 257, -300, 40, -3] {
        scroll += step;
        let scene = rows((300, 900), scroll);
        let update = tracker.update_scrolling(&scene);
        assert_eq!(update.moved.is_some(), step != 0, "{step}");
        gpu.render(&mut canvas, &scene, &update, &mut Font)?;
        assert!(gpu.read(&canvas)? == full(&mut gpu, &scene)?, "step {step}");
    }
    // 260 pixels wide in steps of 64, and never more than 256 rows.
    assert_eq!(gpu.memory().pooled_bytes, 320 * 256 * 4);
    gpu.trim();
    assert_eq!(gpu.memory().pooled_bytes, 0);
    Ok(())
}

/// Pictures, videos and soft shadows are worked out from where they are, and
/// their sizes and offsets here round in every step.
#[test]
fn scaled_pictures_and_shadows_move_exactly() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let pixels: Vec<u32> = (0..37 * 23_u32)
        .map(|i| 0xff00_0000 | (i.wrapping_mul(2_654_435_761) >> 8))
        .collect();
    let image = Image::new(ImageId(5), (37, 23), 0, pixels);
    let bytes: Vec<u8> = (0..32 * 18 * 4_u32).map(|i| (i * 37 % 251) as u8).collect();
    let video = VideoFrame::bgra(32, 18, VideoPlane::new(bytes, 32 * 4));
    let video = Arc::new(video.expect("fits"));
    let scene = |scroll: f32| {
        let mut s = Scene::new((400, 420), Color::hex(0x20242c));
        s.push_layer(Layer::new(Rect::new(10.0, 10.0, 380.0, 400.0)));
        for i in 0..14_u32 {
            let y = 10.0 + i as f32 * 90.0 - scroll;
            let shape = Shape::rounded(Rect::new(20.0, y, 101.0, 71.0), 14.4);
            s.push(Op::Shadow(ShadowOp::new(
                shape,
                Color::BLACK.with_alpha(0.7),
                Point::new(1.3, 3.7),
                9.1,
            )));
            let mut picture = ImageOp::new(image.clone(), shape);
            // The second kind starts outside the picture.
            let start = if i % 2 == 0 { 3.3 } else { -2.0 };
            picture.src = Some(Rect::new(start, start, 29.0, 17.0));
            s.push(Op::Image(picture.clone()));
            picture.dest = Shape::rounded(Rect::new(140.0, y, 97.0, 67.0), 9.7);
            s.push(Op::Image(picture.clone()));
            let edge = Color::hex(0x80a0c0 + i);
            s.push(Op::Border(BorderOp::new(picture.dest, 1.2, edge)));
            let mut clip = VideoOp::new(
                VideoId(u64::from(i)),
                1,
                Arc::clone(&video),
                Shape::rounded(Rect::new(250.0, y, 103.0, 59.0), 7.3),
            );
            clip.mirror = i % 3 == 0;
            s.push(Op::Video(clip));
        }
        s.pop_layer();
        s
    };
    let mut canvas = Canvas::default();
    let mut tracker = DamageTracker::new();
    let mut scroll = 200.0;
    let mut moved = 0;
    for step in [0, 1, 7, -3, 64, -90, 131, 2, -201, 33, 5, 5] {
        scroll += step as f32;
        let scene = scene(scroll);
        let update = tracker.update_scrolling(&scene);
        moved += u32::from(update.moved.is_some());
        gpu.render(&mut canvas, &scene, &update, &mut Font)?;
        let (kept, expected) = (gpu.read(&canvas)?, full(&mut gpu, &scene)?);
        let wrong = kept.iter().zip(&expected).filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "step {step}: {update:?}");
    }
    assert!(moved >= 10, "{moved}");
    Ok(())
}

#[test]
fn a_move_that_the_canvas_cannot_do_draws_everything() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let before = rows((300, 200), 0);
    let after = rows((300, 200), 30);
    let expected = full(&mut gpu, &after)?;
    let whole = IntRect::new(0, 0, 300, 200);
    let moved = |area| Update {
        damage: Damage::None,
        moved: Some(Move {
            area,
            dx: 0,
            dy: -30,
            region: whole,
        }),
    };
    // A canvas that holds nothing yet, and one of another size.
    let mut canvas = Canvas::default();
    let fits = moved(IntRect::new(0, 0, 300, 170));
    gpu.render(&mut canvas, &after, fits, &mut Font)?;
    assert!(gpu.read(&canvas)? == expected);
    gpu.render(&mut canvas, &rows((280, 200), 0), &Damage::Full, &mut Font)?;
    gpu.render(&mut canvas, &after, fits, &mut Font)?;
    assert!(gpu.read(&canvas)? == expected);
    // Pixels from outside the canvas.
    gpu.render(&mut canvas, &before, &Damage::Full, &mut Font)?;
    gpu.render(&mut canvas, &after, moved(whole), &mut Font)?;
    assert!(gpu.read(&canvas)? == expected);
    Ok(())
}
