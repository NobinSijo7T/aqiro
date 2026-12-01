# AQIRO

> *"Everything, one search away."*

A lightweight, customizable Windows 10/11 and Linux productivity search launcher written in Rust (`eframe`/`egui` + `tantivy` + `nucleo-matcher` + `notify` + `SQLite` + native Windows APIs), developed on Fedora Linux.

## Fedora Development Dependencies

On Fedora Workstation (40+):
```bash
sudo dnf install -y gcc pkg-config cmake \
  wayland-devel libxkbcommon-devel libX11-devel libXi-devel \
  libXcursor-devel libXrandr-devel mesa-libGL-devel \
  fontconfig-devel freetype-devel sqlite-devel dbus-devel \
  gtk3-devel rpm-build mingw64-gcc zip
```

For Windows GNU cross-compilation from Fedora:
```bash
rustup target add x86_64-pc-windows-gnu
```

## Development Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p aqiro
```

## Release Build & Packaging Scripts (`dist/`)

- `./scripts/dev.sh` — runs formatting check, Clippy, tests, and launches AQIRO locally.
- `./scripts/check-windows-gnu.sh` — runs Windows GNU Clippy + build check.
- `./scripts/build-windows.sh` — builds stripped Windows release executable (`dist/aqiro.exe`) and portable ZIP (`dist/aqiro-<version>-windows-x86_64-portable.zip`).
- `./scripts/build-linux-rpm.sh` — builds stripped Linux release binary (`dist/aqiro`) and RPM package (`dist/aqiro-<version>-1.x86_64.rpm`).
- `./scripts/build-linux-deb.sh` — builds stripped Linux release binary (`dist/aqiro`) and Debian package (`dist/aqiro_<version>_amd64.deb`).
- `./scripts/build-all.sh` — builds Windows (`exe` + `zip`) and Linux (binary + `rpm` + `deb`) artifacts into `dist/` and generates `dist/SHA256SUMS.txt`.

## CLI Usage

- `aqiro` — starts the launcher (visible by default for desktop testing).
- `aqiro --hidden` — starts minimized/hidden in the background, waiting for the global hotkey (`Alt + Space`) or `--toggle`.
- `aqiro --toggle` — toggles an already-running instance via local IPC.
- `aqiro --settings` — opens directly on the Settings view.
