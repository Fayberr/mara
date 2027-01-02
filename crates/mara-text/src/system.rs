//! Owns the fonts, scratch space, caches and rasterizer.

use crate::TextEnding;
use crate::boxes::LineBoxes;
use crate::cache::{Cache, Part, ShapedText};
use crate::ellipsis::{self, FIT_EPSILON, line_width};
use crate::families::Families;
use crate::fonts::{FontRegistry, OwnFamilies};
use crate::frame::{self, Frame};
use crate::layout::{LayoutData, Repr, TextLayout};
use crate::lines::{Extras, Hyphen, Placed, SOFT_HYPHEN, Side};
use crate::outline::{GlyphShape, OutlineCache};
use crate::paint::{Note, PaintList};
use crate::paragraphs::Documents;
use crate::raster::Rasterizer;
use crate::relayout::Paragraph;
use crate::shape::{Ink, ParleyLayout, Shaper};
use crate::source::{self, BoxMap, Cuts, Mark, Source};
use crate::types::{
    BoxAlign, Constraints, Direction, LineInfo, PlacedBox, RichText, SpanStyle, TextStyle,
    WrapStyle,
};
use mara_scene::{GlyphBitmap, GlyphKey, GlyphRun, GlyphSource};
use mara_types::{Point, Rect, SharedStr, Size};
use parley::fontique::{Blob, Collection, CollectionOptions, SourceCache};
use parley::{BaseDirection, FontContext, LayoutContext};
use std::fmt;
use std::sync::Arc;

/// Every store of finished layouts, so that they are all emptied together. Layouts hold font ids,
/// and a store left out would hand out ids that lead nowhere.
#[derive(Debug, Default)]
pub(crate) struct Layouts {
    pub cache: Cache,
    pub documents: Documents,
}

/// Fonts, layout and glyph rasterization. Create one per UI thread and keep it.
///
/// ```
/// use mara_text::{Constraints, TextStyle, TextSystem};
/// let mut system = TextSystem::new();
/// let layout = system.layout(&"Hello".into(), &TextStyle::default(), Constraints::default());
/// assert!(!layout.is_truncated());
/// ```
pub struct TextSystem {
    fcx: FontContext,
    lcx: LayoutContext<Ink>,
    pub(crate) registry: FontRegistry,
    families: Families,
    /// Set when system fonts are off and generic families have to be assigned by hand.
    own: Option<OwnFamilies>,
    /// System fonts looked up as layouts ask for them.
    #[cfg(target_os = "linux")]
    pub(crate) on_demand: Option<crate::fontconfig::OnDemand>,
    pub(crate) layouts: Layouts,
    /// Counts changes to the set of fonts, which make shaped text stale.
    pub(crate) fonts: u32,
    /// Texts shaped so far, to tell a cache hit from work done again.
    pub(crate) shaped_count: usize,
    /// Line metrics of the styles that inline boxes stand in.
    lines: LineBoxes,
    raster: Rasterizer,
    /// Only for text that is drawn with an outline.
    outlines: Option<Box<OutlineCache>>,
}

impl fmt::Debug for TextSystem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextSystem")
            .field("system_fonts", &self.own.is_none())
            .finish_non_exhaustive()
    }
}

impl Default for TextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl TextSystem {
    /// Uses the fonts installed on the system.
    pub fn new() -> TextSystem {
        #[cfg(target_os = "linux")]
        {
            let mut system = Self::with_context(empty_context(), None);
            system.on_demand = Some(Default::default());
            system
        }
        #[cfg(not(target_os = "linux"))]
        Self::with_context(FontContext::new(), None)
    }

    /// Uses only the given fonts, so results do not depend on the machine. The first sans serif
    /// one becomes `sans-serif`, and all of them serve as fallbacks for the scripts they cover.
    pub fn with_fonts_only(fonts: Vec<Vec<u8>>) -> TextSystem {
        let mut system = Self::with_context(empty_context(), Some(OwnFamilies::default()));
        for data in fonts {
            system.register_font(data);
        }
        system
    }

    fn with_context(fcx: FontContext, own: Option<OwnFamilies>) -> Self {
        Self {
            fcx,
            lcx: LayoutContext::new(),
            registry: FontRegistry::default(),
            families: Families::default(),
            own,
            #[cfg(target_os = "linux")]
            on_demand: None,
            layouts: Layouts::default(),
            fonts: 0,
            shaped_count: 0,
            lines: LineBoxes::default(),
            raster: Rasterizer::default(),
            outlines: None,
        }
    }

    /// Adds a TTF, OTF or collection file and returns the family names found in it. Data that is
    /// not a font yields no names.
    pub fn register_font(&mut self, data: Vec<u8>) -> Vec<SharedStr> {
        let blob = Blob::new(Arc::new(data));
        let added = self.fcx.collection.register_fonts(blob, None);
        let ids: Vec<_> = added.iter().map(|(id, _)| *id).collect();
        let mut names: Vec<SharedStr> = Vec::with_capacity(ids.len());
        for &id in &ids {
            if let Some(name) = self.fcx.collection.family_name(id) {
                names.push(SharedStr::from(name.to_owned()));
            }
        }
        names.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        if let Some(own) = &mut self.own {
            own.add(&mut self.fcx, &ids);
        }
        #[cfg(target_os = "linux")]
        if let Some(on_demand) = &mut self.on_demand {
            on_demand.fonts_changed();
        }
        // Earlier layouts may have used a fallback that the new font replaces.
        self.forget_layouts();
        self.lines.clear();
        self.fonts = self.fonts.wrapping_add(1);
        self.families.register(&names);
        names
    }

