#!/usr/bin/env bash
set -euo pipefail

if ! rustup target list --installed | grep -qx "x86_64-pc-windows-gnu"; then
  echo "Missing target x86_64-pc-windows-gnu. Install with: rustup target add x86_64-pc-windows-gnu"
  exit 1
fi

cargo clippy --workspace --target x86_64-pc-windows-gnu ${CARGO_OFFLINE:+--offline} -- -D warnings
cargo build --workspace --target x86_64-pc-windows-gnu ${CARGO_OFFLINE:+--offline}
