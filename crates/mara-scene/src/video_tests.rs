use super::*;
use mara_types::Point;

/// The definitions of BT.601 and BT.709 in floating point.
fn reference(color: VideoColor, y: u8, u: u8, v: u8) -> [f64; 3] {
    let (kr, kb) = match color.matrix {
        ColorMatrix::Bt601 => (0.299, 0.114),
        ColorMatrix::Bt709 => (0.2126, 0.0722),
    };
    let kg = 1.0 - kr - kb;
    let (luma, chroma) = match color.range {
        ColorRange::Limited => ((f64::from(y) - 16.0) * 255.0 / 219.0, 255.0 / 224.0),
        ColorRange::Full => (f64::from(y), 1.0),
    };
    let cb = (f64::from(u) - 128.0) * chroma;
    let cr = (f64::from(v) - 128.0) * chroma;
    let r = luma + 2.0 * (1.0 - kr) * cr;
    let b = luma + 2.0 * (1.0 - kb) * cb;
    let g = luma - (2.0 * kb * (1.0 - kb) / kg) * cb - (2.0 * kr * (1.0 - kr) / kg) * cr;
    [r, g, b].map(|c| c.clamp(0.0, 255.0))
}

const ALL: [VideoColor; 4] = [
    VideoColor::new(ColorMatrix::Bt601, ColorRange::Limited),
    VideoColor::new(ColorMatrix::Bt601, ColorRange::Full),
    VideoColor::new(ColorMatrix::Bt709, ColorRange::Limited),
    VideoColor::new(ColorMatrix::Bt709, ColorRange::Full),
];

fn rgb(pixel: u32) -> [u8; 3] {
    [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]
}

#[test]
fn fixed_point_conversion_matches_the_definitions() {
    for color in ALL {
        let matrix = color.fixed();
        let mut worst = 0.0_f64;
        for y in (0..=255_u8).step_by(3) {
            for u in (0..=255_u8).step_by(3) {
                for v in (0..=255_u8).step_by(3) {
                    let got = rgb(matrix.pixel(y, u, v));
                    for (g, want) in got.into_iter().zip(reference(color, y, u, v)) {
                        worst = worst.max((f64::from(g) - want).abs());
                    }
                }
            }
        }
        // Half a step of rounding, plus the fixed point error.
        assert!(worst < 0.52, "{color:?}: {worst}");
    }
}

#[test]
fn known_colors_come_out_exactly() {
    let c = |matrix, range| VideoColor::new(matrix, range).fixed();
    let bt601 = c(ColorMatrix::Bt601, ColorRange::Limited);
    let bt709 = c(ColorMatrix::Bt709, ColorRange::Limited);
    for m in [bt601, bt709] {
        assert_eq!(rgb(m.pixel(16, 128, 128)), [0, 0, 0]);
        assert_eq!(rgb(m.pixel(235, 128, 128)), [255, 255, 255]);
        assert_eq!(rgb(m.pixel(126, 128, 128)), [128, 128, 128]);
        // Below black and above white clamp.
        assert_eq!(rgb(m.pixel(0, 128, 128)), [0, 0, 0]);
        assert_eq!(rgb(m.pixel(255, 128, 128)), [255, 255, 255]);
    }
    // Primaries of the standard 75% bars, rounded as in the specs' tables.
    assert_eq!(rgb(bt601.pixel(81, 90, 240)), [254, 0, 0]);
    assert_eq!(rgb(bt709.pixel(63, 102, 240)), [255, 1, 0]);
    assert_eq!(rgb(bt709.pixel(173, 42, 26)), [0, 255, 1]);
    let full = c(ColorMatrix::Bt709, ColorRange::Full);
    assert_eq!(rgb(full.pixel(0, 128, 128)), [0, 0, 0]);
    assert_eq!(rgb(full.pixel(255, 128, 128)), [255, 255, 255]);
    assert_eq!(rgb(full.pixel(119, 128, 128)), [119, 119, 119]);
}

