//! The window around the steps: title bar, list of steps, the page, and the answers below it.

use crate::record::{Answer, Check, Record, STEPS, Status};
use crate::session::*;
use crate::steps::{self, GUIDES, NAMES};
use crate::win;
use mara::prelude::*;
use mara::types::ColorScheme;
use mara::ui::{accent_color, text_scale};

pub fn view(cx: Scope, session: Session) -> Element {
    cx.provide_context(session);
    let window = try_use_window();
    follow_window(cx, session);
    steps::system::follow(cx, session);

    let theme = cx.signal(Theme::light());
    cx.effect(move || {
        let base = match session.dark.get() {
            true => Theme::dark(),
            false => Theme::light(),
        };
        let sized = base.with_text_scale(text_scale());
        theme.set(match accent_color() {
            Some(color) => sized.with_accent(color),
            None => sized,
        });
    });
    let on_key = move |e: &mut Event| {
        let Some(key) = e.key() else { return };
        if key.repeat {
            return;
        }
        match key.code {
            KeyCode::Function(11) => steps::window::set_full(session, window.as_ref(), None, "F11"),
            KeyCode::Escape if session.full.get_untracked() => {
                steps::window::set_full(session, window.as_ref(), Some(false), "Esc");
            }
            _ => return,
        }
        e.prevent_default();
    };
    themed(theme, move |_| {
        let windowed = move || !session.full.get();
        column()
            .full()
            .bg_rx(tone(|p| p.canvas))
            .on_key_down(on_key.clone())
            .child(show(windowed, title_bar))
            .child(
                row().grow(1.0).min_height(0.0).child(list(session)).child(
                    column()
                        .grow(1.0)
                        .min_width(0.0)
                        .child(dynamic(move |cx| page(cx, session, session.current.get()))),
                ),
            )
    })
}

/// Keeps the look and the facts about the screens up to date.
fn follow_window(cx: Scope, session: Session) {
    let Some(window) = try_use_window() else {
        return;
    };
    let scheme = window.color_scheme();
    cx.effect(move || {
        session.dark.set(scheme.get() == ColorScheme::Dark);
    });
    let monitors = window.monitors();
    cx.effect(move || {
        let screens = monitors.get();
        let words = screens.iter().enumerate().map(|(i, m)| {
            let (w, h) = (m.bounds_px.width, m.bounds_px.height);
            let main = if m.primary { ", main screen" } else { "" };
            format!("{}: {w} x {h} at {:.0} %{main}", i + 1, m.scale * 100.0)
        });
        let words = words.collect::<Vec<_>>().join("; ");
        untrack(|| session.fact("Screens", words));
        session.screens.set(screens);
    });
}

const CROSS: &str = "M1.35 .65 6 5.3 10.65 .65 11.35 1.35 6.7 6 11.35 10.65 10.65 11.35 6 6.7 1.35 \
                     11.35 .65 10.65 5.3 6 .65 1.35Z";

fn title_bar(_: Scope) -> Element {
    let session = use_context::<Session>();
    let on_maximize = move |there: bool| {
        if let Some(session) = session {
            session.on_maximize.set(there);
        }
    };
    let window = try_use_window();
    let caption = |name: &'static str, shape: Element, close: bool, run: fn(&WindowHandle)| {
        let window = window.clone();
        let wash = use_theme();
        row()
            .width(46.0)
            .height(38.0)
            .center()
            .role(Role::Button)
            .aria_label(name)
            .hover(move |s| match close {
                true => s.bg(Color::hex(0xc42b1c)).color(Color::WHITE),
                false => s.bg(wash.with_untracked(|t| t.colors.hover)),
            })
            .active(move |s| match close {
                true => s.bg(Color::hex(0xa82418)).color(Color::WHITE),
                false => s.bg(wash.with_untracked(|t| t.colors.active)),
            })
            .on_pointer_down(|e| e.prevent_default())
            .on_click(move || {
                if let Some(window) = &window {
                    run(window);
                }
            })
            .child(shape)
    };
    let drawn = |d: &'static str| {
        // Filled, so that the sign takes the text color and sits on whole pixels.
        svg_path(d).view_box(0.0, 0.0, 12.0, 12.0).size(12.0)
    };
    let maximized = window.as_ref().map(WindowHandle::maximized);
    let middle = dynamic(move |_| match maximized.is_some_and(|m| m.get()) {
        true => drawn("M1 3H9V11H1Z M2 4V10H8V4Z M3 1H11V9H10V2H3Z"),
        false => drawn("M1 1H11V11H1Z M2 2V10H10V2Z"),
    });
    titlebar_drag(
        row()
            .height(38.0)
            .shrink(0.0)
            .align(Align::Center)
            .justify(Justify::SpaceBetween)
            .child(
                row()
                    .padding_left(16.0)
                    .child(text(TITLE).font_size(12.5).font_weight(weight::MEDIUM)),
            )
            .child(
                row()
                    .child(titlebar_interactive(caption(
                        "Minimize",
                        drawn("M1 6H11V7H1Z"),
                        false,
                        WindowHandle::minimize,
                    )))
                    .child(titlebar_maximize(
                        caption(
                            "Maximize or restore",
                            middle,
                            false,
                            WindowHandle::toggle_maximize,
                        )
                        .on_pointer_enter(move |_| on_maximize(true))
                        .on_pointer_leave(move |_| on_maximize(false)),
                    ))
                    .child(titlebar_interactive(caption(
                        "Close",
                        drawn(CROSS),
                        true,
                        WindowHandle::close,
                    ))),
            ),
    )
}

