use crate::{Case, Limits, case};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;

// The place is worked out by hand: half of the 120 pixels is as far as it goes, and the finger's
// 39.67 pixels past the first 8 count for 21.82, which makes 60 * 21.82 / (21.82 + 60) = 16.
const PULLED: &str = r#"
<div style="margin:12px;width:176px;height:120px;overflow:hidden;background:#d7deea">
  <div style="transform:translateY(16px)">
    <div style="height:40px;background:#b74546"></div><div style="height:40px;background:#2f6091"></div>
    <div style="height:40px;background:#55834d"></div>
  </div>
</div>
"#;

pub const CASES: &[Case] = &[
    case("scroll-pulled-past-end", pulled, PULLED).prepare(pull_down),
    case("scroll-pulled-past-end-125", pulled, PULLED).scale(1.25).prepare(pull_down),
    case("scroll-both-axes", both_axes, r#"
<style>
  .map-viewport { margin:12px; width:176px; height:112px; overflow:auto; scroll-snap-type:both mandatory }
  .map { position:relative; width:268px; height:216px; background:#ebeff2 }
  .map > div { position:absolute }
</style>
<div class="map-viewport"><div class="map">
  <div style="left:12px;top:8px;width:68px;height:68px;background:#b74546"></div>
  <div style="left:48px;top:32px;width:84px;height:64px;background:#2f6091;scroll-snap-align:start"></div>
  <div style="left:140px;top:100px;width:100px;height:68px;background:#55834d"></div>
</div></div>
"#).scale(1.25).prepare(scroll_diagonal),
    case("scroll-bar-look", bar_look, r#"
<style>
  .view { position:relative; flex:none; overflow:hidden } .view > * { position:absolute }
</style>
<div style="margin:12px;display:flex;gap:12px">
  <div class="view" style="width:102px;height:102px;border:1px solid #202632">
    <div style="left:0;top:-90px;width:60px;height:120px;background:#b74546"></div>
    <div style="left:60px;top:30px;width:130px;height:70px;background:#2f6091"></div>
    <div style="right:0;top:0;width:10px;height:100px;background:#d7deea"></div>
    <div style="left:0;bottom:0;width:90px;height:10px;background:#d7deea"></div>
    <div style="right:2px;top:45px;width:6px;height:43px;background:#78629c"></div>
    <div style="left:2px;bottom:2px;width:43px;height:6px;background:#78629c"></div>
  </div>
  <div class="view" style="width:72px;height:120px;border-radius:12px;background:#ebeff2">
    <div style="left:0;top:0;width:62px;height:40px;background:#e6ecdb"></div>
    <div style="left:0;top:40px;width:62px;height:60px;background:#dbe7f1"></div>
    <div style="left:0;top:100px;width:62px;height:140px;background:#f2e5df"></div>
    <div style="right:3px;top:3px;width:4px;height:57px;border-radius:2px;background:#55834d"></div>
  </div>
</div>
"#).prepare(scroll_bar_down),
    case("scroll-bar-look-125", bar_look, r#"
<style>
  .view { position:relative; flex:none; overflow:hidden } .view > * { position:absolute }
</style>
<div style="margin:12px;display:flex;gap:12px">
  <div class="view" style="width:102px;height:102px;border:1px solid #202632">
    <div style="left:0;top:-90px;width:60px;height:120px;background:#b74546"></div>
    <div style="left:60px;top:30px;width:130px;height:70px;background:#2f6091"></div>
    <div style="right:0;top:0;width:10px;height:100px;background:#d7deea"></div>
    <div style="left:0;bottom:0;width:90px;height:10px;background:#d7deea"></div>
    <div style="right:2px;top:45px;width:6px;height:43px;background:#78629c"></div>
    <div style="left:2px;bottom:2px;width:43px;height:6px;background:#78629c"></div>
  </div>
  <div class="view" style="width:72px;height:120px;border-radius:12px;background:#ebeff2">
    <div style="left:0;top:0;width:62px;height:40px;background:#e6ecdb"></div>
    <div style="left:0;top:40px;width:62px;height:60px;background:#dbe7f1"></div>
    <div style="left:0;top:100px;width:62px;height:140px;background:#f2e5df"></div>
    <div style="right:3px;top:3px;width:4px;height:57px;border-radius:2px;background:#55834d"></div>
  </div>
</div>
"#).scale(1.25).prepare(scroll_bar_down),
    case("scroll-linked-effects", effects, r#"
<style>
  .scene { position:relative; margin:12px; width:192px; height:120px; background:#e9e9ef }
  .front { height:120px; overflow:auto; scroll-snap-type:y mandatory }
  .front > div { height:48px }
  .fade { position:absolute; inset:0 0 auto; height:12px; background:linear-gradient(#e9e9ef, #e9e9ef00) }
</style>
<div class="scene">
  <div style="position:absolute;left:124px;top:60px;transform:translateY(-12px);width:48px;height:36px;background:#bc9f57"></div>
  <div class="front">
    <div><aside style="width:68px;height:36px;background:#b74546"></aside></div>
    <div style="scroll-snap-align:start"><aside style="width:84px;height:32px;background:#2f6091"></aside></div>
    <div><aside style="width:76px;height:40px;background:#55834d"></aside></div>
    <div><aside style="margin-left:20px;width:52px;height:20px;background:#78629c"></aside></div>
    <div></div>
  </div>
  <div class="fade"></div>
  <div style="position:absolute;right:4px;top:4px;width:36px;height:4px;background:#202632"></div>
</div>
"#).prepare(scroll_effects),
    case("scroll-nested-handoff", nested, r#"
<style>
  .outer { margin:12px; width:180px; height:124px; overflow:auto; scroll-snap-type:y mandatory; background:#ebeff2 }
  .inner { margin-left:12px; width:108px; height:80px; overflow:auto; scroll-snap-type:y mandatory }
</style>
<div class="outer">
  <div style="height:16px;background:#bc9f57"></div>
  <div class="inner" style="scroll-snap-align:start">
    <div style="height:32px;background:#b74546"></div>
    <div style="height:40px;background:#2f6091;scroll-snap-align:start"></div>
    <div style="height:40px;background:#55834d"></div>
  </div>
  <div style="margin-left:36px;width:120px;height:100px;background:#78629c"></div>
</div>
"#).prepare(scroll_nested),
    case("scroll-snap-items", snap_items, r#"
<style>
  .strip { width:60px; height:132px; box-sizing:border-box; padding:10px 6px; scroll-padding:10px 0; border:1px solid #202632;
    background:#ebeff2; overflow:auto; scroll-snap-type:y mandatory; display:flex; flex-direction:column; gap:8px }
  .strip > div { flex:none; height:51px; background:#b74546 }
  .strip > div:nth-child(3n + 2) { height:70px; background:#2f6091 }
  .strip > div:nth-child(3n) { height:43px; background:#55834d }
</style>
<div style="margin:12px;display:flex;gap:12px">
  <div class="strip"><div></div><div></div><div style="scroll-snap-align:start"></div><div></div><div></div><div></div></div>
  <div class="strip"><div></div><div></div><div style="scroll-snap-align:center"></div><div></div><div></div><div></div></div>
  <div class="strip"><div></div><div></div><div></div><div style="scroll-snap-align:end"></div><div></div><div></div></div>
</div>
"#).prepare(scroll_to_items),
    case("scroll-snap-items-125", snap_items, r#"
<style>
  .strip { width:60px; height:132px; box-sizing:border-box; padding:10px 6px; scroll-padding:10px 0; border:1px solid #202632;
    background:#ebeff2; overflow:auto; scroll-snap-type:y mandatory; display:flex; flex-direction:column; gap:8px }
  .strip > div { flex:none; height:51px; background:#b74546 }
  .strip > div:nth-child(3n + 2) { height:70px; background:#2f6091 }
  .strip > div:nth-child(3n) { height:43px; background:#55834d }
</style>
<div style="margin:12px;display:flex;gap:12px">
  <div class="strip"><div></div><div></div><div style="scroll-snap-align:start"></div><div></div><div></div><div></div></div>
  <div class="strip"><div></div><div></div><div style="scroll-snap-align:center"></div><div></div><div></div><div></div></div>
  <div class="strip"><div></div><div></div><div></div><div style="scroll-snap-align:end"></div><div></div><div></div></div>
</div>
"#).scale(1.25).prepare(scroll_to_items),
    case("scroll-sticky-sections", sticky_sections, r#"
<style>
  .scene { margin:12px; width:200px; height:136px; border:2px solid #4a4f5c; border-radius:12px; overflow:auto;
    scroll-snap-type:both mandatory; scrollbar-width:none; line-height:normal }
  .content { position:relative; width:300px; background:#ffffff }
  .head { position:sticky; top:0; z-index:1; height:24px; padding:3px 10px; color:#ffffff }
  .line { display:flex; height:24px; align-items:center; border-bottom:1px solid #d6d9e0 }
  .pin { position:sticky; left:0; flex:none; width:48px; height:100%; display:flex; align-items:center; justify-content:center;
    background:#e8d8b0; margin-right:8px }
  .total { position:sticky; bottom:4px; left:6px; z-index:2; width:120px; height:22px; padding:2px 10px; border-radius:11px;
    background:#2f7d4f; color:#ffffff }
  .mark { position:absolute; left:40px; top:109px; width:1px; height:1px; scroll-snap-align:start }
</style>
<div class="scene"><div class="content">
    <div><div class="head" style="background:#b74546">Section A</div>
      <div class="line"><div class="pin">A1</div>row 1 of section A</div>
      <div class="line"><div class="pin">A2</div>row 2 of section A</div>
      <div class="line"><div class="pin">A3</div>row 3 of section A</div>
      <div class="line"><div class="pin">A4</div>row 4 of section A</div>
    </div>
    <div><div class="head" style="background:#2f6091">Section B</div>
      <div class="line"><div class="pin">B1</div>row 1 of section B</div>
      <div class="line"><div class="pin">B2</div>row 2 of section B</div>
      <div class="line"><div class="pin">B3</div>row 3 of section B</div>
      <div class="line"><div class="pin">B4</div>row 4 of section B</div>
    </div>
  <div class="total">8 rows</div>
  <div class="mark"></div>
</div></div>
"#).text().loosen(Limits { off_pixels: 0.009, mean: 0.65 },
    "Every box edge coincides. Inter's glyph coverage and the smoothing of the rounded clip corners differ.")
    .prepare(scroll_sticky_sections),
    case("scroll-sticky-table", sticky_table, r#"
<style>
  .scene { margin:12px; width:200px; height:136px; border:1px solid #4a4f5c; overflow:auto;
    scroll-snap-type:both mandatory; scrollbar-width:none; line-height:normal }
  .table { position:relative; width:288px }
  .tr { display:flex; height:22px; background:#ffffff }
  .tr > div { flex:none; width:48px; height:22px; padding:2px 6px; border-right:1px solid #c9cdd6; border-bottom:1px solid #c9cdd6; background:#ffffff }
  .top, .bottom { position:sticky; z-index:2 }
  .top { top:0 } .bottom { bottom:0 }
  .top > div, .bottom > div { background:#d7deea }
  .tr > .first, .tr > .last { position:sticky; z-index:1; background:#f0e6cc }
  .first { left:0 } .last { right:0 }
  .mark { position:absolute; left:30px; top:52px; width:1px; height:1px; scroll-snap-align:start }
</style>
<div class="scene"><div class="table">
  <div class="tr top"><div class="first">A0</div><div class="">B0</div><div class="">C0</div><div class="">D0</div><div class="">E0</div><div class="last">F0</div></div>
  <div class="tr "><div class="first">A1</div><div class="">B1</div><div class="">C1</div><div class="">D1</div><div class="">E1</div><div class="last">F1</div></div>
  <div class="tr "><div class="first">A2</div><div class="">B2</div><div class="">C2</div><div class="">D2</div><div class="">E2</div><div class="last">F2</div></div>
  <div class="tr "><div class="first">A3</div><div class="">B3</div><div class="">C3</div><div class="">D3</div><div class="">E3</div><div class="last">F3</div></div>
  <div class="tr "><div class="first">A4</div><div class="">B4</div><div class="">C4</div><div class="">D4</div><div class="">E4</div><div class="last">F4</div></div>
  <div class="tr "><div class="first">A5</div><div class="">B5</div><div class="">C5</div><div class="">D5</div><div class="">E5</div><div class="last">F5</div></div>
  <div class="tr "><div class="first">A6</div><div class="">B6</div><div class="">C6</div><div class="">D6</div><div class="">E6</div><div class="last">F6</div></div>
  <div class="tr "><div class="first">A7</div><div class="">B7</div><div class="">C7</div><div class="">D7</div><div class="">E7</div><div class="last">F7</div></div>
  <div class="tr "><div class="first">A8</div><div class="">B8</div><div class="">C8</div><div class="">D8</div><div class="">E8</div><div class="last">F8</div></div>
  <div class="tr bottom"><div class="first">A9</div><div class="">B9</div><div class="">C9</div><div class="">D9</div><div class="">E9</div><div class="last">F9</div></div>
  <div class="mark"></div>
</div></div>
"#).text().prepare(scroll_sticky_table),
    case("scroll-pager-in-flight", pager, "")
        .own("The frame is taken 64 ms into Mara's scroll easing after an arrow press.")
        .animation().prepare(start_paging),
    case("scroll-virtual-append", long_list, "")
        .own("Jumping to a distant mounted row and preserving its position through list mutations uses Mara's virtual-list lifecycle.")
        .prepare(update_long_list),
];

fn tile(width: f32, height: f32, fill: u32) -> Element {
    row().width(width).height(height).bg(Color::hex(fill))
}

fn both_axes(_: Scope) -> Element {
    column().padding(12.0).child(
        column()
            .width(176.0)
            .height(112.0)
            .overflow(Overflow::Scroll)
            .scrollbar(false)
            .test_id("map")
            .child(
                column()
                    .width(268.0)
                    .height(216.0)
                    .shrink(0.0)
                    .bg(Color::hex(0xebeff2))
                    .child(tile(68.0, 68.0, 0xb74546).absolute().left(12.0).top(8.0))
                    .child(tile(84.0, 64.0, 0x2f6091).absolute().left(48.0).top(32.0))
                    .child(
                        tile(100.0, 68.0, 0x55834d)
                            .absolute()
                            .left(140.0)
                            .top(100.0),
                    ),
            ),
    )
}

fn scroll_diagonal(app: &mut TestApp) {
    app.scroll(test_id("map"), Point::new(-48.0, -32.0));
    app.settle();
}

fn effects(cx: Scope) -> Element {
    let scroll = cx.scroll_handle();
    column().padding(12.0).child(
        column()
            .width(192.0)
            .height(120.0)
            .bg(Color::hex(0xe9e9ef))
            .child(
                tile(48.0, 36.0, 0xbc9f57)
                    .absolute()
                    .left(124.0)
                    .top_rx(move || 60.0 - scroll.offset().y * 0.25)
                    .test_id("slow-layer"),
            )
            .child(
                column()
                    .full()
                    .overflow_y(Overflow::Scroll)
                    .scroll_handle(scroll)
                    .scrollbar(false)
                    .test_id("front")
                    .children([
                        row()
                            .height(48.0)
                            .shrink(0.0)
                            .child(tile(68.0, 36.0, 0xb74546)),
                        row()
                            .height(48.0)
                            .shrink(0.0)
                            .child(tile(84.0, 32.0, 0x2f6091)),
                        row()
                            .height(48.0)
                            .shrink(0.0)
                            .child(tile(76.0, 40.0, 0x55834d)),
                        row().height(48.0).shrink(0.0).child(show(
                            move || scroll.offset().y + scroll.info().viewport.height > 144.0,
                            |_| {
                                tile(52.0, 20.0, 0x78629c)
                                    .margin_left(20.0)
                                    .test_id("revealed")
                            },
                        )),
                        row().height(48.0).shrink(0.0),
                    ]),
            )
            .child(
                row()
                    .absolute()
                    .left(0.0)
                    .right(0.0)
                    .top(0.0)
                    .height(12.0)
                    .pointer_events(false)
                    .opacity_rx(move || (scroll.offset().y / 24.0).min(1.0))
                    .bg(linear_gradient(
                        180.0,
                        [Color::hex(0xe9e9ef), Color::hex(0xe9e9ef).with_alpha(0.0)],
                    )),
            )
            .child(
                row()
                    .absolute()
                    .right(4.0)
                    .top(4.0)
                    .height(4.0)
                    .bg(Color::hex(0x202632))
                    .width_rx(move || scroll.offset().y * 0.75)
                    .test_id("progress"),
            ),
    )
}

fn scroll_effects(app: &mut TestApp) {
    app.scroll(test_id("front"), -48.0);
    app.settle();
}

fn nested(_: Scope) -> Element {
    column().padding(12.0).child(
        column()
            .width(180.0)
            .height(124.0)
            .bg(Color::hex(0xebeff2))
            .overflow_y(Overflow::Scroll)
            .scrollbar(false)
            .test_id("outer")
            .child(tile(180.0, 16.0, 0xbc9f57).shrink(0.0))
            .child(
                column()
                    .width(108.0)
                    .height(80.0)
                    .margin_left(12.0)
                    .shrink(0.0)
                    .overflow_y(Overflow::Scroll)
                    .scrollbar(false)
                    .test_id("inner")
                    .child(tile(108.0, 32.0, 0xb74546).shrink(0.0))
                    .child(tile(108.0, 40.0, 0x2f6091).shrink(0.0))
                    .child(tile(108.0, 40.0, 0x55834d).shrink(0.0)),
            )
            .child(tile(120.0, 100.0, 0x78629c).margin_left(36.0).shrink(0.0)),
    )
}

fn scroll_nested(app: &mut TestApp) {
    app.scroll(test_id("inner"), -32.0);
    app.scroll(test_id("inner"), -16.0);
    app.settle();
}

fn pager(cx: Scope) -> Element {
    let scroll = cx.scroll_handle();
    column()
        .padding(12.0)
        .align(Align::Start)
        .gap(8.0)
        .child(
            row()
                .width(144.0)
                .height(80.0)
                .overflow_x(Overflow::Scroll)
                .scrollbar(false)
                .scroll_handle(scroll)
                .test_id("pager")
                .children([0xb74546, 0x2f6091, 0x55834d].map(|color| {
                    row()
                        .width(144.0)
                        .height(80.0)
                        .shrink(0.0)
                        .bg(Color::hex(color))
                        .child(tile(32.0, 20.0, 0xf1dfc2).margin((8.0, 12.0)))
                })),
        )
        .child(
            row()
                .width(144.0)
                .gap(8.0)
                .align(Align::Center)
                .child(
                    arrow("M9 2 L3 8 L9 14 Z")
                        .test_id("previous")
                        .on_click(move || scroll.scroll_by(Point::new(-144.0, 0.0))),
                )
                .children((0..3).map(move |page| {
                    row()
                        .size(8.0)
                        .radius(4.0)
                        .test_id(format!("dot-{page}"))
                        .bg_rx(move || {
                            if (scroll.offset().x / 144.0).round() as u32 == page {
                                Color::hex(0x202632)
                            } else {
                                Color::hex(0xc0c8d1)
                            }
                        })
                        .on_click(move || scroll.scroll_to(Point::new(page as f32 * 144.0, 0.0)))
                }))
                .child(
                    arrow("M3 2 L9 8 L3 14 Z")
                        .test_id("next")
                        .on_click(move || scroll.scroll_by(Point::new(144.0, 0.0))),
                ),
        )
}

fn arrow(shape: &'static str) -> Element {
    svg_path(shape)
        .view_box(0.0, 0.0, 12.0, 16.0)
        .fill(Color::hex(0x202632))
        .width(12.0)
        .height(16.0)
}

fn start_paging(app: &mut TestApp) {
    app.click(test_id("next"));
    app.advance(64);
}

fn long_list(cx: Scope) -> Element {
    let scroll = cx.scroll_handle();
    let rows = cx.signal(
        (0..10_000_u32)
            .map(|i| (i, 20.0 + (i % 3) as f32 * 4.0))
            .collect::<Vec<_>>(),
    );
    column()
        .padding(8.0)
        .gap(4.0)
        .child(
            row()
                .gap(8.0)
                .child(
                    text("Jump")
                        .test_id("jump")
                        .on_click(move || scroll.scroll_to_index(9900)),
                )
                .child(text("Grow above").test_id("grow-above").on_click(move || {
                    rows.update(|rows| rows[9899].1 += 36.0);
                }))
                .child(text("Load more").test_id("append").on_click(move || {
                    rows.update(|rows| {
                        let start = rows.len() as u32;
                        rows.extend((start..start + 100).map(|id| (id, 24.0)));
                    });
                })),
        )
        .child(
            virtual_list(
                rows,
                24.0,
                |row| row.0,
                |_, entry| {
                    let id = entry.get_untracked().0;
                    row()
                        .height_rx(move || entry.get().1)
                        .padding_left(8.0)
                        .align(Align::Center)
                        .bg(Color::hex([0xf2e5df, 0xdbe7f1, 0xe6ecdb][id as usize % 3]))
                        .test_id(format!("entry-{id}"))
                        .child(text(format!("Entry {id}")))
                },
            )
            .height(112.0)
            .scrollbar(false)
            .scroll_handle(scroll)
            .test_id("virtual-entries"),
        )
}

fn update_long_list(app: &mut TestApp) {
    app.click(test_id("jump"));
    app.advance(100);
    app.scroll(test_id("virtual-entries"), -8.0);
    app.click(test_id("grow-above"));
    app.click(test_id("append"));
    app.settle();
}

/// Square bars over the content of one box, a round one beside that of the other.
fn bar_look(_: Scope) -> Element {
    row()
        .padding(12.0)
        .gap(12.0)
        .align(Align::Start)
        .child(
            column()
                .width(102.0)
                .height(102.0)
                .border(1.0, Color::hex(0x202632))
                .overflow(Overflow::Scroll)
                .scrollbar_style(
                    ScrollbarStyle::new()
                        .thickness(6.0)
                        .radius(0.0)
                        .color(Color::hex(0x78629c))
                        .track(Color::hex(0xd7deea))
                        .always(true),
                )
                .test_id("square")
                .child(tile(60.0, 120.0, 0xb74546).shrink(0.0))
                .child(tile(130.0, 70.0, 0x2f6091).margin_left(60.0).shrink(0.0)),
        )
        .child(
            column()
                .width(72.0)
                .height(120.0)
                .radius(12.0)
                .bg(Color::hex(0xebeff2))
                .overflow_y(Overflow::Scroll)
                .scrollbar_style(
                    ScrollbarStyle::new()
                        .thickness(4.0)
                        .inset(3.0)
                        .color(Color::hex(0x55834d))
                        .always(true),
                )
                .scrollbar_gutter(true)
                .children(
                    [(40.0, 0xe6ecdb), (60.0, 0xdbe7f1), (140.0, 0xf2e5df)].map(
                        |(height, fill)| row().height(height).shrink(0.0).bg(Color::hex(fill)),
                    ),
                ),
        )
}

fn scroll_bar_down(app: &mut TestApp) {
    app.scroll(test_id("square"), -1000.0);
    app.move_to(220.0, 150.0);
    app.settle();
}

/// Strips whose items rest at the start, in the middle and at the end.
fn snap_items(_: Scope) -> Element {
    let strip = |name: &'static str, align: SnapAlign| {
        column()
            .width(60.0)
            .height(132.0)
            .padding((10.0, 6.0))
            .gap(8.0)
            .border(1.0, Color::hex(0x202632))
            .bg(Color::hex(0xebeff2))
            .overflow_y(Overflow::Scroll)
            .scrollbar(false)
            .scroll_snap(Snap::Always)
            .test_id(name)
            .children((0..6).map(move |i| {
                let (height, color) = [(51.0, 0xb74546), (70.0, 0x2f6091), (43.0, 0x55834d)][i % 3];
                row()
                    .height(height)
                    .shrink(0.0)
                    .bg(Color::hex(color))
                    .snap_to(align)
            }))
    };
    row()
        .padding(12.0)
        .gap(12.0)
        .child(strip("start", SnapAlign::Start))
        .child(strip("center", SnapAlign::Center))
        .child(strip("end", SnapAlign::End))
}

fn scroll_to_items(app: &mut TestApp) {
    // Near the item, not on it.
    app.scroll(test_id("start"), -125.0);
    app.scroll(test_id("center"), -90.0);
    app.scroll(test_id("end"), -115.0);
    app.settle();
}

fn sticky_sections(_: Scope) -> Element {
    let head = |title: &'static str, color: u32| {
        row()
            .height(24.0)
            .shrink(0.0)
            .padding((3.0, 10.0))
            .sticky_top(0.0)
            .z_index(1)
            .bg(Color::hex(color))
            .color(Color::WHITE)
            .child(text(title))
    };
    let section = |letter: &'static str, color: u32, title: &'static str| {
        column()
            .shrink(0.0)
            .child(head(title, color))
            .children((1..5).map(move |n| {
                row()
                    .height(24.0)
                    .shrink(0.0)
                    .align(Align::Center)
                    .border_bottom(1.0, Color::hex(0xd6d9e0))
                    .child(
                        row()
                            .width(48.0)
                            .shrink(0.0)
                            .align_self(Align::Stretch)
                            .center()
                            .margin_right(8.0)
                            .sticky_left(0.0)
                            .bg(Color::hex(0xe8d8b0))
                            .child(text(format!("{letter}{n}"))),
                    )
                    .child(text(format!("row {n} of section {letter}")))
            }))
    };
    column().padding(12.0).child(
        column()
            .width(200.0)
            .height(136.0)
            .border(2.0, Color::hex(0x4a4f5c))
            .radius(12.0)
            .overflow(Overflow::Scroll)
            .scrollbar(false)
            .test_id("sticky")
            .child(
                column()
                    .width(300.0)
                    .shrink(0.0)
                    .bg(Color::WHITE)
                    .child(section("A", 0xb74546, "Section A"))
                    .child(section("B", 0x2f6091, "Section B"))
                    .child(
                        row()
                            .width(120.0)
                            .height(22.0)
                            .shrink(0.0)
                            .padding((2.0, 10.0))
                            .radius(11.0)
                            .sticky_bottom(4.0)
                            .sticky_left(6.0)
                            .z_index(2)
                            .bg(Color::hex(0x2f7d4f))
                            .color(Color::WHITE)
                            .child(text("8 rows")),
                    ),
            ),
    )
}

fn scroll_sticky_sections(app: &mut TestApp) {
    // One axis at a time: a mostly vertical gesture keeps to its rail.
    app.scroll(test_id("sticky"), Point::new(-40.0, 0.0));
    app.scroll(test_id("sticky"), Point::new(0.0, -108.0));
    app.settle();
}

fn sticky_table(_: Scope) -> Element {
    let line = |r: u32| {
        let ends = r == 0 || r == 9;
        let mut line = row().height(22.0).shrink(0.0).bg(Color::WHITE);
        for (c, letter) in ["A", "B", "C", "D", "E", "F"].into_iter().enumerate() {
            let mut cell = row()
                .width(48.0)
                .height(22.0)
                .shrink(0.0)
                .padding((2.0, 6.0))
                .border_right(1.0, Color::hex(0xc9cdd6))
                .border_bottom(1.0, Color::hex(0xc9cdd6))
                .bg(Color::hex(if ends { 0xd7deea } else { 0xffffff }))
                .child(text(format!("{letter}{r}")));
            if c == 0 || c == 5 {
                cell = cell.z_index(1).bg(Color::hex(0xf0e6cc));
                cell = if c == 0 {
                    cell.sticky_left(0.0)
                } else {
                    cell.sticky_right(0.0)
                };
            }
            line = line.child(cell);
        }
        match r {
            0 => line.sticky_top(0.0).z_index(2),
            9 => line.sticky_bottom(0.0).z_index(2),
            _ => line,
        }
    };
    column().padding(12.0).child(
        column()
            .width(200.0)
            .height(136.0)
            .border(1.0, Color::hex(0x4a4f5c))
            .overflow(Overflow::Scroll)
            .scrollbar(false)
            .test_id("table")
            .child(
                column()
                    .width(288.0)
                    .shrink(0.0)
                    .children((0..10).map(line)),
            ),
    )
}

fn scroll_sticky_table(app: &mut TestApp) {
    // One axis at a time: a mostly vertical gesture keeps to its rail.
    app.scroll(test_id("table"), Point::new(-30.0, 0.0));
    app.scroll(test_id("table"), Point::new(0.0, -52.0));
    app.settle();
}

fn pulled(_: Scope) -> Element {
    column().padding(12.0).child(
        column()
            .width(176.0)
            .height(120.0)
            .overflow_y(Overflow::Scroll)
            .scrollbar(false)
            .bounce(true)
            .bg(Color::hex(0xd7deea))
            .children(
                [0xb74546, 0x2f6091, 0x55834d, 0xe7b44b]
                    .map(|color| column().height(40.0).shrink(0.0).bg(Color::hex(color))),
            ),
    )
}

/// Holds the content with a finger that went down.
fn pull_down(app: &mut TestApp) {
    app.touch_down(0, 60.0, 30.0);
    app.advance(16);
    app.touch_move(0, 60.0, 77.67);
    // The finger rests, and the window with it.
    app.advance(1500);
    app.advance(16);
}
