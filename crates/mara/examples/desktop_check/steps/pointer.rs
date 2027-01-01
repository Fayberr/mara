//! Own pictures as the mouse pointer, and whether a click lands at the marked point of them.

use crate::session::*;
use crate::win;
use mara::prelude::*;
use mara::ui::CursorPicture;

/// How far beside the cross a careful hand may click, in logical pixels. A picture held at the
/// wrong point is off by more.
const CAREFUL: f32 = 4.0;
/// Where the cross is in its field.
const CROSS: f32 = 80.0;

#[derive(Clone, Copy)]
enum Shape {
    Ring,
    Arrow,
    Large,
}

impl Shape {
    /// Side of the picture, and the point that clicks.
    fn measures(self) -> (f32, f32) {
        match self {
            Self::Ring => (32.0, 16.0),
            Self::Arrow => (40.0, 3.0),
            Self::Large => (120.0, 60.0),
        }
    }

    /// The distance to the edge of the shape, below zero inside. In logical pixels.
    fn distance(self, x: f32, y: f32) -> f32 {
        let ring = |radius: f32, line: f32| ((x.hypot(y)) - radius).abs() - line / 2.0;
        match self {
            Self::Ring => ring(11.0, 2.0).min(x.hypot(y) - 1.5),
            Self::Large => {
                let arm = |a: f32, b: f32| (a.abs() - 1.0).max(b.abs() - 52.0).max(6.0 - b.abs());
                ring(50.0, 3.0)
                    .min(ring(30.0, 2.0))
                    .min(arm(x, y))
                    .min(arm(y, x))
            }
            // A triangle with its tip at the point that clicks.
            Self::Arrow => {
                let side = |ax: f32, ay: f32, bx: f32, by: f32| {
                    let (dx, dy) = (bx - ax, by - ay);
                    ((x - ax) * dy - (y - ay) * dx) / dx.hypot(dy)
                };
                side(0.0, 0.0, 30.0, 16.0)
                    .max(side(30.0, 16.0, 16.0, 30.0))
                    .max(side(16.0, 30.0, 0.0, 0.0))
            }
        }
    }

    /// Black with a white edge, drawn for a screen with this scale.
    fn picture(self, scale: f32) -> Option<Image> {
        let (side, point) = self.measures();
        let pixels = (side * scale).round() as u32;
        let rgba: Vec<u8> = (0..pixels * pixels)
            .flat_map(|i| {
                let at = |v: u32| (v as f32 + 0.5) / scale - point;
                let far = self.distance(at(i % pixels), at(i / pixels));
                let inside = |edge: f32| ((edge - far) * scale + 0.5).clamp(0.0, 1.0);
                let (black, both) = (inside(0.0), inside(1.25));
                let white = ((1.0 - black / both.max(0.001)).clamp(0.0, 1.0) * 255.0) as u8;
                [white, white, white, (both * 255.0) as u8]
            })
            .collect();
        Image::from_straight_rgba8(pixels, pixels, &rgba).ok()
    }

    fn pointer(self) -> Option<CursorPicture> {
        let (_, point) = self.measures();
        let first = CursorPicture::new(self.picture(1.0)?, (point, point));
        let scales = [1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
        scales
            .into_iter()
            .try_fold(first.or(CursorIcon::Crosshair), |pointer, scale| {
                Some(pointer.for_scale(scale, self.picture(scale)?))
            })
    }
}

pub fn page(cx: Scope, probe: Probe) -> Element {
    let other = cx.signal(false);
    let mut away = super::window::other_screen();
    watch(cx, 300, move || {
        let now = away().is_some();
        if other.get_untracked() != now {
            other.set(now);
        }
    });
    let several = move || probe.session.screens.with(|s| s.len() > 1);
    let fields = [
        (Shape::Ring, "ring", "ring there", "Ring"),
        (Shape::Arrow, "arrow", "arrow there", "Arrow"),
        (Shape::Large, "large", "large there", "Large target"),
    ];
    for (_, key, _, name) in fields {
        probe.expect(key, &format!("{name}: the click lands on the cross"));
    }
    cx.effect(move || {
        if several() {
            untrack(|| {
                for (_, _, key, name) in fields {
                    let label = format!("{name}: the same on the second screen");
                    probe.expect(key, &label);
                }
            });
        }
    });
    let window = try_use_window();
    let field = move |(shape, key, there, name): (Shape, &'static str, &'static str, &str)| {
        let window = window.clone();
        let click = move |e: &mut Event| {
            let (at, local) = (e.position(), e.local_position());
            let (dx, dy) = (local.x - CROSS, local.y - CROSS);
            let scale = window
                .as_ref()
                .map_or(1.0, |w| w.scale_factor().get_untracked());
            // Where Windows has the pointer, asked beside Mara.
            let system = win::window(TITLE).and_then(win::pointer_in);
            let apart = system.map(|(x, y)| (at.x * scale - x as f32, at.y * scale - y as f32));
            let agree = apart.is_none_or(|(x, y)| x.abs() <= 2.0 && y.abs() <= 2.0);
            let mut text = format!(
                "{dx:.1} right and {dy:.1} below the cross, at {:.0} %",
                scale * 100.0
            );
            if let (false, Some((x, y))) = (agree, apart) {
                text += &format!("; Windows has the pointer {x:.0}, {y:.0} pixels elsewhere");
            }
            let key = if other.get_untracked() { there } else { key };
            probe.judge(key, dx.hypot(dy) <= CAREFUL && agree, text);
        };
        let (ink, edge) = (tone(|p| p.accent_text), tone(|p| p.border_control));
        let cross = canvas(move |p, _| {
            let ink = ink();
            p.fill_rect(Rect::new(CROSS - 7.0, CROSS - 0.5, 14.0, 1.0), ink);
            p.fill_rect(Rect::new(CROSS - 0.5, CROSS - 7.0, 1.0, 14.0), ink);
        });
        let area = row()
            .size(CROSS * 2.0)
            .radius(10.0)
            .bg_rx(tone(|p| p.surface))
            .border_rx(move || (1.0, edge()))
            .test_id(key)
            .on_pointer_down(click)
            .child(cross.absolute().inset(0.0).pointer_events(false));
        let area = match shape.pointer() {
            Some(pointer) => area.cursor(pointer),
            None => area,
        };
        column().gap(8.0).child(area).child(hint(name.to_owned()))
    };
    line().gap(20.0).children(fields.map(field))
}
