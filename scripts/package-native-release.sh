#!/usr/bin/env bash
# Assemble a native release zip for Linux (CI / local).
# Usage: ./scripts/package-native-release.sh <version> <out-dir>
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${1:?version required (e.g. 0.2.6)}"
OUT_DIR="${2:?output directory required}"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

STAGE="$OUT_DIR/stage"
ZIP_NAME="svg3dx-preview-v${VERSION}-linux-x64.zip"
rm -rf "$STAGE"
mkdir -p "$STAGE/include" "$STAGE/lib" "$STAGE/bin"

cp "$ROOT/cpp/include/svg3dx_preview.h" "$STAGE/include/"
cp "$TARGET_DIR/release/libsvg3dx_preview.so" "$STAGE/lib/"
cp "$TARGET_DIR/release/svg3dx-preview-cli" "$STAGE/bin/"
chmod +x "$STAGE/bin/svg3dx-preview-cli"

DUMP="$ROOT/cpp/build/dump_preview"
if [[ ! -f "$DUMP" ]]; then
  DUMP="$ROOT/cpp/build/Release/dump_preview"
fi
cp "$DUMP" "$STAGE/bin/dump_preview"
chmod +x "$STAGE/bin/dump_preview"

cat >"$STAGE/README.txt" <<EOF
svg3dx-preview v${VERSION} — Linux x64 native C ABI + CLI

Contents:
  include/svg3dx_preview.h
  lib/libsvg3dx_preview.so
  bin/svg3dx-preview-cli
  bin/dump_preview

Smoke:
  ./bin/svg3dx-preview-cli path/to/file.svg3dx -o out.png --quality fast --size 256
  ./bin/dump_preview path/to/file.svg3dx -o out.png --dll ./lib/libsvg3dx_preview.so

Toolchain: ${TOOLCHAIN_NOTE:-unspecified}

Docs: https://github.com/xiaohunqupo/svg3dx-preview
crates.io: https://crates.io/crates/svg3dx-preview
EOF

(
  cd "$STAGE"
  zip -r "$OUT_DIR/$ZIP_NAME" include lib bin README.txt
)
echo "Wrote $OUT_DIR/$ZIP_NAME"
