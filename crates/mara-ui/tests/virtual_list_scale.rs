//! What a long uniform list costs: rows mounted and layout rounds per frame.

use mara_reactive::Runtime;
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{NodeId, Point};

fn mounted(app: &TestApp) -> usize {
    let list: NodeId = app.ui().find("list").expect("list");
    let mut count = 0;
    let mut stack = vec![list];
    while let Some(node) = stack.pop() {
        if app.ui().test_id(node).as_deref() == Some("row") {
            count += 1;
        }
        stack.extend(app.ui().children(node).iter().copied());
    }
    count
}

fn spread(mut values: Vec<u64>) -> String {
    values.sort_unstable();
    format!(
        "n={} median={} min..max={}..{}",
        values.len(),
        values[values.len() / 2],
        values[0],
        values[values.len() - 1]
    )
}

#[test]
fn a_hundred_thousand_uniform_rows_mount_few_and_settle() {
    let mut app = TestApp::builder().size(200.0, 300.0).build(|cx| {
        let items = cx.signal((0..100_000u32).collect::<Vec<_>>());
        virtual_list(
            items,
            30.0,
            |i| *i,
            |_, i| row().height(30.0).test_id("row").child(text_rx(i)),
        )
        .test_id("list")
    });
    let scopes = Runtime::stats().scopes;
    let mut rows = vec![mounted(&app) as u64];
    let mut rounds = Vec::new();
    for _ in 0..60 {
        let before = app.stats().layout_passes;
        app.scroll(test_id("list"), Point::new(0.0, -137.0));
        rounds.push(app.stats().layout_passes - before);
        rows.push(mounted(&app) as u64);
    }
    assert!(rows.iter().all(|&n| n < 30), "{rows:?}");
    assert!(Runtime::stats().scopes < scopes + 40, "rows are let go");
    eprintln!("100k uniform: mounted rows {}", spread(rows));
    eprintln!("100k uniform: layout rounds per frame {}", spread(rounds));
    app.advance(3000);
    app.assert_idle();
}
