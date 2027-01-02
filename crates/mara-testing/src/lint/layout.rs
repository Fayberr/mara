//! Layout, alignment, clipping, target size, orphan word, and pixel grid lints.

use super::{Entry, LintElement, LintFinding, LintRule, describe};
use mara_scene::host::Wakeup;
use mara_scene::{Op, Scene};
use mara_types::{Affine, Insets, Point};
use mara_ui::{NodeId, NodeKindInfo, Rect, Role, Size, Ui};
use std::collections::HashMap;

const MIN_CLICK_TARGET: f32 = 24.0;
const BASELINE_TOLERANCE: f32 = 0.75;
const GRID_TOLERANCE: f32 = 0.05;

pub(super) fn check_all(
    ui: &Ui,
    entries: &[Entry],
    viewport: Size,
    scale: f32,
    wakeup: Wakeup,
    scene: &Scene,
    out: &mut Vec<LintFinding>,
) {
    let by_id: HashMap<NodeId, &Entry> = entries.iter().map(|e| (e.id, e)).collect();

    for entry in entries {
        if entry.bounds.is_empty() {
            continue;
        }
        if matches!(
            entry.info.kind,
            NodeKindInfo::Row | NodeKindInfo::Column | NodeKindInfo::VirtualList
        ) {
            check_siblings(ui, entry, &by_id, out);
        }
        if entry.info.kind == NodeKindInfo::VirtualList {
            check_virtual_list_rhythm(ui, entry, &by_id, out);
        }
        if entry.info.kind == NodeKindInfo::Row {
            check_row_baselines(ui, entry, &by_id, out);
        }
        if entry.info.kind == NodeKindInfo::Text {
            check_clipped_text(ui, entry, out);
            check_orphan_word(ui, entry, out);
        }
        check_click_target(ui, entry, out);
    }

    if wakeup == Wakeup::Idle {
        check_pixel_grid(scene, viewport, scale, out);
    }
}

fn check_siblings(
    ui: &Ui,
    parent: &Entry,
    by_id: &HashMap<NodeId, &Entry>,
    out: &mut Vec<LintFinding>,
) {
    if parent.info.flex_wrap {
        return;
    }
    let is_row = parent.info.kind == NodeKindInfo::Row;
    let mut children: Vec<&Entry> = ui
        .layout_children(parent.id)
        .iter()
        .filter_map(|&cid| by_id.get(&cid).copied())
        .filter(|c| {
            !c.info.is_absolute
                && !c.transformed
                && !matches!(c.info.kind, NodeKindInfo::Overlay | NodeKindInfo::Fragment)
                && !c.bounds.is_empty()
        })
        .collect();
    if children.len() < 2 {
        return;
    }
    if is_row {
        children.sort_by(|a, b| a.bounds.x.total_cmp(&b.bounds.x));
    } else {
        children.sort_by(|a, b| a.bounds.y.total_cmp(&b.bounds.y));
    }

    let is_separator =
        |e: &Entry| matches!(e.info.kind, NodeKindInfo::Spacer | NodeKindInfo::Divider);
    let mut gaps = Vec::with_capacity(children.len() - 1);
    for pair in children.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        // Do not compare or treat spaces across a divider or spacer as sibling gaps.
        if is_separator(a) || is_separator(b) {
            continue;
        }
        let gap = if is_row {
            b.bounds.x - a.bounds.right()
        } else {
            b.bounds.y - a.bounds.bottom()
        };
        gaps.push((a, b, gap));

        let cross_overlap = if is_row {
            a.bounds.bottom().min(b.bounds.bottom()) - a.bounds.y.max(b.bounds.y)
        } else {
            a.bounds.right().min(b.bounds.right()) - a.bounds.x.max(b.bounds.x)
        };
        if cross_overlap <= 1.0 {
            continue;
        }
        // Negative main-axis gap means overlapping siblings (skip intentional negative margins).
        if gap < -0.5 && !a.info.has_margin && !b.info.has_margin {
            out.push(LintFinding {
                rule: LintRule::TouchingSiblings,
                element: describe(ui, b.id, b.bounds, &b.path, &b.info),
                message: format!(
                    "overlaps previous sibling by {:.1}px",
                    -gap
                ),
                fix: "add gap/spacing on the parent or adjust sibling sizing so flow siblings do not overlap".into(),
            });
        } else if gap.abs() < 0.5 && parent.info.spaced_justify {
            out.push(LintFinding {
                rule: LintRule::TouchingSiblings,
                element: describe(ui, b.id, b.bounds, &b.path, &b.info),
                message: "siblings touch with 0px gap inside a spaced container".into(),
                fix: "add .gap(...) and widen the container or shorten the label so they have breathing room".into(),
            });
        } else if gap.abs() < 0.5
            && a.info.is_clickable
            && b.info.is_clickable
            && (a.info.has_background || has_any_border(a))
            && (b.info.has_background || has_any_border(b))
            && !matches!(
                a.info.role,
                Some(Role::Tab | Role::ListItem | Role::MenuItem | Role::TreeItem)
            )
            && !matches!(
                b.info.role,
                Some(Role::Tab | Role::ListItem | Role::MenuItem | Role::TreeItem)
            )
        {
            out.push(LintFinding {
                rule: LintRule::TouchingSiblings,
                element: describe(ui, b.id, b.bounds, &b.path, &b.info),
                message: "two distinct interactive controls touch with 0px gap".into(),
                fix: "add .gap(...) on the parent container so controls have visual breathing room"
                    .into(),
            });
        }
    }

    // Uneven gaps: only flag when there are >= 3 siblings and justification isn't space-*.
    if !parent.info.spaced_justify && gaps.len() >= 2 && gaps.iter().all(|&(_, _, g)| g >= 0.0) {
        let min_g = gaps
            .iter()
            .map(|&(_, _, g)| g)
            .fold(f32::INFINITY, f32::min);
        let max_g = gaps
            .iter()
            .map(|&(_, _, g)| g)
            .fold(f32::NEG_INFINITY, f32::max);
        let diff = max_g - min_g;
        if (1.0 - 0.05..=3.0 + 0.05).contains(&diff) {
            let values: Vec<String> = gaps.iter().map(|&(_, _, g)| format!("{g:.1}")).collect();
            out.push(LintFinding {
                rule: LintRule::UnevenGaps,
                element: describe(ui, parent.id, parent.bounds, &parent.path, &parent.info),
                message: format!("sibling gaps vary by {diff:.1}px ({})", values.join(", ")),
                fix: format!(
                    "use one consistent .gap({:.1}) instead of mixed spacing",
                    min_g.round()
                ),
            });
        }
    }
}

