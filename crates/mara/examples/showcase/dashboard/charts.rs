//! Four charts with their axes, legend and a read-out under the pointer.

use mara::prelude::*;
use mara::scene::{LineCap, Path, Stroke};

use crate::style::*;

use super::{SERIES, ZONES};

/// Height of every plot.
const PLOT: f32 = 128.0;
/// The grid lines stand this far inside the plot, level with the middle of the axis labels.
const INSET: f32 = 7.0;
const DAYS: [&str; 5] = ["Mon", "Tue", "Wed", "Thu", "Fri"];

#[derive(Clone, Copy)]
pub(super) enum Chart {
    Line,
    Bars,
    Share,
    Heat,
}

impl Chart {
    fn title(self) -> &'static str {
        match self {
            Self::Line => "Tide level",
            Self::Bars => "Sample volume",
            Self::Share => "By station",
            Self::Heat => "Activity by hour",
        }
    }

    fn read_out(self, i: usize, period: usize, factor: f32) -> String {
        match self {
            Self::Line => format!("{:.2} m at {}", level(i, factor), moment(i, 14, period)),
            Self::Bars => format!(
                "{:.0} samples at {}",
                volume(i, period, factor),
                moment(i, 14, period)
            ),
            Self::Share => format!(
                "{} · {:.0}%",
                ZONES[i % 4],
                station_shares(factor)[i % 4] * 100.0
            ),
            Self::Heat => format!(
                "{} {:02}:00 · {} events",
                DAYS[(i / 12).min(4)],
                (i % 12) * 2,
                events(i)
            ),
        }
    }

    fn resting(self) -> &'static str {
        match self {
            Self::Line => "Water level in metres",
            Self::Bars => "Readings per interval",
            Self::Share => "Share of all readings",
            Self::Heat => "Events per two hours",
        }
    }
}

fn level(i: usize, factor: f32) -> f32 {
    SERIES[i % SERIES.len()] * factor * 1.3
}

fn volume(i: usize, period: usize, factor: f32) -> f32 {
    ((26 + i * 7 + period * 12) as f32 * factor).round()
}

fn events(i: usize) -> usize {
    13 + i * 19 % 82
}

/// The time of sample `i` of `count` across the chosen period.
fn moment(i: usize, count: usize, period: usize) -> String {
    let part = i as f32 / (count - 1) as f32;
    match period {
        0 => format!("{:02.0}:00", part * 24.0),
        1 => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][(part * 6.0) as usize].to_owned(),
        _ => format!("{:.0} Sep", 1.0 + part * 29.0),
    }
}

fn station_shares(factor: f32) -> [f32; 4] {
    let drift = (factor - 0.82) * 0.20;
    [
        0.36 + drift,
        0.27 - drift,
        0.21 + drift / 2.0,
        0.16 - drift / 2.0,
    ]
}

fn colors(tint: Color) -> [Color; 4] {
    [
        tint,
        Color::hex(0x6f93e8),
        Color::hex(0xb879cf),
        Color::hex(0xdc9b54),
    ]
}

fn label(text_value: impl Into<SharedStr>) -> Element {
    muted(text_value).font_size(10.0).tabular_nums(true)
}

