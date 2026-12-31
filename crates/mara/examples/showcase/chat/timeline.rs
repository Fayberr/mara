use mara::prelude::*;

use crate::style::*;

use super::art::{FRAMES, avatar, landscape};
use super::model::{Chat, Kind, Message, PEOPLE_DATA};

pub fn view(cx: Scope, chat: Chat, toasts: Toasts) -> Element {
    let lightbox = cx.signal(false);
    let frame = cx.signal(0);
    let reset = chat.clone();
    let follow = chat.clone();
    let messages = chat.messages;
    let scroll = chat.scroll;
    stack()
        .grow(1.0)
        .min_height(0.0)
        .min_width(0.0)
        .child(
            virtual_list(
                messages,
                56.0,
                |m| m.id,
                move |cx, m| message(cx, m, chat.clone(), lightbox, frame, toasts),
            )
            .grow(1.0)
            .min_height(0.0)
            .min_width(0.0)
            .test_id("chat-timeline")
            .scroll_handle(reset.scroll)
            .reset_on(move || reset.thread())
            .on_rows_in_view(move |rows| follow.remember_scroll(rows))
            .stick_to_end(true)
            .absolute()
            .top(0.0)
            .left(0.0)
            .right(0.0)
            .bottom(0.0)
            .selectable(),
        )
        .child(show(
            move || {
                let view = scroll.info();
                view.max.y > 0.0 && view.max.y - view.offset.y > 120.0
            },
            move |_| {
                row().absolute().bottom(10.0).right(22.0).child(
                    button("Jump to latest")
                        .small()
                        .primary()
                        .on_click(move || scroll.to_end()),
                )
            },
        ))
        .child(mara::ui::overlay(lightbox, Overlay::dialog(), move |_| {
            image_view(frame, lightbox)
        }))
}

fn message(
    cx: Scope,
    item: Signal<Message>,
    chat: Chat,
    light: Signal<bool>,
    frame: Signal<usize>,
    toasts: Toasts,
) -> Element {
    let original = item.get_untracked();
    if matches!(original.kind, Kind::Divider | Kind::Unread) {
        let unread = original.kind == Kind::Unread;
        let rule = || {
            let paint = tone(if unread {
                |p| p.accent_text
            } else {
                |p| p.border
            });
            row().grow(1.0).height(1.0).bg_rx(paint)
        };
        let label = if unread {
            text("New")
                .font_size(11.0)
                .font_weight(700)
                .padding((2.0, 7.0))
                .radius(4.0)
                .bg_rx(tone(|p| p.accent))
                .color_rx(tone(|p| p.on_accent))
        } else {
            muted(original.body).font_size(11.0).font_weight(630)
        };
        return row()
            .height(29.0)
            .padding_x(16.0)
            .gap(8.0)
            .align(Align::Center)
            .child(rule())
            .child(label)
            .child(rule());
    }
    let id = original.id;
    let author = PEOPLE_DATA[original.person];
    let hover = cx.signal(false);
    let selected_here = chat.edit;
    let menu_edit = chat.edit;
    let quote = chat.reply;
    let response = move || {
        quote.set(Some(format!(
            "{} · {}",
            author.name,
            item.with_untracked(|m| m.body.chars().take(38).collect::<String>())
        )));
    };
    let reaction = chat.clone();
    let group = original.grouped;
    let caret = tone(|p| p.text_secondary);
    let inline = chat.clone();
    let body = column()
        .grow(1.0)
        .min_width(0.0)
        .gap(4.0)
        .children(original.quote.as_ref().map(|quote| {
            row()
                .align(Align::Center)
                .gap(5.0)
                .padding_left(8.0)
                .border_left_rx({
                    let c = tone(|p| p.accent_text);
                    move || (2.0, c())
                })
                .child(muted(quote.clone()).font_size(11.0).ellipsis(true))
        }))
        .children((!group).then(|| {
            row()
                .gap(8.0)
                .align(Align::Baseline)
                .child(text(author.name).font_weight(660))
                .child(muted(original.time.clone()).font_size(10.0))
        }))
        .child(show_else(
            move || selected_here.get() == Some(id),
            move |cx| {
                let buffer = cx.signal(item.with_untracked(|m| m.body.clone()));
                let apply = inline.clone();
                let cancel = inline.edit;
                let enter = inline.clone();
                column()
                    .gap(4.0)
                    .child(
                        text_input(buffer)
                            .autofocus()
                            .test_id("chat-edit-draft")
                            .on_key_down(move |e| {
                                if let Some(key) = e.key() {
                                    match key.code {
                                        KeyCode::Enter => enter.edit(id, &buffer.get_untracked()),
                                        KeyCode::Escape => {
                                            cancel.set(None);
                                        }
                                        _ => return,
                                    }
                                    e.prevent_default();
                                }
                            }),
                    )
                    .child(
                        row()
                            .gap(6.0)
                            .child(
                                button("Save")
                                    .small()
                                    .primary()
                                    .on_click(move || apply.edit(id, &buffer.get_untracked())),
                            )
                            .child(
                                button("Cancel")
                                    .small()
                                    .ghost()
                                    .on_click(move || cancel.set(None)),
                            ),
                    )
            },
            move |cx| message_body(cx, item, light, frame, toasts),
        ))
        .child(reaction_pill(cx, chat, id, original.kind == Kind::Photos));
    let quoted = original.quote.is_some();
    let message = row()
        .min_width(0.0)
        .padding((
            if group {
                0.0
            } else if quoted {
                12.0
            } else {
                8.0
            },
            16.0,
            0.0,
            16.0,
        ))
        .margin_bottom(if group { 0.0 } else { 2.0 })
        .gap(10.0)
        .align(Align::Start)
        .hover(|s| s.bg(Color::rgba8(160, 160, 172, 20)))
        .on_pointer_enter(move |_| hover.set(true))
        .on_pointer_leave(move |_| hover.set(false))
        .child(if group {
            column().width(33.0).shrink(0.0)
        } else {
            avatar(original.person, 33.0, false).margin_top(if quoted { 19.0 } else { 0.0 })
        })
        .child(body)
        .child(show(
            move || hover.get() && selected_here.get() != Some(id),
            move |_| {
                let hit = reaction.clone();
                surface(row())
                    .absolute()
                    .top(-12.0)
                    .right(14.0)
                    .gap(2.0)
                    .padding(2.0)
                    .z_index(1)
                    .unselectable()
                    .child(action("React", SMILE, move || toggle_reaction(&hit, id)))
                    .child(action("Reply", REPLY, response).color_rx(caret))
                    .children(
                        (original.person == 5)
                            .then(|| action("Edit message", EDIT, move || menu_edit.set(Some(id)))),
                    )
            },
        ));
    let menu = context_menu(message)
        .item(menu_item("Reply").on_select(response))
        .item(menu_item("Copy message").on_select(move || {
            let copied = item.with_untracked(|m| m.body.clone());
            mara::ui::copy_to_clipboard(copied);
            toasts.show(toast("Message copied").success());
        }));
    if original.person == 5 {
        menu.item(menu_item("Edit message").on_select(move || menu_edit.set(Some(id))))
            .into_element()
    } else {
        menu.into_element()
    }
}

