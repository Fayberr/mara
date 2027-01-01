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
  elapses; `settle()` runs the fake clock until idle or only wakeups more than
  5 s ahead remain (panicking with a summary after 600 frames or 10 s for
  endless animations or short repeating timers); `resize(w, h)` and
  `set_scale(s)` update the viewport.
- Assertions: `assert_idle()` checks `Wakeup::Idle`, no relayout, `Damage::None`,
  and identical scene and pixels on a second frame. `requests()` exposes all
  captured `HostRequest`s and `clipboard()` returns the last written text.

Note: there is one fake clock, moved only by `advance(ms)`. `click()`,
`right_click()` and `drag()` start a new gesture, so two calls in a row are two
single clicks; use `double_click()` for a double click.

### Fingers one by one

`touch_down(finger, x, y)`, `touch_move` and `touch_up` with the same arguments move each finger by itself. The number tells the fingers apart, so two of them pinch:

```rust
app.touch_down(0, 100.0, 100.0);
app.touch_down(1, 140.0, 100.0);
app.touch_move(1, 180.0, 100.0);
app.touch_up(1, 180.0, 100.0);
app.touch_up(0, 100.0, 100.0);
```

`touch_cancel(finger, x, y)` is the system taking a finger away, as it does for a resting palm. Nothing may be clicked then, which is worth a test for everything that starts on press. Time stands still between the calls; use `advance(ms)` for a hold.

### Reading pixels

`app.render()` draws the current frame and returns its `Pixels`. `rgb_at(x, y)` gives three bytes, `rgba_at(x, y)` four, with the color already multiplied by the alpha:

```rust
let button = app.find(role_name(Role::Button, "Save")).expect("button");
let at = app.ui().bounds(button).expect("placed");
let scale = 1.25;
let (x, y) = ((at.x + 6.0) * scale, (at.y + 6.0) * scale);
assert_eq!(app.render().rgb_at(x as u32, y as u32), [0x0f, 0x76, 0x6e]);
```

`bounds` is in logical pixels and `rgb_at` in those of the picture, so multiply by the scale the test uses. Read flat areas, not edges or letters, and call `settle()` first if something fades. A place outside the picture panics.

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

## On a real desktop

Some things only a person in front of a screen can judge: whether a window snaps, a notification shows, or the pointer looks right. `crates/mara/examples/desktop_check` is a program that leads through twelve of them: title bar, full screen, a small window on top, file dialogs, notification and badge, a web page, settings of the system, pointers, picking a color, a 3D lamp, movement and a second screen. Each step says what to do and what should be seen, takes an answer, and notes what the program measures by itself. It is made for Windows; on Linux it starts, but measures little.

```sh
scripts/cargo build --release -p mara --features desktop,webview,3d,gpu --example desktop_check
# for Windows, from Linux, with cargo-xwin:
scripts/cargo xwin build --release -p mara --features desktop,webview,3d,gpu \
  --example desktop_check --target x86_64-pc-windows-msvc
```

The program is `desktop_check` or `desktop_check.exe` under `examples` in the build folder. It is one file that can be copied to another computer and started there. `desktop_check --steps 1,2,5` asks only for those steps. Set `MARA_COMMIT` while building to have the commit in the result.

The answers go into `mara-check-result.txt` beside the program, or into the temporary folder if that place cannot be written. The file of an earlier run is kept as `mara-check-result-earlier-1.txt` and so on. Nothing is sent. If a step ends the program, it starts again at the same step and notes that.

It opens windows, dialogs and notifications, so run it only on a desktop whose user wants that, never as part of the tests. Its own tests (`scripts/cargo test -p mara --features desktop,webview,3d,gpu --example desktop_check`) run without a window.
