use std::path::PathBuf;

use mara_visuals::{cases, image::Result, reference, runner};

#[test]
fn all_pictures_match_and_still_cases_are_idle() -> Result<()> {
    let output = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("visuals-failures");
    let hashes = reference::hashes()?;
    let mut failures = Vec::new();
    for case in cases::all()? {
        let comparison = runner::compare(case, &hashes);
        if comparison.problems.is_empty() {
            continue;
        }
        failures.push(format!("{}: {}", case.id, comparison.problems.join("; ")));
        if let Err(error) = runner::write_pictures(case, &comparison, &output) {
            failures.push(format!(
                "{}: failed to write diagnostic PNGs: {error}",
                case.id
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{}\nAvailable pictures are in {}",
        failures.join("\n"),
        output.display()
    );
    Ok(())
}
