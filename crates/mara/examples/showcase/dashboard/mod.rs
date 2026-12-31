mod charts;

use std::{cell::OnceCell, collections::HashSet, rc::Rc};

use mara::prelude::*;
use mara::widgets::{
    ColumnWidth, PaneSize, SelectMode, SortDirection, pane, split_column, table, table_column,
};

use crate::style::*;

use self::charts::Chart;

const TOTAL: u32 = 100_000;
/// The number tiles and one row of charts.
const CHARTS: f32 = 320.0;
const ZONES: [&str; 4] = ["North pier", "Outer basin", "East lock", "South buoy"];
const SERIES: [f32; 14] = [
    0.20, 0.28, 0.24, 0.45, 0.40, 0.64, 0.51, 0.72, 0.60, 0.69, 0.82, 0.67, 0.76, 0.91,
];

#[derive(Clone, Copy, PartialEq)]
struct Reading(u32);

impl Reading {
    fn station(self) -> usize {
        self.0 as usize % 4
    }
    fn height(self) -> u32 {
        40 + self.0.wrapping_mul(47) % 310
    }
    fn latency(self) -> u32 {
        12 + self.0.wrapping_mul(23) % 85
    }
    fn quality(self) -> &'static str {
        if self.0 % 19 == 0 {
            "Review"
        } else {
            "Verified"
        }
    }
    fn id(self) -> String {
        format!("OBS-{:06}", self.0 + 1)
    }
}

#[derive(Clone)]
pub struct Dashboard {
    owner: Scope,
    data: Rc<OnceCell<ListSignal<Reading>>>,
    period: Signal<usize>,
    filter: Signal<usize>,
    selected: Signal<HashSet<u32>>,
    sorting: Signal<Option<(usize, SortDirection)>>,
    order: Signal<Vec<usize>>,
    widths: Signal<Vec<ColumnWidth>>,
    split: Signal<Vec<PaneSize>>,
}

impl Dashboard {
    pub fn new(cx: Scope) -> Self {
        Self {
            owner: cx,
            data: Rc::new(OnceCell::new()),
            period: cx.signal(0),
            filter: cx.signal(0),
            selected: cx.signal(HashSet::new()),
            sorting: cx.signal(None),
            order: cx.signal(vec![0, 1, 2, 3, 4]),
            widths: cx.signal(vec![
                ColumnWidth::Px(150.0),
                ColumnWidth::Share(1.0),
                ColumnWidth::Px(124.0),
                ColumnWidth::Px(124.0),
                ColumnWidth::Px(152.0),
            ]),
            split: cx.signal(vec![PaneSize::Px(CHARTS), PaneSize::Share(1.0)]),
        }
    }

    fn rows(&self) -> ListSignal<Reading> {
        *self
            .data
            .get_or_init(|| self.owner.list_signal((0..TOTAL).map(Reading).collect()))
    }

    fn refresh(&self) {
        let filter = self.filter.get_untracked();
        let mut rows: Vec<_> = (0..TOTAL)
            .map(Reading)
            .filter(|item| filter == 0 || item.station() + 1 == filter)
            .collect();
        sort(&mut rows, self.sorting.get_untracked());
        self.rows().set(rows);
        self.selected.update(HashSet::clear);
    }
}

fn sort(rows: &mut [Reading], order: Option<(usize, SortDirection)>) {
    if let Some((column, direction)) = order {
        rows.sort_unstable_by_key(|r| {
            let value = match column {
                1 => r.station() as u32,
                2 => r.height(),
                3 => r.latency(),
                4 => u32::from(r.quality() == "Verified"),
                _ => r.0,
            };
            (value, r.0)
        });
        if direction == SortDirection::Descending {
            rows.reverse();
        }
    }
}

pub fn view(cx: Scope, state: Dashboard, toasts: Toasts) -> Element {
    let count = animated(
        move || [2480.0, 17360.0, 74280.0][state.period.get()],
        (ms(350), Ease::OUT),
    );
    let graph = animated(
        move || [0.82, 1.0, 0.94][state.period.get()],
        (ms(300), Ease::OUT),
    );
    let charts = column()
        .min_height(0.0)
        .overflow_y(Overflow::Scroll)
        .gap(12.0)
        .child(
            grid()
                .grid_columns([fr(1.0), fr(1.0), fr(1.0), fr(1.0)])
                .gap(12.0)
                .shrink(0.0)
                .child(metric(
                    "Samples in period",
                    move || number(count.get() as u32),
                    "Across four stations",
                ))
                .child(metric(
                    "Mean tide",
                    move || format!("{:.2} m", graph.get() + 0.46),
                    "Above chart datum",
                ))
                .child(metric(
                    "Median latency",
                    move || format!("{:.0} ms", 79.0 - 45.0 * graph.get()),
                    "Station to archive",
                ))
                .child(metric(
                    "Availability",
                    move || format!("{:.1}%", 98.0 + graph.get()),
                    "Scheduled observations",
                )),
        )
        .child(
            grid()
                .grid_columns(Tracks::auto_fit(268.0))
                .gap(12.0)
                .shrink(0.0)
                .children(
                    [Chart::Line, Chart::Bars, Chart::Share, Chart::Heat]
                        .map(|chart| charts::card(cx, chart, graph, state.period)),
                ),
        );
    let panes = split_column()
        .grab(26.0)
        .sizes(state.split)
        .pane(pane(charts).size(CHARTS).min(135.0).label("Charts"))
        .pane(
            pane(records(state.clone(), toasts))
                .share(1.0)
                .min(138.0)
                .label("Observations"),
        )
        .grow(1.0)
        .min_height(0.0);
    column()
        .grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
        .padding((22.0, 24.0))
        .gap(14.0)
        .child(
            row()
                .align(Align::Center)
                .gap(12.0)
                .child(page_title("Dashboard", "Port Meridian observation network").grow(1.0))
                .child(
                    segmented(state.period, ["24 hours", "7 days", "30 days"])
                        .test_id("dashboard-period"),
                ),
        )
        .child(panes)
}

