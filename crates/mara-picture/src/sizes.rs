//! The natural sizes of sources that were decoded before, so that a picture
//! mounted again, as a row of a list is, takes its place before it has loaded.

use crate::source::PictureSource;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

/// Enough for any list being scrolled through. Past it the memory is dropped
/// and filled again by what loads.
const MOST: usize = 4096;

/// A source, cheap to compare. Bytes are known by where they are, not by what
/// they hold: a wrong guess is put right as soon as the decode arrives.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SizeKey {
    Path(PathBuf),
    Bytes(usize, usize),
}

impl SizeKey {
    pub fn of(source: &PictureSource) -> Option<Self> {
        match source {
            PictureSource::Path(path) => Some(Self::Path(path.clone())),
            PictureSource::Bytes(bytes) => Some(Self::Bytes(bytes.as_ptr() as usize, bytes.len())),
            PictureSource::Image(_) => None,
        }
    }
}

thread_local! {
    static SIZES: RefCell<HashMap<SizeKey, (u32, u32)>> = RefCell::default();
}

pub(crate) fn remembered(source: &PictureSource) -> Option<(u32, u32)> {
    let key = SizeKey::of(source)?;
    SIZES.with_borrow(|sizes| sizes.get(&key).copied())
}

pub(crate) fn remember(source: &PictureSource, size: (u32, u32)) {
    let Some(key) = SizeKey::of(source) else {
        return;
    };
    SIZES.with_borrow_mut(|sizes| {
        if sizes.len() >= MOST {
            sizes.clear();
        }
        sizes.insert(key, size);
    });
}

pub(crate) fn forget(source: &PictureSource) {
    if let Some(key) = SizeKey::of(source) {
        SIZES.with_borrow_mut(|sizes| sizes.remove(&key));
    }
}