/// Checks consecutive plain single-line rows in a virtual list so subtle header-vs-continuation
/// padding mismatches (like 29 px vs 27 px baseline steps) are caught.
fn check_virtual_list_rhythm(
    ui: &Ui,
    list: &Entry,
    by_id: &HashMap<NodeId, &Entry>,
    out: &mut Vec<LintFinding>,
) {
    let mut rows: Vec<(&Entry, f32)> = Vec::new();
    for &cid in ui.layout_children(list.id) {
        let Some(row) = by_id.get(&cid).copied() else {
            continue;
        };
        if row.bounds.is_empty() || row.bounds.height > 64.0 || row.bounds.height < 16.0 {
            continue;
        }
        if let Some(baseline) = plain_row_body_baseline(ui, row.id, by_id) {
            rows.push((row, baseline));
        }
    }
    rows.sort_by(|a, b| a.0.bounds.y.total_cmp(&b.0.bounds.y));
    for win in rows.windows(3) {
        let (r0, b0) = win[0];
        let (r1, b1) = win[1];
        let (r2, b2) = win[2];
        // Only compare rows that are directly adjacent (no day separator or card skipped between).
        if (r1.bounds.y - r0.bounds.bottom()).abs() > 2.0
            || (r2.bounds.y - r1.bounds.bottom()).abs() > 2.0
        {
            continue;
        }
        let s1 = b1 - b0;
        let s2 = b2 - b1;
        let diff = (s1 - s2).abs();
        if (1.0 - 0.05..=4.0 + 0.05).contains(&diff) {
            out.push(LintFinding {
                rule: LintRule::UnevenGaps,
                element: describe(ui, list.id, list.bounds, &list.path, &list.info),
                message: format!(
                    "consecutive virtual list rows differ in baseline step by {diff:.1}px ({s1:.1}, {s2:.1})"
                ),
                fix: "match header row padding_bottom to continuation row padding_top/padding_bottom and use an even line height".into(),
            });
            return;
        }
    }
}