/// The state of one thing, as a small round sign: done, wrong, or still open with its number.
fn sign(state: impl Fn() -> Option<bool> + Copy + 'static, number: usize) -> Element {
    const WRONG: &str = "M8 3.2a.9.9 0 0 1 .9.95l-.25 4.5a.65.65 0 0 1-1.3 0l-.25-4.5A.9.9 0 0 1 8 \
                         3.2Zm0 7.4a1 1 0 1 1 0 2 1 1 0 0 1 0-2Z";
    let filled = |good: bool| {
        let ink = tone(move |p| if good { p.on_success } else { p.on_danger });
        svg_path(if good { icons::CHECK } else { WRONG })
            .view_box(0.0, 0.0, 16.0, 16.0)
            .size_rx(sized(|t| t.text.body))
            .color_rx(ink)
    };
    let side = sized(|t| (t.text.body * 1.5).round());
    row().size_rx(side).shrink(0.0).child(dynamic(move |_| {
        let disc = row().full().rounded_full().center();
        let Some(good) = state() else {
            let line = tone(|p| p.border_control);
            let disc = disc.border_rx(move || (1.0, line()));
            return match number {
                0 => disc,
                _ => disc.child(
                    text(number.to_string())
                        .font_size_rx(sized(|t| t.text.caption * 0.95))
                        .color_rx(tone(|p| p.text_secondary)),
                ),
            };
        };
        disc.bg_rx(tone(move |p| if good { p.success } else { p.danger }))
            .child(filled(good))
    }))
}

fn list(session: Session) -> Element {
    let entry = move |step: usize, name: &'static str| {
        let answer = move || session.record.with(|r| r.steps.get(step).map(|s| s.answer));
        let state = move || match answer() {
            Some(Answer::Right) => Some(true),
            Some(Answer::Wrong) => Some(false),
            _ => None,
        };
        let here = move || session.current.get() == step;
        let wash = use_theme();
        row()
            .gap(10.0)
            .padding((7.0, 10.0))
            .radius(8.0)
            .align(Align::Center)
            .role(Role::Button)
            .aria_label(name)
            .focusable(true)
            .test_id(format!("step-{}", step + 1))
            .bg_rx(move || match here() {
                true => wash.with(|t| t.colors.accent_subtle),
                false => Color::TRANSPARENT,
            })
            .hover(move |s| match here() {
                true => s,
                false => s.bg(wash.with_untracked(|t| t.colors.hover)),
            })
            .focus_visible(move |s| {
                let ring = wash.with_untracked(|t| t.colors.focus_ring);
                s.outline_with(Outline::new(2.0, ring).offset(-2.0))
            })
            .on_click(move || session.go(step))
            .child(match step < STEPS {
                true => sign(state, step + 1),
                false => row().width_rx(sized(|t| t.text.body * 1.5)),
            })
            .child(
                column()
                    .grow(1.0)
                    .min_width(0.0)
                    .child(
                        text(name)
                            .font_size_rx(sized(|t| t.text.body))
                            .font_weight_rx(move || match here() {
                                true => weight::SEMIBOLD,
                                false => weight::NORMAL,
                            }),
                    )
                    .child(show(
                        move || answer() == Some(Answer::Skipped),
                        |_| {
                            text("skipped")
                                .font_size_rx(sized(|t| t.text.caption))
                                .color_rx(tone(|p| p.text_muted))
                        },
                    )),
            )
    };
    let asked = session.record.with_untracked(|r| r.asked.clone());
    column()
        .width_rx(sized(|t| (t.text.body * 17.0).min(330.0)))
        .shrink(0.0)
        .min_height(0.0)
        .overflow_y(Overflow::Scroll)
        .padding((4.0, 10.0, 12.0, 10.0))
        .gap(2.0)
        .children(asked.into_iter().map(|i| entry(i, NAMES[i])))
        .child(entry(STEPS, "Finish"))
}

