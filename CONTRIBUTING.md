# Contributing to Mara

Mara is licensed under the [Apache License, Version 2.0](LICENSE) (see [NOTICE](NOTICE)). Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Mara by you shall be licensed under Apache-2.0, without any additional terms or conditions.

Start with [docs/VISION.md](docs/VISION.md), which says what Mara is for, and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), which describes the contracts between the crates.

## Building and checking

Build through `scripts/cargo` rather than calling `cargo` directly. Each git worktree gets its own build folder under `~/.cache/mara-targets/`, and only a limited number of heavy builds run at once, so waiting for a free slot is normal.

```sh
scripts/cargo build
scripts/check                 # format, lints and tests for the whole workspace
scripts/check mara-ui         # or only for the crates you touched
```

A change is ready when `scripts/check` passes.

On Linux the full check needs a few more things:

- [cargo-xwin](https://github.com/rust-cross/cargo-xwin), because the Windows code is checked from Linux too
- `xvfb`, for the window and popup tests, which run on a private X server
- a Vulkan driver for the GPU tests. Without a graphics card, Mesa's software driver (`mesa-vulkan-drivers`) is enough

## What makes a good change

- It lets Mara show something new, or makes it lighter or faster. For anything else, open a discussion first.
- It does not permanently rule out a kind of picture. Things Mara cannot do yet are listed in [docs/STATE.md](docs/STATE.md).
- It does not exist for the sake of one example program. The programs in `crates/mara/examples` are demos and test loads. In particular `messenger`, `chat`, `calls` and `vault` do not describe what Mara is for, so please do not extend them or derive missing features from them.
- It is designed from first principles, crate documentation and specifications. Do not copy code from other projects.

## Rules

- No GPL, LGPL or AGPL dependencies. MIT, Apache-2.0, BSD, Zlib, ISC, FTL and Unicode are fine. A dependency that is not yet in `[workspace.dependencies]` needs a one-line reason in the commit message.
- No home-made cryptography. Use audited crates, and only behind the feature that needs them.
- Keep contract types between crates stable. If one has to change, make the smallest additive change and say so.
- Commit in small steps with plain messages.

## Code style

- Correct first, then small. No speculative abstractions, no `todo!()` left behind, no stub that returns a made-up value. If something is not implemented, say so.
- No `unwrap()` on anything a user, a file, a font or the operating system can influence.
- Every `unsafe` block has a `// SAFETY:` comment that says why it holds.
- Comments explain why, not what. Public items have a short doc comment, with an example where it helps.
- Files stay under about 700 lines. Split them by topic.
- No em-dashes, neither in code nor in documentation or user interface text.
- Tests check behavior and would fail if the feature broke. Rendering tests check real pixels.

## Visual quality

People notice small flaws, so anything visible is only finished once you have looked at it enlarged (at least 3x, edges at 8x), in light and dark, at scale 1.0 and 1.25, and at rest, hovered, pressed, focused and disabled.

- **Edges:** no stair steps, no fringe in a color that belongs underneath, no gap between shapes that should touch.
- **Spacing:** equal things have equal gaps. Measure in pixels instead of guessing. Nothing touches by accident.
- **Alignment:** texts in one row share a baseline, also at different sizes. Icons sit on the optical center of their text.
- **Icons:** one view uses one style, stroke width and size.
- **Text:** no clipped letters, no single word left on the last line of a short text, tabular digits for numbers in columns.
- **Contrast:** 4.5:1 for text and 3:1 for icons and borders that carry meaning, in both themes.
- **Motion:** nothing jumps by a pixel at the start or end, and nothing flickers.

A flaw caused by the framework is fixed in the framework, not worked around in an example.

[docs/VISUALS.md](docs/VISUALS.md) tracks what Mara can and cannot draw compared with a browser. The tool behind it, [mara-visuals](crates/mara-visuals/README.md), renders the same picture with Mara and with Chromium and compares the two.

## Reporting what you did

In the description of a change, say what works, what does not, any contract changes, measured numbers together with the command that produced them, and open doubts. An honest "this part is not done" is more useful than a green summary.
