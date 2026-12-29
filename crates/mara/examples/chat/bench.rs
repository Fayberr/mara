use crate::model::Chat;
use mara::platform::{RunnerHandle, WindowId};
use mara::prelude::*;
use mara::scene::host::{Frame, Wakeup, WindowContent};
use mara::types::{
    KeyCode, KeyEvent, KeyState, Modifiers, PointerButton, PointerEvent, PointerEventKind,
    PointerId, PointerType, WindowEvent,
};
use std::time::{Duration, Instant};

enum Phase {
    First,
    Start,
    Scroll,
    Focus,
    Type(u32),
    Settle,
    CheckIdle,
    Idle(Option<u64>),
    Done,
}

pub struct Bench {
    started: Instant,
    id: WindowId,
    handle: RunnerHandle,
    phase: Phase,
    next: Instant,
    scroll: Samples,
    typed: Samples,
    height: f32,
}

#[derive(Default)]
struct Samples {
    count: u32,
    total: Duration,
    worst: Duration,
}

impl Samples {
    fn record(&mut self, time: Duration) {
        self.total += time;
        self.worst = self.worst.max(time);
        self.count += 1;
    }

    fn print(&self, name: &str) {
        println!(
            "{name}: {} samples, average {:.3} ms, worst {:.3} ms",
            self.count,
            self.total.as_secs_f64() * 1000.0 / f64::from(self.count.max(1)),
            self.worst.as_secs_f64() * 1000.0
        );
    }
}

impl Bench {
    pub fn new(started: Instant, id: WindowId, handle: RunnerHandle) -> Self {
        Self {
            started,
            id,
            handle,
            phase: Phase::First,
            next: started,
            scroll: Samples::default(),
            typed: Samples::default(),
            height: 0.0,
        }
    }

    pub fn wakeup(&self) -> Wakeup {
        if matches!(self.phase, Phase::Done) {
            Wakeup::Idle
        } else {
            Wakeup::At(self.next)
        }
    }

    pub fn frame<'ui>(&mut self, ui: &'ui mut Ui, chat: &Chat, now: Instant) -> Frame<'ui> {
        if now < self.next {
            return ui.frame(now);
        }
        let start = Instant::now();
        let phase = std::mem::replace(&mut self.phase, Phase::Done);
        self.next = now;
        let mut sample = None;
        match phase {
            Phase::First => {
                self.phase = Phase::Start;
                self.next = now + Duration::from_millis(300);
            }
            Phase::Start => {
                println!("Private memory after startup: {:?} KiB", private_kib());
                chat.scroll.to_start();
                self.phase = Phase::Scroll;
            }
            Phase::Scroll => {
                let info = chat.scroll.info();
                self.height = self.height.max(info.max.y + info.viewport.height);
                if info.at_end() && info.max.y > 0.0 {
                    self.scroll.print("Scroll input and UI frame");
                    println!(
                        "Full content height: {:.0} px. Private memory after scroll: {:?} KiB",
                        self.height,
                        private_kib()
                    );
                    self.phase = Phase::Focus;
                } else if let Some(id) = ui.find("timeline") {
                    let step = (info.viewport.height * 0.8).max(1.0);
                    ui.set_scroll_offset(id, Point::new(0.0, info.offset.y + step));
                    sample = Some(&mut self.scroll);
                    self.phase = Phase::Scroll;
                }
            }
            Phase::Focus => {
                if let Some(rect) = ui.find("composer").and_then(|id| ui.bounds(id)) {
                    click(ui, rect.center());
                }
                self.phase = Phase::Type(0);
            }
            Phase::Type(n) => {
                const MESSAGE: &[u8] = b"The west path is clear. I left the map beside the kettle. We can meet outside at nine.";
                if let Some(&byte) = MESSAGE.get(n as usize) {
                    let text = SharedStr::from(char::from(byte).to_string());
                    let mut key = KeyEvent::new(
                        Key::Character(text.clone()),
                        KeyCode::Unidentified,
                        KeyState::Pressed,
                        Modifiers::NONE,
                    );
                    key.text = Some(text);
                    ui.handle(WindowEvent::Key(key));
                    self.phase = Phase::Type(n + 1);
                    sample = Some(&mut self.typed);
                } else {
                    assert_eq!(
                        chat.draft.with_untracked(String::len),
                        MESSAGE.len(),
                        "benchmark typed the whole draft"
                    );
                    self.typed.print("One typed character and UI frame");
                    click(ui, Point::new(430.0, 28.0));
                    self.phase = Phase::Settle;
                    self.next = now + Duration::from_millis(1500);
                }
            }
            Phase::Settle => {
                self.phase = Phase::CheckIdle;
                self.next = now;
            }
            Phase::CheckIdle => {
                println!("UI wakeup at idle: {:?}", ui.next_wakeup());
                self.phase = Phase::Idle(cpu_ticks());
                self.next = now + Duration::from_secs(10);
            }
            Phase::Idle(start) => {
                println!(
                    "Idle CPU ticks over 10 s: {:?}, private memory: {:?} KiB",
                    start.zip(cpu_ticks()).map(|(a, b)| b.saturating_sub(a)),
                    private_kib()
                );
                let _ = self.handle.close_window(self.id);
            }
            Phase::Done => {}
        }
        let frame = ui.frame(now);
        if matches!(phase, Phase::First) {
            println!(
                "Process start to first completed UI frame: {:.2} ms",
                self.started.elapsed().as_secs_f64() * 1000.0
            );
        }
        if let Some(samples) = sample {
            samples.record(start.elapsed());
        }
        frame
    }
}

fn click(ui: &mut Ui, point: Point) {
    for kind in [
        PointerEventKind::Down(PointerButton::Primary),
        PointerEventKind::Up(PointerButton::Primary),
    ] {
        ui.handle(WindowEvent::Pointer(PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            point,
            Modifiers::NONE,
        )));
    }
}

fn private_kib() -> Option<u64> {
    let smaps = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
    Some(
        smaps
            .lines()
            .filter_map(|line| {
                let (key, value) = line.split_once(':')?;
                matches!(key, "Private_Clean" | "Private_Dirty")
                    .then(|| value.split_whitespace().next()?.parse::<u64>().ok())
                    .flatten()
            })
            .sum(),
    )
}

fn cpu_ticks() -> Option<u64> {
    let data = std::fs::read_to_string("/proc/self/stat").ok()?;
    let (_, fields) = data.rsplit_once(')')?;
    let mut fields = fields.split_whitespace().skip(11);
    Some(fields.next()?.parse::<u64>().ok()? + fields.next()?.parse::<u64>().ok()?)
}
