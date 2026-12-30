mod common;

use common::{GifFrameSpec, encode_gif, pack_bgra};
use gif::{ColorOutput, DisposalMethod, Repeat};
use mara_media::{
    Animation, DecodeLimits, DecodeOptions, decode_bytes, downscale_area_premul_bgra8,
};
use mara_scene::ImageId;
use std::alloc::{GlobalAlloc, Layout, System};
use std::borrow::Cow;
use std::cell::Cell;
use std::io::Cursor;
use std::time::Duration;

struct CountLargeAllocations;

thread_local! {
    static ALLOCATIONS: Cell<(usize, usize)> = const { Cell::new((usize::MAX, 0)) };
}

// SAFETY: Allocation and deallocation use the system allocator with unmodified arguments.
unsafe impl GlobalAlloc for CountLargeAllocations {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|state| {
            let (threshold, count) = state.get();
            if layout.size() >= threshold {
                state.set((threshold, count + 1));
            }
        });
        // SAFETY: The caller of alloc supplies a valid layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: The caller supplies the original allocation and its layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountLargeAllocations = CountLargeAllocations;

#[test]
fn warmed_gif_allocates_only_the_published_pixel_buffer() {
    let frames: Vec<_> = (0..2)
        .map(|index| GifFrameSpec {
            left: 0,
            top: 0,
            width: 128,
            height: 64,
            delay_cs: 4,
            dispose: DisposalMethod::Keep,
            transparent: None,
            indices: vec![index; 128 * 64],
        })
        .collect();
    let bytes = encode_gif(128, 64, &[255, 0, 0, 0, 255, 0], None, &frames);
    for (target, (width, height)) in [(None, (128, 64)), (Some((32, 16)), (32, 16))] {
        let mut animation =
            Animation::from_bytes(bytes.clone(), ImageId(0), target, DecodeLimits::default())
                .expect("valid GIF");
        animation
            .frame_at(Duration::ZERO)
            .expect("warm the decoder and cache");
        ALLOCATIONS.set((width * height * 4, 0));
        let frame = animation.frame_at(Duration::from_millis(40));
        let (_, count) = ALLOCATIONS.replace((usize::MAX, 0));
        assert_eq!(
            frame.expect("second frame").image.pixels.len(),
            width * height
        );
        assert_eq!(
            count, 1,
            "canvas-size or output-size allocations for {target:?}"
        );
    }
}

fn interlaced_fixture() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder =
        gif::Encoder::new(&mut bytes, 2, 9, &[245, 34, 7, 0, 187, 29]).expect("GIF header");
    encoder
        .set_repeat(Repeat::Finite(1))
        .expect("loop extension");
    let rows = [0, 8, 4, 2, 6, 1, 3, 5, 7].map(|y| [u8::from(y % 3 == 0), (y % 2) as u8]);
    encoder
        .write_frame(&gif::Frame {
            width: 2,
            height: 9,
            delay: 4,
            interlaced: true,
            dispose: DisposalMethod::Any,
            buffer: Cow::Owned(rows.into_iter().flatten().collect()),
            ..Default::default()
        })
        .expect("interlaced frame");
    for (index, dispose) in [
        DisposalMethod::Previous,
        DisposalMethod::Background,
        DisposalMethod::Keep,
        DisposalMethod::Any,
        DisposalMethod::Previous,
        DisposalMethod::Keep,
    ]
    .into_iter()
    .enumerate()
    {
        encoder
            .write_frame(&gif::Frame {
                left: (index % 2) as u16,
                top: index as u16,
                width: 1,
                height: 3,
                delay: 4,
                dispose,
                transparent: Some(0),
                palette: Some(vec![127, 116, 105, 25 + index as u8, 38, 229]),
                buffer: Cow::Borrowed(&[1, 0, 1]),
                ..Default::default()
            })
            .expect("local-palette frame");
    }
    drop(encoder);
    bytes
}

// The old path expanded indices to RGBA before blending and packed only the shown frame.
fn reference_frames(bytes: &[u8]) -> Vec<Vec<u32>> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(ColorOutput::RGBA);
    let mut gif = options.read_info(Cursor::new(bytes)).expect("GIF header");
    let mut canvas = [[0; 4]; 18];
    let mut frames = Vec::new();
    while let Some(frame) = gif.read_next_frame().expect("GIF frame") {
        let previous = canvas;
        let points = (0..usize::from(frame.height)).flat_map(|y| {
            (0..usize::from(frame.width))
                .map(move |x| (y + usize::from(frame.top)) * 2 + x + usize::from(frame.left))
        });
        for (i, &pixel) in points.clone().zip(frame.buffer.as_chunks::<4>().0) {
            if pixel[3] != 0 {
                canvas[i] = pixel;
            }
        }
        frames.push(
            canvas
                .iter()
                .map(|&[r, g, b, a]| pack_bgra(r, g, b, a))
                .collect(),
        );
        match frame.dispose {
            DisposalMethod::Any | DisposalMethod::Keep => {}
            DisposalMethod::Background => points.for_each(|i| canvas[i] = [0; 4]),
            DisposalMethod::Previous => canvas = previous,
        }
    }
    frames
}

#[test]
fn gif_pixels_match_the_rgba_compositor_through_skips_and_loop_resets() {
    let bytes = interlaced_fixture();
    let expected = reference_frames(&bytes);
    assert_eq!(expected.len(), 7);
    let static_image = decode_bytes(&bytes, &DecodeOptions::default()).expect("first frame");
    assert_eq!(&*static_image.image.pixels, &expected[0]);
    for target in [None, Some((1, 4))] {
        let mut animation =
            Animation::from_bytes(bytes.clone(), ImageId(4), target, DecodeLimits::default())
                .expect("animation");
        for tick in [0, 2, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 3, 4, 1] {
            let query = animation
                .frame_at(Duration::from_millis(tick * 40))
                .expect("GIF frame");
            let index = tick.min(13) as usize % 7;
            let opaque = expected[index].iter().all(|&pixel| pixel != 0);
            assert_eq!(query.frame_index, index);
            if let Some((w, h)) = target {
                let (scaled, w, h) =
                    downscale_area_premul_bgra8(&expected[index], 2, 9, w, h, opaque);
                assert_eq!(query.image.size, (w, h));
                assert_eq!(&*query.image.pixels, scaled, "scaled tick {tick}");
            } else {
                assert_eq!(&*query.image.pixels, &expected[index], "tick {tick}");
            }
            assert_eq!(query.is_opaque, opaque);
            assert_eq!(query.finished, tick >= 14);
            assert!(animation.cached_frame_count() <= 4);
        }
        assert_eq!(animation.cached_frame_count(), 4);
    }
}
