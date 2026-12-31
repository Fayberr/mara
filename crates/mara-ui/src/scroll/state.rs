//! The moving parts of one scroll container and how they advance.

use super::pull::Pull;
use super::{Command, ScrollHandle, ScrollInfo};
use crate::anim::{Motion, Running, Spring, Timing};
use crate::tree::{NodeId, Tree};
use mara_types::{Point, Rect, Size};
use std::time::{Duration, Instant};

/// A scrollbar stays this long after the last movement, then fades.
const HOLD: Duration = Duration::from_millis(1000);
const FADE: Duration = Duration::from_millis(200);

/// Critically damped and settled within about a quarter of a second.
const GLIDE: Spring = Spring::new(600.0, 49.0);

#[derive(Clone, Copy, Default)]
enum Activity {
    #[default]
    Never,
    /// Moved between frames; the hold starts at the next one.
    Pending,
    At(Instant),
}

pub(crate) struct Glide {
    run: Running,
    target: Point,
}

/// The pointer holding a scrollbar thumb.
#[derive(Clone, Copy)]
pub(crate) struct Drag {
    pub vertical: bool,
    /// Pointer position along the bar when it was grabbed.
    pub grab: f32,
    pub from: f32,
    /// Content pixels per pixel of pointer travel.
    pub ratio: f32,
}

#[derive(Default)]
pub(crate) struct Scroller {
    glide: Option<Glide>,
    activity: Activity,
    /// How visible the scrollbars are.
    pub alpha: f32,
    /// The pointer is over the bar area.
    pub hover_vertical: bool,
    pub hover_horizontal: bool,
    pub drag: Option<Drag>,
    pub handle: Option<ScrollHandle>,
    reported: Option<ScrollInfo>,
    pub commands: Vec<Command>,
    /// Has been laid out, so the end it should stick to exists.
    pub settled: bool,
    /// Content that is past its end, or on its way back.
    pub pull: Option<Box<Pull>>,
}

impl Scroller {
    fn held(&self) -> bool {
        self.hover_vertical || self.hover_horizontal || self.drag.is_some()
    }

    fn alpha_at(&self, now: Instant) -> f32 {
        if self.held() {
            return 1.0;
        }
        match self.activity {
            Activity::Never => 0.0,
            Activity::Pending => 1.0,
            Activity::At(at) => {
                let idle = now.saturating_duration_since(at);
                let fading = idle.saturating_sub(HOLD).as_secs_f32() / FADE.as_secs_f32();
                (1.0 - fading).clamp(0.0, 1.0)
            }
        }
    }

    fn motion(&self, now: Instant) -> Motion {
        let glide = self
            .glide
            .as_ref()
            .map_or(Motion::Still, |g| g.run.motion(now));
        let bar = match self.activity {
            _ if self.held() => Motion::Still,
            Activity::Pending => Motion::Moving,
            Activity::At(at) if self.alpha > 0.0 => Motion::at(at + HOLD, now),
            _ => Motion::Still,
        };
        let pull = self.pull.as_ref().map_or(Motion::Still, |p| p.motion(now));
        glide.and(bar).and(pull)
    }

    /// Stops a glide where it is.
    pub fn stop(&mut self) {
        self.glide = None;
    }

    /// Where the offset is heading.
    pub fn target(&self) -> Option<Point> {
        self.glide.as_ref().map(|g| g.target)
    }

    /// Shows the scrollbars for a while.
    pub fn wake(&mut self, now: Option<Instant>) {
        self.activity = now.map_or(Activity::Pending, Activity::At);
        self.alpha = 1.0;
    }
}

impl Tree {
    pub fn scroller(&mut self, id: NodeId) -> Option<&mut Scroller> {
        let node = self.nodes.get_mut(id)?;
        self.scrolling.insert(id);
        Some(node.scroller.get_or_insert_default())
    }

    /// The offset a node is at, or gliding to.
    pub fn scroll_target(&self, id: NodeId) -> Point {
        self.nodes.get(id).map_or(Point::ZERO, |n| {
            n.scroller
                .as_ref()
                .and_then(|s| s.target())
                .unwrap_or(n.scroll)
        })
    }

    /// Scrolls a container, gliding if `smooth`. Returns whether it will move.
    pub fn scroll_to(&mut self, id: NodeId, offset: Point, smooth: bool) -> bool {
        self.move_to(id, offset, smooth, None)
    }

