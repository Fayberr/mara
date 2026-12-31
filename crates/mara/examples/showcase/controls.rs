use mara::prelude::*;
use mara::widgets::{Steppers, kbd, number_field, section};

use crate::style::*;

#[derive(Clone, Copy)]
pub struct Controls {
    name: Signal<String>,
    station: Signal<String>,
    email: Signal<String>,
    invalid: Signal<bool>,
    defaults: Signal<bool>,
    notes: Signal<String>,
    review: Signal<usize>,
    alerts: Signal<bool>,
    compact: Signal<bool>,
    chosen: Signal<usize>,
    layout: Signal<usize>,
    amount: Signal<f64>,
    threshold: Signal<f32>,
    policy: Signal<usize>,
    display: Signal<usize>,
    sections: Signal<Option<usize>>,
    queue: Signal<Vec<usize>>,
    saving: Signal<bool>,
    saved: Signal<usize>,
}

impl Controls {
    pub fn new(cx: Scope) -> Self {
        Self {
            name: cx.signal("Kit Vela".into()),
            station: cx.signal(String::new()),
            email: cx.signal(String::new()),
            invalid: cx.signal(false),
            defaults: cx.signal(false),
            notes: cx.signal("Confirm the tide sample after the 08:00 run.".into()),
            review: cx.signal(0),
            alerts: cx.signal(true),
            compact: cx.signal(false),
            chosen: cx.signal(1),
            layout: cx.signal(0),
            amount: cx.signal(16.0),
            threshold: cx.signal(0.64),
            policy: cx.signal(0),
            display: cx.signal(0),
            sections: cx.signal(Some(0)),
            queue: cx.signal(vec![0, 1, 2]),
            saving: cx.signal(false),
            saved: cx.signal(0),
        }
    }

    fn valid(self) -> bool {
        !self.name.get_untracked().trim().is_empty()
            && self.email.with_untracked(|email| {
                email.trim().split_once('@').is_some_and(|(local, domain)| {
                    !local.is_empty()
                        && domain.contains('.')
                        && !domain.contains(char::is_whitespace)
                })
            })
    }
}

