//! Stable browser inputs and the reference digest manifest.

use std::{collections::BTreeMap, fs, io, path::PathBuf};

use crate::{Case, image::Result};

pub const MANIFEST: &str = "html-hashes.txt";

const WRAPPER: &str = r#"<!doctype html>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; font-src file:; img-src file: data:; media-src file: data:; form-action 'none'">
<style>
@font-face { font-family: Inter; src: url('test-fonts/InterVariable.ttf'); font-weight: 100 900; }
@font-face { font-family: 'Inter Variable'; src: url('test-fonts/InterVariable.ttf'); font-weight: 100 900; }
@font-face { font-family: 'JetBrains Mono'; src: url('test-fonts/JetBrainsMono-Regular.ttf'); }
@font-face { font-family: 'Noto Sans Arabic'; src: url('test-fonts/NotoSansArabic-Regular.ttf'); }
@font-face { font-family: 'Noto Sans Hebrew'; src: url('test-fonts/NotoSansHebrew-Regular.ttf'); }
@font-face { font-family: 'Noto Color Emoji'; src: url('test-fonts/NotoColorEmoji-COLRv1.ttf'); }
body { margin: 0; background: white; color: black; font: 14px Inter; font-optical-sizing: none; }
*, *::before, *::after { box-sizing: border-box; }
</style>
<body>
"#;

pub fn root() -> PathBuf {
    let compiled = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if !compiled.join("assets").is_dir()
        && let Some(root) = std::env::var_os("MARA_VISUALS_ROOT")
    {
        return PathBuf::from(root);
    }
    compiled
}

pub fn path(case: &Case) -> PathBuf {
    root().join("refs").join(format!("{}.png", case.id))
}

pub fn html(case: &Case) -> String {
    format!(
        "{WRAPPER}<!-- viewport {}x{} at {} -->\n{}\n</body>\n",
        case.size.0, case.size.1, case.scale, case.html
    )
}

pub fn digest(case: &Case) -> u64 {
    // Stable FNV-1a, used only to detect changes to the screenshot input.
    html(case)
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

pub fn hashes() -> Result<BTreeMap<String, u64>> {
    let path = root().join("refs").join(MANIFEST);
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.into()),
    };
    parse_hashes(&source)
}

fn parse_hashes(source: &str) -> Result<BTreeMap<String, u64>> {
    let mut hashes = BTreeMap::new();
    let mut previous = "";
    for line in source.lines() {
        let (id, hash) = line
            .split_once(' ')
            .ok_or_else(|| format!("{MANIFEST}: invalid line {line:?}"))?;
        if !crate::valid_id(id) || id <= previous || hash.len() != 16 {
            return Err(format!("{MANIFEST}: malformed or out-of-order entry {line:?}").into());
        }
        hashes.insert(id.to_owned(), u64::from_str_radix(hash, 16)?);
        previous = id;
    }
    Ok(hashes)
}

pub fn manifest(hashes: &BTreeMap<String, u64>) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for (id, digest) in hashes {
        let _ = writeln!(out, "{id} {digest:016x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_testing::TestApp;
    use mara_ui::prelude::*;

    #[test]
    fn wrapper_names_every_registered_font() {
        let app = TestApp::new(|_| row());
        for family in app.ui().font_families() {
            assert!(
                WRAPPER.contains(&format!("font-family: '{family}'"))
                    || WRAPPER.contains(&format!("font-family: {family};")),
                "browser wrapper has no face named {family}"
            );
        }
    }

    #[test]
    fn hashes_track_settings_and_snippet_and_round_trip() -> Result<()> {
        let case = crate::case("picture", |_| row(), "<p>text</p>");
        let a = digest(&case);
        assert_ne!(a, digest(&case.size(241, 161)));
        assert_ne!(a, digest(&case.scale(1.25)));
        assert_ne!(
            a,
            digest(&Case {
                html: "<p>other</p>",
                ..case
            })
        );
        let tracked = BTreeMap::from([(case.id.to_owned(), a)]);
        assert_eq!(parse_hashes(&manifest(&tracked))?, tracked);
        assert!(parse_hashes("picture 0000000000000000\npicture 0000000000000001\n").is_err());
        Ok(())
    }
}
