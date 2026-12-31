//! Random scenes shaped like scrolling user interfaces, for the tests of both
//! renderers.

use mara_scene::*;
use mara_types::{Affine, Color, Insets, Point, Rect, Transform3d};
use std::sync::Arc;

/// Bitmaps that differ per glyph and per subpixel position, so a wrong row or
/// quarter shows.
pub struct Font;

impl GlyphSource for Font {
    fn rasterize(&mut self, key: &GlyphKey) -> Option<GlyphBitmap> {
        let (width, height) = (4 + key.glyph % 5, 7 + key.glyph % 4);
        let channels = if key.mode == GlyphMode::Lcd { 3 } else { 1 };
        let data = (0..width * height * channels)
            .map(|i| ((i * 37 + key.glyph * 91 + u32::from(key.subpixel_x) * 53) % 251) as u8)
            .collect();
        Some(GlyphBitmap {
            left: (key.glyph % 3) as i32 - 1,
            top: height as i32 - 2,
            width,
            height,
            format: if channels == 3 {
                GlyphFormat::Lcd
            } else {
                GlyphFormat::A8
            },
            data,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Rng(pub u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u32
    }

    pub fn below(&mut self, n: u32) -> u32 {
        self.next() % n.max(1)
    }

    pub fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent
    }

    fn color(&mut self) -> Color {
        Color::hex(self.next() & 0x00ff_ffff)
    }

    fn tint(&mut self) -> Color {
        self.color().with_alpha(0.25 + self.below(60) as f32 * 0.01)
    }
}

/// What stays the same over a sequence of frames.
#[derive(Clone, Copy)]
pub struct Look {
    pub seed: u64,
    pub scale: f32,
    pub faded: bool,
    pub gradient_panel: bool,
    pub rounded_list: bool,
    pub sticky: bool,
    pub glass: bool,
    pub nested: bool,
    pub translucent_panel: bool,
    pub fractional_glyphs: bool,
    /// A rounded background behind the list and a border over it.
    pub framed: bool,
    /// Rows in two sibling clips of the same shape, as raised rows are.
    pub split: bool,
    /// A second list that scrolls on its own, under a shorter first one.
    pub second: bool,
}

/// What changes from frame to frame.
#[derive(Clone, Copy)]
pub struct State {
    /// Scroll offsets in device pixels.
    pub scroll: i32,
    pub inner: i32,
    /// Sideways scroll of the outer list.
    pub across: i32,
    pub hover: u32,
    pub edited: u32,
    pub edition: u32,
    pub inserted: u32,
    pub header: u32,
    /// Scroll offset of the second list.
    pub below: i32,
}

impl Look {
    pub fn random(rng: &mut Rng, seed: u64) -> Self {
        Self {
            seed: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15),
            scale: [1.0, 1.25, 1.5][rng.below(3) as usize],
            faded: rng.chance(20),
            gradient_panel: rng.chance(10),
            rounded_list: rng.chance(40),
            sticky: rng.chance(40),
            glass: rng.chance(40),
            nested: rng.chance(70),
            translucent_panel: rng.chance(20),
            fractional_glyphs: rng.chance(15),
            framed: rng.chance(40),
            split: rng.chance(30),
            second: rng.chance(25),
        }
    }
}

impl State {
    pub fn at(scroll: i32) -> Self {
        Self {
            scroll,
            inner: 0,
            across: 0,
            hover: 1000,
            edited: 1000,
            edition: 0,
            inserted: 1000,
            header: 0,
            below: 0,
        }
    }

