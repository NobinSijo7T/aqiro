#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist"
VERSION="$(sed -n '/^\[workspace\.package\]/,/^\[/ s/^version = "\([^"]*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"
VERSION="${VERSION:-1.1.5}"
TARGET="${WINDOWS_TARGET:-x86_64-pc-windows-gnu}"

if ! rustup target list --installed | grep -qx "$TARGET"; then
  echo "Missing Rust target $TARGET. Install with: rustup target add $TARGET"
  exit 1
fi

mkdir -p "$DIST_DIR"

cargo build -p aqiro --release --target "$TARGET" ${CARGO_OFFLINE:+--offline}

SRC_EXE="$ROOT_DIR/target/$TARGET/release/aqiro.exe"
STAGE_DIR="$DIST_DIR/windows-stage"
rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR/assets"

cp -f "$SRC_EXE" "$STAGE_DIR/AQIRO.exe"
if [[ "$TARGET" == *"-gnu" ]] && command -v x86_64-w64-mingw32-strip >/dev/null 2>&1; then
  x86_64-w64-mingw32-strip "$STAGE_DIR/AQIRO.exe"
fi
cp -f "$ROOT_DIR/assets/logo/logo.ico" "$STAGE_DIR/AQIRO.ico"
cp -f "$ROOT_DIR/README.md" "$STAGE_DIR/README.md"
cp -a "$ROOT_DIR/assets/." "$STAGE_DIR/assets/"

# Keep dist/aqiro.exe updated for local verification alongside AQIRO-Portable-<version>-x64.zip
cp -f "$STAGE_DIR/AQIRO.exe" "$DIST_DIR/aqiro.exe"

ZIP_OUT="$DIST_DIR/AQIRO-Portable-${VERSION}-x64.zip"
rm -f "$ZIP_OUT"
(cd "$STAGE_DIR" && zip -9 -q -r "$ZIP_OUT" .)

# Optional local Inno Setup compilation if ISCC is installed (or via WINE_ISCC)
if command -v iscc >/dev/null 2>&1; then
  iscc "/DAppVersion=${VERSION}" "/DStageDir=${STAGE_DIR}" "$ROOT_DIR/installer/windows/aqiro.iss"
elif [[ -n "${WINE_ISCC:-}" ]] && command -v wine >/dev/null 2>&1; then
  wine "$WINE_ISCC" "/DAppVersion=${VERSION}" "/DStageDir=${STAGE_DIR}" "$ROOT_DIR/installer/windows/aqiro.iss"
else
  echo "Note: Inno Setup (iscc) not installed on Fedora; skipping AQIRO-Setup-${VERSION}-x64.exe compilation (handled by Windows CI)."
fi

(
  cd "$DIST_DIR"
  SUM_FILES=("$(basename "$ZIP_OUT")")
  if [[ -f "AQIRO-Setup-${VERSION}-x64.exe" ]]; then
    SUM_FILES+=("AQIRO-Setup-${VERSION}-x64.exe")
  fi
  sha256sum "${SUM_FILES[@]}" > SHA256SUMS.windows.txt
)

echo "Built Windows release artifacts in $DIST_DIR:"
ls -lh "$DIST_DIR/aqiro.exe" "$ZIP_OUT"