fn page(cx: Scope, session: Session, step: usize) -> Element {
    if step >= STEPS {
        return finish(session);
    }
    let guide = &GUIDES[step];
    let failed = cx.signal(
        session
            .record
            .with_untracked(|r| r.steps[step].errors.last().cloned()),
    );
    let probe = Probe { session, step };
    let body = dynamic(move |cx| match failed.get() {
        Some(error) => broken(error, failed),
        None => steps::page(cx, probe),
    });
    let number = session.record.with_untracked(|r| match r.asked.len() {
        STEPS => format!("Step {} of {STEPS}", step + 1),
        // The numbers stay those of the whole check, which the file uses as well.
        _ => format!("Step {}", step + 1),
    });
    let head = column()
        .gap(6.0)
        .child(
            text(number)
                .font_size_rx(sized(|t| t.text.small))
                .font_weight(weight::MEDIUM)
                .color_rx(tone(|p| p.accent_text)),
        )
        .child(
            text(NAMES[step])
                .font_size_rx(sized(|t| t.text.display * 0.9))
                .font_weight(weight::SEMIBOLD)
                .line_height(1.25),
        )
        .child(words(guide.todo).max_width(680.0))
        .child(hint(format!("What you should see: {}", guide.see)).max_width(680.0));
    column()
        .grow(1.0)
        .min_height(0.0)
        .child(
            column()
                .grow(1.0)
                .min_height(0.0)
                .overflow_y(Overflow::Scroll)
                .padding((8.0, 28.0, 24.0, 28.0))
                .gap(18.0)
                .child(head.shrink(0.0))
                .child(reminder(session).shrink(0.0))
                .child(body)
                .child(measured(probe).shrink(0.0)),
        )
        .child(divider().shrink(0.0))
        .child(answers(cx, session, step))
}

/// What a step shows after it ended the program.
fn broken(error: String, failed: Signal<Option<String>>) -> Element {
    panel()
        .shrink(0.0)
        .child(words("This step made the program stop, so it was started again. That is noted in the file. You can go on with the next step.").bold())
        .child(hint(error))
        .child(line().child(button("Try this step again").on_click(move || failed.set(None))))
}

/// Settings of step 7 that are not as they were at the start, on every page.
fn reminder(session: Session) -> Element {
    let open = move || session.record.with(steps::system::not_back);
    show(
        move || !open().is_empty(),
        move |_| {
            row()
                .padding((10.0, 14.0))
                .radius(10.0)
                .bg_rx(tone(|p| p.accent_subtle))
                .child(
                    text_rx(move || {
                        format!(
                            "Please remember to set back in Windows: {}.",
                            open().join(", ")
                        )
                    })
                    .font_size_rx(sized(|t| t.text.body))
                    .line_height(1.45),
                )
        },
    )
}

/// The list that fills by itself while one works through the step.
fn measured(probe: Probe) -> Element {
    let shown = move || {
        probe.session.record.with(|r| {
            let checks = r.steps[probe.step].checks.iter();
            let shown = checks.filter(|c| c.status != Status::Info);
            shown.cloned().collect::<Vec<Check>>()
        })
    };
    let entry = |_: Scope, check: Signal<Check>| {
        let state = move || match check.with(|c| c.status) {
            Status::Ok => Some(true),
            Status::Differs => Some(false),
            _ => None,
        };
        row()
            .gap(12.0)
            .align(Align::Start)
            .child(sign(state, 0))
            .child(
                column()
                    .grow(1.0)
                    .min_width(0.0)
                    .gap(1.0)
                    .child(
                        text_rx(move || check.with(|c| c.label.clone()))
                            .font_size_rx(sized(|t| t.text.body))
                            .line_height(1.5)
                            .wrap_pretty(),
                    )
                    .child(show(
                        move || state().is_some(),
                        move |_| {
                            hint_rx(move || {
                                check.with(|c| {
                                    let word = match c.status {
                                        Status::Differs => "Measured, and it differs",
                                        _ => "Measured: ok",
                                    };
                                    match c.detail.as_str() {
                                        "" => format!("{word}."),
                                        detail => format!("{word}. {detail}"),
                                    }
                                })
                            })
                            .color_rx({
                                let (bad, good) =
                                    (tone(|p| p.danger_text), tone(|p| p.success_text));
                                move || {
                                    if state() == Some(false) {
                                        bad()
                                    } else {
                                        good()
                                    }
                                }
                            })
                        },
                    )),
            )
    };
    show(
        move || !shown().is_empty(),
        move |_| {
            panel()
                .gap(12.0)
                .child(words("The program checks by itself").bold())
                .child(
                    column()
                        .gap(10.0)
                        .child(each(shown, |c| c.key.clone(), entry)),
                )
        },
    )
}

