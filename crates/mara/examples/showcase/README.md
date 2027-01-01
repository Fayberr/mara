# Mara Workshop

A multi-page showcase demonstrating Mara's layout, styling, widgets, typography, animation, custom effects, and desktop integration.

## Running

```sh
cargo run --release -p mara --example showcase --features desktop,gpu
```

The showcase opens on the Home page in dark mode. Press `Ctrl+K` to jump to any page or action, or use the appearance button in the title bar to switch themes, accent color, corner radius, text size, density, and reduced-motion preference.

Command-line flags:
- `--light`: start in light mode
- `--page <slug>`: open directly to a specific page (for example, `--page windows`)
- `--cpu`: force the CPU renderer instead of GPU

Note: the Music page and mini player simulate playback and do not play audio.

## Renderer notes

With the `gpu` feature enabled, Mara renders on the GPU by default and falls back automatically to the CPU renderer if no hardware GPU is available. Pages with large animated surfaces or refracting glass (such as Visual Lab and Music) perform best on the GPU, while the CPU renderer uses less memory.

## Tests and screenshots

```sh
cargo test -p mara --example showcase --features desktop
cargo test -p mara --example showcase --features desktop sheets -- --ignored --nocapture
cargo test --release -p mara --example showcase --features desktop frame_times -- --ignored --nocapture
```

- `sheets` renders light and dark screenshots at 1.0x and 1.25x scale into `/tmp/mara-showcase` and prints visual lint findings.
- `frame_times` benchmarks CPU renderer frame times across pages.
- Set `MARA_SHOWCASE_PAGE=<slug>` to restrict either test to a single page.

## Windows cross-compilation

To build a standalone Windows executable from Linux using `cargo-xwin`:

```sh
RUSTFLAGS="-C target-feature=+crt-static --remap-path-prefix=$HOME=home --remap-path-prefix=$PWD=mara" \
  cargo xwin build --release -p mara --example showcase --target x86_64-pc-windows-msvc --features desktop,gpu
```

## Performance panel

"App's own memory" reports process-private RAM (private working set on Windows, anonymous private memory on Linux). The total shown beside it includes shared code and memory-mapped files.