fn plane(len: usize, stride: usize) -> VideoPlane {
    VideoPlane::new(vec![0; len], stride)
}

#[test]
fn planes_that_are_too_short_or_sizes_out_of_range_are_refused() {
    let y = || plane(5 * 3, 5);
    assert!(VideoFrame::nv12(5, 3, y(), plane(6 * 2, 6)).is_ok());
    // The last row needs only its own bytes, not a whole stride.
    assert!(VideoFrame::nv12(5, 3, plane(8 * 2 + 5, 8), plane(6 * 2, 6)).is_ok());
    assert_eq!(
        VideoFrame::nv12(5, 3, plane(8 * 2 + 4, 8), plane(12, 6)).unwrap_err(),
        VideoError::Plane { plane: 0 }
    );
    assert_eq!(
        VideoFrame::nv12(5, 3, y(), plane(6 * 2 - 1, 6)).unwrap_err(),
        VideoError::Plane { plane: 1 }
    );
    assert_eq!(
        VideoFrame::i420(5, 3, y(), plane(6, 3), plane(5, 3)).unwrap_err(),
        VideoError::Plane { plane: 2 }
    );
    assert_eq!(
        VideoFrame::bgra(5, 3, plane(60, 19)).unwrap_err(),
        VideoError::Plane { plane: 0 }
    );
    assert!(VideoFrame::bgra(0, 3, plane(60, 20)).is_err());
    assert!(VideoFrame::bgra(MAX_VIDEO_SIDE + 1, 1, plane(60, 20)).is_err());
}

fn frame(rotation: VideoRotation) -> Arc<VideoFrame> {
    let f = VideoFrame::bgra(40, 20, plane(40 * 20 * 4, 160)).unwrap();
    Arc::new(f.with_rotation(rotation))
}

fn op(rotation: VideoRotation, mirror: bool) -> VideoOp {
    let f = frame(rotation);
    let (w, h) = f.display_size();
    let dest = Rect::new(100.0, 50.0, w as f32, h as f32);
    let mut op = VideoOp::new(VideoId(1), 1, f, dest);
    op.mirror = mirror;
    op
}

#[test]
fn rotation_and_mirroring_map_display_corners_to_coded_pixels() {
    // Local top left corner of the box, one pixel in, in coded pixels.
    let at = |rotation, mirror| {
        let op = op(rotation, mirror);
        let map = op.frame_from_local().unwrap();
        map.transform_point(Point::new(100.5, 50.5))
    };
    use VideoRotation::{Cw90, Cw180, Cw270, None};
    assert_eq!(at(None, false), Point::new(0.5, 0.5));
    assert_eq!(at(None, true), Point::new(39.5, 0.5));
    // Turned clockwise, the coded bottom left corner is on top.
    assert_eq!(at(Cw90, false), Point::new(0.5, 19.5));
    assert_eq!(at(Cw180, false), Point::new(39.5, 19.5));
    assert_eq!(at(Cw270, false), Point::new(39.5, 0.5));
    // Mirroring flips what is seen, after the rotation.
    assert_eq!(at(Cw90, true), Point::new(0.5, 0.5));
    // All of them show the whole coded picture.
    for rotation in [None, Cw90, Cw180, Cw270] {
        assert_eq!(
            op(rotation, false).coded_crop().unwrap(),
            Rect::new(0.0, 0.0, 40.0, 20.0)
        );
    }
}

#[test]
fn taps_grow_with_minification() {
    let at = |s: f32| VideoOp::taps(Affine::scale(s, s));
    assert_eq!(at(0.5), 1);
    assert_eq!(at(1.0), 1);
    assert_eq!(at(2.0), 1);
    assert_eq!(at(2.5), 2);
    assert_eq!(at(4.0), 2);
    assert_eq!(at(5.0), 3);
    assert_eq!(at(10.0), 4);
}