    /// Empties every store of layouts, for when the font ids in them stop being right.
    pub(crate) fn forget_layouts(&mut self) {
        self.layouts = Layouts::default();
    }

    /// Counts up whenever fonts are added, after which text may have to be laid out again.
    pub fn font_revision(&self) -> u32 {
        self.fonts
    }

    /// The family names of every font given to [`register_font`](Self::register_font) or
    /// [`with_fonts_only`](Self::with_fonts_only), sorted.
    ///
    /// ```
    /// use mara_text::TextSystem;
    /// assert!(TextSystem::new().registered_families().is_empty());
    /// ```
    pub fn registered_families(&self) -> &[SharedStr] {
        &self.families.registered
    }

    /// The family names that layouts asked for since the last call and that no font has, each
    /// only once. Names in a list with a generic family such as `sans-serif` are not counted:
    /// such a list is meant to fall back.
    ///
    /// ```
    /// use mara_text::{Constraints, TextStyle, TextSystem};
    /// let mut system = TextSystem::with_fonts_only(Vec::new());
    /// let style = TextStyle {
    ///     family: "No Such Font".into(),
    ///     ..TextStyle::default()
    /// };
    /// system.layout(&"a".into(), &style, Constraints::default());
    /// assert_eq!(system.take_unknown_families()[0].as_str(), "No Such Font");
    /// ```
    pub fn take_unknown_families(&mut self) -> Vec<SharedStr> {
        self.families.take_unknown()
    }

    /// Frees the system font database until a later layout needs a font it has not resolved yet.
    ///
    /// Call it once a frame is on screen. It does nothing on systems without fontconfig.
    ///
    /// ```
    /// use mara_text::TextSystem;
    /// let mut system = TextSystem::new();
    /// system.release_font_database();
    /// ```
    pub fn release_font_database(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(on_demand) = &mut self.on_demand {
            on_demand.release();
        }
    }

    /// Paragraphs shaped since the system was made, so that tests of a caller can tell that
    /// work was reused.
    #[doc(hidden)]
    pub fn shaped_count(&self) -> usize {
        self.shaped_count
    }

    /// Lays out a paragraph. Repeating a call is served from a cache.
    pub fn layout(&mut self, text: &RichText, style: &TextStyle, c: Constraints) -> TextLayout {
        self.layout_part(text, style, c, Part::default())
    }

    pub(crate) fn layout_part(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        c: Constraints,
        part: Part,
    ) -> TextLayout {
        let (max_width, scale) = usable(c);
        if let Some(layout) = self
            .layouts
            .cache
            .layout(text, style, max_width, scale, part)
        {
            return layout;
        }
        if let Some(fit) = style.options.as_ref().and_then(|options| options.fit) {
            let constraints = Constraints { max_width, scale };
            let layout = self.fit_text(text, style, constraints, part, fit);
            self.layouts
                .cache
                .insert_layout(text, style, max_width, scale, part, layout.clone());
            return layout;
        }
        if style.ellipsis
            && decorated(text, style)
            && let Some(TextLayout(Repr::One(old))) = self
                .layouts
                .cache
                .layout_for_repaint(text, style, max_width, scale, part)
        {
            let layout = self.assemble(Assembly {
                layout: old.layout.clone(),
                input: text,
                style,
                boxes: old.boxes_map.clone(),
                cuts: old.cuts.clone(),
                visible: old.visible,
                truncated: old.truncated,
                hidden: old.hidden,
                empty: old.empty,
                min_content: old.min_content,
                cut: old.cut,
                scale,
                limit: max_width.map(|w| w * scale + FIT_EPSILON),
                outer: max_width.map(|w| w * scale),
                placed: old
                    .frame
                    .as_ref()
                    .map_or_else(Placed::default, |f| f.placed.clone()),
            });
            self.layouts
                .cache
                .insert_layout(text, style, max_width, scale, part, layout.clone());
            return layout;
        }
        let shaped = match self.layouts.cache.shaped(text, style, scale, part) {
            Some(shaped) => shaped,
            None => {
                let shaped = self.shape(text, style, scale, part);
                self.layouts
                    .cache
                    .insert_shaped(text, style, scale, part, shaped)
            }
        };
        let paragraph = Paragraph {
            boxes: shaped.boxes.clone(),
            min_content: shaped.min_content,
            empty: shaped.empty,
            source: Some(&shaped.source),
        };
        let unbroken = shaped.layout.clone();
        let layout = self.finish(unbroken, paragraph, text, style, max_width, scale, part);
        self.layouts
            .cache
            .insert_layout(text, style, max_width, scale, part, layout.clone());
        layout
    }

