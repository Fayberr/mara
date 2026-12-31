use super::*;
use crate::prelude::*;
use crate::tree::NodeKind;
use crate::ui::{Ui, UiConfig};
use mara_scene::host::WindowContent;
use mara_types::{Size, WindowEvent};
use std::time::Instant;

const INTER: &[u8] = include_bytes!("../../../../assets/test-fonts/Inter-Regular.ttf");
const MONO: &[u8] = include_bytes!("../../../../assets/test-fonts/JetBrainsMono-Regular.ttf");

/// More texts than the shared caches keep.
const ROWS: usize = 400;

fn system() -> TextSystem {
    TextSystem::with_fonts_only(vec![INTER.to_vec()])
}

/// Rows like a message list: a short line that stays one line at any width,
/// and a long one that wraps differently at each.
fn list() -> Ui {
    let config = UiConfig {
        size: Size::new(800.0, 600.0),
        fonts: vec![INTER.to_vec()],
        system_fonts: false,
        ..UiConfig::default()
    };
    Ui::new(
        |_| {
            column().children((0..ROWS).map(|i| {
                column()
                    // Its own box never changes, so a resize does not paint it again.
                    .child(row().child(text(format!("author number {i}"))))
                    .child(text(format!(
                        "message {i}: the tide comes in over the flats and the harbor \
                         fills while the boats wait for enough water to leave"
                    )))
            }))
        },
        config,
    )
}

fn frame_at(ui: &mut Ui, width: f32) {
    ui.handle(WindowEvent::Resized(Size::new(width, 600.0)));
    ui.frame(Instant::now());
}

fn most_retained(ui: &Ui) -> usize {
    let texts = ui
        .tree
        .nodes
        .iter()
        .filter_map(|(_, node)| match &node.kind {
            NodeKind::Text(text) => Some(text.retained()),
            _ => None,
        });
    texts.max().unwrap_or(0)
}

#[test]
fn resizing_shapes_nothing_again() {
    let mut ui = list();
    ui.frame(Instant::now());
    let shaped = ui.text.lock().shaped_count();
    assert!(shaped >= 2 * ROWS, "every text is shaped once: {shaped}");
    for width in [420.0, 910.0, 333.0, 1200.0, 640.5] {
        frame_at(&mut ui, width);
    }
    assert_eq!(ui.text.lock().shaped_count() - shaped, 0);
}

#[test]
fn a_node_holds_one_layout_after_a_frame() {
    let mut ui = list();
    ui.frame(Instant::now());
    assert_eq!(most_retained(&ui), 1, "after the first frame");
    for width in [420.0, 910.0, 333.0] {
        frame_at(&mut ui, width);
        assert_eq!(most_retained(&ui), 1, "at width {width}");
    }
}

/// How often fitting `node` again shapes anew.
fn shapes(system: &mut TextSystem, node: &mut TextNode, style: &TextStyle, scale: f32) -> usize {
    let before = system.shaped_count();
    node.fit(system, style, 300.0, scale);
    system.shaped_count() - before
}

#[test]
fn content_spans_style_scale_and_fonts_shape_again() {
    let mut system = system();
    let style = TextStyle::default();
    let mut node = TextNode::new("tide and harbor".into());
    assert_eq!(shapes(&mut system, &mut node, &style, 1.0), 1);
    assert_eq!(shapes(&mut system, &mut node, &style, 1.0), 0);

    node.content = "tide and ferry".into();
    node.invalidate();
    assert_eq!(shapes(&mut system, &mut node, &style, 1.0), 1, "content");

    let bold = SpanStyle {
        weight: Some(700),
        ..SpanStyle::default()
    };
    node.content = node.content.clone().with_span(0..4, bold);
    node.invalidate();
    assert_eq!(shapes(&mut system, &mut node, &style, 1.0), 1, "spans");

    let larger = TextStyle {
        size: 21.0,
        ..TextStyle::default()
    };
    node.invalidate();
    assert_eq!(shapes(&mut system, &mut node, &larger, 1.0), 1, "style");

    assert_eq!(shapes(&mut system, &mut node, &larger, 2.0), 1, "scale");

    // A new font may replace a fallback, so what was shaped is stale.
    system.register_font(MONO.to_vec());
    assert_eq!(shapes(&mut system, &mut node, &larger, 2.0), 1, "fonts");
}

