//! A tiny headless driver over the public API, shared by the integration tests.

#![allow(dead_code, reason = "each test binary uses a different part")]

use mara_cpu::{CpuRenderer, Damage, Target};
use mara_reactive::Scope;
use mara_scene::host::WindowContent;
use mara_scene::{Op, Scene};
use mara_types::{
    Key, KeyCode, KeyEvent, KeyState, Modifiers, Point, PointerButton, PointerEvent,
    PointerEventKind, PointerId, PointerType, WheelDelta, WindowEvent,
};
use mara_ui::{Element, Rect, Size, Ui, UiConfig};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A font from the repository, never from the machine.
pub fn font(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/test-fonts")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Inter first, so it is `sans-serif` and `system-ui`.
pub fn fonts() -> Vec<Vec<u8>> {
    [
        "InterVariable.ttf",
        "JetBrainsMono-Regular.ttf",
        "NotoColorEmoji-COLRv1.ttf",
    ]
    .map(font)
    .to_vec()
}

/// A rendered frame.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    data: Vec<u32>,
}

impl Pixels {
    /// Red, green and blue of one physical pixel.
    pub fn at(&self, x: u32, y: u32) -> [u8; 3] {
        assert!(x < self.width && y < self.height, "({x}, {y}) is outside");
        let [b, g, r, _] = self.data[(y * self.width + x) as usize].to_le_bytes();
        [r, g, b]
    }

    /// The pixel nearest to a logical position.
    pub fn logical(&self, x: f32, y: f32, scale: f32) -> [u8; 3] {
        self.at((x * scale) as u32, (y * scale) as u32)
    }

    /// Whether any pixel of the logical rectangle satisfies `test`.
    pub fn any(&self, area: Rect, scale: f32, test: impl Fn([u8; 3]) -> bool) -> bool {
        let area = Rect::new(
            area.x * scale,
            area.y * scale,
            area.width * scale,
            area.height * scale,
        )
        .round_out();
        (area.y.max(0)..area.bottom().min(self.height as i32)).any(|y| {
            (area.x.max(0)..area.right().min(self.width as i32))
                .any(|x| test(self.at(x as u32, y as u32)))
        })
    }

    pub fn save(&self, path: &Path) {
        let file = std::fs::File::create(path).expect("snapshot file");
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let bytes: Vec<u8> = (0..self.height)
            .flat_map(|y| (0..self.width).flat_map(move |x| self.at(x, y)))
            .collect();
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(&bytes))
            .expect("png");
    }
}

pub struct Harness {
    pub ui: Ui,
    clock: Rc<Cell<Instant>>,
}

impl Harness {
    pub fn new(root: impl FnOnce(Scope) -> Element) -> Self {
        Self::sized(root, 800.0, 600.0)
    }

    pub fn sized(root: impl FnOnce(Scope) -> Element, width: f32, height: f32) -> Self {
        Self::with(
            root,
            UiConfig {
                size: Size::new(width, height),
                ..UiConfig::default()
            },
        )
    }

    pub fn with(root: impl FnOnce(Scope) -> Element, mut config: UiConfig) -> Self {
        let clock = Rc::new(Cell::new(Instant::now()));
        let time = clock.clone();
        config.clock = Some(Rc::new(move || time.get()));
        config.system_fonts = false;
        config.fonts = fonts();
        let mut ui = Ui::new(root, config);
        ui.frame(clock.get());
        Self { ui, clock }
    }

    /// Draws the current frame with the CPU renderer.
    pub fn render(&mut self) -> Pixels {
        let frame = self.ui.frame(self.clock.get());
        let (width, height) = frame.scene.size;
        let mut data = vec![0; width as usize * height as usize];
        CpuRenderer::new().render(
            frame.scene,
            &Damage::Full,
            frame.glyphs,
            &mut Target::new(&mut data, width, height),
        );
        Pixels {
            width,
            height,
            data,
        }
    }

    pub fn now(&self) -> Instant {
        self.clock.get()
    }

    pub fn advance(&mut self, millis: u64) {
        self.clock
            .set(self.clock.get() + Duration::from_millis(millis));
    }

    pub fn frame(&mut self) -> &Scene {
        self.ui.frame(self.clock.get());
        self.ui.scene()
    }

    pub fn bounds(&self, test_id: &str) -> Rect {
        let node = self
            .ui
            .find(test_id)
            .unwrap_or_else(|| panic!("no element with test_id {test_id}"));
        self.ui.bounds(node).expect("mounted")
    }

    pub fn send(&mut self, event: WindowEvent) {
        self.ui.handle(event);
        self.frame();
    }

    pub fn pointer(&mut self, kind: PointerEventKind, x: f32, y: f32) {
        self.send(WindowEvent::Pointer(PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            Point::new(x, y),
            Modifiers::NONE,
        )));
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        self.pointer(PointerEventKind::Move, x, y);
    }

    pub fn down(&mut self, x: f32, y: f32) {
        self.pointer(PointerEventKind::Down(PointerButton::Primary), x, y);
    }

    pub fn up(&mut self, x: f32, y: f32) {
        self.pointer(PointerEventKind::Up(PointerButton::Primary), x, y);
    }

    pub fn wheel(&mut self, x: f32, y: f32, dy: f32) {
        self.pointer(PointerEventKind::Wheel(WheelDelta::Pixels(0.0, dy)), x, y);
    }

    pub fn click_at(&mut self, x: f32, y: f32) {
        self.move_to(x, y);
        self.down(x, y);
        self.up(x, y);
    }

    /// Clicks the middle of the element.
    pub fn click(&mut self, test_id: &str) {
        let c = self.bounds(test_id).center();
        // Separate clicks, so that none of them counts as a double click.
        self.advance(1000);
        self.click_at(c.x, c.y);
    }

    pub fn key(&mut self, key: Key, modifiers: Modifiers) {
        for state in [KeyState::Pressed, KeyState::Released] {
            self.send(WindowEvent::Key(KeyEvent::new(
                key.clone(),
                KeyCode::Unidentified,
                state,
                modifiers,
            )));
        }
    }
}

/// The solid rectangles of a scene, with their colors.
pub fn rects(scene: &Scene) -> Vec<(Rect, mara_ui::Color)> {
    scene
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Rect(rect) => match rect.brush {
                mara_scene::Brush::Solid(color) => Some((rect.shape.rect, color)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// Where the first rectangle of this color was drawn.
pub fn rect_of(scene: &Scene, color: mara_ui::Color) -> Option<Rect> {
    rects(scene)
        .into_iter()
        .find(|(_, c)| *c == color)
        .map(|(r, _)| r)
}
