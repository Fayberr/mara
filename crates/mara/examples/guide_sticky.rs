//! Sticky section headers and a pinned first column, as `position: sticky`.

use mara::prelude::*;

pub fn view(_cx: Scope) -> Element {
    let mut list = column()
        .height(280.0)
        .overflow(Overflow::Scroll)
        .border(1.0, Color::hex(0x94a3b8))
        .radius(10.0)
        .bg(Color::WHITE)
        // Keeps the header's z_index inside, below the scrollbar.
        .z_index(0)
        .text_wrap(false);
    for team in ["Design", "Platform", "Support"] {
        // Each header stays inside its section: the next one pushes it out.
        let mut section = column().shrink(0.0).child(
            row()
                .width(560.0)
                .shrink(0.0)
                .padding((6.0, 12.0))
                .sticky_top(0.0)
                // Above the pinned cells that scroll up beneath it.
                .z_index(1)
                .bg(Color::hex(0x1e293b))
                .color(Color::WHITE)
                .child(text(team).bold()),
        );
        for n in 1..=8 {
            section = section.child(
                row()
                    .width(560.0)
                    .shrink(0.0)
                    .border_bottom(1.0, Color::hex(0xe2e8f0))
                    .child(
                        // Stays at the left while the row scrolls sideways.
                        text(format!("Person {n}"))
                            .width(110.0)
                            .shrink(0.0)
                            .padding((6.0, 12.0))
                            .sticky_left(0.0)
                            .bg(Color::hex(0xf1f5f9)),
                    )
                    .child(text(format!("works on {team}, desk {}", n * 7)).padding((6.0, 12.0)))
                    .child(text("reachable on weekdays from nine").padding((6.0, 12.0))),
            );
        }
        list = list.child(section);
    }
    column().padding(16.0).child(list)
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Sticky").size(420.0, 312.0), view)
        .run()
}
