# Mara visual comparisons

Each case pairs a small view with an equivalent HTML fragment. Define it in `src/cases/<group>.rs`, add it to that group's `CASES` slice, and give it a lowercase, hyphenated id that you also cite in `docs/VISUALS.md`.

```rust
use crate::{Case, case};
use mara_ui::prelude::*;

pub const CASES: &[Case] = &[case(
    "small-square",
    |_| column().child(row().size(24.0).bg(Color::BLACK)),
    r#"<div style="width:24px;height:24px;background:black"></div>"#,
)];
```

Cases render in a 240 by 160 logical pixel viewport at scale 1 by default. Use `.size(w, h)` and `.scale(1.25)` when a case needs different dimensions or scaling. Use `.text()` for images that contain text, `.prepare(fn)` to set up input or fake time, and `.animation()` for a frame captured while motion is in progress. When no browser equivalent exists, mark the case with `.own("reason")` and keep the Mara snapshot. Any `.loosen(limits, "reason")` should include a concrete explanation of the rendering difference.

The wrapper supplies a white canvas, black 14px Inter text, all five `mara-testing` fonts, and border-box sizing. Inter is configured with a fixed optical size. For local images, generate them under `assets/` and reference them from HTML as `assets/image.png`.

Run these commands from the repository root to refresh references and check results:

```sh
cargo run -p mara-visuals -- refs small-square
cargo run -p mara-visuals -- check small-square
cargo run -p mara-visuals -- sheet --out /tmp/mara-sheets
cargo test -p mara-visuals
cargo test -p mara-visuals --features gpu --test gpu -- --nocapture
```

You can also run `scripts/check mara-visuals` for the full crate gate.

Filters match substrings. With no filter, `refs` fills in missing or outdated references. Pass a filter to force a refresh after changing an asset or the browser. Set `MARA_VISUALS_BROWSER` to an absolute path for a Chromium headless shell, or use the newest shell under `~/.cache/ms-playwright`. Commit the PNGs and `refs/html-hashes.txt` together; the check and sheet commands read these files.

An off pixel is any pixel with a channel more than 32 levels away. Mean is the average absolute channel delta in byte levels. Mara snapshots tolerate at most two levels per channel. Sheets default to nearest-neighbor 3x zoom, six cases per page, and reduce zoom to fit 2200 px. Use `--zoom` and `--per-page` to adjust those defaults. Difference brightness is the largest channel delta amplified 8x.

The GPU test defaults to the software adapter, which requires a software Vulkan driver on Linux. Failed tests print the directory that contains their PNGs.

1. Cross-compile with `cargo xwin test -p mara-visuals --features gpu --test gpu --target x86_64-pc-windows-msvc --no-run`.
2. Copy the printed `gpu-*.exe` and the `crates/mara-visuals/assets` folder to the Windows test directory.
3. In PowerShell, set `$env:MARA_VISUALS_ROOT = (Get-Location).Path` from that directory.
4. Set `$env:MARA_GPU_ADAPTER = 'hardware'` or `'software'` and optionally `$env:MARA_VISUALS_ONLY = 'borders'` to select case IDs by substring.
5. Run `.\gpu-<hash>.exe gpu_matches_cpu --exact --nocapture`. Omit `gpu_matches_cpu --exact` to run the full GPU test binary.

The 3D tests run the same way: cross-compile with `cargo xwin test -p mara-gpu -p mara-3d --features mara-gpu/3d --test space --test scene --target x86_64-pc-windows-msvc --no-run`, copy both programs and `crates/mara-3d/tests/pictures`, and set `$env:MARA_3D_PICTURES` to the full path of that folder besides `$env:MARA_GPU_ADAPTER`. A picture that differs is written to `mara-3d-failures` in the temporary folder, and the test prints its path. Set `$env:MARA_3D_GO_ON = '1'` and run with `--nocapture` to see every difference in one run: differing pictures are then only reported, not failed, and all drawn pictures are saved to `mara-3d-drawn`.
