#[cfg(any(test, not(windows)))]
use mara_scene::host::ResizeEdge;
use mara_scene::host::TitlebarRegions;
use mara_types::Point;
#[cfg(any(test, not(windows)))]
use mara_types::{CursorIcon, Size};
use std::time::{Duration, Instant};

/// Logical-pixel resize border width for custom-decorated windows on Linux.
pub const CSD_RESIZE_BORDER: f32 = 6.0;
const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(450);
const DOUBLE_CLICK_DISTANCE: f32 = 5.0;

/// Result of hit-testing a point inside a custom title bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitlebarHit {
    Client,
    Drag,
    MaximizeButton,
}

/// Returns the resize edge under `point`, if within `border` logical px of the window edge.
#[cfg(any(test, not(windows)))]
pub fn hit_test_resize_edge(
    point: Point,
    size: Size,
    border: f32,
    enabled: bool,
) -> Option<ResizeEdge> {
    if !enabled || size.width <= 0.0 || size.height <= 0.0 || border <= 0.0 {
        return None;
    }
    let left = point.x >= 0.0 && point.x < border;
    let right = point.x >= size.width - border && point.x < size.width;
    let top = point.y >= 0.0 && point.y < border;
    let bottom = point.y >= size.height - border && point.y < size.height;

    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeEdge::NorthWest),
        (_, true, true, _) => Some(ResizeEdge::NorthEast),
        (true, _, _, true) => Some(ResizeEdge::SouthWest),
        (_, true, _, true) => Some(ResizeEdge::SouthEast),
        (_, _, true, _) => Some(ResizeEdge::North),
        (_, _, _, true) => Some(ResizeEdge::South),
        (true, _, _, _) => Some(ResizeEdge::West),
        (_, true, _, _) => Some(ResizeEdge::East),
        _ => None,
    }
}

/// Classifies `point` against custom titlebar regions in logical pixels.
pub fn hit_test_titlebar(point: Point, regions: &TitlebarRegions) -> TitlebarHit {
    if let Some(max_rect) = regions.maximize_button
        && max_rect.contains(point)
    {
        return TitlebarHit::MaximizeButton;
    }
    if regions.interactive.iter().any(|r| r.contains(point)) {
        return TitlebarHit::Client;
    }
    if regions.drag.iter().any(|r| r.contains(point)) {
        return TitlebarHit::Drag;
    }
    TitlebarHit::Client
}

/// Minimize, maximize, and close rects derived from the maximize button and its row neighbors.
#[cfg(any(test, windows))]
pub(crate) fn caption_buttons(regions: &TitlebarRegions) -> [Option<mara_types::Rect>; 3] {
    let Some(middle) = regions.maximize_button else {
        return [None; 3];
    };
    let beside = |distance: fn(&mara_types::Rect, &mara_types::Rect) -> f32| {
        let row = regions.interactive.iter().copied();
        row.filter(|r| r.y < middle.bottom() && r.bottom() > middle.y)
            .find(|r| (-1.0..=middle.width).contains(&distance(r, &middle)))
    };
    [
        beside(|r, middle| middle.x - r.right()),
        Some(middle),
        beside(|r, middle| r.x - middle.right()),
    ]
}

/// Screen-pixel rectangle used for `WM_GETTITLEBARINFOEX` replies.
#[cfg(any(test, windows))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Mapped screen-space titlebar and `[minimize, maximize, close]` rectangles.
#[cfg(any(test, windows))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TitlebarInfo {
    pub titlebar: Option<ScreenRect>,
    pub buttons: [Option<ScreenRect>; 3],
}

/// Maps logical titlebar regions to screen pixels given the client origin and scale factor.
#[cfg(any(test, windows))]
pub(crate) fn map_titlebar_info(
    regions: &TitlebarRegions,
    origin_x: i32,
    origin_y: i32,
    scale: f32,
) -> TitlebarInfo {
    let place = |r: mara_types::Rect| ScreenRect {
        left: origin_x + (r.x * scale).round() as i32,
        top: origin_y + (r.y * scale).round() as i32,
        right: origin_x + (r.right() * scale).round() as i32,
        bottom: origin_y + (r.bottom() * scale).round() as i32,
    };
    TitlebarInfo {
        titlebar: regions.drag.first().copied().map(place),
        buttons: caption_buttons(regions).map(|rect| rect.map(place)),
    }
}

