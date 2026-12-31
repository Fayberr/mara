//! Tables whose columns are as wide as their content.

use crate::{Case, Limits, case};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;

pub const CASES: &[Case] = &[
    case("table-content", |_| content(false), CONTENT)
        .size(360, 150)
        .text(),
    case("table-content-125", |_| content(false), CONTENT)
        .size(360, 150)
        .scale(1.25)
        .text(),
    case("table-content-rtl", |_| content(true), CONTENT_RTL)
        .size(360, 150)
        .text()
        .loosen(
            Limits {
                off_pixels: 0.0062,
                mean: 0.65,
            },
            "Same places of all words and lines. Text that ends on the right starts between pixels, and the two rasterizers smooth letters differently there.",
        ),
    case("table-spans", |_| spans(), SPANS),
    case("table-spans-125", |_| spans(), SPANS).scale(1.25),
    case("table-columns", |_| columns(), COLUMNS),
    case("table-columns-125", |_| columns(), COLUMNS).scale(1.25),
    case("table-sticky-header", |_| sticky(), STICKY).prepare(scroll),
    case("table-sticky-header-125", |_| sticky(), STICKY)
        .scale(1.25)
        .prepare(scroll),
];

const LINE: Color = Color::hex(0x94a3b8);

/// Mara gives every text whole pixels of width and Chromium does not, so the titles say here how
/// wide the columns are at least.
const CONTENT: &str = r#"
<style>
  .t { direction:ltr; display:grid; grid-template-columns:repeat(3,auto); width:max-content; position:absolute; top:10px; inset-inline-start:10px }
  body, html { direction:ltr }
  .t div { padding:6px 10px; border:0 solid #94a3b8; border-top-width:1px; border-inline-start-width:1px; white-space:nowrap }
  .t .h { background:#e2e8f0; font-weight:700 }
  .t .z { background:#f1f5f9 }
  .t .n { text-align:end; border-inline-end-width:1px }
  .t .l { border-bottom-width:1px }
</style>
<div class="t">
  <div class="h" style="min-width:150px">Item</div><div class="h" style="min-width:130px">Seller</div><div class="h n" style="min-width:64px">Price</div>
  <div>Green tea</div><div style="grid-row:span 2;display:grid;align-content:center">Harbour market</div><div class="n">2.40</div>
  <div class="z">Coffee, dark roast</div><div class="z n">11.90</div>
  <div class="l" style="grid-column:span 2">Together, with tax</div><div class="n l">14.30</div>
</div>
"#;

const CONTENT_RTL: &str = r#"
<style>
  .t { direction:rtl; display:grid; grid-template-columns:repeat(3,auto); width:max-content; position:absolute; top:10px; inset-inline-start:10px }
  body, html { direction:rtl }
  .t div { padding:6px 10px; border:0 solid #94a3b8; border-top-width:1px; border-inline-start-width:1px; white-space:nowrap }
  .t .h { background:#e2e8f0; font-weight:700 }
  .t .z { background:#f1f5f9 }
  .t .n { text-align:end; border-inline-end-width:1px }
  .t .l { border-bottom-width:1px }
</style>
<div class="t">
  <div class="h" style="min-width:150px">Item</div><div class="h" style="min-width:130px">Seller</div><div class="h n" style="min-width:64px">Price</div>
  <div>Green tea</div><div style="grid-row:span 2;display:grid;align-content:center">Harbour market</div><div class="n">2.40</div>
  <div class="z">Coffee, dark roast</div><div class="z n">11.90</div>
  <div class="l" style="grid-column:span 2">Together, with tax</div><div class="n l">14.30</div>
</div>
"#;

fn content(rtl: bool) -> Element {
    let cell = |content: &'static str| {
        text(content)
            .padding((6.0, 10.0))
            .text_wrap(false)
            .text_align(TextAlign::Start)
    };
    let number = move |content| cell(content).text_align(TextAlign::End);
    column()
        .direction(match rtl {
            true => Direction::RightToLeft,
            false => Direction::LeftToRight,
        })
        .padding(10.0)
        .align(Align::Start)
        .child(
            cell_table()
                .cell_lines(1.0, LINE)
                .align(Align::Center)
                .child(
                    header_row()
                        .bg(Color::hex(0xe2e8f0))
                        .bold()
                        .child(cell("Item").min_width(150.0))
                        .child(cell("Seller").min_width(130.0))
                        .child(number("Price").min_width(64.0)),
                )
                .child(
                    cell_row()
                        .child(cell("Green tea"))
                        .child(
                            cell("Harbour market")
                                .grid_row(grid_span(2))
                                .bg(Color::WHITE),
                        )
                        .child(number("2.40")),
                )
                .child(
                    cell_row()
                        .bg(Color::hex(0xf1f5f9))
                        .child(cell("Coffee, dark roast"))
                        .child(number("11.90")),
                )
                .child(
                    cell_row()
                        .child(cell("Together, with tax").grid_column(grid_span(2)))
                        .child(number("14.30")),
                ),
        )
}

const SPANS: &str = r#"
<style>
  table { border-collapse:separate; border-spacing:0; margin:10px; border-top:1px solid #202632; border-left:1px solid #202632 }
  td { padding:0; border-right:1px solid #202632; border-bottom:1px solid #202632 }
  td div { height:30px }
</style>
<table>
  <tr><td rowspan="2" style="background:#b74546"><div style="width:58px;height:62px"></div></td>
    <td colspan="2" style="background:#2f6091"><div style="width:100px"></div></td></tr>
  <tr><td style="background:#55834d"><div style="width:49px;height:31px"></div></td>
    <td rowspan="2" style="background:#bc9f57"><div style="width:69px;height:80px"></div></td></tr>
  <tr><td colspan="2" style="background:#78629c;border-top:2px solid #202632"><div style="width:80px;height:47px"></div></td></tr>
</table>
"#;

/// Spans on both axes, one line between neighbours and a wider one in one place.
fn spans() -> Element {
    let line = Color::hex(0x202632);
    let cell = |width: f32, height: f32, color: u32| {
        column()
            .bg(Color::hex(color))
            .child(row().width(width).height(height))
    };
    column().padding(10.0).align(Align::Start).child(
        cell_table()
            .cell_lines(1.0, line)
            .child(
                cell_row()
                    .child(cell(58.0, 62.0, 0xb74546).grid_row(grid_span(2)))
                    .child(cell(100.0, 30.0, 0x2f6091).grid_column(grid_span(2))),
            )
            .child(
                cell_row()
                    .child(cell(49.0, 31.0, 0x55834d))
                    .child(cell(69.0, 80.0, 0xbc9f57).grid_row(grid_span(2))),
            )
            .child(
                cell_row().child(
                    cell(80.0, 47.0, 0x78629c)
                        .border_top(3.0, line)
                        .grid_column(grid_span(2)),
                ),
            ),
    )
}

const COLUMNS: &str = r#"
<style>
  .g { display:grid; margin:8px; width:220px; background:#202632 }
  .g i { display:block; height:16px }
  .g i:nth-child(4n+1) { background:#b74546 }
  .g i:nth-child(4n+2) { background:#2f6091 }
  .g i:nth-child(4n+3) { background:#55834d }
  .g i:nth-child(4n+4) { background:#bc9f57 }
  .g b { display:block }
</style>
<div class="g" style="grid-template-columns:auto auto auto auto">
  <i><b style="width:20px"></b></i><i><b style="width:44px"></b></i><i></i><i><b style="width:10px"></b></i>
  <i><b style="width:36px"></b></i><i></i><i><b style="width:12px"></b></i><i></i>
</div>
<div class="g" style="grid-template-columns:48px minmax(auto,1fr) minmax(auto,2fr) auto">
  <i></i><i></i><i></i><i><b style="width:10px"></b></i>
  <i></i><i></i><i></i><i><b style="width:33px"></b></i>
</div>
<div class="g" style="grid-template-columns:fit-content(40px) minmax(30px,60px) 25% minmax(20px,1fr)">
  <i><b style="width:24px"></b></i><i></i><i></i><i></i>
  <i><b style="width:12px"></b></i><i></i><i></i><i></i>
</div>
"#;

fn columns() -> Element {
    const COLORS: [u32; 4] = [0xb74546, 0x2f6091, 0x55834d, 0xbc9f57];
    let line = |widths: [f32; 4]| {
        cell_row().children(widths.into_iter().zip(COLORS).map(|(width, color)| {
            column()
                .bg(Color::hex(color))
                .height(16.0)
                .align(Align::Start)
                .child(row().width(width))
        }))
    };
    let table = || {
        cell_table()
            .margin(8.0)
            .width(220.0)
            .bg(Color::hex(0x202632))
    };
    column()
        .align(Align::Start)
        .child(
            table()
                .child(line([20.0, 44.0, 0.0, 10.0]))
                .child(line([36.0, 0.0, 12.0, 0.0])),
        )
        .child(
            table()
                .margin_top(0.0)
                .grid_columns([48.0.into(), fr(1.0), fr(2.0), auto()])
                .child(line([0.0, 0.0, 0.0, 10.0]))
                .child(line([0.0, 0.0, 0.0, 33.0])),
        )
        .child(
            table()
                .margin_top(0.0)
                .grid_columns([
                    track_up_to(40.0),
                    track_between(30.0, 60.0),
                    pct(25.0).into(),
                    track_between(20.0, fr(1.0)),
                ])
                .child(line([24.0, 0.0, 0.0, 0.0]))
                .child(line([12.0, 0.0, 0.0, 0.0])),
        )
}

/// The line below the header belongs to it, the others to the row below them.
const STICKY: &str = r#"
<style>
  #s { margin:10px; width:200px; height:120px; overflow:scroll; scrollbar-width:none; scroll-snap-type:y mandatory; background:#ebeff2 }
  table { border-collapse:separate; border-spacing:0; width:100% }
  td, th { padding:0; height:20px; border-right:1px solid #202632; border-top:1px solid #202632 }
  tr :first-child { border-left:1px solid #202632 }
  th { position:sticky; top:0; background:#2f6091; border-bottom:1px solid #202632; height:22px }
  tr:nth-child(2) td { border-top:0 }
  tr:nth-child(3) { scroll-snap-align:start; scroll-margin-top:-6px }
  tr:nth-child(2n) td { background:#bc9f57 }
</style>
<div id="s"><table>
  <tr><th style="width:81px"></th><th></th></tr>
  <tr><td></td><td></td></tr><tr><td></td><td></td></tr><tr><td></td><td></td></tr>
  <tr><td></td><td></td></tr><tr><td></td><td></td></tr><tr><td></td><td></td></tr>
  <tr><td></td><td></td></tr><tr><td></td><td></td></tr><tr><td></td><td></td></tr>
</table></div>
"#;

fn sticky() -> Element {
    let line = Color::hex(0x202632);
    column().child(
        column()
            .test_id("area")
            .margin(10.0)
            .width(200.0)
            .height(120.0)
            .overflow(Overflow::Scroll)
            .scrollbar(false)
            .bg(Color::hex(0xebeff2))
            .child(
                cell_table()
                    .shrink(0.0)
                    .cell_lines(1.0, line)
                    .grid_columns([80.0.into(), fr(1.0)])
                    .child(
                        header_row()
                            .sticky_top(0.0)
                            .bg(Color::hex(0x2f6091))
                            .child(row().height(22.0))
                            .child(row()),
                    )
                    .children((0..9).map(|n| {
                        let banded = if n % 2 == 0 { 0xbc9f57 } else { 0xebeff2 };
                        cell_row()
                            .bg(Color::hex(banded))
                            .child(row().height(20.0))
                            .child(row())
                    })),
            ),
    )
}

fn scroll(app: &mut TestApp) {
    app.scroll(test_id("area"), Point::new(0.0, -48.0));
    app.settle();
}
