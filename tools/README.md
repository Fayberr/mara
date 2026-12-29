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

## `tools/windows-kit`

Builds release Windows executables (`bare`, `counter`, `gallery`) via `scripts/cargo xwin build --release --target x86_64-pc-windows-msvc` and assembles `$HOME/.cache/mara-win-kit` with:
- `bare.exe`, `counter.exe`, `gallery.exe`
- probe binaries and `run-windows.ps1` copied from `$HOME/.cache/mara-probe-kit`
- `run-all.ps1`

On Windows, run from PowerShell (no admin, no installs, no focus stealing):

```powershell
powershell -ExecutionPolicy Bypass -File .\run-all.ps1
```

`run-all.ps1` sets `MARA_NO_ACTIVATE=1` (so Mara shows windows via `SW_SHOWNOACTIVATE`) and `SetErrorMode` (no crash/error dialogs), then records Windows build, monitor DPI, GPU name, per-app memory, thread count, ms to first present, and 10 s idle CPU time. It drives `counter.exe` via `PostMessage` mouse events (without touching the user's cursor), saves `PrintWindow(PW_RENDERFULLCONTENT)` PNGs, and writes `results.json` plus `summary.txt` into one output folder.

## `tools/compare`

Builds and measures the same counter window (480x320) as Mara, Iced, Slint, egui (eframe), and Tauri 2, each in its own crate with the same profiles and flags: build times and work (instructions), rebuild after one changed line, build folder, packages, program size, and at runtime private memory, idle CPU over 10 s, and time to a mapped window.

```sh
tools/compare all mara iced egui egui-default tauri --work ~/.cache/mara-compare   # builds, runs, deletes each case's build folder
tools/compare run egui --keep --runs 7        # runtime only, needs a kept build
tools/compare report                          # the table from results.json
```

- Runtime values are the sum over the app's whole process tree (Tauri runs its page in WebKit helper processes), with each process listed in `results.json` and the report. They are repeated `--runs` times (default 5) and reported as median and range.
- Each runtime run gets its own private D-Bus session bus (`dbus-run-session`): on this host GTK waits 25 s for a service on the real bus, which would measure the host instead.
- Tauri needs WebKitGTK from the system (`libwebkit2gtk-4.1-dev`); the report states its size next to the binary. No Node, no bundler.
- Load average is stored with every step. Compare instruction counts, not seconds, between runs with different load.
- Use a work directory under `~/.cache`, not `/tmp`.

## `tools/mem`

Private memory of a running window app by mapping (`tools/mem path/to/app`). `--tree` counts the app and all processes it started, naming every mapping `process: mapping`, which also shows how much of a number comes from software OpenGL or Vulkan (`libLLVM`, `libgallium`, `libvulkan_*`).
