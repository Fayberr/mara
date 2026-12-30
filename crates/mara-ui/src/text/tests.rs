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
    let shaped = ui.text.shaped_count();
    assert!(shaped >= 2 * ROWS, "every text is shaped once: {shaped}");
    for width in [420.0, 910.0, 333.0, 1200.0, 640.5] {
        frame_at(&mut ui, width);
    }
    assert_eq!(ui.text.shaped_count() - shaped, 0);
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
