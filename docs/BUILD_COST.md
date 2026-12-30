# What the first build costs

Measured in December 2026 on a shared ARM64 Linux server with 4 cores, for the counter app of
`tools/compare` (default features, outside the workspace). Work is `perf stat -e instructions:u`
around a clean build. Seconds per crate are from `cargo build --timings` on a loaded machine, so read
them as shares, not as durations.

| Counter app | Before | After |
| --- | ---: | ---: |
| Clean debug build, million instructions | 1,716,680 | 1,140,445 |
| Clean release build, million instructions | 1,087,924 | 1,086,124 |
| Debug program, bytes | 18,151,072 | 23,900,000 |
| Release program, bytes | 7,616,584 | 7,597,928 |
| Debug build folder, MB | 517 | 557 |
| Release build folder, MB | 519 | 517 |

## The 25 most expensive crates

Before the changes. The app itself is left out (in release it is the link step, 12 percent).
Build scripts were 1.6 percent in debug and 1.4 in release, proc macros 10.2 and 2.2.

| Crate | Debug s | Debug % | Release s | Release % | Pulled in by | A CPU-only app needs it |
| --- | ---: | ---: | ---: | ---: | --- | --- |
| mara-ui | 54 | 7.2 | 19 | 5.0 | mara | yes |
| read-fonts | 49 | 6.5 | 29 | 7.4 | skrifa, harfrust, fontique (text) | yes |
| x11rb-protocol | 41 | 5.4 | 32 | 8.4 | x11rb: winit, softbuffer, arboard, platform | on X11 |
| winit | 35 | 4.6 | 10 | 2.6 | mara-platform | yes |
| mara-widgets | 30 | 3.9 | 12 | 3.0 | mara | if it uses widgets |
| wayland-protocols | 23 | 3.1 | 10 | 2.7 | winit (Wayland) | on Wayland |
| mara-media | 21 | 2.8 | 7 | 1.7 | mara-picture (`media`) | only for pictures |
| harfrust | 20 | 2.7 | 11 | 2.9 | parley | yes |
| wayland-protocols-plasma | 19 | 2.5 | 6 | 1.5 | winit | on Wayland |
| mara | 18 | 2.4 | 5 | 1.4 | the app | yes |
| mara-cpu | 18 | 2.4 | 6 | 1.6 | mara-platform | yes |
| mara-text | 18 | 2.3 | 10 | 2.6 | mara-ui | yes |
| syn 3 | 17 | 2.3 | 4 | 1.0 | derive macros (ICU, bytemuck) | build only |
| skrifa | 17 | 2.3 | 16 | 4.2 | mara-text, parley | yes |
| syn 2 | 16 | 2.1 | 3 | 0.7 | thiserror-impl 1 | build only |
| mara-platform | 15 | 2.0 | 7 | 1.7 | mara | yes |
| thiserror-impl 1 | 11 | 1.5 | 1 | 0.3 | calloop, sctk (winit) | build only |
| thiserror-impl 2 | 11 | 1.4 | 2 | 0.5 | wl-clipboard-rs (arboard) | build only |
| mara-picture | 11 | 1.4 | 3 | 0.8 | mara (`media`) | only for pictures |
| x11-dl | 10 | 1.3 | 6 | 1.7 | winit, mara-platform | on X11 |
| bytemuck_derive | 10 | 1.3 | 1 | 0.3 | bytemuck (read-fonts) | build only |
| zerovec-derive | 10 | 1.3 | 1 | 0.3 | ICU data types | build only |
| wayland-scanner | 10 | 1.3 | 1 | 0.3 | Wayland crates | build only |
| zerofrom-derive | 9 | 1.2 | 1 | 0.2 | ICU data types | build only |
| rustix 1 | 9 | 1.2 | 7 | 1.7 | x11rb, wayland, polling | yes |

Duplicate versions: syn 2 and 3, thiserror 1 and 2, rustix 0.38 and 1, linux-raw-sys, tiny-skia 0.11
and 0.12, hashbrown, foldhash, miniz_oxide. The larger ones come from winit 0.30's Wayland crates
(syn 2, thiserror 1, rustix 0.38, tiny-skia 0.11) and go away only with a newer winit.

## Not done

Share of all crate seconds (debug / release) that each would take off the counter app. These are
estimates from the timings, not measured builds, and each changes what apps get by default.

- `media` as opt-in: 5.7 / 4.4 percent. Apps with pictures would have to ask for it.
- Wayland clipboard without XWayland (`arboard/wayland-data-control`) as opt-in: 4.0 / 3.9 percent.
- Wayland window title bars without their own font stack: 2.3 / 3.0 percent. Titles would go.
- `opt-level = "s"` for the window and protocol glue in release: measured, 2.8 percent fewer
  instructions (1,055,381 M) and 215 KB less program. Speed not measured.
