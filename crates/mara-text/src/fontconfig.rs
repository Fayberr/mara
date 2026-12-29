//! Linux system fonts, resolved through fontconfig only when a layout needs them.
//!
//! Loading every family up front and sorting all installed fonts for each generic family took
//! about half of the instructions of a small app's start, and kept the whole fontconfig database in
//! memory afterwards. Here a layout asks for exactly the families it names, plus one font for each
//! character none of them covers, and the database is dropped again once the frame is done.

use crate::types::TextStyle;
use icu_properties::props::{ExtendedPictographic, Script};
use icu_properties::{CodePointMapData, CodePointSetData, PropertyNamesShort};
use parley::fontique::{Collection, FallbackKey, FamilyId, GenericFamily, SourceCache};
use skrifa::{FontRef, MetadataProvider};
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, OsStr, c_int};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::NonNull;

use fontconfig_sys as fc;

/// A search for a character looks through every installed font, about half a
/// millisecond each, and pasted text may hold tens of thousands of characters
/// no font has. These bound what such text can cost: per block of 256
/// characters in all, and per layout.
const FAILURES_PER_BLOCK: u8 = 16;
const FAILURES_PER_LAYOUT: usize = 256;

/// What has been resolved so far.
#[derive(Default)]
pub(crate) struct OnDemand {
    /// The loaded config, only while something is being resolved in this frame.
    config: Option<Config>,
    /// Family names that have been looked up, lower case, and what they gave.
    named: HashMap<String, Option<FamilyId>>,
    /// Family stacks (`TextStyle::family` strings) with what they stand for.
    stacks: HashMap<String, Stack>,
    /// Generic families that have been assigned.
    generics: HashMap<GenericFamily, Option<FamilyId>>,
    /// Families picked for characters the requested ones lack, in the order found.
    fallbacks: Vec<FamilyId>,
    /// The ones picked for a generic family, which it lists after its main family.
    extras: HashMap<GenericFamily, Vec<FamilyId>>,
    /// Scripts whose fallback list has been written.
    scripts: Vec<[u8; 4]>,
    /// Characters no installed font has, so that they are not searched for again.
    missing: HashSet<char>,
    /// How many searches failed, by block of 256 characters.
    failures: HashMap<u32, u8>,
    /// How many searches the database was asked for, for the tests.
    #[cfg(test)]
    searches: usize,
    /// Coverage lookups, by family: the regular face.
    faces: HashMap<FamilyId, Option<(parley::fontique::Blob<u8>, u32)>>,
}

/// A resolved `TextStyle::family` string.
#[derive(Clone)]
struct Stack {
    ids: Vec<FamilyId>,
    /// The generic families it names.
    generics: Vec<GenericFamily>,
}

