#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if ! command -v cbindgen >/dev/null 2>&1; then
  cargo install cbindgen --locked
fi

OUT="$ROOT/cpp/include/svg3dx_preview.h"
CONFIG="$ROOT/crates/svg3dx-preview-ffi-c/cbindgen.toml"
echo "==> cbindgen -> $OUT"
CRATE_DIR="$ROOT/crates/svg3dx-preview-ffi-c"
cbindgen --config "$CONFIG" --crate svg3dx-preview-ffi-c --output "$OUT" -- "$CRATE_DIR"
echo "wrote $OUT"