pub fn view(cx: Scope, c: Controls, toasts: Toasts) -> Element {
    cx.on_cleanup(move || {
        c.saving.set(false);
    });
    let details = cx.signal(false);
    let reset = cx.signal(false);
    let reveal = cx.signal(false);
    let anchor = cx.node_ref();
    page("controls-scroll")
        .child(page_title(
            "Controls",
            "Inputs, feedback and keyboard navigation.",
        ))
        .child(
            row()
                .gap(12.0)
                .align(Align::Start)
                .child(
                    stacked()
                        .child(profile(c, toasts))
                        .child(
                            group("Actions")
                                .child(
                                    row()
                                        .gap(6.0)
                                        .wrap(true)
                                        .child(
                                            button("Open dialog")
                                                .primary()
                                                .test_id("controls-dialog")
                                                .on_click(move || details.set(true)),
                                        )
                                        .child(button("Show toast").secondary().on_click(
                                            move || {
                                                toasts.show(
                                                    toast("Changes saved")
                                                        .description(
                                                            "Your workspace is up to date.",
                                                        )
                                                        .action("Undo", move || {
                                                            toasts.show(toast("Save undone"))
                                                        })
                                                        .success(),
                                                );
                                            },
                                        ))
                                        .child(
                                            button("Reset")
                                                .danger()
                                                .on_click(move || reset.set(true)),
                                        ),
                                )
                                .child(
                                    row()
                                        .gap(6.0)
                                        .wrap(true)
                                        .child(button("Unavailable").disabled(true))
                                        .child(button("Working").loading(c.saving).on_click(
                                            move || {
                                                start_export(cx, c, toasts);
                                            },
                                        )),
                                )
                                .child(
                                    row()
                                        .align(Align::Center)
                                        .gap(6.0)
                                        .wrap(true)
                                        .margin_left(-14.0)
                                        .child(
                                            menu(button("More").ghost())
                                                .item(menu_item("Duplicate").on_select(move || {
                                                    toasts.show(toast("Profile duplicated"))
                                                }))
                                                .separator()
                                                .item(
                                                    menu_item("Reset profile")
                                                        .on_select(move || reset.set(true)),
                                                ),
                                        )
                                        .child(
                                            button("Popover")
                                                .ghost()
                                                .node_ref(anchor)
                                                .on_click(move || reveal.update(|v| *v = !*v)),
                                        )
                                        .child(action("Keyboard shortcuts", SETTINGS, move || {
                                            toasts.show(toast("Open commands with Ctrl+K"));
                                        })),
                                ),
                        )
                        .child(notes(c, toasts)),
                )
                .child(
                    stacked()
                        .child(preferences(c, c.defaults))
                        .child(
                            group("Expandable sections")
                                .child(
                                    section("Delivery", move |_| {
                                        column()
                                            .padding(8.0)
                                            .gap(5.0)
                                            .child(muted("Scheduled for 08:00 local time."))
                                            .child(switch(c.alerts).label("Send a summary"))
                                    })
                                    .grouped(c.sections, 0),
                                )
                                .child(
                                    section("Privacy", move |_| {
                                        column()
                                            .padding(8.0)
                                            .gap(5.0)
                                            .child(muted("Limit details to your workspace."))
                                            .child(checkbox(c.compact).label("Redact station IDs"))
                                    })
                                    .grouped(c.sections, 1),
                                )
                                .child(
                                    tabs(c.display)
                                        .tab("Details", |_| {
                                            muted("Review your profile settings.").padding(8.0)
                                        })
                                        .tab("History", move |_| {
                                            text_rx(move || {
                                                format!("{} saved revisions", c.saved.get())
                                            })
                                            .padding(8.0)
                                        }),
                                ),
                        )
                        .child(review_list(c)),
                )
                .child(
                    stacked()
                        .child(measurement(c))
                        .child(group("Reorder priorities").child(priority_list(cx, c)))
                        .child(
                            group("Labels and keys")
                                .child(
                                    row()
                                        .gap(7.0)
                                        .align(Align::Center)
                                        .child(kbd("Ctrl+K"))
                                        .child(muted("Commands")),
                                )
                                .child(
                                    row()
                                        .gap(6.0)
                                        .align(Align::Center)
                                        .wrap(true)
                                        .child(badge("Approved").tone(Tone::Success))
                                        .child(badge("Review").tone(Tone::Accent))
                                        .child(badge("Draft")),
                                ),
                        )
                        .child(busy(cx, c, toasts)),
                ),
        )
        .child(button_table())
        .child(
            dialog(details, "Delivery preview")
                .description("Here is what the daily station summary will include.")
                .body(move |_| {
                    row()
                        .gap(10.0)
                        .align(Align::Center)
                        .child(avatar("KV").size(34.0))
                        .child(
                            column()
                                .gap(4.0)
                                .child(text_rx(move || c.name.get()).font_weight(650))
                                .child(muted("Four stations · Last 24 hours")),
                        )
                })
                .actions(move |_| {
                    button("Done")
                        .primary()
                        .on_click(move || details.set(false))
                }),
        )
        .child(
            confirm(reset, "Reset profile?")
                .description("Clear the contact and restore the initial delivery preferences.")
                .confirm_label("Reset profile")
                .destructive()
                .on_confirm(move || {
                    c.name.set("Kit Vela".into());
                    c.email.set(String::new());
                    c.station.set(String::new());
                    c.invalid.set(false);
                    c.alerts.set(true);
                    c.saved.set(0);
                    toasts.show(toast("Profile reset"));
                }),
        )
        .child(mara::ui::overlay(
            reveal,
            Overlay::popover()
                .anchor(anchor)
                .placement(Placement::TopStart),
            move |_| {
                group("Delivery status")
                    .width(208.0)
                    .child(muted("Your summary is ready to preview."))
                    .child(button("View preview").ghost().on_click(move || {
                        reveal.set(false);
                        details.set(true);
                    }))
            },
        ))
}

