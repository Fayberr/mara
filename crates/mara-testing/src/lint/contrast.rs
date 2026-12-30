//! Real-pixel WCAG contrast checks for text, meaningful icons, and control borders.

use super::{Entry, LintFinding, LintRule, describe, px_rect};
use crate::snapshot::Pixels;
use mara_ui::{Color, NodeKindInfo, Role, Ui};
use std::collections::HashMap;

/// Quantized color to the sums of its red, green and blue values and the pixel count.
type Buckets = HashMap<(u8, u8, u8), (u64, u64, u64, usize)>;

const MIN_TEXT_CONTRAST: f32 = 4.5;
const MIN_NON_TEXT_CONTRAST: f32 = 3.0;

pub(super) fn check_all(
    ui: &Ui,
    entries: &[Entry],
    overlay_rects: &[(usize, mara_ui::Rect)],
    pixels: &Pixels,
    scale: f32,
    out: &mut Vec<LintFinding>,
) {
    if pixels.width == 0 || pixels.height == 0 {
        return;
    }
    for entry in entries {
        if entry.info.is_disabled || entry.eff_opacity < 0.85 || entry.bounds.is_empty() {
            continue;
        }
        if !ui.is_rendered(entry.id) {
            continue;
        }
        if let Some(visible) = entry.bounds.intersect(entry.clip)
            && overlay_rects
                .iter()
                .any(|&(layer, r)| layer > entry.layer && visible.intersect(r).is_some())
        {
            continue;
        }
        match entry.info.kind {
            NodeKindInfo::Text => check_text(ui, entry, pixels, scale, out),
            NodeKindInfo::Path => check_icon(ui, entry, pixels, scale, out),
            _ => check_border(ui, entry, pixels, scale, out),
        }
    }
}

fn check_text(ui: &Ui, entry: &Entry, pixels: &Pixels, scale: f32, out: &mut Vec<LintFinding>) {
    let Some(raw_text) = ui.node_text(entry.id) else {
        return;
    };
    if raw_text.trim().is_empty() {
        return;
    }
    let fg_raw = entry.info.text_color;
    if fg_raw.a < 0.1 {
        return;
    }
    let Some((x0, y0, x1, y1)) = px_rect(entry.bounds, entry.clip, pixels, scale) else {
        return;
    };
    if x1 - x0 < 3 || y1 - y0 < 3 {
        return;
    }
    // Sample inside the box, picking the dominant (mode) color as real background.
    let Some((bg, confidence)) = sample_mode_rgb(pixels, x0, y0, x1, y1, 256) else {
        return;
    };
    if confidence < 0.28 {
        // Likely sitting over a busy image or strong gradient.
        return;
    }
    let fg = blend_over(fg_raw, entry.eff_opacity, bg);
    let ratio = contrast_ratio(fg, bg);
    if ratio < MIN_TEXT_CONTRAST - 0.01 {
        out.push(LintFinding {
            rule: LintRule::LowTextContrast,
            element: describe(ui, entry.id, entry.bounds, &entry.path, &entry.info),
            message: format!(
                "text contrast {ratio:.2}:1 < 4.5:1 (fg {}, bg {}, font {:.1}px)",
                fmt_rgb(fg),
                fmt_rgb(bg),
                entry.info.font_size
            ),
            fix: "darken foreground (light theme) or lighten foreground (dark theme), or strengthen the background surface to reach >= 4.5:1".into(),
        });
    }
}

fn check_icon(ui: &Ui, entry: &Entry, pixels: &Pixels, scale: f32, out: &mut Vec<LintFinding>) {
    let fg_raw = entry
        .info
        .path_fill
        .or_else(|| entry.info.path_stroke.map(|(_, c)| c));
    let Some(fg_raw) = fg_raw else {
        return;
    };
    if fg_raw.a < 0.1 {
        return;
    }
    // Sample inside the icon's own box so glyphs inside filled controls (like
    // checkbox checkmarks) compare against the control fill, not the page behind it.
    let Some((x0, y0, x1, y1)) = px_rect(entry.bounds, entry.clip, pixels, scale) else {
        return;
    };
    // A solid icon covers much of its box, and over a grainy or graded surface
    // its one color can outnumber every shade of the surface. So the icon's own
    // color does not get a vote unless there is nothing else.
    let ink = (fg_raw.a * entry.eff_opacity >= 0.99).then(|| blend_over(fg_raw, 1.0, [0; 3]));
    let around = ink.and_then(|ink| sample_mode_except(pixels, x0, y0, x1, y1, 256, ink));
    let Some((bg, _)) = around.or_else(|| sample_mode_rgb(pixels, x0, y0, x1, y1, 256)) else {
        return;
    };
    let fg = blend_over(fg_raw, entry.eff_opacity, bg);
    let ratio = contrast_ratio(fg, bg);
    if ratio < MIN_NON_TEXT_CONTRAST - 0.01 {
        out.push(LintFinding {
            rule: LintRule::LowBorderOrIconContrast,
            element: describe(ui, entry.id, entry.bounds, &entry.path, &entry.info),
            message: format!(
                "icon contrast {ratio:.2}:1 < 3.0:1 (fg {}, bg {})",
                fmt_rgb(fg),
                fmt_rgb(bg)
            ),
            fix: "increase icon color contrast against its background to >= 3.0:1".into(),
        });
    }
}

