//! What a page can hold beyond text and boxes. What a PDF file cannot show as shapes becomes
//! a picture of only that part.

use mara::pdf::{Document, Error, Paper, Summary, mm};
use mara::prelude::*;
use std::io::Write;

const BLUE: Color = Color::hex(0x2563eb);
const PINK: Color = Color::hex(0xdb2777);
const GOLD: Color = Color::hex(0xf59e0b);

fn tile(name: &'static str, shape: impl IntoElement) -> Element {
    column()
        .gap(6.0)
        .align(Align::Center)
        .child(
            row()
                .width(130.0)
                .height(96.0)
                .align(Align::Center)
                .justify(Justify::Center)
                .child(shape),
        )
        .child(text(name).font_size(10.0).color(Color::hex(0x475569)))
}

fn plain() -> Element {
    row().width(110.0).height(76.0)
}

fn star() -> Path {
    Path::from_svg("M50 5 L61 39 H97 L68 60 L79 94 L50 73 L21 94 L32 60 L3 39 H39 Z")
        .expect("a valid path")
}

fn photo() -> Image {
    let (width, height) = (64_u32, 48_u32);
    let bytes: Vec<u8> = (0..width * height)
        .flat_map(|n| {
            let (x, y) = (n % width, n / width);
            let round = (x as f32 - 32.0).hypot(y as f32 - 24.0) < 20.0;
            [
                (x * 4) as u8,
                (y * 5) as u8,
                140,
                if round { 255 } else { 90 },
            ]
        })
        .collect();
    Image::from_straight_rgba8(width, height, &bytes).expect("as many pixels as the size says")
}

pub fn page() -> Element {
    let drawing = canvas(|p, _| {
        let mut dashes = Stroke::new(3.0);
        dashes.dashes = [9.0, 5.0].into();
        dashes.cap = LineCap::Round;
        p.fill_path(star(), GOLD);
        p.stroke(star(), dashes, PINK);
    })
    .size(100.0);
    let tiles = [
        tile(
            "Linear gradient, squircle",
            plain()
                .radius(24.0)
                .smoothing(1.0)
                .bg(linear_gradient(120.0, [BLUE, PINK])),
        ),
        tile(
            "Radial gradient that fades out",
            plain().bg(radial_gradient([PINK, PINK.with_alpha(0.0)])),
        ),
        tile(
            "Conic gradient",
            plain()
                .radius(38.0)
                .bg(conic_gradient(0.0, [BLUE, PINK, GOLD, BLUE])),
        ),
        tile(
            "Repeating gradient",
            plain().bg(linear_gradient(45.0, [(px(0.0), BLUE), (px(9.0), Color::WHITE)]).repeat()),
        ),
        tile(
            "Sides of a border",
            plain()
                .radius(14.0)
                .border_width((3.0, 8.0, 3.0, 8.0))
                .border_color([GOLD, BLUE, GOLD, BLUE]),
        ),
        tile(
            "Dashed border",
            plain()
                .radius(14.0)
                .border(3.0, BLUE)
                .border_style(BorderStyle::Dashed),
        ),
        tile(
            "Dotted border",
            plain().border(4.0, PINK).border_style(BorderStyle::Dotted),
        ),
        tile("Paths and dashes", drawing),
        tile(
            "Soft shadow",
            plain().radius(12.0).bg(Color::WHITE).shadow(Shadow::new(
                0.0,
                6.0,
                18.0,
                Color::BLACK.with_alpha(0.35),
            )),
        ),
        tile(
            "Inner shadow",
            plain()
                .radius(12.0)
                .bg(Color::hex(0xe2e8f0))
                .shadow(Shadow::new(0.0, 3.0, 10.0, Color::BLACK.with_alpha(0.5)).inset()),
        ),
        tile(
            "Group at half opacity",
            stack()
                .size(90.0)
                .opacity(0.5)
                .child(row().size(60.0).radius(30.0).bg(BLUE))
                .child(
                    row()
                        .size(60.0)
                        .radius(30.0)
                        .bg(PINK)
                        .absolute()
                        .left(30.0)
                        .top(28.0),
                ),
        ),
        tile(
            "Multiplied",
            stack()
                .size(90.0)
                .child(row().size(60.0).radius(30.0).bg(Color::hex(0x67e8f9)))
                .child(
                    row()
                        .size(60.0)
                        .radius(30.0)
                        .bg(Color::hex(0xfde047))
                        .blend(BlendMode::Multiply)
                        .absolute()
                        .left(30.0)
                        .top(28.0),
                ),
        ),
        tile(
            "Turned, with text",
            plain()
                .rotate(-8.0)
                .radius(8.0)
                .bg(BLUE)
                .color(Color::WHITE)
                .align(Align::Center)
                .justify(Justify::Center)
                .child(text("Sharp").font_size(22.0).bold()),
        ),
        tile(
            "Blurred",
            plain().radius(16.0).bg(PINK).filter(Filter::Blur(5.0)),
        ),
        tile(
            "Glass over text",
            stack()
                .width(110.0)
                .height(76.0)
                .child(text("Behind the glass there is a lot of text to read").font_size(13.0))
                .child(
                    row()
                        .absolute()
                        .left(20.0)
                        .top(14.0)
                        .width(76.0)
                        .height(44.0)
                        .radius(12.0)
                        .backdrop_blur(4.0)
                        .bg(Color::WHITE.with_alpha(0.4))
                        .border(1.0, BLUE)
                        .align(Align::Center)
                        .justify(Justify::Center)
                        .child(text("In front").bold()),
                ),
        ),
        tile(
            "In space",
            plain()
                .radius(10.0)
                .perspective(260.0)
                .rotate_y(40.0)
                .bg(linear_gradient(0.0, [GOLD, PINK])),
        ),
        tile(
            "Translucent picture",
            image(photo()).width(110.0).height(82.0),
        ),
        tile(
            "Faded by a mask",
            plain()
                .bg(BLUE)
                .mask(linear_gradient(90.0, [Color::BLACK, Color::TRANSPARENT])),
        ),
        tile(
            "Text filled and outlined",
            text("Mara")
                .font_size(40.0)
                .bold()
                .text_fill(linear_gradient(90.0, [BLUE, PINK]))
                .text_stroke(TextStroke::new(1.0, Color::hex(0x1e1b4b))),
        ),
        tile(
            "Cut by a path",
            row()
                .size(90.0)
                .bg(linear_gradient(180.0, [GOLD, PINK]))
                .clip(ClipShape::circle(pct(50.0))),
        ),
    ];
    grid().grid_columns(4).gap(18.0).children(tiles)
}

pub fn write(out: &mut dyn Write) -> Result<Summary, Error> {
    Document::new(Paper::A4)
        .margins(mm(18.0))
        .title("Shapes and effects")
        .language("en")
        .gap(20.0)
        .ui(super::fonts())
        .write(out, |flow| {
            flow.add(text("Shapes and effects").font_size(24.0).bold())?;
            flow.add(page())
        })
}