fn plain_row_body_baseline(ui: &Ui, root: NodeId, by_id: &HashMap<NodeId, &Entry>) -> Option<f32> {
    let mut stack = vec![(root, 0u8)];
    let mut last_body = None;
    let mut body_count = 0usize;
    while let Some((id, depth)) = stack.pop() {
        let Some(entry) = by_id.get(&id).copied() else {
            continue;
        };
        if matches!(
            entry.info.kind,
            NodeKindInfo::Image | NodeKindInfo::Video | NodeKindInfo::Path
        ) {
            return None;
        }
        if entry.info.kind == NodeKindInfo::Text {
            let layout = entry.info.text_layout.as_ref()?;
            // Skip tiny avatar initials / timestamps / badges; keep main body lines.
            if entry.info.font_size >= 12.5 && layout.lines.len() == 1 {
                let top = entry.bounds.y + entry.info.border.top + entry.info.padding.top;
                let base = top + layout.first_baseline;
                // Keep the lowest body line (in case an author name sits above it).
                if last_body.is_none_or(|b| base > b) {
                    last_body = Some(base);
                }
                body_count += 1;
            }
            continue;
        }
        if depth >= 6 {
            continue;
        }
        for &child in ui.layout_children(id) {
            stack.push((child, depth + 1));
        }
    }
    // Plain message rows have 1 line (continuation) or 2 lines (author + body).
    (1..=2).contains(&body_count).then_some(last_body?)
}

fn check_row_baselines(
    ui: &Ui,
    row: &Entry,
    by_id: &HashMap<NodeId, &Entry>,
    out: &mut Vec<LintFinding>,
) {
    let mut texts: Vec<(&Entry, f32)> = Vec::new();
    for &cid in ui.layout_children(row.id) {
        let Some(child) = by_id.get(&cid).copied() else {
            continue;
        };
        if child.info.is_absolute || child.bounds.is_empty() {
            continue;
        }
        if let Some(baseline) = direct_text_baseline(ui, child, by_id) {
            texts.push(baseline);
        }
    }
    if texts.len() < 2 {
        return;
    }
    let min_b = texts.iter().map(|&(_, b)| b).fold(f32::INFINITY, f32::min);
    let max_b = texts
        .iter()
        .map(|&(_, b)| b)
        .fold(f32::NEG_INFINITY, f32::max);
    let diff = max_b - min_b;
    if diff > BASELINE_TOLERANCE && diff <= 8.0 {
        let items: Vec<String> = texts
            .iter()
            .map(|(e, b)| {
                let label = ui.node_text(e.id).unwrap_or("");
                let short: String = label.chars().take(16).collect();
                format!("{short:?}@{b:.1}")
            })
            .collect();
        out.push(LintFinding {
            rule: LintRule::MisalignedBaselines,
            element: describe(ui, row.id, row.bounds, &row.path, &row.info),
            message: format!(
                "texts in row differ in baseline by {diff:.1}px ({})",
                items.join(", ")
            ),
            fix: "align the row on Align::Baseline (or match font sizes and vertical padding)"
                .into(),
        });
    }
}

fn direct_text_baseline<'a>(
    _ui: &Ui,
    entry: &'a Entry,
    _by_id: &HashMap<NodeId, &'a Entry>,
) -> Option<(&'a Entry, f32)> {
    if entry.info.kind != NodeKindInfo::Text {
        return None;
    }
    let layout = entry.info.text_layout.as_ref()?;
    if layout.lines.len() != 1 {
        return None;
    }
    let top = entry.bounds.y + entry.info.border.top + entry.info.padding.top;
    Some((entry, top + layout.first_baseline))
}

