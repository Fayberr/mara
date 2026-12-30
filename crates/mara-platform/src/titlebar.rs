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
