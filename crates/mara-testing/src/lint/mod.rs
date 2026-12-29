//! Visual lint checks for mounted Mara views rendered in [`TestApp`].
//!
//! Run [`TestApp::lint`] after laying out and rendering a view (ideally at rest)
//! to inspect spacing, alignment, clipping, contrast, pixel grid alignment,
//! touch target sizes, and short-text orphan words.
//!
//! ```
//! use mara_reactive::Scope;
//! use mara_testing::{LintRule, TestApp, test_id};
//! use mara_ui::prelude::*;
//!
//! let mut app = TestApp::builder().size(320.0, 120.0).build(|_: Scope| {
//!     row()
//!         .padding(16.0)
//!         .child(row().size(20.0).test_id("tiny").on_click(|| {}))
//! });
//! let report = app
//!     .lint_builder()
//!     .allow(LintRule::SmallClickTarget, test_id("tiny"), "decorative hit test")
//!     .run();
//! assert!(report.is_clean());
//! assert_eq!(report.allowed().len(), 1);
//! ```

mod contrast;
mod layout;

use crate::app::TestApp;
use crate::query::{Query, find_all};
use crate::snapshot::Pixels;
use mara_scene::host::WindowContent;
use mara_ui::{NodeId, NodeInspect, NodeKindInfo, Rect, Role, Ui};
use std::collections::HashSet;
use std::fmt;

/// A category of visual quality check performed by [`TestApp::lint`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LintRule {
    /// Sibling gaps in the same row or column differ by 1 to 3 logical px.
    UnevenGaps,
    /// Single-line texts sitting in the same row have mismatched baselines.
    MisalignedBaselines,
    /// Flow siblings overlap or touch unexpectedly.
    TouchingSiblings,
    /// Text overflows its container or a non-scrolling clip rect without ellipsis.
    ClippedText,
    /// Text contrast against the rendered background pixels is below 4.5:1.
    LowTextContrast,
    /// A meaningful icon or control border has contrast below 3.0:1.
    LowBorderOrIconContrast,
    /// A box edge or text baseline lands off the physical pixel grid at rest.
    OffPixelGrid,
    /// A visible enabled interactive target is smaller than 24x24 logical px.
    SmallClickTarget,
    /// A short multi-line text leaves one short word alone on its last line.
    OrphanWord,
}

impl LintRule {
    /// Short kebab-case name used in reports and logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnevenGaps => "uneven-gaps",
            Self::MisalignedBaselines => "misaligned-baselines",
            Self::TouchingSiblings => "touching-siblings",
            Self::ClippedText => "clipped-text",
            Self::LowTextContrast => "low-text-contrast",
            Self::LowBorderOrIconContrast => "low-border-or-icon-contrast",
            Self::OffPixelGrid => "off-pixel-grid",
            Self::SmallClickTarget => "small-click-target",
            Self::OrphanWord => "orphan-word",
        }
    }
}

impl fmt::Display for LintRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Identifies the UI element referenced by a [`LintFinding`].
#[derive(Clone, Debug, PartialEq)]
pub struct LintElement {
    pub id: Option<NodeId>,
    pub test_id: Option<String>,
    pub role: Option<Role>,
    pub text: Option<String>,
    pub path: String,
    pub bounds: Rect,
}

impl fmt::Display for LintElement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(tid) = &self.test_id {
            write!(f, "id={tid:?} ")?;
        }
        if let Some(role) = self.role {
            write!(f, "{role:?} ")?;
        }
        if let Some(text) = &self.text {
            let clipped = if text.chars().count() > 48 {
                let s: String = text.chars().take(45).collect();
                format!("{s}...")
            } else {
                text.clone()
            };
            write!(f, "text={clipped:?} ")?;
        }
        write!(
            f,
            "at ({:.1}, {:.1}, {:.1}x{:.1}) [{}]",
            self.bounds.x, self.bounds.y, self.bounds.width, self.bounds.height, self.path
        )
    }
}

