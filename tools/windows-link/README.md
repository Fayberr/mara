# Faster Windows rebuilds

Measured in December 2026 on a desktop PC with 16 threads, rustc 1.100.1, five one-line
rebuilds of a small debug app each, at low process priority:

| | median | fastest | slowest |
| --- | ---: | ---: | ---: |
| `link.exe` | 2.35 s | 2.19 s | 2.38 s |
| `rust-lld.exe` | 2.10 s | 1.87 s | 2.24 s |
| `dynamic` with `link.exe` | 2.14 s | 1.83 s | 2.26 s |

The gain is about a tenth, so new apps keep `link.exe` and have the other setting as a comment. In a
rebuild of 2.1 s with `rust-lld.exe`, linking is 0.4 s. A `cargo build` with nothing to do already
takes 0.7 s, and leaving out debug information changes nothing.

## The setting

The toolchain brings its own lld, `rust-lld.exe`, so nothing has to be installed. In
`.cargo/config.toml`:

```toml
[target.x86_64-pc-windows-msvc]
linker = "rust-lld.exe"

[target.aarch64-pc-windows-msvc]
linker = "rust-lld.exe"
```

- `rustc` finds `rust-lld.exe` in its own toolchain, and for MSVC targets passes the Visual
  Studio environment to whatever linker is set, so the Build Tools and Windows SDK are still
  needed and still found without a developer prompt. This is from reading `rustc`'s sources.
- `linker =` is better than `rustflags = ["-C", "linker=..."]`: a `RUSTFLAGS` variable replaces
  configured `rustflags` entirely, and the setting would be lost with them.
- It applies to release builds too. Cargo cannot choose a linker per profile, so compare the
  release program (start, size, resources, PDB) before making it the default.
- The environment variable `CARGO_TARGET_<TRIPLE>_LINKER` wins over the file, so tools that set
  it, `cargo-xwin` among them, are not affected.
- Changing the linker rebuilds everything once.

The `dynamic` feature needs no file at all, only `cargo run --features mara/dynamic` (see
[Build speed](../../docs/GUIDE.md#build-speed)). It builds on Windows; an app built with it has not been
started there yet.

## Measuring

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\windows-link\measure.ps1
```

It builds a small app three times in its own folder under `%TEMP%` (link.exe, rust-lld,
`dynamic`), then times five one-line rebuilds of each, prints median, fastest, slowest and the
linker version found in each program, and removes the folder. It starts no program, so it opens
no window and makes no sound, and needs no administrator rights. The first builds take several
minutes and may download crates.

A virus scanner reads every new program and can cost as much as the link. Leave it as it is, so
that the numbers are those a developer would see.
