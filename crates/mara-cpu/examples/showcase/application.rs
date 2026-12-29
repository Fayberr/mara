use super::art::*;
use mara_scene::*;
use mara_types::{Color, Point, Rect};
use std::sync::Arc;

const SCREEN: (u32, u32) = (1920, 1080);
const TITLES: [&str; 10] = [
    "COASTLINE",
    "CLOUD BANK",
    "LOW TIDE",
    "INLET",
    "BREAKWATER",
    "NORTH PIER",
    "SOUNDINGS",
    "SHELTER",
    "TIDELINE",
    "HIGH WATER",
];
const INDIGO: Color = Color::hex(0x899bdc);
const ROSE: Color = Color::hex(0xe4a2bd);

pub fn window() -> Scene {
    let mut scene = Scene::new(SCREEN, DARK);
    put_image(
        &mut scene,
        wallpaper(SCREEN),
        rect(0.0, 0.0, 1920.0, 1080.0),
    );
    let shell = squircle(rect(128.0, 90.0, 1664.0, 900.0), 50.0);
    shadow(&mut scene, shell, 0.67, 55.0, 19.0);
    glass(&mut scene, shell, 9.0, 13.0);
    fill(&mut scene, shell, Color::hex(0x111828).with_alpha(0.71));
    stroke(&mut scene, shell, 1.0, INK.with_alpha(0.23));

    for (i, c) in [Color::hex(0xf19eab), Color::hex(0xf3c38e), JADE]
        .into_iter()
        .enumerate()
    {
        fill(
            &mut scene,
            round(165.0 + i as f32 * 23.0, 122.0, 11.0, 11.0, 5.5),
            c,
        );
    }
    label(&mut scene, 260.0, 133.0, 14.0, "MARINER / FIELD LOG", MUTED);
    fill(
        &mut scene,
        rect(129.0, 157.0, 1662.0, 1.0),
        INK.with_alpha(0.13),
    );
    fill(
        &mut scene,
        rect(377.0, 158.0, 1.0, 830.0),
        INK.with_alpha(0.13),
    );

    label(&mut scene, 164.0, 224.0, 22.0, "MARINER", INK);
    label(&mut scene, 164.0, 257.0, 11.0, "OBSERVATION DESK", MUTED);
    let tabs = ["OVERVIEW", "TIDE LOG", "STATIONS", "ARCHIVE"];
    for (i, tab) in tabs.into_iter().enumerate() {
        let y = 306.0 + i as f32 * 53.0;
        if i == 0 {
            fill(
                &mut scene,
                round(155.0, y - 23.0, 197.0, 43.0, 10.0),
                JADE.with_alpha(0.15),
            );
            fill(&mut scene, round(168.0, y - 11.0, 4.0, 16.0, 2.0), JADE);
        }
        label(
            &mut scene,
            185.0,
            y + 4.0,
            13.0,
            tab,
            if i == 0 { JADE } else { MUTED },
        );
    }
    fill(
        &mut scene,
        round(164.0, 900.0, 32.0, 32.0, 9.0),
        JADE.with_alpha(0.2),
    );
    label(&mut scene, 173.0, 921.0, 13.0, "M", JADE);
    label(&mut scene, 213.0, 920.0, 12.0, "FIELD TEAM", INK);

    label(
        &mut scene,
        422.0,
        219.0,
        12.0,
        "NORTH ATLANTIC / 11 DEC",
        JADE,
    );
    label(&mut scene, 420.0, 272.0, 38.0, "COASTAL OBSERVATORY", INK);
    label(
        &mut scene,
        423.0,
        310.0,
        13.0,
        "WATER LEVELS AND STATION ACTIVITY",
        MUTED,
    );
    fill(&mut scene, round(1529.0, 241.0, 211.0, 47.0, 12.0), JADE);
    label(
        &mut scene,
        1550.0,
        271.0,
        13.0,
        "◆ NEW ENTRY",
        Color::hex(0x142d35),
    );

    let metrics = [
        ("ACTIVE STATIONS", "18", INDIGO),
        ("RISING TIDES", "08", JADE),
        ("FIELD NOTES", "36", ROSE),
    ];
    for (i, (name, value, accent)) in metrics.into_iter().enumerate() {
        let x = 420.0 + i as f32 * 443.0;
        let r = rect(x, 355.0, 424.0, 125.0);
        let shape = squircle(r, 18.0);
        shadow(&mut scene, shape, 0.4, 17.0, 6.0);
        fill(
            &mut scene,
            shape,
            vertical(r, Color::hex(0x2b354b), Color::hex(0x232b3e)),
        );
        stroke(&mut scene, shape, 1.0, INK.with_alpha(0.17));
        label(&mut scene, x + 23.0, 390.0, 11.0, name, MUTED);
        label(&mut scene, x + 21.0, 449.0, 36.0, value, accent);
        sparkline(&mut scene, rect(x + 197.0, 387.0, 191.0, 52.0), i, accent);
    }

    label(&mut scene, 421.0, 534.0, 16.0, "STATION ACTIVITY", INK);
    label(&mut scene, 1584.0, 533.0, 11.0, "LAST 24 HOURS", MUTED);
    for i in 0..10 {
        let x = 420.0 + (i % 5) as f32 * 266.0;
        let y = 561.0 + (i / 5) as f32 * 187.0;
        card(&mut scene, rect(x, y, 254.0, 171.0), i);
    }
    scene
}

