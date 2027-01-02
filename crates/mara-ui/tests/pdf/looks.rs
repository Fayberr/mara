//! Pages as Ghostscript draws them against the same view as Mara draws it. Without
//! Ghostscript these tests say so and check nothing.

use super::{fonts, paper};
use mara_ui::export;
use mara_ui::prelude::*;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

pub const SCALE: f32 = 2.0;
const SIZE: (f32, f32) = (160.0, 120.0);

/// Red, green and blue of each pixel.
pub struct Picture {
    pub width: usize,
    height: usize,
    pub data: Vec<[u8; 3]>,
}

fn ghostscript(file: &[u8]) -> Option<Picture> {
    ghostscript_page(file, 1)
}

pub fn ghostscript_page(file: &[u8], page: usize) -> Option<Picture> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("mara-pdf-{}-{n}.pdf", std::process::id()));
    std::fs::write(&path, file).expect("temporary file");
    let output = Command::new("gs")
        .args(["-q", "-dNOPAUSE", "-dBATCH", "-dSAFER", "-sDEVICE=ppmraw"])
        .args([
            "-dTextAlphaBits=4",
            "-dGraphicsAlphaBits=4",
            "-dPDFSTOPONERROR",
        ])
        .arg(format!("-r{}", 96.0 * SCALE))
        .arg(format!("-dFirstPage={page}"))
        .arg(format!("-dLastPage={page}"))
        .arg("-sOutputFile=-")
        .arg(&path)
        .output();
    std::fs::remove_file(&path).expect("temporary file");
    let Ok(output) = output else {
        eprintln!("skipped: no Ghostscript");
        return None;
    };
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success() && errors.is_empty(), "{errors}");
    // "P6", a remark, the size and the largest value, then the pixels.
    let (mut numbers, mut at) = (Vec::new(), 2);
    while numbers.len() < 3 {
        let line = output.stdout[at..]
            .split(|&b| b == b'\n')
            .next()
            .expect("line");
        at += line.len() + 1;
        let line = std::str::from_utf8(line).expect("header");
        if !line.starts_with('#') {
            numbers.extend(
                line.split_ascii_whitespace()
                    .filter_map(|n| n.parse::<usize>().ok()),
            );
        }
    }
    let (data, _) = output.stdout[at..].as_chunks::<3>();
    Some(Picture {
        width: numbers[0],
        height: numbers[1],
        data: data.to_vec(),
    })
}

fn mara(view: fn() -> Element, size: (f32, f32)) -> Picture {
    let image = export::element(
        |_| view(),
        UiConfig {
            size: Size::new(size.0, size.1),
            scale: SCALE,
            ..fonts()
        },
    )
    .expect("picture");
    Picture {
        width: image.size.0 as usize,
        height: image.size.1 as usize,
        data: image
            .pixels
            .iter()
            .map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect(),
    }
}