fn toggle_reaction(chat: &Chat, id: u64) {
    let thread = untrack(|| chat.thread());
    chat.reactions.update(|map| {
        let state = map.entry((thread, id)).or_default();
        *state = !*state;
    });
}

fn reaction_pill(cx: Scope, chat: Chat, id: u64, featured: bool) -> Element {
    let observed = chat.clone();
    let current = cx.memo(move || {
        let thread = observed.thread();
        observed
            .reactions
            .with(|r| r.get(&(thread, id)).copied().unwrap_or(false))
    });
    let pressed = animated(
        move || if current.get() { 1.04_f32 } else { 1.0 },
        Spring::new(340.0, 22.0),
    );
    show(
        move || featured || current.get(),
        move |_| {
            let ink = tone(|p| p.accent_text);
            let selected = tone(|p| p.accent_subtle);
            let go = chat.clone();
            surface(row())
                .height(26.0)
                .gap(4.0)
                .min_width(45.0)
                .padding_x(6.0)
                .center()
                .align_self(Align::Start)
                .aria_label("Toggle thumbs up")
                .test_id("leaf-reaction")
                .role(Role::Button)
                .focusable(true)
                .cursor(CursorIcon::Pointer)
                .hover(|style| style.opacity(0.82))
                .active(|style| style.opacity(0.65))
                .child(text("👍").font_family("Noto Color Emoji").font_size(14.0))
                .child(text_rx(move || {
                    if featured {
                        3 + u8::from(current.get())
                    } else {
                        1
                    }
                }))
                .scale_rx(pressed)
                .bg_rx(move || {
                    if current.get() {
                        selected()
                    } else {
                        Color::TRANSPARENT
                    }
                })
                .color_rx(ink)
                .on_click(move || toggle_reaction(&go, id))
        },
    )
}

