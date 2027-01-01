//! Where the lines between children go.
//!
//! Of a grid, taffy tells where its tracks are. The lines of a wrapping row it keeps to itself,
//! so they are found again from where the children stand.

use crate::cells::Within;
use crate::tree::{NodeId, NodeKind, Tree};
use rustc_hash::FxHashMap;
use taffy::geometry::{AbsoluteAxis, Line};
use taffy::style::{AlignContent, Display, FlexDirection, FlexWrap};
use taffy::{DetailedGridInfo, DetailedGridLanesInfo, DetailedGridTracksInfo};

/// Rounding in layout must not make a new line of it.
const SAME: f32 = 0.01;

/// The part of a line in one gap, in logical pixels from the border box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Segment {
    /// Between columns, so it stands upright.
    pub upright: bool,
    /// The middle of the gap.
    pub at: f32,
    pub from: f32,
    pub to: f32,
}

/// Tracks along one axis, without those that collapsed. Each with its number.
type Tracks = Vec<(usize, Line<f32>)>;

/// The tracks that an item covers.
type Covered = Line<usize>;

#[derive(Clone)]
enum Placed {
    /// The rows and the columns, and which of each an item covers.
    Grid([Tracks; 2], Vec<[Covered; 2]>),
    /// Items keep their size along the other axis than that of the tracks.
    Lanes {
        columns: bool,
        tracks: Tracks,
        items: Vec<Covered>,
    },
}

#[derive(Clone, Default)]
pub(crate) struct Gaps(FxHashMap<NodeId, Placed>);

fn tracks(info: &DetailedGridTracksInfo<String>) -> Tracks {
    let gone = |i: &usize| info.collapsed_tracks.iter().any(|range| range.contains(i));
    let all = info.positions.iter().copied().enumerate();
    all.filter(|(i, _)| !gone(i)).collect()
}

/// From numbers of grid lines, which start with 1.
fn covered(start: u16, end: u16) -> Covered {
    Line {
        start: usize::from(start.max(1)) - 1,
        end: usize::from(end.max(1)) - 1,
    }
}

impl Gaps {
    pub(super) fn note_grid(&mut self, id: NodeId, info: DetailedGridInfo<String>) {
        let items = info.items.iter().map(|item| {
            [
                covered(item.row_start, item.row_end),
                covered(item.column_start, item.column_end),
            ]
        });
        let placed = Placed::Grid([tracks(&info.rows), tracks(&info.columns)], items.collect());
        self.0.insert(id, placed);
    }

    pub(super) fn note_lanes(&mut self, id: NodeId, info: DetailedGridLanesInfo<String>) {
        let items = info.items.iter().map(|item| covered(item.start, item.end));
        let placed = Placed::Lanes {
            columns: info.grid_axis == AbsoluteAxis::Horizontal,
            tracks: tracks(&info.tracks),
            items: items.collect(),
        };
        self.0.insert(id, placed);
    }
}

/// The gaps between tracks: the numbers on both sides and the middle.
fn between(tracks: &Tracks) -> impl Iterator<Item = (usize, usize, f32)> + '_ {
    tracks.windows(2).map(|pair| {
        let [(a, first), (b, second)] = [pair[0], pair[1]];
        // From right to left the next one is on the left.
        let at = match first.start <= second.start {
            true => (first.end + second.start) * 0.5,
            false => (second.end + first.start) * 0.5,
        };
        (a, b, at)
    })
}

fn crosses(item: Covered, (a, b): (usize, usize)) -> bool {
    item.start <= a && item.end > b
}

fn grid(tracks: &[Tracks; 2], items: &[[Covered; 2]], out: &mut Vec<Segment>) {
    // Columns first: browsers draw the lines between rows over the others.
    for axis in [1, 0] {
        let across = &tracks[1 - axis];
        for (a, b, at) in between(&tracks[axis]) {
            let blocking: Vec<Covered> = (items.iter())
                .filter(|item| crosses(item[axis], (a, b)))
                .map(|item| item[1 - axis])
                .collect();
            let mut run: Option<Line<f32>> = None;
            let mut end = |run: &mut Option<Line<f32>>| {
                if let Some(run) = run.take() {
                    out.push(Segment {
                        upright: axis == 1,
                        at,
                        from: run.start,
                        to: run.end,
                    });
                }
            };
            for &(number, track) in across {
                if (blocking.iter()).any(|item| (item.start..item.end).contains(&number)) {
                    end(&mut run);
                    continue;
                }
                run = Some(run.map_or(track, |run| Line {
                    start: run.start.min(track.start),
                    end: run.end.max(track.end),
                }));
            }
            end(&mut run);
        }
    }
}

/// A child with its margins, along the main axis and across it.
#[derive(Clone, Copy)]
struct Item {
    main: Line<f32>,
    cross: Line<f32>,
    /// It is as high as the line of children it stands in.
    fills: bool,
}

