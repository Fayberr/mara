//! An own picture as the mouse pointer: a ring that shows the size of a brush.

use mara::prelude::*;
use mara::ui::CursorPicture;

/// A black ring with a white one around it, drawn for a screen with this scale.
fn ring(scale: f32) -> Image {
    let side = (24.0 * scale) as u32;
    let middle = side as f32 / 2.0;
    let pixel = |i: u32| {
        let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
        let from_middle = (x - middle).hypot(y - middle) / scale;
        // How much of the pixel lies within a line of this radius.
        let line = |radius: f32, width: f32| {
            let outside = (from_middle - radius).abs() - width / 2.0;
            (0.5 - outside * scale).clamp(0.0, 1.0)
        };
        let (black, both) = (line(9.0, 1.5), line(9.75, 3.0));
        let white = ((1.0 - black) * 255.0) as u8;
        [white, white, white, (both * 255.0) as u8]
    };
    let rgba: Vec<u8> = (0..side * side).flat_map(pixel).collect();
    Image::from_straight_rgba8(side, side, &rgba).expect("four bytes for each pixel")
}

pub fn view(_: Scope) -> Element {
    // The middle of the ring is what clicks.
    let brush = CursorPicture::new(ring(1.0), (12.0, 12.0))
        .for_scale(1.25, ring(1.25))
        .for_scale(2.0, ring(2.0))
        .or(CursorIcon::Crosshair);
    column()
        .full()
        .center()
        .bg(Color::hex(0xe0f2fe))
        .cursor(brush)
        .child("Paint here")
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Brush").size(320.0, 200.0), view)
        .run()
}
