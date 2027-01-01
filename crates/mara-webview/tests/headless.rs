use mara_reactive::Scope;
use mara_scene::host::WindowContent;
use mara_scene::host::native::{NativeFocus, NativeView, Placement};
use mara_testing::{TestApp, test_id};
use mara_types::{Point, Rect, Size};
use mara_ui::prelude::*;
#[cfg(not(windows))]
use mara_webview::{Availability, Decision};
use mara_webview::{Error, Source, webview};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

#[cfg(not(windows))]
#[test]
fn fallback_keeps_the_same_view_and_rejects_unsafe_launches() {
    let mut app = TestApp::builder().size(400.0, 250.0).build(|_| {
        let view = webview("file:///private.txt").navigation_policy(|_| Decision::Deny);
        let handle = view.handle();
        assert_eq!(handle.status().get().availability, Availability::External);
        assert_eq!(
            handle.navigate("javascript:alert(1)"),
            Err(Error::InvalidUrl)
        );
        assert_eq!(handle.clear_data(), Err(Error::Unavailable));
        assert_eq!(handle.post_message("test"), Err(Error::Unavailable));
        assert_eq!(handle.navigate("https://example.test/"), Ok(()));
        assert_eq!(handle.open_outside(), Err(Error::OriginDenied));
        column().child(view)
    });
    let _ = app
        .find(test_id("webview-open-browser"))
        .expect("browser fallback button");
    app.key("Tab");
    assert_eq!(
        app.ui().focused(),
        app.find(test_id("webview-open-browser")),
    );
}

#[test]
fn refuses_oversized_and_nul_html() {
    let _app = TestApp::builder().build(|_| {
        let view = webview(Source::html("hello"));
        assert_eq!(
            view.handle().navigate(Source::html("hello\0world")),
            Err(Error::InvalidHtml)
        );
        column().child(view)
    });
}

#[derive(Debug, Default)]
struct Mock(Cell<Option<NativeFocus>>);

impl NativeView for Mock {
    unsafe fn attach(&self, _: isize, _: Arc<dyn Fn() + Send + Sync>) {}
    fn place(&self, _: Option<&Placement>) {}
    fn close(&self) {}
    fn take_focus(&self) -> Option<NativeFocus> {
        self.0.take()
    }
}

struct NativeLeaf(Rc<Mock>);

