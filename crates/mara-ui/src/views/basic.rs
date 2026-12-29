//! Boxes, text, images, paths and canvases.

use crate::element::{BoxLayout, Element, Kind, PathData, VideoData};
use crate::paint::Painter;
use crate::style::ImageFit;
use crate::text::RichText;
use crate::tree::{MountCx, NodeUpdate};
use mara_reactive::Reactive;
use mara_scene::{Image, Path, VideoSource};
use mara_types::{SharedStr, Size};
use std::fmt::Display;
use std::sync::Arc;

/// Children side by side, stretched to the row's height.
///
/// ```
/// use mara_ui::prelude::*;
/// let toolbar = row().gap(8.0).child("Back").child("Forward");
/// ```
pub fn row() -> Element {
    Element::new(Kind::Box(BoxLayout::Row))
}

/// Children below each other, stretched to the column's width.
///
/// ```
/// use mara_ui::prelude::*;
/// let form = column().gap(12.0).padding(16.0).child("Name").child("Email");
/// ```
pub fn column() -> Element {
    Element::new(Kind::Box(BoxLayout::Column))
}

/// Children on top of each other, the last one in front. The stack is as large
/// as its largest child.
///
/// ```
/// use mara_ui::prelude::*;
/// let badge = stack().center().child(column().size(32.0).rounded_full()).child("3");
/// ```
pub fn stack() -> Element {
    Element::new(Kind::Box(BoxLayout::Stack))
}

/// A CSS grid.
///
/// ```
/// use mara_ui::prelude::*;
/// let gallery = grid().grid_columns(3).gap(8.0).children(["a", "b", "c"]);
/// ```
pub fn grid() -> Element {
    Element::new(Kind::Box(BoxLayout::Grid))
}

/// Static text. For text that changes use [`text_rx`].
pub fn text(content: impl Into<SharedStr>) -> Element {
    Element::new(Kind::Text(RichText::from(content.into())))
}

/// Text that follows a signal, memo or closure.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// let cx = Scope::new_root();
/// let count = cx.signal(0);
/// let plain = text_rx(count);
/// let formatted = text_rx(move || format!("{} items", count.get()));
/// ```
pub fn text_rx<T: Display + 'static>(source: impl Reactive<T>) -> Element {
    let mut element = Element::new(Kind::Text(RichText::default()));
    element.inits.push(Box::new(move |cx: &MountCx| {
        let sink = cx.sink();
        cx.scope.effect(move || {
            let content = SharedStr::from(source.get().to_string());
            sink.send(NodeUpdate::Text(content));
        });
    }));
    element
}

/// A picture at its pixel size, or scaled to the box you give it.
pub fn image(image: Image) -> Element {
    Element::new(Kind::Image {
        image,
        fit: ImageFit::default(),
    })
}

/// A picture that follows a signal: video frames, animations, late loads.
pub fn image_rx(source: impl Reactive<Image>) -> Element {
    let empty = Image::new(mara_scene::ImageId(0), (0, 0), 0, Vec::new());
    let mut element = image(empty);
    element.inits.push(Box::new(move |cx: &MountCx| {
        let sink = cx.sink();
        cx.scope
            .effect(move || sink.send(NodeUpdate::Image(source.get())));
    }));
    element
}

/// The pictures of a [`VideoSource`], for calls and clips.
///
/// The app decodes; this only shows. Its box is 320 by 180 unless styled
/// otherwise and never depends on the picture, so a stream changing size moves
/// nothing around it. A new picture repaints just this box, and a video that
/// cannot be seen causes no work. Fit it with `.fit`, round it with
/// `.radius`, flip it with `.mirror`, and give it something to show before
/// the first picture with `.placeholder`. A border is drawn over the edge of
/// the picture, which makes it a good speaking indicator.
///
/// ```
/// use mara_scene::VideoSource;
/// use mara_ui::prelude::*;
///
/// let camera = VideoSource::new();
/// // Hand a clone to the thread that decodes and push frames into it.
/// let tile = video(&camera).fit(ImageFit::Cover).radius(12.0).mirror(true);
/// ```
pub fn video(source: &VideoSource) -> Element {
    Element::new(Kind::Video(VideoData {
        source: source.clone(),
        fit: ImageFit::default(),
        mirror: false,
    }))
}

/// A video that shows whichever source a signal, memo or closure names, such
/// as the person speaking now.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_scene::VideoSource;
/// use mara_ui::prelude::*;
///
/// let cx = Scope::new_root();
/// let people = [VideoSource::new(), VideoSource::new()];
/// let speaking = cx.signal(0);
/// let large = video_rx(move || people[speaking.get()].clone());
/// ```
pub fn video_rx(source: impl Reactive<VideoSource>) -> Element {
    let mut element = video(&VideoSource::new());
    element.inits.push(Box::new(move |cx: &MountCx| {
        let sink = cx.sink();
        cx.scope
            .effect(move || sink.send(NodeUpdate::VideoSource(source.get())));
    }));
    element
}

fn path_element(path: Arc<Path>) -> Element {
    Element::new(Kind::Path(PathData {
        path,
        view_box: None,
        fill: None,
        stroke: None,
        filled: true,
    }))
}

/// A vector shape from a [`Path`].
pub fn path(path: impl Into<Arc<Path>>) -> Element {
    path_element(path.into())
}

/// A vector shape from SVG path data, filled with the text color.
///
/// Data that does not parse draws nothing and is listed in
/// [`Ui::diagnostics`](crate::Ui::diagnostics).
///
/// ```
/// use mara_ui::prelude::*;
/// let check = svg_path("M5 12l5 5L20 7")
///     .view_box(0.0, 0.0, 24.0, 24.0)
///     .size(16.0)
///     .stroke(2.0, Color::hex(0x16a34a));
/// ```
pub fn svg_path(data: &str) -> Element {
    match Path::from_svg(data) {
        Ok(path) => path_element(Arc::new(path)),
        Err(error) => {
            let mut element = path_element(Arc::default());
            element.diagnostic = Some(SharedStr::from(format!("svg_path: {error}")));
            element
        }
    }
}

/// Free drawing. The closure gets a painter and the element's size in logical
/// pixels, and runs again when the size or a signal it read changes.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// let cx = Scope::new_root();
/// let level = cx.signal(0.4_f32);
/// let meter = canvas(move |p, size| {
///     let filled = Rect::new(0.0, 0.0, size.width * level.get(), size.height);
///     p.fill_rect(filled, Color::hex(0x22c55e));
/// })
/// .size(120.0);
/// ```
pub fn canvas(draw: impl FnMut(&mut Painter, Size) + 'static) -> Element {
    Element::new(Kind::Canvas(Some(Box::new(draw))))
}

/// Takes up the free space of a row or column.
pub fn spacer() -> Element {
    Element::new(Kind::Spacer)
}

/// A hairline between items of a column or row, in a faint text color unless
/// `bg` says otherwise.
pub fn divider() -> Element {
    Element::new(Kind::Divider)
}
