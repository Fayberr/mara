# Mara Workshop

Run the showcase with its desktop integration.

```sh
scripts/cargo run --release -p mara --example showcase --features desktop,gpu
```

It opens on Home in the dark theme. Use Ctrl+K to find a page or action. The appearance button in the title bar changes the theme, accent, corner radius, text size, density and motion preference. `--light` and `--page windows` set the first theme and page. Built with `gpu`, the window draws on the graphics card; `--cpu` keeps the processor renderer. The Music page and the mini player play nothing: they only simulate playback.

## Which renderer

On a Windows desktop PC the graphics card should be the default: pages that repaint large areas (Visual Lab, scrolling over the Music page's glass) cost the processor renderer tens of milliseconds a frame. The processor renderer stays as the fallback (`--cpu`, and Mara falls back by itself where there is no usable card). It needs less memory.

## Verification

```sh
scripts/cargo test -p mara --example showcase --features desktop
scripts/cargo test -p mara --example showcase --features desktop sheets -- --ignored --nocapture
scripts/cargo test --release -p mara --example showcase --features desktop frame_times -- --ignored --nocapture
scripts/cargo xwin check -p mara --example showcase --target x86_64-pc-windows-msvc --features desktop,gpu
```

`sheets` writes light and dark screenshots at 1.0 and 1.25 to `/tmp/mara-showcase` and prints the lint findings. `frame_times` times the processor renderer. `MARA_SHOWCASE_PAGE` with a page slug limits both to one page.

## Windows release

A single `.exe` without a console window that needs no extra files: the C runtime is linked in, and build paths are replaced so that none of the builder's folders end up in it.

```sh
RUSTFLAGS="-C target-feature=+crt-static --remap-path-prefix=$HOME=home --remap-path-prefix=$PWD=mara" \
  scripts/cargo xwin build --release -p mara --example showcase --target x86_64-pc-windows-msvc --features desktop,gpu
```

At rest no page uses the processor. Visual Lab is the one page that moves on its own, until its Animate switch is off.

## Release frame times

Processor renderer, 1280 × 800 at scale 1.0, on a shared ARM64 server under load. Median and worst in milliseconds: the first visit of a page, a change to it (the worst of the frames that follow), a scroll step and an animation frame.

| Page | First visit | Change | Scroll | Animation |
| --- | ---: | ---: | ---: | ---: |
| Home | 30.1 / 31.5 | 22.5 / 22.8 | 0.1 / 0.1 | none |
| Chat | 29.0 / 29.2 | 14.9 / 15.8 | 4.0 / 8.0 | 0.4 / 0.4 |
| Visual Lab | 59.5 / 64.2 | 41.0 / 49.5 | 43.4 / 64.3 | 16.1 / 16.5 |
| Dashboard | 24.8 / 27.4 | 15.3 / 25.7 | 2.2 / 3.4 | 0.4 / 0.5 |
| Studio | 15.8 / 16.0 | 7.7 / 8.0 | 0.1 / 0.5 | none |
| Music | 52.4 / 379.5 | 36.3 / 38.8 | 24.3 / 38.0 | 4.1 / 8.3 |
| Controls | 21.0 / 21.3 | 6.7 / 6.9 | 1.0 / 1.9 | 0.2 / 0.2 |
| Type & Motion | 19.3 / 19.3 | 8.0 / 8.2 | 0.0 / 0.1 | 0.7 / 1.0 |
| Windows | 10.0 / 10.1 | 4.1 / 4.4 | 0.0 / 0.1 | none |

The host's load moves these by several milliseconds from run to run. The worst first visit of Music is the one that paints the seven covers; the app paints them on a thread at startup. The aims (8 ms for scrolling and animation, 25 ms for a page change) are missed by Visual Lab (all three) and by Music (change and scroll).

`perf` puts the time in the processor renderer's pixel loops. For Visual Lab: box shading (`CpuRenderer::rect`, 23%), clip intersection pixel by pixel under rounded clips (`ClipContext::intersect`, 17%) and drawing the operations (11%). For Music: gradient rows (`brush::rows`, 26%) and images (7%) under the page's glass. The graphics card does this work in the `gpu` build.

## The performance panel

"App's own memory" is what only this process holds in RAM (the private working set on Windows, anonymous memory on Linux). The total beside it includes the code and files it shares with other programs.

## Gaps in Mara met here

- A text field rounds each of its lines up to whole device pixels, a text rounds a paragraph as a whole. Twelve pixel code at line height 1.5 therefore drifts half a pixel a line at scale 1.25 against numbers in a text. Studio uses 20 logical pixels, which are whole at 1.0, 1.25, 1.5 and 2.0.
- A multiline text field always wraps. Studio gives the code the width of its longest line and scrolls it sideways.
- Scrolling cannot copy pixels of slanted gradients and of glass, so the Visual Lab repaints large areas on every step.
- There is no live element count for a native window, so the performance panel does not show one.
- `dynamic` has no box of its own, so size modifiers on it do nothing, without a warning.
- A text field and a long one-line text count at full width in the smallest width of their row. Chat gives both a width of zero and lets them grow.
