//! The family names of registered fonts, and the names asked for that no font has.

use mara_types::SharedStr;
use parley::fontique::{Collection, GenericFamily};
use std::collections::HashSet;

/// What has been registered and asked for.
#[derive(Default)]
pub(crate) struct Families {
    /// Sorted, each once.
    pub registered: Vec<SharedStr>,
    /// Family lists already checked.
    checked: HashSet<SharedStr>,
    /// Names no font has that have not been taken yet.
    unknown: Vec<SharedStr>,
    /// Names reported before.
    reported: HashSet<String>,
}

impl Families {
    pub fn register(&mut self, names: &[SharedStr]) {
        self.registered.extend(names.iter().cloned());
        self.registered.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        self.registered.dedup();
        // A new font may be what a list was missing.
        self.checked.clear();
    }

    /// Notes the names of `list` that match nothing. A list with a generic
    /// family such as `sans-serif` is a chain of fallbacks, where missing names
    /// are expected.
    pub fn check(&mut self, collection: &mut Collection, list: &SharedStr) {
        if self.checked.contains(list) {
            return;
        }
        self.checked.insert(list.clone());
        let names = || {
            list.split(',')
                .map(|n| n.trim().trim_matches(['"', '\'']))
                .filter(|n| !n.is_empty())
        };
        if names().any(|n| GenericFamily::parse(n).is_some()) {
            return;
        }
        for name in names() {
            if collection.family_id(name).is_none() && self.reported.insert(name.to_lowercase()) {
                self.unknown.push(name.to_owned().into());
            }
        }
    }

    pub fn take_unknown(&mut self) -> Vec<SharedStr> {
        std::mem::take(&mut self.unknown)
    }
}
