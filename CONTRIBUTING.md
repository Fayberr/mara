# Contributing to Mara

Mara is licensed under the [Apache License, Version 2.0](LICENSE) (see [NOTICE](NOTICE)). Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Mara by you shall be licensed under Apache-2.0, without any additional terms or conditions.

Before making changes, read [docs/VISION.md](docs/VISION.md) for the project's direction and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the contracts between crates.

## Building and testing

Use standard Cargo commands to build and test:

```sh
cargo build
cargo test
```

To run the full workspace verification gate (formatting, Clippy lints, Windows cross-compilation check, and tests across all crates), you can also use the included check script:

```sh
scripts/check                 # full workspace
scripts/check mara-ui         # specific crate(s)
```

On Linux, running the full `scripts/check` suite requires a few optional tools:

- [cargo-xwin](https://github.com/rust-cross/cargo-xwin) for cross-checking Windows-specific code from Linux
- `xvfb` for window and popup integration tests running on a headless X server
- a Vulkan driver for GPU tests (on machines without a hardware GPU, Mesa's software driver such as `mesa-vulkan-drivers` works)

## What makes a good change

- It lets Mara render something new, fixes a bug, or makes the framework lighter or faster. For larger changes or new directions, open an issue or discussion first.
- It keeps the architecture open to future visual capabilities rather than hard-coding ceilings. Known gaps are tracked in [docs/STATE.md](docs/STATE.md).
- It is general-purpose rather than tailored to a single example app. Examples under `crates/mara/examples` are demos and test harnesses.
- It is written from first principles, crate documentation, and public specifications. Do not copy code from other projects.

## Rules

- **Permissive dependencies only:** no GPL, LGPL, or AGPL dependencies. MIT, Apache-2.0, BSD, Zlib, ISC, FTL, and Unicode licenses are acceptable. Any new dependency added to `[workspace.dependencies]` should include a brief rationale in the commit message.
- **No custom cryptography:** use audited crates, and keep them behind the Cargo feature that requires them.
- **Stable crate contracts:** keep public types shared across workspace crates stable. When a contract must change, make the smallest additive change possible and note it clearly.
- **Clean commits:** commit in small, focused steps with clear messages.

## Code quality

- Correct first, then concise. Avoid speculative abstractions, leftover `todo!()`, or stub implementations that return fabricated values.
- Never use `unwrap()` on input that a user, file, font, or operating system can influence.
- Every `unsafe` block must have a `// SAFETY:` comment explaining why its invariants hold.
- Comments explain *why*, not *what*. Public items should have concise doc comments, with examples where helpful.
- Keep source files reasonably sized (roughly under 700 lines) and split by topic when they grow.
- Tests should verify real behavior and fail if the feature regresses. Rendering tests should verify rendered pixels.

## Visual quality

Small visual defects stand out immediately. Before considering any visible change done, inspect rendered output enlarged (at least 3x, and edges at 8x), in both light and dark themes, at 1.0 and 1.25 scale, and across rest, hover, pressed, focused, and disabled states:

- **Edges:** no stair-stepping, no background fringe leaking through, and no gaps between touching shapes.
- **Spacing:** equal items have equal gaps measured in pixels; nothing touches unintentionally.
- **Alignment:** text in a row shares a baseline even across font sizes; icons sit on the optical center of adjacent text.
- **Icons:** consistent style, stroke width, and size within a view.
- **Text:** no clipped glyphs, no awkward single-word orphans on short labels, and tabular numerals for aligned numbers.
- **Contrast:** at least 4.5:1 for text and 3:1 for meaningful icons and borders in both light and dark themes.
- **Motion:** no 1 px jumps at animation start or end, and no flicker.

Fix framework rendering issues in the framework rather than working around them in examples.

[docs/VISUALS.md](docs/VISUALS.md) tracks visual parity against Chromium. The comparison tool in [crates/mara-visuals](crates/mara-visuals/README.md) renders the same view in Mara and Chromium and diffs the pixels.

## Pull request descriptions

Describe what works, what is still incomplete, any crate-contract changes, benchmark numbers along with the exact command used to measure them, and any open questions.
