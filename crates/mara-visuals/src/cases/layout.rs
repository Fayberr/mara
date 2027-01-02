use crate::{Case, Limits, case};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;

pub const CASES: &[Case] = &[case(
    "flex-row",
    view,
    r#"
    <div style="margin: 12px; display:flex; justify-content:space-between; align-items:center;
                width: 156px; height: 70px; padding: 8px; background: #ebeff2">
      <div style="width: 24px; height: 30px; background: #b74546"></div>
      <div style="width: 40px; height: 46px; background: #2f6091"></div>
      <div style="width: 18px; height: 20px; background: #55834d"></div>
    </div>
"#,
)
.size(180, 94),

    case("layout-thin-boxes-125", thin_boxes, r#"
<style>.l { display: flex; padding: 7.3px; gap: 12px } .l > div { display: flex; flex-direction: column }
  .l i { display: block; width: 60px; height: 1px; background: #0f172a }</style>
<div class="l">
  <div style="gap: 2.3px"><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i></div>
  <div><i></i><i style="background:#dc2626"></i><i></i><i style="background:#dc2626"></i><i></i><i style="background:#dc2626"></i></div>
  <div style="gap: 2.3px"><b></b><b></b><b></b><b></b><b></b><b></b><b></b><b></b></div>
</div>
<style>.l b { display: block; width: 60px; height: 0; border-top: 1px solid #0f172a }</style>
"#).size(230, 46).scale(1.25),
    case("layout-flex-flow", flex_flow, r#"
<style>
  .flow { margin: 8px; display:flex; flex-direction:column; gap:8px; align-items:start }
  .flow > div { background:#ebeff2; display:flex; gap:8px; align-items:start }
  .flow i { display:block }
  .flow i:nth-child(3n+1) { background:#b74546 }
  .flow i:nth-child(3n+2) { background:#2f6091 }
  .flow i:nth-child(3n+3) { background:#55834d }
</style>
<div class="flow">
  <div style="width:184px">
    <i style="flex:1 1 32px;height:20px"></i><i style="flex:2 1 48px;height:32px"></i><i style="width:40px;height:24px"></i>
  </div>
  <div style="width:128px">
    <i style="width:80px;height:16px"></i><i style="width:80px;height:24px"></i>
  </div>
  <div style="width:152px;flex-wrap:wrap">
    <i style="width:56px;height:16px"></i><i style="width:72px;height:24px"></i><i style="width:52px;height:28px"></i>
  </div>
</div>
"#).scale(1.25),
    case("layout-baseline-axes", baseline_axes, r#"
<div style="margin:12px;width:188px;height:72px;display:flex;align-items:baseline;justify-content:space-between;background:#ebeff2">
  <div style="font-size:14px;line-height:1;background:#bed9bb">Small</div>
  <div style="font-size:30px;line-height:1;background:#bacfe3">Big</div>
  <div style="align-self:end;width:24px;height:18px;background:#b74546"></div>
</div>
"#).text().loosen(Limits { off_pixels: 0.0085, mean: 0.65 },
    "The colored boxes and text baselines coincide. Inter's subpixel glyph coverage changes the colored fringes on the LCD glyph edges."),
    case("layout-grid-resize", grid_resize, r#"
<style>
  .cards { margin:12px; display:grid; grid-template-columns:repeat(auto-fill, minmax(60px,1fr));
           grid-auto-rows:24px; gap:8px; background:#ebeff2 }
</style>
<div class="cards">
  <div style="grid-column:span 2;background:#b74546"></div><div style="background:#2f6091"></div>
  <div style="background:#55834d"></div><div style="background:#2f6091"></div>
  <div style="background:#b74546"></div>
</div>
"#).size(220, 100),
    case("layout-reverse-dense", reverse_dense, r#"
<style>
  .area { background:#ebeff2; display:flex; gap:6px } .area i { display:block }
  .area i:nth-child(3n+1) { background:#b74546 }
  .area i:nth-child(3n+2) { background:#2f6091 }
  .area i:nth-child(3n+3) { background:#55834d }
</style>
<div style="margin:10px;display:flex;flex-wrap:wrap;gap:10px;width:220px">
  <div class="area" style="width:100px;height:62px;flex-wrap:wrap-reverse;align-items:start;align-content:start">
    <i style="width:44px;height:16px"></i><i style="width:40px;height:22px"></i><i style="width:60px;height:20px"></i>
  </div>
  <div class="area" style="width:100px;height:62px;flex-direction:column;flex-wrap:wrap-reverse;align-items:start;align-content:start">
    <i style="width:20px;height:30px"></i><i style="width:28px;height:20px"></i><i style="width:36px;height:40px"></i>
  </div>
  <div class="area" style="width:210px;display:grid;grid-template-columns:repeat(4,1fr);grid-auto-rows:16px;grid-auto-flow:row dense">
    <i style="grid-column:span 3"></i><i style="grid-column:span 2"></i><i></i><i style="grid-column:span 3"></i><i></i><i></i>
  </div>
</div>
"#),
    case("layout-reverse-dense-125", reverse_dense, r#"
<style>
  .area { background:#ebeff2; display:flex; gap:6px } .area i { display:block }
  .area i:nth-child(3n+1) { background:#b74546 }
  .area i:nth-child(3n+2) { background:#2f6091 }
  .area i:nth-child(3n+3) { background:#55834d }
</style>
<div style="margin:10px;display:flex;flex-wrap:wrap;gap:10px;width:220px">
  <div class="area" style="width:100px;height:62px;flex-wrap:wrap-reverse;align-items:start;align-content:start">
    <i style="width:44px;height:16px"></i><i style="width:40px;height:22px"></i><i style="width:60px;height:20px"></i>
  </div>
  <div class="area" style="width:100px;height:62px;flex-direction:column;flex-wrap:wrap-reverse;align-items:start;align-content:start">
    <i style="width:20px;height:30px"></i><i style="width:28px;height:20px"></i><i style="width:36px;height:40px"></i>
  </div>
  <div class="area" style="width:210px;display:grid;grid-template-columns:repeat(4,1fr);grid-auto-rows:16px;grid-auto-flow:row dense">
    <i style="grid-column:span 3"></i><i style="grid-column:span 2"></i><i></i><i style="grid-column:span 3"></i><i></i><i></i>
  </div>
</div>
"#).scale(1.25),
    case("layout-visual-order", visual_order, VISUAL_ORDER),
    case("layout-visual-order-125", visual_order, VISUAL_ORDER).scale(1.25),
    case("layout-gap-lines-grid", gap_lines_grid, GAP_LINES_GRID),
    case("layout-gap-lines-grid-125", gap_lines_grid, GAP_LINES_GRID).scale(1.25),
    case("layout-gap-lines-flow", gap_lines_flow, GAP_LINES_FLOW).size(240, 280),
    case("layout-gap-lines-flow-125", gap_lines_flow, GAP_LINES_FLOW).size(240, 280).scale(1.25),
    case("layout-gap-lines-styles", gap_lines_styles, GAP_LINES_STYLES),
    case("layout-gap-lines-styles-125", gap_lines_styles, GAP_LINES_STYLES).scale(1.25),
    case("layout-gap-lines-masonry", gap_lines_masonry, "")
        .own("This Chromium has no masonry; the lines were compared with places worked out by hand."),
    case("layout-overlap-order", overlap_order, r#"
<div style="position:relative;margin:12px;width:172px;height:116px;background:#ebeff2;display:flex;flex-direction:column">
  <div style="width:108px;height:56px;background:#b74546"></div>
  <div style="position:relative;z-index:2;margin:-12px 0 0 32px;width:100px;height:52px;background:#2f6091"></div>
  <div style="position:absolute;z-index:1;right:12px;top:24px;width:72px;height:64px;background:#55834d"></div>
</div>
"#),
    case("layout-fixed-edge", fixed_edge, r#"
<style>
  .fixed-scroll { height:160px; overflow:auto; scroll-snap-type:y mandatory }
  .fixed-scroll > div { height:64px }
</style>
<div class="fixed-scroll">
  <div style="background:#b74546"></div>
  <div style="background:#2f6091;scroll-snap-align:start"></div>
  <div style="background:#55834d"></div>
  <div style="background:#ebeff2"></div>
</div>
<div style="position:fixed;right:12px;bottom:16px;width:52px;height:28px;border-radius:8px;background:#202632"></div>
"#).prepare(scroll_fixed_edge),
    case("layout-anchors", anchors, r#"
<div style="anchor-name:--upper;position:absolute;left:20px;top:20px;width:76px;height:24px;background:#b74546"></div>
<div style="position:absolute;position-anchor:--upper;left:anchor(left);top:calc(anchor(bottom) + 4px);width:64px;height:36px;background:#2f6091"></div>
<div style="anchor-name:--lower;position:absolute;right:20px;bottom:16px;width:80px;height:24px;background:#b74546"></div>
<div style="position:absolute;position-anchor:--lower;right:anchor(right);top:calc(anchor(bottom) + 4px);position-try-fallbacks:flip-block;width:64px;height:36px;background:#55834d"></div>
"#),
    case("layout-sizing-limits", sizing_limits, r#"
<div style="width:176px;margin:12px;display:flex;flex-direction:column;align-items:start;gap:8px;background:#ebeff2">
  <div style="width:25%;min-width:60px;aspect-ratio:3;background:#b74546"></div>
  <div style="width:75%;max-width:100px;aspect-ratio:2;background:#2f6091"></div>
  <div style="width:50%;aspect-ratio:4;background:#55834d"></div>
</div>
"#),
    case("layout-calculated-sizes", calculated_sizes, r#"
<div style="margin:10px;width:220px;height:140px;box-sizing:border-box;border:1px solid #202632;background:#ebeff2;display:flex;flex-direction:column;align-items:start;gap:6px">
  <div style="width:calc(100% - 48px);height:18px;background:#b74546"></div>
  <div style="width:clamp(60px, 25%, 100px);height:18px;background:#2f6091"></div>
  <div style="width:100%;max-width:calc(50% + 20px);height:18px;background:#55834d"></div>
  <div style="min-width:clamp(20px, 10%, 40%);height:18px;background:#bc9f57"></div>
  <div style="height:calc(100% - 100px);width:40px;flex-shrink:0;border:2px solid #202632;box-sizing:border-box;background:#78629c"></div>
</div>
"#),
    case("layout-calculated-sizes-125", calculated_sizes, r#"
<div style="margin:10px;width:220px;height:140px;box-sizing:border-box;border:1px solid #202632;background:#ebeff2;display:flex;flex-direction:column;align-items:start;gap:6px">
  <div style="width:calc(100% - 48px);height:18px;background:#b74546"></div>
  <div style="width:clamp(60px, 25%, 100px);height:18px;background:#2f6091"></div>
  <div style="width:100%;max-width:calc(50% + 20px);height:18px;background:#55834d"></div>
  <div style="min-width:clamp(20px, 10%, 40%);height:18px;background:#bc9f57"></div>
  <div style="height:calc(100% - 100px);width:40px;flex-shrink:0;border:2px solid #202632;box-sizing:border-box;background:#78629c"></div>
</div>
"#).scale(1.25),
    case("layout-container-width", container_width, r#"
<style>
  .room { container-type:inline-size; background:#ebeff2; border:1px solid #202632; padding:5px; box-sizing:border-box }
  .room > div { display:flex; flex-direction:column; gap:4px }
  .room i { height:12px; width:40px; background:#b74546 } .room i + i { background:#2f6091 }
  .room i + i + i { display:none; background:#55834d }
  @container (min-width:120px) { .room > div { flex-direction:row } }
  @container (min-width:180px) { .room > div { gap:20px } .room i + i + i { display:block } }
</style>
<div style="margin:10px;width:220px;display:flex;flex-direction:column;gap:8px">
  <div class="room"><div><i></i><i></i><i></i></div></div>
  <div class="room" style="width:70%"><div><i></i><i></i><i></i></div></div>
  <div style="display:flex;gap:8px;align-items:start">
    <div class="room" style="flex:1 1 0"><div><i></i><i></i><i></i></div></div>
    <div style="width:101px;height:20px;background:#bc9f57"></div>
  </div>
</div>
"#),
    case("layout-container-width-125", container_width, r#"
<style>
  .room { container-type:inline-size; background:#ebeff2; border:1px solid #202632; padding:5px; box-sizing:border-box }
  .room > div { display:flex; flex-direction:column; gap:4px }
  .room i { height:12px; width:40px; background:#b74546 } .room i + i { background:#2f6091 }
  .room i + i + i { display:none; background:#55834d }
  @container (min-width:120px) { .room > div { flex-direction:row } }
  @container (min-width:180px) { .room > div { gap:20px } .room i + i + i { display:block } }
</style>
<div style="margin:10px;width:220px;display:flex;flex-direction:column;gap:8px">
  <div class="room"><div><i></i><i></i><i></i></div></div>
  <div class="room" style="width:70%"><div><i></i><i></i><i></i></div></div>
  <div style="display:flex;gap:8px;align-items:start">
    <div class="room" style="flex:1 1 0"><div><i></i><i></i><i></i></div></div>
    <div style="width:101px;height:20px;background:#bc9f57"></div>
  </div>
</div>
"#).scale(1.25),
    case("layout-content-sizes", content_sizes, r#"
<style>
  .sizes { margin:10px; width:120px; display:flex; flex-direction:column; gap:5px; background:#ebeff2 }
  .sizes > div { display:flex; flex-wrap:wrap; background:#dbe7f1; border:1px solid #2f6091; box-sizing:border-box }
  .sizes i { width:44px; height:12px; background:#b74546 } .sizes i + i { width:60px; background:#55834d }
</style>
<div class="sizes">
  <div style="width:min-content"><i></i><i></i></div>
  <div style="width:max-content"><i></i><i></i><i></i></div>
  <div style="width:fit-content"><i></i></div>
  <div style="width:10px;min-width:max-content"><i></i><i></i></div>
  <div style="width:200px;max-width:min-content"><i></i><i></i></div>
</div>
"#),
    case("layout-content-sizes-125", content_sizes, r#"
<style>
  .sizes { margin:10px; width:120px; display:flex; flex-direction:column; gap:5px; background:#ebeff2 }
  .sizes > div { display:flex; flex-wrap:wrap; background:#dbe7f1; border:1px solid #2f6091; box-sizing:border-box }
  .sizes i { width:44px; height:12px; background:#b74546 } .sizes i + i { width:60px; background:#55834d }
</style>
<div class="sizes">
  <div style="width:min-content"><i></i><i></i></div>
  <div style="width:max-content"><i></i><i></i><i></i></div>
  <div style="width:fit-content"><i></i></div>
  <div style="width:10px;min-width:max-content"><i></i><i></i></div>
  <div style="width:200px;max-width:min-content"><i></i><i></i></div>
</div>
"#).scale(1.25),
    case("layout-masonry", masonry, MASONRY),
    case("layout-masonry-125", masonry, MASONRY).scale(1.25),
    case("layout-masonry-rtl", masonry_rtl, MASONRY_RTL),
    case("layout-named-areas", named_areas, AREAS),
    case("layout-named-areas-125", named_areas, AREAS).scale(1.25),
];

/// The places worked out by hand: this Chromium has no masonry yet. Columns of 68 with gaps of
/// 8, the second item over the last two.
const MASONRY: &str = r#"
<style> .m { position:absolute; left:10px; top:10px } .m i { position:absolute } </style>
<div class="m">
  <i style="left:0;top:0;width:68px;height:52px;background:#b74546"></i>
  <i style="left:76px;top:0;width:144px;height:24px;background:#2f6091"></i>
  <i style="left:76px;top:32px;width:68px;height:60px;background:#55834d"></i>
  <i style="left:152px;top:32px;width:68px;height:32px;background:#bc9f57"></i>
  <i style="left:0;top:60px;width:68px;height:68px;background:#78629c"></i>
  <i style="left:152px;top:72px;width:68px;height:40px;background:#b74546"></i>
  <i style="left:76px;top:100px;width:68px;height:28px;background:#2f6091"></i>
</div>
"#;

const MASONRY_RTL: &str = r#"
<style> .m { position:absolute; left:10px; top:10px; width:220px } .m i { position:absolute } </style>
<div class="m">
  <i style="right:0;top:0;width:68px;height:52px;background:#b74546"></i>
  <i style="right:76px;top:0;width:144px;height:24px;background:#2f6091"></i>
  <i style="right:76px;top:32px;width:68px;height:60px;background:#55834d"></i>
  <i style="right:152px;top:32px;width:68px;height:32px;background:#bc9f57"></i>
  <i style="right:0;top:60px;width:68px;height:68px;background:#78629c"></i>
  <i style="right:152px;top:72px;width:68px;height:40px;background:#b74546"></i>
  <i style="right:76px;top:100px;width:68px;height:28px;background:#2f6091"></i>
</div>
"#;

const AREAS: &str = r#"
<style>
  .a { display:grid; margin:10px; width:220px; height:140px; gap:6px; background:#ebeff2;
    grid-template-columns:60px 1fr 40px; grid-template-rows:24px 1fr 20px;
    grid-template-areas:"head head head" "side main main" "side foot ." }
</style>
<div class="a">
  <i style="grid-area:main;background:#55834d"></i>
  <i style="grid-area:foot;background:#bc9f57"></i>
  <i style="grid-area:side;background:#2f6091"></i>
  <i style="grid-area:head;background:#b74546"></i>
</div>
"#;

fn tile(width: f32, height: f32, color: u32) -> Element {
    row().width(width).height(height).bg(Color::hex(color))
}

fn flex_flow(_: Scope) -> Element {
    column()
        .padding(8.0)
        .gap(8.0)
        .align(Align::Start)
        .child(
            row()
                .width(184.0)
                .gap(8.0)
                .align(Align::Start)
                .bg(Color::hex(0xebeff2))
                .child(tile(32.0, 20.0, 0xb74546).basis(32.0).grow(1.0))
                .child(tile(48.0, 32.0, 0x2f6091).basis(48.0).grow(2.0))
                .child(tile(40.0, 24.0, 0x55834d)),
        )
        .child(
            row()
                .width(128.0)
                .gap(8.0)
                .align(Align::Start)
                .bg(Color::hex(0xebeff2))
                .child(tile(80.0, 16.0, 0xb74546).shrink(1.0))
                .child(tile(80.0, 24.0, 0x2f6091).shrink(1.0)),
        )
        .child(
            row()
                .width(152.0)
                .gap(8.0)
                .align(Align::Start)
                .wrap(true)
                .bg(Color::hex(0xebeff2))
                .child(tile(56.0, 16.0, 0xb74546))
                .child(tile(72.0, 24.0, 0x2f6091))
                .child(tile(52.0, 28.0, 0x55834d)),
        )
}

const GAP_LINES_GRID: &str = r#"
<style>
  .g { display:grid; gap:12px; background:#ebeff2; row-rule:3px solid #b74546; column-rule:2px solid #2f6091 }
  .g i { background:#9aa5b1; display:block }
</style>
<div style="margin:10px;display:flex;flex-direction:column;gap:10px;width:204px">
  <div class="g" style="grid-template-columns:repeat(3,44px);grid-auto-rows:14px;padding:4px"><i></i><i style="grid-column:span 2"></i><i style="grid-row:span 2"></i><i></i><i></i><i></i></div>
  <div class="g" style="grid-template-columns:30px 50px 20px;grid-auto-rows:12px;justify-content:space-between;direction:rtl"><i></i><i></i><i></i><i style="grid-column:span 2"></i></div>
</div>
"#;

/// Between the tracks of grids, with items that cover several, and from right to left.
fn gap_lines_grid(_: Scope) -> Element {
    let area = |columns: [f32; 3], height: f32| {
        grid()
            .grid_columns(columns)
            .grid_auto_rows([height])
            .gap(12.0)
            .row_lines((3.0, Color::hex(0xb74546)))
            .column_lines((2.0, Color::hex(0x2f6091)))
            .bg(Color::hex(0xebeff2))
    };
    let item = || row().bg(Color::hex(0x9aa5b1));
    column()
        .margin(10.0)
        .gap(10.0)
        .width(204.0)
        .child(
            area([44.0; 3], 14.0)
                .padding(4.0)
                .child(item())
                .child(item().grid_column(grid_span(2)))
                .child(item().grid_row(grid_span(2)))
                .children((0..3).map(|_| item())),
        )
        .child(
            area([30.0, 50.0, 20.0], 12.0)
                .justify(Justify::SpaceBetween)
                .direction(Direction::RightToLeft)
                .children((0..3).map(|_| item()))
                .child(item().grid_column(grid_span(2))),
        )
}

const GAP_LINES_FLOW: &str = r#"
<style>
  .f { display:flex; gap:12px; background:#ebeff2; row-rule:3px solid #b74546; column-rule:2px solid #2f6091; align-items:start }
  .f i { background:#9aa5b1; display:block; width:40px; height:16px; flex:none }
</style>
<div style="margin:10px;display:flex;flex-direction:column;gap:10px;width:200px">
  <div class="f" style="padding:5px"><i></i><i style="height:26px"></i><i></i></div>
  <div class="f" style="flex-wrap:wrap;height:78px"><i></i><i style="height:10px"></i><i></i><i style="width:90px"></i><i style="width:50px;height:22px"></i></div>
  <div class="f" style="flex-wrap:wrap;direction:rtl;justify-content:center;align-content:start"><i></i><i style="height:10px"></i><i></i><i style="width:90px"></i></div>
  <div class="f" style="flex-direction:column;align-items:stretch"><i style="width:auto;height:8px"></i><i style="width:auto;height:8px"></i><i style="width:80px;height:8px"></i></div>
</div>
"#;

/// Between the items of rows and columns, and between lines that wrap.
fn gap_lines_flow(_: Scope) -> Element {
    let area = |area: Element| {
        area.gap(12.0)
            .row_lines((3.0, Color::hex(0xb74546)))
            .column_lines((2.0, Color::hex(0x2f6091)))
            .bg(Color::hex(0xebeff2))
            .align(Align::Start)
    };
    let item = |width: f32, height: f32| tile(width, height, 0x9aa5b1).shrink(0.0);
    column()
        .margin(10.0)
        .gap(10.0)
        .width(200.0)
        .child(
            area(row())
                .padding(5.0)
                .child(item(40.0, 16.0))
                .child(item(40.0, 26.0))
                .child(item(40.0, 16.0)),
        )
        .child(
            area(row())
                .wrap(true)
                .height(78.0)
                .child(item(40.0, 16.0))
                .child(item(40.0, 10.0))
                .child(item(40.0, 16.0))
                .child(item(90.0, 16.0))
                .child(item(50.0, 22.0)),
        )
        .child(
            area(row())
                .wrap(true)
                .direction(Direction::RightToLeft)
                .justify(Justify::Center)
                .align_content(Justify::Start)
                .child(item(40.0, 16.0))
                .child(item(40.0, 10.0))
                .child(item(40.0, 16.0))
                .child(item(90.0, 16.0)),
        )
        .child(
            area(column())
                .align(Align::Stretch)
                .child(item(80.0, 8.0).width(auto()))
                .child(item(80.0, 8.0).width(auto()))
                .child(item(80.0, 8.0)),
        )
}

const GAP_LINES_STYLES: &str = r#"
<style>
  .s { display:flex; gap:20px } .s i { display:block; width:34px; height:52px; background:#ebeff2 }
</style>
<div style="margin:12px;display:flex;flex-direction:column;gap:20px;width:196px;row-rule:5px groove #2f6091">
  <div class="s" style="column-rule:4px dashed #b74546"><i></i><i></i><i></i><i></i></div>
  <div class="s" style="column-rule:6px double #55834d"><i></i><i></i><i></i><i></i></div>
</div>
"#;

fn gap_lines_styles(_: Scope) -> Element {
    let bars = |line: GapLine| {
        row()
            .gap(20.0)
            .gap_lines(line)
            .children((0..4).map(|_| tile(34.0, 52.0, 0xebeff2)))
    };
    let line = |width, color| GapLine::new(width, Color::hex(color));
    column()
        .margin(12.0)
        .width(196.0)
        .gap(20.0)
        .gap_lines(line(5.0, 0x2f6091).style(BorderStyle::Groove))
        .child(bars(line(4.0, 0xb74546).style(BorderStyle::Dashed)))
        .child(bars(line(6.0, 0x55834d).style(BorderStyle::Double)))
}

fn gap_lines_masonry(_: Scope) -> Element {
    let item = |height: f32| row().height(height).bg(Color::hex(0x9aa5b1));
    grid()
        .masonry(true)
        .margin(10.0)
        .grid_columns(3)
        .gap(12.0)
        .row_lines((3.0, Color::hex(0xb74546)))
        .column_lines((2.0, Color::hex(0x2f6091)))
        .bg(Color::hex(0xebeff2))
        .child(item(30.0))
        .child(item(48.0))
        .child(item(20.0))
        .child(item(24.0))
        .child(item(18.0).grid_column(grid_span(2)))
        .child(item(20.0))
}

const VISUAL_ORDER: &str = r#"
<style>
  .area { background:#ebeff2; display:flex; gap:6px; margin:0 0 10px } .area i { display:block }
  .area i:nth-child(1) { background:#b74546 } .area i:nth-child(2) { background:#2f6091 }
  .area i:nth-child(3) { background:#55834d } .area i:nth-child(4) { background:#202632 }
</style>
<div style="margin:10px;width:200px">
  <div class="area"><i style="width:30px;height:20px;order:1"></i><i style="width:40px;height:20px"></i><i style="width:50px;height:20px;order:-1"></i><i style="width:20px;height:20px"></i></div>
  <div class="area" style="direction:rtl;gap:0"><i style="width:40px;height:30px;order:2"></i><i style="width:40px;height:20px;margin-inline-end:-12px;order:1"></i><i style="width:40px;height:24px"></i></div>
  <div class="area" style="display:grid;grid-template-columns:repeat(3,1fr);grid-auto-rows:16px"><i style="order:3"></i><i style="grid-column:span 2"></i><i style="order:-1"></i><i></i></div>
</div>
"#;

/// Children moved to the front and to the end; the later of two that overlap is on top.
fn visual_order(_: Scope) -> Element {
    let area = |area: Element| area.gap(6.0).bg(Color::hex(0xebeff2));
    column()
        .margin(10.0)
        .width(200.0)
        .gap(10.0)
        .child(
            area(row())
                .child(tile(30.0, 20.0, 0xb74546).order(1))
                .child(tile(40.0, 20.0, 0x2f6091))
                .child(tile(50.0, 20.0, 0x55834d).order(-1))
                .child(tile(20.0, 20.0, 0x202632)),
        )
        .child(
            area(row())
                .gap(0.0)
                .align(Align::Start)
                .direction(Direction::RightToLeft)
                .child(tile(40.0, 30.0, 0xb74546).order(2))
                .child(tile(40.0, 20.0, 0x2f6091).margin_end(-12.0).order(1))
                .child(tile(40.0, 24.0, 0x55834d)),
        )
        .child(
            area(grid())
                .grid_columns(3)
                .grid_auto_rows([16.0])
                .child(row().bg(Color::hex(0xb74546)).order(3))
                .child(row().bg(Color::hex(0x2f6091)).grid_column(grid_span(2)))
                .child(row().bg(Color::hex(0x55834d)).order(-1))
                .child(row().bg(Color::hex(0x202632))),
        )
}

/// New lines above and before the last ones, and a grid without holes.
fn reverse_dense(_: Scope) -> Element {
    let area = |area: Element| {
        area.gap(6.0)
            .align(Align::Start)
            .align_content(Justify::Start)
            .bg(Color::hex(0xebeff2))
    };
    let spans = [
        (3, 0xb74546),
        (2, 0x2f6091),
        (1, 0x55834d),
        (3, 0xb74546),
        (1, 0x2f6091),
        (1, 0x55834d),
    ];
    row().padding(10.0).child(
        row()
            .width(220.0)
            .gap(10.0)
            .wrap(true)
            .align(Align::Start)
            .align_content(Justify::Start)
            .child(
                area(row())
                    .width(100.0)
                    .height(62.0)
                    .wrap_reverse(true)
                    .child(tile(44.0, 16.0, 0xb74546))
                    .child(tile(40.0, 22.0, 0x2f6091))
                    .child(tile(60.0, 20.0, 0x55834d)),
            )
            .child(
                area(column())
                    .width(100.0)
                    .height(62.0)
                    .wrap_reverse(true)
                    .child(tile(20.0, 30.0, 0xb74546))
                    .child(tile(28.0, 20.0, 0x2f6091))
                    .child(tile(36.0, 40.0, 0x55834d)),
            )
            .child(
                grid()
                    .width(210.0)
                    .gap(6.0)
                    .grid_columns(4)
                    .grid_auto_rows([16.0])
                    .grid_dense(true)
                    .bg(Color::hex(0xebeff2))
                    .children(spans.map(|(span, fill)| {
                        row().grid_column(grid_span(span)).bg(Color::hex(fill))
                    })),
            ),
    )
}

fn baseline_axes(_: Scope) -> Element {
    column().padding(12.0).child(
        row()
            .width(188.0)
            .height(72.0)
            .align(Align::Baseline)
            .justify(Justify::SpaceBetween)
            .bg(Color::hex(0xebeff2))
            .child(
                text("Small")
                    .font_size(14.0)
                    .line_height(1.0)
                    .bg(Color::hex(0xbed9bb)),
            )
            .child(
                text("Big")
                    .font_size(30.0)
                    .line_height(1.0)
                    .bg(Color::hex(0xbacfe3)),
            )
            .child(tile(24.0, 18.0, 0xb74546).align_self(Align::End)),
    )
}

fn grid_resize(_: Scope) -> Element {
    column().padding(12.0).child(
        grid()
            .grid_columns(Tracks::auto_fill(60.0))
            .grid_auto_rows([24.0])
            .gap(8.0)
            .bg(Color::hex(0xebeff2))
            .child(row().bg(Color::hex(0xb74546)).grid_column(grid_span(2)))
            .child(row().bg(Color::hex(0x2f6091)).test_id("after-span"))
            .children([0x55834d, 0x2f6091, 0xb74546].map(|color| row().bg(Color::hex(color)))),
    )
}

fn overlap_order(_: Scope) -> Element {
    column().padding(12.0).child(
        column()
            .width(172.0)
            .height(116.0)
            .bg(Color::hex(0xebeff2))
            .child(tile(108.0, 56.0, 0xb74546))
            .child(
                tile(100.0, 52.0, 0x2f6091)
                    .margin_top(-12.0)
                    .margin_left(32.0)
                    .z_index(2),
            )
            .child(
                tile(72.0, 64.0, 0x55834d)
                    .absolute()
                    .right(12.0)
                    .top(24.0)
                    .z_index(1),
            ),
    )
}

fn fixed_edge(_: Scope) -> Element {
    column()
        .child(
            column()
                .full()
                .overflow_y(Overflow::Scroll)
                .scrollbar(false)
                .test_id("fixed-scroller")
                .children(
                    [0xb74546, 0x2f6091, 0x55834d, 0xebeff2]
                        .map(|color| row().height(64.0).shrink(0.0).bg(Color::hex(color))),
                ),
        )
        .child(
            tile(52.0, 28.0, 0x202632)
                .radius(8.0)
                .absolute()
                .right(12.0)
                .bottom(16.0)
                .test_id("fixed-badge"),
        )
}

fn scroll_fixed_edge(app: &mut TestApp) {
    app.scroll(test_id("fixed-scroller"), Point::new(0.0, -64.0));
    app.settle();
}

fn anchors(cx: Scope) -> Element {
    let upper = cx.node_ref();
    let lower = cx.node_ref();
    let opened = cx.signal(true);
    column()
        .child(
            tile(76.0, 24.0, 0xb74546)
                .absolute()
                .left(20.0)
                .top(20.0)
                .node_ref(upper),
        )
        .child(
            tile(80.0, 24.0, 0xb74546)
                .absolute()
                .right(20.0)
                .bottom(16.0)
                .node_ref(lower),
        )
        .child(overlay(
            opened,
            Overlay::popover()
                .inside_window()
                .anchor(upper)
                .placement(Placement::BottomStart)
                .gap(4.0),
            |_| tile(64.0, 36.0, 0x2f6091),
        ))
        .child(overlay(
            opened,
            Overlay::popover()
                .inside_window()
                .anchor(lower)
                .placement(Placement::BottomEnd)
                .gap(4.0),
            |_| tile(64.0, 36.0, 0x55834d),
        ))
}

fn calculated_sizes(_: Scope) -> Element {
    column().padding(10.0).child(
        column()
            .width(220.0)
            .height(140.0)
            .border(1.0, Color::hex(0x202632))
            .bg(Color::hex(0xebeff2))
            .align(Align::Start)
            .gap(6.0)
            .child(tile(0.0, 18.0, 0xb74546).width(pct(100.0) - 48.0))
            .child(tile(0.0, 18.0, 0x2f6091).width(pct(25.0).clamp(60.0, 100.0)))
            .child(
                tile(0.0, 18.0, 0x55834d)
                    .width(pct(100.0))
                    .max_width(pct(50.0) + 20.0),
            )
            .child(tile(0.0, 18.0, 0xbc9f57).min_width(pct(10.0).clamp(20.0, pct(40.0))))
            .child(
                tile(40.0, 0.0, 0x78629c)
                    .height(pct(100.0) - 100.0)
                    .shrink(0.0)
                    .border(2.0, Color::hex(0x202632)),
            ),
    )
}

fn container_width(_: Scope) -> Element {
    let room = || {
        by_width(|width| {
            let bars = move |bars: Element| {
                bars.gap_rx(move || if width.get() >= 180.0 { 20.0 } else { 4.0 })
                    .child(tile(40.0, 12.0, 0xb74546))
                    .child(tile(40.0, 12.0, 0x2f6091))
                    .child(show(
                        move || width.get() >= 180.0,
                        |_| tile(40.0, 12.0, 0x55834d),
                    ))
            };
            show_else(
                move || width.get() >= 120.0,
                move |_| bars(row()),
                move |_| bars(column()),
            )
        })
        .padding(5.0)
        .border(1.0, Color::hex(0x202632))
        .bg(Color::hex(0xebeff2))
    };
    column().padding(10.0).child(
        column()
            .width(220.0)
            .gap(8.0)
            .child(room())
            .child(room().width(pct(70.0)))
            .child(
                row()
                    .gap(8.0)
                    .align(Align::Start)
                    .child(room().grow(1.0).basis(0.0))
                    .child(tile(101.0, 20.0, 0xbc9f57)),
            ),
    )
}

fn content_sizes(_: Scope) -> Element {
    let boxes = |count: usize| {
        row()
            .wrap(true)
            .bg(Color::hex(0xdbe7f1))
            .border(1.0, Color::hex(0x2f6091))
            .child(tile(44.0, 12.0, 0xb74546))
            .children((1..count).map(|_| tile(60.0, 12.0, 0x55834d)))
    };
    column().padding(10.0).align(Align::Start).child(
        column()
            .width(120.0)
            .gap(5.0)
            .bg(Color::hex(0xebeff2))
            .child(boxes(2).width(min_content()))
            .child(boxes(3).width(max_content()))
            .child(boxes(1).width(fit_content()))
            .child(boxes(2).width(10.0).min_width(max_content()))
            .child(boxes(2).width(200.0).max_width(min_content())),
    )
}

fn sizing_limits(_: Scope) -> Element {
    column().padding(12.0).child(
        column()
            .width(176.0)
            .gap(8.0)
            .align(Align::Start)
            .bg(Color::hex(0xebeff2))
            .child(
                row()
                    .width(pct(25.0))
                    .min_width(60.0)
                    .aspect_ratio(3.0)
                    .bg(Color::hex(0xb74546)),
            )
            .child(
                row()
                    .width(pct(75.0))
                    .max_width(100.0)
                    .aspect_ratio(2.0)
                    .bg(Color::hex(0x2f6091)),
            )
            .child(
                row()
                    .width(pct(50.0))
                    .aspect_ratio(4.0)
                    .bg(Color::hex(0x55834d)),
            ),
    )
}

fn view(_: Scope) -> Element {
    column().padding(12.0).child(
        row()
            .justify(Justify::SpaceBetween)
            .align(Align::Center)
            .width(156.0)
            .height(70.0)
            .padding(8.0)
            .bg(Color::hex(0xebeff2))
            .child(row().width(24.0).height(30.0).bg(Color::hex(0xb74546)))
            .child(row().width(40.0).height(46.0).bg(Color::hex(0x2f6091)))
            .child(row().width(18.0).height(20.0).bg(Color::hex(0x55834d))),
    )
}

fn masonry(_: Scope) -> Element {
    column().padding(10.0).child(
        grid()
            .masonry(true)
            .grid_columns(3)
            .gap(8.0)
            .child(tile(0.0, 52.0, 0xb74546).width(auto()))
            .child(
                tile(0.0, 24.0, 0x2f6091)
                    .width(auto())
                    .grid_column(grid_span(2)),
            )
            .children(
                [
                    (60.0, 0x55834d),
                    (32.0, 0xbc9f57),
                    (68.0, 0x78629c),
                    (40.0, 0xb74546),
                    (28.0, 0x2f6091),
                ]
                .map(|(height, color)| tile(0.0, height, color).width(auto())),
            ),
    )
}

fn masonry_rtl(cx: Scope) -> Element {
    masonry(cx).direction(Direction::RightToLeft)
}

fn named_areas(_: Scope) -> Element {
    let place = |name: &'static str, color| row().grid_area(name).bg(Color::hex(color));
    column().padding(10.0).child(
        grid()
            .width(220.0)
            .height(140.0)
            .gap(6.0)
            .bg(Color::hex(0xebeff2))
            .grid_columns([60.0.into(), fr(1.0), 40.0.into()])
            .grid_rows([24.0.into(), fr(1.0), 20.0.into()])
            .grid_areas(["head head head", "side main main", "side foot ."])
            .child(place("main", 0x55834d))
            .child(place("foot", 0xbc9f57))
            .child(place("side", 0x2f6091))
            .child(place("head", 0xb74546)),
    )
}

/// Boxes that are one pixel high, with and without space between them, and
/// lines made of borders, which are as thick everywhere.
fn thin_boxes(_: Scope) -> Element {
    let thin = |color| row().width(60.0).height(1.0).bg(Color::hex(color));
    let line = || row().width(60.0).border_top(1.0, Color::hex(0x0f172a));
    let touching = (0..6).map(|n| thin(if n % 2 == 0 { 0x0f172a } else { 0xdc2626 }));
    row()
        .padding(7.3)
        .gap(12.0)
        .align(Align::Start)
        .child(column().gap(2.3).children((0..8).map(|_| thin(0x0f172a))))
        .child(column().children(touching))
        .child(column().gap(2.3).children((0..8).map(|_| line())))
}
