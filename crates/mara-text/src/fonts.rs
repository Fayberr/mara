//! Font ids for scene glyph runs, and generic and fallback families without system fonts.

use mara_scene::FontId;
use parley::fontique::{Collection, FallbackKey, FamilyId, GenericFamily, Script, SourceCache};
use parley::{FontContext, FontData};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider, Tag};
use std::collections::HashMap;
#[cfg(feature = "pdf")]
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// Shared by all text systems: a renderer may serve several of them, so an id must not
/// name two faces, even after its text system is gone. Four billion faces do not happen.
static NEXT_ID: AtomicU32 = AtomicU32::new(0);

#[derive(Debug)]
pub(crate) struct Face {
    pub font: FontData,
    pub appearance: Option<(bool, Option<crate::FontPalette>)>,
}

/// Every face a layout has used. Ids stay valid for the life of the text system, because
/// renderers key their glyph caches on them.
#[derive(Debug, Default)]
pub(crate) struct FontRegistry {
    ids: HashMap<(u64, u32), FontId>,
    fonts: HashMap<FontId, Face>,
    variants: HashMap<FontId, Vec<FontId>>,
    #[cfg(feature = "pdf")]
    pub recording: Option<crate::recorded::Recording>,
}

impl FontRegistry {
    pub fn id(&mut self, font: &FontData) -> FontId {
        #[cfg(feature = "pdf")]
        if let Some(text) = self.recording.as_mut().and_then(|r| r.pending.take()) {
            let shared = self.id(font);
            return self.record(shared, Arc::new(text));
        }
        let key = (font.data.id(), font.index);
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        let id = FontId(NEXT_ID.fetch_add(1, Ordering::Relaxed));
        self.fonts.insert(
            id,
            Face {
                font: font.clone(),
                appearance: None,
            },
        );
        self.ids.insert(key, id);
        id
    }

    pub fn appearance(
        &mut self,
        font: FontId,
        text: bool,
        palette: Option<&crate::FontPalette>,
    ) -> FontId {
        #[cfg(feature = "pdf")]
        if let Some((shared, run)) = self.recording.as_ref().and_then(|r| r.get(font)).cloned() {
            let shared = self.appearance(shared, text, palette);
            return self.record(shared, run);
        }
        let variants = self.variants.entry(font).or_default();
        if let Some(&id) = variants.iter().find(|id| {
            self.fonts
                .get(id)
                .and_then(|face| face.appearance.as_ref())
                .is_some_and(|(mono, p)| *mono == text && p.as_ref() == palette)
        }) {
            return id;
        }
        let Some(face) = self.fonts.get(&font) else {
            return font;
        };
        let id = FontId(NEXT_ID.fetch_add(1, Ordering::Relaxed));
        self.fonts.insert(
            id,
            Face {
                font: face.font.clone(),
                appearance: Some((text, palette.cloned())),
            },
        );
        variants.push(id);
        id
    }

    /// A new id for one run in a font.
    #[cfg(feature = "pdf")]
    fn record(&mut self, shared: FontId, run: Arc<crate::recorded::RunText>) -> FontId {
        let id = FontId(NEXT_ID.fetch_add(1, Ordering::Relaxed));
        if let (Some(face), Some(recording)) = (self.fonts.get(&shared), &mut self.recording) {
            let face = Face {
                font: face.font.clone(),
                appearance: face.appearance.clone(),
            };
            self.fonts.insert(id, face);
            recording.insert(id, shared, run);
        }
        id
    }

    #[cfg(feature = "pdf")]
    pub fn forget_runs(&mut self) {
        if let Some(recording) = &mut self.recording {
            for id in std::mem::take(recording).ids() {
                self.fonts.remove(&id);
            }
        }
    }

    pub fn face(&self, id: FontId) -> Option<&Face> {
        self.fonts.get(&id)
    }

    pub fn get(&self, id: FontId) -> Option<&FontData> {
        Some(&self.face(id)?.font)
    }
}

