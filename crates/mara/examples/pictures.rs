//! Showcases `picture`, `animated_picture`, `icon`, and `svg_icon`.
//!
//! Run with: `cargo run -p mara --example pictures`

use mara::prelude::*;
use mara::scene::ImageId;
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

const SVG_CAMERA: &str = r##"
<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
     stroke-linecap="round" stroke-linejoin="round">
  <rect x="2" y="6" width="20" height="14" rx="3" />
  <circle cx="12" cy="13" r="4" />
  <polyline points="8,6 9.5,3 14.5,3 16,6" />
</svg>
"##;

const SVG_BADGE: &str = r##"
<svg viewBox="0 0 24 24" fill="none" stroke="#38bdf8" stroke-width="2"
     stroke-linecap="round" stroke-linejoin="round">
  <polygon points="12,2 21,7 21,17 12,22 3,17 3,7" fill="#0ea5e922" />
  <line x1="8" y1="12" x2="11" y2="15" />
  <line x1="11" y1="15" x2="16" y2="9" />
</svg>
"##;

fn make_gradient_png(w: u32, h: u32, c0: [u8; 3], c1: [u8; 3]) -> Arc<[u8]> {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        let ty = y as f32 / (h.saturating_sub(1).max(1)) as f32;
        for x in 0..w {
            let tx = x as f32 / (w.saturating_sub(1).max(1)) as f32;
            let t = (tx * 0.65 + ty * 0.35).clamp(0.0, 1.0);
            let stripe = if ((x / 16) + (y / 16)) % 2 == 0 {
                12i16
            } else {
                -12i16
            };
            for ch in 0..3 {
                let v = f32::from(c0[ch]) * (1.0 - t) + f32::from(c1[ch]) * t;
                rgb.push((v as i16 + stripe).clamp(0, 255) as u8);
            }
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("png header");
        writer.write_image_data(&rgb).expect("png data");
    }
    out.into()
}

fn make_demo_gif(w: u16, h: u16) -> Arc<[u8]> {
    let palette = [
        15, 23, 42, // bg slate
        56, 189, 248, // cyan
        244, 114, 182, // pink
        250, 204, 21, // amber
    ];
    let mut out = Vec::new();
    {
        let mut enc = gif::Encoder::new(&mut out, w, h, &palette).expect("gif header");
        enc.set_repeat(gif::Repeat::Infinite).expect("gif repeat");
        for f in 0..6u16 {
            let mut idx = vec![0u8; usize::from(w) * usize::from(h)];
            let cx = 14 + f * 12;
            let cy = h / 2;
            let color = (1 + (f % 3)) as u8;
            for y in 0..h {
                for x in 0..w {
                    let dx = i32::from(x) - i32::from(cx);
                    let dy = i32::from(y) - i32::from(cy);
                    if dx * dx + dy * dy <= 14 * 14 {
                        idx[usize::from(y) * usize::from(w) + usize::from(x)] = color;
                    }
                }
            }
            let frame = gif::Frame {
                delay: 14,
                dispose: gif::DisposalMethod::Background,
                width: w,
                height: h,
                buffer: Cow::Owned(idx),
                ..gif::Frame::default()
            };
            enc.write_frame(&frame).expect("gif frame");
        }
    }
    out.into()
}

fn tiny_preview(c0: [u8; 3], c1: [u8; 3]) -> Image {
    let mut pixels = Vec::with_capacity(4 * 3);
    for y in 0..3 {
        for x in 0..4 {
            let t = (x as f32 / 3.0) * 0.65 + (y as f32 / 2.0) * 0.35;
            let r = (f32::from(c0[0]) * (1.0 - t) + f32::from(c1[0]) * t) as u8;
            let g = (f32::from(c0[1]) * (1.0 - t) + f32::from(c1[1]) * t) as u8;
            let b = (f32::from(c0[2]) * (1.0 - t) + f32::from(c1[2]) * t) as u8;
            pixels.push(0xFF00_0000 | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b));
        }
    }
    Image::new(ImageId(9001), (4, 3), 1, pixels).with_opaque(true)
}

fn tile_label(title: &'static str, body: impl IntoElement) -> Element {
    column()
        .gap(6.0)
        .child(body)
        .child(text(title).font_size(12.0).color(Color::hex(0x94a3b8)))
}

