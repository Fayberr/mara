//! What the pages share: the record behind signals, and the few parts they are built from.

use crate::record::{Answer, Check, Record, STEPS, Status, now, write};
use crate::win;
use mara::prelude::*;
use mara::widgets::Palette;
use std::path::PathBuf;
use std::time::Duration;

pub const TITLE: &str = "Mara desktop check";

#[derive(Clone, Copy)]
pub struct Session {
    pub record: Signal<Record>,
    /// The step shown, or `STEPS` for the last page.
    pub current: Signal<usize>,
    pub saved: Signal<Option<Result<PathBuf, String>>>,
    pub full: Signal<bool>,
    /// The pointer is on the maximize button, as far as Mara was told.
    pub on_maximize: Signal<bool>,
    pub dark: Signal<bool>,
    pub screens: Signal<Vec<MonitorInfo>>,
    folders: Signal<Vec<PathBuf>>,
    /// That of the window. What a button sets off in its own is over once the button is gone.
    pub scope: Scope,
}

impl Session {
    pub fn new(cx: Scope, record: Record, folders: Vec<PathBuf>) -> Self {
        Self {
            current: cx.signal(record.current.min(STEPS)),
            record: cx.signal(record),
            saved: cx.signal(None),
            full: cx.signal(false),
            on_maximize: cx.signal(false),
            dark: cx.signal(false),
            screens: cx.signal(Vec::new()),
            folders: cx.signal(folders),
            scope: cx,
        }
    }

    pub fn save(self) {
        let text = self
            .record
            .with_untracked(|r| r.report(&crate::steps::NAMES));
        let result = self.folders.with_untracked(|folders| write(&text, folders));
        self.saved.set(Some(result));
    }

    pub fn answer(self, step: usize, answer: Answer, note: &str) {
        self.record.update(|r| {
            let step = &mut r.steps[step];
            step.answer = answer;
            step.note = note.trim().to_owned();
            step.time = now();
        });
        self.save();
        self.go(self.record.with_untracked(|r| r.after(step)));
    }

    pub fn go(self, step: usize) {
        let last = STEPS - 1;
        let only_one = self.screens.with_untracked(|s| s.len() == 1);
        let open = |r: &Record| r.asked.contains(&last) && r.steps[last].answer == Answer::Open;
        // Nothing to do there with one screen.
        if step == last && only_one && self.record.with_untracked(open) {
            self.record.update(|r| r.current = last);
            self.answer(last, Answer::Skipped, "only one screen");
            return;
        }
        let step = step.min(STEPS);
        self.record.update(|r| r.current = step);
        self.current.set(step);
    }

    pub fn fact(self, name: &str, value: String) {
        if self.record.with_untracked(|r| r.fact(name) != Some(&value)) {
            self.record.update(|r| r.set_fact(name, value));
        }
    }
}

/// Writes down what one step measures.
#[derive(Clone, Copy)]
pub struct Probe {
    pub session: Session,
    pub step: usize,
}

impl Probe {
    /// Something to do and to measure. Keeps what an earlier visit measured.
    pub fn expect(self, key: &str, label: &str) {
        let known = |r: &Record| r.check(self.step, key).is_some();
        if !self.session.record.with_untracked(known) {
            self.set(key, Some(label), Status::Waiting, String::new());
        }
    }

    pub fn ok(self, key: &str, detail: impl Into<String>) {
        self.set(key, None, Status::Ok, detail.into());
    }

    pub fn differs(self, key: &str, detail: impl Into<String>) {
        let detail = detail.into();
        if self.status(key) != Status::Differs {
            self.event(format!("{key} differs: {detail}"));
        }
        self.set(key, None, Status::Differs, detail);
    }

    pub fn judge(self, key: &str, good: bool, detail: impl Into<String>) {
        match good {
            true => self.ok(key, detail),
            false => self.differs(key, detail),
        }
    }

    /// A value for the file only.
    pub fn info(self, label: &str, detail: impl Into<String>) {
        self.set(label, Some(label), Status::Info, detail.into());
    }

    pub fn event(self, text: impl Into<String>) {
        let text = text.into();
        self.session.record.update(|r| r.event(self.step, text));
    }

    pub fn status(self, key: &str) -> Status {
        let status = |r: &Record| r.check(self.step, key).map(|c| c.status);
        let record = self.session.record;
        record.with_untracked(status).unwrap_or_default()
    }

    fn set(self, key: &str, label: Option<&str>, status: Status, detail: String) {
        let old = self
            .session
            .record
            .with_untracked(|r| r.check(self.step, key).cloned());
        let label = label.map(str::to_owned);
        let label = label.or_else(|| old.as_ref().map(|c| c.label.clone()));
        let check = Check {
            key: key.into(),
            label: label.unwrap_or_else(|| key.into()),
            status,
            detail,
        };
        if old.as_ref() != Some(&check) {
            self.session
                .record
                .update(|r| r.set_check(self.step, check));
        }
    }
}

/// Runs `look` again and again while the page is there, in a real window only.
pub fn watch(cx: Scope, every: u64, look: impl FnMut() + 'static) {
    if try_use_window().is_some() {
        cx.interval(Duration::from_millis(every), look);
    }
}

/// Tells that the window was put away and when it is back. `hidden` is the window's own word for it:
/// while nobody can see a window its timers stand still, so [`watch`] never looks at such a moment.
pub fn watch_hidden(cx: Scope, hidden: Signal<bool>, mut tell: impl FnMut(bool) + 'static) {
    let mut first = true;
    cx.effect(move || {
        let hidden = hidden.get();
        // Both changes may be seen as one, once the window is back. Then only the return is told.
        if !std::mem::take(&mut first) {
            untrack(|| tell(hidden));
        }
    });
}

/// This window as Windows sees it.
pub fn here() -> Option<win::Place> {
    win::place(win::window(TITLE)?)
}

pub fn tone(pick: impl Fn(&Palette) -> Color + 'static) -> impl Fn() -> Color + 'static {
    let theme = use_theme();
    move || theme.with(|t| pick(&t.colors))
}

pub fn sized(pick: impl Fn(&mara::widgets::Theme) -> f32 + 'static) -> impl Fn() -> f32 + 'static {
    let theme = use_theme();
    move || theme.with(|t| pick(t))
}

/// Ordinary text.
pub fn words(line: impl Into<mara::types::SharedStr>) -> Element {
    text(line)
        .font_size_rx(sized(|t| t.text.body))
        .line_height(1.5)
        .wrap_pretty()
}

/// Text that explains or adds to something.
pub fn hint(line: impl Into<mara::types::SharedStr>) -> Element {
    text(line)
        .font_size_rx(sized(|t| t.text.small))
        .line_height(1.45)
        .wrap_pretty()
        .color_rx(tone(|p| p.text_secondary))
}

pub fn hint_rx(line: impl Fn() -> String + 'static) -> Element {
    text_rx(line)
        .font_size_rx(sized(|t| t.text.small))
        .line_height(1.45)
        .wrap_pretty()
        .color_rx(tone(|p| p.text_secondary))
}

/// A framed area, for what is tried out.
pub fn panel() -> Element {
    column()
        .padding(18.0)
        .gap(14.0)
        .radius(12.0)
        .bg_rx(tone(|p| p.surface))
        .border_rx({
            let line = tone(|p| p.border);
            move || (1.0, line())
        })
}

/// Controls beside each other, in more lines where it is narrow.
pub fn line() -> Element {
    row().wrap(true).gap(10.0).align(Align::Center)
}