impl OnDemand {
    /// Makes sure the collection can shape `text` with the families of `style` and `spans`.
    pub(crate) fn prepare<'a>(
        &mut self,
        collection: &mut Collection,
        cache: &mut SourceCache,
        style: &'a TextStyle,
        span_families: impl Iterator<Item = &'a str>,
        text: &str,
    ) {
        let mut stacks: Vec<&str> = vec![style.family.as_str()];
        for family in span_families {
            if !stacks.contains(&family) {
                stacks.push(family);
            }
        }
        for stack in &stacks {
            if !self.stacks.contains_key(*stack) {
                let resolved = self.resolve_stack(collection, stack);
                self.stacks.insert((*stack).to_owned(), resolved);
            }
        }
        if text.is_ascii() {
            return; // every usable text font covers ASCII
        }
        let resolved: Vec<Stack> = stacks
            .iter()
            .filter_map(|s| self.stacks.get(*s).cloned())
            .collect();
        let mut wanted_scripts: Vec<[u8; 4]> = vec![*b"Latn", *b"Zyyy"];
        let scripts = CodePointMapData::<Script>::new();
        let names = PropertyNamesShort::<Script>::new();
        let pictographic = CodePointSetData::new::<ExtendedPictographic>();
        let mut emoji = false;
        // A character with the stack that lacks it.
        let mut missing: Vec<(char, usize)> = Vec::new();
        // The same pairs, to ask in constant time.
        let mut listed: HashSet<(char, usize)> = HashSet::new();
        for c in text.chars().filter(|c| !c.is_ascii()) {
            if let Some(tag) = names.get_locale_script(scripts.get(c)) {
                let tag = tag.into_raw();
                if !wanted_scripts.contains(&tag) {
                    wanted_scripts.push(tag);
                }
            }
            if needs_no_glyph(c) || self.missing.contains(&c) {
                continue;
            }
            emoji |= pictographic.contains(c) || ('\u{1F1E6}'..='\u{1F1FF}').contains(&c);
            for (i, stack) in resolved.iter().enumerate() {
                if !listed.contains(&(c, i)) && !self.stack_covers(collection, cache, stack, c) {
                    listed.insert((c, i));
                    missing.push((c, i));
                }
            }
        }
        if emoji && let Some(id) = self.generic(collection, GenericFamily::Emoji) {
            missing.retain(|&(c, _)| {
                !pictographic.contains(c) || !self.covers(collection, cache, id, c)
            });
        }
        let mut grew = false;
        let mut failed = 0;
        for (c, i) in missing {
            let stack = &resolved[i];
            if self.stack_covers(collection, cache, stack, c) {
                continue; // an earlier character brought a font that has this one too
            }
            let block = u32::from(c) >> 8;
            if failed >= FAILURES_PER_LAYOUT
                || self.failures.get(&block).copied() >= Some(FAILURES_PER_BLOCK)
            {
                continue;
            }
            let Some(id) = self.match_char(collection, stack.pattern(), c) else {
                self.missing.insert(c);
                *self.failures.entry(block).or_default() += 1;
                failed += 1;
                continue;
            };
            for &generic in &stack.generics {
                let extras = self.extras.entry(generic).or_default();
                if !extras.contains(&id) {
                    extras.push(id);
                    collection.append_generic_families(generic, std::iter::once(id));
                }
            }
            if !self.fallbacks.contains(&id) {
                self.fallbacks.push(id);
                grew = true;
            }
        }
        if self.fallbacks.is_empty() {
            return;
        }
        // Stacks without a generic family rely on the fallbacks of the script.
        for tag in wanted_scripts {
            if !self.scripts.contains(&tag) {
                self.scripts.push(tag);
                grew = true;
            }
        }
        if grew {
            for &tag in &self.scripts {
                let key = FallbackKey::new(parley::fontique::Script::from_bytes(tag), None);
                collection.set_fallbacks(key, self.fallbacks.iter().copied());
            }
        }
    }

    fn stack_covers(
        &mut self,
        collection: &mut Collection,
        cache: &mut SourceCache,
        stack: &Stack,
        c: char,
    ) -> bool {
        let mut ids = stack.ids.clone();
        for generic in &stack.generics {
            ids.extend(self.extras.get(generic).into_iter().flatten());
        }
        if stack.generics.is_empty() {
            ids.extend(&self.fallbacks);
        }
        ids.into_iter()
            .any(|id| self.covers(collection, cache, id, c))
    }

    /// Forgets the fontconfig database. It is read again if something new has to be resolved.
    pub(crate) fn release(&mut self) {
        self.config = None;
    }

    /// Fonts registered by the app may replace earlier picks.
    pub(crate) fn fonts_changed(&mut self) {
        self.named.clear();
        self.stacks.clear();
        self.faces.clear();
        self.missing.clear();
        self.failures.clear();
    }

    fn resolve_stack(&mut self, collection: &mut Collection, stack: &str) -> Stack {
        let mut ids = Vec::new();
        let mut generics = Vec::new();
        for name in stack.split(',') {
            let name = name.trim().trim_matches(['"', '\'']);
            if name.is_empty() {
                continue;
            }
            let id = match GenericFamily::parse(name) {
                Some(generic) => {
                    generics.push(generic);
                    self.generic(collection, generic)
                }
                None => self.named(collection, name),
            };
            ids.extend(id);
        }
        // A stack that names only missing families must still show its text.
        if generics.is_empty() {
            ids.extend(self.generic(collection, GenericFamily::SansSerif));
        }
        Stack { ids, generics }
    }

    fn generic(&mut self, collection: &mut Collection, generic: GenericFamily) -> Option<FamilyId> {
        if let Some(&id) = self.generics.get(&generic) {
            return id;
        }
        let query = match generic {
            GenericFamily::Serif | GenericFamily::UiSerif => c"serif",
            GenericFamily::Monospace | GenericFamily::UiMonospace => c"monospace",
            GenericFamily::SystemUi => c"system-ui",
            GenericFamily::Cursive => c"cursive",
            GenericFamily::Fantasy => c"fantasy",
            GenericFamily::Emoji => c"emoji",
            GenericFamily::Math => c"math",
            _ => c"sans-serif",
        };
        let id = self
            .config()
            .and_then(|config| config.best_family(query, None))
            .and_then(|name| self.named(collection, &name));
        self.generics.insert(generic, id);
        collection.set_generic_families(generic, id.into_iter());
        id
    }

    /// Looks a family up by its exact name, loading its files the first time.
    fn named(&mut self, collection: &mut Collection, name: &str) -> Option<FamilyId> {
        let key = name.to_lowercase();
        if let Some(&id) = self.named.get(&key) {
            return id;
        }
        let id = collection.family_id(name).or_else(|| {
            let paths = self.config()?.family_files(name);
            if paths.is_empty() {
                return None;
            }
            collection.load_fonts_from_paths(paths);
            collection.family_id(name)
        });
        self.named.insert(key, id);
        id
    }

    fn match_char(
        &mut self,
        collection: &mut Collection,
        family: &CStr,
        c: char,
    ) -> Option<FamilyId> {
        #[cfg(test)]
        {
            self.searches += 1;
        }
        let name = self.config()?.best_family(family, Some(c))?;
        self.named(collection, &name)
    }

    fn covers(
        &mut self,
        collection: &mut Collection,
        cache: &mut SourceCache,
        id: FamilyId,
        c: char,
    ) -> bool {
        let face = self.faces.entry(id).or_insert_with(|| {
            let family = collection.family(id)?;
            let font = family.default_font()?;
            Some((font.load(Some(cache))?, font.index()))
        });
        face.as_ref().is_some_and(|(blob, index)| {
            FontRef::from_index(blob.as_ref(), *index)
                .is_ok_and(|font| font.charmap().map(c).is_some())
        })
    }

    fn config(&mut self) -> Option<&Config> {
        if self.config.is_none() {
            self.config = Config::load();
        }
        self.config.as_ref()
    }
}