fn view(cx: Scope) -> Element {
    provide_image_cache(cx, 8 * 1024 * 1024);

    let landscape = make_gradient_png(320, 180, [14, 165, 233], [99, 102, 241]);
    let sunset = make_gradient_png(240, 240, [249, 115, 22], [236, 72, 153]);
    let forest = make_gradient_png(220, 140, [16, 185, 129], [5, 150, 105]);
    let demo_gif = make_demo_gif(96, 64);

    let fit_cards = row()
        .gap(16.0)
        .child(tile_label(
            "Cover + rounded",
            picture(Arc::clone(&landscape))
                .fit(ObjectFit::Cover)
                .position(ObjectPosition::CENTER)
                .width(160.0)
                .height(120.0)
                .radius(14.0)
                .placeholder_color(Color::hex(0x1e293b))
                .alt("Blue-violet gradient cover"),
        ))
        .child(tile_label(
            "Contain + bottom",
            picture(Arc::clone(&landscape))
                .fit(ObjectFit::Contain)
                .position(ObjectPosition::BOTTOM)
                .width(160.0)
                .height(120.0)
                .radius(14.0)
                .bg(Color::hex(0x1e293b))
                .border(1.0, Color::hex(0x334155))
                .alt("Blue-violet gradient contain"),
        ))
        .child(tile_label(
            "Preview + fade-in",
            picture(Arc::clone(&sunset))
                .fit(ObjectFit::Cover)
                .width(160.0)
                .height(120.0)
                .radius(14.0)
                .preview(tiny_preview([249, 115, 22], [236, 72, 153]))
                .fade_in(Duration::from_millis(240))
                .alt("Sunset gradient with blurred preview"),
        ))
        .child(tile_label(
            "Error fallback",
            picture(b"not valid image bytes".as_slice())
                .width(160.0)
                .height(120.0)
                .radius(14.0)
                .bg(Color::hex(0x3b1d2a))
                .border(1.0, Color::hex(0xf43f5e))
                .error(|_| {
                    column()
                        .full()
                        .center()
                        .gap(4.0)
                        .child(icon(icons::CLOSE).size(20.0).color(Color::hex(0xfda4af)))
                        .child(
                            text("Failed to load")
                                .font_size(12.0)
                                .color(Color::hex(0xfecdd3)),
                        )
                })
                .alt("Broken image"),
        ));

    let bottom_row = row()
        .gap(20.0)
        .align(Align::Start)
        .child(tile_label(
            "Animated GIF (Wakeup::At)",
            animated_picture(Arc::clone(&demo_gif))
                .fit(ObjectFit::Contain)
                .width(220.0)
                .height(130.0)
                .radius(14.0)
                .bg(Color::hex(0x0f172a))
                .border(1.0, Color::hex(0x334155))
                .alt("Bouncing circle GIF"),
        ))
        .child(tile_label(
            "ScaleDown + Forest",
            picture(Arc::clone(&forest))
                .fit(ObjectFit::ScaleDown)
                .width(220.0)
                .height(130.0)
                .radius(14.0)
                .bg(Color::hex(0x1e293b))
                .border(1.0, Color::hex(0x334155))
                .alt("Forest gradient"),
        ))
        .child(
            column()
                .gap(10.0)
                .child(
                    text("Simple SVG Icons")
                        .font_size(14.0)
                        .font_weight(weight::SEMIBOLD)
                        .color(Color::WHITE),
                )
                .child(
                    row()
                        .gap(16.0)
                        .align(Align::Center)
                        .padding(14.0)
                        .radius(12.0)
                        .bg(Color::hex(0x1e293b))
                        .border(1.0, Color::hex(0x334155))
                        .child(svg_icon(SVG_CAMERA).size(32.0).color(Color::hex(0x38bdf8)))
                        .child(svg_icon(SVG_BADGE).size(32.0))
                        .child(icon(icons::SEARCH).size(26.0).color(Color::hex(0xa78bfa)))
                        .child(icon(icons::CHECK).size(26.0).color(Color::hex(0x34d399)))
                        .child(icon(icons::PLUS).size(26.0).color(Color::hex(0xfbbf24))),
                ),
        );

    column()
        .full()
        .padding(28.0)
        .gap(22.0)
        .bg(Color::hex(0x0b1220))
        .color(Color::WHITE)
        .child(
            row()
                .align(Align::Center)
                .gap(10.0)
                .child(svg_icon(SVG_CAMERA).size(24.0).color(Color::hex(0x38bdf8)))
                .child(
                    text("Mara Picture Gallery")
                        .font_size(22.0)
                        .font_weight(weight::BOLD),
                ),
        )
        .child(fit_cards)
        .child(bottom_row)
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Mara Pictures").size(800.0, 440.0), view)
        .run()
}
