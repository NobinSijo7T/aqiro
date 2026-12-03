# Release Process & Packaging

Official AQIRO releases cover **Windows x64** (`AQIRO-Setup-<version>-x64.exe` and `AQIRO-Portable-<version>-x64.zip`) and **Linux x86_64** (`aqiro_<version>_amd64.deb` and `aqiro-<version>-1.x86_64.rpm`), orchestrated by [`.github/workflows/release.yml`](.github/workflows/release.yml).

---

## How `.github/workflows/release.yml` Works

The workflow runs on `push` to `main`, `push` of `v*` tags, pull requests targeting `main`, and manual `workflow_dispatch` (with optional `publish_release` boolean):

1. **`linux-check` (`ubuntu-latest`)**
   - Reads the workspace version from `[workspace.package]` in `Cargo.toml` and verifies any `refs/tags/v*` tag matches `v<version>`.
   - Runs `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`.
   - Runs an isolated headless smoke check (`XDG_DATA_HOME=/tmp/aqiro-ci XDG_CONFIG_HOME=/tmp/aqiro-ci cargo run --release -p aqiro -- --check-headless`).
   - Builds and inspects Linux packages via `scripts/build-linux-deb.sh` and `scripts/build-linux-rpm.sh` (`dpkg-deb --info/--contents`, `rpm -qip/--qlp`).
   - Uploads `aqiro_<version>_amd64.deb`, `aqiro-<version>-1.x86_64.rpm`, `SHA256SUMS.deb.txt`, and `SHA256SUMS.rpm.txt`.

2. **`windows-release` (`windows-latest`)**
   - Uses MSVC (`x86_64-pc-windows-msvc`) to run `cargo fmt --all --check`, Clippy, workspace tests, and `cargo build -p aqiro --release --target x86_64-pc-windows-msvc`.
   - Validates PE headers and resources via `python scripts/verify-windows-pe.py` (GUI subsystem `Subsystem=2`, `asInvoker` manifest, embedded icon, version info).
   - Stages `AQIRO.exe`, `AQIRO.ico`, `README.md`, and `assets/*` (including `assets/models/` for bundled PP-OCRv5 & All-MiniLM-L6-v2).
   - Optionally Authenticode-signs `AQIRO.exe` and `AQIRO-Setup-<version>-x64.exe` with `signtool.exe` if repository secrets `WINDOWS_SIGN_PFX_BASE64` and `WINDOWS_SIGN_PFX_PASSWORD` are configured.
   - Packages `AQIRO-Portable-<version>-x64.zip`, installs Inno Setup 6 if needed, compiles `installer/windows/aqiro.iss` into `AQIRO-Setup-<version>-x64.exe`, and generates `SHA256SUMS`.

3. **`publish-release` (`ubuntu-latest`, depends on `linux-check` and `windows-release`)**
   - Runs when triggered by a `v*` tag or `workflow_dispatch` with `publish_release: true`.
   - Downloads both artifact bundles, combines all 4 artifacts into one `SHA256SUMS` file, and publishes the GitHub Release via `softprops/action-gh-release@v2` noting Windows Authenticode signing status.

---

## Local Packaging & Verification Scripts (`scripts/`)

From a Fedora Linux workstation with `mingw64-gcc`, `rpm-build`, `dpkg-deb`/`ar`, and `zip`:

- `./scripts/check-windows-gnu.sh` — cross-checks & runs Clippy for `x86_64-pc-windows-gnu`.
- `./scripts/build-windows.sh` — cross-compiles stripped `dist/aqiro.exe`, stages `assets/`, creates `dist/AQIRO-Portable-<version>-x64.zip`, and compiles `installer/windows/aqiro.iss` if `iscc` (or `WINE_ISCC`) is available.
- `python3 scripts/verify-windows-pe.py dist/aqiro.exe` — verifies Windows GUI subsystem, embedded icon, version resource, and manifest.
- `./scripts/build-linux-rpm.sh` — builds `dist/aqiro` and `dist/aqiro-<version>-1.x86_64.rpm`.
- `./scripts/build-linux-deb.sh` — builds `dist/aqiro` and `dist/aqiro_<version>_amd64.deb`.
- `./scripts/build-all.sh` — builds all local Windows & Linux artifacts into `dist/` and writes `dist/SHA256SUMS.txt`.

---

## Optional Maintainer Signing Setup (Windows)

For signed Windows releases in `.github/workflows/release.yml`, configure repository secrets:

- `WINDOWS_SIGN_PFX_BASE64` — base64-encoded `.pfx` code-signing certificate.
- `WINDOWS_SIGN_PFX_PASSWORD` — password for the `.pfx` file.

When unset, the workflow still succeeds and marks the GitHub Release body as an unsigned build.

---

## Release Checklist (`test` → `main` → `vMAJOR.MINOR.PATCH`)

1. Ensure all changes on `test` pass local checks (`cargo fmt --all --check`, `cargo clippy --offline --workspace --all-targets -- -D warnings`, `cargo test --offline --workspace --release`, `./scripts/check-windows-gnu.sh`, `--check-headless`).
2. Bump `[workspace.package].version` in `Cargo.toml` and verify version/changelog alignment in `installer/windows/aqiro.iss` and `scripts/build-linux-rpm.sh`.
3. Verify bundled assets (`assets/models/`, `assets/fonts/`, `THIRD_PARTY_NOTICES.md`) and documentation (`README.md`, `INSTALLATION.md`, `UPDATING.md`) are current.
4. Promote/merge `test` into `main` via PR and wait for `.github/workflows/release.yml` (`linux-check` + `windows-release`) to pass.
5. Tag the tested `main` commit as `vMAJOR.MINOR.PATCH` (`git tag -a v0.x.y -m "Release v0.x.y" && git push origin v0.x.y`) or trigger `workflow_dispatch` with `publish_release=true`.
6. Verify the published GitHub Release contains all 4 binaries/installers plus `SHA256SUMS`, and smoke-test fresh install & upgrade on Windows x64 and Fedora/Ubuntu.

---

## Recovery & Rollback

If `linux-check`, `windows-release`, or `publish-release` fails before release publication, fix the underlying issue on `test` -> `main` (and if needed, bump to the next patch version rather than moving or reusing an already-published `v*` tag). For end-user rollback, retain previous GitHub Releases and reinstall the prior version package; user data in `%LOCALAPPDATA%\AQIRO\` or XDG directories remains separate from binaries.
