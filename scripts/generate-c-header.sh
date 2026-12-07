#!/usr/bin/env bash
# Generate cpp/include/svg3dx_preview.h from svg3dx-preview-ffi-c via cbindgen.
# Usage:
#   ./scripts/generate-c-header.sh
#   ./scripts/generate-c-header.sh --check
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
export PATH="${HOME}/.cargo/bin:${PATH}"

CHECK=0
if [[ "${1:-}" == "--check" || "${1:-}" == "-Check" ]]; then
  CHECK=1
fi

if ! command -v cbindgen >/dev/null 2>&1; then
  echo "==> install cbindgen"
  cargo install cbindgen --locked
fi

CONFIG="$ROOT/crates/svg3dx-preview-ffi-c/cbindgen.toml"
HEADER="$ROOT/cpp/include/svg3dx_preview.h"
CRATE_DIR="$ROOT/crates/svg3dx-preview-ffi-c"
if [[ "$CHECK" -eq 1 ]]; then
  OUT="$(mktemp "${TMPDIR:-/tmp}/svg3dx-preview-h.XXXXXX.h")"
  echo "==> cbindgen -> temp (check)"
else
  OUT="$HEADER"
  echo "==> cbindgen -> cpp/include/svg3dx_preview.h"
fi

cbindgen --config "$CONFIG" --crate svg3dx-preview-ffi-c --output "$OUT" -- "$CRATE_DIR"

if [[ ! -f "$OUT" ]]; then
  echo "cbindgen produced no output" >&2
  exit 1
fi

if [[ "$CHECK" -eq 1 ]]; then
  if [[ ! -f "$HEADER" ]]; then
    rm -f "$OUT"
    echo "Missing checked-in header: $HEADER (run without --check to generate)" >&2
    exit 1
  fi
  # Normalize CRLF so Windows-checked-in headers compare cleanly on Linux.
  EXPECTED="$(tr -d '\r' <"$OUT")"
  ACTUAL="$(tr -d '\r' <"$HEADER")"
  rm -f "$OUT"
  if [[ "$EXPECTED" != "$ACTUAL" ]]; then
    echo "cpp/include/svg3dx_preview.h is stale. Run: ./scripts/generate-c-header.sh" >&2
    exit 1
  fi
  echo "Header is up to date."
else
  echo "Wrote $HEADER"
fi