/// One character per script that tells whether a font covers it.
const SCRIPTS: &[(&[u8; 4], char)] = &[
    (b"Zyyy", 'a'),
    (b"Latn", 'a'),
    (b"Grek", '\u{3B1}'),
    (b"Cyrl", '\u{430}'),
    (b"Armn", '\u{561}'),
    (b"Hebr", '\u{5D0}'),
    (b"Arab", '\u{627}'),
    (b"Deva", '\u{915}'),
    (b"Beng", '\u{985}'),
    (b"Taml", '\u{B85}'),
    (b"Thai", '\u{E01}'),
    (b"Geor", '\u{10D0}'),
    (b"Ethi", '\u{12A0}'),
    (b"Hira", '\u{3042}'),
    (b"Kana", '\u{30A2}'),
    (b"Hani", '\u{4E00}'),
    (b"Hang", '\u{D55C}'),
];

#[derive(Clone, Debug)]
struct Family {
    id: FamilyId,
    serif: bool,
    monospace: bool,
    color: bool,
    scripts: Vec<&'static [u8; 4]>,
}

/// What a collection without system fonts would otherwise not know: which family stands for
/// `sans-serif` and friends, and which one to try for a script the requested family lacks.
#[derive(Debug, Default)]
pub(crate) struct OwnFamilies {
    families: Vec<Family>,
}

impl OwnFamilies {
    pub fn add(&mut self, fcx: &mut FontContext, ids: &[FamilyId]) {
        for &id in ids {
            if self.families.iter().any(|f| f.id == id) {
                continue;
            }
            if let Some(family) = describe(&mut fcx.collection, &mut fcx.source_cache, id) {
                self.families.push(family);
            }
        }
        self.apply(&mut fcx.collection);
    }

    fn apply(&self, collection: &mut Collection) {
        let pick = |wanted: &dyn Fn(&Family) -> bool| -> Vec<FamilyId> {
            let matching: Vec<_> = self
                .families
                .iter()
                .filter(|f| wanted(f))
                .map(|f| f.id)
                .collect();
            if matching.is_empty() {
                self.families.iter().map(|f| f.id).collect()
            } else {
                matching
            }
        };
        let sans = pick(&|f| !f.serif && !f.monospace && !f.color);
        let serif = pick(&|f| f.serif && !f.color);
        let mono = pick(&|f| f.monospace && !f.color);
        let emoji: Vec<_> = self
            .families
            .iter()
            .filter(|f| f.color)
            .map(|f| f.id)
            .collect();
        for (generic, ids) in [
            (GenericFamily::SansSerif, &sans),
            (GenericFamily::SystemUi, &sans),
            (GenericFamily::UiSansSerif, &sans),
            (GenericFamily::UiRounded, &sans),
            (GenericFamily::Serif, &serif),
            (GenericFamily::UiSerif, &serif),
            (GenericFamily::Monospace, &mono),
            (GenericFamily::UiMonospace, &mono),
            (GenericFamily::Emoji, &emoji),
        ] {
            collection.set_generic_families(generic, ids.iter().copied());
        }
        for &(script, _) in SCRIPTS {
            let ids: Vec<_> = self
                .families
                .iter()
                .filter(|f| f.scripts.contains(&script))
                .map(|f| f.id)
                .collect();
            let key = FallbackKey::new(Script::from_bytes(*script), None);
            collection.set_fallbacks(key, ids.into_iter());
        }
    }
}

fn describe(collection: &mut Collection, cache: &mut SourceCache, id: FamilyId) -> Option<Family> {
    let name = collection.family_name(id)?.to_ascii_lowercase();
    let info = collection.family(id)?;
    let font = info.default_font()?;
    let blob = font.load(Some(cache))?;
    let face = FontRef::from_index(blob.as_ref(), font.index()).ok()?;
    let charmap = face.charmap();
    Some(Family {
        id,
        serif: name.contains("serif") && !name.contains("sans"),
        monospace: face.post().is_ok_and(|p| p.is_fixed_pitch() != 0),
        color: [b"COLR", b"CBDT", b"sbix"]
            .iter()
            .any(|tag| face.table_data(Tag::new(tag)).is_some()),
        scripts: SCRIPTS
            .iter()
            .filter(|(_, sample)| charmap.map(*sample).is_some())
            .map(|(script, _)| *script)
            .collect(),
    })
}
