//! The visual case groups. New cases go in the corresponding group file.

use crate::Case;

mod animation;
mod backgrounds;
mod borders;
mod boxes;
mod clipping;
mod color;
mod compositing;
mod controls;
mod direction;
mod edges;
pub mod effects;
mod filters;
mod fonts;
mod gradients;
mod images;
mod layout;
mod masks;
mod media;
mod moves;
mod ovals;
mod pointer;
mod scrolling;
mod shadows;
mod system;
mod tables;
mod text;
mod text_lines;
mod text_paint;
mod transforms;
mod vector;

/// Cases that show where Mara differs from the browser. They are not part of
/// [`all`], so the test run stays green; `visuals sheet --flaws` shows them.
pub fn flaws() -> Result<Vec<&'static Case>, String> {
    // A group that gets a FLAWS slice adds its line here.
    let groups = [
        borders::FLAWS,
        boxes::FLAWS,
        clipping::FLAWS,
        color::FLAWS,
        compositing::FLAWS,
        fonts::FLAWS,
        gradients::FLAWS,
        images::FLAWS,
        shadows::FLAWS,
        text::FLAWS,
        transforms::FLAWS,
    ];
    let mut cases: Vec<_> = groups.into_iter().flatten().collect();
    cases.sort_unstable_by_key(|case| case.id);
    let passing = all()?;
    for case in &cases {
        case.validate()?;
        if passing.iter().any(|other| other.id == case.id) {
            return Err(format!("duplicate visual case id {}", case.id));
        }
    }
    Ok(cases)
}

/// All validated cases in stable id order.
pub fn all() -> Result<Vec<&'static Case>, String> {
    let groups = [
        animation::CASES,
        backgrounds::CASES,
        borders::CASES,
        boxes::CASES,
        clipping::CASES,
        color::CASES,
        compositing::CASES,
        controls::CASES,
        direction::CASES,
        edges::CASES,
        effects::CASES,
        filters::CASES,
        fonts::CASES,
        gradients::CASES,
        images::CASES,
        layout::CASES,
        masks::CASES,
        media::CASES,
        moves::CASES,
        ovals::CASES,
        pointer::CASES,
        scrolling::CASES,
        shadows::CASES,
        system::CASES,
        tables::CASES,
        text::CASES,
        text_lines::CASES,
        text_paint::CASES,
        transforms::CASES,
        vector::CASES,
    ];
    let mut cases: Vec<_> = groups.into_iter().flatten().collect();
    cases.sort_unstable_by_key(|case| case.id);
    for case in &cases {
        case.validate()?;
    }
    for pair in cases.windows(2) {
        if pair[0].id == pair[1].id {
            return Err(format!("duplicate visual case id {}", pair[0].id));
        }
    }
    Ok(cases)
}