    /// A paragraph of a document. The document keeps it, so only the finished layout goes into
    /// the cache, for another paragraph with the same text.
    pub(crate) fn layout_apart(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        c: Constraints,
        part: Part,
    ) -> TextLayout {
        if style.options.as_ref().is_some_and(|o| o.fit.is_some()) {
            return self.layout_part(text, style, c, part);
        }
        let (max_width, scale) = usable(c);
        if let Some(layout) = self
            .layouts
            .cache
            .layout(text, style, max_width, scale, part)
        {
            return layout;
        }
        let shaped = self.shape(text, style, scale, part);
        let paragraph = Paragraph {
            boxes: shaped.boxes,
            min_content: shaped.min_content,
            empty: shaped.empty,
            source: Some(&shaped.source),
        };
        // A copy is as large as the text needs, the original has room to grow.
        let unbroken = shaped.layout.clone();
        drop(shaped.layout);
        let layout = self.finish(unbroken, paragraph, text, style, max_width, scale, part);
        self.layouts
            .cache
            .insert_layout(text, style, max_width, scale, part, layout.clone());
        layout
    }

    /// The shape of one glyph of `run`, for outlining it: its path with the origin on the
    /// baseline where the glyph starts, in the run's physical pixels, honoring size, variable
    /// axes, slant and made up boldness. The font is one that a layout of this system used.
    /// Paths are kept up to a fixed number of bytes.
    ///
    /// ```
    /// use mara_scene::{Op, Scene};
    /// use mara_text::{GlyphShape, TextStyle, TextSystem};
    /// use mara_types::{Color, Point};
    /// let mut system = TextSystem::new();
    /// let layout = system.layout(&"o".into(), &TextStyle::default(), Default::default());
    /// let mut scene = Scene::new((40, 40), Color::WHITE);
    /// layout.paint(Point::ZERO, &mut scene);
    /// let Some(Op::Glyphs(run)) = scene.ops().first() else { return };
    /// assert!(matches!(system.glyph_shape(run, run.glyphs[0].id), GlyphShape::Path(_)));
    /// ```
    pub fn glyph_shape(&mut self, run: &GlyphRun, glyph: u32) -> GlyphShape {
        let Some(font) = self.registry.get(run.font) else {
            return GlyphShape::Empty;
        };
        self.outlines
            .get_or_insert_default()
            .shape(font, run, glyph)
    }

    fn shape(&mut self, text: &RichText, style: &TextStyle, scale: f32, part: Part) -> ShapedText {
        self.shaped_count += 1;
        let extended = style.options.is_some() || !text.spans.is_empty();
        let (mut source, mut boxes) = if !extended && text.boxes.is_empty() {
            (
                Source {
                    text: text.text.as_str().to_owned(),
                    ..Source::default()
                },
                Default::default(),
            )
        } else {
            source::prepare(text)
        };
        if extended {
            crate::casing::apply(&mut source, &mut boxes, style);
        }
        #[cfg(target_os = "linux")]
        if let Some(on_demand) = &mut self.on_demand {
            let spans = source
                .segments
                .iter()
                .filter_map(|s| s.style.family.as_deref());
            on_demand.prepare(
                &mut self.fcx.collection,
                &mut self.fcx.source_cache,
                style,
                spans,
                &source.text,
            );
            if extended {
                Self::prepare_annotation_fonts(on_demand, &mut self.fcx, text, style);
            }
            if let Some(TextEnding::Text(text, over)) = ending(style) {
                on_demand.prepare(
                    &mut self.fcx.collection,
                    &mut self.fcx.source_cache,
                    style,
                    over.family.as_deref().into_iter(),
                    text,
                );
            }
        }
        // After the lookup above, so that installed fonts are known.
        let spans = source
            .segments
            .iter()
            .filter_map(|s| s.style.family.as_ref());
        let last = match ending(style) {
            Some(TextEnding::Text(_, over)) => over.family.as_ref(),
            _ => None,
        };
        for family in std::iter::once(&style.family).chain(spans).chain(last) {
            self.families.check(&mut self.fcx.collection, family);
        }
        let empty = source.text.is_empty();
        if empty {
            source.text.push(' ');
        }
        let mut shaper = Shaper {
            fcx: &mut self.fcx,
            lcx: &mut self.lcx,
            style,
            scale,
            lines: &mut self.lines,
            extras: None,
            placed: Placed::default(),
        };
        let direction = match style.direction {
            Direction::RightToLeft => BaseDirection::Rtl,
            Direction::LeftToRight => BaseDirection::Ltr,
            Direction::ByText if part.rtl => BaseDirection::Rtl,
            Direction::ByText => BaseDirection::Auto,
        };
        let (layout, ruby, hang) = if extended {
            shaper.shape_styled(text, &mut source, &mut boxes, direction, empty)
        } else {
            (
                shaper.shape(&source, direction),
                Vec::new(),
                Default::default(),
            )
        };
        let min_content = if empty {
            0.0
        } else {
            layout.calculate_content_widths().min
        };
        let min_content = if !source.boxes.is_empty()
            || !ruby.is_empty()
            || hang.active()
            || source.text.contains(SOFT_HYPHEN)
        {
            self.add_extras(&source, &mut boxes, style, scale, min_content, ruby, hang)
        } else {
            min_content
        };
        ShapedText {
            source,
            boxes,
            layout,
            min_content,
            empty,
        }
    }

    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn add_extras(
        &mut self,
        source: &Source,
        boxes: &mut BoxMap,
        style: &TextStyle,
        scale: f32,
        min_content: f32,
        ruby: Vec<crate::ruby::Slot>,
        hang: crate::spacing::Hang,
    ) -> f32 {
        let (soft, hyphens) = self.soft_hyphens(source, style, scale);
        // Any part of a word may end with one.
        let widest = hyphens
            .iter()
            .fold(0.0_f32, |w, h: &Hyphen| w.max(h.advance));
        let sides = source.boxes.iter().filter(|b| b.align.is_side());
        let min_content = sides.fold(min_content + widest, |w, b| w.max(b.width * scale));
        let extras = Extras {
            ruby,
            hang,
            tabs: source.tab_stops(),
            soft,
            hyphens,
            sides: source
                .boxes
                .iter()
                .filter(|b| b.align.is_side())
                .map(|b| Side {
                    id: b.id,
                    width: b.width * scale,
                    height: b.height * scale,
                    end: b.align == BoxAlign::EndSide,
                })
                .collect(),
        };
        if !extras.is_empty() {
            boxes.extras = Some(Arc::new(extras));
        }
        min_content
    }

