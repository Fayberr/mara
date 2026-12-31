# Mara

Mara is a GUI framework for Rust on Windows and Linux. The idea behind it: if you can see it on a PC, you should be able to build it. That covers ordinary apps, but also overlays, taskbars, pieces of the desktop, and whatever visual effect you have in mind, all without a browser engine underneath.

Mara is in early development. A lot works, a fair amount does not exist yet, and the API will still change. It is not on crates.io.

![The widgets demo, light and dark](docs/images/widgets.png)

## A small example

```rust
use mara::prelude::*;

fn counter(cx: Scope) -> Element {
    let count = cx.signal(0);
    column()
        .gap(12.0)
        .padding(24.0)
        .child(text_rx(move || format!("Count: {}", count.get())))
        .child(
            button("Add one")
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Counter").size(480.0, 320.0), counter)
        .run()
}
```

The `counter` function runs once and builds the window. Clicking the button changes the signal, and only the text that reads it gets updated. Nothing redraws while nothing changes.

## Getting started

You need Rust 1.100 or newer.

On Linux, also install the FreeType and Fontconfig headers. On Ubuntu or Debian:

```sh
sudo apt install pkg-config libfreetype-dev libfontconfig1-dev
```

On Windows, the usual MSVC toolchain is enough.

Add Mara to your project:

```toml
[dependencies]
mara = { git = "https://github.com/Fayberr/mara" }
```

Pixel drawing is very slow in unoptimized builds, so add this to your `Cargo.toml` as well:

```toml
[profile.dev.package."*"]
opt-level = 2
```

[Build speed](docs/GUIDE.md#optimized-dependencies) in the guide has a longer version of this that
also makes the first build about a third cheaper.

To look around first, clone the repository and run one of the demos:

```sh
cargo run -p mara --example counter
cargo run -p mara --example gallery
cargo run -p mara --example widgets
cargo run -p mara --example frameless
```

![The gallery demo: text, buttons and shadows](docs/images/gallery.png)

## What you get

- Rows, columns, stacks and grids, with styling that will feel familiar if you know CSS.
- Gradients, shadows, squircle corners, blend modes, masks, blur, refracting glass and 3D tilts.
- Text with gradients, outlines and shadows.
- Real text handling: styled spans, wrapping, right-to-left scripts, color emoji, input methods, selection and undo.
- Transitions, springs and keyframes.
- Lists that stay quick with 100,000 rows, including drag to reorder.
- Ready-made buttons, fields, menus, dialogs and more. They are there for convenience, and you can restyle them or ignore them.
- Several windows, custom title bars, transparent and always-on-top windows, popups that reach past the window edge (Windows and X11).
- Headless testing with a fake clock and PNG snapshots, and live reload while you work.

Drawing happens on the CPU by default, so a small app never loads a graphics driver. For heavier scenes, turn on the `gpu` feature, which uses Direct3D 11 on Windows and Vulkan on Linux.

Other things sit behind features too, so you only compile what you use:

| Feature | Adds |
| --- | --- |
| `media` (on by default) | PNG, JPEG, WebP, GIF, BMP and ICO pictures |
| `gpu` | drawing on the graphics card |
| `desktop` | tray icon, notifications, global shortcuts, file dialogs, single instance, installer |
| `update`, `update-http` | updating an installed app |
| `access` | screen reader support |
| `clipboard-image` | copying and pasting pictures |
| `lottie` | Lottie animations (part of the format) |
| `webview` | an embedded system web view (WebView2 on Windows, opens the browser on Linux) |
| `dev` | live reload |

## What is missing

The goal is that anything a web page can show, Mara can show too. It is not there yet. [docs/VISUALS.md](docs/VISUALS.md) goes through this item by item. The gaps you are most likely to run into:

- no way to clip an element to a free shape
- no table, tree, split view, date picker or menu bar
- app windows cannot yet ask to be an overlay, a taskbar or a desktop widget
- no 3D scenes, and custom shaders have no convenient API

Some things exist but have never been tried on real hardware: touch and pen input, Wayland, moving windows between monitors. [docs/STATE.md](docs/STATE.md) keeps the honest list. macOS is not supported.

## Size and speed

A counter app like the one above, on an ARM64 Linux server, uses 8.7 MB of private memory, opens its window in 34 ms, needs no CPU while idle and is 7.2 MB as a release binary. Iced is close on memory and slower to start. egui and Tauri used far more memory in the same test, though part of that comes from software graphics drivers on a machine without a graphics card. A lean egui setup is still ahead on program size and rebuild work. The full table and how it was measured are in [docs/ROADMAP.md](docs/ROADMAP.md).

## Documentation

- [Guide](docs/GUIDE.md): from an empty project to a working app, then each topic in turn
- [Testing](docs/TESTING.md): headless tests and snapshots
- [Architecture](docs/ARCHITECTURE.md): how the crates fit together
- [Vision](docs/VISION.md): what Mara is meant to become
- [Roadmap](docs/ROADMAP.md): what comes next

## Working on Mara

[CONTRIBUTING.md](CONTRIBUTING.md) explains how to build and check the project, what makes a good change and how visible work is reviewed.

## License

Copyright 2026 Fayber. Licensed under the [Apache License, Version 2.0](LICENSE). See [NOTICE](NOTICE) for attribution notices.

Test fonts under `assets/test-fonts/` are used only by tests and examples and are licensed separately under the SIL Open Font License 1.1 (see the license files in that directory).