fn check_clipped_text(ui: &Ui, entry: &Entry, out: &mut Vec<LintFinding>) {
    if entry.info.ellipsis {
        return;
    }
    let Some(layout) = &entry.info.text_layout else {
        return;
    };
    let Some(raw) = ui.node_text(entry.id) else {
        return;
    };
    if raw.trim().is_empty() {
        return;
    }
    let content_w = (entry.bounds.width
        - entry.info.border.left
        - entry.info.border.right
        - entry.info.padding.left
        - entry.info.padding.right)
        .max(0.0);
    let content_h = (entry.bounds.height
        - entry.info.border.top
        - entry.info.border.bottom
        - entry.info.padding.top
        - entry.info.padding.bottom)
        .max(0.0);
    let over_w = layout.size.width - content_w;
    let over_h = layout.size.height - content_h;
    if (!entry.in_scroll_x && over_w > 1.0)
        || (!entry.in_scroll_y && over_h > 1.5)
        || layout.is_truncated
    {
        out.push(LintFinding {
            rule: LintRule::ClippedText,
            element: describe(ui, entry.id, entry.bounds, &entry.path, &entry.info),
            message: format!(
                "text ({:.1}x{:.1}) overflows box ({content_w:.1}x{content_h:.1}, truncated={})",
                layout.size.width, layout.size.height, layout.is_truncated
            ),
            fix: "give the text more room, allow wrapping, or opt in with .ellipsis(true)".into(),
        });
        return;
    }
    if !entry.in_scroll_x
        && (entry.bounds.x < entry.clip.x - 1.0 || entry.bounds.right() > entry.clip.right() + 1.0)
    {
        let clip_by =
            (entry.clip.x - entry.bounds.x).max(entry.bounds.right() - entry.clip.right());
        out.push(LintFinding {
            rule: LintRule::ClippedText,
            element: describe(ui, entry.id, entry.bounds, &entry.path, &entry.info),
            message: format!("text is clipped horizontally by {clip_by:.1}px by an ancestor"),
            fix: "widen the parent, add min_width(0.0) + text wrapping, or add .ellipsis(true)"
                .into(),
        });
    } else if !entry.in_scroll_y
        && (entry.bounds.y < entry.clip.y - 1.0
            || entry.bounds.bottom() > entry.clip.bottom() + 1.0)
    {
        let clip_by =
            (entry.clip.y - entry.bounds.y).max(entry.bounds.bottom() - entry.clip.bottom());
        out.push(LintFinding {
            rule: LintRule::ClippedText,
            element: describe(ui, entry.id, entry.bounds, &entry.path, &entry.info),
            message: format!("text is clipped vertically by {clip_by:.1}px by an ancestor"),
            fix: "increase container height or make the container scrollable".into(),
        });
    }
}

fn check_orphan_word(ui: &Ui, entry: &Entry, out: &mut Vec<LintFinding>) {
    let Some(layout) = &entry.info.text_layout else {
        return;
    };
    let line_count = layout.lines.len();
    if !(2..=4).contains(&line_count) {
        return;
    }
    let Some(full) = ui.node_text(entry.id) else {
        return;
    };
    // Skip intentional hard line breaks (e.g. code blocks).
    if full.contains('\n') {
        return;
    }
    let total_words = full.split_whitespace().count();
    if !(4..=28).contains(&total_words) {
        return;
    }
    let Some(last) = layout.lines.last() else {
        return;
    };
    let prev = &layout.lines[line_count - 2];
    let last_words: Vec<&str> = last.text.split_whitespace().collect();
    if last_words.len() != 1 {
        return;
    }
    let word = last_words[0];
    if word.chars().count() <= 10 && prev.width > 0.0 && last.width / prev.width < 0.35 {
        out.push(LintFinding {
            rule: LintRule::OrphanWord,
            element: describe(ui, entry.id, entry.bounds, &entry.path, &entry.info),
            message: format!(
                "short word {word:?} sits alone on line {line_count} ({:.0}% of previous line width)",
                (last.width / prev.width) * 100.0
            ),
            fix: "adjust copy width/max_width or phrasing so the last line carries more than one short word".into(),
        });
    }
}

