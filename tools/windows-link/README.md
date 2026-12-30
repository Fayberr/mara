# Faster Windows rebuilds

Nothing here has been run on Windows yet. The scaffold's default stays as it is until
`measure.ps1` shows that a change is worth it.

## What a new app would contain

The toolchain brings its own lld, `rust-lld.exe`, so nothing has to be installed. In
`.cargo/config.toml`, instead of the commented `lld-link` lines:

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
[Build speed](../../docs/GUIDE.md#build-speed)). It has never been run on Windows.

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
