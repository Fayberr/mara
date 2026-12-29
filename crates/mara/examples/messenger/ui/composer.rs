//! Writing: rich text with mentions and emoji, completion, replies, edits,
//! attachments and drafts.

use super::Shell;
use super::common::{avatar, icon_action};
use super::overlays::Picker;
use crate::icons::{self, glyph};
use crate::markup::{EMOJI, PERSON};
use crate::server::{ChannelKind, FileKind, ME, Upload};
use crate::store::{Feed, Mode};
use crate::theme::{Pal, Tint};
use mara::prelude::*;
use mara::reactive::untrack;
use mara::types::Key;
use mara::ui::{Span, SpanStyle};
use std::ops::Range;

pub fn composer(shell: Shell, feed: Feed) -> Element {
    let client = shell.client;
    let look = shell.look;
    let replying = memo(move || match feed.mode.get() {
        Mode::Reply(seq) | Mode::Edit(seq) => Some((seq, matches!(feed.mode.get(), Mode::Edit(_)))),
        Mode::Write => None,
    });
    let has_files = memo(move || !feed.files.with(Vec::is_empty));
    let offline = memo(move || !client.connected.get());
    let dragging = signal(false);
    let typing_here = signal(false);
    let card = feed.scope.node_ref();
    let emoji_button = feed.scope.node_ref();
    let sticker_button = feed.scope.node_ref();
    let pickers = shell.layers;
    column()
        .shrink(0.0)
        .padding((0.0, 16.0, 6.0, 16.0))
        .gap(4.0)
        .on_file_drop_enter(move |_| dragging.set(true))
        .on_file_drop_leave(move |_| dragging.set(false))
        .on_file_drop(move |e| {
            dragging.set(false);
            for path in e.file_paths() {
                attach_path(shell, feed, path);
            }
        })
        // Text pastes as usual; a picture on the clipboard becomes a file.
        .on_key_down_capture(move |e| {
            if let Some(k) = e.key()
                && k.modifiers.control
                && matches!(&k.key, Key::Character(c) if c.eq_ignore_ascii_case("v"))
            {
                e.request_paste_image();
            }
        })
        .on_paste_image(move |e| {
            if let Some(picture) = e.pasted_image() {
                attach_clipboard(shell, feed, picture);
            }
        })
        .child(show(offline, move |_| {
            row()
                .padding((4.0, 10.0))
                .radius(8.0)
                .gap(6.0)
                .align(Align::Center)
                .fill_with(look, |p| p.wash)
                .fg(look, |p| p.accent)
                .role(Role::Status)
                .child(spinner().size(14.0))
                .child(
                    text("Connection lost. Trying again.")
                        .font_size(12.0)
                        .font_weight(650),
                )
        }))
        .child(
            column()
                .node_ref(card)
                .radius(14.0)
                .smoothing(0.8)
                .fill_with(look, |p| p.raised)
                .border_width(1.0)
                .border_color_rx(move || {
                    let p = look.get();
                    if dragging.get() {
                        p.accent
                    } else if typing_here.get() {
                        p.edge
                    } else {
                        p.line
                    }
                })
                .shadow(Shadow::new(0.0, 1.0, 3.0, Color::rgba8(0, 0, 0, 18)))
                .child(show(
                    move || replying.get().is_some(),
                    move |_| reply_bar(shell, feed, replying),
                ))
                .child(show(has_files, move |_| file_chips(shell, feed)))
                .child(
                    row()
                        .gap(2.0)
                        .padding((3.0, 5.0))
                        .align(Align::End)
                        .child(row().padding_y(2.0).child(icon_action(
                            look,
                            icons::CLIP,
                            "Attach files",
                            move || pick_files(shell, feed),
                        )))
                        .child(column().grow(1.0).basis(0.0).min_width(0.0).child(field(
                            shell,
                            feed,
                            typing_here,
                        )))
                        .child(
                            row()
                                .padding_y(2.0)
                                .gap(1.0)
                                .child(
                                    icon_action(look, icons::STICKER, "Stickers", move || {
                                        let picker = Picker {
                                            feed,
                                            button: sticker_button,
                                            card,
                                        };
                                        super::toggle_picker(pickers.stickers, picker);
                                    })
                                    .node_ref(sticker_button),
                                )
                                .child(
                                    icon_action(look, icons::SMILE, "Emoji", move || {
                                        let picker = Picker {
                                            feed,
                                            button: emoji_button,
                                            card,
                                        };
                                        super::toggle_picker(pickers.emoji, picker);
                                    })
                                    .node_ref(emoji_button),
                                )
                                .child(send_button(shell, feed)),
                        ),
                ),
        )
        .child(typing_line(shell, feed))
}

