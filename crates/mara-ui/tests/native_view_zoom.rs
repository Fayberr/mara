//! Placement of a native child uses the same scale as the Mara scene.

#![cfg(feature = "native-view")]

mod common;

use common::Harness;
use mara_scene::Scene;
use mara_scene::host::WindowContent;
use mara_scene::host::native::{NativeView, Placement};
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Debug)]
struct NativeLeaf;

impl NativeView for NativeLeaf {
    unsafe fn attach(&self, _: isize, _: Arc<dyn Fn() + Send + Sync>) {
        panic!("this test has no native host");
    }

    fn place(&self, _: Option<&Placement>) {}

    fn close(&self) {}
}

impl Leaf for NativeLeaf {
    fn measure(&mut self, _: &mut LeafCx<'_>, _: Option<f32>) -> Size {
        Size::new(40.0, 32.0)
    }

    fn paint(&mut self, _: &mut LeafCx<'_>, _: Rect, _: &mut Scene) {}

    fn native_view(&self) -> Option<Rc<dyn NativeView>> {
        Some(Rc::new(Self))
    }
}

#[test]
fn zoom_repositions_a_native_view_in_physical_client_coordinates() {
    let owner = Cell::new(None);
    let mut ui = Harness::with(
        |cx| {
            owner.set(Some(cx));
            column()
                .padding(8.0)
                .child(leaf(NativeLeaf, || ()).size(40.0))
        },
        UiConfig {
            size: Size::new(160.0, 160.0),
            scale: 1.25,
            ..UiConfig::default()
        },
    );
    let bounds = |ui: &Harness| {
        let mut mounted = ui.ui.native_views();
        assert_eq!(mounted.len(), 1);
        mounted
            .pop()
            .and_then(|view| view.placement)
            .expect("visible")
            .bounds
    };
    assert_eq!(bounds(&ui), Rect::new(10.0, 10.0, 50.0, 50.0));

    mara_reactive::with_owner(owner.get().expect("mounted"), || mara_ui::set_zoom(2.0));
    ui.frame();
    assert_eq!(bounds(&ui), Rect::new(20.0, 20.0, 100.0, 100.0));
}
