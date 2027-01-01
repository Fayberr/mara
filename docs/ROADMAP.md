# Roadmap

The [vision](VISION.md) defines where Mara is going. This page outlines the major milestones and tracks benchmark comparisons against other toolkits.

## Milestones

In rough priority order:

1. **Web visual parity** (in progress, 312 of 331 items working). [VISUALS.md](VISUALS.md) tracks what a web page can render and marks each item as `works`, `missing`, or `not tested`. The goal is not to rebuild a browser, but to provide composable building blocks that cover the same visual range. Remaining large gaps include printing, vertical text, and wide-gamut/HDR color.
2. **Custom effects** (implemented behind the `effects` feature). Per-pixel WGSL shaders for element backgrounds, overlays, and backdrops, with signal-driven parameters, image inputs, live reload, CPU fallbacks, and built-in effects (ripple, dissolve, outlines, relief lighting, and more). Remaining work: live-window verification on hardware GPUs and an API for custom raw GPU drawing inside an element.
3. **3D scenes inside UI** (implemented behind the `3d` and `gltf` features). 3D scenes embedded as standard UI elements with materials, lighting, soft shadows, pointer picking, orbit camera, glTF 2.0 models with skeletal and morph-target animations, and 3D-pinned UI overlays. Remaining work: hardware GPU verification of glTF models, environment maps, spot lights, and custom raw GPU drawing. Mara remains a UI framework, not a game engine (no physics or level tools).
4. **Video playback with audio** (planned). Optional media playback built on native Windows and Linux codecs rather than bundling heavy decoders.
5. **Desktop and overlay windows** (implemented, verification in progress). Click-through regions, non-activating windows, taskbar hiding, screen-edge reservation, window layering, and explicit monitor placement (see `crates/mara/examples/desk.rs`). Remaining work: verification on real Windows and Linux desktop environments.

VR and AR are not planned.

Every milestone is tracked alongside memory, binary size, and build-cost checks so apps that do not opt into a feature pay nothing for it.

## Toolkit comparison

To keep performance honest, `tools/compare` builds and measures the same small counter window (480x320) across Mara, Iced, egui, and Tauri using matching build profiles on Linux. Memory and CPU are summed across all processes of each app. Bold marks the best value in each row.

| Metric | Mara | Iced 0.14 (CPU) | egui 0.38 (glow) | egui 0.38 (default, wgpu) | Tauri 2.13 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Private memory, small window | **8.7 MB** | 8.9 MB | 67.5 MB | 99.4 MB | 193.5 MB |
| Idle CPU over 10 s | 0 | 0 | 0 | 0 | 0 to 2 ticks |
| Start to window | **34 ms** | 183 ms | 86 ms | 186 ms | 208 ms (page still empty) |
| Release binary size | 7.2 MB | 7.3 MB | 6.5 MB | 15.1 MB | **4.8 MB** (+124 MB system WebKitGTK) |
| Rebuild after one changed line (M instructions) | 5485 | 11841 | **3930** | 9048 | 26046 |
| Clean debug build (B instructions) | **1683** | 2326 | 1705 | 3418 | 2827 |
| Clean release build (B instructions) | 1083 | 1168 | **932** | 1895 | 1163 |
| Build directory, debug + release | 1205 MB | 1404 MB | **1141 MB** | 2237 MB | 2010 MB |
| Crate count | 174 | 205 | **141** | 282 | 254 |

Subsequent Mara feature additions brought Mara's standalone counter measurements to ~9.6 MB private memory, 33 ms startup (28 to 39 ms across 10 runs), 8.0 MB release binary, and 1207 B clean-release instructions. The table above keeps the original side-by-side baseline where all five toolkits were measured together.

In that comparison, Mara leads on private memory, startup latency, and clean debug build work. The lean `egui (glow)` configuration leads on incremental rebuilds, clean release builds, binary size, build directory size, and crate count. Tauri produces the smallest standalone binary because WebKitGTK is loaded from the system.

### Methodology notes

- **Instruction counts instead of wall-clock seconds.** Build work is measured in retired CPU instructions so background load does not skew comparisons between toolkits.
- **Software graphics drivers.** The Linux benchmark environment had no hardware GPU, so egui and Tauri ran on software OpenGL/Vulkan drivers. Those drivers account for roughly 31 MB of `egui (glow)`'s 67.5 MB and 56 MB of `egui (wgpu)`'s 99.4 MB, so both use less memory on a machine with a hardware GPU. Mara and Iced used their CPU renderers. Hardware GPU comparisons have not been run yet.
- **Sampling.** Runtime memory and startup latency are medians of 7 runs.
- **Fair settings.** Improvements are not achieved by stripping features, text quality, or applying profile flags that the other toolkits do not receive.

To run the benchmark suite yourself:

```sh
tools/compare all mara iced egui egui-default tauri
```

## Built so far

CPU and GPU rendering (Direct3D 11 on Windows, Vulkan on Linux), text shaping and rasterization, layout, reactive signals, input, animation, custom effects, 3D scenes and glTF models, multi-window and desktop integration, widgets, headless testing, live reload, and packaging helpers. See [STATE.md](STATE.md) for the detailed capability status.
