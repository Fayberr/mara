//! Messenger-scale stress example:
//! - 100,000 messages with mixed content (plain, styled spans, links, code, inline pills, reactions, replies)
//! - 200 channels with unread badges
//! - 500 members with presence indicators
//! - 30 incoming messages per second
//! - animated typing indicator
//!
//! Run live:
//!   `scripts/cargo run --release -p mara --example stress`
//! Run simulated 30-minute leak check (headless, 54,000 incoming messages):
//!   `scripts/cargo test --release -p mara --example stress simulate_30_minutes -- --ignored --nocapture`

use mara::prelude::*;
use mara::reactive::SignalSender;
use mara::scene::{LineCap, Op, Path as ScenePath, PathOp, PathPaint, Scene, Stroke};
use mara::ui::{Leaf, LeafCx, leaf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const INITIAL_MESSAGES: usize = 100_000;
const CHANNEL_COUNT: usize = 200;
const MEMBER_COUNT: usize = 500;
const INCOMING_PER_SEC: usize = 30;

#[derive(Clone, Copy, PartialEq, Eq)]
enum MsgKind {
    Day,
    Plain,
    Styled,
    Code,
    Reply,
}

#[derive(Clone, PartialEq)]
struct StressMsg {
    id: u64,
    author: usize,
    kind: MsgKind,
    body: SharedStr,
    time: SharedStr,
    quote: Option<SharedStr>,
    reactions: u32,
}

#[derive(Clone, PartialEq)]
struct Member {
    name: SharedStr,
    initials: SharedStr,
    hue: f32,
    presence: u8,
}

#[derive(Clone, PartialEq)]
struct Channel {
    name: SharedStr,
    unread: u32,
}

#[derive(Clone, Copy)]
struct StressState {
    channel: Signal<usize>,
    channels: Signal<Vec<Channel>>,
    messages: Signal<Vec<StressMsg>>,
    members: Signal<Vec<Member>>,
    typing_users: Signal<usize>,
    serial: Signal<u64>,
    scroll: ScrollHandle,
}

const BODIES: [&str; 6] = [
    "Checked the telemetry rollup for cluster eu-west-2; p99 latency held flat under load.",
    "Updated the deploy runbook and linked the rollout checklist for anyone on call tonight.",
    "Remember to rebase before pushing schema migrations so the replay order stays clean.",
    "Just merged the memory pool clamp fix; private RSS stays steady across channel hops.",
    "Coffee machine on floor four is back online after the filter swap this morning.",
    "Can someone double check the mobile breakpoint widths before we freeze the release?",
];

fn make_members() -> Vec<Member> {
    let first = [
        "Maya", "Sam", "Nora", "Eli", "June", "Alex", "Priya", "Owen", "Iris", "Leo",
    ];
    let last = [
        "Chen", "Rivera", "Bell", "Foster", "Park", "Morgan", "Patel", "Brooks", "Kim", "Hayes",
    ];
    (0..MEMBER_COUNT)
        .map(|i| {
            let f = first[i % first.len()];
            let l = last[(i / first.len()) % last.len()];
            let name = format!("{f} {l} {}", i + 1);
            let initials = format!(
                "{}{}",
                f.chars().next().unwrap_or('A'),
                l.chars().next().unwrap_or('B')
            );
            Member {
                name: name.into(),
                initials: initials.into(),
                hue: ((i * 47) % 360) as f32,
                presence: (i % 5) as u8,
            }
        })
        .collect()
}

fn make_channels() -> Vec<Channel> {
    let groups = [
        "eng", "ops", "design", "product", "support", "field", "release", "random",
    ];
    (0..CHANNEL_COUNT)
        .map(|i| Channel {
            name: format!("{}-{:03}", groups[i % groups.len()], i + 1).into(),
            unread: if i % 7 == 0 { (i % 9 + 1) as u32 } else { 0 },
        })
        .collect()
}

fn make_initial_messages() -> Vec<StressMsg> {
    let mut out = Vec::with_capacity(INITIAL_MESSAGES);
    for i in 0..INITIAL_MESSAGES {
        let kind = match i % 250 {
            0 => MsgKind::Day,
            17 | 93 => MsgKind::Code,
            41 | 141 => MsgKind::Styled,
            63 | 199 => MsgKind::Reply,
            _ => MsgKind::Plain,
        };
        let body: SharedStr = match kind {
            MsgKind::Day => format!("Day {}", i / 250 + 1).into(),
            MsgKind::Code => "cargo test --release -p mara --example stress".into(),
            _ => BODIES[i % BODIES.len()].into(),
        };
        out.push(StressMsg {
            id: i as u64,
            author: i % MEMBER_COUNT,
            kind,
            body,
            time: format!("{:02}:{:02}", (i / 60) % 24, i % 60).into(),
            quote: (kind == MsgKind::Reply)
                .then(|| SharedStr::from("Previous context from the same thread")),
            reactions: if i % 11 == 0 { (i % 5 + 1) as u32 } else { 0 },
        });
    }
    out
}

impl StressState {
    fn new(cx: Scope, live: bool) -> Self {
        let messages = make_initial_messages();
        let last = messages.len().saturating_sub(1);
        let state = Self {
            channel: cx.signal(0),
            channels: cx.signal(make_channels()),
            messages: cx.signal(messages),
            members: cx.signal(make_members()),
            typing_users: cx.signal(2),
            serial: cx.signal(INITIAL_MESSAGES as u64),
            scroll: cx.scroll_handle(),
        };
        state.scroll.scroll_to_index(last);
        if live {
            state.spawn_incoming(cx);
        }
        state
    }

    fn ingest_batch(&self, count: usize) {
        let mut next_id = self.serial.get_untracked();
        let follow = self.scroll.info().at_end();
        self.messages.update(|list| {
            list.reserve(count);
            for i in 0..count {
                let id = next_id;
                next_id += 1;
                let kind = match id % 30 {
                    0 => MsgKind::Code,
                    5 => MsgKind::Styled,
                    11 => MsgKind::Reply,
                    _ => MsgKind::Plain,
                };
                list.push(StressMsg {
                    id,
                    author: (id as usize) % MEMBER_COUNT,
                    kind,
                    body: if kind == MsgKind::Code {
                        "metrics.record(\"frame_ms\", elapsed)".into()
                    } else {
                        BODIES[(id as usize + i) % BODIES.len()].into()
                    },
                    time: "Now".into(),
                    quote: (kind == MsgKind::Reply).then(|| SharedStr::from("Thread reference")),
                    reactions: if id.is_multiple_of(9) { 1 } else { 0 },
                });
            }
        });
        self.serial.set(next_id);
        let target_ch = (next_id as usize) % CHANNEL_COUNT;
        let active = self.channel.get_untracked();
        if target_ch != active {
            self.channels.update(|chs| {
                chs[target_ch].unread = chs[target_ch].unread.saturating_add(1);
            });
        }
        self.typing_users.set(((next_id / 30) % 4) as usize + 1);
        if follow {
            self.scroll.scroll_to_index(
                self.messages
                    .with_untracked(|list| list.len().saturating_sub(1)),
            );
        }
    }

    // Only the headless simulation switches channels.
    #[cfg(test)]
    fn switch_channel(&self, idx: usize) {
        if idx >= CHANNEL_COUNT {
            return;
        }
        self.channel.set(idx);
        self.channels.update(|chs| chs[idx].unread = 0);
    }

    fn spawn_incoming(&self, cx: Scope) {
        let tick = cx.signal(0_u64);
        let state = *self;
        cx.effect(move || {
            if tick.get() > 0 {
                mara::reactive::untrack(|| state.ingest_batch(1));
            }
        });
        let (stop, rx) = mpsc::channel::<()>();
        let sender: SignalSender<u64> = tick.sender();
        let interval = Duration::from_secs_f64(1.0 / INCOMING_PER_SEC as f64);
        std::thread::spawn(move || {
            for n in 1_u64.. {
                if rx.recv_timeout(interval) != Err(mpsc::RecvTimeoutError::Timeout)
                    || !sender.set(n)
                {
                    break;
                }
            }
        });
        cx.on_cleanup(move || drop(stop));
    }
}

struct TypingDots {
    started: Option<Instant>,
    color: Color,
}

impl Leaf for TypingDots {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::new(28.0, 12.0)
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
        let started = *self.started.get_or_insert(cx.now);
        let t = cx.now.saturating_duration_since(started).as_secs_f32() * 4.5;
        cx.animate();
        for i in 0..3 {
            let phase = (t - i as f32 * 0.7).sin() * 0.5 + 0.5;
            let r = 2.0 + phase * 1.2;
            let c = Point::new(rect.x + 5.0 + i as f32 * 9.0, rect.center().y - phase * 2.0);
            let mut p = ScenePath::new();
            p.move_to(Point::new(c.x - r, c.y));
            p.line_to(Point::new(c.x + r, c.y));
            let mut stroke = Stroke::new(r * 2.0);
            stroke.cap = LineCap::Round;
            out.push(Op::Path(PathOp::new(
                p,
                PathPaint::Stroke(stroke),
                self.color.with_alpha(0.35 + phase * 0.65),
            )));
        }
    }
}

