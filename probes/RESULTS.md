# Renderer probe results

Small standalone programs we used to decide how Mara should draw, before the renderers were written. The main question: should Windows use wgpu, or plain Direct3D 11? We set the rule in advance: take Direct3D 11 only if it saves at least 40 MB of private memory.

Host (Linux): `aarch64-unknown-linux-gnu`, 4 CPUs, `rustc 1.100.1 (20ddd0171 2026-11-25)`, `CARGO_BUILD_JOBS=3` (via `scripts/cargo`).
Display: `xvfb-run -a -s "-screen 0 1280x800x24"`.
Vulkan ICD: `/usr/share/vulkan/icd.d/lvp_icd.json` (Mesa lavapipe / `llvmpipe (LLVM 20.1.2, 128 bits)`).

## Important caveat

On this Linux box, `probe-wgpu-vulkan` runs on the **Mesa lavapipe software Vulkan driver** (`llvmpipe`).
Its memory footprint, thread count, startup latency, and frame times are **software Vulkan and NOT representative** of a hardware GPU driver.
The decision therefore rests on the Windows runs on real hardware further down.

## Commands

Run the Linux probes:

```sh
probes/run-linux.sh
```

Individual Linux runs:

```sh
xvfb-run -a -s "-screen 0 1280x800x24" \
  "$HOME/.cache/mara-probe-target/release/probe-cpu" --frames 300 --idle-secs 5

VK_ICD_FILENAMES="/usr/share/vulkan/icd.d/lvp_icd.json" \
xvfb-run -a -s "-screen 0 1280x800x24" \
  "$HOME/.cache/mara-probe-target/release/probe-wgpu" --frames 300 --idle-secs 5

"$HOME/.cache/mara-probe-target/release/probe-text" \
  --out-dir probes/out/probe-text-out
```

`--no-anim` sanity check:

```sh
xvfb-run -a -s "-screen 0 1280x800x24" \
  "$HOME/.cache/mara-probe-target/release/probe-cpu" --no-anim --idle-secs 1
```

Clean release build timing (run per probe with a fresh temp target dir, never touching `$HOME/.cache/mara-target`):

```sh
CARGO_TARGET_DIR="$HOME/.cache/mara-probe-clean/<name>" \
  scripts/cargo build --release --manifest-path probes/Cargo.toml <package/features>
```

Windows cross-build kit command:

```sh
CARGO_TARGET_DIR="$HOME/.cache/mara-probe-target" \
  cargo xwin build --release --target x86_64-pc-windows-msvc \
  --manifest-path probes/Cargo.toml -p probe-cpu -p probe-d3d11 -p probe-text

CARGO_TARGET_DIR="$HOME/.cache/mara-probe-target" \
  cargo xwin build --release --target x86_64-pc-windows-msvc \
  --manifest-path probes/Cargo.toml -p probe-wgpu --no-default-features --features dx12

CARGO_TARGET_DIR="$HOME/.cache/mara-probe-target" \
  cargo xwin build --release --target x86_64-pc-windows-msvc \
  --manifest-path probes/Cargo.toml -p probe-wgpu --no-default-features --features vulkan
```

Kit collected in `$HOME/.cache/mara-probe-kit/` (exes + `run-windows.ps1`).

## Linux Results

One run per probe at 1280x800: 300 animated frames, then 5 s idle.
Memory comes from `/proc/self/smaps_rollup` (`Private_Clean + Private_Dirty`, `Rss`) and `/proc/self/status` (`VmHWM`, `Threads`). CPU time comes from `/proc/self/stat` (`utime + stime`).

| Probe | Private | Working Set | Peak WS | First Pixel | Avg Frame | p99 Frame | Idle CPU (5 s) | Threads | Adapter |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `probe-cpu` | 5.79 MB | 12.59 MB | 12.59 MB | 75.13 ms | 41.62 ms | 65.96 ms | 0.00 ms | 1 | software (softbuffer) |
| `probe-cpu --no-anim` (1 s idle) | 5.79 MB | 12.59 MB | 12.59 MB | 85.81 ms | 0.00 ms | 0.00 ms | 0.00 ms | 1 | software (softbuffer) |
| `probe-wgpu-vulkan` (**software Vulkan / lavapipe, NOT representative**) | 66.09 MB | 105.30 MB | 112.09 MB | 664.05 ms | 337.61 ms | 502.62 ms | 10.00 ms | 13 | llvmpipe (LLVM 20.1.2, 128 bits) (Cpu/Vulkan) |
| `probe-text` (no window, 20 PNGs) | 2.25 MB | 3.91 MB | 4.57 MB | n/a | n/a | n/a | n/a | 1 | LiberationSans-Regular.ttf |