fn send_button(shell: Shell, feed: Feed) -> Element {
    let client = shell.client;
    let look = shell.look;
    let ready = memo(move || {
        feed.draft.with(|d| !d.plain_text().trim().is_empty()) || !feed.files.with(Vec::is_empty)
    });
    row()
        .size(32.0)
        .shrink(0.0)
        .radius(9.0)
        .smoothing(1.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .role(Role::Button)
        .aria_label("Send")
        .test_id("send")
        .focusable(true)
        .disabled_rx(move || !ready.get())
        .cursor(CursorIcon::Pointer)
        .bg_rx(move || {
            let p = look.get();
            if ready.get() {
                p.accent
            } else {
                Color::TRANSPARENT
            }
        })
        .color_rx(move || {
            let p = look.get();
            if ready.get() { p.on_accent } else { p.muted }
        })
        .ring()
        .on_click(move || client.submit(feed))
        .child(glyph(icons::SEND, 17.0))
}

fn field(shell: Shell, feed: Feed, focused: Signal<bool>) -> Element {
    let client = shell.client;
    let look = shell.look;
    let prompt = memo(move || {
        let id = feed.channel.get();
        match client.channels.with(|c| c.get(&id).cloned()) {
            Some(c) if c.community.is_none() => format!("Message {}", c.name),
            Some(c) => format!("Message #{}", c.name),
            None => "Message".to_owned(),
        }
    });
    let focus = feed.scope.focus_handle();
    let area = dynamic(move |_| {
        let hint = prompt.get();
        rich_text_area(feed.draft)
            .handle(feed.field)
            .rows(1, 8)
            .placeholder(hint.clone())
            .test_id("composer")
            .aria_label(hint)
            .focus_handle(focus)
            .autofocus()
            // The card around it shows the focus, not a second box inside.
            .border(0.0, Color::TRANSPARENT)
            .bg(Color::TRANSPARENT)
            .focus(|s| {
                s.border(0.0, Color::TRANSPARENT)
                    .shadow(mara::ui::Shadows::default())
            })
            .padding((8.0, 4.0))
            .submit_on_enter(true)
            .on_submit(move |_| client.submit(feed))
            .object_view(move |object| object_view(shell, object))
            .highlight(move |paragraph| highlight(paragraph, look.0.with_untracked(|p| *p)))
            .completion('@', move |query| people(shell, feed, query))
            .completion('#', move |query| channels(shell, feed, query))
            .completion(':', emoji)
            .completion_at_start('/', commands)
            .suggestion_view(move |s| suggestion_row(shell, s))
            .spell_check(Typos)
            .on_focus(move || focused.set(true))
            .on_blur(move || focused.set(false))
            .on_key_down(move |e| {
                let Some(k) = e.key() else {
                    return;
                };
                if k.key == Key::Escape && feed.mode.get_untracked() != Mode::Write {
                    e.prevent_default();
                    e.stop_propagation();
                    client.cancel_mode(feed);
                } else if k.key == Key::ArrowUp
                    && feed.draft.with_untracked(Document::is_empty)
                    && let Some(seq) = client.last_own(feed)
                {
                    e.prevent_default();
                    client.begin_edit(feed, seq);
                }
            })
    });
    // Choosing reply or edit puts the caret back in the field.
    effect(move || {
        if feed.mode.get() != Mode::Write {
            untrack(|| super::focus_later(feed.scope, focus));
        }
    });
    area
}

fn object_view(shell: Shell, object: &TextObject) -> Element {
    let look = shell.look;
    if object.kind == EMOJI
        && let Some(picture) = object
            .text
            .strip_prefix(':')
            .and_then(|t| t.strip_suffix(':'))
            .and_then(crate::art::custom_emoji)
    {
        return image(picture).size(18.0);
    }
    row()
        .padding_x(4.0)
        .radius(5.0)
        .fill_with(look, |p| p.wash)
        .child(
            text(object.text.clone())
                .font_weight(650)
                .fg(look, |p| p.accent),
        )
}

fn reply_bar(shell: Shell, feed: Feed, replying: Memo<Option<(u32, bool)>>) -> Element {
    let client = shell.client;
    let look = shell.look;
    let label = move || {
        let Some((seq, edit)) = replying.get() else {
            return String::new();
        };
        if edit {
            return "Editing a message".to_owned();
        }
        let author = feed
            .data
            .with(|d| d.index_of(seq).ok().map(|at| d.messages[at].author));
        match author {
            Some(id) => format!("Replying to {}", client.user_name(id)),
            None => "Replying".to_owned(),
        }
    };
    row()
        .padding((6.0, 8.0, 2.0, 14.0))
        .gap(8.0)
        .align(Align::Center)
        .border_bottom_rx(move || (1.0, look.get().line))
        .child(
            text_rx(label)
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .font_size(12.0)
                .font_weight(650)
                .text_wrap(false)
                .ellipsis(true)
                .fg(look, |p| p.accent),
        )
        .child(icon_action(look, icons::CLOSE, "Cancel", move || {
            client.cancel_mode(feed);
        }))
}

fn file_chips(shell: Shell, feed: Feed) -> Element {
    let look = shell.look;
    row()
        .wrap(true)
        .gap(6.0)
        .padding((8.0, 10.0, 2.0, 10.0))
        .child(each(
            feed.files,
            |f| f.id,
            move |_, file| {
                let file = file.get_untracked();
                let id = file.id;
                let name = file.upload.name.to_string();
                let preview = match file.preview.clone() {
                    Some(picture) => image(picture).fit(ImageFit::Cover).size(32.0).radius(6.0),
                    None => row()
                        .size(32.0)
                        .radius(6.0)
                        .align(Align::Center)
                        .justify(Justify::Center)
                        .fill_with(look, |p| p.wash)
                        .fg(look, |p| p.accent)
                        .child(glyph(icons::FILE, 16.0)),
                };
                row()
                    .gap(8.0)
                    .padding((5.0, 6.0))
                    .align(Align::Center)
                    .radius(10.0)
                    .smoothing(1.0)
                    .outline(look, |p| p.line)
                    .child(preview)
                    .child(
                        column()
                            .max_width(150.0)
                            .child(
                                text(name.clone())
                                    .font_size(12.0)
                                    .font_weight(600)
                                    .text_wrap(false)
                                    .ellipsis(true),
                            )
                            .child(
                                text(super::common::file_size(file.upload.bytes))
                                    .font_size(10.5)
                                    .fg(look, |p| p.muted),
                            ),
                    )
                    .child(icon_action(look, icons::CLOSE, "Remove file", move || {
                        feed.files.update(|f| f.retain(|f| f.id != id));
                    }))
            },
        ))
}

fn typing_line(shell: Shell, feed: Feed) -> Element {
    let client = shell.client;
    let look = shell.look;
    let who = memo(move || {
        let channel = feed.channel.get();
        let names: Vec<String> = client.typing.with(|list| {
            list.iter()
                .filter(|&&(c, u, _)| c == channel && u != ME)
                .map(|&(_, u, _)| client.user_name(u).to_string())
                .collect()
        });
        match names.as_slice() {
            [] => String::new(),
            [one] => format!("{one} is writing…"),
            [a, b] => format!("{a} and {b} are writing…"),
            _ => "Several people are writing…".to_owned(),
        }
    });
    row()
        .height(16.0)
        .padding_x(6.0)
        .align(Align::Center)
        .child(
            text_rx(who)
                .font_size(11.0)
                .font_weight(600)
                .text_wrap(false)
                .ellipsis(true)
                .fg(look, |p| p.muted),
        )
}

fn pick_files(shell: Shell, feed: Feed) {
    let chosen = FileDialog::new().title("Attach files").pick_files();
    feed.scope.spawn(async move {
        for path in chosen.await {
            attach_path(shell, feed, &path);
        }
    });
}

/// Attaches a file from disk; pictures get a small preview.
pub fn attach_path(shell: Shell, feed: Feed, path: &std::path::Path) {
    let name = path
        .file_name()
        .map_or_else(|| "file".to_owned(), |n| n.to_string_lossy().into_owned());
    let bytes = std::fs::metadata(path).map_or(0, |m| m.len());
    let picture = ["png", "jpg", "jpeg", "webp", "gif"]
        .iter()
        .any(|e| name.to_lowercase().ends_with(e));
    let upload = Upload {
        name: name.into(),
        bytes,
        kind: if picture {
            FileKind::Image
        } else {
            FileKind::File
        },
        width: if picture { 640 } else { 0 },
        height: if picture { 420 } else { 0 },
    };
    shell.client.attach(feed, upload, None);
}

fn attach_clipboard(shell: Shell, feed: Feed, picture: &ClipboardImage) {
    let (width, height) = (picture.width, picture.height);
    let pixels = picture
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| Color::rgba8(r, g, b, a).to_premul_bgra8())
        .collect::<Vec<u32>>();
    let id = shell.client.next_id();
    let preview = Image::new(ImageId(0x5041_5354_0000 + id), (width, height), 0, pixels);
    let upload = Upload {
        name: "pasted-picture.png".into(),
        bytes: picture.rgba.len() as u64 / 4,
        kind: FileKind::Image,
        width: width.min(u32::from(u16::MAX)) as u16,
        height: height.min(u32::from(u16::MAX)) as u16,
    };
    shell.client.attach(feed, upload, Some(preview));
}

