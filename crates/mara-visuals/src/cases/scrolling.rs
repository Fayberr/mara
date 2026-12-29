use crate::{Case, case};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;

pub const CASES: &[Case] = &[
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