fn start_export(cx: Scope, c: Controls, toasts: Toasts) {
    c.saving.set(true);
    cx.timeout(ms(1100), move || {
        c.saving.set(false);
        toasts.show(toast("Export ready").success());
    });
}

/// One column of cards, each as tall as it needs.
fn stacked() -> Element {
    column().grow(1.0).basis(0.0).min_width(0.0).gap(12.0)
}

fn notes(c: Controls, toasts: Toasts) -> Element {
    group("Notes")
        .child(muted("Handoff to the next observer"))
        .child(text_area(c.notes).rows(3, 5).aria_label("Handoff note"))
        .child(link("Save note").on_click(move || {
            toasts.show(toast("Handoff note saved").success());
        }))
}

fn review_list(c: Controls) -> Element {
    group("Review list")
        .child(
            list_item("North pier")
                .detail("Ready for review")
                .selected(move || c.review.get() == 0)
                .on_click(move || c.review.set(0)),
        )
        .child(
            list_item("East lock")
                .detail("Awaiting the next sample")
                .selected(move || c.review.get() == 1)
                .on_click(move || c.review.set(1)),
        )
        .child(
            sidebar_item(icons::CHECK, "Completed")
                .selected(move || c.review.get() == 2)
                .on_click(move || c.review.set(2)),
        )
}

fn busy(cx: Scope, c: Controls, toasts: Toasts) -> Element {
    group("Empty and busy states").child(show_else(
        c.saving,
        |_| {
            row()
                .height(100.0)
                .center()
                .gap(10.0)
                .child(spinner())
                .child(text("Preparing export"))
        },
        move |_| {
            empty_state(icons::CHECK, "No pending exports")
                .description("A manual export will appear here while it runs.")
                .action(
                    button("Prepare export")
                        .small()
                        .on_click(move || start_export(cx, c, toasts)),
                )
        },
    ))
}

/// Every kind of button in every size, and a kind of state for each.
fn button_table() -> Element {
    const KINDS: [&str; 6] = [
        "Primary",
        "Secondary",
        "Ghost",
        "Danger",
        "Disabled",
        "With icon",
    ];
    let make = |kind: usize, size: usize| {
        let base = button(["Small", "Medium", "Large"][size]);
        let sized = match size {
            0 => base.small(),
            2 => base.large(),
            _ => base,
        };
        let styled = match kind {
            0 => sized.primary(),
            2 => sized.ghost(),
            3 => sized.danger(),
            4 => sized.disabled(true),
            // A spinner would keep the page busy for good, so the last row shows an icon.
            5 => sized.icon(icons::CHECK).secondary(),
            _ => sized.secondary(),
        };
        row().justify(Justify::Center).child(styled)
    };
    let head = |title: &'static str| muted(title).font_size(11.0).font_weight(650);
    group("Buttons by kind and size").child(
        grid()
            .grid_columns([fr(1.2), fr(1.0), fr(1.0), fr(1.0)])
            .gap(10.0)
            .align(Align::Center)
            .child(head("Kind"))
            .children(["Small", "Medium", "Large"].map(|t| head(t).text_align(TextAlign::Center)))
            .children(KINDS.iter().enumerate().flat_map(|(kind, &name)| {
                std::iter::once(text(name)).chain((0..3).map(move |size| make(kind, size)))
            })),
    )
}

fn group(title: &'static str) -> Element {
    surface(column())
        .padding(14.0)
        .min_width(0.0)
        .gap(10.0)
        .child(text(title).font_weight(660).font_size_rx({
            let settings = settings();
            move || settings.text_size.get() + 2.0
        }))
}

