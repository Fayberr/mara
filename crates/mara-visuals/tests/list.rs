use std::{
    collections::BTreeSet,
    fs, io,
    path::{Component, Path},
};

use mara_visuals::{cases, image::Result, reference};

#[derive(Default)]
struct Counts {
    works: usize,
    missing: usize,
    not_tested: usize,
}

fn columns(line: &str) -> Option<(&str, &str, &str)> {
    let line = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    let mut cells = line.splitn(3, '|').map(str::trim);
    Some((cells.next()?, cells.next()?, cells.next()?))
}

fn separator(cell: &str) -> bool {
    let cell = cell.trim_matches(':');
    cell.len() >= 3 && cell.bytes().all(|b| b == b'-')
}

fn proofs(cell: &str) -> impl Iterator<Item = &str> {
    let mut parts = cell.split('`');
    parts.next();
    std::iter::from_fn(move || {
        let proof = parts.next()?;
        parts.next()?;
        Some(proof)
    })
}

fn validate(
    source: &str,
    known: &BTreeSet<&str>,
    test_exists: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut errors = Vec::new();
    let mut counts = Counts::default();
    let mut in_table = false;
    let mut table_count = 0;
    for (index, line) in source.lines().enumerate() {
        let line_number = index + 1;
        if let Some((thing, status, proof)) = columns(line) {
            if (thing, status, proof) == ("Thing", "Status", "Proof or note") {
                in_table = true;
                table_count += 1;
                continue;
            }
            if !in_table || [thing, status, proof].into_iter().all(separator) {
                continue;
            }
            match status {
                "works" => {
                    counts.works += 1;
                    if !proofs(proof).any(|proof| known.contains(proof) || test_exists(proof)) {
                        errors.push(format!("line {line_number}: {thing} needs a case id or existing test in backticks"));
                    }
                }
                "missing" => counts.missing += 1,
                "not tested" => counts.not_tested += 1,
                _ => errors.push(format!("line {line_number}: invalid status {status:?}")),
            }
        } else {
            if in_table && line.trim_start().starts_with('|') {
                errors.push(format!("line {line_number}: malformed visual row"));
            }
            in_table = false;
        }
    }
    if table_count == 0 {
        errors.push("no Thing / Status / Proof or note tables found".into());
    }
    let summary = format!(
        "**Works {}, missing {}, not tested {}, together {}.**",
        counts.works,
        counts.missing,
        counts.not_tested,
        counts.works + counts.missing + counts.not_tested
    );
    let summaries: Vec<_> = source
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("**Works "))
        .collect();
    if summaries != [summary.as_str()] {
        errors.push(format!("expected one totals line: {summary}"));
    }

    let names: BTreeSet<_> = source
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .collect();
    for id in known {
        if !names.contains(id) {
            errors.push(format!("case {id} is missing from docs/VISUALS.md"));
        }
    }
    errors
}

fn has_function(mut source: &str, name: &str) -> bool {
    while let Some(token) = rust_token(&mut source) {
        if token == "fn"
            && rust_token(&mut source) == Some(name)
            && matches!(rust_token(&mut source), Some("(" | "<"))
        {
            return true;
        }
    }
    false
}

fn rust_token<'a>(source: &mut &'a str) -> Option<&'a str> {
    loop {
        *source = source.trim_start();
        if let Some(comment) = source.strip_prefix("//") {
            *source = comment.split_once('\n').map_or("", |(_, after)| after);
        } else if let Some(comment) = source.strip_prefix("/*") {
            let mut cursor = comment;
            let mut depth = 1;
            while depth > 0 {
                let index = cursor.find(['/', '*'])?;
                cursor = &cursor[index..];
                if let Some(rest) = cursor.strip_prefix("/*") {
                    depth += 1;
                    cursor = rest;
                } else if let Some(rest) = cursor.strip_prefix("*/") {
                    depth -= 1;
                    cursor = rest;
                } else {
                    cursor = &cursor[1..];
                }
            }
            *source = cursor;
        } else if let Some(rest) = source.strip_prefix('"') {
            let mut chars = rest.char_indices();
            loop {
                let (i, c) = chars.next()?;
                if c == '\\' {
                    chars.next()?;
                } else if c == '"' {
                    *source = &rest[i + 1..];
                    break;
                }
            }
            return Some("<literal>");
        } else if let Some(rest) = source.strip_prefix("'\\") {
            *source = rest.split_once('\'')?.1;
            if rest.starts_with('\'') {
                *source = source.strip_prefix('\'')?;
            }
            return Some("<literal>");
        } else if let Some(rest) = source.strip_prefix('\'')
            && let Some(c) = rest.chars().next()
            && let Some(after) = rest[c.len_utf8()..].strip_prefix('\'')
        {
            *source = after;
            return Some("<literal>");
        } else {
            for prefix in ["r", "br", "cr"] {
                if let Some(rest) = source.strip_prefix(prefix) {
                    let after_hashes = rest.trim_start_matches('#');
                    if let Some(body) = after_hashes.strip_prefix('"') {
                        let hashes = rest.len() - after_hashes.len();
                        let end = format!("\"{}", "#".repeat(hashes));
                        *source = body.split_once(&end)?.1;
                        return Some("<literal>");
                    }
                }
            }
            let first = source.chars().next()?;
            let word = |c: char| c.is_alphanumeric() || c == '_';
            let len = if word(first) {
                source.find(|c| !word(c)).unwrap_or(source.len())
            } else {
                first.len_utf8()
            };
            let (token, rest) = source.split_at(len);
            *source = rest;
            return Some(token);
        }
    }
}