    #[cfg(target_os = "linux")]
    #[cold]
    fn prepare_annotation_fonts(
        on_demand: &mut crate::fontconfig::OnDemand,
        fcx: &mut FontContext,
        text: &RichText,
        style: &TextStyle,
    ) {
        if let Some(sign) =
            crate::emphasis::get(None, style.options.as_deref()).and_then(|e| e.mark.text())
        {
            on_demand.prepare(
                &mut fcx.collection,
                &mut fcx.source_cache,
                style,
                std::iter::empty(),
                sign,
            );
        }
        for span in &text.spans {
            if let Some(sign) = crate::emphasis::get(span.style.options.as_deref(), None)
                .and_then(|e| e.mark.text())
            {
                on_demand.prepare(
                    &mut fcx.collection,
                    &mut fcx.source_cache,
                    style,
                    span.style.family.as_deref().into_iter(),
                    sign,
                );
            }
            if let Some(ruby) = span.style.options.as_ref().and_then(|o| o.ruby.as_ref()) {
                on_demand.prepare(
                    &mut fcx.collection,
                    &mut fcx.source_cache,
                    style,
                    span.style.family.as_deref().into_iter(),
                    &ruby.text,
                );
            }
        }
    }

    /// Where the soft hyphens of the text end, and what each one shows when a line ends there.
    #[allow(clippy::type_complexity)]
    fn soft_hyphens(
        &mut self,
        source: &Source,
        style: &TextStyle,
        scale: f32,
    ) -> (Vec<(usize, usize)>, Vec<Hyphen>) {
        let (mut soft, mut hyphens) = (Vec::new(), Vec::new());
        if !source.text.contains(SOFT_HYPHEN) {
            return (soft, hyphens);
        }
        let mut segment = usize::MAX;
        for (at, _) in source.text.match_indices(SOFT_HYPHEN) {
            let n = source.segments.partition_point(|s| s.range.end <= at);
            if hyphens.is_empty() || segment != n {
                segment = n;
                let around = source.style_at(at);
                hyphens.push(self.hyphen(&around, style, scale));
            }
            soft.push((at + SOFT_HYPHEN.len_utf8(), hyphens.len() - 1));
        }
        (soft, hyphens)
    }

    /// The hyphen in one style. A font without the real one shows a minus sign.
    fn hyphen(&mut self, around: &SpanStyle, style: &TextStyle, scale: f32) -> Hyphen {
        let mut made = None;
        for sign in ["\u{2010}", "-"] {
            let mut shaper = Shaper {
                fcx: &mut self.fcx,
                lcx: &mut self.lcx,
                style,
                scale,
                lines: &mut self.lines,
                extras: None,
                placed: Placed::default(),
            };
            let layout = shaper.probe(sign, around);
            let advance = line_width(&layout, 0);
            let list = PaintList::collect::<false>(
                &layout,
                1,
                sign,
                &mut self.registry,
                None,
                &mut self.outlines,
                Note::default(),
            );
            let drawn = list.missing.is_empty();
            made = Some(Hyphen {
                advance,
                runs: list.runs,
            });
            if drawn {
                break;
            }
        }
        made.unwrap_or(Hyphen {
            advance: 0.0,
            runs: Vec::new(),
        })
    }