Notes:
- An earlier run of `probe-wgpu-vulkan` (before the final `cargo fmt`/rebuild pass) measured 76.86 MB private, 120.18 MB WS, 121.91 MB peak WS, 898.25 ms first pixel, 214.34 ms avg, 306.09 ms p99, 0.00 ms idle CPU, 13 threads; lavapipe variance across runs is high on this shared VM.
- `probe-cpu` renders the 3 blurred blobs at 1/4 resolution (320x200) with 3 separable box blur passes, bilinearly upscaled over the background gradient, plus 40 SDF anti-aliased rounded cards with a 1 px border highlight.
- `probe-wgpu-vulkan` runs a full-window 4-level downsample / 4-level upsample Dual-Kawase blur chain in WGSL before compositing the 40 rounded cards.
- `probe-text` rendered 20 PNGs (`12, 13, 14, 16, 24` px, `black_on_white` and `white_on_dark` `#1e1e22`, FreeType light hinting + LCD filter and skrifa/swash hinted grayscale). Visual inspection of 14 px and 24 px outputs confirmed crisp rendering with both backends.

### Raw JSON Lines (Linux)

```json
{"probe":"probe-cpu","platform":"linux","adapter":"software (softbuffer)","width":1280,"height":800,"frames":300,"no_anim":false,"idle_secs":5,"first_pixel_ms":75.129,"frame_avg_ms":41.615,"frame_p99_ms":65.962,"idle_cpu_ms":0.000,"private_bytes":6074368,"working_set_bytes":13201408,"peak_working_set_bytes":13201408,"thread_count":1}
{"probe":"probe-wgpu-vulkan","platform":"linux","adapter":"llvmpipe (LLVM 20.1.2, 128 bits) (Cpu/Vulkan)","width":1280,"height":800,"frames":300,"no_anim":false,"idle_secs":5,"first_pixel_ms":664.048,"frame_avg_ms":337.605,"frame_p99_ms":502.622,"idle_cpu_ms":10.000,"private_bytes":69300224,"working_set_bytes":110419968,"peak_working_set_bytes":117534720,"thread_count":13,"notes":"software_vulkan_lavapipe_not_representative"}
{"probe":"probe-text","platform":"linux","font":"/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf","backends":"freetype_light_lcd,skrifa_swash_hinted","sizes":"12,13,14,16,24","files_written":20,"out_dir":"probes/out/probe-text-out","private_bytes":2359296,"working_set_bytes":4100096,"peak_working_set_bytes":4788224,"thread_count":1}
```

## Clean Release Build Times (Linux host, `CARGO_BUILD_JOBS=3`)

| Probe | Clean Release Build | Linux Binary Size | Windows Binary Size (`x86_64-pc-windows-msvc`) |
| --- | ---: | ---: | ---: |
| `probe-cpu` | 158.18 s | 2.6 MB | 505 KB |
| `probe-text` | 88.36 s | 1.3 MB | 292 KB |
| `probe-wgpu` (`vulkan`) | 232.43 s | 6.1 MB | 4.3 MB |
| `probe-wgpu` (`dx12`) | not timed separately | Windows-only | 4.0 MB |
| `probe-d3d11` | not timed separately | stub only | 211 KB |

## Windows Results

Host: Windows 11 26H2 (26300.10251), RTX 3080 Ti, 16 threads, 100% scale, 2026-12-26. Command: `run-all.ps1`, 3 runs each,
1280x800, 300 frames, on a hidden desktop. Median values. A hidden desktop may cost less than a visible window.

| Probe | Private MB | Working set MB | First pixel ms | Avg frame ms | Threads |
| --- | ---: | ---: | ---: | ---: | ---: |
| `probe-cpu` | 7.9 | 18.8 | 47.7 | 30.2 | 8 |
| `probe-d3d11` | 68.5 | 44.4 | 359 | 6.1 | 25 |
| `probe-d3d11 --single-thread` | 65.6 | 42.0 | 335 | 6.1 | 13 |
| `probe-wgpu-vulkan` (default memory hints) | 226 | 72.8 | 283 | 6.0 | 18 |
| `probe-wgpu-dx12` (default memory hints) | 330 | 163 | 540 | 6.0 | 19 |

Idle CPU over 10 s was 0 or one 15.6 ms timer tick for all of them. Frame times of the GPU probes are display paced, not GPU cost.

### Second run, fair settings

Same machine, 4 runs each, `run-windows.ps1 -Runs 4 -IdleSecs 3`. "usage" means `MemoryHints::MemoryUsage` with minimal limits. Means.

| Probe | Private MB | Working set MB | First pixel ms |
| --- | ---: | ---: | ---: |
| `probe-d3d11 --single-thread` | 66.6 | 42.3 | 380 |
| `probe-d3d11` | 69.6 | 45.5 | 346 |
| `probe-wgpu-vulkan` usage | 109.3 | 73.2 | 291 |
| `probe-wgpu-dx12` usage | 140.1 | 108.5 | 546 |
| `probe-wgpu-vulkan` performance | 224.9 | 72.7 | 285 |
| `probe-wgpu-dx12` performance | 298.7 | 163.2 | 513 |

**Result: Direct3D 11 on Windows.** It saves 74 MB private against wgpu on DX12 and 43 MB against wgpu on Vulkan (the
limit was 40 MB). The Vulkan margin is thin, but D3D11 also works on every Windows machine and has a software fallback (WARP).
Linux keeps wgpu on Vulkan. Measured on one NVIDIA card only; Intel and AMD drivers are not measured.

Mara itself on the same machine (release, CPU tier): `bare` 3.3 MB private, first present 14 ms; `counter` 3.7 MB, 67 ms;
`gallery` 9.5 MB, 118 ms; all 0 ms idle CPU over 10 s.