fn test_exists(root: &Path, proof: &str) -> bool {
    let Some((path, name)) = proof.rsplit_once("::") else {
        return false;
    };
    let path = Path::new(path);
    if path.extension().and_then(|s| s.to_str()) != Some("rs")
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || name.is_empty()
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return false;
    }
    fs::read_to_string(root.join(path)).is_ok_and(|source| has_function(&source, name))
}

#[test]
fn catalogue_proofs_and_totals_are_current() -> Result<()> {
    let root = reference::root().join("../..");
    let source = match fs::read_to_string(root.join("docs/VISUALS.md")) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            println!(
                "docs/VISUALS.md is absent in this tree; catalogue parser covered by inline fixtures"
            );
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    let known = cases::all()?.into_iter().map(|case| case.id).collect();
    let errors = validate(&source, &known, |proof| test_exists(&root, proof));
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}

const TABLE: &str = "| Thing | Status | Proof or note |
| --- | :---: | --- |
| Fill | works | `solid-fill` |
| Filter | works | `crates/mara-visuals/tests/list.rs::catalogue_proofs_and_totals_are_current` |

| Thing | Status | Proof or note |
| --- | --- | --- |
| Texture | not tested | check this next |
| Window | missing | gap |

**Works 2, missing 1, not tested 1, together 4.**
";

#[test]
fn parser_counts_multiple_tables_and_resolves_test_proofs() {
    let root = reference::root().join("../..");
    let errors = validate(TABLE, &BTreeSet::from(["solid-fill"]), |proof| {
        test_exists(&root, proof)
    });
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn parser_rejects_bad_rows_proofs_missing_cases_and_stale_totals() {
    let source = TABLE.replace("not tested |", "unknown |").replace(
        "::catalogue_proofs_and_totals_are_current`",
        "::unknown_fn`",
    );
    let errors = validate(
        &source,
        &BTreeSet::from(["solid-fill", "fill", "unknown-case"]),
        |_| false,
    );
    assert!(errors.iter().any(|error| error.contains("invalid status")));
    assert!(errors.iter().any(|error| error.contains("existing test")));
    assert!(
        errors
            .iter()
            .any(|error| error.contains("case unknown-case"))
    );
    assert!(errors.iter().any(|error| error.contains("case fill ")));
    assert!(errors.iter().any(|error| error.contains("totals line")));
}

#[test]
fn test_proofs_require_exact_path_and_function() {
    let root = reference::root().join("../..");
    let path = "crates/mara-visuals/tests/list.rs";
    assert!(!test_exists(&root, &format!("{path}::parser_counts")));
    assert!(!test_exists(&root, &format!("{path}::missing_function")));
    assert!(!test_exists(
        &root,
        "crates/mara-visuals/tests/missing.rs::test_proofs"
    ));
    assert!(!test_exists(
        &root,
        &format!("../{path}::test_proofs_require_exact_path_and_function")
    ));
}

#[test]
fn function_lookup_ignores_comments_and_literals() {
    let source = r###"
// fn commented() {}
/* fn blocked() { /* nested */ } */
const TEXT: &str = r#"
fn quoted() {}
"#;
const QUOTE: char = '"';
#[test] fn present() {}
"###;
    assert!(!has_function(source, "commented"));
    assert!(!has_function(source, "blocked"));
    assert!(!has_function(source, "quoted"));
    assert!(has_function(source, "present"));
}
