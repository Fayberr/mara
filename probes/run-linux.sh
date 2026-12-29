#!/usr/bin/env bash
set -euo pipefail

PROBES_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT_DIR="$(cd "$PROBES_DIR/.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/mara-probe-target}"
OUT_DIR="$PROBES_DIR/out"
mkdir -p "$OUT_DIR" "$TARGET_DIR"

FRAMES="${FRAMES:-300}"
IDLE_SECS="${IDLE_SECS:-5}"

echo "Building Linux probes (CARGO_TARGET_DIR=$TARGET_DIR)..."
CARGO_TARGET_DIR="$TARGET_DIR" "$ROOT_DIR/scripts/cargo" build --release \
  --manifest-path "$PROBES_DIR/Cargo.toml" \
  -p probe-cpu -p probe-text
CARGO_TARGET_DIR="$TARGET_DIR" "$ROOT_DIR/scripts/cargo" build --release \
  --manifest-path "$PROBES_DIR/Cargo.toml" \
  -p probe-wgpu --no-default-features --features vulkan

BIN_DIR="$TARGET_DIR/release"
RESULTS_FILE="$OUT_DIR/linux-results.jsonl"
: > "$RESULTS_FILE"

echo ""
echo "=== Running Linux probes (frames=$FRAMES idle_secs=$IDLE_SECS) ==="
echo "NOTE: probe-wgpu-vulkan runs under xvfb-run with the Mesa lavapipe software Vulkan driver."
echo "      Its memory and frame timing numbers are software Vulkan and NOT representative of a hardware GPU."
echo ""

run_one() {
  local label="$1"
  shift
  echo "--- $label ---"
  local line
  line="$("$@")"
  echo "$line"
  echo "$line" >> "$RESULTS_FILE"
}

run_one "probe-cpu" \
  xvfb-run -a -s "-screen 0 1280x800x24" \
  "$BIN_DIR/probe-cpu" --frames "$FRAMES" --idle-secs "$IDLE_SECS"

run_one "probe-wgpu-vulkan [SOFTWARE VULKAN / LAVAPIPE - NOT REPRESENTATIVE]" \
  env VK_ICD_FILENAMES="/usr/share/vulkan/icd.d/lvp_icd.json" \
  xvfb-run -a -s "-screen 0 1280x800x24" \
  "$BIN_DIR/probe-wgpu" --frames "$FRAMES" --idle-secs "$IDLE_SECS"

run_one "probe-text" \
  "$BIN_DIR/probe-text" --out-dir "$OUT_DIR/probe-text-out"

echo ""
echo "Saved JSONL results to $RESULTS_FILE"
echo "Saved text PNGs to $OUT_DIR/probe-text-out"