/// Markdown signs stay visible while the text between them is styled.
fn highlight(paragraph: &str, pal: Pal) -> Vec<Span> {
    let mut out = Vec::new();
    for (marker, style) in [
        (
            "**",
            SpanStyle {
                weight: Some(700),
                ..SpanStyle::default()
            },
        ),
        (
            "`",
            SpanStyle {
                family: Some(super::content::MONO.into()),
                background: Some(pal.code),
                ..SpanStyle::default()
            },
        ),
        (
            "||",
            SpanStyle {
                background: Some(pal.wash),
                ..SpanStyle::default()
            },
        ),
    ] {
        let at: Vec<usize> = paragraph.match_indices(marker).map(|(i, _)| i).collect();
        for &[open, close] in at.as_chunks::<2>().0 {
            out.push(Span {
                range: open..close + marker.len(),
                style: style.clone(),
            });
        }
    }
    for word in paragraph.split_whitespace() {
        if word.starts_with("https://") || word.starts_with("http://") {
            let start = word.as_ptr() as usize - paragraph.as_ptr() as usize;
            out.push(Span {
                range: start..start + word.len(),
                style: SpanStyle {
                    color: Some(pal.accent),
                    ..SpanStyle::default()
                },
            });
        }
    }
    out
}

fn matches(name: &str, query: &str) -> bool {
    let query = query.to_lowercase();
    name.to_lowercase()
        .split([' ', '-', '_'])
        .any(|word| word.starts_with(&query))
}