fn answers(cx: Scope, session: Session, step: usize) -> Element {
    let old = session
        .record
        .with_untracked(|r| (r.steps[step].answer, r.steps[step].note.clone()));
    let note = cx.signal(if old.0 == Answer::Wrong {
        old.1
    } else {
        String::new()
    });
    let writing = cx.signal(old.0 == Answer::Wrong);
    let field = show(writing, move |_| {
        column()
            .gap(8.0)
            .child(words("What is wrong? A few words are enough."))
            .child(
                text_area(note)
                    .rows(2, 5)
                    .max_length(2000)
                    .placeholder("For example: the window jumped to the left")
                    .aria_label("What is wrong")
                    .autofocus(),
            )
    });
    let before = session.record.with_untracked(|r| r.before(step));
    let back = button("Back").ghost().disabled(before.is_none());
    let plain = move |_: Scope| {
        line()
            .child(button("Skip").on_click(move || session.answer(step, Answer::Skipped, "")))
            .child(button("Something is wrong").on_click(move || {
                writing.set(true);
            }))
            .child(
                button("Looks right")
                    .primary()
                    .on_click(move || session.answer(step, Answer::Right, "")),
            )
    };
    let wrong = move |_: Scope| {
        line()
            .child(button("Cancel").on_click(move || {
                writing.set(false);
            }))
            .child(button("Save and go on").primary().on_click(move || {
                session.answer(step, Answer::Wrong, &note.get_untracked());
            }))
    };
    column()
        .shrink(0.0)
        .padding((14.0, 28.0))
        .gap(12.0)
        .child(field)
        .child(
            row()
                .wrap(true)
                .gap(10.0)
                .align(Align::Center)
                .justify(Justify::SpaceBetween)
                .child(back.on_click(move || session.go(before.unwrap_or(step))))
                .child(show_else(writing, wrong, plain)),
        )
}

fn finish(session: Session) -> Element {
    let steps_with = move |answer: Answer| {
        session.record.with(move |r: &Record| {
            let those = r.shown().filter(|(_, s)| s.answer == answer);
            those.map(|(i, s)| (i, s.note.clone())).collect::<Vec<_>>()
        })
    };
    let wrong = move || steps_with(Answer::Wrong);
    let open = move || steps_with(Answer::Open);
    let place = move || match session.saved.get() {
        Some(Ok(path)) => path.display().to_string(),
        Some(Err(error)) => format!("The file could not be written: {error}"),
        None => "Nothing was answered yet, so there is no file.".into(),
    };
    let problem = signal(String::new());
    let show_folder = move || {
        let Some(Ok(path)) = session.saved.get_untracked() else {
            return;
        };
        let folder = path.parent().unwrap_or(&path);
        problem.set(win::open_folder(folder).err().unwrap_or_default());
    };
    let item = move |_: Scope, entry: Signal<(usize, String)>| {
        let (step, _) = entry.get_untracked();
        column()
            .gap(2.0)
            .child(words(format!("{}. {}", step + 1, NAMES[step])).font_weight(weight::MEDIUM))
            .child(hint_rx(move || match entry.get().1.as_str() {
                "" => "Without a note.".into(),
                note => note.to_owned(),
            }))
    };
    column()
        .grow(1.0)
        .min_height(0.0)
        .overflow_y(Overflow::Scroll)
        .padding((8.0, 28.0, 28.0, 28.0))
        .gap(18.0)
        .child(
            column()
                .shrink(0.0)
                .gap(6.0)
                .child(
                    text("Thank you!")
                        .font_size_rx(sized(|t| t.text.display))
                        .font_weight(weight::SEMIBOLD)
                        .line_height(1.25),
                )
                .child(words(
                    "That was everything. Please send the file below to the developers. Nothing was sent by itself.",
                )),
        )
        .child(reminder(session).shrink(0.0))
        .child(show(
            move || !open().is_empty(),
            move |_| {
                hint_rx(move || {
                    let open = open().len();
                    let steps = if open == 1 { "step is" } else { "steps are" };
                    format!("{open} {steps} still without an answer. Click one on the left to go back to it.")
                })
                .shrink(0.0)
            },
        ))
        .child(
            panel()
                .shrink(0.0)
                .child(words("What was wrong").bold())
                .child(show_else(
                    move || wrong().is_empty(),
                    |_| hint("Nothing was marked as wrong."),
                    move |_| column().gap(12.0).child(each(wrong, |w| w.0, item)),
                )),
        )
        .child(
            panel()
                .shrink(0.0)
                .child(words("The file with your answers").bold())
                .child(hint_rx(place).line_breaks(LineBreaks::Anywhere).selectable())
                .child(
                    line().child(
                        button("Open the folder")
                            .primary()
                            .disabled_rx(move || !matches!(session.saved.get(), Some(Ok(_))))
                            .on_click(show_folder),
                    ),
                )
                .child(show(
                    move || problem.with(|p| !p.is_empty()),
                    move |_| hint_rx(move || problem.get()).color_rx(tone(|p| p.danger_text)),
                )),
        )
}