fn message_row(state: StressState, item: Signal<StressMsg>) -> Element {
    let m = item.get_untracked();
    let member = state.members.with_untracked(|list| list[m.author].clone());
    match m.kind {
        MsgKind::Day => row()
            .padding((8.0, 16.0))
            .gap(10.0)
            .align(Align::Center)
            .child(divider().grow(1.0))
            .child(
                text(m.body)
                    .font_size(11.0)
                    .font_weight(weight::SEMIBOLD)
                    .color(Color::hex(0x64748b)),
            )
            .child(divider().grow(1.0)),
        _ => {
            let body: Element = match m.kind {
                MsgKind::Code => row()
                    .padding((6.0, 10.0))
                    .radius(6.0)
                    .bg(Color::hex(0x0f172a))
                    .color(Color::hex(0xe2e8f0))
                    .child(text(m.body).font_family("JetBrains Mono").font_size(12.0)),
                MsgKind::Styled => rich_text([
                    span(m.body),
                    span(" "),
                    span("#release")
                        .color(Color::hex(0x2563eb))
                        .bold()
                        .link(m.id),
                    span(" "),
                    inline(badge("NEW").tone(Tone::Accent).margin((0.0, 2.0))),
                ])
                .font_size(13.0),
                _ => text(m.body).font_size(13.0),
            };
            row()
                .padding((5.0, 14.0))
                .gap(10.0)
                .align(Align::Start)
                .child(
                    row()
                        .size(28.0)
                        .shrink(0.0)
                        .center()
                        .radius(7.0)
                        .bg(Color::oklch(0.88, 0.05, member.hue))
                        .color(Color::oklch(0.32, 0.09, member.hue))
                        .font_size(11.0)
                        .font_weight(weight::SEMIBOLD)
                        .child(text(member.initials).text_wrap(false)),
                )
                .child(
                    column()
                        .grow(1.0)
                        .min_width(0.0)
                        .gap(2.0)
                        .child(
                            row()
                                .gap(8.0)
                                .align(Align::Center)
                                .child(
                                    text(member.name)
                                        .font_size(12.5)
                                        .font_weight(weight::SEMIBOLD),
                                )
                                .child(text(m.time).font_size(11.0).color(Color::hex(0x64748b))),
                        )
                        .child(m.quote.map(|q| {
                            row()
                                .padding((2.0, 8.0))
                                .border_left(2.0, Color::hex(0x94a3b8))
                                .child(text(q).font_size(11.5).color(Color::hex(0x64748b)))
                        }))
                        .child(body)
                        .child(
                            (m.reactions > 0)
                                .then(|| badge(format!("+{}", m.reactions)).tone(Tone::Neutral)),
                        ),
                )
        }
    }
}