/// Resize edge returned by `hit_test_plain_frame_edge`.
#[cfg(any(test, windows))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FrameResizeEdge {
    Left,
    Right,
    Top,
    TopLeft,
    TopRight,
    Bottom,
    BottomLeft,
    BottomRight,
}

/// Hit-tests resize borders for a custom-frame window whose left, right, and bottom
/// frames are kept in the non-client area by Windows while `rect.top` is restored to
/// include the top resize edge inside the client rectangle.
#[cfg(any(test, windows))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn hit_test_plain_frame_edge(
    x: i32,
    y: i32,
    client_left: i32,
    client_top: i32,
    client_right: i32,
    client_bottom: i32,
    border_x: i32,
    border_y: i32,
) -> Option<FrameResizeEdge> {
    let left = x < client_left;
    let right = x >= client_right;
    let bottom = y >= client_bottom;
    let top = y < client_top + border_y;
    let near_left = x < client_left + border_x;
    let near_right = x >= client_right - border_x;
    let near_bottom = y >= client_bottom - border_y;

    match (left, right, top, bottom) {
        (true, _, true, _) => Some(FrameResizeEdge::TopLeft),
        (_, true, true, _) => Some(FrameResizeEdge::TopRight),
        (true, _, _, true) => Some(FrameResizeEdge::BottomLeft),
        (_, true, _, true) => Some(FrameResizeEdge::BottomRight),
        (true, _, _, _) if near_bottom => Some(FrameResizeEdge::BottomLeft),
        (_, true, _, _) if near_bottom => Some(FrameResizeEdge::BottomRight),
        (_, _, true, _) if near_left => Some(FrameResizeEdge::TopLeft),
        (_, _, true, _) if near_right => Some(FrameResizeEdge::TopRight),
        (_, _, true, _) => Some(FrameResizeEdge::Top),
        (_, _, _, true) if near_left => Some(FrameResizeEdge::BottomLeft),
        (_, _, _, true) if near_right => Some(FrameResizeEdge::BottomRight),
        (_, _, _, true) => Some(FrameResizeEdge::Bottom),
        (true, _, _, _) => Some(FrameResizeEdge::Left),
        (_, true, _, _) => Some(FrameResizeEdge::Right),
        _ => None,
    }
}

/// Returns the cursor icon matching a resize edge.
#[cfg(any(test, not(windows)))]
pub fn resize_edge_cursor(edge: ResizeEdge) -> CursorIcon {
    match edge {
        ResizeEdge::North => CursorIcon::NResize,
        ResizeEdge::NorthEast => CursorIcon::NeResize,
        ResizeEdge::East => CursorIcon::EResize,
        ResizeEdge::SouthEast => CursorIcon::SeResize,
        ResizeEdge::South => CursorIcon::SResize,
        ResizeEdge::SouthWest => CursorIcon::SwResize,
        ResizeEdge::West => CursorIcon::WResize,
        ResizeEdge::NorthWest => CursorIcon::NwResize,
    }
}

/// Computes the CSD resize-edge cursor override for the current pointer and geometry.
#[cfg(any(test, not(windows)))]
pub fn csd_resize_cursor_override(
    cursor_inside: bool,
    point: Point,
    size: Size,
    can_resize: bool,
) -> Option<CursorIcon> {
    if !cursor_inside {
        return None;
    }
    hit_test_resize_edge(point, size, CSD_RESIZE_BORDER, can_resize).map(resize_edge_cursor)
}

/// Tracks consecutive clicks in a titlebar drag region to toggle maximize.
#[derive(Clone, Copy, Debug, Default)]
pub struct DoubleClickTracker {
    last: Option<(Instant, Point)>,
}

