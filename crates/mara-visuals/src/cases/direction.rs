//! Right to left: the same boxes, texts and scrollers from the other side.

use crate::{Case, Limits, case};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;

pub const CASES: &[Case] = &[
    case("rtl-rows", rows, ROWS).size(240, 200),
    case("rtl-rows-125", rows, ROWS).size(240, 200).scale(1.25),
    case("rtl-sides", sides, SIDES),
    case("rtl-sides-125", sides, SIDES).scale(1.25),
    case("rtl-text", texts, TEXTS)
        .size(260, 230)
        .text()
        .loosen(LETTERS, RASTER),
    case("rtl-text-125", texts, TEXTS)
        .size(260, 230)
        .scale(1.25)
        .text()
        .loosen(LETTERS, RASTER),
    case("rtl-scrolled", scrolled, SCROLLED),
    case("rtl-scrolled-125", scrolled, SCROLLED).scale(1.25),
    case("rtl-scrollbars", scrollbars, "")
        .own("Mara's bars lie over the content and have their own look"),
    case("rtl-overlays", overlays, OVERLAYS),
    case("rtl-sticky", sticky, STICKY).prepare(scroll_table),
];

const LETTERS: Limits = Limits {
    off_pixels: 0.0062,
    mean: 0.65,
};
const RASTER: &str = "Same places and order of all words. Lines that start on the right land between pixels, and the two rasterizers smooth Hebrew and Arabic letters differently there.";