    /// Breaks `layout`, the whole shaped paragraph, into the lines of `max_width`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finish(
        &mut self,
        mut layout: ParleyLayout,
        paragraph: Paragraph<'_>,
        text: &RichText,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
        part: Part,
    ) -> TextLayout {
        let max_px = max_width.map(|w| w * scale + FIT_EPSILON);
        let max_lines = style
            .max_lines
            .map(|n| usize::try_from(n.max(1)).unwrap_or(1));
        let extras = paragraph.boxes.extras.clone();
        let mut shaper = Shaper {
            fcx: &mut self.fcx,
            lcx: &mut self.lcx,
            style,
            scale,
            lines: &mut self.lines,
            extras: extras.as_deref(),
            placed: Placed::default(),
        };
        let options = style.options.as_deref();
        let max_px = match options.and_then(|o| o.columns.as_ref()) {
            Some(columns) => {
                let outer = max_width.map(|w| w * scale);
                let (_, width) = frame::columns(columns, outer, scale, || {
                    layout.break_all_lines(None);
                    layout.width().ceil()
                });
                max_width.map(|_| width + FIT_EPSILON)
            }
            None => max_px,
        };
        shaper.break_lines(&mut layout, max_px);

        let Paragraph {
            boxes,
            min_content,
            empty,
            source,
        } = paragraph;
        shaper.adjust_tabs(&mut layout, max_px, boxes.tabs());
        // Cutting and pretty wrapping read the text as it was shaped. Breaking lines again
        // does not have it, and preparing it shapes nothing.
        let reads_text = !empty && (style.ellipsis || style.wrap_style == WrapStyle::Pretty);
        let prepared = (source.is_none() && reads_text).then(|| source::prepare(text).0);
        let source = source.or(prepared.as_ref());

        let cut = source
            .filter(|_| style.ellipsis && !empty)
            .and_then(|s| ellipsis::truncate(&mut shaper, s, &layout, max_px, max_lines));
        let was_cut = cut.is_some();
        let (layout, cuts, hidden, truncated) = match cut {
            Some(mut t) => {
                if extras.as_ref().is_some_and(|e| !e.sides.is_empty()) {
                    // The last lines tried need not be the ones kept.
                    shaper.break_lines(&mut t.layout, max_px);
                }
                (t.layout, t.cuts, t.hidden, true)
            }
            None => {
                let truncated = max_lines.is_some_and(|n| layout.len() > n);
                if !truncated
                    && !empty
                    && let Some(max) = max_px
                {
                    let shown = source.map_or("", |s| s.text.as_str());
                    shaper.apply_wrap_style(&mut layout, shown, max, min_content);
                }
                (layout, Cuts::default(), false, truncated)
            }
        };
        let placed = std::mem::take(&mut shaper.placed);
        let shown = layout.len() - usize::from(part.hard_end && layout.len() > 1);
        let visible = max_lines.map_or(shown, |n| n.min(shown));
        self.assemble(Assembly {
            layout,
            input: text,
            style,
            boxes,
            cuts,
            visible,
            truncated,
            hidden,
            empty,
            min_content,
            cut: was_cut,
            scale,
            limit: max_px,
            outer: max_width.map(|w| w * scale),
            placed,
        })
    }

    fn assemble(&mut self, a: Assembly<'_>) -> TextLayout {
        let scale = a.scale;
        let styled = a.style.options.is_some() || !a.input.spans.is_empty();
        let ExtendedPaint {
            mut paint,
            frame,
            hyphens,
        } = if styled || a.boxes.extras.is_some() || !a.placed.sides.is_empty() {
            self.paint_extended(&a, styled)
        } else {
            ExtendedPaint {
                paint: self.paint_plain(&a),
                frame: None,
                hyphens: Vec::new(),
            }
        };
        let ruby = a.boxes.extras.as_ref().map_or(&[][..], |e| &e.ruby);
        let rtl = a.layout.is_rtl();
        let mut hyphens = hyphens.into_iter().peekable();
        let to_logical =
            |r: Rect| Rect::new(r.x / scale, r.y / scale, r.width / scale, r.height / scale);
        let boxes = paint
            .boxes
            .iter()
            .filter(|(id, _)| a.boxes.tabs().binary_search_by_key(id, |t| t.0).is_err())
            .filter(|(id, _)| {
                !a.boxes.is_side(*id)
                    && !ruby
                        .iter()
                        .any(|slot| slot.boxes.iter().any(|edge| edge.id == *id))
            })
            .copied()
            .chain(frame.iter().filter(|_| !a.hidden).flat_map(|f| f.sides()))
            .map(|(id, rect)| PlacedBox {
                id,
                rect: to_logical(rect),
            })
            .collect();

        let hang = a
            .boxes
            .extras
            .as_deref()
            .map(|e| e.hang)
            .filter(|h| h.active());
        let mut width: f32 = 0.0;
        let mut height: f32 = 0.0;
        let mut lines = Vec::with_capacity(a.visible);
        for (index, line) in a.layout.lines().take(a.visible).enumerate() {
            let m = line.metrics();
            let content = if a.empty || a.hidden {
                0.0
            } else {
                line_width(&a.layout, index)
            };
            let hyphen = hyphens.next_if(|h| h.0 == index).map_or(0.0, |h| h.1);
            let mut content = content + hyphen;
            if let Some(hang) = hang {
                let (left, right) = hang.sides(
                    index == 0,
                    !a.cut && line.text_range().contains(&hang.last_byte),
                    rtl,
                );
                content = (content - left - right).max(0.0);
                if left > 0.0 || right > 0.0 {
                    let by = frame.as_ref().map_or(Point::ZERO, |f| f.shift(index));
                    let x = m.offset + m.inline_min_coord + by.x;
                    let ink = Rect::new(x, m.block_min_coord + by.y, m.advance, m.line_height)
                        .outset(2.0);
                    paint.shifted_bounds = paint.shifted_bounds.union(ink);
                }
            }
            width = width.max(content);
            height = height.max(m.block_max_coord);
            let hanging = if rtl { m.hanging_advance } else { 0.0 };
            let shown = line.text_range();
            let user = |i: usize, affinity| {
                let full = a.cuts.to_full(crate::TextPosition::new(i, affinity));
                a.boxes.to_user(full.index).min(a.input.text.len())
            };
            let range = if a.empty {
                0..0
            } else {
                user(shown.start, crate::Affinity::Downstream)
                    ..user(shown.end, crate::Affinity::Upstream)
            };
            let x = m.offset + m.inline_min_coord + hanging;
            // An empty line has no content to align, the space standing in for it does.
            let x = if a.empty && rtl {
                x + m.advance - m.hanging_advance
            } else if rtl {
                x - hyphen
            } else {
                x
            };
            let by = frame.as_ref().map_or(Point::ZERO, |f| f.shift(index));
            lines.push(LineInfo {
                range,
                top: (m.block_min_coord + by.y) / scale,
                height: (m.block_max_coord - m.block_min_coord) / scale,
                baseline: (m.baseline + by.y) / scale,
                x: (x + by.x) / scale,
                width: (content - m.indent.max(0.0)).max(0.0) / scale,
            });
        }
        // Rounded up to a whole physical pixel so that it survives the trip back as a limit,
        // but never past the limit the content was made to fit.
        let mut rounded = (width - FIT_EPSILON).max(0.0).ceil();
        if let Some(limit) = a.limit
            && width <= limit
        {
            rounded = rounded.min(limit);
        }
        let mut min_content = a.min_content;
        if let Some(frame) = &frame {
            rounded = frame.width.unwrap_or(rounded);
            height = frame.height;
            let columns = a.style.options.as_ref().and_then(|o| o.columns);
            if let Some(count) = columns
                .filter(|c| c.least_width() <= 0.0)
                .and_then(|c| c.most)
            {
                let gaps = f32::from(count.max(1) - 1) * columns.map_or(0.0, |c| c.gap_px());
                min_content = min_content * f32::from(count.max(1)) + gaps * scale;
            }
        }
        let size = Size::new(rounded / scale, height / scale);
        let min_content_width = (min_content - FIT_EPSILON).max(0.0).ceil() / scale;
        TextLayout(Repr::One(Arc::new(LayoutData {
            layout: a.layout,
            text: a.input.text.clone(),
            input: (!a.input.spans.is_empty() || !a.input.boxes.is_empty())
                .then(|| Box::new(a.input.clone())),
            style: a.style.clone(),
            boxes_map: a.boxes,
            cuts: a.cuts,
            visible: a.visible,
            size,
            min_content_width,
            truncated: a.truncated,
            hidden: a.hidden,
            empty: a.empty,
            scale,
            paint,
            boxes,
            lines,
            min_content: a.min_content,
            cut: a.cut,
            fonts: self.fonts,
            frame,
        })))
    }

    fn paint_plain(&mut self, a: &Assembly<'_>) -> PaintList {
        if a.hidden || a.empty {
            PaintList::default()
        } else {
            PaintList::collect::<false>(
                &a.layout,
                a.visible,
                &a.input.text,
                &mut self.registry,
                None,
                &mut self.outlines,
                Note {
                    #[cfg(feature = "pdf")]
                    words: Some(crate::recorded::Words {
                        boxes: &a.boxes,
                        cuts: &a.cuts,
                    }),
                    ..Note::default()
                },
            )
        }
    }

    #[cold]
    fn paint_extended(&mut self, a: &Assembly<'_>, styled: bool) -> ExtendedPaint {
        let base = a.style.options.as_deref();
        let ruby = a.boxes.extras.as_ref().map_or(&[][..], |e| &e.ruby);
        let StyledPaint {
            mut paint,
            frame,
            added,
            marks,
        } = if styled && !a.hidden && !a.empty {
            self.collect_styled(a, ruby)
        } else {
            let frame = if base.is_some() || !a.placed.sides.is_empty() {
                self.frame(a, Vec::new())
            } else {
                None
            };
            StyledPaint {
                paint: self.paint_plain(a),
                frame,
                added: None,
                marks: None,
            }
        };
        let rtl = a.layout.is_rtl();
        let mut hyphens = Vec::new();
        let mut hyphen_runs = Vec::new();
        if let Some(extras) = a.boxes.extras.as_deref().filter(|e| !e.soft.is_empty()) {
            for (index, line) in a.layout.lines().take(a.visible).enumerate() {
                let m = line.metrics();
                let Some(hyphen) = extras
                    .hyphen_after(&line.text_range(), line.break_reason())
                    .filter(|_| !a.hidden)
                else {
                    continue;
                };
                // Where the letters end, with the gaps of a justified line, which its advance lacks.
                let ends = line.items().filter_map(|item| match item {
                    parley::PositionedLayoutItem::GlyphRun(run) => {
                        Some((run.offset(), run.offset() + run.advance()))
                    }
                    _ => None,
                });
                let left = m.offset + m.inline_min_coord;
                let edge = if rtl {
                    ends.map(|e| e.0).reduce(f32::min).unwrap_or(left)
                } else {
                    ends.map(|e| e.1)
                        .reduce(f32::max)
                        .unwrap_or(left + m.advance)
                };
                let x = if rtl { edge - hyphen.advance } else { edge };
                let by = frame.as_ref().map_or(Point::ZERO, |f| f.shift(index));
                let sign = hyphen.at(x + by.x, m.baseline + by.y);
                hyphen_runs.extend(sign);
                let on_line = m.block_min_coord..m.block_max_coord;
                for d in &mut paint.decorations {
                    if d.is_on(&on_line) {
                        d.cover(edge, hyphen.advance, rtl);
                    }
                }
                hyphens.push((index, hyphen.advance));
            }
        }
        if let (Some(frame), Some(added)) = (&frame, &added) {
            paint.reframe(frame, added);
        }
        paint.runs.append(&mut hyphen_runs);
        if let Some(marks) = marks {
            marks.paint(a.scale, frame.as_deref(), &mut paint);
        }
        if !ruby.is_empty() && !a.hidden {
            crate::ruby::paint(
                ruby,
                &a.layout,
                a.visible,
                frame.as_deref(),
                &mut self.registry,
                &mut paint,
            );
        }
        let palette = base.and_then(|o| o.font_palette.as_ref());
        let monochrome =
            base.and_then(|o| o.emoji_presentation) == Some(crate::EmojiPresentation::Text);
        if monochrome || palette.is_some() {
            for run in &mut paint.runs {
                run.font = self.registry.appearance(run.font, monochrome, palette);
            }
        }
        ExtendedPaint {
            paint,
            frame,
            hyphens,
        }
    }

    #[cold]
    fn collect_styled(&mut self, a: &Assembly<'_>, ruby: &[crate::ruby::Slot]) -> StyledPaint {
        let scale = a.scale;
        let base = a.style.options.as_deref();
        let emphasized = crate::emphasis::get(None, base).is_some()
            || a.input
                .spans
                .iter()
                .any(|s| crate::emphasis::get(s.style.options.as_deref(), None).is_some());
        let decorated = decorated(a.input, a.style);
        let source = (decorated || emphasized).then(|| {
            if ruby.is_empty() {
                source::prepare(a.input).0
            } else {
                let mut augmented = a.input.clone();
                augmented
                    .boxes
                    .extend(ruby.iter().flat_map(|slot| slot.boxes));
                source::prepare(&augmented).0
            }
        });
        let mut annotations = if ruby.is_empty() && !emphasized {
            Vec::new()
        } else {
            crate::ruby::extents(ruby, &a.layout, a.visible)
        };
        let marks = source.as_ref().filter(|_| emphasized).map(|source| {
            crate::emphasis::place(
                crate::emphasis::Placement {
                    layout: &a.layout,
                    source,
                    map: &a.boxes,
                    cuts: &a.cuts,
                    visible: a.visible,
                },
                &mut Shaper {
                    fcx: &mut self.fcx,
                    lcx: &mut self.lcx,
                    style: a.style,
                    scale,
                    lines: &mut self.lines,
                    extras: None,
                    placed: Placed::default(),
                },
                &mut self.registry,
                &mut annotations,
            )
        });
        let frame = if base.is_none() && a.placed.sides.is_empty() && annotations.is_empty() {
            None
        } else {
            self.frame(a, crate::annotation::shifts(&a.layout, &annotations))
        };
        // How much each line added, for moving it to where it shows.
        let mut added = frame.is_some().then(Vec::new);
        let decoration = source.as_ref().filter(|_| decorated).map(|source| {
            crate::decoration::DecorationSource {
                source,
                base,
                cuts: &a.cuts,
                mark: Mark::of(base),
                map: &a.boxes,
                scale,
                size: a.style.size * scale,
                ascent: a.layout.root_span_metrics().map_or(0.0, |m| m.ascent),
            }
        });
        let raised = base.is_some_and(|o| o.baseline.is_some())
            || a.input.spans.iter().any(|s| {
                s.style
                    .options
                    .as_ref()
                    .is_some_and(|o| o.baseline.is_some())
            });
        let paint = PaintList::collect::<true>(
            &a.layout,
            a.visible,
            &a.input.text,
            &mut self.registry,
            decoration,
            &mut self.outlines,
            Note {
                raised,
                added: added.as_mut(),
                #[cfg(feature = "pdf")]
                words: Some(crate::recorded::Words {
                    boxes: &a.boxes,
                    cuts: &a.cuts,
                }),
            },
        );
        StyledPaint {
            paint,
            frame,
            added,
            marks,
        }
    }

    fn frame(
        &mut self,
        a: &Assembly<'_>,
        annotations: Vec<crate::annotation::Shift>,
    ) -> Option<Box<Frame>> {
        let sides = !a.placed.sides.is_empty();
        let options = a.style.options.as_deref();
        if !sides && annotations.is_empty() && !options.is_some_and(|o| o.frames()) {
            return None;
        }
        let mut shaper = Shaper {
            fcx: &mut self.fcx,
            lcx: &mut self.lcx,
            style: a.style,
            scale: a.scale,
            lines: &mut self.lines,
            extras: None,
            placed: Placed::default(),
        };
        let capitals = shaper.line_box(&SpanStyle::default()).cap_height;
        let none = crate::TextOptions::default();
        let wanted = frame::Wanted {
            options: options.unwrap_or(&none),
            scale: a.scale,
            outer: a.outer,
            capitals,
            visible: a.visible,
            placed: a.placed.clone(),
            annotations,
        };
        Frame::new(&a.layout, wanted)
    }
}