fn profile(c: Controls, toasts: Toasts) -> Element {
    group("Contact profile")
        .child(field(
            "Display name",
            text_input(c.name)
                .placeholder("Full name")
                .aria_label("Display name"),
        ))
        .child(field(
            "Email",
            text_input(c.email)
                .placeholder("name@example.com")
                .aria_label("Email")
                .test_id("profile-email")
                .on_change(move |_| c.invalid.set(false)),
        ))
        .child(show(c.invalid, |_| {
            text("Enter a name and a valid email address.")
                .color_rx(tone(|p| p.danger_text))
                .font_size(11.0)
        }))
        .child(field(
            "Home station",
            combobox(
                c.station,
                ["North pier", "Outer basin", "East lock", "South buoy"],
            )
            .placeholder("Find a station")
            .aria_label("Home station"),
        ))
        .child(
            button("Save profile")
                .primary()
                .align_self(Align::Start)
                .test_id("profile-save")
                .on_click(move || {
                    let valid = c.valid();
                    c.invalid.set(!valid);
                    if valid {
                        c.saved.update(|n| *n += 1);
                        toasts.show(toast("Contact profile saved").success());
                    }
                }),
        )
}

fn field(title: &'static str, input: impl IntoElement) -> Element {
    column()
        .gap(4.0)
        .child(muted(title).font_size(11.0))
        .child(input)
}

fn preferences(c: Controls, defaults: Signal<bool>) -> Element {
    group("Preferences")
        .child(switch(c.alerts).label("Notify collaborators"))
        .child(switch(c.compact).label("Compact layout"))
        .child(
            checkbox(defaults)
                .label("Use team defaults")
                .mixed(move || c.alerts.get() && !defaults.get()),
        )
        .child(
            checkbox(defaults)
                .label("Inherited permissions")
                .disabled(true),
        )
        .child(radio_group(c.chosen, ["Local time", "UTC"]).aria_label("Time display"))
        .child(segmented(c.layout, ["List", "Grid", "Map"]).aria_label("Default layout"))
        .child(show_else(
            move || c.layout.get() == 0,
            |_| muted("List view selected").font_size(11.0),
            move |_| {
                text_rx(move || ["List view", "Grid view", "Map view"][c.layout.get()])
                    .font_size(11.0)
            },
        ))
}

fn measurement(c: Controls) -> Element {
    group("Sampling")
        .child(field(
            "Sample interval",
            number_field(c.amount)
                .range(1.0, 99.0)
                .step(1.0)
                .precision(0)
                .steppers(Steppers::Sides)
                .scrub()
                .unit("min")
                .aria_label("Sample interval"),
        ))
        .child(field(
            "Quality threshold",
            slider(c.threshold)
                .range(0.0, 1.0)
                .step(0.01)
                .aria_label("Quality threshold"),
        ))
        .child(
            row()
                .align(Align::Baseline)
                .gap(6.0)
                .child(
                    text_rx(move || format!("{:.0}%", c.threshold.get() * 100.0))
                        .font_size(20.0)
                        .font_weight(650),
                )
                .child(muted("minimum confidence").font_size(11.0)),
        )
        .child(progress(c.threshold))
        .child(field(
            "Schedule",
            select(c.policy, ["Daily summary", "Hourly update", "Manual only"])
                .aria_label("Schedule"),
        ))
}

fn priority_list(cx: Scope, c: Controls) -> Element {
    const TASKS: [&str; 3] = ["Flag drift", "Review samples", "Publish summary"];
    let reorder = Reorder::new(cx, c.queue).on_move(move |Move { key, before }| {
        c.queue.update(|list| {
            list.retain(|&id| id != key);
            let target = before
                .and_then(|before| list.iter().position(|&id| id == before))
                .unwrap_or(list.len());
            list.insert(target, key);
        });
    });
    let row_item = move |id: usize| {
        surface(row())
            .height(38.0)
            .padding_x(8.0)
            .align(Align::Center)
            .gap(8.0)
            .child(glyph(
                "M8 6H16 M8 12H16 M8 18H16",
                14.0,
                tone(|p| p.text_muted),
            ))
            .child(text(TASKS[id]).font_size(12.0))
    };
    let item = reorder.clone();
    reorder.area(column().gap(4.0).child(each(
        c.queue,
        |id| *id,
        move |cx, id| {
            let id = id.get_untracked();
            item.item(cx, id, row_item(id), move |_| row_item(id))
        },
    )))
}
