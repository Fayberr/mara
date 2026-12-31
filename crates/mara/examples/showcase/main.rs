//! An interactive desktop showcase for Mara.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
mod chat;
mod controls;
mod dashboard;
mod home;
mod lab;
mod music;
mod shell;
mod studio;
mod style;
mod type_motion;
mod windows;

#[cfg(test)]
mod perf;
#[cfg(test)]
mod tests;

use mara::prelude::*;

const INTER: &[u8] = include_bytes!("../../../../assets/test-fonts/InterVariable.ttf");
const MONO: &[u8] = include_bytes!("../../../../assets/test-fonts/JetBrainsMono-Regular.ttf");
/// The few emoji of the fixed places (OFL, see the license beside it). Typed emoji that are not
/// in this small subset come from the system.
const EMOJI: &[u8] = include_bytes!("../../../../assets/test-fonts/NotoColorEmoji-COLRv1.ttf");

fn fonts(window: Window) -> Window {
    [INTER, MONO, EMOJI, type_motion::ARABIC, type_motion::HEBREW]
        .into_iter()
        .fold(window, |window, font| window.font(font.to_vec()))
}

fn main() -> mara::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let initial = args
        .windows(2)
        .find(|pair| pair[0] == "--page")
        .and_then(|pair| {
            shell::Page::ALL
                .iter()
                .copied()
                .find(|p| p.slug() == pair[1])
        })
        .unwrap_or(shell::Page::Home);
    let light = args.iter().any(|arg| arg == "--light");
    music::warm();
    // Built with `gpu`, the window draws on the graphics card unless started with `--cpu`.
    let renderer = if cfg!(feature = "gpu") && !args.iter().any(|arg| arg == "--cpu") {
        mara::RenderMode::LowCpu
    } else {
        mara::RenderMode::LowRam
    };
    let monitor = home::Monitor::default();
    let frames = monitor.clone();
    App::new()
        .window(
            fonts(Window::new("Mara Workshop"))
                .size(1280.0, 800.0)
                .min_size(900.0, 600.0)
                .frameless(true)
                .render_mode(renderer)
                .bg(Color::hex(0x151b21))
                .font_size(13.0)
                .on_after_present(move |frame| frames.presented(frame)),
            move |cx| {
                cx.provide_context(monitor);
                shell::view(cx, initial, light, true)
            },
        )
        .run()
}