fn check_click_target(ui: &Ui, entry: &Entry, out: &mut Vec<LintFinding>) {
    if entry.info.is_disabled || !entry.info.pointer_events || entry.inside_clickable {
        return;
    }
    let interactive = entry.info.is_clickable
        || matches!(
            entry.info.role,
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
    if !interactive {
        return;
    }
    // Text links inside flowing paragraphs inherit line height.
    if entry.info.kind == NodeKindInfo::Text && entry.info.role == Some(Role::Link) {
        return;
    }
    if entry.bounds.width < MIN_CLICK_TARGET - 0.1 || entry.bounds.height < MIN_CLICK_TARGET - 0.1 {
        out.push(LintFinding {
            rule: LintRule::SmallClickTarget,
            element: describe(ui, entry.id, entry.bounds, &entry.path, &entry.info),
            message: format!(
                "click target is {:.1}x{:.1}px (< 24x24px minimum)",
                entry.bounds.width, entry.bounds.height
            ),
            fix: "expand padding or hit area to at least 24x24 logical px".into(),
        });
    }
}

fn off_grid(v: f32) -> bool {
    (v - v.round()).abs() > GRID_TOLERANCE
}

/// For each pushed layer, the index of the operation that closes it.
fn layer_ends(ops: &[Op]) -> Vec<usize> {
    let mut ends = vec![ops.len(); ops.len()];
    let mut open = Vec::new();
    for (at, op) in ops.iter().enumerate() {
        match op {
            Op::PushLayer(_) => open.push(at),
            Op::PopLayer => {
                if let Some(start) = open.pop() {
                    ends[start] = at;
                }
            }
            _ => {}
        }
    }
    ends
}

/// Whether the fill at `idx` ends at the middle of its own border, so that no
/// background shows around the rim. The border is among the next few operations
/// of the same layer. One that clips content to the box counts as a single step,
/// whatever is in it: the border is painted after it.
fn ends_under_border(fill: Rect, ops: &[Op], idx: usize, ends: &[usize]) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() <= GRID_TOLERANCE;
    let mut at = idx + 1;
    for _ in 0..4 {
        match ops.get(at) {
            None | Some(Op::PopLayer) => return false,
            Some(Op::PushLayer(_)) => at = ends[at],
            Some(Op::Border(b)) => {
                let shift = Point::new(b.transform.0[4], b.transform.0[5]);
                let outer = b.shape.rect.translate(shift);
                let w = b.widths;
                let half = Insets::new(w.top * 0.5, w.right * 0.5, w.bottom * 0.5, w.left * 0.5);
                let middle = outer.inset(half);
                if !off_grid(outer.x)
                    && !off_grid(outer.y)
                    && near(fill.x, middle.x)
                    && near(fill.y, middle.y)
                    && near(fill.right(), middle.right())
                    && near(fill.bottom(), middle.bottom())
                {
                    return true;
                }
            }
            Some(_) => {}
        }
        at += 1;
    }
    false
}

fn check_pixel_grid(scene: &Scene, viewport: Size, scale: f32, out: &mut Vec<LintFinding>) {
    let ends = layer_ends(scene.ops());
    let mut layer_depth = 0usize;
    let mut reported_rect = false;
    let mut reported_glyph = false;
    let is_axis_aligned = |t: Affine| {
        (t.0[0] - 1.0).abs() < 1e-4
            && t.0[1].abs() < 1e-4
            && t.0[2].abs() < 1e-4
            && (t.0[3] - 1.0).abs() < 1e-4
    };
    let ops = scene.ops();
    for (idx, op) in ops.iter().enumerate() {
        match op {
            Op::PushLayer(layer) => {
                if layer.projection.is_some() {
                    layer_depth += 1;
                }
            }
            Op::PopLayer => {
                layer_depth = layer_depth.saturating_sub(1);
            }
            Op::Rect(r) if layer_depth == 0 && !reported_rect && is_axis_aligned(r.transform) => {
                let x = r.shape.rect.x + r.transform.0[4];
                let y = r.shape.rect.y + r.transform.0[5];
                let w = r.shape.rect.width;
                let h = r.shape.rect.height;
                if w >= 2.0
                    && h >= 2.0
                    && (off_grid(x) || off_grid(y) || off_grid(x + w) || off_grid(y + h))
                    && !ends_under_border(Rect::new(x, y, w, h), ops, idx, &ends)
                {
                    reported_rect = true;
                    out.push(LintFinding {
                        rule: LintRule::OffPixelGrid,
                        element: LintElement {
                            id: None,
                            test_id: None,
                            role: None,
                            text: None,
                            path: "Scene/Rect".into(),
                            bounds: Rect::new(x / scale, y / scale, w / scale, h / scale),
                        },
                        message: format!(
                            "physical rect ({x:.2}, {y:.2}, {w:.2}x{h:.2}) at scale {scale} is off the pixel grid (viewport {:.0}x{:.0})",
                            viewport.width, viewport.height
                        ),
                        fix: "snap box edges to physical pixels in paint".into(),
                    });
                }
            }
            Op::Glyphs(g)
                if layer_depth == 0 && !reported_glyph && is_axis_aligned(g.transform) =>
            {
                if let Some(first) = g.glyphs.first() {
                    let by = first.y + g.transform.0[5];
                    if off_grid(by) {
                        reported_glyph = true;
                        out.push(LintFinding {
                            rule: LintRule::OffPixelGrid,
                            element: LintElement {
                                id: None,
                                test_id: None,
                                role: None,
                                text: None,
                                path: "Scene/Glyphs".into(),
                                bounds: Rect::new(
                                    (first.x + g.transform.0[4]) / scale,
                                    by / scale,
                                    0.0,
                                    0.0,
                                ),
                            },
                            message: format!(
                                "text baseline y={by:.2}px at scale {scale} is off the pixel grid at rest"
                            ),
                            fix: "snap resting text baselines to whole physical pixels".into(),
                        });
                    }
                }
            }
            _ => {}
        }
        if reported_rect && reported_glyph {
            break;
        }
    }
}

