#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist"
VERSION="$(sed -n '/^\[workspace\.package\]/,/^\[/ s/^version = "\([^"]*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"
VERSION="${VERSION:-0.1.1}"
RELEASE="1"
ARCH="$(uname -m)"

if ! command -v rpmbuild >/dev/null 2>&1; then
  echo "rpmbuild not found. Install with: sudo dnf install -y rpm-build"
  exit 1
fi

mkdir -p "$DIST_DIR"

cargo build -p aqiro --release ${CARGO_OFFLINE:+--offline}

SRC_BIN="$ROOT_DIR/target/release/aqiro"
OUT_BIN="$DIST_DIR/aqiro"
cp -f "$SRC_BIN" "$OUT_BIN"
if command -v strip >/dev/null 2>&1; then
  strip "$OUT_BIN"
fi

RPM_TOP="$ROOT_DIR/target/rpm-stage"
rm -rf "$RPM_TOP"
trap 'rm -rf "$RPM_TOP"' EXIT
mkdir -p "$RPM_TOP"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS,tmp}

cat > "$RPM_TOP/SOURCES/aqiro.desktop" <<'EOF'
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

cp "$OUT_BIN" "$RPM_TOP/SOURCES/aqiro"
cp "$ROOT_DIR/assets/logo/logo.png" "$RPM_TOP/SOURCES/aqiro.png"
cp "$ROOT_DIR/README.md" "$RPM_TOP/SOURCES/README.md"
if [ -f "$ROOT_DIR/THIRD_PARTY_NOTICES.md" ]; then
  cp "$ROOT_DIR/THIRD_PARTY_NOTICES.md" "$RPM_TOP/SOURCES/THIRD_PARTY_NOTICES.md"
fi

cat > "$RPM_TOP/SPECS/aqiro.spec" <<EOF
Name:           aqiro
Version:        ${VERSION}
Release:        ${RELEASE}
Summary:        AQIRO - Everything, one search away.
License:        MIT OR Apache-2.0
URL:            https://github.com/NobinSijo7T/aqiro

%global debug_package %{nil}
%define _build_id_links none

%description
AQIRO is a lightweight, keyboard-first desktop search launcher written in Rust
with Tantivy indexing, fuzzy matching, and live filesystem monitoring.

%install
mkdir -p %{buildroot}/usr/bin
mkdir -p %{buildroot}/usr/share/applications
mkdir -p %{buildroot}/usr/share/pixmaps
mkdir -p %{buildroot}/usr/share/doc/aqiro
mkdir -p %{buildroot}/usr/share/aqiro/assets/models
install -m 0755 %{_sourcedir}/aqiro %{buildroot}/usr/bin/aqiro
install -m 0644 %{_sourcedir}/aqiro.desktop %{buildroot}/usr/share/applications/aqiro.desktop
install -m 0644 %{_sourcedir}/aqiro.png %{buildroot}/usr/share/pixmaps/aqiro.png
install -m 0644 %{_sourcedir}/README.md %{buildroot}/usr/share/doc/aqiro/README.md
if [ -f "%{_sourcedir}/THIRD_PARTY_NOTICES.md" ]; then
  install -m 0644 %{_sourcedir}/THIRD_PARTY_NOTICES.md %{buildroot}/usr/share/doc/aqiro/THIRD_PARTY_NOTICES.md
fi
if [ -d "${ROOT_DIR}/assets/models/ocr" ]; then
  cp -a "${ROOT_DIR}/assets/models/ocr" %{buildroot}/usr/share/aqiro/assets/models/
fi
if [ -d "${ROOT_DIR}/assets/models/semantic" ]; then
  cp -a "${ROOT_DIR}/assets/models/semantic" %{buildroot}/usr/share/aqiro/assets/models/
fi

%files
/usr/bin/aqiro
/usr/share/applications/aqiro.desktop
/usr/share/pixmaps/aqiro.png
/usr/share/doc/aqiro/
/usr/share/aqiro/assets/models/

%changelog
* Fri Dec 04 2026 AQIRO Contributors <maintainers@aqiro.local> - 0.1.1-1
- Cross-platform indexing and CI fixes
* Tue Dec 01 2026 AQIRO Contributors <maintainers@aqiro.local> - 0.1.0-1
- Initial AQIRO release package
EOF

rpmbuild -bb \
  --define "_topdir $RPM_TOP" \
  --define "_tmppath $RPM_TOP/tmp" \
  "$RPM_TOP/SPECS/aqiro.spec"

BUILT_RPM="$(find "$RPM_TOP/RPMS" -name '*.rpm' | head -n 1)"
OUT_RPM="$DIST_DIR/aqiro-${VERSION}-${RELEASE}.${ARCH}.rpm"
cp -f "$BUILT_RPM" "$OUT_RPM"

(cd "$DIST_DIR" && sha256sum aqiro "$(basename "$OUT_RPM")" > SHA256SUMS.rpm.txt)
echo "Built Linux RPM artifact in $DIST_DIR:"
ls -lh "$OUT_BIN" "$OUT_RPM"
