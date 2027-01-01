# Roadmap

The [vision](VISION.md) says where Mara is going. This page is about how it gets there. Every number here was measured with the tools in this repository, and a step is only finished once its result has been looked at on a real screen.

## Next steps
In this order. Large steps start with a written plan.

1. **The web as the baseline** (in progress, 312 of 331 items work). [VISUALS.md](VISUALS.md) lists everything a web page can show, and therefore everything Tauri can show, and marks each item as "works", "missing" or "not tested". It is a checklist, not a plan to rebuild a browser: a few building blocks that combine freely should cover most of it. What is left are mostly small things, and a few large ones such as printing, vertical text and wide color.
2. **Custom effects** (built, feature `effects`). A small WGSL function for the background of an element, over the element or on what is behind it, with parameters that signals and transitions move, pictures as input, reloading while the program runs and a stand-in for machines without a graphics card. Finished ones for ripples, outlines, reliefs and more. Still to do: watch them in a window on a real card. An app cannot yet draw with the graphics device itself.
3. **Real 3D inside a window** (built, features `3d` and `gltf`). Scenes as elements with ordinary content around and on top of them: shapes, materials, lights, a soft shadow, clicks that tell which object was hit, a camera to turn by hand, models from glTF files with their movements, and labels and buttons that follow a place in the scene. Still to do: try model files on a real card, pictures of the surroundings, spot lights, and let an app draw with the graphics device itself. An optional part on the same device. Mara stays no game engine: no physics and no levels.
4. **Playing video files with sound** (planned), as an optional part that uses what Windows and Linux bring along.
5. **Windows that are not normal apps** (built, not finished). Overlays, a taskbar, desktop widgets: windows that let clicks through, never take the keyboard, stay out of the taskbar, reserve a screen edge, sit behind other windows, or pick a monitor. See `crates/mara/examples/desk.rs`. Still to do: watch them on real desktops.

VR is not planned.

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

Mara alone, measured again on January 1, 2027 after everything below: 9.6 MB private memory, 33 ms from start to window (28 to 39 in 10 runs), a program of 8.0 MB, and 1207 billion instructions for a clean release build. The state of the night before, measured alternately with it: 9.3 MB, 33 ms, 7.8 MB and 1176 billion. Private memory depends on what the system has in its file cache (that same older state had shown 7.9 MB the day before), so only numbers taken side by side can be compared. The others were not measured again, so the table keeps the older numbers for all.

The goal is the best value in every row. In this table Mara leads on memory, start time, and clean debug builds. The lean egui setup needs less work for a rebuild and a release build, and it has the smaller program, build folder, and package list. Tauri ships the smallest program, because the browser engine comes from the system.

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

A sixth round closed gaps with the web: text styling and text in layouts, the canvas, animation control, calculated sizes, scrolling that rests on items, backgrounds, borders and ovals, masks, color filters and cutting modes, right to left, tables that fit their content, a time field and ranges of days. It also made heavy pages quicker to scroll on the processor (43 to 10 ms per frame in one demo, 21 to 8 in another) and has the graphics card move scrolled pixels instead of drawing them again. The two test programs became about 0.5 MB larger. At rest they need up to 1.8 percent more private memory, most of it program code, and no more work than before.

A seventh round, finished on January 1, 2027, added own effects, 3D scenes and models, ruby, text along a curve and other abilities of text, elements that turn into others, settings taken from the system, and corrections from the first run on a real Windows desktop. None of it is used by the two test programs: they became 0.16 MB larger, and at rest, scrolling and with constant changes they need the same work as before (within 0.3 percent). Plain text takes 0.45 percent more work to lay out than before this round.

## Built so far
CPU and GPU drawing (Direct3D 11 on Windows, Vulkan on Linux), text, layout, signals, input, animation, own effects, 3D scenes, windows, a widget set, headless tests, live reload, and packaging. What works and what has never been tried: [STATE.md](STATE.md).

Direct3D 11 was chosen over wgpu on Windows after it measured much lower on memory. See
[probes/RESULTS.md](../probes/RESULTS.md).
