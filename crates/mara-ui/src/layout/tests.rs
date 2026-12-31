use super::*;
use crate::prelude::*;
use mara_scene::host::WindowContent;
use mara_types::WindowEvent;
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    pub(super) static MISSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn misses(run: impl FnOnce()) -> usize {
    MISSES.set(0);
    run();
    MISSES.get()
}

#[test]
fn fixed_rows_reuse_layout_when_the_window_gets_wider() {
    let slot = Rc::new(Cell::new(None));
    let out = slot.clone();
    let mut ui = Ui::new(
        move |cx| {
            let items = cx.list_signal((0..500).map(|id| (id, 20.0)).collect());
            out.set(Some(items));
            column().child(each(
                items,
                |item| item.0,
                |_, item| {
                    row()
                        .width(140.0)
                        .child(row().width(20.0).height_rx(move || item.with(|i| i.1)))
                },
            ))
        },
        UiConfig {
            size: Size::new(200.0, 300.0),
            system_fonts: false,
            ..UiConfig::default()
        },
    );
    let resized = misses(|| {
        ui.handle(WindowEvent::Resized(Size::new(350.0, 300.0)));
        ui.frame(Instant::now());
    });
    assert!(resized < 16, "{resized} cache misses for fixed-width rows");
    let edited = misses(|| {
        slot.get()
            .expect("mounted")
            .update_at(12, |item| item.1 = 26.0);
        ui.frame(Instant::now());
    });
    assert!(edited < 16, "{edited} cache misses for one changed row");
}

#[test]
fn retained_layout_matches_a_fresh_tree_after_random_edits() {
    #[derive(Clone, PartialEq)]
    struct Item {
        id: u32,
        words: usize,
        width: Sizing,
        least: Sizing,
        most: Sizing,
        pad: Length,
        size: f32,
        inline: bool,
    }

    fn item(id: u32) -> Item {
        Item {
            id,
            words: 3,
            width: 140.0.into(),
            least: auto().into(),
            most: auto().into(),
            pad: 3.0.into(),
            size: 13.0,
            inline: false,
        }
    }

    fn body(data: Signal<Vec<Item>>) -> Element {
        column()
            .overflow_y(Overflow::Scroll)
            .gap(2.0)
            .child(column().child(each(
                data,
                |item| item.id,
                |_, item| {
                    row()
                        .width_rx(move || item.with(|i| i.width))
                        .min_width_rx(move || item.with(|i| i.least))
                        .max_width_rx(move || item.with(|i| i.most))
                        .padding_rx(move || item.with(|i| Edges::from(i.pad)))
                        .font_size_rx(move || item.with(|i| i.size))
                        .align(Align::Center)
                        .gap(3.0)
                        .child(text_rx(move || {
                            item.with(|i| "some words ".repeat(i.words))
                        }))
                        .child(show(
                            move || item.with(|i| i.inline),
                            |_| row().size(9.0).bg(Color::BLACK),
                        ))
                },
            )))
    }

    fn rects(ui: &Ui) -> Vec<(taffy::geometry::Point<f32>, TSize<f32>)> {
        fn walk(ui: &Ui, node: NodeId, out: &mut Vec<(taffy::geometry::Point<f32>, TSize<f32>)>) {
            let layout = &ui.tree.nodes[node].layout;
            out.push((layout.location, layout.size));
            for &child in ui.children(node) {
                walk(ui, child, out);
            }
        }
        let mut out = Vec::new();
        walk(ui, ui.root(), &mut out);
        out
    }

    let mut items: Vec<_> = (0..5).map(item).collect();
    let mut width = 240.0;
    let mut scale = 1.0;
    let font = include_bytes!("../../../../assets/test-fonts/InterVariable.ttf");
    let config = |width, scale| UiConfig {
        size: Size::new(width, 220.0),
        scale,
        system_fonts: false,
        fonts: vec![font.to_vec()],
        ..UiConfig::default()
    };
    let slot = Rc::new(Cell::new(None));
    let out = slot.clone();
    let start = items.clone();
    let mut retained = Ui::new(
        move |cx| {
            let signal = cx.signal(start);
            out.set(Some(signal));
            body(signal)
        },
        config(width, scale),
    );
    let signal = slot.get().expect("mounted");
    let now = std::time::Instant::now();
    let mut seed = 59_u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize
    };
    for step in 0..2200 {
        let at = next() % items.len();
        match next() % 11 {
            0 => items[at].words = next() % 7 + 1,
            1 => {
                let w = next() % 160 + 30;
                items[at].width = if w % 2 == 0 {
                    (w as f32).into()
                } else {
                    pct((w % 100) as f32).into()
                };
            }
            2 => items[at].size = (next() % 7 + 10) as f32,
            3 if items.len() < 12 => items.insert(at, item(5 + step)),
            4 if items.len() > 2 => {
                items.remove(at);
            }
            5 => {
                width = (next() % 250 + 70) as f32;
                retained.handle(WindowEvent::Resized(Size::new(width, 220.0)));
            }
            6 => {
                scale = [1.0, 1.25, 1.5, 2.0][next() % 4];
                retained.handle(WindowEvent::ScaleFactorChanged(scale));
            }
            8 => {
                items[at].width = [
                    pct(100.0) - 48.0,
                    pct(40.0).clamp(50.0, pct(100.0) - 90.0),
                    min_content(),
                    max_content(),
                    fit_content(),
                ][next() % 5];
            }
            9 => {
                let bounds = [auto().into(), min_content(), max_content(), pct(30.0) + 9.0];
                items[at].least = bounds[next() % 4];
                items[at].most = bounds[next() % 4];
            }
            7 => items[at].inline = !items[at].inline,
            _ => {
                items[at].pad = if next() % 2 == 0 {
                    4.0.into()
                } else {
                    pct(3.0)
                }
            }
        }
        signal.set(items.clone());
        retained.frame(now);
        let mut fresh = Ui::new(|cx| body(cx.signal(items.clone())), config(width, scale));
        fresh.frame(now);
        let actual = rects(&retained);
        let expected = rects(&fresh);
        assert_eq!(actual.len(), expected.len(), "edit {step}");
        for (index, (got, want)) in actual.into_iter().zip(expected).enumerate() {
            assert_eq!(
                got, want,
                "rectangle {index} after edit {step} at {width}, scale {scale}"
            );
        }
    }
}