fn people(shell: Shell, feed: Feed, query: &str) -> Vec<Suggestion> {
    let client = shell.client;
    // The people who spoke here lately come first.
    let mut ids: Vec<u32> = feed.data.with_untracked(|d| {
        d.messages
            .iter()
            .rev()
            .map(|m| m.author)
            .filter(|&a| a != ME)
            .collect()
    });
    let mut seen = std::collections::HashSet::new();
    ids.retain(|id| seen.insert(*id));
    let channel = feed.channel.get_untracked();
    if let Some(info) = client.channel(channel)
        && matches!(info.kind, ChannelKind::Direct | ChannelKind::Group)
    {
        ids = info.people.clone();
    }
    if let Some(roster) = client.roster.get_untracked() {
        ids.extend(
            roster
                .members
                .iter()
                .filter(|m| matches(&m.user.name, query) && !seen.contains(&m.user.id))
                .take(8)
                .map(|m| m.user.id),
        );
    }
    ids.into_iter()
        .filter_map(|id| client.user(id))
        .filter(|u| matches(&u.name, query))
        .take(8)
        .map(|u| {
            Suggestion::new(u.name.to_string())
                .detail(u.handle.to_string())
                .object(TextObject::new(
                    PERSON,
                    u64::from(u.id),
                    format!("@{}", u.name),
                ))
        })
        .collect()
}

