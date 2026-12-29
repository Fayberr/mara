//! Render a PNG gallery or time the release renderer at 1920x1080.
//!
//! ```text
//! scripts/cargo run --release -p mara-cpu --example showcase -- /tmp/mara-cpu-showcase
//! scripts/cargo run --release -p mara-cpu --example showcase -- --bench
//! ```

#[path = "showcase/application.rs"]
mod application;
#[path = "showcase/art.rs"]
mod art;
#[path = "showcase/features.rs"]
mod features;

use art::DemoFont;
use mara_cpu::{CpuRenderer, Target};
use mara_scene::{Damage, Scene};
use mara_types::IntRect;
use std::error::Error;
use std::fs::{File, create_dir_all};
use std::hint::black_box;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn Error>> {
    let output = std::env::args_os()
        .nth(1)
        .ok_or("Pass an output directory, --bench, or --memory")?;
    if output == "--memory" {
        memory()?;
        return Ok(());
    }
    if output == "--bench" {
        benchmark(std::env::args().nth(2).as_deref())?;
        return Ok(());
    }
    let output = PathBuf::from(output);
    create_dir_all(&output)?;
    for (name, scene) in features::scenes() {
        save(&output.join(format!("{name}.png")), &scene)?;
    }
    save(&output.join("app-window.png"), &application::window())?;
    println!("Wrote showcase PNGs to {}", output.display());
    Ok(())
}

fn save(path: &Path, scene: &Scene) -> Result<(), Box<dyn Error>> {
    let (w, h) = scene.size;
    let mut buffer = vec![0; (w * h) as usize];
    CpuRenderer::new().render(
        scene,
        &Damage::Full,
        &mut DemoFont,
        &mut Target::new(&mut buffer, w, h),
    );
    let bytes = buffer
        .into_iter()
        .flat_map(|p| {
            let [b, g, r, a] = p.to_le_bytes();
            let straight = |c: u8| {
                if a == 0 {
                    0
                } else {
                    ((u16::from(c) * 255 + u16::from(a) / 2) / u16::from(a)) as u8
                }
            };
            [straight(r), straight(g), straight(b), a]
        })
        .collect::<Vec<_>>();
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    encoder.write_header()?.write_image_data(&bytes)?;
    Ok(())
}

fn benchmark(only: Option<&str>) -> Result<(), Box<dyn Error>> {
    if !matches!(only, None | Some("cards" | "glass" | "blur")) {
        return Err("Choose cards, glass, or blur as the benchmark filter".into());
    }
    if matches!(only, None | Some("cards")) {
        let cards = application::cards();
        timing("30 cards, full / serial", &cards, None, 45, 1);
        timing("30 cards, full / 4 threads", &cards, None, 45, 4);
        timing(
            "30 cards, 200×40 damage",
            &cards,
            Some(IntRect::new(72, 131, 200, 40)),
            400,
            1,
        );
    }
    if matches!(only, None | Some("glass")) {
        let glass = application::glass_benchmark();
        timing("400×300 glass / serial", &glass, None, 45, 1);
        timing("400×300 glass / 4 requested", &glass, None, 45, 4);
    }
    if matches!(only, None | Some("blur")) {
        timing(
            "1920×1080 blur, sigma 40",
            &application::blur_benchmark(),
            None,
            45,
            1,
        );
    }
    Ok(())
}

fn timing(label: &str, scene: &Scene, rect: Option<IntRect>, samples: usize, threads: usize) {
    let (w, h) = scene.size;
    let mut renderer = CpuRenderer::new();
    renderer.set_threads(threads);
    let mut glyphs = DemoFont;
    let mut pixels = vec![0; (w * h) as usize];
    let mut target = Target::new(&mut pixels, w, h);
    let mut times = Vec::with_capacity(samples);
    renderer.render(scene, &Damage::Full, &mut glyphs, &mut target);
    let rects = rect.map(|r| [r]);
    for i in 0..(samples + 8) {
        let start = Instant::now();
        if let Some(rects) = rects {
            renderer.render_rects(scene, &rects, &mut glyphs, black_box(&mut target));
        } else {
            renderer.render(scene, &Damage::Full, &mut glyphs, black_box(&mut target));
        }
        let elapsed = start.elapsed();
        if i >= 8 {
            times.push(elapsed);
        }
    }
    black_box(target);
    times.sort_unstable();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    let memory = renderer.memory();
    println!(
        "{label:28} p50 {:8.3} ms  p95 {:8.3} ms  range {:8.3}..{:8.3} ms  scratch {:5.2} MiB",
        ms(times[samples / 2]),
        ms(times[(samples * 95).div_ceil(100) - 1]),
        ms(times[0]),
        ms(times[samples - 1]),
        memory.peak_scratch_bytes as f64 / (1024.0 * 1024.0)
    );
}

#[cfg(target_os = "linux")]
fn private_kib() -> std::io::Result<u64> {
    let report = std::fs::read_to_string("/proc/self/smaps_rollup")?;
    Ok(report
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            matches!(key, "Private_Clean" | "Private_Dirty")
                .then(|| value.split_whitespace().next()?.parse::<u64>().ok())
                .flatten()
        })
        .sum())
}

#[cfg(target_os = "linux")]
fn memory() -> Result<(), Box<dyn Error>> {
    let scene = application::window();
    let (w, h) = scene.size;
    let mut pixels = vec![0; (w * h) as usize];
    let mut cpu = CpuRenderer::new();
    cpu.render(
        &scene,
        &Damage::Full,
        &mut DemoFont,
        &mut Target::new(&mut pixels, w, h),
    );
    println!(
        "Rendered private {} KiB  {:?}",
        private_kib()?,
        cpu.memory()
    );
    std::thread::sleep(Duration::from_secs(5));
    cpu.trim();
    println!(
        "Trimmed private  {} KiB  {:?}",
        private_kib()?,
        cpu.memory()
    );
    black_box((&scene, &pixels));
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn memory() -> Result<(), Box<dyn Error>> {
    Err("Private-memory measurement requires Linux smaps_rollup".into())
}
