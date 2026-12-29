#!/usr/bin/env bash
# Cross-compiles release Windows binaries of bare, counter, gallery, widgets, and frameless,
# plus updated probe-wgpu binaries, then assembles $HOME/.cache/mara-win-kit with run-all.ps1.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO_ROOT="$(cd "$REPO_ROOT/.." && pwd)"
cd "$REPO_ROOT"

WORKTREE_NAME="$(basename "$REPO_ROOT")"
KIT_DIR="${MARA_WIN_KIT_DIR:-$HOME/.cache/mara-win-kit}"
PROBE_DIR="${MARA_PROBE_KIT_DIR:-$HOME/.cache/mara-probe-kit}"
PROBE_TARGET_DIR="${MARA_PROBE_TARGET_DIR:-$HOME/.cache/mara-probe-target}"
TARGET="x86_64-pc-windows-msvc"
TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/mara-targets/$WORKTREE_NAME}"

echo "Building release Windows binaries for $TARGET (target dir: $TARGET_DIR)..."
CARGO_TARGET_DIR="$TARGET_DIR" scripts/cargo xwin build --release --target "$TARGET" \
  -p mara-platform --example bare \
  -p mara --example counter --example gallery --example widgets --example frameless

echo "Rebuilding probe-wgpu (dx12 + vulkan) with memory-hint support..."
mkdir -p "$PROBE_DIR"
CARGO_TARGET_DIR="$PROBE_TARGET_DIR" scripts/cargo xwin build --release --target "$TARGET" \
  --manifest-path probes/Cargo.toml -p probe-wgpu --no-default-features --features dx12
cp "$PROBE_TARGET_DIR/$TARGET/release/probe-wgpu.exe" "$PROBE_DIR/probe-wgpu-dx12.exe"

CARGO_TARGET_DIR="$PROBE_TARGET_DIR" scripts/cargo xwin build --release --target "$TARGET" \
  --manifest-path probes/Cargo.toml -p probe-wgpu --no-default-features --features vulkan
cp "$PROBE_TARGET_DIR/$TARGET/release/probe-wgpu.exe" "$PROBE_DIR/probe-wgpu-vulkan.exe"

echo "Assembling kit in $KIT_DIR..."
rm -rf "$KIT_DIR"
mkdir -p "$KIT_DIR/probes"

for ex in bare counter gallery widgets frameless; do
  cp "$TARGET_DIR/$TARGET/release/examples/$ex.exe" "$KIT_DIR/$ex.exe"
done
cp "$REPO_ROOT/tools/windows-kit/run-all.ps1" "$KIT_DIR/run-all.ps1"

cp "$PROBE_DIR"/*.exe "$KIT_DIR/probes/" 2>/dev/null || true
cp "$REPO_ROOT/probes/run-windows.ps1" "$KIT_DIR/probes/run-windows.ps1"

ls -lh "$KIT_DIR"
ls -lh "$KIT_DIR/probes"