fn build_stress(cx: Scope, live: bool) -> (Element, StressState) {
    let state = StressState::new(cx, live);
    let theme = provide_theme(Theme::light());

    let root = themed(theme, move |_| {
        let channels = column()
            .width(200.0)
            .shrink(0.0)
            .bg(Color::hex(0xf1f5f9))
            .border_right(1.0, Color::hex(0xe2e8f0))
            .child(
                text("Channels (200)")
                    .padding((10.0, 12.0))
                    .font_weight(weight::SEMIBOLD),
            )
            .child(
                virtual_list(
                    state.channels,
                    28.0,
                    |c| c.name.clone(),
                    move |_, ch| {
                        let c = ch.get_untracked();
                        let name = c.name.clone();
                        row()
                            .height(28.0)
                            .padding_x(10.0)
                            .gap(6.0)
                            .align(Align::Center)
                            .child(
                                text(format!("# {}", name))
                                    .grow(1.0)
                                    .font_size(12.0)
                                    .max_lines(1)
                                    .ellipsis(true),
                            )
                            .child(show(
                                move || ch.with(|x| x.unread > 0),
                                move |_| {
                                    badge(ch.with(|x| x.unread.to_string())).tone(Tone::Accent)
                                },
                            ))
                    },
                )
                .grow(1.0)
                .min_height(0.0),
            );

        let timeline = column()
            .grow(1.0)
            .min_width(0.0)
            .min_height(0.0)
            .bg(Color::WHITE)
            .child(
                row()
                    .height(48.0)
                    .shrink(0.0)
                    .padding_x(14.0)
                    .align(Align::Center)
                    .justify(Justify::SpaceBetween)
                    .border_bottom(1.0, Color::hex(0xe2e8f0))
                    .child(
                        text_rx(move || format!("# channel-{}", state.channel.get() + 1))
                            .font_size(15.0)
                            .font_weight(weight::SEMIBOLD),
                    )
                    .child(
                        text_rx(move || format!("{} messages", state.messages.with(Vec::len)))
                            .font_size(12.0)
                            .color(Color::hex(0x64748b)),
                    ),
            )
            .child(
                virtual_list(
                    state.messages,
                    56.0,
                    |m| m.id,
                    move |_, item| message_row(state, item),
                )
                .grow(1.0)
                .min_height(0.0)
                .test_id("stress-timeline")
                .scroll_handle(state.scroll),
            )
            .child(
                row()
                    .height(26.0)
                    .shrink(0.0)
                    .padding_x(14.0)
                    .gap(8.0)
                    .align(Align::Center)
                    .border_top(1.0, Color::hex(0xe2e8f0))
                    .child(leaf(
                        TypingDots {
                            started: None,
                            color: Color::hex(0x2563eb),
                        },
                        || (),
                    ))
                    .child(
                        text_rx(move || {
                            format!("{} people are typing...", state.typing_users.get())
                        })
                        .font_size(11.5)
                        .color(Color::hex(0x64748b)),
                    ),
            );

        let members = column()
            .width(196.0)
            .shrink(0.0)
            .bg(Color::hex(0xf8fafc))
            .border_left(1.0, Color::hex(0xe2e8f0))
            .child(
                text("Members (500)")
                    .padding((10.0, 12.0))
                    .font_weight(weight::SEMIBOLD),
            )
            .child(
                virtual_list(
                    state.members,
                    30.0,
                    |m| m.name.clone(),
                    |_, item| {
                        let m = item.get_untracked();
                        let dot = match m.presence {
                            0 | 1 => Color::hex(0x22c55e),
                            2 => Color::hex(0xf59e0b),
                            _ => Color::hex(0x94a3b8),
                        };
                        row()
                            .height(30.0)
                            .padding_x(10.0)
                            .gap(8.0)
                            .align(Align::Center)
                            .child(row().size(8.0).rounded_full().bg(dot).shrink(0.0))
                            .child(text(m.name).font_size(12.0).max_lines(1).ellipsis(true))
                    },
                )
                .grow(1.0)
                .min_height(0.0),
            );

        row()
            .width(pct(100.0))
            .height(pct(100.0))
            .child(channels)
            .child(timeline)
            .child(members)
    });
    (root, state)
}

