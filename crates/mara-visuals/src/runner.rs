//! Drives the headless case and reports mismatches without stopping the suite.

use std::{
    any::Any,
    collections::BTreeMap,
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};

use crate::{
    Case, Check,
    image::{Difference, Picture, Result, difference_image},
    reference,
};

#[derive(Debug, Default)]
pub struct Comparison {
    pub actual: Option<Picture>,
    pub expected: Option<Picture>,
    pub difference: Option<Difference>,
    pub problems: Vec<String>,
}

fn panic_message(panic: Box<dyn Any + Send>) -> String {
    if let Some(message) = panic.downcast_ref::<String>() {
        return message.clone();
    }
    if let Some(message) = panic.downcast_ref::<&str>() {
        return (*message).to_owned();
    }
    "unknown panic".into()
}

pub fn capture(case: &Case) -> Result<(Picture, Option<String>)> {
    let mut app = catch_unwind(AssertUnwindSafe(|| {
        let mut app = case.mount();
        app.render();
        app
    }))
    .map_err(panic_message)?;
    let picture = Picture::from(app.pixels());
    let idle_error = catch_unwind(AssertUnwindSafe(|| case.assert_idle(&mut app)))
        .err()
        .map(panic_message);
    Ok((picture, idle_error))
}

fn within(check: Check, d: &Difference) -> bool {
    match check {
        Check::Browser(limits) => d.off_pixels <= limits.off_pixels && d.mean <= limits.mean,
        Check::Own(_) => d.max <= 2,
    }
}

pub fn compare(case: &Case, hashes: &BTreeMap<String, u64>) -> Comparison {
    let mut report = Comparison::default();
    match capture(case) {
        Ok((picture, idle_error)) => {
            report.actual = Some(picture);
            report.problems.extend(idle_error);
        }
        Err(error) => report.problems.push(error.to_string()),
    }
    let path = reference::path(case);
    let stale = match case.check {
        Check::Browser(_) if hashes.get(case.id) != Some(&reference::digest(case)) => {
            Some("HTML reference is missing or outdated")
        }
        Check::Own(_) if hashes.contains_key(case.id) => {
            Some("reference is still a Chromium screenshot")
        }
        _ => None,
    };
    if let Some(reason) = stale {
        report
            .problems
            .push(format!("{reason}; run visuals refs {}", case.id));
    }
    match Picture::load(&path) {
        Ok(picture) => report.expected = Some(picture),
        Err(error) => report.problems.push(format!(
            "{}: {error}; run visuals refs {}",
            path.display(),
            case.id
        )),
    }
    if let (Some(actual), Some(expected)) = (&report.actual, &report.expected) {
        match Difference::compare(actual, expected) {
            Ok(d) => {
                if !within(case.check, &d) {
                    report.problems.push(format!(
                        "off {:.4}%, mean {:.4}, max {} exceeds {}",
                        d.off_pixels * 100.0,
                        d.mean,
                        d.max,
                        limit_label(case.check)
                    ));
                }
                report.difference = Some(d);
            }
            Err(error) => report.problems.push(error.to_string()),
        }
    }
    report
}

pub fn limit_label(check: Check) -> String {
    match check {
        Check::Browser(limits) => format!("{:.3}% / {:.3}", limits.off_pixels * 100.0, limits.mean),
        Check::Own(_) => "max 2".into(),
    }
}

pub fn write_pictures(case: &Case, report: &Comparison, out: &Path) -> Result<()> {
    fs::create_dir_all(out)?;
    if let Some(actual) = &report.actual {
        actual.save(&out.join(format!("{}-mara.png", case.id)))?;
    }
    if let Some(expected) = &report.expected {
        let label = match case.check {
            Check::Browser(_) => "browser",
            Check::Own(_) => "snapshot",
        };
        expected.save(&out.join(format!("{}-{label}.png", case.id)))?;
    }
    if let (Some(actual), Some(expected)) = (&report.actual, &report.expected) {
        difference_image(actual, expected)
            .save(&out.join(format!("{}-difference.png", case.id)))?;
    }
    Ok(())
}

#[cfg(feature = "gpu")]
pub fn capture_gpu(case: &Case, gpu: &mut mara_gpu::Gpu) -> Result<(Picture, Picture)> {
    use mara_gpu::Canvas;
    use mara_scene::{Damage, host::WindowContent};

    let mut app = case.mount();
    let cpu = Picture::from(app.render());
    // TestApp exposes its Ui but not its glyph source. Borrow it through the
    // normal host frame at the same fake instant so both tiers draw the same state.
    let now = app.now();
    let frame = app.ui_mut().frame(now);
    let mut canvas = Canvas::default();
    gpu.render(&mut canvas, frame.scene, &Damage::Full, frame.glyphs)?;
    let pixels = gpu.read(&canvas);
    gpu.release(canvas);
    let errors = gpu.take_shader_errors();
    if let Some(error) = errors.first() {
        return Err(error.message.to_string().into());
    }
    Ok((
        cpu,
        Picture {
            size: frame.scene.size,
            pixels: pixels?,
        },
    ))
}
