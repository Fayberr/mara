//! What a message carries: formatted text, code, pictures, files, stickers,
//! link previews.

use super::Shell;
use super::common::file_size;
use crate::icons::{self, glyph};
use crate::markup::{self, Block, Inline};
use crate::server::{Attachment, FileKind, ME, Seq};
use crate::store::Feed;
use crate::theme::Tint;
use mara::prelude::*;

pub const MONO: &str = "JetBrains Mono, monospace";

/// The paragraphs, lists and code of a body.
pub fn body(shell: Shell, feed: Feed, seq: Seq, source: &str, edited: bool) -> Element {
    let blocks = markup::parse(source);
    let count = blocks.len();
    let mut out = column().gap(4.0).min_width(0.0);
    let mut spoilers = 0;
    for (i, block) in blocks.into_iter().enumerate() {
        let last = i + 1 == count;
        out = out.child(match block {
            Block::Paragraph(pieces) => {
                paragraph(shell, feed, seq, pieces, edited && last, &mut spoilers)
            }
            Block::Bullet(pieces) => row()
                .gap(8.0)
                .padding_left(4.0)
                .child(text("•").unselectable().fg(shell.look, |p| p.muted))
                .child(
                    paragraph(shell, feed, seq, pieces, edited && last, &mut spoilers)
                        .grow(1.0)
                        .basis(0.0)
                        .min_width(0.0),
                ),
            Block::Code(code) => code_block(shell, code),
        });
    }
    if edited && count == 0 {
        out = out.child(text("(edited)").font_size(10.5).fg(shell.look, |p| p.muted));
    }
    out
}

fn paragraph(
    shell: Shell,
    feed: Feed,
    seq: Seq,
    pieces: Vec<Inline>,
    edited: bool,
    spoilers: &mut usize,
) -> Element {
    let client = shell.client;
    let look = shell.look;
    let mut runs = Vec::new();
    let mut links = Vec::new();
    for piece in pieces {
        match piece {
            Inline::Text {
                text: value,
                bold,
                italic,
                code,
            } => {
                let mut run = span(value);
                if bold {
                    run = run.bold();
                }
                if italic {
                    run = run.italic();
                }
                if code {
                    run = run
                        .family(MONO)
                        .size(look.0.with_untracked(|p| p.body_size() - 1.5))
                        .background_rx(look.c(|p| p.code));
                }
                runs.push(run);
            }
            Inline::Mention(id) => {
                let name = client.user_name(id);
                let mut run = span(format!("@{name}"))
                    .weight(650)
                    .color_rx(look.c(|p| p.accent));
                if id == ME {
                    run = run.background_rx(look.c(|p| p.wash));
                }
                links.push(Target::Person(id));
                runs.push(run.link(links.len() as u64));
            }
            Inline::Custom(name) => {
                let size = look.0.with_untracked(|p| p.body_size() * 1.35).round();
                match crate::art::custom_emoji(&name) {
                    Some(picture) => runs.push(inline(
                        image(picture).size(size).aria_label(format!(":{name}:")),
                    )),
                    None => runs.push(span(format!(":{name}:"))),
                }
            }
            Inline::Link(url) => {
                links.push(Target::Url(url.clone()));
                runs.push(
                    span(url)
                        .color_rx(look.c(|p| p.accent))
                        .underline()
                        .link(links.len() as u64),
                );
            }
            Inline::Spoiler(hidden) => {
                let index = *spoilers;
                *spoilers += 1;
                runs.push(inline(spoiler(shell, feed, (seq, index), hidden)));
            }
        }
    }
    if edited {
        runs.push(span(" (edited)").size(10.5).color_rx(look.c(|p| p.muted)));
    }
    rich_text(runs)
        .line_height(1.45)
        .min_width(0.0)
        .on_link(move |id| {
            let Some(target) = usize::try_from(id - 1).ok().and_then(|i| links.get(i)) else {
                return;
            };
            match target {
                Target::Person(user) => super::open_profile(shell, *user),
                // Opening a browser is left to a later part of the framework.
                Target::Url(url) => {
                    super::say(shell, "Link copied", url);
                    mara::ui::copy_to_clipboard(url.clone());
                }
            }
        })
}

