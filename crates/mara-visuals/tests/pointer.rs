//! Behavior behind the pointer and window rows that a picture cannot show.

use mara_testing::{HostRequest, TestApp};
use mara_ui::prelude::*;
use mara_ui::{Cursor, CursorIcon, CursorPicture};

const CURSORS: [CursorIcon; 36] = [
    CursorIcon::Default,
    CursorIcon::Hidden,
    CursorIcon::Pointer,
    CursorIcon::Text,
    CursorIcon::VerticalText,
    CursorIcon::Crosshair,
    CursorIcon::Move,
    CursorIcon::Grab,
    CursorIcon::Grabbing,
    CursorIcon::NotAllowed,
    CursorIcon::NoDrop,
    CursorIcon::Wait,
    CursorIcon::Progress,
    CursorIcon::Help,
    CursorIcon::ContextMenu,
    CursorIcon::Cell,
    CursorIcon::Alias,
    CursorIcon::Copy,
    CursorIcon::AllScroll,
    CursorIcon::ColResize,
    CursorIcon::RowResize,
    CursorIcon::EResize,
    CursorIcon::NResize,
    CursorIcon::NeResize,
    CursorIcon::NwResize,
    CursorIcon::SResize,
    CursorIcon::SeResize,
    CursorIcon::SwResize,
    CursorIcon::WResize,
    CursorIcon::EwResize,
    CursorIcon::NsResize,
    CursorIcon::NeswResize,
    CursorIcon::NwseResize,
    CursorIcon::ZoomIn,
    CursorIcon::ZoomOut,
    CursorIcon::Default,
];

#[test]
fn every_pointer_shape_reaches_the_window() {
    let mut app = TestApp::builder().size(360.0, 20.0).build(|_| {
        row().children(
            CURSORS.map(|cursor| row().width(10.0).height(20.0).shrink(0.0).cursor(cursor)),
        )
    });
    let mut shown = CursorIcon::Default;
    for (i, want) in CURSORS.into_iter().enumerate() {
        app.clear_requests();
        app.move_to(i as f32 * 10.0 + 5.0, 10.0);
        let asked = app.requests().iter().rev().find_map(|r| match r {
            HostRequest::SetCursor(c) => Some(*c),
            _ => None,
        });
        shown = asked.unwrap_or(shown);
        assert_eq!(shown, want, "box {i}");
    }
}

#[test]
fn a_see_through_window_keeps_its_alpha_while_things_change() {
    let mut app = TestApp::builder()
        .size(100.0, 60.0)
        .clear(Color::TRANSPARENT)
        .build(|cx| {
            let right = cx.signal(false);
            row()
                .width(100.0)
                .height(60.0)
                .on_click(move || right.set(true))
                .child(
                    row()
                        .width(30.0)
                        .height(30.0)
                        .bg(Color::rgba8(255, 0, 0, 128))
                        .translate_rx(move || (if right.get() { 60.0 } else { 0.0 }, 0.0)),
                )
        });
    let alpha = |app: &mut TestApp, x| app.render().rgba_at(x, 10)[3];
    assert_eq!((alpha(&mut app, 10), alpha(&mut app, 70)), (128, 0));
    // The old place has to become see-through again, not keep its paint.
    app.click_at(5.0, 5.0);
    assert_eq!((alpha(&mut app, 10), alpha(&mut app, 70)), (0, 128));
}

#[test]
fn an_own_picture_reaches_the_window_and_makes_way_again() {
    let image = Image::from_straight_rgba8(2, 2, &[255; 16]).expect("an image");
    let brush = CursorPicture::new(image, (1.0, 1.0)).or(CursorIcon::Crosshair);
    let tile = || row().width(20.0).height(20.0);
    let mut app = TestApp::builder().size(60.0, 20.0).build({
        let brush = brush.clone();
        |_| {
            row()
                .child(tile().cursor(brush).child(tile()))
                .child(tile().cursor(CursorIcon::Grab))
        }
    });
    let asked = |app: &mut TestApp, x| {
        app.clear_requests();
        app.move_to(x, 10.0);
        let cursor = |r: &HostRequest| match r {
            HostRequest::SetCursor(icon) => Some(Cursor::Icon(*icon)),
            HostRequest::SetCursorPicture(picture) => Some(Cursor::Picture(picture.clone())),
            _ => None,
        };
        app.requests().iter().filter_map(cursor).collect::<Vec<_>>()
    };
    // The child inherits it, and staying on it asks for nothing.
    assert_eq!(asked(&mut app, 10.0), [Cursor::Picture(brush)]);
    assert_eq!(asked(&mut app, 12.0), []);
    assert_eq!(asked(&mut app, 30.0), [Cursor::Icon(CursorIcon::Grab)]);
}