/// One actionable finding produced by [`TestApp::lint`].
#[derive(Clone, Debug, PartialEq)]
pub struct LintFinding {
    pub rule: LintRule,
    pub element: LintElement,
    pub message: String,
    pub fix: String,
}

impl fmt::Display for LintFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] {}: {} | fix: {}",
            self.rule, self.element, self.message, self.fix
        )
    }
}

/// A finding suppressed by an explicit allowance, keeping its reason.
#[derive(Clone, Debug, PartialEq)]
pub struct AllowedFinding {
    pub finding: LintFinding,
    pub reason: String,
}

/// Output of [`TestApp::lint`] or [`LintBuilder::run`].
#[derive(Clone, Debug, Default)]
pub struct LintReport {
    findings: Vec<LintFinding>,
    allowed: Vec<AllowedFinding>,
}

impl LintReport {
    /// Active (un-allowed) findings.
    pub fn findings(&self) -> &[LintFinding] {
        &self.findings
    }

    /// Findings matched by an allowance rule, with their reasons.
    pub fn allowed(&self) -> &[AllowedFinding] {
        &self.allowed
    }

    /// Whether there are zero active findings.
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }

    /// Returns findings belonging to one rule.
    pub fn by_rule(&self, rule: LintRule) -> Vec<&LintFinding> {
        self.findings.iter().filter(|f| f.rule == rule).collect()
    }
}

impl fmt::Display for LintReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.findings.is_empty() {
            return writeln!(f, "lint: clean ({} allowed)", self.allowed.len());
        }
        writeln!(
            f,
            "lint: {} finding(s), {} allowed",
            self.findings.len(),
            self.allowed.len()
        )?;
        for finding in &self.findings {
            writeln!(f, "  {finding}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
enum AllowTarget {
    Any,
    Node(NodeId),
    Query(Query),
}

#[derive(Clone, Debug)]
struct Allowance {
    rule: LintRule,
    target: AllowTarget,
    reason: String,
}

/// Configuration of allowances for [`TestApp::lint_with`].
#[derive(Clone, Debug, Default)]
pub struct LintConfig {
    allowances: Vec<Allowance>,
}

impl LintConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// Allows `rule` on any element matching `query` and on everything inside
    /// it, recording `reason`.
    pub fn allow(
        mut self,
        rule: LintRule,
        query: impl Into<Query>,
        reason: impl Into<String>,
    ) -> Self {
        self.allowances.push(Allowance {
            rule,
            target: AllowTarget::Query(query.into()),
            reason: reason.into(),
        });
        self
    }

    /// Allows `rule` on a specific `NodeId` and everything inside it,
    /// recording `reason`.
    pub fn allow_node(mut self, rule: LintRule, node: NodeId, reason: impl Into<String>) -> Self {
        self.allowances.push(Allowance {
            rule,
            target: AllowTarget::Node(node),
            reason: reason.into(),
        });
        self
    }

    /// Allows every finding of `rule` in this view, recording `reason`.
    pub fn allow_rule(mut self, rule: LintRule, reason: impl Into<String>) -> Self {
        self.allowances.push(Allowance {
            rule,
            target: AllowTarget::Any,
            reason: reason.into(),
        });
        self
    }
}

/// Fluent helper returned by [`TestApp::lint_builder`].
#[derive(Debug)]
pub struct LintBuilder<'a> {
    app: &'a TestApp,
    config: LintConfig,
}

impl<'a> LintBuilder<'a> {
    pub(crate) fn new(app: &'a TestApp) -> Self {
        Self {
            app,
            config: LintConfig::default(),
        }
    }

    pub fn allow(
        mut self,
        rule: LintRule,
        query: impl Into<Query>,
        reason: impl Into<String>,
    ) -> Self {
        self.config = self.config.allow(rule, query, reason);
        self
    }

    pub fn allow_node(mut self, rule: LintRule, node: NodeId, reason: impl Into<String>) -> Self {
        self.config = self.config.allow_node(rule, node, reason);
        self
    }

    pub fn allow_rule(mut self, rule: LintRule, reason: impl Into<String>) -> Self {
        self.config = self.config.allow_rule(rule, reason);
        self
    }