fn check_border(ui: &Ui, entry: &Entry, pixels: &Pixels, scale: f32, out: &mut Vec<LintFinding>) {
    let is_control = matches!(
        entry.info.role,
        Some(
            Role::Button
                | Role::TextInput
                | Role::SpinButton
                | Role::Checkbox
                | Role::Switch
                | Role::Radio
                | Role::ComboBox
                | Role::ListBox
                | Role::Tab
        )
    );
    if !is_control {
        return;
    }
    let b = entry.info.border;
    let is_switch = entry.info.role == Some(Role::Switch);
    if !is_switch && b.top < 0.75 && b.right < 0.75 && b.bottom < 0.75 && b.left < 0.75 {
        return;
    }
    let color = if b.top >= 0.75 {
        entry.info.border_colors[0]
    } else if b.right >= 0.75 {
        entry.info.border_colors[1]
    } else if b.bottom >= 0.75 {
        entry.info.border_colors[2]
    } else {
        entry.info.border_colors[3]
    };
    if !is_switch && color.a < 0.05 {
        return;
    }
    let Some(outer_bg) = sample_outside_ring(entry.bounds, entry.clip, pixels, scale) else {
        return;
    };
    let outline_only = matches!(
        entry.info.role,
        Some(Role::Checkbox | Role::Radio | Role::Switch)
    );
    // Switches have no border; check their track fill directly when off.
    if outline_only && b.top < 0.75 && b.right < 0.75 && b.bottom < 0.75 && b.left < 0.75 {
        if let Some(fill) = entry.info.bg_color {
            let track_rgb = blend_over(fill, entry.eff_opacity, outer_bg);
            let ratio = contrast_ratio(track_rgb, outer_bg);
            if ratio < MIN_NON_TEXT_CONTRAST - 0.01 {
                out.push(LintFinding {
                    rule: LintRule::LowBorderOrIconContrast,
                    element: describe(ui, entry.id, entry.bounds, &entry.path, &entry.info),
                    message: format!(
                        "switch track contrast {ratio:.2}:1 < 3.0:1 (fill {}, bg {})",
                        fmt_rgb(track_rgb),
                        fmt_rgb(outer_bg)
                    ),
                    fix: "use a stronger track color (e.g. border_control) so the control reaches >= 3.0:1".into(),
                });
            }
        }
        return;
    }
    if !outline_only {
        // Buttons and text fields already recognizable by fill, shadow, or visible
        // label/icon/leaf content do not need a heavy 3:1 outline.
        if entry.info.has_shadow {
            return;
        }
        if let Some(fill) = entry.info.bg_color {
            let blended_fill = blend_over(fill, entry.eff_opacity, outer_bg);
            if contrast_ratio(blended_fill, outer_bg) >= 1.04 {
                return;
            }
        }
        if has_visible_content(ui, entry.id, entry.info.role) {
            return;
        }
    }
    let border_rgb = blend_over(color, entry.eff_opacity, outer_bg);
    let ratio = contrast_ratio(border_rgb, outer_bg);
    if ratio < MIN_NON_TEXT_CONTRAST - 0.01 {
        out.push(LintFinding {
            rule: LintRule::LowBorderOrIconContrast,
            element: describe(ui, entry.id, entry.bounds, &entry.path, &entry.info),
            message: format!(
                "control border contrast {ratio:.2}:1 < 3.0:1 (border {}, bg {})",
                fmt_rgb(border_rgb),
                fmt_rgb(outer_bg)
            ),
            fix: "use a stronger border color token (e.g. border_strong) so the control edge reaches >= 3.0:1".into(),
        });
    }
}

fn has_visible_content(ui: &Ui, id: mara_ui::NodeId, role: Option<Role>) -> bool {
    let mut stack = ui.layout_children(id).to_vec();
    while let Some(child) = stack.pop() {
        let Some(info) = ui.inspect(child) else {
            continue;
        };
        if !info.is_visible || info.opacity < 0.1 {
            continue;
        }
        match info.kind {
            NodeKindInfo::Text => {
                if ui.node_text(child).is_some_and(|t| !t.trim().is_empty()) {
                    return true;
                }
            }
            NodeKindInfo::Path => return true,
            // Text inputs render their text/placeholder inside a custom leaf node.
            NodeKindInfo::Leaf if role == Some(Role::TextInput) => return true,
            _ => stack.extend_from_slice(ui.layout_children(child)),
        }
    }
    false
}

