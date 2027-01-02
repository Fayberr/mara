# Testing Mara apps

`mara-testing` mounts any Mara view headlessly with a fake clock, embedded OFL fonts from `assets/test-fonts` (never system fonts), automatic damage verification, and PNG snapshots.

## Quick start

```rust
use mara_reactive::Scope;
use mara_testing::{Role, TestApp, role_name};
use mara_ui::prelude::*;

fn counter(cx: Scope) -> Element {
    let count = cx.signal(0);
    column()
        .gap(12.0)
        .padding(24.0)
        .child(text_rx(move || format!("Count: {}", count.get())))
        .child(
            row()
                .role(Role::Button)
                .on_click(move || count.update(|n| *n += 1))
                .child("Add one"),
        )
}

let mut app = TestApp::builder().size(320.0, 160.0).build(counter);
app.click(role_name(Role::Button, "Add one"));
assert!(app.find("Count: 1").is_some());
app.assert_idle();
app.snapshot("counter");
```

## Queries

Pass a `&str` for an exact text match, or use the helpers from `mara_testing` (`mara_testing::query` also exports `text` so it does not collide with `mara_ui::prelude::text`):

- `Query::text("Save")` or `"Save"`: exact match on a text node's text.
- `text_contains("Sav")`: substring match on a text node's text.
- `role(Role::Button)` / `role_name(Role::Button, "Save")`: match accessibility
  role (name uses `aria_label` when set, otherwise descendant text).
- `test_id("save-btn")`: exact match on `test_id`.

Only visible nodes match. If a query finds zero or multiple elements, it panics with a readable tree dump showing role, `test_id`, name, value, text, rect, focus, hover, disabled, hidden, and scroll offsets. Ambiguous matches are marked with `>>> `. Call `app.tree()` at any time to inspect the same dump.

## Actions and assertions

- Pointer: `click`, `double_click`, `right_click`, `hover`, `move_to`,
  `click_at`, `drag(from, to)`, `scroll(query, delta)`. Positive `y` scrolls
  toward the top and negative `y` scrolls down (matching `WheelDelta::Pixels`).
- Touch: `tap(query)`, `long_press(query)`, `swipe(from, to, ms)`, which lifts the
  finger while it still moves. Single steps are below.
- Keyboard and text: `key("Ctrl+A")`, `type_text("hi")`, `paste("clip")`,
  `ime_preedit("kan", Some(0..3))`, `ime_commit("...")`.
- Time and window: `advance(ms)` steps frames at 60 Hz until idle or `ms`
  elapses. `settle()` runs the fake clock until idle or only wakeups more than
  5 s ahead remain (panicking with a summary after 600 frames or 10 s for
  endless animations or short repeating timers). `resize(w, h)` and
  `set_scale(s)` update the viewport.
- Assertions: `assert_idle()` checks `Wakeup::Idle`, no relayout, `Damage::None`,
  and identical scene and pixels on a second frame. `requests()` exposes all
  captured `HostRequest`s and `clipboard()` returns the last written text.

There is one fake clock, moved only by `advance(ms)`. `click()`,
`right_click()`, and `drag()` start a new gesture, so two calls in a row are two
single clicks. Use `double_click()` for a double click.

### Fingers one by one

`touch_down(finger, x, y)`, `touch_move` and `touch_up` with the same arguments move each finger by itself. The number tells the fingers apart, so two of them pinch:

```rust
app.touch_down(0, 100.0, 100.0);
app.touch_down(1, 140.0, 100.0);
app.touch_move(1, 180.0, 100.0);
app.touch_up(1, 180.0, 100.0);
app.touch_up(0, 100.0, 100.0);
```

`touch_cancel(finger, x, y)` simulates the system canceling a touch, such as a resting palm. Time stands still between calls. Use `advance(ms)` for a hold.

### Reading pixels

`app.render()` draws the current frame and returns its `Pixels`. `rgb_at(x, y)` gives three bytes, `rgba_at(x, y)` four, with the color already multiplied by the alpha:

```rust
let button = app.find(role_name(Role::Button, "Save")).expect("button");
let at = app.ui().bounds(button).expect("placed");
let scale = 1.25;
let (x, y) = ((at.x + 6.0) * scale, (at.y + 6.0) * scale);
assert_eq!(app.render().rgb_at(x as u32, y as u32), [0x0f, 0x76, 0x6e]);
```

`bounds` is in logical pixels and `rgb_at` is in physical pixels, so multiply by the test scale. Sample flat areas, and call `settle()` first if a transition is active. Coordinates outside the image panic.

## Damage verification

Every rendered frame is rendered twice: once through `DamageTracker` and once from scratch with `Damage::Full`. Any pixel difference panics loudly with the frame index, damage rects, and first mismatching coordinate. Call `.verify_damage(false)` on the builder or `app.verify_damage(false)` to disable it for slow stress runs.