fn channels(shell: Shell, feed: Feed, query: &str) -> Vec<Suggestion> {
    let client = shell.client;
    let community = client.community_of(feed.channel.get_untracked());
    let mut found: Vec<(u32, std::sync::Arc<str>)> = client.channels.with_untracked(|all| {
        all.values()
            .filter(|c| c.community == community && community.is_some())
            .filter(|c| matches(&c.name, query))
            .map(|c| (c.id, c.name.clone()))
            .collect()
    });
    found.sort_unstable();
    found
        .into_iter()
        .take(8)
        .map(|(_, name)| Suggestion::new(format!("#{name}")).text(format!("#{name}")))
        .collect()
}

pub const CUSTOM_NAMES: [&str; 6] = ["alder", "kiln", "wave_boat", "saw", "bee", "spark"];

fn emoji(query: &str) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = CUSTOM_NAMES
        .iter()
        .enumerate()
        .filter(|(_, name)| matches(name, query))
        .map(|(i, name)| {
            Suggestion::new(format!(":{name}:"))
                .detail("custom")
                .object(TextObject::new(EMOJI, i as u64, format!(":{name}:")))
        })
        .collect();
    if query.len() >= 2 {
        out.extend(
            super::emoji::search(query)
                .into_iter()
                .take(8)
                .map(|(glyph, name)| Suggestion::new(format!("{glyph}  {name}")).text(glyph)),
        );
    }
    out.truncate(10);
    out
}

fn commands(query: &str) -> Vec<Suggestion> {
    [
        ("shrug", "¯\\_(ツ)_/¯"),
        ("me", "*waves*"),
        ("spoiler", "||hidden||"),
        ("code", "```"),
    ]
    .iter()
    .filter(|(name, _)| name.starts_with(&query.to_lowercase()))
    .map(|(name, insert)| {
        Suggestion::new(format!("/{name}"))
            .detail(*insert)
            .text(*insert)
    })
    .collect()
}

fn suggestion_row(shell: Shell, suggestion: &Suggestion) -> Element {
    let look = shell.look;
    let label = suggestion.label.to_string();
    let detail = (!suggestion.detail.is_empty()).then(|| suggestion.detail.to_string());
    let person = match &suggestion.insert {
        mara::widgets::Insertion::Object(o) if o.kind == PERSON => Some(o.id as u32),
        _ => None,
    };
    row()
        .gap(8.0)
        .padding((5.0, 8.0))
        .align(Align::Center)
        .child(person.map(|id| avatar(shell.client, look, id, 20.0)))
        .child(text(label).font_size(13.0))
        .child(spacer())
        .child(detail.map(|d| text(d).font_size(11.0).fg(look, |p| p.muted)))
}

/// A few slips worth underlining; an app would plug a dictionary in here.
struct Typos;

const SLIPS: [(&str, &str); 6] = [
    ("teh", "the"),
    ("recieve", "receive"),
    ("seperate", "separate"),
    ("definately", "definitely"),
    ("wich", "which"),
    ("adn", "and"),
];

impl SpellCheck for Typos {
    fn check(&self, paragraph: &str) -> Vec<Range<usize>> {
        paragraph
            .split(|c: char| !c.is_alphabetic())
            .filter(|word| {
                SLIPS
                    .iter()
                    .any(|(slip, _)| word.eq_ignore_ascii_case(slip))
            })
            .map(|word| {
                let start = word.as_ptr() as usize - paragraph.as_ptr() as usize;
                start..start + word.len()
            })
            .collect()
    }

    fn suggestions(&self, word: &str) -> Vec<String> {
        SLIPS
            .iter()
            .filter(|(slip, _)| word.eq_ignore_ascii_case(slip))
            .map(|(_, right)| (*right).to_owned())
            .collect()
    }
}
