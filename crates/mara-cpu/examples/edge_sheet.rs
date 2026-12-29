//! Draws the same edge specimens with Mara and as SVG for Chrome.

use mara_cpu::{CpuRenderer, Damage, Target};
use mara_scene::{
    BorderOp, FillRule, GlyphBitmap, GlyphKey, GlyphSource, LineCap, Op, Path, PathOp, PathPaint,
    RectOp, Scene, Shape, Stroke,
};
use mara_types::{Affine, Color, Point, Rect};
use std::fmt::Write as _;
use std::fs::File;
use std::path::PathBuf;

const WIDTH: u32 = 128;
const HEIGHT: u32 = 112;
const ICON: &str = "M 3 19 C 4 -1 16 -1 19 10 S 26 21 29 4 L 31 19 Z M 8 15 L 23 14 L 13 8 Z";
const LINES: [(f32, f32, f32, f32, f32); 3] = [
    (72.15, 8.67, 93.3, 10.1, 0.4),
    (72.15, 13.42, 93.3, 13.8, 1.15),
    (72.15, 22.53, 93.3, 16.8, 1.75),
];

struct NoGlyphs;
impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("supply the output directory")?,
    );
    let mut scene = Scene::new((WIDTH, HEIGHT), Color::WHITE);
    let mut svg = format!(
        "<style>body{{margin:0}}</style><svg xmlns='http://www.w3.org/2000/svg' width='{WIDTH}' height='{HEIGHT}'>"
    );
    for (row, scale, bg, ink, rim) in [
        (0.0, 1.0, 0xf3f4f6, 0x202527, 0xd7dbe0),
        (28.0, 1.0, 0x161b22, 0xebedf0, 0x818b98),
        (56.0, 1.25, 0xf3f4f6, 0x202527, 0xd7dbe0),
        (84.0, 1.25, 0x161b22, 0xebedf0, 0x818b98),
    ] {
        let scale_y = if scale > 1.0 { 1.1 } else { 1.0 };
        let m = Affine::new(scale, 0.0, 0.0, scale_y, 0.0, row);
        scene.push(Op::Rect(RectOp::new(
            Rect::new(0.0, row, WIDTH as f32, 28.0),
            Color::hex(bg),
        )));
        write!(
            svg,
            "<rect x='0' y='{row}' width='{WIDTH}' height='28' fill='#{bg:06x}'/><g transform='translate(0 {row}) scale({scale} {scale_y})'>"
        )?;
        let icon = Path::from_svg(ICON)?;
        let mut op = PathOp::new(icon, PathPaint::Fill(FillRule::EvenOdd), Color::hex(ink));
        op.transform = m * Affine::translate(4.0, 2.0);
        scene.push(Op::Path(op));
        write!(
            svg,
            "<path d='{ICON}' fill='#{ink:06x}' fill-rule='evenodd' transform='translate(4 2)'/>"
        )?;

        let (cx, cy, r, w) = (53.5, 13.3, 9.0, 1.2);
        let shape = Shape::rounded(Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r), r);
        let green = 0x22a466;
        let mut fill = RectOp::new(shape, Color::hex(green));
        fill.transform = m;
        scene.push(Op::Rect(fill));
        let mut border = BorderOp::new(shape, w, Color::hex(rim));
        border.transform = m;
        scene.push(Op::Border(border));
        let mid = r - w / 2.0;
        write!(
            svg,
            "<circle cx='{cx}' cy='{cy}' r='{mid}' fill='#{green:06x}' stroke='#{rim:06x}' stroke-width='{w}'/>"
        )?;

        for (x1, y1, x2, y2, width) in LINES {
            let mut line = Path::new();
            line.move_to(Point::new(x1, y1)).line_to(Point::new(x2, y2));
            let mut stroke = Stroke::new(width);
            stroke.cap = LineCap::Round;
            let mut op = PathOp::new(line, PathPaint::Stroke(stroke), Color::hex(ink));
            op.transform = m;
            scene.push(Op::Path(op));
            write!(
                svg,
                "<line x1='{x1}' y1='{y1}' x2='{x2}' y2='{y2}' stroke='#{ink:06x}' stroke-width='{width}' stroke-linecap='round'/>"
            )?;
        }
        svg.push_str("</g>");
    }
    svg.push_str("</svg>");
    std::fs::write(dir.join("edge-sheet.html"), svg)?;

    let mut pixels = vec![0; (WIDTH * HEIGHT) as usize];
    CpuRenderer::new().render(
        &scene,
        &Damage::Full,
        &mut NoGlyphs,
        &mut Target::new(&mut pixels, WIDTH, HEIGHT),
    );
    let mut encoder = png::Encoder::new(File::create(dir.join("mara.png"))?, WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgb);
    let rgb: Vec<u8> = pixels
        .into_iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, p as u8])
        .collect();
    encoder.write_header()?.write_image_data(&rgb)?;
    Ok(())
}