impl DoubleClickTracker {
    /// Records a primary click at `pos` and `now`. Returns `true` if it forms a double-click.
    pub fn record(&mut self, now: Instant, pos: Point) -> bool {
        if let Some((prev_t, prev_p)) = self.last {
            let close_time = now.saturating_duration_since(prev_t) <= DOUBLE_CLICK_INTERVAL;
            let dx = pos.x - prev_p.x;
            let dy = pos.y - prev_p.y;
            let close_dist = dx * dx + dy * dy <= DOUBLE_CLICK_DISTANCE * DOUBLE_CLICK_DISTANCE;
            if close_time && close_dist {
                self.last = None;
                return true;
            }
        }
        self.last = Some((now, pos));
        false
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_types::Rect;

    #[test]
    fn resize_edge_detects_corners_and_sides() {
        let size = Size::new(400.0, 300.0);
        assert_eq!(
            hit_test_resize_edge(Point::new(1.0, 1.0), size, 6.0, true),
            Some(ResizeEdge::NorthWest)
        );
        assert_eq!(
            hit_test_resize_edge(Point::new(399.0, 299.0), size, 6.0, true),
            Some(ResizeEdge::SouthEast)
        );
        assert_eq!(
            hit_test_resize_edge(Point::new(200.0, 2.0), size, 6.0, true),
            Some(ResizeEdge::North)
        );
        assert_eq!(
            hit_test_resize_edge(Point::new(200.0, 150.0), size, 6.0, true),
            None
        );
        assert_eq!(
            hit_test_resize_edge(Point::new(1.0, 1.0), size, 6.0, false),
            None
        );
    }

    #[test]
    fn titlebar_priority_is_maximize_then_interactive_then_drag() {
        let regions = TitlebarRegions {
            drag: vec![Rect::new(0.0, 0.0, 800.0, 36.0)],
            interactive: vec![Rect::new(100.0, 4.0, 120.0, 28.0)],
            maximize_button: Some(Rect::new(720.0, 0.0, 40.0, 36.0)),
        };
        assert_eq!(
            hit_test_titlebar(Point::new(730.0, 12.0), &regions),
            TitlebarHit::MaximizeButton
        );
        assert_eq!(
            hit_test_titlebar(Point::new(150.0, 12.0), &regions),
            TitlebarHit::Client
        );
        assert_eq!(
            hit_test_titlebar(Point::new(300.0, 12.0), &regions),
            TitlebarHit::Drag
        );
        assert_eq!(
            hit_test_titlebar(Point::new(300.0, 100.0), &regions),
            TitlebarHit::Client
        );
    }

    #[test]
    fn the_buttons_beside_maximize_are_minimize_and_close() {
        let button = |x: f32| Rect::new(x, 0.0, 46.0, 38.0);
        let mut regions = TitlebarRegions {
            drag: vec![Rect::new(0.0, 0.0, 800.0, 38.0)],
            // A search field further left, and something lower down in the same column.
            interactive: vec![
                Rect::new(100.0, 4.0, 200.0, 28.0),
                Rect::new(662.0, 60.0, 46.0, 38.0),
                button(662.0),
                button(754.0),
            ],
            maximize_button: Some(button(708.0)),
        };
        assert_eq!(
            caption_buttons(&regions),
            [662.0, 708.0, 754.0].map(|x| Some(button(x)))
        );
        regions.interactive.truncate(2);
        assert_eq!(caption_buttons(&regions), [None, Some(button(708.0)), None]);
        regions.maximize_button = None;
        assert_eq!(caption_buttons(&regions), [None; 3]);
    }

    #[test]
    fn titlebar_info_maps_logical_rects_to_screen_coords() {
        let button = |x: f32| Rect::new(x, 0.0, 46.0, 38.0);
        let regions = TitlebarRegions {
            drag: vec![Rect::new(0.0, 0.0, 800.0, 38.0)],
            interactive: vec![button(662.0), button(754.0)],
            maximize_button: Some(button(708.0)),
        };
        let info = map_titlebar_info(&regions, -100, 50, 1.25);
        assert_eq!(
            info.titlebar,
            Some(ScreenRect {
                left: -100,
                top: 50,
                right: 900,
                bottom: 98,
            })
        );
        assert_eq!(
            info.buttons,
            [
                Some(ScreenRect {
                    left: 728,
                    top: 50,
                    right: 785,
                    bottom: 98,
                }),
                Some(ScreenRect {
                    left: 785,
                    top: 50,
                    right: 843,
                    bottom: 98,
                }),
                Some(ScreenRect {
                    left: 843,
                    top: 50,
                    right: 900,
                    bottom: 98,
                }),
            ]
        );
    }

    #[test]
    fn plain_frame_edge_keeps_left_right_bottom_outside_client() {
        let edge = |x, y| hit_test_plain_frame_edge(x, y, 0, 0, 800, 600, 8, 8);
        // Inside client area near left, right, and bottom must stay client.
        assert_eq!(edge(2, 200), None);
        assert_eq!(edge(798, 200), None);
        assert_eq!(edge(400, 598), None);
        assert_eq!(edge(400, 10), None);
        // Non-client outer bands resize on left, right, and bottom.
        assert_eq!(edge(-4, 200), Some(FrameResizeEdge::Left));
        assert_eq!(edge(800, 200), Some(FrameResizeEdge::Right));
        assert_eq!(edge(400, 600), Some(FrameResizeEdge::Bottom));
        // Top resize band lives inside the client rect because rect.top is restored.
        assert_eq!(edge(400, 2), Some(FrameResizeEdge::Top));
        // All four corners work both on the outer border and within the corner bands.
        assert_eq!(edge(2, 2), Some(FrameResizeEdge::TopLeft));
        assert_eq!(edge(-4, 2), Some(FrameResizeEdge::TopLeft));
        assert_eq!(edge(798, 2), Some(FrameResizeEdge::TopRight));
        assert_eq!(edge(804, 2), Some(FrameResizeEdge::TopRight));
        assert_eq!(edge(-4, 598), Some(FrameResizeEdge::BottomLeft));
        assert_eq!(edge(2, 604), Some(FrameResizeEdge::BottomLeft));
        assert_eq!(edge(804, 598), Some(FrameResizeEdge::BottomRight));
        assert_eq!(edge(798, 604), Some(FrameResizeEdge::BottomRight));
    }

    #[test]
    fn cursor_override_recomputes_after_geometry_change() {
        let edge_point = Point::new(398.0, 150.0);
        // Move flushed at the old 400x300 size sets the east resize cursor.
        assert_eq!(
            csd_resize_cursor_override(true, edge_point, Size::new(400.0, 300.0), true),
            Some(CursorIcon::EResize)
        );
        // Growing the window to 600x300 clears the stale override.
        assert_eq!(
            csd_resize_cursor_override(true, edge_point, Size::new(600.0, 300.0), true),
            None
        );
        // Shrinking back restores it; losing resizability (e.g. maximize) or leaving clears it.
        assert_eq!(
            csd_resize_cursor_override(true, edge_point, Size::new(400.0, 300.0), true),
            Some(CursorIcon::EResize)
        );
        assert_eq!(
            csd_resize_cursor_override(true, edge_point, Size::new(400.0, 300.0), false),
            None
        );
        assert_eq!(
            csd_resize_cursor_override(false, edge_point, Size::new(400.0, 300.0), true),
            None
        );
    }

    #[test]
    fn double_click_requires_time_and_distance() {
        let mut dc = DoubleClickTracker::default();
        let t0 = Instant::now();
        assert!(!dc.record(t0, Point::new(50.0, 10.0)));
        assert!(dc.record(t0 + Duration::from_millis(200), Point::new(52.0, 11.0)));
        // Resets after triggering.
        assert!(!dc.record(t0 + Duration::from_millis(300), Point::new(52.0, 11.0)));
        // Too far apart.
        assert!(!dc.record(t0 + Duration::from_millis(350), Point::new(80.0, 11.0)));
    }
}