const LONG: &str = "the tide comes in over the flats and the harbor fills while the boats \
                    wait for enough water to leave, and the gulls wait with them";

fn lines(layout: &TextLayout) -> Vec<String> {
    let text = layout.text();
    let shown = layout.lines().iter();
    shown.map(|l| text[l.range.clone()].to_owned()).collect()
}

/// What `spare_width` asks of an overlay's text.
fn look(node: &mut TextNode, system: &mut TextSystem, style: &TextStyle, width: f32) -> TextLayout {
    node.peek(system, style, Some(width), 1.0)
}

#[test]
fn looking_at_other_lines_leaves_the_painted_ones() {
    let (mut system, style) = (system(), TextStyle::default());
    let mut node = TextNode::new(LONG.into());
    let painted = lines(&node.fit(&mut system, &style, 300.0, 1.0));
    let other = lines(&look(&mut node, &mut system, &style, 120.0));
    assert!(other.len() > painted.len());
    assert_eq!(node.shown().map(lines), Some(painted));
}

#[test]
fn a_tooltips_text_is_painted_as_it_is_hit_tested() {
    let config = UiConfig {
        size: Size::new(400.0, 600.0),
        fonts: vec![INTER.to_vec()],
        system_fonts: false,
        ..UiConfig::default()
    };
    // Sizing a tooltip looks at its lines at other widths in between.
    let mut ui = Ui::new(
        |cx| {
            let open = cx.signal(true);
            // Low enough that the tooltip fits above it without being resized.
            // The overlay is anchored to the inner column, low enough for it
            // to fit above without being resized.
            let anchor = column()
                .child(text("anchor"))
                .child(crate::overlay::overlay(
                    open,
                    crate::overlay::Overlay::tooltip(),
                    |_| column().child(text(LONG)),
                ));
            column().padding_top(400.0).child(anchor)
        },
        config,
    );
    ui.frame(Instant::now());

    let style = TextStyle {
        color: mara_types::Color::BLACK,
        size: 14.0,
        ..TextStyle::default()
    };
    let mut fresh = system();
    let mut seen = 0;
    for (_, node) in &ui.tree.nodes {
        let NodeKind::Text(text) = &node.kind else {
            continue;
        };
        if text.content.text.as_str() != LONG {
            continue;
        }
        let width = node.layout.content_box_width();
        let shown = text.shown().expect("painted text can be hit tested");
        let constraints = Constraints {
            max_width: Some(width),
            scale: 1.0,
        };
        let new = fresh.layout(&text.content, &style, constraints);
        assert!(new.lines().len() > 1, "wraps");
        assert_eq!(lines(shown), lines(&new));
        seen += 1;
    }
    assert_eq!(seen, 1);
}

#[test]
fn a_repeated_measurement_breaks_no_lines() {
    let (mut system, style) = (system(), TextStyle::default());
    let mut node = TextNode::new(LONG.into());
    node.fit(&mut system, &style, 300.0, 1.0);
    node.measure(&mut system, &style, Some(120.0), 1.0);
    node.fit(&mut system, &style, 300.0, 1.0);
    node.measure(&mut system, &style, Some(120.0), 1.0);
    // The lines are still the painted ones, so none were broken for the answer.
    assert!(node.shown().is_some());
}

#[test]
fn the_unlimited_measurement_is_kept() {
    let (mut system, style) = (system(), TextStyle::default());
    let mut node = TextNode::new(LONG.into());
    node.fit(&mut system, &style, 300.0, 1.0);
    node.measure(&mut system, &style, Some(120.0), 1.0);
    node.measure(&mut system, &style, None, 1.0);
    for width in [100.0, 140.0, 160.0, 180.0, 200.0] {
        node.measure(&mut system, &style, Some(width), 1.0);
    }
    node.fit(&mut system, &style, 300.0, 1.0);
    node.measure(&mut system, &style, None, 1.0);
    assert!(node.shown().is_some());
}