    /// One random change, mostly a scroll step.
    pub fn step(&mut self, rng: &mut Rng, look: &Look, frame: u32) {
        let first = (self.scroll as f32 / (36.0 * look.scale)) as u32;
        match rng.below(14) {
            0 => self.hover = first + rng.below(6),
            1 => (self.edited, self.edition) = (first + rng.below(6), frame),
            2 => self.inserted = first + rng.below(6),
            3 => self.header = frame,
            4 => self.inner += rng.below(30) as i32 - 10,
            5 => self.across = rng.below(3) as i32 * 7,
            6 => self.scroll = rng.below(900) as i32,
            7 => {}
            _ => {
                let step = 1 + rng.below(60) as i32;
                let step = if rng.chance(50) { step } else { -step };
                self.scroll = (self.scroll + step).max(0);
                if rng.chance(10) {
                    self.hover = first + rng.below(6);
                }
            }
        }
        // Alone, or in the same frame as the first list.
        if look.second && rng.chance(40) {
            self.below = (self.below + rng.below(50) as i32 - 20).max(0);
        }
    }
}

const W: f32 = 320.0;
const H: f32 = 260.0;

fn snapped(r: Rect, s: f32) -> Rect {
    Rect::from_ltrb(
        (r.x * s).round(),
        (r.y * s).round(),
        (r.right() * s).round(),
        (r.bottom() * s).round(),
    )
}

fn rect(s: &mut Scene, shape: impl Into<Shape>, brush: impl Into<Brush>) {
    s.push(Op::Rect(RectOp::new(shape, brush)));
}

fn gradient(r: Rect, a: Color, b: Color) -> Brush {
    Brush::Linear(Arc::new(LinearGradient::new(
        r.origin(),
        Point::new(r.right(), r.bottom()),
        [GradientStop::new(0.0, a), GradientStop::new(1.0, b)],
    )))
}

fn text(s: &mut Scene, rng: &mut Rng, look: &Look, x: f32, y: f32, color: Color) {
    let mut pen = x;
    let glyphs: Vec<Glyph> = (0..3 + rng.below(12))
        .map(|_| {
            let glyph = Glyph::new(rng.below(40), pen, y);
            pen += if look.fractional_glyphs {
                4.0 + rng.below(1000) as f32 / 300.0
            } else {
                4.0 + rng.below(12) as f32 * 0.25
            };
            glyph
        })
        .collect();
    s.push(Op::Glyphs(GlyphRun::new(
        FontId(1),
        11.0 * look.scale,
        color,
        glyphs,
    )));
}

fn picture(rng: &mut Rng) -> Image {
    let id = rng.below(4);
    let pixels: Vec<u32> = (0..64)
        .map(|i| 0xff00_0000 | (i * 0x0004_0711_u32.wrapping_mul(id + 1)) & 0x00ff_ffff)
        .collect();
    Image::new(ImageId(u64::from(id) + 10), (8, 8), 0, pixels)
}

/// One row of the list, `top` being its place in the unscrolled content.
fn row(s: &mut Scene, look: &Look, state: &State, index: u32, top: f32, left: f32) {
    let k = look.scale;
    let mut rng = Rng(look.seed ^ (u64::from(index).wrapping_mul(0x9e37_79b9_7f4a_7c15)) | 1);
    if index == state.edited {
        rng.0 ^= u64::from(state.edition).wrapping_mul(0x2545_f491_4f6c_dd1d);
    }
    let by = state.scroll as f32;
    let place = |r: Rect| snapped(r, k).translate(Point::new(-(state.across as f32), -by));
    let base = place(Rect::new(left + 6.0, top, W - 80.0, 34.0));
    if index == state.hover {
        rect(s, Shape::rounded(base, 6.0 * k), Color::hex(0x2c3142));
    } else if rng.chance(20) {
        rect(s, Shape::rounded(base, 6.0 * k), rng.tint());
    }
    let avatar = place(Rect::new(left + 10.0, top + 4.0, 24.0, 24.0));
    match rng.below(5) {
        0 => {
            let brush = gradient(avatar, rng.color(), rng.color());
            rect(s, Shape::rounded(avatar, 12.0 * k), brush);
        }
        1 => {
            let image = picture(&mut rng);
            let mut op = ImageOp::new(image, Shape::rounded(avatar, 12.0 * k));
            // Half of them cropped, as a picture that covers its box is.
            if rng.chance(50) {
                let [w, h] = [op.image.size.0, op.image.size.1].map(|v| v as f32);
                op.src = Some(Rect::new(w / 8.0, 0.0, w * 0.75, h));
            }
            s.push(Op::Image(op));
        }
        2 => {
            let mut shadow = ShadowOp::new(
                Shape::rounded(avatar, 7.0 * k),
                Color::BLACK.with_alpha(0.6),
                Point::new(0.0, 2.0 * k),
                6.0 * k,
            );
            shadow.spread = k;
            s.push(Op::Shadow(shadow));
            rect(s, Shape::rounded(avatar, 7.0 * k), rng.color());
        }
        3 => {
            let mut path = Path::new();
            path.move_to(Point::new(1.0, 14.0))
                .cubic_to(
                    Point::new(2.0, 0.0),
                    Point::new(14.0, 1.0),
                    Point::new(15.0, 9.0),
                )
                .quad_to(Point::new(9.0, 17.0), Point::new(1.0, 14.0))
                .close();
            let mut op = PathOp::new(
                Arc::new(path),
                PathPaint::Fill(FillRule::NonZero),
                rng.color(),
            );
            op.transform = Affine::new(1.3 * k, 0.0, 0.0, 1.3 * k, avatar.x, avatar.y);
            s.push(Op::Path(op));
        }
        _ => {
            rect(s, Shape::rounded(avatar, 12.0 * k), rng.color());
            let mut border = BorderOp::new(
                Shape::rounded(avatar, 12.0 * k),
                Insets::from(1.0),
                rng.color(),
            );
            if rng.chance(30) {
                border.style = BorderStyle::Dashed;
            }
            s.push(Op::Border(border));
        }
    }
    let at = place(Rect::new(left + 42.0, top + 13.0, 0.0, 0.0));
    let color = rng.color();
    let fraction = rng.below(4) as f32 * 0.25;
    text(s, &mut rng, look, at.x + fraction, at.y, color);
    let below = place(Rect::new(left + 42.0, top + 27.0, 0.0, 0.0));
    text(s, &mut rng, look, below.x, below.y, Color::hex(0x9aa4b8));
    if rng.chance(12) {
        let pill = place(Rect::new(left + 170.0, top + 3.0, 40.0, 14.0));
        let mut faded = Layer::new(pill);
        faded.opacity = 0.6;
        s.push_layer(faded);
        rect(s, Shape::rounded(pill, 7.0 * k), rng.color());
        text(s, &mut rng, look, pill.x + 3.0, pill.y + 9.0, Color::WHITE);
        s.pop_layer();
    }
    if rng.chance(8) {
        let tile = place(Rect::new(left + 200.0, top + 6.0, 22.0, 22.0));
        let mut op = RectOp::new(Shape::rounded(tile, 4.0 * k), rng.color());
        let center = tile.center();
        op.transform = Affine::translate(center.x, center.y)
            * Affine::rotate(0.3)
            * Affine::translate(-center.x, -center.y);
        s.push(Op::Rect(op));
    }
    if rng.chance(6) {
        // A code block scrolling sideways on its own.
        let block = place(Rect::new(left + 120.0, top + 2.0, 90.0, 30.0));
        let mut clip = Layer::new(block);
        clip.clip = Some(Clip::Shape(Shape::rounded(block, 5.0 * k)));
        rect(s, Shape::rounded(block, 5.0 * k), Color::hex(0x10131c));
        if look.nested {
            s.push_layer(clip);
            for line in 0..3 {
                let x = block.x + 3.0 - state.inner as f32;
                text(
                    s,
                    &mut rng,
                    look,
                    x,
                    block.y + 8.0 * k + 9.0 * k * line as f32,
                    Color::hex(0x7ee787),
                );
                rect(
                    s,
                    Rect::new(x + 40.0, block.y + 9.0 * k * line as f32, 9.0, 3.0),
                    rng.color(),
                );
            }
            s.pop_layer();
        }
    }
    rect(
        s,
        place(Rect::new(left + 42.0, top + 33.0, W - 130.0, 1.0)),
        Color::hex(0x333a4d),
    );
}

pub fn build(look: &Look, state: &State) -> Scene {
    let k = look.scale;
    let size = ((W * k).round() as u32, (H * k).round() as u32);
    let mut s = Scene::new(size, Color::hex(0x171a23));
    let window = snapped(Rect::new(0.0, 0.0, W, H), k);
    rect(
        &mut s,
        Rect::new(0.0, 0.0, 40.0 * k, window.height),
        Color::hex(0x0d0f15),
    );
    if look.faded {
        let mut group = Layer::new(window);
        group.opacity = 0.93;
        s.push_layer(group);
    }
    let panel = snapped(Rect::new(40.0, 0.0, W - 40.0, H), k);
    if look.gradient_panel {
        rect(
            &mut s,
            panel,
            gradient(panel, Color::hex(0x1b2030), Color::hex(0x251b30)),
        );
    } else {
        let color = Color::hex(0x1e2230);
        let color = if look.translucent_panel {
            color.with_alpha(0.8)
        } else {
            color
        };
        rect(&mut s, panel, color);
    }

    let tall = if look.second { 112.0 } else { H - 52.0 };
    let list = snapped(Rect::new(48.0, 30.0, W - 60.0, tall), k);
    let radius = if look.rounded_list { 12.0 * k } else { 0.0 };
    let mut clip = Layer::new(list);
    if radius > 0.0 {
        clip.clip = Some(Clip::Shape(Shape::rounded(list, radius)));
    }
    if look.framed {
        rect(
            &mut s,
            Shape::rounded(list, radius + k),
            Color::hex(0x20263a),
        );
    }
    s.push_layer(clip.clone());
    let first = ((state.scroll as f32 / (36.0 * k)) as u32).saturating_sub(1);
    for index in first..first + 9 {
        let mut top = 30.0 + index as f32 * 36.0;
        if index >= state.inserted {
            top += 36.0;
        }
        row(&mut s, look, state, index, top, 48.0);
    }
    if look.split {
        // Parts of the rows, painted after all of them in a clip of their own.
        s.pop_layer();
        s.push_layer(clip);
        for index in first..first + 9 {
            let top = 30.0 + index as f32 * 36.0;
            let tag = snapped(Rect::new(48.0, top, 5.0, 30.0), k)
                .translate(Point::new(0.0, -(state.scroll as f32)));
            let shade = 0x40_4040 + (index % 7) * 0x10_1010;
            rect(&mut s, tag, Color::hex(shade));
        }
    }
    if look.sticky {
        // Stays in place while the rows move under it.
        let bar = snapped(Rect::new(48.0, 30.0, W - 60.0, 18.0), k);
        rect(&mut s, bar, Color::hex(0x394060).with_alpha(0.92));
        let mut rng = Rng(look.seed | 3);
        text(
            &mut s,
            &mut rng,
            look,
            bar.x + 9.0,
            bar.y + 12.0 * k,
            Color::WHITE,
        );
    }
    s.pop_layer();
    if look.framed {
        let mut border = BorderOp::new(
            Shape::rounded(list, radius),
            Insets::from(1.0 + (look.seed % 3) as f32),
            Color::hex(0x8890b0),
        );
        if look.seed % 5 == 0 {
            border.style = BorderStyle::Dashed;
        }
        s.push(Op::Border(border));
    }

    if look.second {
        let area = snapped(Rect::new(48.0, 146.0, W - 60.0, 92.0), k);
        s.push_layer(Layer::new(area));
        let own = State {
            scroll: state.below,
            across: 0,
            ..*state
        };
        let first = ((state.below as f32 / (36.0 * k)) as u32).saturating_sub(1);
        for index in first..first + 5 {
            row(
                &mut s,
                look,
                &own,
                index + 40,
                146.0 + index as f32 * 36.0,
                48.0,
            );
        }
        s.pop_layer();
    }

    // The scrollbar, above the list.
    let thumb = Rect::new(
        list.right() - 9.0,
        list.y + 4.0 + (state.scroll as f32 * 0.2).round() % 90.0,
        5.0,
        30.0 * k,
    );
    rect(
        &mut s,
        Shape::rounded(thumb, 2.5),
        Color::WHITE.with_alpha(0.35),
    );

    let header = snapped(Rect::new(48.0, 6.0, W - 60.0, 18.0), k);
    let mut rng = Rng(look.seed ^ u64::from(state.header) | 1);
    rect(&mut s, Shape::rounded(header, 5.0), rng.color());
    text(
        &mut s,
        &mut rng,
        look,
        header.x + 6.0,
        header.y + 12.0 * k,
        Color::WHITE,
    );

    if look.glass {
        let pane = snapped(Rect::new(150.0, H - 70.0, 130.0, 50.0), k);
        let shape = Shape::rounded(pane, 14.0 * k);
        let mut backdrop = Backdrop::new(shape);
        backdrop.filters = Arc::from([Filter::Blur(4.0 * k)]);
        backdrop.glass = Some(Glass {
            refraction: 5.0 * k,
            thickness: 8.0 * k,
            dispersion: k,
            rim_light: 0.3,
            noise: 0.02,
        });
        let mut layer = Layer::new(pane);
        layer.backdrop = Some(Arc::new(backdrop));
        s.push_layer(layer);
        rect(&mut s, shape, Color::WHITE.with_alpha(0.12));
        s.pop_layer();
        // A card tipped in 3D over the other corner.
        let card = snapped(Rect::new(52.0, H - 60.0, 50.0, 40.0), k);
        let mut tipped = Layer::new(card);
        tipped.projection = Some(
            Transform3d::new()
                .rotate_y(0.2)
                .perspective(400.0)
                .to_homography(),
        );
        s.push_layer(tipped);
        rect(
            &mut s,
            Shape::rounded(card, 6.0),
            Color::hex(0x8855cc).with_alpha(0.7),
        );
        s.pop_layer();
    }
    if look.faded {
        s.pop_layer();
    }
    assert!(s.validate().is_ok());
    s
}