pub(super) fn card(
    cx: Scope,
    chart: Chart,
    graph: Animated<f32>,
    period: Signal<usize>,
) -> Element {
    let selection = cx.signal(None::<usize>);
    let plot = plot(chart, graph, period, selection);
    let body = match chart {
        Chart::Share => row()
            .gap(14.0)
            .align(Align::Center)
            .child(plot.width(PLOT).shrink(0.0))
            .child(legend(graph)),
        _ => {
            let y = match chart {
                Chart::Line => ["1.5", "1.0", "0.5", "0.0"].map(str::to_owned).to_vec(),
                Chart::Bars => ["150", "100", "50", "0"].map(str::to_owned).to_vec(),
                _ => DAYS.map(str::to_owned).to_vec(),
            };
            let x = move || match chart {
                Chart::Heat => ["00:00", "06:00", "12:00", "18:00", "24:00"]
                    .map(str::to_owned)
                    .to_vec(),
                _ => [0, 1, 2].map(|i| moment(i, 3, period.get())).to_vec(),
            };
            let heat = matches!(chart, Chart::Heat);
            row()
                .gap(6.0)
                .child(
                    column()
                        .width(24.0)
                        .height(PLOT)
                        .shrink(0.0)
                        .align(Align::End)
                        .justify(if heat {
                            Justify::SpaceAround
                        } else {
                            Justify::SpaceBetween
                        })
                        .children(y.into_iter().map(|v| label(v).height(2.0 * INSET))),
                )
                .child(
                    column()
                        .grow(1.0)
                        .min_width(0.0)
                        .gap(3.0)
                        .child(plot.width(pct(100.0)))
                        .child(dynamic(move |_| {
                            row()
                                .justify(Justify::SpaceBetween)
                                .children(x().into_iter().map(label))
                        })),
                )
        }
    };
    surface(column())
        .padding(12.0)
        .gap(8.0)
        .min_width(0.0)
        .child(text(chart.title()).font_weight(640).ellipsis(true))
        .child(body.height(PLOT + 16.0))
        .child(
            text_rx(move || {
                selection.get().map_or_else(
                    || chart.resting().to_owned(),
                    |i| chart.read_out(i, period.get(), graph.get()),
                )
            })
            .font_size(10.0)
            .color_rx(tone(|p| p.text_secondary))
            .ellipsis(true),
        )
}

fn legend(graph: Animated<f32>) -> Element {
    let tint = tone(|p| p.accent_text);
    column()
        .grow(1.0)
        .min_width(0.0)
        .gap(9.0)
        .children((0..4).map(|i| {
            row()
                .gap(8.0)
                .align(Align::Center)
                .child(
                    row()
                        .size(8.0)
                        .shrink(0.0)
                        .rounded_full()
                        .bg_rx(move || colors(tint())[i]),
                )
                .child(
                    text(ZONES[i])
                        .font_size(11.0)
                        .grow(1.0)
                        .min_width(0.0)
                        .ellipsis(true),
                )
                .child(
                    text_rx(move || format!("{:.0}%", station_shares(graph.get())[i] * 100.0))
                        .font_size(11.0)
                        .tabular_nums(true)
                        .color_rx(tone(|p| p.text_secondary)),
                )
        }))
}