fn number(n: u32) -> String {
    if n >= 1000 {
        format!("{},{:03}", n / 1000, n % 1000)
    } else {
        n.to_string()
    }
}

fn metric(
    title: &'static str,
    value: impl Fn() -> String + 'static,
    detail: &'static str,
) -> Element {
    surface(column())
        .padding(12.0)
        .gap(4.0)
        .min_width(0.0)
        .child(muted(title).font_size(11.0).ellipsis(true))
        .child(
            text_rx(value)
                .font_size_rx({
                    let settings = settings();
                    move || settings.text_size.get() + 10.0
                })
                .font_weight(660)
                .letter_spacing(-0.4)
                .ellipsis(true),
        )
        .child(muted(detail).font_size(10.0).ellipsis(true))
}

fn records(state: Dashboard, toasts: Toasts) -> Element {
    let rows = state.rows();
    let filter = state.clone();
    let cell = |get: fn(Reading) -> String| {
        move |_: Scope, item: Signal<Reading>| {
            text_rx(move || item.with(|r| get(*r)))
                .tabular_nums(true)
                .ellipsis(true)
        }
    };
    column()
        .grow(1.0)
        .min_height(0.0)
        .gap(12.0)
        // With the divider and the room left under the charts this makes the page's gap of 12.
        .padding_top(5.0)
        .child(
            row()
                .gap(10.0)
                .align(Align::Center)
                .child(
                    column()
                        .grow(1.0)
                        .min_width(0.0)
                        .gap(2.0)
                        .child(text("Observation log").font_weight(650))
                        .child(
                            text_rx(move || {
                                format!(
                                    "{} readings · {} selected",
                                    number(rows.len() as u32),
                                    state.selected.with(HashSet::len)
                                )
                            })
                            .font_size(11.0)
                            .color_rx(tone(|p| p.text_muted)),
                        ),
                )
                .child(
                    select(
                        state.filter,
                        ["All stations", ZONES[0], ZONES[1], ZONES[2], ZONES[3]],
                    )
                    .width(150.0)
                    .on_change(move |_| filter.refresh())
                    .test_id("dashboard-filter"),
                ),
        )
        .child(
            table(rows, |r| r.0)
                .column(table_column("Observation", cell(Reading::id)).sortable(true))
                .column(
                    table_column("Station", cell(|r| ZONES[r.station()].to_owned())).sortable(true),
                )
                .column(
                    table_column(
                        "Tide",
                        cell(|r| format!("{:.2} m", r.height() as f32 / 100.0)),
                    )
                    .justify(Justify::End)
                    .sortable(true),
                )
                .column(
                    table_column("Latency", cell(|r| format!("{} ms", r.latency())))
                        .justify(Justify::End)
                        .sortable(true),
                )
                .column(table_column("Quality", |_, item| quality_badge(item)).sortable(true))
                .row_height(32.0)
                .header_height(33.0)
                .frozen(1)
                .select_mode(SelectMode::Multiple)
                .selection(state.selected)
                .sorting(state.sorting)
                .order(state.order)
                .widths(state.widths)
                .on_sort(move |column, direction| {
                    rows.update(|r| sort(r, Some((column, direction))))
                })
                .on_activate(move |id| {
                    toasts.show(toast(Reading(id).id()).description(ZONES[Reading(id).station()]))
                })
                .grow(1.0)
                .min_height(0.0)
                .min_width(0.0)
                .test_id("dashboard-table"),
        )
}

fn quality_badge(item: Signal<Reading>) -> Element {
    let light = settings().light;
    let good = move || item.with(|r| r.quality()) == "Verified";
    let ink = move || {
        Color::hex(match (good(), light.get()) {
            (true, false) => 0x7fe0b0,
            (true, true) => 0x0f6442,
            (false, false) => 0xf5c26b,
            (false, true) => 0x865200,
        })
    };
    row()
        .height(20.0)
        .padding_x(9.0)
        .align(Align::Center)
        .rounded_full()
        .bg_rx(move || ink().with_alpha(0.14))
        .child(
            text_rx(move || item.with(|r| r.quality()))
                .font_size(11.0)
                .font_weight(640)
                .color_rx(ink),
        )
}