    pub fn run(self) -> LintReport {
        run_lint(self.app, &self.config)
    }
}

/// Collected metadata for one visible node walked during linting.
pub(crate) struct Entry {
    pub id: NodeId,
    pub info: NodeInspect,
    pub bounds: Rect,
    pub clip: Rect,
    pub path: String,
    pub eff_opacity: f32,
    pub transformed: bool,
    pub in_scroll_x: bool,
    pub in_scroll_y: bool,
    pub inside_clickable: bool,
    pub layer: usize,
    /// The popup it is painted into, when not the window.
    pub popup: Option<u64>,
}

pub(crate) fn describe(
    ui: &Ui,
    id: NodeId,
    bounds: Rect,
    path: &str,
    info: &NodeInspect,
) -> LintElement {
    let text = ui
        .node_text(id)
        .map(ToOwned::to_owned)
        .or_else(|| info.aria_label.as_ref().map(|s| s.to_string()));
    LintElement {
        id: Some(id),
        test_id: info.test_id.as_ref().map(|s| s.to_string()),
        role: info.role,
        text,
        path: path.to_owned(),
        bounds,
    }
}

/// Runs all visual lint rules against a mounted [`Ui`] and its rendered window pixels.
pub fn run_lint_ui(ui: &Ui, pixels: &Pixels, config: &LintConfig) -> LintReport {
    run_lint_inner(ui, ui.scene(), ui.next_wakeup(), pixels, None, config)
}

/// Runs all visual lint rules against a mounted [`Ui`], its rendered window pixels,
/// and any out-of-window popup surfaces.
pub fn run_lint_ui_with_popups(
    ui: &Ui,
    scene: &mara_scene::Scene,
    wakeup: mara_scene::host::Wakeup,
    pixels: &Pixels,
    popups: &crate::popups::PopupScreens,
    config: &LintConfig,
) -> LintReport {
    run_lint_inner(ui, scene, wakeup, pixels, Some(popups), config)
}

pub(crate) fn run_lint(app: &TestApp, config: &LintConfig) -> LintReport {
    run_lint_inner(
        app.ui(),
        app.scene(),
        app.wakeup(),
        app.pixels(),
        Some(app.popup_screens()),
        config,
    )
}

fn run_lint_inner(
    ui: &Ui,
    scene: &mara_scene::Scene,
    wakeup: mara_scene::host::Wakeup,
    pixels: &Pixels,
    popups: Option<&crate::popups::PopupScreens>,
    config: &LintConfig,
) -> LintReport {
    let (viewport, scale) = ui.viewport();
    let vp_rect = Rect::new(0.0, 0.0, viewport.width, viewport.height);
    let mut entries = Vec::new();
    let mut ctx = WalkCtx {
        clip: vp_rect,
        eff_opacity: 1.0,
        transformed: false,
        in_scroll_x: false,
        in_scroll_y: false,
        inside_clickable: false,
        layer: 0,
        popup: None,
    };
    collect(ui, ui.root(), "Root", &mut ctx, &mut entries, true);
    let mut overlay_rects = Vec::new();
    for (idx, root) in ui.open_overlay_roots().into_iter().enumerate() {
        let layer = idx + 1;
        if let Some(bounds) = ui.bounds(root) {
            overlay_rects.push((layer, bounds));
        }
        // An overlay outside the window is clipped by its popup, not by it.
        let popup = popups.and_then(|ps| {
            ui.overlay_popup(root)
                .and_then(|id| ps.list.iter().find(|p| p.id == id))
        });
        let mut octx = WalkCtx {
            clip: popup.map_or(vp_rect, |p| {
                Rect::new(
                    p.area.x as f32 / scale,
                    p.area.y as f32 / scale,
                    p.area.width as f32 / scale,
                    p.area.height as f32 / scale,
                )
            }),
            popup: popup.map(|p| p.id),
            eff_opacity: 1.0,
            transformed: false,
            in_scroll_x: false,
            in_scroll_y: false,
            inside_clickable: false,
            layer,
        };
        let label = format!("Overlay[{idx}]");
        collect(ui, root, &label, &mut octx, &mut entries, false);
    }

    let mut raw = Vec::new();
    layout::check_all(ui, &entries, viewport, scale, wakeup, scene, &mut raw);
    let (window, popped): (Vec<_>, Vec<_>) = entries.into_iter().partition(|e| e.popup.is_none());
    contrast::check_all(ui, &window, &overlay_rects, pixels, scale, &mut raw);
    if let Some(ps) = popups {
        check_popup_contrast(ui, ps, popped, scale, &mut raw);
    }

    // Resolve allowances against the live tree once.
    let resolved: Vec<(LintRule, Option<HashSet<NodeId>>, &str)> = config
        .allowances
        .iter()
        .map(|a| {
            let ids = match &a.target {
                AllowTarget::Any => None,
                AllowTarget::Node(id) => {
                    let mut set = HashSet::new();
                    set.insert(*id);
                    Some(set)
                }
                AllowTarget::Query(q) => Some(find_all(ui, q).into_iter().collect()),
            };
            (a.rule, ids, a.reason.as_str())
        })
        .collect();

    let mut findings = Vec::new();
    let mut allowed = Vec::new();
    for finding in raw {
        let matched_reason = resolved.iter().find_map(|(rule, ids, reason)| {
            if *rule != finding.rule {
                return None;
            }
            match ids {
                None => Some(*reason),
                // The element or anything around it may be the one named.
                Some(set) => std::iter::successors(finding.element.id, |&id| ui.parent(id))
                    .any(|id| set.contains(&id))
                    .then_some(*reason),
            }
        });
        if let Some(reason) = matched_reason {
            allowed.push(AllowedFinding {
                finding,
                reason: reason.to_owned(),
            });
        } else {
            findings.push(finding);
        }
    }

    LintReport { findings, allowed }
}