impl Stack {
    /// What fontconfig is asked for when this stack lacks a character.
    fn pattern(&self) -> &'static CStr {
        match self.generics.first() {
            Some(GenericFamily::Monospace | GenericFamily::UiMonospace) => c"monospace",
            Some(GenericFamily::Serif | GenericFamily::UiSerif) => c"serif",
            _ => c"sans-serif",
        }
    }
}

/// Joiners, selectors and other characters that draw nothing of their own.
fn needs_no_glyph(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(c,
            '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}'
            | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{E0000}'..='\u{E01EF}')
}

/// A loaded fontconfig configuration with its font lists.
struct Config(NonNull<fc::FcConfig>);

// SAFETY: a configuration is not tied to the thread that made it, and `OnDemand` only reaches it
// through `&mut self`, so no two threads use it at once.
unsafe impl Send for Config {}

impl Drop for Config {
    fn drop(&mut self) {
        // SAFETY: the pointer came from `FcInitLoadConfigAndFonts` and is destroyed once.
        unsafe { fc::FcConfigDestroy(self.0.as_ptr()) }
    }
}

/// An owned pattern.
struct Pattern(NonNull<fc::FcPattern>);

impl Pattern {
    fn with_family(family: &CStr) -> Option<Pattern> {
        // SAFETY: a fresh pattern, and fontconfig copies the string it is given.
        unsafe {
            let pattern = Pattern(NonNull::new(fc::FcPatternCreate())?);
            fc::FcPatternAddString(
                pattern.0.as_ptr(),
                fc::constants::FC_FAMILY.as_ptr(),
                family.as_ptr().cast(),
            );
            Some(pattern)
        }
    }
}

impl Drop for Pattern {
    fn drop(&mut self) {
        // SAFETY: the pattern is owned by this wrapper.
        unsafe { fc::FcPatternDestroy(self.0.as_ptr()) }
    }
}

/// Reads string number `n` of a pattern, copying it out.
fn string(pattern: *mut fc::FcPattern, object: &CStr, n: c_int) -> Option<Vec<u8>> {
    let mut value: *mut fc::FcChar8 = std::ptr::null_mut();
    // SAFETY: the pattern is alive; on a match `value` points into it, and is copied at once.
    unsafe {
        if fc::FcPatternGetString(pattern, object.as_ptr(), n, &mut value) != fc::FcResultMatch
            || value.is_null()
        {
            return None;
        }
        Some(CStr::from_ptr(value.cast()).to_bytes().to_vec())
    }
}

impl Config {
    fn load() -> Option<Config> {
        // SAFETY: returns an owned configuration or null.
        NonNull::new(unsafe { fc::FcInitLoadConfigAndFonts() }).map(Config)
    }

    /// The family fontconfig prefers for `family`, or for `c` within it.
    fn best_family(&self, family: &CStr, c: Option<char>) -> Option<String> {
        let pattern = Pattern::with_family(family)?;
        // SAFETY: all pointers are alive for the calls; the char set is copied by the pattern.
        unsafe {
            if let Some(c) = c {
                let set = fc::FcCharSetCreate();
                if set.is_null() {
                    return None;
                }
                fc::FcCharSetAddChar(set, u32::from(c));
                fc::FcPatternAddCharSet(
                    pattern.0.as_ptr(),
                    fc::constants::FC_CHARSET.as_ptr(),
                    set,
                );
                fc::FcCharSetDestroy(set);
            }
            fc::FcConfigSubstitute(self.0.as_ptr(), pattern.0.as_ptr(), fc::FcMatchPattern);
            fc::FcDefaultSubstitute(pattern.0.as_ptr());
            let mut result = fc::FcResultNoMatch;
            let found = Pattern(NonNull::new(fc::FcFontMatch(
                self.0.as_ptr(),
                pattern.0.as_ptr(),
                &mut result,
            ))?);
            if let Some(c) = c {
                let mut set: *mut fc::FcCharSet = std::ptr::null_mut();
                let has = fc::FcPatternGetCharSet(
                    found.0.as_ptr(),
                    fc::constants::FC_CHARSET.as_ptr(),
                    0,
                    &mut set,
                ) == fc::FcResultMatch
                    && fc::FcCharSetHasChar(set, u32::from(c)) != 0;
                if !has {
                    return None;
                }
            }
            string(found.0.as_ptr(), fc::constants::FC_FAMILY, 0)
                .and_then(|name| String::from_utf8(name).ok())
        }
    }

    /// Every file of the family with exactly this name.
    fn family_files(&self, name: &str) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let Ok(name) = CString::new(name) else {
            return files;
        };
        let Some(pattern) = Pattern::with_family(&name) else {
            return files;
        };
        // SAFETY: the object set and font set are owned here and destroyed before returning; the
        // fonts in the set stay alive as long as the set.
        unsafe {
            let objects = fc::FcObjectSetCreate();
            if objects.is_null() {
                return files;
            }
            fc::FcObjectSetAdd(objects, fc::constants::FC_FILE.as_ptr());
            let fonts = fc::FcFontList(self.0.as_ptr(), pattern.0.as_ptr(), objects);
            fc::FcObjectSetDestroy(objects);
            if fonts.is_null() {
                return files;
            }
            let count = usize::try_from((*fonts).nfont).unwrap_or(0);
            for i in 0..count {
                let font = *(*fonts).fonts.add(i);
                if let Some(path) = string(font, fc::constants::FC_FILE, 0) {
                    let path = PathBuf::from(OsStr::from_bytes(&path));
                    if !files.contains(&path) {
                        files.push(path);
                    }
                }
            }
            fc::FcFontSetDestroy(fonts);
        }
        files.sort();
        files
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_no_font_covers_does_not_search_for_every_character() {
        let mut fonts = OnDemand::default();
        let mut collection = Collection::new(Default::default());
        let mut cache = SourceCache::default();
        let style = TextStyle::default();
        // Sixteen blocks of a private use plane, which no installed font has.
        let pasted: String = (0..4096)
            .filter_map(|i| char::from_u32(0x10_0000 + i))
            .collect();
        let mut prepare = |fonts: &mut OnDemand| {
            let before = fonts.searches;
            fonts.prepare(
                &mut collection,
                &mut cache,
                &style,
                std::iter::empty(),
                &pasted,
            );
            fonts.searches - before
        };
        let first = prepare(&mut fonts);
        assert!(first > 0 && first <= 256, "{first} searches in one layout");
        let mut total = first;
        for _ in 0..8 {
            total += prepare(&mut fonts);
        }
        assert!(total <= 16 * 16, "{total} searches for 16 blocks");
        assert_eq!(prepare(&mut fonts), 0, "and then it is settled");
    }
}
