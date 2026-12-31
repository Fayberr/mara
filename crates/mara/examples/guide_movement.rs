//! Heights that follow the content, scripts under control, movements that add
//! up, and movement along a path.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let open = cx.signal(false);
    let away = cx.signal(false);

    // One handle drives both scripts, so they stay in step.
    let play = cx.playback();
    let lap = Keyframes::new(ms(2400), [(0.0, 0.0), (1.0, 1.0)])
        .ease(Ease::IN_OUT)
        .play_on(play);
    let count = Keyframes::new(ms(2400), [(0.0, 0.0), (1.0, 12.0)])
        .ease(Ease::steps(12))
        .play_on(play);
    let way = Route::new(&Path::circle(Point::new(-30.0, 0.0), 30.0)).turning();

    // Up slowly, down fast, for as long as the view stands.
    let hop = Keyframes::new(ms(700), [(0.0, 0.0), (0.6, -8.0), (1.0, 0.0)])
        .ease_at(0.0, Ease::OUT)
        .ease_at(0.6, Ease::IN)
        .forever()
        .play();

    let details = column()
        .shrink(0.0)
        .overflow(Overflow::Hidden)
        .bg(Color::hex(0xf1f5f9))
        .height_rx(move || if open.get() { auto() } else { px(0.0) })
        .transition(Transition::new([Prop::Height], ms(220), Ease::OUT))
        .child(text("As high as it needs to be, however long this text gets.").padding(12.0));

    column()
        .padding(24.0)
        .gap(14.0)
        .child(button("Details").on_click(move || open.update(|v| *v = !*v)))
        .child(details)
        .child(
            row()
                .size(24.0)
                .bg(Color::hex(0x16a34a))
                .translate_rx(move || (if away.get() { 180.0 } else { 0.0 }, 0.0))
                .transition(Transition::new([Prop::Transform], ms(600), Ease::OUT))
                // Hops while it glides: what is added counts on top.
                .add_translate_rx(move || (0.0, hop.get())),
        )
        .child(button("Over there and back").on_click(move || away.update(|v| *v = !*v)))
        .child(
            row()
                .height(80.0)
                .align(Align::Center)
                .padding_x(70.0)
                .child(
                    row()
                        .width(20.0)
                        .height(12.0)
                        .bg(Color::hex(0x6366f1))
                        .along_rx(&way, lap),
                ),
        )
        .child(text_rx(move || format!("Step {:.0} of 12", count.get())))
        .child(
            row()
                .gap(8.0)
                .child(button("Pause").on_click(move || play.pause()))
                .child(button("Go on").on_click(move || play.resume()))
                .child(button("Turn around").on_click(move || play.reverse()))
                .child(button("Again").on_click(move || play.restart())),
        )
        .child(show(move || play.ended(), |_| text("Arrived")))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Movement").size(420.0, 460.0), view)
        .run()
}