    /// The same, with the speed a glide starts at.
    pub(super) fn move_to(
        &mut self,
        id: NodeId,
        offset: Point,
        smooth: bool,
        speed: Option<Point>,
    ) -> bool {
        let jump = self.aim_list(id, offset);
        let smooth = smooth && !jump && !self.reduced_motion;
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        let offset = node.clamp_scroll(offset);
        let current = node.scroll;
        if offset == self.scroll_target(id) {
            return false;
        }
        let Some(scroller) = self.scroller(id) else {
            return false;
        };
        scroller.wake(None);
        if smooth {
            let speed = speed
                .map(|v| vec![v.x, v.y])
                .or_else(|| scroller.glide.as_ref().map(|g| g.run.speed().to_vec()));
            let run = Running::new(
                vec![current.x, current.y],
                vec![offset.x, offset.y],
                speed,
                None,
                Timing::from(GLIDE),
            );
            scroller.glide = Some(Glide {
                run,
                target: offset,
            });
        } else {
            scroller.glide = None;
            if let Some(node) = self.nodes.get_mut(id) {
                node.scroll = offset;
            }
        }
        self.unsettle(id);
        self.paint_dirty = true;
        true
    }

    /// Moves a container by `dy` without it being a scroll: the content above
    /// changed size. A glide in progress and a held thumb move along.
    pub fn shift_scroll(&mut self, id: NodeId, dy: f32) {
        if dy == 0.0 {
            return;
        }
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        node.scroll.y += dy;
        // The end moved by the same amount, so the distance to it is what it was.
        node.scroll_max.y += dy;
        if let Some(scroller) = node.scroller.as_mut() {
            if let Some(glide) = scroller.glide.as_mut() {
                glide.run.shift(&[0.0, dy]);
                glide.target.y += dy;
            }
            // Its ratio stays as it was, so that the pointer is still worth the
            // same, and where it counts from moves with the content.
            if let Some(drag) = scroller.drag.as_mut().filter(|d| d.vertical) {
                drag.from += dy;
            }
        }
        self.paint_dirty = true;
    }

    /// Advances glides and scrollbar fades to `now`.
    pub fn tick_scroll(&mut self, now: Instant) {
        let ids: Vec<NodeId> = self.scrolling.iter().copied().collect();
        for id in ids {
            let Some(node) = self.nodes.get_mut(id) else {
                self.scrolling.remove(&id);
                continue;
            };
            let (least, most) = node.scroll_range();
            let Some(scroller) = &mut node.scroller else {
                self.scrolling.remove(&id);
                continue;
            };
            if let Some(glide) = &mut scroller.glide {
                let running = glide.run.tick(now, 0.25);
                let value = glide.run.value();
                node.scroll = Point::new(
                    value[0].clamp(least.x, most.x),
                    value[1].clamp(least.y, most.y),
                );
                if !running {
                    scroller.glide = None;
                }
                scroller.wake(Some(now));
                self.paint_dirty = true;
            }
            if let Some(pull) = &mut scroller.pull {
                let view = Size::new(node.layout.size.width, node.layout.size.height);
                let before = pull.shown();
                let stays = !self.reduced_motion && pull.tick(now, view);
                let moved = !stays || pull.shown() != before;
                if !stays {
                    scroller.pull = None;
                }
                // A hand that rests does not keep the window awake.
                if moved {
                    scroller.wake(Some(now));
                    self.paint_dirty = true;
                }
            }
            if matches!(scroller.activity, Activity::Pending) {
                scroller.activity = Activity::At(now);
            }
            if node.computed.paint.scrollbar_style().always {
                // Nothing to fade, so nothing to wake up for.
                scroller.activity = Activity::Never;
                scroller.alpha = 1.0;
                continue;
            }
            let alpha = scroller.alpha_at(now);
            if alpha != scroller.alpha {
                scroller.alpha = alpha;
                self.paint_dirty = true;
            }
        }
    }

    pub fn scroll_motion(&self, now: Instant) -> Motion {
        self.scrolling
            .iter()
            .filter_map(|&id| self.nodes.get(id)?.scroller.as_ref())
            .fold(Motion::Still, |m, s| m.and(s.motion(now)))
    }

    /// Takes the commands that wait for a layout.
    pub fn take_commands(&mut self) -> Vec<(NodeId, Command)> {
        let mut out = Vec::new();
        for &id in &self.scrolling {
            if let Some(scroller) = self.nodes.get_mut(id).and_then(|n| n.scroller.as_mut()) {
                out.extend(scroller.commands.drain(..).map(|c| (id, c)));
            }
        }
        out
    }

    /// Writes positions that changed to their handles' signals.
    pub fn changed_scroll_info(&mut self) -> Vec<(ScrollHandle, ScrollInfo)> {
        let mut out = Vec::new();
        for &id in &self.scrolling {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            let layout = node.layout;
            let (offset, max) = (node.reflect_scroll_x(node.scroll), node.scroll_max);
            let Some(scroller) = &mut node.scroller else {
                continue;
            };
            let Some(handle) = scroller.handle else {
                continue;
            };
            let info = ScrollInfo {
                offset,
                max,
                viewport: Rect::new(0.0, 0.0, layout.size.width, layout.size.height)
                    .inset(crate::layout::frame(&layout))
                    .size(),
            };
            if scroller.reported != Some(info) {
                scroller.reported = Some(info);
                out.push((handle, info));
            }
        }
        out
    }
}