/// One line of a row or column that wraps.
struct Flow {
    items: Vec<Item>,
    cross: Line<f32>,
}

impl Tree {
    pub(super) fn forget_gaps(&mut self) {
        if !self.gaps.0.is_empty() {
            let nodes = &self.nodes;
            self.gaps.0.retain(|&id, _| {
                let node = nodes.get(id);
                node.is_some_and(|node| node.computed.paint.gap_lines().is_some())
            });
        }
    }

    /// The lines in the gaps of a box, in the order they are painted in.
    pub(crate) fn gap_segments(&self, id: NodeId) -> Vec<Segment> {
        let mut out = Vec::new();
        let Some(node) = self.nodes.get(id) else {
            return out;
        };
        if !matches!(node.kind, NodeKind::Box(_)) || Within::of(&node.kind) == Within::Cells {
            return out;
        }
        match (node.computed.layout.display, self.gaps.0.get(&id)) {
            (Display::Flex, _) => self.flow_gaps(id, &mut out),
            (Display::Grid, Some(Placed::Grid(tracks, items))) => grid(tracks, items, &mut out),
            (
                Display::GridLanes,
                Some(Placed::Lanes {
                    columns,
                    tracks,
                    items,
                }),
            ) => self.lane_gaps(id, *columns, tracks, items, &mut out),
            _ => {}
        }
        out
    }

    /// The children in the flow, along and across. `row` says which one is sideways.
    fn flow_items(&self, id: NodeId, row: bool) -> Vec<Item> {
        let stretch = self.nodes[id].computed.layout.align_items;
        let children = self.placed_children(id).iter();
        let nodes = children.filter_map(|&child| self.nodes.get(child));
        nodes
            .filter(|node| {
                let style = &node.computed.layout;
                style.display != Display::None && !style.position.is_out_of_flow()
            })
            .map(|node| {
                let (l, style) = (&node.layout, &node.computed.layout);
                let across = Line {
                    start: l.location.x - l.margin.left,
                    end: l.location.x + l.size.width + l.margin.right,
                };
                let down = Line {
                    start: l.location.y - l.margin.top,
                    end: l.location.y + l.size.height + l.margin.bottom,
                };
                let max = match row {
                    true => style.max_size.height,
                    false => style.max_size.width,
                };
                let (size, margins) = match row {
                    true => (style.size.height, [style.margin.top, style.margin.bottom]),
                    false => (style.size.width, [style.margin.left, style.margin.right]),
                };
                let align = style.align_self.unwrap_or(stretch);
                let fills = size.is_auto()
                    && max.is_auto()
                    && [taffy::AlignItems::NORMAL, taffy::AlignItems::STRETCH].contains(&align);
                Item {
                    main: if row { across } else { down },
                    cross: if row { down } else { across },
                    fills: fills || margins.iter().any(|margin| margin.is_auto()),
                }
            })
            .collect()
    }

    /// The content box, sideways and downwards.
    fn content(&self, id: NodeId) -> [Line<f32>; 2] {
        let l = &self.nodes[id].layout;
        let frame = super::frame(l);
        let p = l.padding;
        [
            Line {
                start: frame.left + p.left,
                end: l.size.width - frame.right - p.right,
            },
            Line {
                start: frame.top + p.top,
                end: l.size.height - frame.bottom - p.bottom,
            },
        ]
    }

    fn flow_gaps(&self, id: NodeId, out: &mut Vec<Segment>) {
        let node = &self.nodes[id];
        let style = &node.computed.layout;
        let row = matches!(
            style.flex_direction,
            FlexDirection::Row | FlexDirection::RowReverse
        );
        let reversed = matches!(
            style.flex_direction,
            FlexDirection::RowReverse | FlexDirection::ColumnReverse
        );
        let backwards = reversed != (row && node.is_rtl());
        let content = self.content(id);
        let (along, across) = (content[usize::from(!row)], content[usize::from(row)]);
        let wraps = style.flex_wrap != FlexWrap::NoWrap;
        let mut flows: Vec<Flow> = Vec::new();
        for item in self.flow_items(id, row) {
            let follows = |last: &Item| match backwards {
                true => item.main.end <= last.main.start + SAME,
                false => item.main.start >= last.main.end - SAME,
            };
            match flows.last_mut() {
                Some(flow) if !wraps || flow.items.last().is_some_and(follows) => {
                    flow.cross.start = flow.cross.start.min(item.cross.start);
                    flow.cross.end = flow.cross.end.max(item.cross.end);
                    flow.items.push(item);
                }
                _ => flows.push(Flow {
                    items: vec![item],
                    cross: item.cross,
                }),
            }
        }
        // From the top or the left, whichever way they wrap.
        flows.sort_by(|a, b| a.cross.start.total_cmp(&b.cross.start));
        let stretched =
            [AlignContent::NORMAL, AlignContent::STRETCH].contains(&style.align_content);
        if let ([flow], false) = (&mut flows[..], wraps) {
            flow.cross = across;
        } else if stretched {
            stretch(&mut flows, across, {
                let gap = if row {
                    style.gap.height
                } else {
                    style.gap.width
                };
                let raw = gap.into_raw();
                match raw.tag() {
                    taffy::style::CompactLength::PERCENT_TAG => {
                        raw.value() * (across.end - across.start)
                    }
                    _ => raw.value(),
                }
            });
        }
        let mut items = Vec::new();
        for flow in &flows {
            for pair in flow.items.windows(2) {
                let (a, b) = match backwards {
                    true => (pair[1], pair[0]),
                    false => (pair[0], pair[1]),
                };
                items.push(Segment {
                    upright: row,
                    at: (a.main.end + b.main.start) * 0.5,
                    from: flow.cross.start,
                    to: flow.cross.end,
                });
            }
        }
        let lines = flows.windows(2).map(|pair| Segment {
            upright: !row,
            at: (pair[0].cross.end + pair[1].cross.start) * 0.5,
            from: along.start,
            to: along.end,
        });
        // As in a grid, those between rows come last.
        if row {
            out.extend(items);
            out.extend(lines);
        } else {
            out.extend(lines);
            out.extend(items);
        }
    }