const ROWS: &str = r#"
<style>
  .rtl { direction:rtl; margin:8px; display:flex; flex-direction:column; gap:6px; align-items:start }
  .rtl > div { background:#ebeff2; display:flex; gap:6px; align-items:start; width:200px }
  .rtl i { display:block }
  .rtl i:nth-child(3n+1) { background:#b74546 }
  .rtl i:nth-child(3n+2) { background:#2f6091 }
  .rtl i:nth-child(3n+3) { background:#55834d }
</style>
<div class="rtl">
  <div><i style="width:32px;height:14px"></i><i style="flex:1;height:20px"></i><i style="width:48px;height:14px"></i></div>
  <div style="justify-content:flex-end;width:180px"><i style="width:32px;height:14px"></i><i style="width:20px;height:14px"></i></div>
  <div style="flex-wrap:wrap"><i style="width:90px;height:14px"></i><i style="width:80px;height:14px"></i><i style="width:60px;height:14px"></i></div>
  <div style="flex-direction:row-reverse;justify-content:flex-end"><i style="width:32px;height:14px"></i><i style="width:20px;height:14px"></i></div>
  <div style="display:grid;grid-template-columns:40px 1fr 1fr;grid-auto-rows:14px">
    <i style="align-self:stretch"></i><i style="grid-column:span 2;align-self:stretch"></i>
    <i style="grid-column:2;align-self:stretch"></i><i style="width:20px;justify-self:end;align-self:stretch"></i>
  </div>
</div>
"#;

fn tile(width: f32, height: f32, color: u32) -> Element {
    row().width(width).height(height).bg(Color::hex(color))
}

fn rows(_: Scope) -> Element {
    let line = || {
        row()
            .width(200.0)
            .gap(6.0)
            .align(Align::Start)
            .bg(Color::hex(0xebeff2))
    };
    column()
        .direction(Direction::RightToLeft)
        .padding(8.0)
        .gap(6.0)
        .align(Align::Start)
        .child(
            line()
                .child(tile(32.0, 14.0, 0xb74546))
                .child(tile(0.0, 20.0, 0x2f6091).grow(1.0))
                .child(tile(48.0, 14.0, 0x55834d)),
        )
        .child(
            line()
                .width(180.0)
                .justify(Justify::End)
                .child(tile(32.0, 14.0, 0xb74546))
                .child(tile(20.0, 14.0, 0x2f6091)),
        )
        .child(
            line()
                .wrap(true)
                .child(tile(90.0, 14.0, 0xb74546))
                .child(tile(80.0, 14.0, 0x2f6091))
                .child(tile(60.0, 14.0, 0x55834d)),
        )
        .child(
            line()
                .reverse(true)
                // As in left to right, start is a side and not the end the row begins from.
                .justify(Justify::Start)
                .child(tile(32.0, 14.0, 0xb74546))
                .child(tile(20.0, 14.0, 0x2f6091)),
        )
        .child(
            grid()
                .width(200.0)
                .gap(6.0)
                .grid_columns([40.0.into(), fr(1.0), fr(1.0)])
                .grid_auto_rows([14.0])
                .bg(Color::hex(0xebeff2))
                .child(row().bg(Color::hex(0xb74546)))
                .child(row().grid_column(grid_span(2)).bg(Color::hex(0x2f6091)))
                .child(row().grid_column(2).bg(Color::hex(0x55834d)))
                .child(
                    row()
                        .width(20.0)
                        .justify_self(Align::End)
                        .bg(Color::hex(0xb74546)),
                ),
        )
}

const SIDES: &str = r#"
<style>
  .side { background:#dbe7f1; width:100px; height:56px; box-sizing:border-box; display:flex; align-items:start;
          position:relative; padding:6px; padding-inline-start:20px; border-inline-start:4px solid #2f6091;
          border-inline-end:1px solid #b74546; border-start-start-radius:12px; border-end-start-radius:12px;
          border-start-end-radius:4px }
  .side i { width:20px; height:20px; background:#b74546 } .side i + i { background:#55834d; margin-inline-start:auto }
  .side b { position:absolute; inset-inline-start:10px; bottom:4px; width:24px; height:10px; background:#202632 }
  .side b + b { inset-inline-start:auto; inset-inline-end:3px }
  .side u { position:absolute; left:0; bottom:16px; width:8px; height:6px; background:#bc9f57 }
</style>
<div style="margin:10px;display:flex;flex-direction:column;gap:10px">
  <div class="side"><i></i><i></i><b></b><b></b><u></u></div>
  <div class="side" dir="rtl"><i></i><i></i><b></b><b></b><u></u></div>
</div>
"#;

fn sides(_: Scope) -> Element {
    let side = |direction| {
        row()
            .direction(direction)
            .width(100.0)
            .height(56.0)
            .align(Align::Start)
            .bg(Color::hex(0xdbe7f1))
            .padding(6.0)
            .padding_start(20.0)
            .border_start(4.0, Color::hex(0x2f6091))
            .border_end(1.0, Color::hex(0xb74546))
            .radius_start(12.0)
            .radius_end((4.0, 0.0))
            .child(tile(20.0, 20.0, 0xb74546))
            .child(tile(20.0, 20.0, 0x55834d).margin_start(auto()))
            .child(
                tile(24.0, 10.0, 0x202632)
                    .absolute()
                    .start(10.0)
                    .bottom(4.0),
            )
            .child(tile(24.0, 10.0, 0x202632).absolute().end(3.0).bottom(4.0))
            .child(tile(8.0, 6.0, 0xbc9f57).absolute().left(0.0).bottom(16.0))
    };
    column()
        .padding(10.0)
        .gap(10.0)
        .align(Align::Start)
        .child(side(Direction::LeftToRight))
        .child(side(Direction::RightToLeft))
}

const TEXTS: &str = r#"
<style>
  .t { margin:8px; width:240px; font-family:Inter, 'Noto Sans Hebrew', 'Noto Sans Arabic'; line-height:20px; display:flex; flex-direction:column; gap:3px }
  .t > div { background:#ebeff2 }
</style>
<div class="t" dir="rtl">
  <div>שלום עולם (42)!</div>
  <div>Mara 2.5 שלום.</div>
  <div style="text-align:end">בסוף השורה</div>
  <div style="text-align:left">שמאל</div>
  <div>Wi-Fi (on).</div>
  <div dir="ltr">Wi-Fi (on).</div>
  <div dir="auto">Wi-Fi (on).</div>
  <div dir="auto">123, مرحبا بالعالم.</div>
  <div style="display:flex;gap:8px"><span style="background:#fef3c7">ראשון</span><span style="background:#dcfce7">שני</span></div>
</div>
"#;

fn texts(_: Scope) -> Element {
    let line = |content: &'static str| text(content).bg(Color::hex(0xebeff2));
    column()
        .direction(Direction::RightToLeft)
        .margin(8.0)
        .width(240.0)
        .margin_start(12.0)
        .gap(3.0)
        .font_family("Inter Variable, Noto Sans Hebrew, Noto Sans Arabic")
        .line_height(LineHeight::Px(20.0))
        .child(line("שלום עולם (42)!"))
        .child(line("Mara 2.5 שלום."))
        .child(line("בסוף השורה").text_align(TextAlign::End))
        .child(line("שמאל").text_align(TextAlign::Left))
        .child(line("Wi-Fi (on)."))
        .child(line("Wi-Fi (on).").direction(Direction::LeftToRight))
        .child(line("Wi-Fi (on).").direction(Direction::ByText))
        .child(line("123, مرحبا بالعالم.").direction(Direction::ByText))
        .child(
            row()
                .gap(8.0)
                .bg(Color::hex(0xebeff2))
                .child(text("ראשון").bg(Color::hex(0xfef3c7)))
                .child(text("שני").bg(Color::hex(0xdcfce7))),
        )
}

const SCROLLED: &str = r#"
<style>
  .s { direction:rtl; width:164px; box-sizing:border-box; display:flex; gap:8px; overflow-x:auto; scroll-snap-type:x mandatory; scroll-padding:8px; scrollbar-width:none; padding:8px;
       border:1px solid #202632; background:#ebeff2 }
  .s i { flex:none; width:64px; height:24px; background:#b74546 }
  .s i:nth-child(2) { background:#2f6091 } .s i:nth-child(3) { background:#55834d } .s i:nth-child(4) { background:#bc9f57 }
</style>
<div style="margin:12px;display:flex;flex-direction:column;gap:8px">
  <div class="s"><i></i><i></i><i></i><i></i></div>
  <div class="s"><i></i><i style="scroll-snap-align:start"></i><i></i><i></i></div>
  <div class="s"><i></i><i></i><i></i><i style="scroll-snap-align:end"></i></div>
</div>
"#;

fn scrolled(_: Scope) -> Element {
    // Starts at the right, or on the item named.
    let scroller = |on: Option<(usize, SnapAlign)>| {
        let colors = [0xb74546, 0x2f6091, 0x55834d, 0xbc9f57];
        row()
            .direction(Direction::RightToLeft)
            .width(164.0)
            .gap(8.0)
            .padding(8.0)
            .border(1.0, Color::hex(0x202632))
            .bg(Color::hex(0xebeff2))
            .overflow_x(Overflow::Scroll)
            .scrollbar(false)
            .scroll_snap(Snap::Always)
            .children(colors.into_iter().enumerate().map(|(at, color)| {
                let align = on.filter(|on| on.0 == at).map(|on| on.1);
                tile(64.0, 24.0, color).shrink(0.0).snap_to(align)
            }))
    };
    column()
        .padding(12.0)
        .gap(8.0)
        .align(Align::Start)
        .child(scroller(None))
        .child(scroller(Some((1, SnapAlign::Start))))
        .child(scroller(Some((3, SnapAlign::End))))
}

fn scrollbars(_: Scope) -> Element {
    let list = |gutter| {
        column()
            .width(100.0)
            .height(100.0)
            .overflow(Overflow::Scroll)
            .border(1.0, Color::hex(0x202632))
            .scrollbar_style(
                ScrollbarStyle::new()
                    .track(Color::hex(0xdbe7f1))
                    .color(Color::hex(0x2f6091))
                    .always(true),
            )
            .scrollbar_gutter(gutter)
            .children(
                [0xb74546, 0x55834d, 0xbc9f57].map(|color| tile(130.0, 60.0, color).shrink(0.0)),
            )
    };
    row()
        .direction(Direction::RightToLeft)
        .padding(10.0)
        .gap(10.0)
        .align(Align::Start)
        .child(list(false))
        .child(list(true))
}

const OVERLAYS: &str = r#"
<style>.o { position:absolute; width:64px; height:24px; background:#b74546 } .p { position:absolute; width:40px; height:30px; background:#2f6091 }</style>
<div class="o" style="left:156px;top:16px"></div><div class="p" style="left:180px;top:44px"></div>
<div class="o" style="left:156px;top:100px"></div><div class="p" style="left:112px;top:100px;background:#55834d"></div>
<div class="p" style="left:156px;top:128px;height:20px;background:#bc9f57"></div>
"#;

fn overlays(cx: Scope) -> Element {
    let (first, second) = (cx.node_ref(), cx.node_ref());
    let opened = cx.signal(true);
    let beside = |anchor, placement| {
        Overlay::popover()
            .inside_window()
            .anchor(anchor)
            .placement(placement)
            .gap(4.0)
            .take_focus(false)
    };
    column()
        .direction(Direction::RightToLeft)
        .full()
        .child(
            tile(64.0, 24.0, 0xb74546)
                .absolute()
                .start(20.0)
                .top(16.0)
                .node_ref(first),
        )
        .child(
            tile(64.0, 24.0, 0xb74546)
                .absolute()
                .start(20.0)
                .top(100.0)
                .node_ref(second),
        )
        .child(overlay(
            opened,
            beside(first, Placement::BottomStart),
            |_| tile(40.0, 30.0, 0x2f6091),
        ))
        .child(overlay(
            opened,
            beside(second, Placement::AfterStart),
            |_| tile(40.0, 30.0, 0x55834d),
        ))
        .child(overlay(
            opened,
            beside(second, Placement::BottomEnd),
            |_| tile(40.0, 20.0, 0xbc9f57),
        ))
}

const STICKY: &str = r#"
<style>
  .k { direction:rtl; scroll-snap-type:x mandatory; margin:10px; width:140px; overflow-x:auto; scrollbar-width:none; background:#ebeff2 }
  .k div { display:flex; width:260px } .k i { flex:none; width:60px; height:20px; background:#55834d; margin:2px }
  .k i:nth-child(even) { background:#2f6091 } .k i:nth-child(2) { scroll-snap-align:start; scroll-margin-right:22px }
  .k i:first-child { position:sticky; right:0; background:#b74546; z-index:1; margin:2px 0 }
</style>
<div class="k"><div><i></i><i></i><i></i><i></i></div><div><i></i><i></i><i></i><i></i></div></div>
"#;

fn sticky(_: Scope) -> Element {
    let line = || {
        row()
            .width(260.0)
            .child(
                tile(60.0, 20.0, 0xb74546)
                    .shrink(0.0)
                    .margin((2.0, 0.0))
                    .sticky_start(0.0),
            )
            .children(
                [0x2f6091, 0x55834d, 0x2f6091]
                    .map(|color| tile(60.0, 20.0, color).shrink(0.0).margin(2.0)),
            )
    };
    column().padding(10.0).align(Align::Start).child(
        column()
            .direction(Direction::RightToLeft)
            .width(140.0)
            .align(Align::Start)
            .overflow_x(Overflow::Scroll)
            .scrollbar(false)
            .bg(Color::hex(0xebeff2))
            .test_id("table")
            .child(line())
            .child(line()),
    )
}

fn scroll_table(app: &mut TestApp) {
    app.scroll(test_id("table"), Point::new(40.0, 0.0));
    app.settle();
}
