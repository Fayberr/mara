//! A test load for the framework, not what Mara is for (see `docs/VISION.md`).
//!
//! Keywell: a modern password manager desktop client built on Mara's public API.
//!
//! Run with:
//!   `scripts/cargo run --release -p mara --example vault`
//! Optional flags for screenshot and benchmark automation:
//!   `--dark`          start in the dark theme
//!   `--unlocked`      skip the lock screen
//!   `--size WxH`      initial window size in logical pixels (default 1200x780)
//!   `--generator`     open the generator pane (implies `--unlocked`)

mod detail_pane;
mod edit_view;
mod generator_view;
mod icons;
mod list_pane;
mod lock_view;
mod model;
mod sidebar;
mod state;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod budget;
mod theme;
mod widgets;

use mara::prelude::*;
use state::{DetailMode, VaultState};

#[derive(Clone, Copy, Debug)]
struct LaunchOptions {
    width: f32,
    height: f32,
    dark: bool,
    unlocked: bool,
    generator: bool,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            width: 1200.0,
            height: 780.0,
            dark: false,
            unlocked: false,
            generator: false,
        }
    }
}

fn parse_args() -> LaunchOptions {
    let mut opts = LaunchOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dark" => opts.dark = true,
            "--unlocked" => opts.unlocked = true,
            "--generator" => {
                opts.unlocked = true;
                opts.generator = true;
            }
            "--size" => {
                if let Some(val) = args.next()
                    && let Some((w, h)) = val.split_once('x')
                    && let (Ok(w), Ok(h)) = (w.parse::<f32>(), h.parse::<f32>())
                {
                    opts.width = w.max(640.0);
                    opts.height = h.max(480.0);
                }
            }
            _ => {}
        }
    }
    opts
}

fn workspace(state: VaultState) -> Element {
    row()
        .grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
        .child(sidebar::sidebar(state))
        .child(list_pane::list_pane(state))
        .child(dynamic(move |cx| match state.mode.get() {
            DetailMode::View => detail_pane::detail_pane(state),
            DetailMode::Edit(id) => edit_view::edit_view(cx, state, Some(id)),
            DetailMode::Create => edit_view::edit_view(cx, state, None),
            DetailMode::Generator => generator_view::generator_view(state),
        }))
}

pub fn build_app(cx: Scope, dark: bool, unlocked: bool, generator: bool) -> Element {
    let state = VaultState::new(cx, dark, unlocked);
    if generator {
        state.mode.set(DetailMode::Generator);
    }
    let theme = state.theme;

    stack()
        .grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
        .bg_rx(move || theme.with(|t| t.colors.canvas))
        .color_rx(move || theme.with(|t| t.colors.text))
        .font_family_rx(move || theme.with(|t| t.font.clone()))
        .font_size_rx(move || theme.with(|t| t.text.body))
        .on_key_down_capture(move |e| {
            let Some(k) = e.key() else {
                return;
            };
            if !state.unlocked.get_untracked() {
                return;
            }
            if k.modifiers.control && !k.modifiers.alt && !k.modifiers.super_key {
                match &k.key {
                    Key::Character(ch) if ch.eq_ignore_ascii_case("f") => {
                        e.prevent_default();
                        e.stop_propagation();
                        e.focus(state.search_focus);
                        state.touch();
                        return;
                    }
                    Key::Character(ch) if ch.eq_ignore_ascii_case("l") => {
                        e.prevent_default();
                        e.stop_propagation();
                        state.lock();
                        return;
                    }
                    _ => {}
                }
            }
            if !k.modifiers.control && !k.modifiers.alt && !k.modifiers.super_key {
                match k.key {
                    Key::ArrowDown => {
                        e.prevent_default();
                        e.stop_propagation();
                        state.move_selection(1);
                    }
                    Key::ArrowUp => {
                        e.prevent_default();
                        e.stop_propagation();
                        state.move_selection(-1);
                    }
                    _ => {}
                }
            }
        })
        .on_pointer_down_capture(move |_| {
            if state.unlocked.get_untracked() {
                state.touch();
            }
        })
        .child(show_else(
            move || state.unlocked.get(),
            move |_| {
                workspace(state).transition(Transition::new(
                    [Prop::Opacity, Prop::Transform],
                    ms(180),
                    Ease::OUT,
                ))
            },
            move |_| {
                lock_view::lock_view(state).transition(Transition::new(
                    [Prop::Opacity, Prop::Transform],
                    ms(180),
                    Ease::OUT,
                ))
            },
        ))
}

fn main() -> mara::Result<()> {
    let opts = parse_args();
    let window = Window::new("Keywell")
        .size(opts.width, opts.height)
        .min_size(760.0, 520.0);
    App::new()
        .window(window, move |cx| {
            build_app(cx, opts.dark, opts.unlocked, opts.generator)
        })
        .run()
}
