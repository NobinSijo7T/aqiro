#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist"
VERSION="$(sed -n '/^\[workspace\.package\]/,/^\[/ s/^version = "\([^"]*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"
VERSION="${VERSION:-1.1.4}"
DEB_ARCH="amd64"

mkdir -p "$DIST_DIR"

cargo build -p aqiro --release ${CARGO_OFFLINE:+--offline}

SRC_BIN="$ROOT_DIR/target/release/aqiro"
OUT_BIN="$DIST_DIR/aqiro"
cp -f "$SRC_BIN" "$OUT_BIN"
if command -v strip >/dev/null 2>&1; then
  strip "$OUT_BIN"
fi

STAGE="$ROOT_DIR/target/deb-stage"
rm -rf "$STAGE"
mkdir -p "$STAGE"
trap 'rm -rf "$STAGE"' EXIT

DATA_DIR="$STAGE/data"
CTRL_DIR="$STAGE/control"
mkdir -p \
  "$DATA_DIR/usr/bin" \
  "$DATA_DIR/usr/share/applications" \
  "$DATA_DIR/usr/share/pixmaps" \
  "$DATA_DIR/usr/share/doc/aqiro" \
  "$DATA_DIR/usr/share/aqiro/assets/models" \
  "$CTRL_DIR"

install -m 0755 "$OUT_BIN" "$DATA_DIR/usr/bin/aqiro"
install -m 0644 "$ROOT_DIR/assets/logo/logo.png" "$DATA_DIR/usr/share/pixmaps/aqiro.png"
if [ -d "$ROOT_DIR/assets/models/ocr" ]; then
  cp -a "$ROOT_DIR/assets/models/ocr" "$DATA_DIR/usr/share/aqiro/assets/models/"
fi
if [ -d "$ROOT_DIR/assets/models/semantic" ]; then
  cp -a "$ROOT_DIR/assets/models/semantic" "$DATA_DIR/usr/share/aqiro/assets/models/"
fi
if [ -f "$ROOT_DIR/THIRD_PARTY_NOTICES.md" ]; then
  install -m 0644 "$ROOT_DIR/THIRD_PARTY_NOTICES.md" "$DATA_DIR/usr/share/doc/aqiro/THIRD_PARTY_NOTICES.md"
fi
cat > "$DATA_DIR/usr/share/applications/aqiro.desktop" <<'EOF'
[Desktop Entry]
Name=AQIRO
Comment=Everything, one search away.
Exec=/usr/bin/aqiro
Icon=aqiro
Terminal=false
Type=Application
Categories=Utility;
StartupNotify=true
EOF
chmod 0644 "$DATA_DIR/usr/share/applications/aqiro.desktop"
install -m 0644 "$ROOT_DIR/README.md" "$DATA_DIR/usr/share/doc/aqiro/README.md"

INSTALLED_KB="$(du -sk "$DATA_DIR" | awk '{print $1}')"

cat > "$CTRL_DIR/control" <<EOF
Package: aqiro
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Installed-Size: ${INSTALLED_KB}
Maintainer: AQIRO Contributors <maintainers@aqiro.local>
Depends: libc6, libgl1, libx11-6, libxkbcommon0, libwayland-client0, libfontconfig1, libfreetype6, libgtk-3-0, libdbus-1-3
Description: AQIRO - Everything, one search away.
 Lightweight universal desktop search launcher built with Rust,
 egui/eframe, Tantivy, nucleo-matcher, and Notify.
EOF

(cd "$DATA_DIR" && find usr -type f -exec md5sum {} + > "$CTRL_DIR/md5sums")
chmod 0644 "$CTRL_DIR/control" "$CTRL_DIR/md5sums"

OUT_DEB="$DIST_DIR/aqiro_${VERSION}_${DEB_ARCH}.deb"
rm -f "$OUT_DEB"

if command -v dpkg-deb >/dev/null 2>&1; then
  mkdir -p "$STAGE/pkg/DEBIAN"
  cp -a "$DATA_DIR"/* "$STAGE/pkg/"
  cp -a "$CTRL_DIR"/* "$STAGE/pkg/DEBIAN/"
  dpkg-deb --build --root-owner-group "$STAGE/pkg" "$OUT_DEB"
else
  printf '2.0\n' > "$STAGE/debian-binary"
  tar --owner=0 --group=0 --numeric-owner -czf "$STAGE/control.tar.gz" -C "$CTRL_DIR" .
  tar --owner=0 --group=0 --numeric-owner -czf "$STAGE/data.tar.gz" -C "$DATA_DIR" usr
  (cd "$STAGE" && ar rcs "$OUT_DEB" debian-binary control.tar.gz data.tar.gz)
fi

(cd "$DIST_DIR" && sha256sum aqiro "$(basename "$OUT_DEB")" > SHA256SUMS.deb.txt)
echo "Built Linux DEB artifact in $DIST_DIR:"
ls -lh "$OUT_BIN" "$OUT_DEB"
