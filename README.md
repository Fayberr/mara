# Mara

Mara is a native GUI framework for Rust targeting Windows and Linux. Its goal is simple: if you can see it on a PC, you should be able to build it with Mara, covering standard desktop apps as well as overlays, taskbars, desktop widgets, custom shaders, and 3D scenes, without embedding a browser engine.

Mara is in early development. Much of the core framework works today, some areas are still missing or untested on all hardware, and the API will continue to evolve. It is not yet published on crates.io.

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

The `counter` function runs once to build the retained UI tree. Clicking the button updates the signal, and only the text node that reads it refreshes. When nothing changes, Mara does not redraw and uses no CPU.

## Getting started

You need Rust 1.100 or newer.

On Linux, install the FreeType and Fontconfig development headers. On Ubuntu or Debian:

```sh
sudo apt install pkg-config libfreetype-dev libfontconfig1-dev
```

On Windows, the standard MSVC toolchain is sufficient.

Add Mara to your `Cargo.toml`:

```toml
[dependencies]
mara = { git = "https://github.com/Fayberr/mara" }
```

Pixel rendering is slow in unoptimized debug builds, so optimize dependencies in your `Cargo.toml`:

```toml
[profile.dev.package."*"]
opt-level = 2
```

See [Optimized dependencies](docs/GUIDE.md#optimized-dependencies) in the guide for a tuned profile that also reduces clean build work.

To try the included demos, clone the repository and run:

```sh
cargo run -p mara --example counter
cargo run -p mara --example gallery
cargo run -p mara --example widgets
cargo run -p mara --example frameless
```

![The gallery demo: text, buttons and shadows](docs/images/gallery.png)

## What you get

- **Layout:** flexbox, grid, stacks, masonry, content-sized tables, container-size queries, calculated lengths, and full left-to-right and right-to-left support.
- **Visuals:** linear, radial, and conic gradients (including OKLCH), layered backgrounds and masks, rich border styles, shadows, squircle and oval corners, blend modes, color filters, blur, refracting glass, 3D perspective transforms, arbitrary clip shapes with accurate hit testing, and custom WGSL effects.
- **Text:** rich styled spans, wrapping, multi-column text, inline elements and float-like side boxes, bidirectional text, color emoji, OpenType features and variable fonts, gradient fills, strokes, IME support, selection, and undo.
- **Motion:** interruptible transitions, springs, controllable keyframe playback, motion along a path, layout glide animations, and shared-element transitions.
- **3D:** 3D scenes embedded as ordinary UI elements with lighting, soft shadows, pointer picking, orbit camera, glTF 2.0 model loading with skeletal and morph-target animations, and 3D-pinned UI overlays.
- **Canvas:** an immediate-mode 2D drawing canvas for custom paths, strokes, text, images, and patterns with path hit testing.
- **Lists:** virtualized lists built for 100,000+ variable-height rows, drag-to-reorder, scroll snapping, scroll anchoring, and sticky headers.
- **Widgets:** buttons, text inputs, sliders, menus, dialogs, data tables, trees, split panes, date/time pickers, color picker, and more. Every widget can be restyled or replaced piece by piece.
- **Desktop integration:** system accent color, text scale, and reduced transparency, native file dialogs, notifications, tray icons, custom cursor images, global shortcuts, and screen color picking.
- **Windows:** multi-window apps, custom title bars, transparent and always-on-top windows, popups extending past window bounds (Windows and X11), and special window modes for overlays, taskbars, and desktop widgets.
- **Testing and developer tools:** deterministic headless testing with a fake clock, automatic damage verification, PNG snapshots, visual lint, and live reload.

## Feature flags

By default, Mara renders on the CPU so small apps do not load a GPU driver. Enable `gpu` for hardware rendering (Direct3D 11 on Windows, Vulkan on Linux). Heavier capabilities sit behind opt-in Cargo features so you only compile what you use:

| Feature | Adds |
| --- | --- |
| `media` (default) | PNG, JPEG, WebP, GIF, BMP, and ICO image decoding |
| `gpu` | GPU renderer (Direct3D 11 on Windows, Vulkan on Linux) |
| `effects` | Custom per-pixel WGSL effects and built-in effects (ripple, dissolve, relief, and more) |
| `3d` | Embedded 3D scenes with lighting, shadows, picking, and pinned overlays (requires `gpu`) |
| `gltf` | glTF 2.0 model loading and animation for 3D scenes |
| `desktop` | Tray icon, notifications, global shortcuts, file dialogs, single instance, and installer helpers |
| `update`, `update-http` | App update support |
| `access` | OS screen reader integration via AccessKit |
| `clipboard-image` | Image copy and paste |
| `lottie` | Vector subset of Lottie animations |
| `export` | Off-screen export of elements or window frames to images and PNG |
| `webview` | Embedded system web view (WebView2 on Windows, system browser fallback on Linux) |
| `dev` | Live reload and hot restart support |
| `dynamic` | Builds Mara as a shared library in debug builds for faster app rebuilds |
| `headless` | CLI driver for running apps without a window (snapshots, trees, scripts, video) |

## Current status and limitations

Mara targets visual parity with modern web rendering without shipping a browser engine. [docs/VISUALS.md](docs/VISUALS.md) tracks 331 visual capabilities item by item against Chromium (312 working today). The main limitations to be aware of:

- **Platforms:** Windows and Linux only. macOS is not yet supported.
- **Untested hardware paths:** touch and pen input, Wayland, and mixed-DPI multi-monitor setups exist in code but have not yet been verified on real hardware.
- **3D:** early support. Environment maps and spot lights are not implemented yet, compressed glTF meshes (Draco/meshopt) are rejected, and glTF models have only been tested on software Vulkan so far.
- **Media:** video frames can be rendered, but Mara does not decode video files or play audio yet.
- **Text and color:** vertical text and printing are not implemented; automatic hyphenation requires an app-supplied callback; color output is sRGB only (no Display P3 or HDR).

See [docs/STATE.md](docs/STATE.md) for the complete capability inventory and known issues.

## Performance

In Linux CPU-renderer benchmarks of a small 480x320 counter app, Mara uses roughly 9 MB of private memory, opens its window in ~33 ms, consumes 0% CPU while idle, and compiles to an ~8 MB release binary. Full toolkit comparison numbers (against Iced, egui, and Tauri) and benchmark methodology are in [docs/ROADMAP.md](docs/ROADMAP.md).

## Documentation

- [Guide](docs/GUIDE.md): step-by-step introduction and topic reference
- [Testing](docs/TESTING.md): headless testing, snapshots, visual lint, and the headless CLI
- [Status](docs/STATE.md): supported features, untested platforms, and known issues
- [Web visual parity](docs/VISUALS.md): item-by-item comparison against Chromium
- [Architecture](docs/ARCHITECTURE.md): crate layout and internal contracts
- [Vision](docs/VISION.md): project goals and design direction
- [Roadmap](docs/ROADMAP.md): upcoming milestones and toolkit benchmarks
- [Contributing](CONTRIBUTING.md): building, testing, code standards, and visual review

## License

Copyright 2026 Fayber. Licensed under the [Apache License, Version 2.0](LICENSE). See [NOTICE](NOTICE) for attribution notices.

Test fonts under `assets/test-fonts/` are used only by tests and examples and are licensed separately under the SIL Open Font License 1.1 (see the license files in that directory).