## Snapshots

`app.snapshot("name")` compares the CPU render against `tests/snapshots/<name>.png` with a default per-channel tolerance of 2. On failure it writes `<name>.actual.png` and `<name>.diff.png` next to it. Run with `MARA_UPDATE_SNAPSHOTS=1` to create or update reference images.

## Visual lint

`app.lint()` inspects the rendered frame and layout tree for common polish issues: uneven sibling gaps (1 to 3 px difference), misaligned text baselines in a row, overlapping or touching interactive siblings, clipped text, text contrast below 4.5:1 and meaningful icon or control border contrast below 3.0:1 (sampled against the real pixels behind each element), edges or baselines off the physical pixel grid at rest, click targets under 24x24 px, and short single orphan words on the last line of short multi-line text.

Each finding names the element (`test_id`, role, text, bounds, tree path), the measured numbers, and a suggested fix. Explicit allowances keep their reason:

```rust
use mara_testing::{LintRule, TestApp, test_id};

let report = app
    .lint_builder()
    .allow(LintRule::SmallClickTarget, test_id("badge"), "decorative secondary trigger")
    .run();
assert!(report.is_clean(), "{report}");
```

## Headless app CLI (`mara-headless`)

Enable the optional `headless` feature on `mara` to drive any full `App` (including `use_window()`, custom title bars, and `open_window()`) without opening a window or initializing a display server. Default builds do not compile `mara-headless` or `png`.

```sh
cargo run -p mara --features headless --example counter -- \
  --snap out.png --tree tree.json --lint --test-fonts --settle
```

For software Vulkan parity checking against the CPU renderer, also enable `gpu` and pass `--backend gpu-sw --verify-gpu`.

Common flags:

- Snapshots and trees: `--snap <path.png>` (alias `--headless-render`),
  `--tree <path|->`, `--tree-format <json|text>`, `--desktop-bg <#rrggbb>`.
- Quality checks: `--lint`, `--lint-json <path|->`,
  `--verify-damage` / `--no-verify-damage`, `--verify-gpu`,
  `--gpu-tolerance <u8>`.
- Scenes and viewport: `--scene <name>` (registered via `App::scene`, always
  available without `#[cfg]`), `--list-scenes`, `--list-windows`, `--window`,
  `--size <WxH>`, `--scale <f32>`, `--color-scheme <light|dark>`,
  `--reduced-motion`, `--test-fonts`, `--backend <cpu|gpu|gpu-sw>`.
- Scripts and timing: `--script <path.json>`, `--at <secs>`, `--frames <N>`,
  `--fps <N>`, `--settle`, `--until-idle <secs>`, `--max-duration <secs>`.
- Filmstrips, video, and telemetry: `--strip <path.png>`, `--every <N>`,
  `--crop <test_id>`, `--video <path.mp4|.webm>` (pipes raw RGBA to `ffmpeg`),
  `--video-fps <N>`, `--seekable`, `--clip-out <path.json>`, `--pointer`,
  `--keys`, `--trace <path.jsonl>`.
- Interactive loops: `--headless-daemon` (JSONL stdin/stdout),
  `--control <path.json>` (atomic JSON command file),
  `--snap-on-patch <path.png>` (updates PNG and `.tree.json` on dev reloads).

Pass `--headless-help` for the full flag list. Set `MARA_HEADLESS_DISABLE=1` to bypass CLI interception.

## Manual desktop checklist

Some OS integrations (window snapping, native notifications, custom cursors, and multi-monitor behavior) require visual verification on a live desktop. `crates/mara/examples/desktop_check` is an interactive 12-step checklist covering title bars, fullscreen, always-on-top windows, file dialogs, notifications, WebView2, system settings, cursors, screen color picking, 3D rendering, animation, and multi-monitor support (primarily targeting Windows).

```sh
cargo build --release -p mara --features desktop,webview,3d,gpu --example desktop_check
# Cross-compile for Windows from Linux with cargo-xwin:
cargo xwin build --release -p mara --features desktop,webview,3d,gpu \
  --example desktop_check --target x86_64-pc-windows-msvc
```

Pass `--steps 1,2,5` to run specific steps. Results are saved locally to `mara-check-result.txt` beside the binary (previous runs are preserved as `mara-check-result-earlier-N.txt`). Run it interactively on a desktop because it opens real windows, dialogs, and notifications. Its unit tests (`cargo test -p mara --features desktop,webview,3d,gpu --example desktop_check`) run headlessly.

## Linux GStreamer video tests

`mara-video`'s Linux backend loads GStreamer at run time through `dlopen`. On a machine without system GStreamer packages, unpack the distro packages into a local directory without `sudo`:

