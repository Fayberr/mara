//! Reusable Keywell visual components built strictly on Mara's public API.

use crate::model::{password_strength, totp_code};
use crate::state::{CopiedField, VaultState};
use crate::theme::{badge_colors, digit_color, mono_font, symbol_color, warning_color};
use mara::prelude::*;
use mara::scene::{Op, Path as ScenePath, PathOp, PathPaint, Scene};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Formats a count with thousands separators (`2000` -> `"2,000"`).
pub fn fmt_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

/// Small filled SVG icon on a 16x16 grid, inheriting text color.
pub fn icon(data: &'static str, size: f32) -> Element {
    svg_path(data)
        .view_box(0.0, 0.0, 16.0, 16.0)
        .size(size)
        .shrink(0.0)
}

/// Rounded-square colored initials badge.
pub fn initials_badge(initials: String, hue: f32, size: f32) -> Element {
    let theme = use_theme();
    let radius = (size * 0.28).round();
    let font = (size * 0.36).round();
    row()
        .size(size)
        .shrink(0.0)
        .center()
        .radius(radius)
        .bg_rx(move || theme.with(|t| badge_colors(t, hue).0))
        .color_rx(move || theme.with(|t| badge_colors(t, hue).1))
        .font_size(font)
        .font_weight(weight::SEMIBOLD)
        .child(text(initials).text_wrap(false))
}

/// Small uppercase section label.
pub fn section_label(label: &'static str) -> Element {
    let theme = use_theme();
    text(label)
        .font_size(11.0)
        .font_weight(weight::SEMIBOLD)
        .letter_spacing(0.5)
        .color_rx(move || theme.with(|t| t.colors.text_muted))
}

fn password_runs(password: &str, theme: Signal<Theme>) -> Vec<mara::ui::TextRun> {
    let mut runs = Vec::new();
    let mut buf = String::new();
    let mut current_kind = 0u8;

    let flush = |runs: &mut Vec<mara::ui::TextRun>, buf: &mut String, kind: u8| {
        if buf.is_empty() {
            return;
        }
        let s = std::mem::take(buf);
        let run = span(s).color_rx(move || {
            theme.with(|t| match kind {
                1 => digit_color(t),
                2 => symbol_color(t),
                _ => t.colors.text,
            })
        });
        runs.push(run);
    };

    for ch in password.chars() {
        let kind = if ch.is_ascii_digit() {
            1
        } else if ch.is_ascii_alphabetic() {
            0
        } else {
            2
        };
        if kind != current_kind {
            flush(&mut runs, &mut buf, current_kind);
            current_kind = kind;
        }
        buf.push(ch);
    }
    flush(&mut runs, &mut buf, current_kind);
    runs
}

/// Renders a password with monospace typography and theme-reactive colored digits/symbols.
pub fn highlighted_password(password: String, font_size: f32, theme: Signal<Theme>) -> Element {
    rich_text(password_runs(&password, theme))
        .font_family(mono_font())
        .font_size(font_size)
        .line_height(1.35)
        .selectable()
}

/// Reactive variant of [`highlighted_password`] that keeps theme switches in place.
pub fn highlighted_password_rx(
    password: impl Fn() -> String + 'static,
    font_size: f32,
    theme: Signal<Theme>,
) -> Element {
    rich_text_rx(move || password_runs(&password(), theme))
        .font_family(mono_font())
        .font_size(font_size)
        .line_height(1.35)
        .selectable()
}

/// Four-segment password strength indicator with label and entropy bits.
pub fn strength_meter(password: &str) -> Element {
    let theme = use_theme();
    let strength = password_strength(password);
    let level = strength.level;
    let color_for = move |t: &Theme| match level {
        1 => t.colors.danger,
        2 => warning_color(t),
        3 => t.colors.accent,
        _ => t.colors.success,
    };
    let text_color_for = move |t: &Theme| match level {
        1 => t.colors.danger_text,
        2 => warning_color(t),
        3 => t.colors.accent_text,
        _ => t.colors.success_text,
    };

    row()
        .gap(8.0)
        .align(Align::Center)
        .child(row().gap(3.0).grow(1.0).children((1..=4).map(move |seg| {
            column()
                .grow(1.0)
                .basis(0.0)
                .height(4.0)
                .rounded_full()
                .bg_rx(move || {
                    theme.with(|t| {
                        if seg <= level {
                            color_for(t)
                        } else {
                            t.colors.sunken
                        }
                    })
                })
        })))
        .child(
            text(format!(
                "{} ({} bits)",
                strength.label, strength.entropy_bits
            ))
            .font_size(11.5)
            .font_weight(weight::MEDIUM)
            .text_wrap(false)
            .color_rx(move || theme.with(text_color_for)),
        )
}

/// Whether `field` is currently displaying the "Copied" confirmation badge.
pub fn is_copied(state: VaultState, field: CopiedField) -> bool {
    state.copied.get().is_some_and(|(f, _)| f == field)
}

/// Circular countdown ring for a 30-second one-time code.
///
/// Uses `LeafCx::wake_at` to wake once per second boundary rather than spinning
/// at 60 Hz.
struct TotpRingLeaf {
    secret: String,
    size: f32,
    theme: Signal<Theme>,
    anchor_instant: Option<Instant>,
    anchor_epoch: u64,
    remaining_out: Signal<u64>,
    code_out: Signal<String>,
}