fn main() -> mara::Result<()> {
    let window =
        Window::new("Mara Stress (100k messages, 200 channels, 500 members)").size(1280.0, 820.0);
    App::new()
        .window(window, |cx| build_stress(cx, true).0)
        .run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara::reactive::Runtime;
    use mara_testing::TestApp;

    fn private_mb() -> f64 {
        let Ok(smaps) = std::fs::read_to_string("/proc/self/smaps_rollup") else {
            return 0.0;
        };
        let kib: u64 = smaps
            .lines()
            .filter_map(|line| {
                let (k, v) = line.split_once(':')?;
                matches!(k, "Private_Clean" | "Private_Dirty")
                    .then(|| v.split_whitespace().next()?.parse::<u64>().ok())
                    .flatten()
            })
            .sum();
        kib as f64 / 1024.0
    }

    #[test]
    #[ignore = "30-minute stress simulation; run in release with --ignored --nocapture"]
    fn simulate_30_minutes() {
        let mut state_slot = None;
        let mut app = TestApp::builder()
            .size(1280.0, 820.0)
            .verify_damage(false)
            .build(|cx| {
                let (el, state) = build_stress(cx, false);
                state_slot = Some(state);
                el
            });
        let state = state_slot.expect("state");
        app.advance(100);

        println!(
            "minute,msgs,ui_nodes,rx_scopes,rx_nodes,rx_subs,priv_mb,glyph_kb,path_kb,shadow_kb,pooled_kb,traversal_kb,frame_ms"
        );
        let start_stats = (
            app.stats().nodes,
            Runtime::stats().nodes,
            Runtime::stats().scopes,
            private_mb(),
        );

        // Simulate 30 minutes = 1,800 seconds at 30 incoming msg/s (54,000 messages).
        for minute in 0..=30 {
            if minute > 0 {
                let t0 = Instant::now();
                // 60 seconds per minute, batching 30 incoming messages per simulated second
                // with typing animation ticks and a channel switch every minute.
                for _sec in 0..60 {
                    state.ingest_batch(INCOMING_PER_SEC);
                    app.advance(16);
                }
                state.switch_channel(minute % CHANNEL_COUNT);
                app.render();
                app.trim_renderer();
                let frame_ms = t0.elapsed().as_secs_f64() * 1000.0;
                let rx = Runtime::stats();
                let rm = app.renderer_memory();
                let msgs = state.messages.with_untracked(Vec::len);
                println!(
                    "{minute},{msgs},{},{},{},{},{:.2},{},{},{},{},{},{:.1}",
                    app.stats().nodes,
                    rx.scopes,
                    rx.nodes,
                    rx.subscriptions,
                    private_mb(),
                    rm.glyph_cache_bytes / 1024,
                    rm.path_cache_bytes / 1024,
                    rm.shadow_cache_bytes / 1024,
                    rm.pooled_bytes / 1024,
                    rm.traversal_bytes / 1024,
                    frame_ms
                );
            } else {
                let rx = Runtime::stats();
                let rm = app.renderer_memory();
                let msgs = state.messages.with_untracked(Vec::len);
                println!(
                    "0,{msgs},{},{},{},{},{:.2},{},{},{},{},{},0.0",
                    app.stats().nodes,
                    rx.scopes,
                    rx.nodes,
                    rx.subscriptions,
                    private_mb(),
                    rm.glyph_cache_bytes / 1024,
                    rm.path_cache_bytes / 1024,
                    rm.shadow_cache_bytes / 1024,
                    rm.pooled_bytes / 1024,
                    rm.traversal_bytes / 1024,
                );
            }
        }
        let end_stats = (
            app.stats().nodes,
            Runtime::stats().nodes,
            Runtime::stats().scopes,
            private_mb(),
        );
        println!(
            "summary: ui_nodes {} -> {} | rx_nodes {} -> {} | rx_scopes {} -> {} | priv_mb {:.2} -> {:.2}",
            start_stats.0,
            end_stats.0,
            start_stats.1,
            end_stats.1,
            start_stats.2,
            end_stats.2,
            start_stats.3,
            end_stats.3
        );
    }
}