/// Contrast inside popups, read from their own pixels.
fn check_popup_contrast(
    ui: &Ui,
    popups: &crate::popups::PopupScreens,
    mut entries: Vec<Entry>,
    scale: f32,
    out: &mut Vec<LintFinding>,
) {
    for popup in &popups.list {
        let (mine, rest): (Vec<_>, Vec<_>) =
            entries.into_iter().partition(|e| e.popup == Some(popup.id));
        entries = rest;
        let (x, y) = (popup.area.x as f32 / scale, popup.area.y as f32 / scale);
        let moved = |r: Rect| Rect::new(r.x - x, r.y - y, r.width, r.height);
        let local: Vec<_> = mine
            .into_iter()
            .map(|e| Entry {
                bounds: moved(e.bounds),
                clip: moved(e.clip),
                ..e
            })
            .collect();
        let before = out.len();
        let Some(surface) = popups.surfaces.get(&popup.id) else {
            continue;
        };
        contrast::check_all(ui, &local, &[], &surface.pixels, scale, out);
        for finding in &mut out[before..] {
            finding.element.bounds.x += x;
            finding.element.bounds.y += y;
        }
    }
}

#[derive(Clone, Copy)]
struct WalkCtx {
    clip: Rect,
    eff_opacity: f32,
    transformed: bool,
    in_scroll_x: bool,
    in_scroll_y: bool,
    inside_clickable: bool,
    layer: usize,
    popup: Option<u64>,
}

fn kind_tag(kind: NodeKindInfo) -> &'static str {
    match kind {
        NodeKindInfo::Root => "Root",
        NodeKindInfo::Row => "Row",
        NodeKindInfo::Column => "Column",
        NodeKindInfo::Stack => "Stack",
        NodeKindInfo::Grid => "Grid",
        NodeKindInfo::Text => "Text",
        NodeKindInfo::Image => "Image",
        NodeKindInfo::Video => "Video",
        NodeKindInfo::Path => "Path",
        NodeKindInfo::Canvas => "Canvas",
        NodeKindInfo::Leaf => "Leaf",
        NodeKindInfo::Spacer => "Spacer",
        NodeKindInfo::Divider => "Divider",
        NodeKindInfo::Fragment => "Fragment",
        NodeKindInfo::Overlay => "Overlay",
        NodeKindInfo::VirtualList => "VirtualList",
    }
}