```sh
mkdir -p gst/debs gst/root && cd gst/debs
apt-get download gstreamer1.0-tools gstreamer1.0-plugins-base \
  gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly \
  gstreamer1.0-libav libgstreamer1.0-0 libgstreamer-plugins-base1.0-0 \
  libgstreamer-plugins-good1.0-0 libgstreamer-plugins-bad1.0-0 liborc-0.4-0t64
for deb in *.deb; do dpkg-deb -x "$deb" ../root; done
```

Generate the test clips with `ffmpeg` (`--bench` adds the 1080p30 clip for measurements):

```sh
scripts/make-video-test-media "$PWD/media"
```

Then run the integration test. `MARA_VIDEO_TEST_MEDIA` names the directory with the clips. Without it or without GStreamer the tests skip, and `MARA_VIDEO_REQUIRE_GST=1` makes them fail instead. `MARA_VIDEO_AUDIO_SINK=fakesink` keeps sound away from every device. The variable also takes a pipeline description such as `"volume ! fakesink sync=true"`.

```sh
ARCH=$(dpkg-architecture -qDEB_HOST_MULTIARCH)
ROOT="$PWD/gst/root"
LD_LIBRARY_PATH="$ROOT/usr/lib/$ARCH" \
GST_PLUGIN_PATH="$ROOT/usr/lib/$ARCH/gstreamer-1.0" \
GST_PLUGIN_SCANNER="$ROOT/usr/lib/$ARCH/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner" \
GST_REGISTRY="$PWD/gst/registry.bin" \
MARA_VIDEO_AUDIO_SINK=fakesink \
MARA_VIDEO_REQUIRE_GST=1 \
MARA_VIDEO_TEST_MEDIA="$PWD/media" \
cargo test -p mara-video --test gst_linux -- --test-threads=1
```

Every test runs in a child process of its own, because strict license mode, the sink and the leak tracer hold for a whole process. Tests that check times and processor use need a machine that is not busy. `MARA_VIDEO_TEST_ROUNDS` sets how many times the leak test opens and closes a clip.

## Windows Media Foundation video tests

Generate the clips on a machine with FFmpeg. `--bench` adds those for the measurements.

```sh
scripts/make-video-test-media "$PWD/media" --bench
```

The tests open no window and make no sound. By default they use no sound device. `MARA_VIDEO_AUDIO_SINK=silent` opens the real one at volume 0 and writes silence.

```powershell
$env:MARA_VIDEO_TEST_MEDIA = "$PWD\media"
$env:MARA_VIDEO_REQUIRE_MF = '1'
$env:MARA_VIDEO_AUDIO_SINK = 'silent'
cargo test -p mara-video --lib --test mf_windows -- --nocapture
```

Each case runs in a process of its own. The HTTP cases use a server on 127.0.0.1. `MARA_VIDEO_REQUIRE_SHARED=1` demands pictures as D3D11 textures, and `MARA_VIDEO_WINDOWS_DECODE=software` decodes without the graphics card. `installed_formats` lists what the machine can play. `-- --ignored sound_clock` plays a minute on the sound device at volume 0 and measures its clock against that of the system. The unit tests in `worker_tests.rs` simulate the loss of the sound device and of the graphics device.

### Check on another PC

`mf_windows_check` runs all of this on a PC without Rust, and ends by itself within three minutes. Build it with a static C runtime:

```sh
RUSTFLAGS='-C target-feature=+crt-static' \
scripts/cargo xwin build --release -p mara-video --example mf_windows_check \
  --target x86_64-pc-windows-msvc
```

Copy the program and the `media` directory to the PC and run:

```powershell
$p = Start-Process .\mf_windows_check.exe -ArgumentList 'media','mara-video-result.txt' -Wait -PassThru
Get-Content .\mara-video-result.txt
$p.ExitCode
```

It also compares the pictures of both renderers, measures the processor time of a 1080p30 clip, and opens and closes a clip 1,000 times (`MARA_VIDEO_TEST_ROUNDS` changes the number). The exit code is not zero when a part fails or runs out of time.

- Processor time is a share of one logical core and includes drawing into a 680×460 target without a window. Windows can count zero in a short run with little load, so the result also has processor cycles.
- The distance to the sound is measured when the worker delivers a picture. The screen and the speakers come after that.
- Private memory rises by about 2 MiB per 1,000 rounds on the graphics card. Opening and closing the same clip with bare Media Foundation calls rises at least as fast.
- `llvm-readobj --coff-imports mf_windows_check.exe` must not list `mfplat.dll`, `mfreadwrite.dll`, `mf.dll` or `mfmediaengine.dll`.

### What ran on a real PC

Windows 11, Ryzen 7 5700X3D, RTX 3080 Ti, with HEVC, VP9 and AV1 decoders installed. Not tried: Windows 10, Windows N, Intel and AMD graphics, a PC with two graphics cards, a window on a screen, audible sound, a sound device that is unplugged and a graphics driver that restarts while a clip plays.
