#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist"

"$ROOT_DIR/scripts/build-windows.sh"
"$ROOT_DIR/scripts/build-linux-rpm.sh"
"$ROOT_DIR/scripts/build-linux-deb.sh"

(
  cd "$DIST_DIR"
  rm -f SHA256SUMS.windows.txt SHA256SUMS.rpm.txt SHA256SUMS.deb.txt
  sha256sum aqiro aqiro.exe aqiro-*-windows-x86_64-portable.zip aqiro-*.rpm aqiro_*.deb > SHA256SUMS.txt
)

echo ""
echo "All release artifacts in $DIST_DIR:"
ls -lh "$DIST_DIR"
