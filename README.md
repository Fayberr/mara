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

- **Layout:** rows, columns, stacks and grids with styling that will feel familiar if you know CSS, calculated sizes, masonry, tables that fit their content, content that adapts to the size of its container, and right to left as well as left to right.
- **Looks:** gradients, several backgrounds and masks on one box, borders in many styles, shadows, squircle and oval corners, blend modes, color filters, blur, refracting glass, 3D tilts and flipping cards. Any element can be cut to a free shape, and clicks follow it. You can write your own effects, too.
- **Text:** styled spans, wrapping, columns, text that flows around pictures, right-to-left scripts, color emoji, font features, gradients, outlines, input methods, selection and undo.
- **Movement:** transitions, springs, scripts you can pause and reverse, movement along a path, and elements that turn into others when a page changes.
- **3D:** scenes with light, shadow and clicks as ordinary elements, models from glTF files with their movements, and labels that follow a place in them.
- **Drawing:** a canvas for your own shapes, lines, text and pictures, which knows what was clicked.
- **Lists:** they stay quick with 100,000 rows, including drag to reorder, scrolling that rests on items, and headings that stick.
- **Ready-made controls:** buttons, fields, sliders, menus, dialogs, a large table, a tree, split areas, date and time fields, a color picker and more. They are there for convenience, and you can restyle them or ignore them.
- **At home on the system:** accent color, text size and less transparency as the user set them, file dialogs, notifications, tray icon, your own pictures as the mouse pointer.
- **Windows:** several of them, custom title bars, see-through and always-on-top windows, popups that reach past the window edge (Windows and X11), and windows that are not normal apps, such as overlays, taskbars and desktop widgets.
- **Tools:** headless testing with a fake clock and PNG snapshots, and live reload while you work.

Drawing happens on the CPU by default, so a small app never loads a graphics driver. For heavier scenes, turn on the `gpu` feature, which uses Direct3D 11 on Windows and Vulkan on Linux.

Other things sit behind features too, so you only compile what you use:

| Feature | Adds |
| --- | --- |
| `media` (on by default) | PNG, JPEG, WebP, GIF, BMP and ICO pictures |
| `gpu` | drawing on the graphics card |
| `effects` | your own visual effects, written as small WGSL functions, and a few finished ones such as ripple and dissolve |
| `3d` | 3D scenes as elements, with light, shadow and clicks, and labels that follow a place in them; needs `gpu` |
| `gltf` | 3D models from glTF files, with their movements |
| `desktop` | tray icon, notifications, global shortcuts, file dialogs, single instance, installer |
| `update`, `update-http` | updating an installed app |
| `access` | screen reader support |
| `clipboard-image` | copying and pasting pictures |
| `lottie` | Lottie animations (part of the format) |
| `export` | saving a view or a window as a picture |
| `webview` | an embedded system web view (WebView2 on Windows, opens the browser on Linux) |
| `dev` | live reload |
| `dynamic` | faster rebuilds: Mara as a shared library, in debug builds only |
| `headless` | running an app without a window from the command line, for tests and coding agents |

## What is missing

The goal is that anything a web page can show, Mara can show too. [docs/VISUALS.md](docs/VISUALS.md) goes through this item by item: 312 of 331 work today, most of them compared with a browser pixel by pixel. The gaps you are most likely to run into:

- 3D scenes are new: no sky pictures or spot lights yet, model files with compressed meshes are refused, and model files were not tried on a real graphics card
- no playing of video files and no sound: an app decodes the video and hands over the frames
- no printing
- no vertical text; automatic hyphenation needs rules or a function from the app
- colors are limited to sRGB, without wide color or HDR

Some things exist but have never been tried on real hardware: touch and pen input, Wayland, monitors with different scales. [docs/STATE.md](docs/STATE.md) keeps the honest list. macOS is not supported.

## Size and speed

A counter app like the one above, on an ARM64 Linux server, uses 9.6 MB of private memory, opens its window in 33 ms, needs no CPU while idle and is 8.0 MB as a release binary (measured on January 1, 2027). The memory moves with what the system has in its file cache: the same program showed between 8 and 10 MB on different days. In a comparison in December 2026 Iced was close on memory and slower to start. egui and Tauri used far more memory in that test, though part of that comes from software graphics drivers on a machine without a graphics card. A lean egui setup was ahead on program size and rebuild work. The full table and how it was measured are in [docs/ROADMAP.md](docs/ROADMAP.md).

## Documentation

- [Guide](docs/GUIDE.md): from an empty project to a working app, then each topic in turn
- [Testing](docs/TESTING.md): headless tests and snapshots
- [Status](docs/STATE.md): what works, what was never tried on real hardware, and known weak spots
- [Compared with the web](docs/VISUALS.md): what Mara can and cannot show, item by item
- [Architecture](docs/ARCHITECTURE.md): how the crates fit together
- [Vision](docs/VISION.md): what Mara is meant to become
- [Roadmap](docs/ROADMAP.md): what comes next

## Working on Mara

[CONTRIBUTING.md](CONTRIBUTING.md) explains how to build and check the project, what makes a good change and how visible work is reviewed.

## License

Copyright 2026 Fayber. Licensed under the [Apache License, Version 2.0](LICENSE). See [NOTICE](NOTICE) for attribution notices.

Test fonts under `assets/test-fonts/` are used only by tests and examples and are licensed separately under the SIL Open Font License 1.1 (see the license files in that directory).