enum Target {
    Person(u32),
    Url(String),
}

/// Text hidden behind a bar until it is clicked.
fn spoiler(shell: Shell, feed: Feed, key: (Seq, usize), hidden: String) -> Element {
    let look = shell.look;
    let open = memo(move || feed.revealed.with(|r| r.contains(&key)));
    row()
        .padding_x(5.0)
        .radius(5.0)
        .role(Role::Button)
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .aria_label_rx({
            let hidden = hidden.clone();
            move || {
                if open.get() {
                    hidden.clone()
                } else {
                    "Spoiler, press to show".to_owned()
                }
            }
        })
        .bg_rx(move || {
            let p = look.get();
            if open.get() { p.code } else { p.edge }
        })
        .ring()
        .on_click(move || {
            feed.revealed.update(|r| {
                if let Some(at) = r.iter().position(|k| *k == key) {
                    r.remove(at);
                } else {
                    r.push(key);
                }
            });
        })
        .child(
            text(hidden)
                .line_height(1.3)
                .unselectable()
                .color_rx(move || {
                    if open.get() {
                        look.get().ink
                    } else {
                        Color::TRANSPARENT
                    }
                }),
        )
}

fn code_block(shell: Shell, code: String) -> Element {
    let look = shell.look;
    let copy = code.clone();
    stack()
        .max_width(640.0)
        .child(
            column()
                .padding((8.0, 12.0))
                .radius(10.0)
                .smoothing(0.8)
                .outline(look, |p| p.line)
                .fill_with(look, |p| p.code)
                .child(
                    text(code)
                        .font_family(MONO)
                        .font_size(12.0)
                        .line_height(1.55),
                ),
        )
        .child(
            row()
                .absolute()
                .top(5.0)
                .right(5.0)
                .size(26.0)
                .radius(7.0)
                .align(Align::Center)
                .justify(Justify::Center)
                .unselectable()
                .role(Role::Button)
                .aria_label("Copy code")
                .focusable(true)
                .cursor(CursorIcon::Pointer)
                .fg(look, |p| p.muted)
                .fill_with(look, |p| p.code)
                .highlights(look)
                .on_click(move || {
                    mara::ui::copy_to_clipboard(copy.clone());
                    super::say(shell, "Code copied", "");
                })
                .child(glyph(icons::COPY, 15.0)),
        )
}

/// Images in a grid, then animations and files.
pub fn attachments(shell: Shell, list: &[Attachment]) -> Element {
    let images: Vec<&Attachment> = list.iter().filter(|a| a.kind == FileKind::Image).collect();
    let mut out = column().gap(6.0).unselectable().align(Align::Start);
    match images.as_slice() {
        [] => {}
        [one] => {
            let scale =
                (360.0 / f32::from(one.width.max(1))).min(260.0 / f32::from(one.height.max(1)));
            out = out.child(photo(
                shell,
                one,
                (f32::from(one.width) * scale).round(),
                (f32::from(one.height) * scale).round(),
            ));
        }
        many => {
            let tile = 148.0;
            out = out.child(
                row()
                    .wrap(true)
                    .gap(4.0)
                    .max_width(tile * 2.0 + 4.0)
                    .children(many.iter().map(|a| photo(shell, a, tile, tile))),
            );
        }
    }
    // A video attachment would be another arm here, drawn by the video element
    // once Mara has one; link embeds that need a web view go in `link_preview`.
    for a in list {
        out = match a.kind {
            FileKind::Image => out,
            FileKind::Animation => out.child(
                animated_picture(crate::art::animation(a.id))
                    .intrinsic_size(240.0, 160.0)
                    .alt(format!("Animation {}", a.name))
                    .width(240.0)
                    .height(160.0)
                    .radius(12.0),
            ),
            FileKind::File => out.child(file_card(shell, a)),
        };
    }
    out
}