/// A named change to something.
type Change<T> = (&'static str, fn(&mut T));

/// What a measurement says, comparable.
type Said = (Size, f32, f32, Vec<PlacedBox>);

fn said(
    node: &mut TextNode,
    system: &mut TextSystem,
    style: &TextStyle,
    width: Option<f32>,
    scale: f32,
) -> Said {
    let m = node.measure(system, style, width, scale);
    let boxes = m.boxes().to_vec();
    (m.size(), m.first_baseline(), m.min_content_width(), boxes)
}

/// One node, and what a change to it may touch.
struct Subject {
    system: TextSystem,
    /// Gets the same fonts, and only ever makes new nodes.
    fresh: TextSystem,
    node: TextNode,
    style: TextStyle,
    scale: f32,
}

impl Subject {
    fn new() -> Subject {
        // Not there at first, so that registering it changes the text.
        let style = TextStyle {
            family: "JetBrains Mono".into(),
            ..TextStyle::default()
        };
        Subject {
            system: system(),
            fresh: system(),
            node: TextNode::new(LONG.into()),
            style,
            scale: 1.0,
        }
    }

    fn said(&mut self, width: Option<f32>) -> Said {
        said(
            &mut self.node,
            &mut self.system,
            &self.style,
            width,
            self.scale,
        )
    }

    fn a_new_node_says(&mut self, width: Option<f32>) -> Said {
        let mut node = TextNode::new(self.node.content.clone());
        said(&mut node, &mut self.fresh, &self.style, width, self.scale)
    }
}

fn a_box(width: f32, height: f32) -> InlineBox {
    InlineBox {
        index: 9,
        id: 0,
        width,
        height,
        align: BoxAlign::default(),
    }
}

#[test]
fn every_change_forgets_what_was_measured() {
    let changes: [Change<Subject>; 7] = [
        ("content", |s| {
            s.node.content = "short".into();
            s.node.invalidate();
        }),
        ("spans", |s| {
            let large = SpanStyle {
                size: Some(23.0),
                ..SpanStyle::default()
            };
            s.node.content = s.node.content.clone().with_span(0..40, large);
            s.node.invalidate();
        }),
        ("style", |s| {
            s.style.size = 19.0;
            s.node.invalidate();
        }),
        // These two are noticed without being told.
        ("scale", |s| s.scale = 1.3),
        ("fonts", |s| {
            s.system.register_font(MONO.to_vec());
            s.fresh.register_font(MONO.to_vec());
        }),
        ("a new inline box", |s| {
            s.node.set_boxes(&[a_box(70.0, 40.0)])
        }),
        ("an inline box's size", |s| {
            s.node.set_boxes(&[a_box(70.0, 40.0)]);
            s.said(Some(120.0));
            s.node.set_boxes(&[a_box(90.0, 55.0)]);
        }),
    ];
    for (cause, change) in changes {
        let mut subject = Subject::new();
        let before = subject.said(Some(120.0));
        assert!(
            subject.node.remembered() > 0,
            "{cause}: nothing to go stale"
        );
        change(&mut subject);
        let after = subject.said(Some(120.0));
        assert_ne!(after, before, "{cause}: the change shows");
        assert_eq!(after, subject.a_new_node_says(Some(120.0)), "{cause}");
        // Also when it comes out of the memory.
        assert_eq!(subject.said(Some(120.0)), after, "{cause}: again");
    }
}

/// A small fixed sequence, so that a failure can be run again.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) as usize % n
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

/// What a fitted layout shows.
type Drawn = (Size, Vec<mara_text::LineInfo>, Vec<PlacedBox>);

fn drawn(layout: &TextLayout) -> Drawn {
    (
        layout.size(),
        layout.lines().to_vec(),
        layout.boxes().to_vec(),
    )
}

#[test]
fn any_order_of_questions_is_answered_like_a_new_node() {
    let contents = [
        LONG,
        "short",
        "a first line\nand a second one, long enough to wrap when it has to",
        "words שלום עולם and more words to wrap them around",
        "",
    ];
    // Few, so that they are asked again and come out of the memory.
    let widths = [None, Some(60.0), Some(120.0), Some(240.5), Some(900.0)];
    let mut random = Random(0x5eed);
    let mut recalled = 0;
    let mut s = Subject::new();
    for step in 0..6000 {
        let width = random.pick(&widths);
        let context = format!(
            "step {step}, width {width:?}, scale {}, {:?} {:?}",
            s.scale, s.node.content.text, s.style.align
        );
        match random.below(24) {
            0 => {
                s.node.content = random.pick(&contents).into();
                s.node.invalidate();
            }
            1 => {
                s.style.size = random.pick(&[12.0, 14.0, 19.0]);
                s.style.align = random.pick(&[TextAlign::Start, TextAlign::Center]);
                s.node.invalidate();
            }
            2 => s.scale = random.pick(&[1.0, 1.25, 2.0]),
            3 if step % 5 == 0 => {
                s.system.register_font(MONO.to_vec());
                s.fresh.register_font(MONO.to_vec());
            }
            4 if s.node.content.text.len() > 9 => {
                let size = random.pick(&[(30.0, 12.0), (80.0, 40.0)]);
                let boxes = [a_box(size.0, size.1)];
                let count = random.below(2);
                s.node.set_boxes(&boxes[..count]);
            }
            5..=7 => {
                let width = width.unwrap_or(400.0);
                let moved = s.node.fit(&mut s.system, &s.style, width, s.scale);
                let mut node = TextNode::new(s.node.content.clone());
                let new = node.fit(&mut s.fresh, &s.style, width, s.scale);
                assert_eq!(drawn(&moved), drawn(&new), "fit: {context}");
                assert_eq!(s.node.shown().map(drawn), Some(drawn(&new)), "{context}");
            }
            8 => {
                let shown = s.node.shown().map(drawn);
                let peeked = s.node.peek(&mut s.system, &s.style, width, s.scale);
                let node = TextNode::new(s.node.content.clone());
                let new = node.peek(&mut s.fresh, &s.style, width, s.scale);
                assert_eq!(drawn(&peeked), drawn(&new), "peek: {context}");
                assert_eq!(s.node.shown().map(drawn), shown, "peek moved: {context}");
            }
            _ => {
                let held = s.node.remembered();
                let lines = s.node.shown().map(drawn);
                assert_eq!(s.said(width), s.a_new_node_says(width), "{context}");
                // Painted lines that stayed mean the answer was remembered or free.
                recalled += usize::from(held > 0 && lines.is_some() && s.node.shown().is_some());
            }
        }
        assert!(s.node.remembered() <= ANSWERS && s.node.retained() <= 1);
    }
    assert!(recalled > 200, "the memory was hardly used: {recalled}");
}

/// Everything a view below can change from outside.
#[derive(Clone, Copy, Debug)]
struct Look {
    words: &'static str,
    size: f32,
    span_size: f32,
    box_width: f32,
    column: f32,
    scale: f32,
}

/// Every text of the window: its box, and the lines it shows.
fn seen(ui: &Ui) -> Vec<String> {
    let mut texts: Vec<String> = ui
        .tree
        .nodes
        .iter()
        .filter_map(|(_, node)| match &node.kind {
            NodeKind::Text(text) => Some(format!(
                "{:?} {:?} {:?}",
                text.content.text.as_str(),
                node.layout.size,
                text.shown().map(drawn),
            )),
            _ => None,
        })
        .collect();
    texts.sort();
    texts
}

struct Page {
    ui: Ui,
    set: Box<dyn Fn(Look)>,
}

fn page(look: Look, fonts: Vec<Vec<u8>>) -> Page {
    let signals = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = signals.clone();
    let config = UiConfig {
        size: Size::new(600.0, 2000.0),
        scale: look.scale,
        fonts,
        system_fonts: false,
        ..UiConfig::default()
    };
    let ui = Ui::new(
        move |cx| {
            let words = cx.signal(look.words);
            let size = cx.signal(look.size);
            let span_size = cx.signal(look.span_size);
            let box_width = cx.signal(look.box_width);
            let column_width = cx.signal(look.column);
            out.set(Some((words, size, span_size, box_width, column_width)));
            column()
                .width_rx(column_width)
                .child(
                    text_rx(move || words.get())
                        .font_family("JetBrains Mono")
                        .font_size_rx(size),
                )
                .child(rich_text_rx(move || {
                    [
                        span("a run of words that wraps over lines ").size(span_size.get()),
                        inline(row().width_rx(box_width).height(20.0)),
                        span(" and more words after the box, to wrap once more"),
                    ]
                }))
        },
        config,
    );
    let (words, size, span_size, box_width, column_width) = signals.get().expect("the view ran");
    let set = Box::new(move |l: Look| {
        words.set(l.words);
        size.set(l.size);
        span_size.set(l.span_size);
        box_width.set(l.box_width);
        column_width.set(l.column);
    });
    let mut page = Page { ui, set };
    page.ui.frame(Instant::now());
    page
}

#[test]
fn changes_through_the_tree_leave_nothing_measured_before() {
    let mut look = Look {
        words: LONG,
        size: 14.0,
        span_size: 14.0,
        box_width: 30.0,
        column: 180.0,
        scale: 1.0,
    };
    let mut fonts = vec![INTER.to_vec()];
    let mut old = page(look, fonts.clone());
    let changes: [Change<Look>; 7] = [
        ("width", |l| l.column = 230.0),
        ("content", |l| l.words = "only a few words here to read"),
        ("style", |l| l.size = 19.0),
        ("spans", |l| l.span_size = 18.0),
        ("inline box", |l| l.box_width = 110.0),
        ("scale", |l| l.scale = 1.25),
        // A new column width, so that the texts are asked again.
        ("fonts", |l| l.column = 200.0),
    ];
    for (cause, change) in changes {
        let before = seen(&old.ui);
        change(&mut look);
        if cause == "fonts" {
            fonts.push(MONO.to_vec());
            old.ui.text.lock().register_font(MONO.to_vec());
        }
        old.ui.handle(WindowEvent::ScaleFactorChanged(look.scale));
        (old.set)(look);
        old.ui.frame(Instant::now());
        let after = seen(&old.ui);
        assert_ne!(after, before, "{cause}: the change shows");
        assert_eq!(after, seen(&page(look, fonts.clone()).ui), "{cause}");
    }
}

#[test]
fn a_drawing_with_text_is_drawn_again_when_fonts_are_added() {
    use crate::prelude::canvas;
    let runs = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = runs.clone();
    let mut ui = crate::Ui::new(
        move |_| {
            canvas(move |p, _| {
                count.set(count.get() + 1);
                p.text("mono", mara_types::Point::ZERO);
            })
            .size(80.0)
            .font_family("JetBrains Mono, sans-serif")
        },
        crate::UiConfig {
            fonts: vec![INTER.to_vec()],
            system_fonts: false,
            ..crate::UiConfig::default()
        },
    );
    let font = |ui: &crate::Ui| {
        ui.scene()
            .ops()
            .iter()
            .find_map(|op| match op {
                mara_scene::Op::Glyphs(run) => Some(run.font),
                _ => None,
            })
            .expect("text")
    };
    ui.frame(Instant::now());
    let before = font(&ui);
    ui.frame(Instant::now());
    assert_eq!(runs.get(), 1);
    ui.text.lock().register_font(MONO.to_vec());
    ui.frame(Instant::now());
    assert_eq!(runs.get(), 2);
    assert_ne!(font(&ui), before);
}
