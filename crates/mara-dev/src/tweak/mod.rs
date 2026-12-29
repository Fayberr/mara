//! Reading the literal of a `tweak!(..)` from its source file.
//!
//! A site is known by the line and column the compiler saw. From then on it is
//! the n-th tweak of its file, so that editing a value, which may move later
//! ones on the same line, keeps every site pointing at its own literal.

mod lex;
mod value;

pub use value::parse_into;

use lex::{Kind, Token};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One `tweak!` in a source text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Where the macro call starts, as `line!()` and `column!()` report it.
    pub line: u32,
    pub column: u32,
    /// The literal's byte range.
    pub start: usize,
    pub end: usize,
}

/// Every `tweak!` with a literal in `source`, in source order.
///
/// ```
/// let found = mara_dev::tweak::find("let gap = tweak!(12.0); // tweak!(9)");
/// assert_eq!(found.len(), 1);
/// assert_eq!((found[0].line, found[0].column), (1, 11));
/// ```
pub fn find(source: &str) -> Vec<Found> {
    let tokens = lex::lex(source);
    let text = |t: &Token| &source[t.start..t.end];
    let punct = |i: usize, c: u8| tokens.get(i).is_some_and(|t| t.kind == Kind::Punct(c));
    let open = |i: usize| punct(i, b'(') || punct(i, b'[') || punct(i, b'{');
    let close = |i: usize| punct(i, b')') || punct(i, b']') || punct(i, b'}');
    // The byte range of a literal starting at token `i`, and the token after it.
    let literal = |mut i: usize| {
        let start = tokens.get(i)?.start;
        if punct(i, b'-') {
            i += 1;
        }
        let t = tokens.get(i)?;
        let fits = match t.kind {
            Kind::Number | Kind::Str => true,
            Kind::Ident => matches!(text(t), "true" | "false"),
            _ => false,
        };
        fits.then_some((start, t.end, i + 1))
    };
    let mut out = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if token.kind != Kind::Ident
            || text(token) != "tweak"
            || !punct(i + 1, b'!')
            || !open(i + 2)
        {
            continue;
        }
        let mut at = i + 3;
        // `tweak!(Color::hex(0x2563eb))`: the number inside is the value.
        let color = tokens.get(at).is_some_and(|t| text(t) == "Color")
            && punct(at + 1, b':')
            && punct(at + 2, b':')
            && tokens.get(at + 3).is_some_and(|t| text(t) == "hex")
            && punct(at + 4, b'(');
        if color {
            at += 5;
        }
        let Some((start, end, after)) = literal(at) else {
            continue;
        };
        if !close(after) {
            continue;
        }
        // A call starts where its path does: `mara::tweak!`.
        let mut first = i;
        while first >= 2 && punct(first - 1, b':') && punct(first - 2, b':') {
            first -= 2;
            if first >= 1 && tokens[first - 1].kind == Kind::Ident {
                first -= 1;
            } else {
                break;
            }
        }
        out.push(Found {
            line: tokens[first].line,
            column: tokens[first].column,
            start,
            end,
        });
    }
    out
}

/// `source` with the value of every tweak blanked. Two versions of a file with
/// the same mask differ only in tweaked values, so no rebuild is needed.
///
/// ```
/// use mara_dev::tweak::mask;
/// assert_eq!(mask("f(tweak!(1), 2)"), mask("f(tweak!(300), 2)"));
/// assert_ne!(mask("f(tweak!(1), 2)"), mask("f(tweak!(1), 3)"));
/// ```
pub fn mask(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut from = 0;
    for found in find(source) {
        out.push_str(&source[from..found.start]);
        out.push('\u{1}');
        from = found.end;
    }
    out.push_str(&source[from..]);
    out
}

#[derive(Default)]
struct File {
    /// Line and column of each site when first read.
    places: Vec<(u32, u32)>,
    values: Vec<String>,
}

fn values(source: &str, found: &[Found]) -> Vec<String> {
    found
        .iter()
        .map(|f| source[f.start..f.end].to_string())
        .collect()
}

/// The tweak values of the files a running program has asked about.
#[derive(Default)]
pub struct Sources {
    files: HashMap<PathBuf, File>,
}

/// A literal whose text changed in [`Sources::reload`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    pub path: PathBuf,
    /// Line and column as the site was first asked for.
    pub place: (u32, u32),
}

impl std::fmt::Debug for Sources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sources")
            .field("files", &self.files.len())
            .finish()
    }
}

impl Sources {
    /// The current text of the literal at a call site. `None` if the file cannot
    /// be read or has no tweak there, in which case the compiled value stands.
    pub fn literal(&mut self, path: &Path, line: u32, column: u32) -> Option<&str> {
        if !self.files.contains_key(path) {
            let source = std::fs::read_to_string(path).ok()?;
            let found = find(&source);
            let file = File {
                places: found.iter().map(|f| (f.line, f.column)).collect(),
                values: values(&source, &found),
            };
            self.files.insert(path.to_path_buf(), file);
        }
        let file = self.files.get(path)?;
        let i = file.places.iter().position(|&p| p == (line, column))?;
        file.values.get(i).map(String::as_str)
    }

    /// Reads every file again and reports the literals that differ. A file whose
    /// number of tweaks changed is left as it was: a rebuild has to follow.
    pub fn reload(&mut self) -> Vec<Changed> {
        let mut changed = Vec::new();
        for (path, file) in &mut self.files {
            let Ok(source) = std::fs::read_to_string(path) else {
                continue;
            };
            let found = find(&source);
            if found.len() != file.places.len() {
                continue;
            }
            for (i, value) in values(&source, &found).into_iter().enumerate() {
                if file.values[i] != value {
                    changed.push(Changed {
                        path: path.clone(),
                        place: file.places[i],
                    });
                    file.values[i] = value;
                }
            }
        }
        changed
    }

    /// The files asked about so far.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.files.keys().map(PathBuf::as_path)
    }
}

/// Finds the file `file!()` named. Cargo gives paths relative to the workspace
/// root, which is the manifest directory or one of its parents.
pub fn source_path(manifest_dir: &str, file: &str) -> PathBuf {
    let file = Path::new(file);
    if file.is_absolute() {
        return file.to_path_buf();
    }
    Path::new(manifest_dir)
        .ancestors()
        .map(|dir| dir.join(file))
        .find(|path| path.is_file())
        .unwrap_or_else(|| Path::new(manifest_dir).join(file))
}

#[cfg(test)]
mod tests;
