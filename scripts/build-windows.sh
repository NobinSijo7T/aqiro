#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist"
VERSION="0.1.0"
TARGET="x86_64-pc-windows-gnu"

if ! rustup target list --installed | grep -qx "$TARGET"; then
  echo "Missing Rust target $TARGET. Install with: rustup target add $TARGET"
  exit 1
fi

mkdir -p "$DIST_DIR"

cargo build -p aqiro --release --target "$TARGET" ${CARGO_OFFLINE:+--offline}

SRC_EXE="$ROOT_DIR/target/$TARGET/release/aqiro.exe"
OUT_EXE="$DIST_DIR/aqiro.exe"
cp -f "$SRC_EXE" "$OUT_EXE"

if command -v x86_64-w64-mingw32-strip >/dev/null 2>&1; then
  x86_64-w64-mingw32-strip "$OUT_EXE"
fi

PORTABLE_STAGE="$(mktemp -d)"
trap 'rm -rf "$PORTABLE_STAGE"' EXIT
cp "$OUT_EXE" "$PORTABLE_STAGE/aqiro.exe"
cp "$ROOT_DIR/README.md" "$PORTABLE_STAGE/README.md"

ZIP_OUT="$DIST_DIR/aqiro-${VERSION}-windows-x86_64-portable.zip"
rm -f "$ZIP_OUT"
(cd "$PORTABLE_STAGE" && zip -9 -q -r "$ZIP_OUT" .)

(cd "$DIST_DIR" && sha256sum aqiro.exe "$(basename "$ZIP_OUT")" > SHA256SUMS.windows.txt)
echo "Built Windows release artifacts in $DIST_DIR:"
ls -lh "$OUT_EXE" "$ZIP_OUT"
