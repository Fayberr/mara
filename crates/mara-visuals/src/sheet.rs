use std::{fs, path::Path};

use mara_testing::TestApp;
use mara_ui::prelude::*;
use mara_visuals::{
    Case, Check,
    image::{AMPLIFICATION, Picture, Result, difference_image},
    reference, runner,
};

const WIDTH_LIMIT: u32 = 2200;
const GAP: u32 = 10;
const HEADER: u32 = 48;
const BACKGROUND: u32 = 0xffe6_e9ee;

struct Row<'a> {
    case: &'a Case,
    actual: Picture,
    expected: Picture,
}

impl Row<'_> {
    fn size(&self) -> (u32, u32) {
        (
            self.actual.size.0.max(self.expected.size.0),
            self.actual.size.1.max(self.expected.size.1),
        )
    }

    fn labels(&self, width: u32, column_width: u32) -> Picture {
        let reference_label = match self.case.check {
            Check::Browser(_) => "Browser",
            Check::Own(_) => "Mara snapshot",
        };
        let labels = [
            "Mara".to_owned(),
            reference_label.to_owned(),
            format!("Difference (amplified {AMPLIFICATION}x)"),
        ];
        let id = self.case.id;
        let app = TestApp::builder()
            .size(width as f32, HEADER as f32)
            .clear(Color::hex(0xe6e9ee))
            .build(|_| {
                column()
                    .padding((0.0, GAP as f32))
                    .gap(4.0)
                    .child(text(id).font_weight(700))
                    .child(row().gap(GAP as f32).children(
                        labels.map(|label| text(label).width(column_width as f32).font_size(12.0)),
                    ))
            });
        Picture::from(app.pixels())
    }
}

pub fn write(cases: &[&Case], out: &Path, requested_zoom: u32, per_page: usize) -> Result<()> {
    let hashes = reference::hashes()?;
    fs::create_dir_all(out)?;
    let mut errors = Vec::new();
    for (page, cases) in cases.chunks(per_page).enumerate() {
        let mut rows = Vec::new();
        for case in cases {
            let report = runner::compare(case, &hashes);
            if let (Some(actual), Some(expected)) = (report.actual, report.expected) {
                rows.push(Row {
                    case,
                    actual,
                    expected,
                });
                for problem in report.problems {
                    eprintln!("{}: {problem}", case.id);
                }
            } else {
                errors.push(format!("{}: {}", case.id, report.problems.join("; ")));
            }
        }
        if !rows.is_empty() {
            let path = out.join(format!("sheet-{:03}.png", page + 1));
            write_page(&rows, &path, requested_zoom)?;
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n").into())
    }
}

fn write_page(rows: &[Row<'_>], path: &Path, requested_zoom: u32) -> Result<()> {
    let widest = rows.iter().map(|r| r.size().0).max().ok_or("empty sheet")?;
    let zoom = requested_zoom.min((WIDTH_LIMIT - 4 * GAP) / 3 / widest);
    if zoom == 0 {
        return Err(format!("case width {widest} cannot fit three columns on a sheet").into());
    }
    let column_width = (widest * zoom).max(170);
    let width = 4 * GAP + 3 * column_width;
    let height = rows
        .iter()
        .try_fold(GAP, |height, r| {
            r.size()
                .1
                .checked_mul(zoom)?
                .checked_add(HEADER + GAP)?
                .checked_add(height)
        })
        .ok_or("sheet height overflow")?;
    let mut sheet = Picture::solid((width, height), BACKGROUND);
    let mut y = GAP;
    for row in rows {
        sheet.blit(&row.labels(width, column_width), 0, y, 1);
        y += HEADER;
        let diff = difference_image(&row.actual, &row.expected);
        for (i, image) in [&row.actual, &row.expected, &diff].into_iter().enumerate() {
            sheet.blit(image, GAP + i as u32 * (column_width + GAP), y, zoom);
        }
        y += row.size().1 * zoom + GAP;
    }
    sheet.save(path)?;
    println!("{} ({width}x{height}, {zoom}x zoom)", path.display());
    Ok(())
}
