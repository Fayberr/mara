//! The natural size of a source before its pixels are there, so that a picture
//! takes its place when it is mounted.
//!
//! Bytes are asked directly: their header is in memory. A file is not read on
//! this thread, so what was learned of it is remembered for the next time.

use crate::source::PictureSource;
use mara_media::DecodeLimits;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

/// Enough for any list being scrolled through. Past it the memory is dropped
/// and filled again by what loads.
const MOST: usize = 4096;

thread_local! {
    static FILES: RefCell<HashMap<PathBuf, (u32, u32)>> = RefCell::default();
}

/// The size of `source`, as far as it can be told without decoding.
pub(crate) fn known(source: &PictureSource, limits: &DecodeLimits) -> Option<(u32, u32)> {
    match source {
        PictureSource::Path(path) => FILES.with_borrow(|files| files.get(path).copied()),
        PictureSource::Bytes(bytes) => mara_media::probe_size(bytes, limits),
        PictureSource::Image(image) => Some(image.size),
    }
}

pub(crate) fn remember(source: &PictureSource, size: (u32, u32)) {
    let PictureSource::Path(path) = source else {
        return;
    };
    FILES.with_borrow_mut(|files| {
        if files.len() >= MOST {
            files.clear();
        }
        files.insert(path.clone(), size);
    });
}

pub(crate) fn forget(source: &PictureSource) {
    if let PictureSource::Path(path) = source {
        FILES.with_borrow_mut(|files| files.remove(path));
    }
}