fn has_any_border(entry: &Entry) -> bool {
    let b = entry.info.border;
    (b.top > 0.0 || b.right > 0.0 || b.bottom > 0.0 || b.left > 0.0)
        && entry.info.border_colors.iter().any(|c| c.a > 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::{BorderOp, Layer, RectOp};
    use mara_types::Color;

    const BOX: Rect = Rect::new(10.0, 10.0, 40.0, 30.0);

    fn fill(rect: Rect) -> Op {
        Op::Rect(RectOp::new(rect, Color::WHITE))
    }

    fn tucked() -> Op {
        fill(BOX.inset(Insets::new(0.5, 0.5, 0.5, 0.5)))
    }

    fn border(rect: Rect) -> Op {
        Op::Border(BorderOp::new(
            rect,
            Insets::new(1.0, 1.0, 1.0, 1.0),
            Color::BLACK,
        ))
    }

    fn push() -> Op {
        Op::PushLayer(Layer::new(BOX))
    }

    fn findings(ops: impl IntoIterator<Item = Op>) -> usize {
        let mut scene = Scene::new((100, 100), Color::WHITE);
        for op in ops {
            scene.push(op);
        }
        let mut out = Vec::new();
        check_pixel_grid(&scene, Size::new(100.0, 100.0), 1.0, &mut out);
        out.len()
    }

    #[test]
    fn a_fill_that_ends_under_its_border_is_on_the_grid() {
        assert_eq!(findings([tucked(), border(BOX)]), 0);
        // After the content it clips, with layers in that, however long it is.
        let mut ops = vec![tucked(), push()];
        for _ in 0..50 {
            ops.extend([
                push(),
                fill(BOX),
                push(),
                fill(BOX),
                Op::PopLayer,
                Op::PopLayer,
            ]);
        }
        ops.extend([Op::PopLayer, border(BOX)]);
        assert_eq!(findings(ops), 0);
        // A box of that kind inside another one.
        let inside = [
            push(),
            tucked(),
            push(),
            fill(BOX),
            Op::PopLayer,
            border(BOX),
        ];
        let around = [Op::PopLayer, border(BOX)];
        assert_eq!(
            findings([tucked()].into_iter().chain(inside).chain(around)),
            0
        );
    }

    #[test]
    fn a_fill_between_pixels_without_a_border_of_its_own_is_reported() {
        let content = || [push(), fill(BOX), Op::PopLayer];
        assert_eq!(findings([tucked()]), 1);
        assert_eq!(findings([tucked()].into_iter().chain(content())), 1);
        // The border of another box, or one that only starts at the same corner.
        for other in [
            Rect::new(20.0, 10.0, 40.0, 30.0),
            Rect::new(10.0, 10.0, 60.0, 30.0),
            Rect::new(10.0, 10.0, 40.0, 50.0),
        ] {
            let ops = [tucked()].into_iter().chain(content());
            assert_eq!(findings(ops.chain([border(other)])), 1, "{other:?}");
        }
        // One that is part of the content, or belongs to what is around the layer.
        assert_eq!(findings([tucked(), push(), border(BOX), Op::PopLayer]), 1);
        assert_eq!(findings([push(), tucked(), Op::PopLayer, border(BOX)]), 1);
        // A border between pixels itself hides nothing.
        let off = BOX.translate(Point::new(0.25, 0.25));
        let under = fill(off.inset(Insets::new(0.5, 0.5, 0.5, 0.5)));
        assert_eq!(findings([under, border(off)]), 1);
    }
}