/// A font context that knows no system fonts.
fn empty_context() -> FontContext {
    FontContext {
        collection: Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        }),
        source_cache: SourceCache::default(),
    }
}

fn ending(style: &TextStyle) -> Option<&TextEnding> {
    style.options.as_ref()?.ending.as_ref()
}

/// Whether any part of the text asks for a line or turns one off.
fn decorated(text: &RichText, style: &TextStyle) -> bool {
    let set = |options: Option<&crate::TextOptions>| {
        options.is_some_and(|o| o.decorations().into_iter().any(|d| d.is_some()))
    };
    let span = |s: &SpanStyle| {
        s.underline.is_some() || s.strikethrough.is_some() || set(s.options.as_deref())
    };
    set(style.options.as_deref())
        || text.spans.iter().any(|s| span(&s.style))
        || matches!(ending(style), Some(TextEnding::Text(_, over)) if span(over))
}

struct ExtendedPaint {
    paint: PaintList,
    frame: Option<Box<Frame>>,
    hyphens: Vec<(usize, f32)>,
}

struct StyledPaint {
    paint: PaintList,
    frame: Option<Box<Frame>>,
    added: Option<Vec<crate::paint::Added>>,
    marks: Option<crate::emphasis::Marks>,
}

struct Assembly<'a> {
    layout: ParleyLayout,
    input: &'a RichText,
    style: &'a TextStyle,
    boxes: BoxMap,
    cuts: Cuts,
    visible: usize,
    truncated: bool,
    hidden: bool,
    empty: bool,
    min_content: f32,
    cut: bool,
    scale: f32,
    /// The wrapping width in physical pixels.
    limit: Option<f32>,
    /// The width of the whole box, which columns share.
    outer: Option<f32>,
    placed: Placed,
}

