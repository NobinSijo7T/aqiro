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
- `./scripts/build-windows.sh` — builds stripped Windows release executable (`dist/aqiro.exe`), stages runtime assets, builds `dist/AQIRO-Portable-<version>-x64.zip`, and compiles `installer/windows/aqiro.iss` when Inno Setup (`iscc`) is available.
- `python3 scripts/verify-windows-pe.py dist/aqiro.exe` — verifies Windows GUI subsystem (`Subsystem=2`), `asInvoker` manifest, embedded icon, and version resources.
- `./scripts/build-linux-rpm.sh` — builds stripped Linux release binary (`dist/aqiro`) and RPM package (`dist/aqiro-<version>-1.x86_64.rpm`).
- `./scripts/build-linux-deb.sh` — builds stripped Linux release binary (`dist/aqiro`) and Debian package (`dist/aqiro_<version>_amd64.deb`).
- `./scripts/build-all.sh` — builds Windows and Linux artifacts into `dist/` and generates `dist/SHA256SUMS.txt`.

## Windows Installation & Data Layout

- **Installer script**: `installer/windows/aqiro.iss` (Inno Setup 6, compiled on `windows-latest` via `.github/workflows/release.yml` into `AQIRO-Setup-<version>-x64.exe`).
- **Install location**: `{autopf}\AQIRO` (`C:\Program Files\AQIRO\`) with `asInvoker` manifest for standard-user execution.
- **User data (`%LOCALAPPDATA%\AQIRO\`)**: `config\`, `database\`, `index\`, `cache\`, and rotating `logs\`.
- **Developer console logging (Windows)**: `cargo build -p aqiro --features dev-console --target x86_64-pc-windows-msvc` attaches to a parent terminal when available without changing the GUI subsystem.

## CLI Usage

- `aqiro` — starts the launcher (visible by default for desktop testing).
- `aqiro --hidden` — starts minimized/hidden in the background, waiting for the global hotkey (`Alt + Space`) or `--toggle`.
- `aqiro --toggle` — toggles an already-running instance via local IPC.
- `aqiro --settings` — opens directly on the Settings view.
- `aqiro --quit` — gracefully closes an already-running instance via local IPC.