fn message_body(
    cx: Scope,
    item: Signal<Message>,
    light: Signal<bool>,
    frame: Signal<usize>,
    toasts: Toasts,
) -> Element {
    let kind = item.with_untracked(|m| m.kind);
    let accent = tone(|p| p.accent_text);
    let content = column().gap(8.0).child(dynamic(move |_| {
        item.with(|m| {
            let postscript = m.edited.then(|| span("  (edited)").size(10.0));
            if let Some((head, tail)) = m.body.split_once("@Iona") {
                rich_text(
                    [
                        span(head.to_owned()),
                        span("@Iona").color(accent()).weight(650),
                        span(tail.to_owned()),
                    ]
                    .into_iter()
                    .chain(postscript),
                )
            } else {
                rich_text(std::iter::once(span(m.body.clone())).chain(postscript))
            }
        })
    }));
    match kind {
        Kind::Log => surface(column())
            .padding(8.0)
            .gap(4.0)
            .child(kicker("FIELD NOTE"))
            .child(content),
        Kind::Photos => content.child(row().width(pct(100.0)).max_width(562.0).gap(6.0).children(
            FRAMES.iter().enumerate().map(|(i, &name)| {
                let focus = tone(|p| p.accent_text);
                surface(column())
                    .grow(1.0)
                    .basis(0.0)
                    .min_width(0.0)
                    .overflow(Overflow::Hidden)
                    .focusable(true)
                    .role(Role::Button)
                    .aria_label(name)
                    .cursor(CursorIcon::Pointer)
                    .focus_visible(move |s| s.border(2.0, untrack(focus)))
                    .hover(|s| s.opacity(0.88))
                    .active(|s| s.opacity(0.70))
                    .on_click(move || {
                        frame.set(i);
                        light.set(true);
                    })
                    .child(landscape(i).width(pct(100.0)).height(88.0))
                    .child(
                        muted(name)
                            .padding((5.0, 7.0))
                            .font_size(10.0)
                            .ellipsis(true),
                    )
            }),
        )),
        Kind::Code => content.child(
            surface(column().padding(10.0).gap(6.0))
                .max_width(380.0)
                .child(kicker("FIELD CAMERA · TOML"))
                .child(
                    text("white_balance = 6100\nexposure_bias = -0.3")
                        .font_family("JetBrains Mono")
                        .font_size(12.0)
                        .selectable(),
                ),
        ),
        Kind::Spoiler => {
            let show = cx.signal(false);
            content.child(show_else(
                show,
                |_| muted("48.36 N, 123.27 W · Eastern trailhead"),
                move |_| {
                    button("Reveal coordinates")
                        .small()
                        .align_self(Align::Start)
                        .on_click(move || show.set(true))
                },
            ))
        }
        Kind::Embed => content.child(
            surface(column().padding(10.0).gap(4.0))
                .max_width(380.0)
                .border_left_rx(move || (3.0, accent()))
                .child(kicker("NORTHSTAR FIELD GUIDE"))
                .child(text("Ridge loop · route plan").font_weight(630))
                .child(muted("7.2 km · 320 m ascent · Updated this morning").font_size(11.0))
                .child(
                    row()
                        .height(26.0)
                        .align(Align::Center)
                        .align_self(Align::Start)
                        .role(Role::Button)
                        .focusable(true)
                        .cursor(CursorIcon::Pointer)
                        .color_rx(accent)
                        .hover(|s| s.opacity(0.75))
                        .active(|s| s.opacity(0.55))
                        .child(text("Save route").font_size(11.0).font_weight(600))
                        .on_click(move || {
                            toasts.show(toast("Ridge loop saved to your notes").success());
                        }),
                ),
        ),
        _ => content,
    }
}

fn image_view(frame: Signal<usize>, open: Signal<bool>) -> Element {
    let move_by = move |delta| frame.update(|i| *i = (*i + delta) % FRAMES.len());
    surface(column())
        .width(740.0)
        .max_width(pct(92.0))
        .padding(12.0)
        .gap(8.0)
        .on_key_down(move |event| {
            match event.key().map(|k| k.code) {
                Some(KeyCode::ArrowLeft) => {
                    move_by(FRAMES.len() - 1);
                }
                Some(KeyCode::ArrowRight) => {
                    move_by(1);
                }
                _ => return,
            }
            event.prevent_default();
        })
        .child(
            row()
                .gap(8.0)
                .align(Align::Center)
                .child(
                    text_rx(move || FRAMES[frame.get()])
                        .font_weight(650)
                        .grow(1.0),
                )
                .child(action("Close image", CLOSE, move || open.set(false))),
        )
        .child(dynamic(move |_| {
            landscape(frame.get())
                .width(pct(100.0))
                .height(320.0)
                .radius(8.0)
                .overflow(Overflow::Hidden)
        }))
        .child(
            row()
                .gap(6.0)
                .center()
                .child(
                    button("Previous")
                        .ghost()
                        .on_click(move || move_by(FRAMES.len() - 1)),
                )
                .child(
                    text_rx(move || format!("{} / {}", frame.get() + 1, FRAMES.len()))
                        .font_size(11.0),
                )
                .child(button("Next").ghost().on_click(move || move_by(1))),
        )
}