fn collect(
    ui: &Ui,
    id: NodeId,
    path: &str,
    ctx: &mut WalkCtx,
    out: &mut Vec<Entry>,
    skip_overlays: bool,
) {
    let Some(info) = ui.inspect(id) else {
        return;
    };
    if !info.is_visible || info.is_exiting || info.is_suppressed {
        return;
    }
    if skip_overlays && info.kind == NodeKindInfo::Overlay {
        return;
    }
    let Some(bounds) = ui.bounds(id) else {
        return;
    };
    let eff_opacity = ctx.eff_opacity * info.opacity.clamp(0.0, 1.0);
    let transformed = ctx.transformed || info.has_transform;
    let parent_clip = ctx.clip;
    let is_interactive = info.is_clickable
        || matches!(
            info.role,
            Some(
                Role::Button
                    | Role::Checkbox
                    | Role::Switch
                    | Role::Radio
                    | Role::Tab
                    | Role::Link
                    | Role::MenuItem
                    | Role::ListOption
                    | Role::ComboBox
            )
        );

    out.push(Entry {
        id,
        info: info.clone(),
        bounds,
        clip: parent_clip,
        path: path.to_owned(),
        eff_opacity,
        transformed,
        in_scroll_x: ctx.in_scroll_x,
        in_scroll_y: ctx.in_scroll_y,
        inside_clickable: ctx.inside_clickable,
        layer: ctx.layer,
        popup: ctx.popup,
    });

    let mut next_clip = parent_clip;
    if (info.clips_x || info.scrolls_x || info.clips_y || info.scrolls_y) && !bounds.is_empty() {
        let inner = bounds.inset(info.border);
        if info.clips_x || info.scrolls_x {
            let l = next_clip.x.max(inner.x);
            let r = next_clip.right().min(inner.right());
            next_clip.x = l;
            next_clip.width = (r - l).max(0.0);
        }
        if info.clips_y || info.scrolls_y {
            let t = next_clip.y.max(inner.y);
            let b = next_clip.bottom().min(inner.bottom());
            next_clip.y = t;
            next_clip.height = (b - t).max(0.0);
        }
    }
    if next_clip.is_empty() {
        return;
    }

    let mut child_ctx = WalkCtx {
        clip: next_clip,
        eff_opacity,
        transformed,
        in_scroll_x: ctx.in_scroll_x || info.scrolls_x,
        in_scroll_y: ctx.in_scroll_y || info.scrolls_y,
        inside_clickable: ctx.inside_clickable || is_interactive,
        layer: ctx.layer,
        popup: ctx.popup,
    };
    let children = ui.layout_children(id);
    for (idx, &child) in children.iter().enumerate() {
        let Some(cinfo) = ui.inspect(child) else {
            continue;
        };
        if skip_overlays && cinfo.kind == NodeKindInfo::Overlay {
            continue;
        }
        let seg = if let Some(tid) = &cinfo.test_id {
            format!("{path}/{}#{tid}", kind_tag(cinfo.kind))
        } else {
            format!("{path}/{}[{idx}]", kind_tag(cinfo.kind))
        };
        collect(ui, child, &seg, &mut child_ctx, out, skip_overlays);
    }
}

pub(crate) fn px_rect(
    rect: Rect,
    clip: Rect,
    pixels: &Pixels,
    scale: f32,
) -> Option<(u32, u32, u32, u32)> {
    let visible = rect.intersect(clip)?;
    let x0 = (visible.x * scale).floor().max(0.0) as u32;
    let y0 = (visible.y * scale).floor().max(0.0) as u32;
    let x1 = (visible.right() * scale)
        .ceil()
        .min(pixels.width as f32)
        .max(0.0) as u32;
    let y1 = (visible.bottom() * scale)
        .ceil()
        .min(pixels.height as f32)
        .max(0.0) as u32;
    if x1 <= x0 || y1 <= y0 {
        None
    } else {
        Some((x0, y0, x1, y1))
    }
}