impl Shaper<'_> {
    #[cold]
    fn shape_styled(
        &mut self,
        text: &RichText,
        source: &mut Source,
        boxes: &mut BoxMap,
        direction: BaseDirection,
        empty: bool,
    ) -> (ParleyLayout, Vec<crate::ruby::Slot>, crate::spacing::Hang) {
        let style = self.style;
        let ruby = if text.spans.is_empty() {
            Vec::new()
        } else {
            crate::ruby::prepare_slots(self, text, source, boxes, direction)
        };
        if (style
            .options
            .as_ref()
            .is_some_and(|o| o.tab_width.is_some())
            || source.segments.iter().any(|s| {
                s.style
                    .options
                    .as_ref()
                    .is_some_and(|o| o.tab_width.is_some())
            }))
            && source.text.contains('\t')
        {
            source.prepare_tabs(style, boxes);
        }
        let options = style.options.as_deref();
        if let Some(presentation) = options.and_then(|o| o.emoji_presentation) {
            crate::font_style::emoji(source, boxes, presentation);
        }
        if let Some(hyphenator) = options.and_then(|o| o.hyphenator.as_ref()) {
            hyphenator.apply(source, boxes);
        }
        if options.is_some_and(|o| o.autospace == Some(true)) {
            crate::spacing::autospace(source, style);
        }
        let mut layout = self.shape(source, direction);
        if !empty {
            boxes.push_display(self.small_caps(source, direction, &mut layout));
        }
        if let Some(adjust) = options.and_then(|o| o.font_size_adjust.as_ref())
            && crate::font_style::adjust(&layout, source, style, adjust)
        {
            layout = self.shape(source, direction);
        }
        let hang = options
            .and_then(|o| o.hanging_punctuation)
            .filter(|&p| p != crate::HangingPunctuation::None)
            .map_or_else(Default::default, |policy| {
                crate::spacing::Hang::new(&layout, source, policy)
            });
        (layout, ruby, hang)
    }
}

impl GlyphSource for TextSystem {
    /// Rasterizes a glyph of a font that one of this system's layouts used.
    fn rasterize(&mut self, key: &GlyphKey) -> Option<GlyphBitmap> {
        let face = self.registry.face(key.font)?;
        match &face.appearance {
            Some((monochrome, palette)) => {
                self.raster
                    .rasterize_with(&face.font, key, *monochrome, palette.as_ref())
            }
            None => self.raster.rasterize(&face.font, key),
        }
    }
}

/// The width and scale a layout is made with, whatever was asked for.
pub(crate) fn usable(c: Constraints) -> (Option<f32>, f32) {
    let scale = if c.scale.is_finite() && c.scale > 0.0 {
        c.scale
    } else {
        1.0
    };
    let max_width = c.max_width.filter(|w| !w.is_nan()).map(|w| w.max(0.0));
    (max_width.filter(|w| w.is_finite()), scale)
}