fn photo(shell: Shell, a: &Attachment, width: f32, height: f32) -> Element {
    let look = shell.look;
    let bytes = crate::art::photo(a.id, a.height > a.width);
    let open = bytes.clone();
    let name = a.name.to_string();
    row()
        .size(Length::Px(width))
        .height(height)
        .radius(12.0)
        .smoothing(0.8)
        .overflow(Overflow::Hidden)
        .role(Role::Button)
        .aria_label(format!("Open image {name}"))
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .ring()
        .on_click_event(move |e: &mut Event| {
            // The viewer grows out of the thumbnail, also when a key opened it.
            let at = Point::new(
                e.position().x - e.local_position().x,
                e.position().y - e.local_position().y,
            );
            let size = e.size();
            let thumbnail = Rect::new(at.x, at.y, size.width, size.height);
            super::open_image(shell, open.clone(), thumbnail);
        })
        .child(
            picture(bytes)
                .fit(ObjectFit::Cover)
                .intrinsic_size(width, height)
                .placeholder_color(look.0.with_untracked(|p| p.code))
                .width(width)
                .height(height),
        )
}

fn file_card(shell: Shell, a: &Attachment) -> Element {
    let look = shell.look;
    let name = a.name.to_string();
    let size = file_size(a.bytes);
    let action = name.clone();
    row()
        .width(300.0)
        .padding((9.0, 10.0))
        .gap(10.0)
        .align(Align::Center)
        .radius(12.0)
        .smoothing(0.8)
        .outline(look, |p| p.line)
        .fill_with(look, |p| p.raised)
        .child(
            row()
                .size(34.0)
                .radius(9.0)
                .align(Align::Center)
                .justify(Justify::Center)
                .fill_with(look, |p| p.wash)
                .fg(look, |p| p.accent)
                .child(glyph(icons::FILE, 18.0)),
        )
        .child(
            column()
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .gap(2.0)
                .child(
                    text(name)
                        .font_size(13.0)
                        .font_weight(600)
                        .text_wrap(false)
                        .ellipsis(true),
                )
                .child(text(size).font_size(11.0).fg(look, |p| p.muted)),
        )
        .child(super::common::icon_action(
            look,
            icons::DOWN,
            "Save file",
            move || super::save_file(shell, action.clone()),
        ))
}

/// The preview card of a link the app knows about.
pub fn link_preview(shell: Shell, source: &str) -> Option<Element> {
    let look = shell.look;
    let (_, site, title, summary) = crate::server::LINKS
        .iter()
        .find(|(url, ..)| source.contains(url))?;
    Some(
        row()
            .max_width(440.0)
            .gap(10.0)
            .padding((10.0, 12.0))
            .radius(12.0)
            .smoothing(0.8)
            .outline(look, |p| p.line)
            .fill_with(look, |p| p.raised)
            .child(
                row()
                    .width(3.0)
                    .radius(1.5)
                    .shrink(0.0)
                    .fill_with(look, |p| p.accent),
            )
            .child(
                column()
                    .gap(2.0)
                    .min_width(0.0)
                    .child(text(*site).font_size(11.0).fg(look, |p| p.muted))
                    .child(text(*title).font_size(13.0).font_weight(650))
                    .child(
                        text(*summary)
                            .font_size(12.0)
                            .line_height(1.4)
                            .fg(look, |p| p.soft),
                    ),
            ),
    )
}

pub fn sticker(at: u8, size: f32) -> Element {
    let name = crate::art::STICKERS[usize::from(at) % crate::art::STICKERS.len()];
    image(crate::art::sticker(at))
        .size(size)
        .role(Role::Image)
        .aria_label(format!("Sticker: {name}"))
}