impl Leaf for NativeLeaf {
    fn measure(&mut self, _: &mut LeafCx<'_>, _: Option<f32>) -> Size {
        Size::new(120.0, 200.0)
    }
    fn paint(&mut self, _: &mut LeafCx<'_>, _: Rect, _: &mut mara_scene::Scene) {}
    fn native_view(&self) -> Option<Rc<dyn NativeView>> {
        Some(self.0.clone())
    }
}

#[test]
fn native_placement_tracks_scroll_scale_and_tab_order() {
    let native = Rc::new(Mock::default());
    let child = native.clone();
    let mut app = TestApp::builder()
        .size(400.0, 250.0)
        .scale(1.25)
        .build(move |_| {
            column()
                .child(
                    row()
                        .height(100.0)
                        .width(160.0)
                        .radius(9.0)
                        .overflow(Overflow::Scroll)
                        .test_id("scroller")
                        .child(
                            leaf(NativeLeaf(child.clone()), || ())
                                .width(120.0)
                                .height(200.0)
                                .shrink(0.0)
                                .focusable(true)
                                .test_id("native"),
                        ),
                )
                .child(text("Next").focusable(true).test_id("next"))
        });
    let views = app.ui().native_views();
    let placement = views[0].placement.as_ref().expect("visible native leaf");
    assert_eq!(placement.bounds.size(), Size::new(150.0, 250.0));
    assert_eq!(placement.visible.height, 125.0);
    assert_eq!(placement.rounded_clips.len(), 1);
    let scroller = app.find(test_id("scroller")).unwrap();
    app.ui_mut()
        .set_scroll_offset(scroller, Point::new(0.0, 40.0));
    app.advance(16);
    let views = app.ui().native_views();
    assert_eq!(views[0].placement.as_ref().unwrap().bounds.y, -50.0);
    app.key("Tab");
    let id = app.find(test_id("native")).unwrap();
    assert_eq!(app.ui().focused(), Some(id));
    native.0.set(Some(NativeFocus::Next));
    let now = app.now();
    app.ui_mut().frame(now);
    assert_eq!(app.ui().focused(), app.find(test_id("next")));
}

#[test]
fn shift_tab_from_one_view_enters_the_one_before_from_its_end() {
    let views = [Rc::new(Mock::default()), Rc::new(Mock::default())];
    let children = views.clone();
    let mut app = TestApp::builder().size(400.0, 500.0).build(move |_| {
        let view = |i: usize| {
            leaf(NativeLeaf(children[i].clone()), || ())
                .focusable(true)
                .test_id(format!("view-{i}"))
        };
        column().child(view(0)).child(view(1))
    });
    let entered = |app: &TestApp| -> Vec<bool> {
        let views = app.ui().native_views();
        let places = views.iter().filter_map(|v| v.placement.as_ref());
        places
            .filter(|p| p.focused)
            .map(|p| p.focus_backward)
            .collect()
    };
    let now = app.now();
    // The keys went to the view, so nothing here knows that shift is down.
    views[1].0.set(Some(NativeFocus::Entered));
    app.ui_mut().frame(now);
    views[1].0.set(Some(NativeFocus::Previous));
    app.ui_mut().frame(now);
    assert_eq!(app.ui().focused(), app.find(test_id("view-0")));
    assert_eq!(entered(&app), [true]);
    views[0].0.set(Some(NativeFocus::Next));
    app.ui_mut().frame(now);
    assert_eq!(app.ui().focused(), app.find(test_id("view-1")));
    assert_eq!(entered(&app), [false]);
}

#[test]
fn inline_overlay_covers_the_view_and_unmount_removes_it() {
    let controls = Rc::new(Cell::new(None));
    let capture = controls.clone();
    let mut app = TestApp::builder().size(360.0, 250.0).build(move |cx| {
        let open = cx.signal(false);
        let visible = cx.signal(true);
        let mounted = cx.signal(true);
        capture.set(Some((open, visible, mounted)));
        column()
            .child(show(mounted, move |_| {
                leaf(NativeLeaf(Rc::new(Mock::default())), || ())
                    .width(300.0)
                    .height(215.0)
                    .visible_rx(visible)
            }))
            .child(overlay(open, Overlay::dialog(), |_| {
                row().width(150.0).height(80.0).child("Dialog")
            }))
    });
    let (open, visible, mounted) = controls.get().unwrap();
    assert!(
        !app.ui().native_views()[0]
            .placement
            .as_ref()
            .unwrap()
            .covered
    );
    open.set(true);
    app.advance(300);
    assert!(
        app.ui().native_views()[0]
            .placement
            .as_ref()
            .unwrap()
            .covered
    );
    visible.set(false);
    app.advance(32);
    assert!(app.ui().native_views()[0].placement.is_none());
    mounted.set(false);
    app.advance(32);
    assert!(app.ui().native_views().is_empty());
}

#[cfg(not(windows))]
#[test]
#[ignore = "writes visual fixtures to MARA_WEBVIEW_CAPTURES"]
fn capture_browser_fallback() {
    use mara_types::{
        Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType,
        WindowEvent,
    };
    use mara_widgets::{Theme, themed};
    let out = std::path::PathBuf::from(std::env::var_os("MARA_WEBVIEW_CAPTURES").unwrap());
    for (theme, name) in [(Theme::light(), "light"), (Theme::dark(), "dark")] {
        for scale in [1.0, 1.25] {
            for state in ["rest", "hover", "pressed", "focus", "disabled"] {
                let theme = theme.clone();
                let mut app = TestApp::builder()
                    .size(380.0, 170.0)
                    .scale(scale)
                    .build(move |cx| {
                        let theme = cx.signal(theme.clone());
                        themed(theme, move |_| {
                            column()
                                .disabled(state == "disabled")
                                .child(webview("https://example.test/"))
                        })
                    });
                match state {
                    "hover" => app.hover(test_id("webview-open-browser")),
                    "pressed" => {
                        app.hover(test_id("webview-open-browser"));
                        let button = app.find(test_id("webview-open-browser")).unwrap();
                        let point = app.ui().bounds(button).unwrap().center();
                        app.ui_mut().handle(WindowEvent::Pointer(PointerEvent::new(
                            PointerId::MOUSE,
                            PointerEventKind::Down(PointerButton::Primary),
                            PointerType::Mouse,
                            point,
                            Modifiers::NONE,
                        )));
                    }
                    "focus" => app.key("Tab"),
                    _ => {}
                }
                app.advance(180);
                app.pixels()
                    .save(&out.join(format!("{name}-{scale}-{state}.png")))
                    .unwrap();
            }
        }
    }
}

/// The views a list has built, with the row each was built for.
type Made = Rc<RefCell<Vec<(u32, Rc<Mock>)>>>;

/// Rows of 100 in a list 250 high; each row holds a view of its own.
fn list_of_views(cx: Scope, made: Made) -> Element {
    let items = cx.signal((0..60_u32).collect::<Vec<_>>());
    virtual_list(
        items,
        100.0,
        |&i| i,
        move |_, item| {
            let index = item.get_untracked();
            let mock = Rc::new(Mock::default());
            made.borrow_mut().push((index, mock.clone()));
            row().height(100.0).child(
                leaf(NativeLeaf(mock), || ())
                    .width(200.0)
                    .height(100.0)
                    .test_id(format!("view-{index}")),
            )
        },
    )
    .height(250.0)
    .test_id("list")
}

/// The window rectangles of the views that show, top to bottom.
fn shown(app: &TestApp) -> Vec<Rect> {
    let mut out: Vec<Rect> = app
        .ui()
        .native_views()
        .iter()
        .filter_map(|v| v.placement.as_ref().map(|p| p.visible))
        .collect();
    out.sort_by(|a, b| a.y.total_cmp(&b.y));
    out
}

#[test]
fn a_view_in_a_list_row_is_cut_at_the_list_and_goes_with_its_row() {
    let made = Made::default();
    let rows = made.clone();
    let mut app = TestApp::builder()
        .size(400.0, 300.0)
        .build(move |cx| list_of_views(cx, rows.clone()));
    let list = app.find(test_id("list")).expect("list");
    // Three show, the last cut by the list's bottom edge and not the window's.
    let heights: Vec<f32> = shown(&app).iter().map(|r| r.height).collect();
    assert_eq!(heights, [100.0, 100.0, 50.0]);
    app.ui_mut().set_scroll_offset(list, Point::new(0.0, 30.0));
    app.advance(16);
    let visible = shown(&app);
    assert_eq!((visible[0].y, visible[0].height), (0.0, 70.0));

    // Far away the first row is unmounted, and its view with it.
    app.ui_mut()
        .set_scroll_offset(list, Point::new(0.0, 3000.0));
    app.advance(16);
    app.advance(16);
    assert!(app.find(test_id("view-0")).is_none());
    assert!(app.ui().native_views().len() < 10);
    assert_eq!(shown(&app)[0].y, 0.0);
    // Coming back builds a new one, which is what a reload is for a web page.
    app.ui_mut().set_scroll_offset(list, Point::new(0.0, 0.0));
    app.advance(16);
    app.advance(16);
    let firsts = made.borrow().iter().filter(|(i, _)| *i == 0).count();
    assert_eq!(firsts, 2);
    assert_eq!(shown(&app).len(), 3);
}

#[test]
fn a_popup_over_a_list_row_covers_only_the_view_under_it() {
    let open = Rc::new(Cell::new(None));
    let capture = open.clone();
    let mut app = TestApp::builder().size(400.0, 300.0).build(move |cx| {
        let shown = cx.signal(false);
        capture.set(Some(shown));
        column()
            .child(list_of_views(cx, Rc::default()))
            .child(overlay(shown, Overlay::at(Point::new(20.0, 120.0)), |_| {
                row().width(100.0).height(40.0).child("Menu")
            }))
    });
    let covered = |app: &TestApp| -> Vec<(f32, bool)> {
        let mut out: Vec<(f32, bool)> = app
            .ui()
            .native_views()
            .iter()
            .filter_map(|v| v.placement.as_ref().map(|p| (p.bounds.y, p.covered)))
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    };
    assert!(covered(&app).iter().all(|(_, c)| !c));
    open.get().expect("signal").set(true);
    app.advance(300);
    assert_eq!(covered(&app), [(0.0, false), (100.0, true), (200.0, false)]);
    open.get().expect("signal").set(false);
    app.advance(300);
    assert!(covered(&app).iter().all(|(_, c)| !c));
}

#[test]
fn a_view_inside_a_dialog_is_covered_only_by_what_opens_above_it() {
    let controls = Rc::new(Cell::new(None));
    let capture = controls.clone();
    let mut app = TestApp::builder().size(400.0, 300.0).build(move |cx| {
        let dialog = cx.signal(false);
        let menu = cx.signal(false);
        capture.set(Some((dialog, menu)));
        column().child(overlay(dialog, Overlay::dialog(), move |_| {
            column()
                .child(
                    leaf(NativeLeaf(Rc::new(Mock::default())), || ())
                        .width(200.0)
                        .height(120.0),
                )
                .child(overlay(menu, Overlay::at(Point::new(150.0, 120.0)), |_| {
                    row().width(100.0).height(60.0).child("Menu")
                }))
        }))
    });
    let (dialog, menu) = controls.get().expect("signals");
    dialog.set(true);
    app.advance(300);
    let covered = |app: &TestApp| {
        let views = app.ui().native_views();
        views[0].placement.as_ref().expect("shown").covered
    };
    assert!(!covered(&app), "its own dialog does not cover it");
    menu.set(true);
    app.advance(300);
    assert!(covered(&app), "a menu opened above it does");
    menu.set(false);
    app.advance(300);
    assert!(!covered(&app));
}

#[cfg(not(windows))]
#[test]
fn a_web_view_works_in_a_list_row_and_under_a_popup() {
    let open = Rc::new(Cell::new(None));
    let capture = open.clone();
    let mut app = TestApp::builder().size(420.0, 320.0).build(move |cx| {
        let shown = cx.signal(false);
        capture.set(Some(shown));
        let items = cx.signal((0..40_u32).collect::<Vec<_>>());
        column()
            .child(
                virtual_list(
                    items,
                    140.0,
                    |&i| i,
                    |_, item| {
                        let url = format!("https://example.test/{}", item.get_untracked());
                        row().height(140.0).child(webview(url.as_str()))
                    },
                )
                .height(300.0)
                .test_id("list"),
            )
            .child(overlay(shown, Overlay::at(Point::new(0.0, 0.0)), |_| {
                row().width(420.0).height(320.0).bg(Color::hex(0x202020))
            }))
    });
    let buttons = |app: &TestApp| app.find_all(test_id("webview-open-browser")).len();
    assert!(buttons(&app) >= 2);
    let list = app.find(test_id("list")).expect("list");
    app.ui_mut()
        .set_scroll_offset(list, Point::new(0.0, 2800.0));
    app.advance(16);
    app.advance(16);
    assert!(buttons(&app) >= 2, "rows built later have their views too");
    // The popup paints over the views, and takes the pointer.
    open.get().expect("signal").set(true);
    app.advance(300);
    assert_eq!(app.pixels().rgba_at(210, 70), [32, 32, 32, 255]);
}
