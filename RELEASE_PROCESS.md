# Release Process & CI/CD Workflows

AQIRO uses clean, separate GitHub Actions workflows for pull-request/branch CI, Windows installer releases, and Linux package builds:

- [`.github/workflows/ci.yml`](.github/workflows/ci.yml) — runs formatting, Clippy, tests, headless verification, and Windows MSVC development builds on pull requests and `main`/`test` pushes without publishing production releases.
- [`.github/workflows/windows-release.yml`](.github/workflows/windows-release.yml) — builds and publishes `AQIRO-Setup-<version>-x64.exe`, `AQIRO-Portable-<version>-x64.zip`, `SHA256SUMS`, `SHA256SUMS.windows.txt`, `release_notes.md`, and `update-manifest.json` on `v*` semantic version tags or manual dispatch.
- [`.github/workflows/linux-release.yml`](.github/workflows/linux-release.yml) — runs the existing Debian `.deb` and Fedora `.rpm` packaging scripts (`scripts/build-linux-deb.sh`, `scripts/build-linux-rpm.sh`) independently on `v*` tags or manual dispatch.

Windows and Linux workflows never overwrite or remove each other's GitHub Release assets.

---

## Versioning & Artifact Validation

1. `[workspace.package].version` in `Cargo.toml` is the single source of truth.
2. Pushing a semantic version tag (e.g. `v1.0.0` or `v1.1.0-beta.1`) triggers `windows-release.yml` and `linux-release.yml`.
3. `windows-release.yml` rejects tags that do not match `Cargo.toml` or valid semver syntax, builds `x86_64-pc-windows-msvc`, verifies PE headers (`x86_64`, Windows GUI subsystem, embedded icon, `asInvoker` manifest, static CRT) via `scripts/verify-windows-pe.py`, confirms required `assets/models/` files are staged, compiles `installer/windows/aqiro.iss` into `AQIRO-Setup-<version>-x64.exe`, and generates SHA-256 checksums plus `update-manifest.json`.
4. All release artifacts currently publish **unsigned** with SHA-256 integrity checksums only; Authenticode, GPG, and signed APT/RPM repository hosting are deferred to a future phase.

---

## Local Packaging & Verification Scripts (`scripts/`)

From a Fedora Linux workstation with `mingw64-gcc`, `rpm-build`, `dpkg-deb`/`ar`, and `zip`:

- `./scripts/check-windows-gnu.sh` — cross-checks & runs Clippy for `x86_64-pc-windows-gnu`.
- `./scripts/build-windows.sh` — cross-compiles stripped `dist/aqiro.exe`, stages `assets/`, creates `dist/AQIRO-Portable-<version>-x64.zip`, and compiles `installer/windows/aqiro.iss` when `iscc` is available.
- `python3 scripts/verify-windows-pe.py dist/aqiro.exe` — verifies Windows GUI subsystem, embedded icon, version resource, and `asInvoker` manifest.
- `./scripts/build-linux-rpm.sh` — builds `dist/aqiro` and `dist/aqiro-<version>-1.x86_64.rpm`.
- `./scripts/build-linux-deb.sh` — builds `dist/aqiro` and `dist/aqiro_<version>_amd64.deb`.
- `./scripts/build-all.sh` — builds all local artifacts into `dist/` and writes `dist/SHA256SUMS.txt`.

---

## Release Checklist (`test` → `main` → `vMAJOR.MINOR.PATCH`)

1. Ensure all changes on `test` pass `ci.yml` (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `--check-headless`).
2. Bump `[workspace.package].version` in `Cargo.toml` and verify version notes/install metadata in `installer/windows/aqiro.iss` and `scripts/build-linux-rpm.sh`.
3. Promote `test` into `main` via PR and confirm `ci.yml` succeeds on `main`.
4. Tag the tested `main` commit (`git tag -a v1.0.0 -m "Release v1.0.0" && git push origin v1.0.0`).
5. Confirm GitHub Release assets include `AQIRO-Setup-<version>-x64.exe`, `AQIRO-Portable-<version>-x64.zip`, `SHA256SUMS`, `release_notes.md`, `update-manifest.json`, and Linux `.deb`/`.rpm` packages, then verify in-app update notifications on Windows and Linux.