impl Leaf for TotpRingLeaf {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::new(self.size, self.size)
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
        let anchor = *self.anchor_instant.get_or_insert(cx.now);
        let elapsed = cx.now.saturating_duration_since(anchor);
        let epoch_secs = self.anchor_epoch.saturating_add(elapsed.as_secs());
        let (code, progress, remaining) = totp_code(&self.secret, epoch_secs);

        if self.remaining_out.get_untracked() != remaining {
            self.remaining_out.set(remaining);
        }
        if self.code_out.with_untracked(|c| c != &code) {
            self.code_out.set(code);
        }

        // Schedule the next repaint right at the next whole-second tick.
        let sub_nanos = elapsed.subsec_nanos();
        let wait_nanos = 1_000_000_000u32.saturating_sub(sub_nanos).max(16_000_000);
        cx.wake_at(cx.now + Duration::from_nanos(u64::from(wait_nanos)));

        let side = rect.width.min(rect.height);
        let stroke_w = (side * 0.11).max(2.0);
        let radius = (side - stroke_w) / 2.0;
        if radius <= 0.0 {
            return;
        }
        let center = rect.center();
        let (track, fg) = self.theme.with_untracked(|t| {
            let fg = if remaining <= 5 {
                t.colors.danger
            } else if remaining <= 10 {
                warning_color(t)
            } else {
                t.colors.accent
            };
            (t.colors.sunken, fg)
        });

        use std::f32::consts::{FRAC_PI_2, TAU};
        out.push(Op::Path(PathOp::new(
            arc_path(center, radius, 0.0, TAU),
            PathPaint::Stroke(Stroke::new(stroke_w)),
            track,
        )));
        let sweep = (progress * TAU).max(0.08);
        let mut stroke = Stroke::new(stroke_w);
        stroke.cap = LineCap::Round;
        out.push(Op::Path(PathOp::new(
            arc_path(center, radius, -FRAC_PI_2, sweep),
            PathPaint::Stroke(stroke),
            fg,
        )));
    }
}

fn arc_path(center: Point, radius: f32, from: f32, sweep: f32) -> ScenePath {
    let pieces = (sweep / std::f32::consts::FRAC_PI_2).ceil().max(1.0);
    let step = sweep / pieces;
    let reach = 4.0 / 3.0 * (step / 4.0).tan() * radius;
    let at = |angle: f32| {
        let (sin, cos) = angle.sin_cos();
        (
            Point::new(center.x + radius * cos, center.y + radius * sin),
            Point::new(-sin, cos),
        )
    };
    let mut path = ScenePath::new();
    path.move_to(at(from).0);
    for i in 0..pieces as u32 {
        let (a, ta) = at(from + step * i as f32);
        let (b, tb) = at(from + step * (i + 1) as f32);
        path.cubic_to(
            Point::new(a.x + ta.x * reach, a.y + ta.y * reach),
            Point::new(b.x - tb.x * reach, b.y - tb.y * reach),
            b,
        );
    }
    path
}

/// Complete TOTP display row with formatted 6-digit code, countdown ring, and copy button.
pub fn totp_row(cx: Scope, state: VaultState, secret: String) -> Element {
    let theme = state.theme;
    let anchor_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_700_000_000);
    let (init_code, _, init_rem) = totp_code(&secret, anchor_epoch);
    let code = cx.signal(init_code);
    let remaining = cx.signal(init_rem);

    let ring = leaf(
        TotpRingLeaf {
            secret,
            size: 28.0,
            theme,
            anchor_instant: None,
            anchor_epoch,
            remaining_out: remaining,
            code_out: code,
        },
        move || theme.with(|t| t.dark),
    )
    .size(28.0)
    .shrink(0.0);

    let copied_now = move || is_copied(state, CopiedField::Totp);
    row()
        .padding((10.0, 14.0))
        .gap(12.0)
        .align(Align::Center)
        .child(
            column()
                .grow(1.0)
                .gap(2.0)
                .child(section_label("ONE-TIME CODE"))
                .child(
                    text_rx(move || code.get())
                        .font_family(mono_font())
                        .font_size(18.0)
                        .font_weight(weight::SEMIBOLD)
                        .letter_spacing(1.5)
                        .test_id("totp-code"),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .align(Align::Center)
                .child(
                    text_rx(move || format!("{}s", remaining.get()))
                        .font_size(11.5)
                        .color_rx(move || {
                            let rem = remaining.get();
                            theme.with(|t| {
                                if rem <= 5 {
                                    t.colors.danger_text
                                } else {
                                    t.colors.text_muted
                                }
                            })
                        }),
                )
                .child(ring),
        )
        .child(
            icon_button(crate::icons::COPY, "Copy one-time code")
                .small()
                .test_id("copy-totp")
                .on_click_event(move |e| {
                    let clean = code.get_untracked().replace(' ', "");
                    state.copy(e, CopiedField::Totp, clean);
                }),
        )
        .child(show(copied_now, move |_| {
            badge("Copied").tone(Tone::Success)
        }))
}
