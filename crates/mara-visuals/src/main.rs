mod browser;
mod sheet;

use std::{path::PathBuf, process::ExitCode};

use mara_visuals::{Case, cases, image::Result, reference, runner};

const USAGE: &str = "visuals refs [filter]\nvisuals check [filter]\nvisuals sheet [filter] --out DIR [--zoom 3] [--per-page 6]\nadd --flaws to any command for the cases where Mara differs";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let command = match command.as_deref().and_then(|s| s.to_str()) {
        Some("-h" | "--help") | None => {
            println!("{USAGE}");
            return Ok(());
        }
        Some(command @ ("refs" | "check" | "sheet")) => command,
        _ => return Err(USAGE.into()),
    };
    let (mut filter, mut out, mut zoom, mut per_page) = (None, None, 3, 6);
    let mut flaws = false;
    while let Some(arg) = args.next() {
        match (command, arg.to_str()) {
            (_, Some("--flaws")) => flaws = true,
            ("sheet", Some("--out")) => {
                out = Some(PathBuf::from(
                    args.next().ok_or("--out requires a directory")?,
                ))
            }
            ("sheet", Some("--zoom")) => zoom = positive(args.next(), "--zoom")?,
            ("sheet", Some("--per-page")) => per_page = positive(args.next(), "--per-page")?,
            (_, Some(value)) if filter.is_none() && !value.starts_with('-') => {
                filter = Some(value.to_owned())
            }
            _ => return Err(format!("unexpected argument {:?}\n{USAGE}", arg).into()),
        }
    }

    let listed = if flaws {
        cases::flaws()?
    } else {
        cases::all()?
    };
    let selected: Vec<_> = listed
        .into_iter()
        .filter(|case| {
            filter
                .as_ref()
                .is_none_or(|filter| case.id.contains(filter))
        })
        .collect();
    if selected.is_empty() {
        return Err("no matching visual cases".into());
    }
    match command {
        "refs" => browser::refresh(&selected, filter.is_some()),
        "check" => check(&selected),
        _ => sheet::write(
            &selected,
            &out.ok_or("sheet requires --out DIR")?,
            zoom,
            per_page as usize,
        ),
    }
}

fn positive(value: Option<std::ffi::OsString>, option: &str) -> Result<u32> {
    value
        .and_then(|s| s.to_str()?.parse().ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("{option} requires a positive integer").into())
}

fn check(cases: &[&Case]) -> Result<()> {
    let hashes = reference::hashes()?;
    let width = cases.iter().map(|c| c.id.len()).max().unwrap_or(2);
    println!(
        "{:<width$}  {:>10}  {:>8}  {:>18}  ok",
        "id", "off pixels", "mean", "limit (off / mean)"
    );
    let mut failed = Vec::new();
    for case in cases {
        let report = runner::compare(case, &hashes);
        let (off, mean) = report.difference.as_ref().map_or_else(
            || ("-".into(), "-".into()),
            |d| {
                (
                    format!("{:.4}%", d.off_pixels * 100.0),
                    format!("{:.4}", d.mean),
                )
            },
        );
        let ok = report.problems.is_empty();
        println!(
            "{:<width$}  {:>10}  {:>8}  {:>18}  {}",
            case.id,
            off,
            mean,
            runner::limit_label(case.check),
            if ok { "yes" } else { "no" }
        );
        if !ok {
            failed.push(format!("{}: {}", case.id, report.problems.join("; ")));
        }
        if let Some(reason) = case.allowance() {
            println!("  {}: {reason}", case.id);
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n").into())
    }
}
