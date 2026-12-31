# Roadmap

The [vision](VISION.md) says where Mara is going. This page is about how it gets there. Every number here was measured with the tools in this repository, and a step is only finished once its result has been looked at on a real screen.

## Next steps
Steps 1 and 2 are settled, in this order. Steps 3 and 4 are proposals, and each will start with a written plan.

1. **The web as the baseline** (in progress). Write down everything a web page can show, and therefore everything Tauri can show, then test each item in Mara and mark it "works", "missing" or "not tested" in [VISUALS.md](VISUALS.md). It is a checklist, not a plan to rebuild a browser: a few building blocks that combine freely should cover most of it. After that, close the gaps: first the things other toolkits struggle with (gradient text, outlined text, clipping to free shapes), then what most programs need.
2. **Windows that are not normal apps** (built, not finished). Overlays, a taskbar, desktop widgets: windows that let clicks through, never take the keyboard, stay out of the taskbar, reserve a screen edge, sit behind other windows, or pick a monitor. See `crates/mara/examples/desk.rs`. Still to do: watch them on real desktops.
3. **Custom effects on the graphics card** (proposed). The engine runs app shaders (`ShaderEffect`), but there is no simple call, example, or guide for it, and an app cannot draw with the graphics card itself.
4. **Real 3D inside a window** (proposed), with ordinary content around it and on top of it.

Alongside each step: measure, so Mara never gets heavier for programs that do not use the new ability.

## Mara against the others

The same small counter app in each toolkit, built with the same settings, on a shared ARM64 Linux server in December 2026. Measured before the rounds of work described further down, and not repeated since. Memory and CPU are summed over all processes of the app. Bold marks the best value in each row.

| | Mara | Iced 0.14 (CPU) | egui 0.38 (glow) | egui 0.38 (default, wgpu) | Tauri 2.13 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Private memory, small window | **8.7 MB** | 8.9 MB | 67.5 MB | 99.4 MB | 193.5 MB |
| Idle CPU over 10 s | 0 | 0 | 0 | 0 | 0 to 2 ticks |
| Start to window | **34 ms** | 183 ms | 86 ms | 186 ms | 208 ms, page still empty |
| Program size | 7.2 MB | 7.3 MB | 6.5 MB | 15.1 MB | **4.8 MB**, plus 124 MB WebKitGTK from the system |
| Rebuild after one changed line, million instructions | 5485 | 11841 | **3930** | 9048 | 26046 |
| Clean debug build, billion instructions | **1683** | 2326 | 1705 | 3418 | 2827 |
| Clean release build, billion instructions | 1083 | 1168 | **932** | 1895 | 1163 |
| Build folder, debug and release | 1205 MB | 1404 MB | **1141 MB** | 2237 MB | 2010 MB |
| Packages | 174 | 205 | **141** | 282 | 254 |

The goal is the best value in every row. Today Mara leads on memory, start time, and clean debug builds. The lean egui setup needs less work for a rebuild and a release build, and it has the smaller program, build folder, and package list. Tauri ships the smallest program, because the browser engine comes from the system.

How to read the numbers:

- **Build work instead of seconds.** Other jobs were running on the machine, so seconds are not comparable between toolkits. Only one pair was timed back to back: a rebuild took 2.0 to 2.1 s with Mara and 3.4 to 4.0 s with Iced.
- **No graphics card.** egui and Tauri's web view drew with software OpenGL or Vulkan. Those drivers account for about 31 MB of egui's 67.5 MB and 56 MB of the 99.4 MB, so both would use less on a real PC. Mara and Iced drew on the CPU. Nothing has been compared on a real graphics card yet.
- Memory and start time are medians of 7 runs.
- Earlier runs with other methods: Slint 1.19 was heavier than Mara and Iced, and GPUI Kit 1.1 had a 25 MB program and 514 packages.
- An improvement never comes from cutting features, looks, or text quality, nor from settings the others did not get as well.

To repeat it on a quiet machine: `tools/compare all mara iced egui egui-default tauri`.

## Mara against its older self

The same two test programs before and after the speed work of December 2026, on the shared ARM64 Linux server, drawn on the CPU. Medians of 6 or 7 alternating runs. Not yet compared with the other toolkits again.

| | Before | After |
| --- | ---: | ---: |
| Resizing a plain list of 500 rows, CPU time | 890 ms | **390 ms** |
| The same, private memory | 42.6 MB | **33.2 MB** |
| Plain list of 500 rows at rest, private memory | 34.4 MB | **30.3 MB** |
| Resizing a `virtual_list`, CPU time | 160 ms | **100 ms** |
| Playing a GIF, CPU use of one core | 10.2 % | **3.5 %** |

Scrolling and a constantly changing window cost the same as before.

A second round added shapes, gradients, special windows, a memory budget for pictures and lists that know what changed. Measured against the first round in the same way, medians of 7 alternating runs:

| | First round | Second round |
| --- | ---: | ---: |
| Resizing a plain list of 500 rows, CPU time | 380 ms | **300 ms** |
| Resizing a `virtual_list`, CPU time | 90 ms | **70 ms** |
| A constantly changing window for 10 s, CPU time | 1360 ms | **1160 ms** |
| Plain list of 500 rows at rest, private memory | **31.9 MB** | 33.1 MB |
| `virtual_list` at rest, private memory | **12.8 MB** | 12.9 MB |

Scrolling, GIFs and the start time stayed within the spread. Memory grew a little: about 0.15 MB is more program code, the rest in the plain list was kept per element and is gone again since the third round. The absolute numbers of the two tables are from different runs and cannot be compared with each other.

A third round added a table, split areas, a number field, dropdowns with parts an app can replace, and roles for screen readers. It also made cut shapes and borders land on the same pixels as in Chromium at fractional scales. Scrolling now moves pixels under borders and round corners too. The processor's work per scrolled frame, in million instructions, against the second round:

| | Second round | Third round |
| --- | ---: | ---: |
| Plain list | 1.05 | 1.04 |
| List with round corners | 6.29 | **4.11** |
| List with a border | 27.70 | **3.92** |

The plain list of 500 rows needs 0.9 MB less private memory than in the second round, 0.2 MB more than in the first. All other times stayed within the spread.

A fourth round added a tree, a menu bar, sections, a date field and a color picker, and made the first build of an app cheaper: a clean debug build of the counter app takes 1140 instead of 1717 billion instructions ([BUILD_COST.md](BUILD_COST.md)). Debug builds of apps scroll with 1.3 percent more work for it, release builds are the same. The other toolkits have not been measured with the same setting, so this does not change the comparison above. Memory and the processor's work in the test programs stayed the same or went down a little against the third round.

A fifth round made the parts of the older controls replaceable, added sticky elements and a [showcase app](../crates/mara/examples/showcase/README.md) with nine pages. At rest and with constant changes the test programs need as many instructions as in the fourth round; scrolling and GIFs were not measured again.

## Built so far
CPU and GPU drawing (Direct3D 11 on Windows, Vulkan on Linux), text, layout, signals, input, animation, windows, a basic widget set, headless tests, live reload, and packaging. What works and what has never been tried: [STATE.md](STATE.md).

Direct3D 11 was chosen over wgpu on Windows after it measured much lower on memory. See
[probes/RESULTS.md](../probes/RESULTS.md).