fn card(s: &mut Scene, r: Rect, i: usize) {
    let tile = squircle(r, 16.0);
    let accent = [JADE, INDIGO, ROSE][i % 3];
    let (x, y) = (r.x, r.y);
    shadow(s, tile, 0.55, 16.0, 5.0);
    fill(
        s,
        tile,
        vertical(r, Color::hex(0x273148), Color::hex(0x202838)),
    );
    stroke(s, tile, 1.0, INK.with_alpha(0.12));
    fill(
        s,
        round(x + 15.0, y + 20.0, 11.0, 11.0, 5.5),
        accent.with_alpha(0.85),
    );
    label(s, x + 35.0, y + 29.0, 11.0, TITLES[i % TITLES.len()], INK);
    label(
        s,
        x + 15.0,
        y + 61.0,
        18.0,
        ["1.28", "0.91", "2.44", "1.73", "0.68"][i % 5],
        accent,
    );
    label(s, x + 84.0, y + 61.0, 10.0, "M", MUTED);
    fill(
        s,
        rect(x + 15.0, y + r.height - 23.0, r.width - 30.0, 1.0),
        INK.with_alpha(0.15),
    );
    sparkline(
        s,
        rect(
            x + 18.0,
            y + 82.0,
            r.width - 36.0,
            (r.height - 111.0).max(17.0),
        ),
        i,
        accent,
    );
}

fn sparkline(s: &mut Scene, r: Rect, index: usize, color: Color) {
    let mut trace = Path::new();
    let mut fill_path = Path::new();
    for i in 0..10 {
        let x = r.x + i as f32 * r.width / 9.0;
        let phase = i as f32 * 1.09 + index as f32 * 0.38;
        let p = Point::new(
            x,
            r.y + r.height * (0.66 - i as f32 * 0.045 + 0.24 * phase.sin()),
        );
        if i == 0 {
            trace.move_to(p);
            fill_path.move_to(p);
        } else {
            trace.line_to(p);
            fill_path.line_to(p);
        }
    }
    fill_path
        .line_to(Point::new(r.right(), r.bottom()))
        .line_to(Point::new(r.x, r.bottom()))
        .close();
    s.push(Op::Path(PathOp::new(
        fill_path,
        PathPaint::Fill(FillRule::NonZero),
        vertical(r, color.with_alpha(0.29), color.with_alpha(0.015)),
    )));
    let mut stroke = Stroke::new(1.7);
    stroke.cap = LineCap::Round;
    stroke.join = LineJoin::Round;
    s.push(Op::Path(PathOp::new(
        trace,
        PathPaint::Stroke(stroke),
        color,
    )));
}

pub fn glass(s: &mut Scene, shape: Shape, sigma: f32, refraction: f32) {
    let mut backdrop = Backdrop::new(shape);
    backdrop.filters = Arc::from([Filter::Blur(sigma), Filter::Saturate(1.16)]);
    backdrop.glass = Some(Glass {
        refraction,
        thickness: 18.0,
        dispersion: 1.7,
        rim_light: 0.67,
        noise: 0.028,
    });
    let mut layer = Layer::new(shape.rect);
    layer.backdrop = Some(Arc::new(backdrop));
    s.push_layer(layer).pop_layer();
}

pub fn cards() -> Scene {
    let mut s = Scene::new(SCREEN, Color::hex(0x151b29));
    label(&mut s, 72.0, 64.0, 25.0, "STATION ACTIVITY", INK);
    for i in 0..30 {
        let x = 70.0 + (i % 6) as f32 * 299.0;
        let y = 107.0 + (i / 6) as f32 * 188.0;
        card(&mut s, rect(x, y, 278.0, 166.0), i);
    }
    s
}

fn test_wall(s: &mut Scene) {
    for i in 0..48 {
        let x = i as f32 * 40.0;
        let color = Color::hex(0x263954).mix(Color::hex(0x708daa), (i % 11) as f32 / 11.0);
        fill(s, rect(x, 0.0, 36.0, 1080.0), color);
    }
    for i in 0..12 {
        let color = if i % 2 == 0 { JADE } else { ROSE };
        fill(
            s,
            rect(0.0, i as f32 * 87.0, 1920.0, 31.0),
            color.with_alpha(0.3),
        );
    }
}

pub fn glass_benchmark() -> Scene {
    let mut s = Scene::new(SCREEN, DARK);
    test_wall(&mut s);
    glass(&mut s, round(744.0, 355.0, 400.0, 300.0, 35.0), 8.0, 13.0);
    s
}

pub fn blur_benchmark() -> Scene {
    let mut s = Scene::new(SCREEN, DARK);
    test_wall(&mut s);
    let area = rect(0.0, 0.0, 1920.0, 1080.0);
    let mut backdrop = Backdrop::new(area);
    backdrop.filters = Arc::from([Filter::Blur(40.0)]);
    let mut layer = Layer::new(area);
    layer.backdrop = Some(Arc::new(backdrop));
    s.push_layer(layer).pop_layer();
    s
}