    /// Between lanes, and above each item that has another one before it in its lane.
    fn lane_gaps(
        &self,
        id: NodeId,
        columns: bool,
        tracks: &Tracks,
        items: &[Covered],
        out: &mut Vec<Segment>,
    ) {
        // Along the lanes first, then across them.
        let boxes = self.flow_items(id, !columns);
        let placed: Vec<(Line<f32>, Covered)> = boxes
            .iter()
            .map(|item| item.main)
            .zip(items.iter().copied())
            .collect();
        let Some(whole) = placed.iter().map(|(at, _)| *at).reduce(|a, b| Line {
            start: a.start.min(b.start),
            end: a.end.max(b.end),
        }) else {
            return;
        };
        let mut lanes = Vec::new();
        for (a, b, at) in between(tracks) {
            let mut blocking: Vec<Line<f32>> = (placed.iter())
                .filter(|(_, lanes)| crosses(*lanes, (a, b)))
                .map(|(at, _)| *at)
                .collect();
            blocking.sort_by(|a, b| a.start.total_cmp(&b.start));
            let mut from = whole.start;
            let ends = blocking.iter().map(|at| (at.start, at.end));
            for (to, next) in ends.chain([(whole.end, whole.end)]) {
                if to - from > SAME {
                    lanes.push(Segment {
                        upright: columns,
                        at,
                        from,
                        to,
                    });
                }
                from = next;
            }
        }
        let mut above = Vec::new();
        for (at, lanes) in &placed {
            let before = placed.iter().filter(|(other, others)| {
                let shares = others.start < lanes.end && lanes.start < others.end;
                shares && other.end <= at.start + SAME && other.start < at.start
            });
            // An item over several lanes stands after the longest of them.
            let Some(end) = before.map(|(other, _)| other.end).reduce(f32::max) else {
                continue;
            };
            let covers =
                |(number, _): &&(usize, Line<f32>)| (lanes.start..lanes.end).contains(number);
            let Some(across) = tracks
                .iter()
                .filter(covers)
                .map(|(_, at)| *at)
                .reduce(|a, b| Line {
                    start: a.start.min(b.start),
                    end: a.end.max(b.end),
                })
            else {
                continue;
            };
            above.push(Segment {
                upright: !columns,
                at: (end + at.start) * 0.5,
                from: across.start,
                to: across.end,
            });
        }
        if columns {
            out.extend(lanes);
            out.extend(above);
        } else {
            out.extend(above);
            out.extend(lanes);
        }
    }
}

/// Lines of children share the room that is left over, and children that do not fill their line
/// do not show how much of it there is.
fn stretch(flows: &mut [Flow], across: Line<f32>, gap: f32) {
    let known = |flow: &Flow| flow.items.iter().any(|item| item.fills);
    let sum: f32 = flows
        .iter()
        .map(|flow| flow.cross.end - flow.cross.start)
        .sum();
    let open = flows.iter().filter(|flow| !known(flow)).count();
    let gaps = gap * flows.len().saturating_sub(1) as f32;
    let room = across.end - across.start - gaps - sum;
    let share = match open {
        0 => 0.0,
        open => (room / open as f32).max(0.0),
    };
    let mut at = across.start;
    if room < -SAME {
        // Out of the box on one side: they stand where they are.
        return;
    }
    for flow in flows {
        let size = flow.cross.end - flow.cross.start + if known(flow) { 0.0 } else { share };
        flow.cross = Line {
            start: at,
            end: at + size,
        };
        at += size + gap;
    }
}