fn sample_mode_rgb(
    pixels: &Pixels,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    max_samples: usize,
) -> Option<([u8; 3], f32)> {
    sample_mode(pixels, x0, y0, x1, y1, max_samples, None)
}

/// [`sample_mode_rgb`] over the pixels that are not `skip`, if there are enough
/// of them to speak for a background.
fn sample_mode_except(
    pixels: &Pixels,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    max_samples: usize,
    skip: [u8; 3],
) -> Option<([u8; 3], f32)> {
    sample_mode(pixels, x0, y0, x1, y1, max_samples, Some(skip))
}

fn sample_mode(
    pixels: &Pixels,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    max_samples: usize,
    skip: Option<[u8; 3]>,
) -> Option<([u8; 3], f32)> {
    let w = (x1 - x0) as usize;
    let h = (y1 - y0) as usize;
    let total = w * h;
    if total == 0 {
        return None;
    }
    let stride = ((total as f32 / max_samples as f32).sqrt().ceil() as usize).max(1);
    let mut buckets: Buckets = HashMap::new();
    let (mut sampled, mut skipped) = (0usize, 0usize);
    let mut y = y0 as usize;
    while y < y1 as usize {
        let mut x = x0 as usize;
        while x < x1 as usize {
            let [r, g, b] = pixels.rgb_at(x as u32, y as u32);
            if skip.is_some_and(|c| [r, g, b].iter().zip(c).all(|(&a, c)| a.abs_diff(c) <= 6)) {
                skipped += 1;
                x += stride;
                continue;
            }
            let key = (r / 8, g / 8, b / 8);
            let entry = buckets.entry(key).or_insert((0, 0, 0, 0));
            entry.0 += u64::from(r);
            entry.1 += u64::from(g);
            entry.2 += u64::from(b);
            entry.3 += 1;
            sampled += 1;
            x += stride;
        }
        y += stride;
    }
    // A few stray pixels beside the icon's color are its antialiasing.
    if skipped > 0 && sampled * 8 < sampled + skipped {
        return None;
    }
    let (_, (sr, sg, sb, count)) = buckets.into_iter().max_by_key(|&(_, (_, _, _, c))| c)?;
    let c = count as u64;
    let mean = [(sr / c) as u8, (sg / c) as u8, (sb / c) as u8];
    let confidence = count as f32 / sampled.max(1) as f32;
    Some((mean, confidence))
}

fn sample_outside_ring(
    rect: mara_ui::Rect,
    clip: mara_ui::Rect,
    pixels: &Pixels,
    scale: f32,
) -> Option<[u8; 3]> {
    let visible = rect.intersect(clip)?;
    let x0 = (visible.x * scale).floor() as i32;
    let y0 = (visible.y * scale).floor() as i32;
    let x1 = (visible.right() * scale).ceil() as i32;
    let y1 = (visible.bottom() * scale).ceil() as i32;
    let w = pixels.width as i32;
    let h = pixels.height as i32;
    let mut buckets: Buckets = HashMap::new();
    let mut add = |px: i32, py: i32| {
        if px >= 0 && px < w && py >= 0 && py < h {
            let [r, g, b] = pixels.rgb_at(px as u32, py as u32);
            let e = buckets.entry((r / 8, g / 8, b / 8)).or_insert((0, 0, 0, 0));
            e.0 += u64::from(r);
            e.1 += u64::from(g);
            e.2 += u64::from(b);
            e.3 += 1;
        }
    };
    let step_x = ((x1 - x0) / 8).max(1);
    let step_y = ((y1 - y0) / 8).max(1);
    let mut px = x0;
    while px <= x1 {
        add(px, y0 - 2);
        add(px, y1 + 2);
        px += step_x;
    }
    let mut py = y0;
    while py <= y1 {
        add(x0 - 2, py);
        add(x1 + 2, py);
        py += step_y;
    }
    let (_, (sr, sg, sb, count)) = buckets.into_iter().max_by_key(|&(_, (_, _, _, c))| c)?;
    let c = count as u64;
    Some([(sr / c) as u8, (sg / c) as u8, (sb / c) as u8])
}

fn blend_over(fg: Color, eff_opacity: f32, bg: [u8; 3]) -> [u8; 3] {
    let a = (fg.a * eff_opacity).clamp(0.0, 1.0);
    let ch = |c: f32, b: u8| -> u8 {
        let f = (c.clamp(0.0, 1.0) * 255.0).round();
        (f * a + f32::from(b) * (1.0 - a)).round().clamp(0.0, 255.0) as u8
    };
    [ch(fg.r, bg[0]), ch(fg.g, bg[1]), ch(fg.b, bg[2])]
}

fn relative_luminance(rgb: [u8; 3]) -> f32 {
    let chan = |v: u8| -> f32 {
        let s = f32::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * chan(rgb[0]) + 0.7152 * chan(rgb[1]) + 0.0722 * chan(rgb[2])
}

pub(super) fn contrast_ratio(a: [u8; 3], b: [u8; 3]) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn fmt_rgb(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}
