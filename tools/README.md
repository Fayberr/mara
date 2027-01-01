# Mara development tools

## `tools/shot`

Runs a Linux GUI executable under `xvfb-run`, optionally drives pointer, wheel, and keyboard input through XTest (`libXtst.so.6`), and saves a PNG screenshot using only the Python standard library and `libX11.so.6`.

```sh
tools/shot path/to/example --out out.png
tools/shot path/to/counter --click 200,72 --out after.png
tools/shot path/to/gallery --scroll 540,410,12 --out scrolled.png
tools/shot path/to/editor --click 120,80 --type "hello" --out typed.png
```

Flags:
- `--wait <ms>`: delay after the window is mapped, before any input or capture (default `350`).
- `--settle <ms>`: delay after the last input action, before capture (default `200`).
- `--timeout <s>`: seconds to wait for a mapped window (default `10`).
- `--screen WxHxD`: Xvfb screen geometry (default `1280x960x24`).
- `--move x,y`, `--click x,y`, `--scroll x,y,steps`, `--type text`: repeatable input actions. Positive scroll steps scroll down, negative scroll up.
- `--no-xvfb`: run on the current `DISPLAY` instead of starting `xvfb-run`.

## `tools/compare`

Builds and measures the same counter window (480x320) across Mara, Iced, Slint, egui (`eframe`), and Tauri 2, each in its own crate with matching profiles and flags: build time and retired instructions, single-line incremental rebuilds, build directory size, crate count, binary size, and runtime private memory, 10 s idle CPU, and time to a mapped window.

```sh
tools/compare all mara iced egui egui-default tauri --work ~/.cache/mara-compare   # builds, runs, deletes each case's build folder
tools/compare run egui --keep --runs 7        # runtime only, requires a kept build
tools/compare report                          # prints the comparison table from results.json
```

- Runtime values sum across the app's entire process tree (Tauri runs its page in WebKit helper processes), with each process listed in `results.json` and the report. Runs are repeated `--runs` times (default 5) and reported as median and range.
- Each runtime run gets an isolated D-Bus session bus (`dbus-run-session`) so headless Linux environments do not stall waiting on desktop D-Bus services.
- Tauri requires system WebKitGTK (`libwebkit2gtk-4.1-dev`); the report lists its size alongside the binary. No Node or JS bundler is required.
- Load average is recorded with each step. Compare instruction counts rather than wall-clock seconds across runs with different system load.
- Use a work directory under `~/.cache` rather than `/tmp`.

## `tools/mem`

Reports private memory of a running window app grouped by memory mapping (`tools/mem path/to/app`). Pass `--tree` to sum across the app and all child processes, labeling each mapping as `process: mapping` to show how much memory comes from software OpenGL or Vulkan drivers (`libLLVM`, `libgallium`, `libvulkan_*`).