fn plot(
    chart: Chart,
    graph: Animated<f32>,
    period: Signal<usize>,
    selection: Signal<Option<usize>>,
) -> Element {
    let accent = tone(|p| p.accent_text);
    let border = tone(|p| p.border);
    let background = tone(|p| p.sunken);
    let ink = tone(|p| p.text);
    canvas(move |p, size| {
        let factor = graph.get();
        let (w, h) = (size.width, size.height);
        let tint = accent();
        let hover = selection.get();
        let base = h - INSET;
        let rise = |share: f32| base - (h - 2.0 * INSET) * share;
        if matches!(chart, Chart::Line | Chart::Bars) {
            for i in 0..4 {
                let y = rise(i as f32 / 3.0).round() - 0.5;
                p.fill_rect(Rect::new(0.0, y, w, 1.0), border());
            }
        }
        match chart {
            Chart::Line => {
                let points: Vec<_> = (0..14)
                    .map(|i| {
                        Point::new(
                            i as f32 * (w - 8.0) / 13.0 + 4.0,
                            rise(level(i, factor) / 1.5),
                        )
                    })
                    .collect();
                let mut line = Path::new();
                let mut area = Path::new();
                line.move_to(points[0]);
                area.move_to(Point::new(points[0].x, base));
                for &point in &points {
                    line.line_to(point);
                    area.line_to(point);
                }
                line.line_to(points[13]);
                area.line_to(Point::new(points[13].x, base)).close();
                p.fill_path(
                    area,
                    linear_gradient(180.0, [tint.with_alpha(0.34), tint.with_alpha(0.02)]),
                );
                p.stroke_path(line, 2.0, tint);
                if let Some(&point) = hover.and_then(|i| points.get(i)) {
                    p.circle(point, 4.0, tint);
                }
            }
            Chart::Bars => {
                let step = (w / 14.0).max(1.0);
                for i in 0..14 {
                    let share = volume(i, period.get(), factor) / 150.0;
                    let top = rise(share.min(1.0)).round();
                    let alpha = if hover == Some(i) { 1.0 } else { 0.72 };
                    p.fill_rounded(
                        Rect::new(
                            (i as f32 * step + 2.0).round(),
                            top,
                            (step - 4.0).max(1.0).round(),
                            (base - top).round(),
                        ),
                        Corners {
                            top_left: 2.0,
                            top_right: 2.0,
                            bottom_right: 0.0,
                            bottom_left: 0.0,
                        },
                        tint.with_alpha(alpha),
                    );
                }
            }
            Chart::Share => {
                let center = Point::new(w * 0.5, h * 0.5);
                let radius = h.min(w) * 0.5 - 15.0;
                let mut start = -std::f32::consts::FRAC_PI_2;
                for (i, portion) in station_shares(factor).into_iter().enumerate() {
                    let arc = portion * std::f32::consts::TAU;
                    // A hair of background between segments, with ends cut straight.
                    let gap = 1.2 / radius;
                    let mut path = Path::new();
                    for n in 0..=40 {
                        let angle = start + gap + (arc - 2.0 * gap) * n as f32 / 40.0;
                        let point = Point::new(
                            center.x + angle.cos() * radius,
                            center.y + angle.sin() * radius,
                        );
                        if n == 0 {
                            path.move_to(point);
                        } else {
                            path.line_to(point);
                        }
                    }
                    let mut stroke = Stroke::new(if hover == Some(i) { 26.0 } else { 22.0 });
                    stroke.cap = LineCap::Butt;
                    p.stroke(path, stroke, colors(tint)[i]);
                    start += arc;
                }
            }
            Chart::Heat => {
                let (dx, dy) = ((w + 3.0) / 12.0, (h + 3.0) / 5.0);
                for i in 0..60 {
                    let amount = (events(i) - 13) as f32 / 82.0;
                    let x = ((i % 12) as f32 * dx).round();
                    let y = ((i / 12) as f32 * dy).round();
                    let fill = if hover == Some(i) {
                        ink()
                    } else {
                        background().mix(tint, (0.08 + amount * 0.92) * factor)
                    };
                    p.fill_rounded(
                        Rect::new(x, y, (dx - 3.0).round(), (dy - 3.0).round()),
                        2.0,
                        fill,
                    );
                }
            }
        }
    })
    .height(PLOT)
    .on_pointer_move(move |e| {
        let at = e.local_position();
        let size = e.size();
        if size.width <= 0.0 || size.height <= 0.0 {
            return;
        }
        let index = match chart {
            Chart::Heat => {
                ((at.y * 5.0 / size.height) as usize).min(4) * 12
                    + ((at.x * 12.0 / size.width) as usize).min(11)
            }
            Chart::Share => {
                let a = (at.y - size.height * 0.5).atan2(at.x - size.width * 0.5);
                let turn = (a / std::f32::consts::TAU + 0.25).rem_euclid(1.0);
                station_shares(graph.get())
                    .into_iter()
                    .scan(0.0, |sum, value| {
                        *sum += value;
                        Some(*sum)
                    })
                    .position(|threshold| turn < threshold)
                    .unwrap_or(3)
            }
            _ => ((at.x * 14.0 / size.width) as usize).min(13),
        };
        if selection.get_untracked() != Some(index) {
            selection.set(Some(index));
        }
    })
    .on_pointer_leave(move |_| selection.set(None))
}
