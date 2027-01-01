//! One element turning into another, at fixed moments. The pages have their boxes, scales and
//! shares of the two pictures animated to where they should be at that moment.

use crate::{Case, case};
use mara_testing::TestApp;
use mara_ui::prelude::*;

const SECOND: (std::time::Duration, Ease) = (ms(1000), Ease::LINEAR);

/// A page that stands still `$at` into a second.
macro_rules! page {
    ($at:literal, $body:literal) => {
        concat!(
            "<style>* { animation: 1s linear ",
            $at,
            " both paused }
      .at { position: absolute } .in { transform-origin: 0 0; inset: 0 }
      .both { position: absolute; inset: 0; isolation: isolate }
      .old { mix-blend-mode: plus-lighter; animation-name: out } .new { animation-name: in }
      @keyframes out { from { opacity: 1 } to { opacity: 0 } }
      @keyframes in { from { opacity: 0 } to { opacity: 1 } }</style>",
            $body
        )
    };
}

macro_rules! card {
    ($at:literal) => {
        page!(
            $at,
            r#"<style>
      @keyframes card { from { left: 148px; top: 100px; width: 64px; height: 40px; border-radius: 6px; background: #dbeafe }
                        to { left: 20px; top: 20px; width: 160px; height: 96px; border-radius: 18px; background: #fde68a } }
      @keyframes small { from { transform: scale(1) } to { transform: scale(2.5) } }
      @keyframes large { from { transform: scale(.4) } to { transform: scale(1) } }
      @keyframes needle { from { transform: translate(16px, 124px) } to { transform: translate(180px, 52px) rotate(90deg) } }
    </style>
    <div style="position: relative; width: 240px; height: 160px">
      <div class="at" style="left: 20px; top: 128px; width: 200px; height: 12px; background: #94a3b8"></div>
      <div class="at" style="animation-name: card">
        <div class="both">
          <div class="both new"><div class="at in" style="animation-name: large">
            <div class="at" style="left: 20px; top: 20px; width: 80px; height: 40px; background: #1d4ed8"></div></div></div>
          <div class="both old"><div class="at in" style="animation-name: small">
            <div class="at" style="left: 8px; top: 8px; width: 24px; height: 24px; background: #dc2626"></div></div></div>
        </div>
      </div>
      <div class="at" style="width: 48px; height: 16px; background: #15803d; animation-name: needle"></div>
    </div>"#
        )
    };
}

macro_rules! words {
    ($at:literal) => {
        page!(
            $at,
            r#"<style>
      @keyframes place { from { transform: translate(120px, 110px) } to { transform: translate(16px, 20px) } }
      @keyframes small { from { transform: scale(1) } to { transform: scale(2) } }
      @keyframes large { from { transform: scale(.5) } to { transform: scale(1) } }
      .at { white-space: nowrap; line-height: 1.5 }
    </style>
    <div style="position: relative; width: 240px; height: 160px">
      <div class="at" style="width: 200px; height: 60px; animation-name: place">
        <div class="both">
          <div class="both new"><div class="at in" style="animation-name: large; font-size: 28px">Lake at dawn</div></div>
          <div class="both old"><div class="at in" style="animation-name: small; font-size: 14px">Lake at dawn</div></div>
        </div>
      </div>
    </div>"#
        )
    };
}

const PHOTO: &str = page!(
    "-500ms",
    r#"<style>
      @keyframes photo { from { left: 160px; top: 88px; width: 48px; height: 48px; border-radius: 24px }
                         to { left: 16px; top: 16px; width: 192px; height: 112px; border-radius: 8px } }
    </style>
    <div style="position: relative; width: 240px; height: 160px">
      <img class="at" src="assets/boxes-photo.png" style="object-fit: cover; animation-name: photo">
    </div>"#
);

const GRID: &str = page!(
    "-500ms",
    r#"<style>
      @keyframes a { from { left: 20px; top: 20px; width: 96px } to { left: 20px; top: 20px; width: 200px } }
      @keyframes b { from { left: 124px; top: 20px; width: 96px } to { left: 20px; top: 68px; width: 200px } }
      @keyframes c { from { left: 20px; top: 68px; width: 96px } to { left: 20px; top: 116px; width: 200px } }
    </style>
    <div style="position: relative; width: 240px; height: 160px">
      <div class="at" style="height: 40px; background: #0f766e; animation-name: a"></div>
      <div class="at" style="height: 40px; background: #b45309; animation-name: b"></div>
      <div class="at" style="height: 40px; background: #7c3aed; animation-name: c"></div>
    </div>"#
);

/// The browser animates the sizes themselves and so lays out the content in every frame. Its own way
/// to move a changed page, a view transition, would scale pictures of both states over each other,
/// where the same number is seen twice at two sizes. Mara does the former on purpose.
macro_rules! content {
    ($at:literal) => {
        page!(
            $at,
            r#"<style>
      @keyframes a { from { left: 8px; top: 8px; width: 64px; height: 40px } to { left: 8px; top: 8px; width: 112px; height: 64px } }
      @keyframes b { from { left: 80px; top: 8px; width: 64px; height: 40px } to { left: 128px; top: 8px; width: 104px; height: 64px } }
      @keyframes c { from { left: 8px; top: 56px; width: 64px; height: 96px } to { left: 8px; top: 80px; width: 112px; height: 72px } }
      @keyframes d { from { left: 152px; top: 56px; width: 64px; height: 48px } to { left: 128px; top: 80px; width: 96px; height: 72px } }
      .at { border-radius: 6px; color: white; line-height: 1.5; display: flex }
    </style>
    <div style="position: relative; width: 240px; height: 160px">
      <div class="at" style="background: #0f766e; animation-name: a; align-items: center; justify-content: center; font-size: 20px"><div style="width: 24px">12</div></div>
      <div class="at" style="background: #b45309; animation-name: b; align-items: flex-end; justify-content: flex-end; padding: 4px 8px"><div style="width: 44px">Dunes</div></div>
      <div class="at" style="background: #1d4ed8; animation-name: c; padding: 4px 8px; font-size: 12px"><div>A text that breaks anew</div></div>
      <div class="at" style="animation-name: d"><img src="assets/boxes-photo.png" style="object-fit: cover; width: 100%; height: 100%; border-radius: 6px"></div>
    </div>"#
        )
    };
}

const NUMBER: &str = page!(
    "-500ms",
    r#"<style>
      @keyframes n { from { left: 160px; top: 100px; width: 64px; height: 40px } to { left: 16px; top: 20px; width: 160px; height: 120px } }
    </style>
    <div style="position: relative; width: 240px; height: 160px">
      <div class="at" style="background: #0f766e; color: white; line-height: 1.5; font-size: 20px; display: flex; align-items: center; justify-content: center; animation-name: n"><div style="width: 24px">12</div></div>
    </div>"#
);

pub const CASES: &[Case] = &[
    case("moves-shared-start", cards, card!("0ms"))
        .prepare(click)
        .animation(),
    case("moves-shared-start-125", cards, card!("0ms"))
        .scale(1.25)
        .prepare(click)
        .animation(),
    case("moves-shared-middle", cards, card!("-500ms"))
        .prepare(half)
        .animation(),
    case("moves-shared-middle-125", cards, card!("-500ms"))
        .scale(1.25)
        .prepare(half)
        .animation(),
    case("moves-shared-end", cards, card!("-1000ms")).prepare(whole),
    case("moves-shared-end-125", cards, card!("-1000ms"))
        .scale(1.25)
        .prepare(whole),
    case("moves-shared-text", title, words!("-500ms"))
        .text()
        .prepare(half)
        .animation(),
    case("moves-shared-text-125", title, words!("-500ms"))
        .text()
        .scale(1.25)
        .prepare(half)
        .animation(),
    case("moves-shared-photo", photo, PHOTO)
        .prepare(half)
        .animation(),
    case("moves-shared-photo-125", photo, PHOTO)
        .scale(1.25)
        .prepare(half)
        .animation(),
    case("moves-grid", grid_columns, GRID)
        .prepare(half)
        .animation(),
    case("moves-grid-125", grid_columns, GRID)
        .scale(1.25)
        .prepare(half)
        .animation(),
    case("moves-content-start", content, content!("0ms"))
        .text()
        .prepare(click)
        .animation(),
    case("moves-content-start-125", content, content!("0ms"))
        .text()
        .scale(1.25)
        .prepare(click)
        .animation(),
    case("moves-content-middle", content, content!("-500ms"))
        .text()
        .prepare(half)
        .animation(),
    case("moves-content-middle-125", content, content!("-500ms"))
        .text()
        .scale(1.25)
        .prepare(half)
        .animation(),
    case("moves-content-end", content, content!("-1000ms"))
        .text()
        .prepare(whole),
    case("moves-content-end-125", content, content!("-1000ms"))
        .text()
        .scale(1.25)
        .prepare(whole),
    case("moves-shared-number", number, NUMBER)
        .text()
        .prepare(half)
        .animation(),
    case("moves-shared-number-125", number, NUMBER)
        .text()
        .scale(1.25)
        .prepare(half)
        .animation(),
];

fn click(app: &mut TestApp) {
    app.click_at(5.0, 5.0);
}

fn half(app: &mut TestApp) {
    click(app);
    app.advance(500);
}

fn whole(app: &mut TestApp) {
    click(app);
    app.advance(1000);
}

/// Two pages that fill the window. A click opens the second one.
fn pages(
    cx: Scope,
    list: impl Fn() -> Element + 'static,
    detail: impl Fn() -> Element + 'static,
) -> Element {
    let open = cx.signal(false);
    stack()
        .width(240.0)
        .height(160.0)
        .on_click(move || open.set(true))
        .child(show_else(
            move || open.get(),
            move |_| detail(),
            move |_| list(),
        ))
}

fn at(x: f32, y: f32, width: f32, height: f32) -> Element {
    stack()
        .absolute()
        .left(x)
        .top(y)
        .width(width)
        .height(height)
}

fn page() -> Element {
    stack().width(240.0).height(160.0)
}

/// The new card is in a box that ends above where the old one was, and below a bar.
fn cards(cx: Scope) -> Element {
    pages(
        cx,
        || {
            page()
                .child(
                    at(148.0, 100.0, 64.0, 40.0)
                        .radius(6.0)
                        .bg(Color::hex(0xdbeafe))
                        .shared("card", SECOND)
                        .child(at(8.0, 8.0, 24.0, 24.0).bg(Color::hex(0xdc2626))),
                )
                .child(
                    at(16.0, 124.0, 48.0, 16.0)
                        .bg(Color::hex(0x15803d))
                        .shared("needle", SECOND),
                )
        },
        || {
            page()
                .child(
                    at(0.0, 0.0, 240.0, 120.0).overflow(Overflow::Hidden).child(
                        at(20.0, 20.0, 160.0, 96.0)
                            .radius(18.0)
                            .bg(Color::hex(0xfde68a))
                            .shared("card", SECOND)
                            .child(at(20.0, 20.0, 80.0, 40.0).bg(Color::hex(0x1d4ed8))),
                    ),
                )
                .child(
                    at(180.0, 52.0, 48.0, 16.0)
                        .bg(Color::hex(0x15803d))
                        .rotate(90.0)
                        .shared("needle", SECOND),
                )
                .child(at(20.0, 128.0, 200.0, 12.0).bg(Color::hex(0x94a3b8)))
        },
    )
}

fn title(cx: Scope) -> Element {
    let words = |size: f32, x: f32, y: f32| {
        text("Lake at dawn")
            .font_size(size)
            .line_height(1.5)
            .absolute()
            .left(x)
            .top(y)
            .shared("title", SECOND)
    };
    pages(
        cx,
        move || page().child(words(14.0, 120.0, 110.0)),
        move || page().child(words(28.0, 16.0, 20.0)),
    )
}

fn photo(cx: Scope) -> Element {
    let picture = |x: f32, y: f32, width: f32, height: f32, radius: f32| {
        image(super::backgrounds::picture("boxes-photo.png", 1))
            .fit(ImageFit::Cover)
            .absolute()
            .left(x)
            .top(y)
            .width(width)
            .height(height)
            .radius(radius)
            .shared("photo", SECOND)
    };
    pages(
        cx,
        move || page().child(picture(160.0, 88.0, 48.0, 48.0, 24.0)),
        move || page().child(picture(16.0, 16.0, 192.0, 112.0, 8.0)),
    )
}

fn grid_columns(cx: Scope) -> Element {
    let wide = cx.signal(false);
    let tile = |color| row().height(40.0).bg(Color::hex(color)).glide(SECOND);
    // In a column, so that the rows are not stretched to the window.
    let tiles = grid()
        .width(240.0)
        .padding(20.0)
        .gap(8.0)
        .grid_columns_rx(move || vec![fr(1.0); if wide.get() { 1 } else { 2 }])
        .on_click(move || wide.set(true))
        .child(tile(0x0f766e))
        .child(tile(0xb45309))
        .child(tile(0x7c3aed));
    column().child(tiles)
}

/// Boxes that get another size, with a label in the middle, one at a corner, a text that breaks
/// anew and a picture.
fn content(cx: Scope) -> Element {
    let large = cx.signal(false);
    let tile = move |color: u32, from: [f32; 4], to: [f32; 4]| {
        let now = move |i: usize| move || if large.get() { to[i] } else { from[i] };
        row()
            .absolute()
            .left_rx(now(0))
            .top_rx(now(1))
            .width_rx(now(2))
            .height_rx(now(3))
            .radius(6.0)
            .line_height(1.5)
            .color(Color::WHITE)
            .bg(Color::hex(color))
            .glide(SECOND)
    };
    page()
        .on_click(move || large.set(true))
        .child(
            tile(0x0f766e, [8.0, 8.0, 64.0, 40.0], [8.0, 8.0, 112.0, 64.0])
                .center()
                .child(text("12").font_size(20.0).width(24.0)),
        )
        .child(
            tile(0xb45309, [80.0, 8.0, 64.0, 40.0], [128.0, 8.0, 104.0, 64.0])
                .padding((4.0, 8.0))
                .align(Align::End)
                .justify(Justify::End)
                .child(text("Dunes").width(44.0)),
        )
        .child(
            tile(0x1d4ed8, [8.0, 56.0, 64.0, 96.0], [8.0, 80.0, 112.0, 72.0])
                .padding((4.0, 8.0))
                .child(
                    text("A text that breaks anew")
                        .font_size(12.0)
                        .min_width(0.0),
                ),
        )
        .child(
            tile(
                0xffffff,
                [152.0, 56.0, 64.0, 48.0],
                [128.0, 80.0, 96.0, 72.0],
            )
            .child(
                image(super::backgrounds::picture("boxes-photo.png", 1))
                    .fit(ImageFit::Cover)
                    .radius(6.0)
                    .width(pct(100.0))
                    .height(pct(100.0)),
            ),
        )
}

fn number(cx: Scope) -> Element {
    let plate = |x: f32, y: f32, width: f32, height: f32| {
        at(x, y, width, height)
            .center()
            .line_height(1.5)
            .color(Color::WHITE)
            .bg(Color::hex(0x0f766e))
            .shared("number", SECOND)
            .child(text("12").font_size(20.0).width(24.0))
    };
    pages(
        cx,
        move || page().child(plate(160.0, 100.0, 64.0, 40.0)),
        move || page().child(plate(16.0, 20.0, 160.0, 120.0)),
    )
}