/// Writes pictures side by side, Mara's own first.
fn save(folder: &std::path::Path, name: &str, pictures: &[&Picture]) {
    let height = pictures.iter().map(|p| p.height).min().unwrap_or(0);
    let width: usize = pictures.iter().map(|p| p.width).sum();
    let mut data = Vec::new();
    for y in 0..height {
        for p in pictures {
            data.extend(p.data[y * p.width..][..p.width].as_flattened());
        }
    }
    let file = std::fs::File::create(folder.join(name).with_extension("png")).expect("file");
    let mut encoder = png::Encoder::new(file, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().expect("header");
    writer.write_image_data(&data).expect("pixels");
}

/// How far two pictures are apart: on average, and the most among squares of eight pixels,
/// in which edges that are smoothed in another way weigh little.
fn distance(a: &Picture, b: &Picture) -> (f32, f32) {
    assert!(a.width.abs_diff(b.width) <= 1 && a.height.abs_diff(b.height) <= 1);
    let (width, height) = (a.width.min(b.width), a.height.min(b.height));
    let (mut sum, mut most, mut count) = (0.0_f32, 0.0_f32, 0.0_f32);
    for y in (0..height - 7).step_by(8) {
        for x in (0..width - 7).step_by(8) {
            for channel in 0..3 {
                let mean = |p: &Picture| {
                    let cells = (0..64).map(|n| p.data[(y + n / 8) * p.width + x + n % 8][channel]);
                    cells.map(f32::from).sum::<f32>() / 64.0
                };
                let apart = (mean(a) - mean(b)).abs();
                sum += apart;
                most = most.max(apart);
                count += 1.0;
            }
        }
    }
    (sum / count, most)
}

/// Ghostscript does not smooth edges of clips, and Mara fits text to pixels.
const ROUGH: f32 = 45.0;
const SMOOTH: f32 = 12.0;

/// A name, a view and how far it may be off anywhere.
type Case = (&'static str, fn() -> Element, f32);

fn compare(cases: &[Case]) {
    let mut wrong = Vec::new();
    for (name, view, allowed) in cases {
        let mut file = Vec::new();
        paper(SIZE.0, SIZE.1)
            .resolution(96.0 * SCALE)
            .write(&mut file, |flow| flow.add(view()))
            .expect("document");
        let Some(theirs) = ghostscript(&file) else {
            return;
        };
        let ours = mara(*view, SIZE);
        let (average, most) = distance(&ours, &theirs);
        if let Some(folder) = std::env::var_os("MARA_PDF_LOOKS") {
            let folder = std::path::PathBuf::from(folder);
            save(&folder, name, &[&ours, &theirs]);
            std::fs::write(folder.join(name).with_extension("pdf"), &file).expect("file");
        }
        println!("{name}: {average:.2} on average, {most:.1} at most");
        if most > *allowed || average > 2.0 {
            wrong.push(format!("{name}: {average:.2} {most:.1} > {allowed}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

const BLUE: Color = Color::hex(0x2563eb);
const PINK: Color = Color::hex(0xdb2777);
const GOLD: Color = Color::hex(0xf59e0b);

fn page(content: Element) -> Element {
    column()
        .width(SIZE.0)
        .height(SIZE.1)
        .padding(20.0)
        .child(content)
}

fn tile() -> Element {
    row().width(120.0).height(80.0)
}

/// The border is opaque and covers the corners of the children.
fn card() -> Element {
    let side = |a, b| {
        let half = |color| row().grow(1.0).bg(color);
        row().grow(1.0).child(half(a)).child(half(b))
    };
    column()
        .width(120.0)
        .height(80.0)
        .radius(20.0)
        .overflow(Overflow::Hidden)
        .bg(Color::WHITE)
        .border(4.0, BLUE)
        .shadow(Shadow::new(0.0, 4.0, 12.0, Color::BLACK.with_alpha(0.5)))
        .child(side(GOLD, PINK))
        .child(side(PINK, GOLD))
}

#[test]
fn shapes_look_as_mara_draws_them() {
    compare(&[
        ("rounded box", || page(tile().radius(20.0).bg(BLUE)), SMOOTH),
        (
            "squircle",
            || page(tile().radius(30.0).smoothing(1.0).bg(PINK)),
            SMOOTH,
        ),
        (
            "translucent boxes",
            || {
                page(
                    stack()
                        .child(tile().bg(BLUE.with_alpha(0.5)))
                        .child(row().size(60.0).bg(GOLD.with_alpha(0.5))),
                )
            },
            SMOOTH,
        ),
        (
            "border",
            || page(tile().radius(16.0).border(6.0, BLUE)),
            SMOOTH,
        ),
        (
            "sides",
            || {
                page(
                    tile()
                        .radius(16.0)
                        .border_width((4.0, 12.0, 8.0, 16.0))
                        .border_color([GOLD, BLUE, PINK, Color::BLACK]),
                )
            },
            ROUGH,
        ),
        (
            "one side",
            || page(tile().radius(10.0).border_left(6.0, PINK)),
            SMOOTH,
        ),
        (
            "dashes",
            || {
                page(
                    tile()
                        .radius(12.0)
                        .border(4.0, BLUE)
                        .border_style(BorderStyle::Dashed),
                )
            },
            SMOOTH,
        ),
        (
            "sharp dashes",
            || {
                page(
                    tile()
                        .border_width((8.0, 4.0, 8.0, 12.0))
                        .border_color(BLUE.with_alpha(0.5))
                        .border_style(BorderStyle::Dashed),
                )
            },
            SMOOTH,
        ),
        (
            "dots",
            || page(tile().border(6.0, PINK).border_style(BorderStyle::Dotted)),
            SMOOTH,
        ),
        (
            "turned",
            || page(tile().rotate(12.0).bg(GOLD).border(3.0, BLUE)),
            ROUGH,
        ),
        (
            "drawing",
            || {
                page(
                    canvas(|p, _| {
                        let path = Path::from_svg("M5 5 C60 90 60 -20 115 75 L60 60 Z");
                        let path = path.expect("path");
                        let mut stroke = Stroke::new(5.0);
                        stroke.join = LineJoin::Round;
                        stroke.cap = LineCap::Round;
                        stroke.dashes = [14.0, 9.0].into();
                        stroke.dash_offset = -5.0;
                        p.fill_path(path.clone(), GOLD);
                        p.stroke(path, stroke, linear_gradient(90.0, [BLUE, PINK]));
                    })
                    .width(120.0)
                    .height(80.0),
                )
            },
            ROUGH,
        ),
    ]);
}

#[test]
fn gradients_and_pictures_look_as_mara_draws_them() {
    compare(&[
        (
            "linear",
            || {
                page(tile().bg(linear_gradient(
                    SMOOTH,
                    [(0.1, BLUE), (0.5, GOLD), (0.5, PINK), (0.8, Color::WHITE)],
                )))
            },
            SMOOTH,
        ),
        (
            "oklch",
            || page(tile().bg(linear_gradient(90.0, [BLUE, GOLD]).oklch())),
            SMOOTH,
        ),
        (
            "fading",
            || page(tile().bg(linear_gradient(90.0, [BLUE, PINK.with_alpha(0.0)]))),
            SMOOTH,
        ),
        (
            "repeating",
            || {
                page(tile().bg(
                    linear_gradient(60.0, [(px(0.0), BLUE), (px(20.0), Color::WHITE)]).repeat(),
                ))
            },
            SMOOTH,
        ),
        (
            "radial",
            || page(tile().radius(20.0).bg(radial_gradient([GOLD, PINK, BLUE]))),
            ROUGH,
        ),
        (
            "conic",
            || {
                page(
                    tile()
                        .radius(20.0)
                        .bg(conic_gradient(40.0, [GOLD, PINK, BLUE, GOLD])),
                )
            },
            ROUGH,
        ),
        (
            "image",
            || {
                let pixels: Vec<u8> = (0..30 * 20)
                    .flat_map(|n| {
                        [
                            (n % 30 * 8) as u8,
                            (n / 30 * 12) as u8,
                            90,
                            255 - (n % 30 * 6) as u8,
                        ]
                    })
                    .collect();
                let image = Image::from_straight_rgba8(30, 20, &pixels).expect("image");
                page(mara_ui::image(image).width(120.0).height(80.0).radius(14.0))
            },
            ROUGH,
        ),
    ]);
}

#[test]
fn effects_look_as_mara_draws_them() {
    compare(&[
        (
            "shadow",
            || {
                page(tile().radius(10.0).bg(Color::WHITE).shadow(Shadow::new(
                    SMOOTH,
                    SMOOTH,
                    SMOOTH,
                    Color::BLACK.with_alpha(0.5),
                )))
            },
            SMOOTH,
        ),
        ("card", || page(card()), SMOOTH),
        (
            "shadow of a translucent box",
            || {
                page(
                    tile()
                        .radius(10.0)
                        .bg(BLUE.with_alpha(0.2))
                        .shadow(Shadow::new(4.0, 5.0, 12.0, Color::BLACK.with_alpha(0.5))),
                )
            },
            SMOOTH,
        ),
        (
            "sharp shadows",
            || {
                page(
                    tile()
                        .radius(10.0)
                        .bg(GOLD.with_alpha(0.3))
                        .shadow(Shadow::new(8.0, 8.0, 0.0, BLUE)),
                )
            },
            ROUGH,
        ),
        (
            "inner shadow",
            || {
                page(
                    tile()
                        .radius(10.0)
                        .bg(GOLD)
                        .shadow(Shadow::new(0.0, 4.0, 12.0, Color::BLACK).inset()),
                )
            },
            SMOOTH,
        ),
        (
            "group",
            || {
                page(
                    stack()
                        .opacity(0.5)
                        .child(tile().bg(BLUE))
                        .child(row().size(50.0).bg(PINK)),
                )
            },
            SMOOTH,
        ),
        (
            "blend",
            || {
                page(
                    stack()
                        .child(tile().bg(Color::hex(0x67e8f9)))
                        .child(row().size(50.0).bg(GOLD).blend(BlendMode::Difference)),
                )
            },
            SMOOTH,
        ),
        (
            "blend with the paper",
            || page(tile().bg(GOLD).blend(BlendMode::Difference)),
            SMOOTH,
        ),
        (
            "mask",
            || {
                page(
                    tile()
                        .bg(BLUE)
                        .mask(linear_gradient(90.0, [Color::BLACK, Color::TRANSPARENT])),
                )
            },
            SMOOTH,
        ),
        (
            "blur",
            || page(tile().bg(PINK).filter(Filter::Blur(6.0))),
            SMOOTH,
        ),
        (
            "backdrop",
            || {
                page(
                    stack()
                        .child(tile().bg(linear_gradient(90.0, [(0.5, BLUE), (0.5, GOLD)])))
                        .child(
                            row()
                                .width(80.0)
                                .height(40.0)
                                .absolute()
                                .left(20.0)
                                .top(20.0)
                                .radius(12.0)
                                .backdrop_blur(6.0),
                        ),
                )
            },
            SMOOTH,
        ),
        (
            "backdrop in a group",
            || {
                page(
                    stack()
                        .opacity(0.6)
                        .child(tile().bg(linear_gradient(90.0, [(0.5, BLUE), (0.5, GOLD)])))
                        .child(
                            row()
                                .width(80.0)
                                .height(40.0)
                                .absolute()
                                .left(20.0)
                                .top(20.0)
                                .backdrop_blur(6.0),
                        ),
                )
            },
            SMOOTH,
        ),
        (
            "cut out",
            || {
                page(
                    stack()
                        .isolate(true)
                        .child(tile().bg(BLUE))
                        .child(row().size(50.0).bg(Color::BLACK).blend(BlendMode::Erase)),
                )
            },
            SMOOTH,
        ),
        (
            "in space",
            || {
                page(
                    tile()
                        .radius(10.0)
                        .perspective(240.0)
                        .rotate_y(40.0)
                        .bg(GOLD),
                )
            },
            SMOOTH,
        ),
    ]);
}

#[test]
fn a_card_higher_than_a_page_goes_on_on_the_next_one() {
    const HEIGHT: f32 = 100.0;
    fn long_card() -> Element {
        let part = |color| row().height(HEIGHT - 4.0).shrink(0.0).bg(color);
        row().padding((0.0, 20.0)).child(
            column()
                .width(120.0)
                .radius(20.0)
                .overflow(Overflow::Hidden)
                .bg(Color::WHITE)
                .border(4.0, BLUE)
                .shadow(Shadow::new(0.0, 4.0, 12.0, Color::BLACK.with_alpha(0.5)))
                .child(part(GOLD))
                .child(part(PINK)),
        )
    }
    let mut file = Vec::new();
    let summary = paper(SIZE.0, HEIGHT)
        .resolution(96.0 * SCALE)
        .write(&mut file, |flow| flow.add(long_card()))
        .expect("document");
    assert_eq!(summary.pages, 2);
    let mut whole = mara(long_card, (SIZE.0, HEIGHT * 2.0));
    let rest = whole.data.split_off(whole.data.len() / 2);
    whole.height /= 2;
    let second = Picture {
        data: rest,
        ..whole
    };
    for (n, ours) in [whole, second].iter().enumerate() {
        let Some(theirs) = ghostscript_page(&file, n + 1) else {
            return;
        };
        if let Some(folder) = std::env::var_os("MARA_PDF_LOOKS") {
            save(folder.as_ref(), &format!("cut {}", n + 1), &[ours, &theirs]);
        }
        let (average, most) = distance(ours, &theirs);
        println!("page {}: {average:.2} on average, {most:.1} at most", n + 1);
        assert!(
            average < 2.0 && most < SMOOTH,
            "{}: {average} {most}",
            n + 1
        );
    }
}

#[test]
fn text_looks_as_mara_draws_it() {
    compare(&[
        (
            "text",
            || page(text("Hamburgefonstiv and some more words").font_size(18.0)),
            ROUGH,
        ),
        ("large", || page(text("Rag").font_size(54.0)), ROUGH),
        (
            "arabic",
            || page(text("السلام عليكم").font_size(26.0)),
            ROUGH,
        ),
        (
            "emoji",
            || page(text("❤\u{fe0f} 👍🏽").font_size(44.0)),
            ROUGH,
        ),
        (
            "made up bold and slant",
            || page(text("Rag").font_size(50.0).bold().italic(true)),
            ROUGH,
        ),
        (
            "filled",
            || {
                page(
                    text("Rag")
                        .font_size(54.0)
                        .text_fill(linear_gradient(90.0, [BLUE, GOLD])),
                )
            },
            ROUGH,
        ),
        (
            "filled with a picture",
            || {
                page(
                    text("Rag")
                        .font_size(54.0)
                        .text_fill(conic_gradient(0.0, [BLUE, GOLD, BLUE])),
                )
            },
            ROUGH,
        ),
        (
            "turned",
            || page(text("Rag").font_size(48.0).rotate(20.0)),
            ROUGH,
        ),
    ]);
}

#[test]
fn a_photo_kept_as_its_file_is_the_right_way_up() {
    for name in ["images-tile.jpg", "images-turned.jpg"] {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../mara-visuals/assets/");
        let bytes = std::fs::read(format!("{folder}{name}")).expect("photo");
        let decoded = mara_media::decode_bytes(&bytes, &mara_media::DecodeOptions::new());
        let image = decoded.expect("photo").image;
        let page = |keep: bool| {
            let mut file = Vec::new();
            paper(SIZE.0, SIZE.1)
                .write(&mut file, |flow| {
                    if keep {
                        flow.original(&image, bytes.clone());
                    }
                    flow.add(mara_ui::image(image.clone()).width(SIZE.0).height(SIZE.1))
                })
                .expect("document");
            assert_eq!(file.windows(9).any(|w| w == b"DCTDecode"), keep);
            ghostscript(&file)
        };
        let (Some(kept), Some(pixels)) = (page(true), page(false)) else {
            return;
        };
        let (average, most) = distance(&kept, &pixels);
        println!("{name}: {average:.2} on average, {most:.1} at most");
        assert!(average < 2.0 && most < 12.0, "{name}: {average} {most}");
    }
}
