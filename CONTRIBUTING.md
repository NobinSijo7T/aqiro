# Contributing to AQIRO

Thank you for your interest in improving **AQIRO**! Please read this guide—together with [`LICENSE`](LICENSE), [`CLA.md`](CLA.md), [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md), and [`SECURITY.md`](SECURITY.md)—before starting work.

---

## A. About AQIRO & Project Priorities

**AQIRO** is a fast, customizable desktop search launcher for **Windows 10/11** and **Linux (Wayland and X11)** written in **Rust** (`eframe`/`egui` + `tantivy` + `nucleo-matcher` + `notify` + `rusqlite` + native Win32/Linux adapters), with opt-in local OCR (`PP-OCRv5` in `crates/ocr`) and semantic retrieval (`All-MiniLM-L6-v2` in `crates/semantic`).

Every contribution must uphold AQIRO's core engineering priorities:

1. **Low RAM & Idle Resource Discipline:** AQIRO stays resident in the background. Idle/hidden RAM and CPU usage must stay minimal; heavy subsystems (such as Intelli Search OCR and semantic models) must be opt-in, bounded, unloaded when idle, and never create uncontrolled background queues or terminal/process leaks.
2. **Fast Interactive Search:** Keep normal query latency interactive (filename, app, and Tantivy queries run in milliseconds); never execute slow OCR or heavy model loading synchronously during keystroke search.
3. **Privacy & Security First:** Local indexes, clipboard history, and OS credential store API keys (`keyring`) belong strictly to the user. Never log sensitive contents or phone home unexpectedly.
4. **Cross-Platform Parity & Craft:** Keep Windows (`x86_64-pc-windows-msvc` / `gnu`) and Linux (Wayland & X11/XWayland) working cleanly without breaking packaging (`scripts/`, `installer/windows/aqiro.iss`) or visual consistency ([`DESIGN.md`](DESIGN.md)).

> **Important Licensing Reminder:** AQIRO is governed by the **AQIRO Project-Only Source-Available License, Version 1.0** (`LICENSE`), **not** an OSI-approved open-source licence. You may study, build, modify, and contribute to AQIRO, but you may not extract or reuse AQIRO source code in unrelated projects without prior written permission.

---

## B. Mandatory Branch & Fork Policy (`test` vs. `main`)

AQIRO uses a two-tier branch model (`main` and `test` both exist upstream on `NobinSijo7T/aqiro`):

| Branch | Role | Who Can Target / Merge |
| --- | --- | --- |
| **`test`** | Integration & contributor target branch | **All external contributor PRs must target `test`.** Merged by maintainers after review & checks pass. |
| **`main`** | Stable production & release branch | **Maintainer-only.** Receives tested promotions from `test` and triggers release validation/builds. |

> **WARNING:** **Pull requests targeting `main` from external contributors will not be accepted. Always open PRs against `test`.**

### Standard Contributor Workflow (GitHub Fork)

1. Open `https://github.com/NobinSijo7T/aqiro` and click **Fork** (uncheck *"Copy the main branch only"* if `main` is set as default so `test` is included in your fork).
2. Clone your fork locally and track `upstream/test`:

```bash
git clone https://github.com/<YOUR_GITHUB_USERNAME>/aqiro.git
cd aqiro
git remote add upstream https://github.com/NobinSijo7T/aqiro.git
git fetch upstream
git checkout -B test upstream/test
```

3. Sync `test` before creating a feature or bug-fix branch:

```bash
git checkout test
git pull upstream test
git push origin test
git checkout -b fix/your-scoped-change
```

4. Make your changes, verify locally, commit with Conventional Commit formatting, and push to your fork:

```bash
git add <changed-files>
git commit -m "fix: describe your scoped change"
git push origin fix/your-scoped-change
```

5. Open a **Pull Request** targeting **`NobinSijo7T/aqiro`** base branch **`test`** *(never `main`)*.

### Single-Branch Clone Alternative

```bash
git clone --single-branch --branch test https://github.com/<YOUR_GITHUB_USERNAME>/aqiro.git
cd aqiro
git remote add upstream https://github.com/NobinSijo7T/aqiro.git
```

---

## C. Workspace Architecture (`crates/`)

Familiarize yourself with AQIRO's workspace crates (`Cargo.toml`) before modifying code:

- `crates/core` — configuration (`config.rs`, `intelli.rs`), query syntax parsing (`query.rs`), SQLite stores (`storage.rs`, `clipboard.rs`), search modes, logging.
- `crates/theme` — theme tokens, contrast validation, OKLab adaptive wallpaper palette extraction, custom JSON theme import/export.
- `crates/platform` — Windows Win32/DWM/shell/COM/IPC adapters (`windows_impl.rs`), Linux X11/Wayland/XDG Portal & autostart adapters (`linux.rs`, `wayland_portal.rs`), native file/folder pickers, OS keychain (`secrets.rs`), hotkeys.
- `crates/ocr` — local PaddleOCR `PP-OCRv5` detection & English recognition inference runtime.
- `crates/semantic` — local quantized `All-MiniLM-L6-v2` WordPiece tokenizer & ONNX CPU embedding runtime.
- `crates/indexer` — Tantivy file indexing, `notify` incremental watching, text/PDF/image extraction pipeline, Intelli Search worker (`intelli.db`).
- `crates/providers` — application discovery, fuzzy matcher (`nucleo-matcher`), calculator, web search providers.
- `crates/ai` — Groq Cloud, local Ollama, and optional SerpAPI grounding clients.
- `crates/search` — unified search coordinator combining normal search and Intelli Search retrieval.
- `crates/ui` — `eframe`/`egui` launcher UI, onboarding flow, clipboard tab, settings panels, theme studio.
- `crates/app` — binary entrypoint (`aqiro`), CLI flags (`--hidden`, `--toggle`, `--settings`, `--quit`, `--check-headless`), tray/window setup.

---

## D. Pull Request Rules

Every pull request must:

1. **Target `test`** (never `main`).
2. Use a clear, scoped Conventional Commit title (`feat:`, `fix:`, `perf:`, `security:`, `docs:`, `refactor:`, `test:`, `build:`, `ci:`).
3. Explain **what problem is solved**, **why** this approach fits, and which crates/modules are modified.
4. Include concrete **local verification evidence** (exact test/clippy/cross-check commands and observed pass counts).
5. Document **memory/CPU impact** when touching indexing, OCR, semantic embeddings, background watchers, image caching, or UI repaint frequency.
6. Document **security and privacy implications** if touching secrets/keyring, clipboard, Intelli folder scoping, subprocesses, or AI/Web network calls.
7. Include screenshots for visual UI/onboarding/theme updates (never containing real personal secrets, keys, or private file paths).
8. Justify **any new crate, asset, model file, or system library dependency** (see Section H).

> **Discuss Large Architectural Changes First:** Before reworking core indexing/SQLite schemas, altering bundled AI models, changing GUI frameworks, or adding persistent background threads, open an issue first to align on RAM/CPU budgets and architecture.

---

## E. Rust Coding Standards & Local Checks

AQIRO uses **Rust Edition `2024`** (`Cargo.toml`). Contributors must maintain:

- **Formatting & Lints:** Pass `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` with zero warnings.
- **Keep Changes Clean & Shared:** Avoid duplicating helpers or platform/UI branches; keep functions small and readable.
- **Explicit Error Handling:** Use typed errors (`thiserror`) and graceful `Result`/`Option` handling—never panic (`unwrap`/`expect`) on user queries, unreadable files, malformed clipboard data, missing Linux dialog tools, or offline network errors.
- **Memory & Allocation Discipline:** Avoid unnecessary `.clone()` on large buffers/tensors/images, keep caches bounded, release transient buffers promptly, and preserve idle model unloading + working-set trimming (`trim_process_memory`).
- **`unsafe` Policy:** Restrict `unsafe` strictly to audited platform FFI boundaries (such as Win32 COM/Shell/DWM in `windows_impl.rs`). All `unsafe` operations must keep invariants explicit and clear inside `unsafe` blocks (Edition 2024 `unsafe-op-in-unsafe-fn`).
- **Tests:** Add targeted unit tests or UI smoke tests (`crates/ui/tests/ui_smoke.rs`) for every behavior fix or feature.

### Required Local Verification Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --release -p aqiro -- --check-headless
```

*(Note: When offline on Fedora with vendored/cached dependencies, pass `--offline`. When editing Windows code on Fedora, also verify Windows GNU cross-compilation with `./scripts/check-windows-gnu.sh`.)*

---

## F. Performance & RAM Guardrails

Because AQIRO runs alongside the user's desktop workflow:

- **Opt-In Intelli Search Scoping:** `IntelliSearchConfig::indexed_directories` defaults to empty so AQIRO never scans an entire disk with OCR/semantic models without explicit user folder selection.
- **Idle Footprint:** Keep hidden/idle UI loops at low wakeup cadence (e.g., `250ms` vs `16ms` only when actively streaming or animating), unload OCR/semantic sessions when idle, and avoid spawning visible console windows on Windows (`CREATE_NO_WINDOW`).
- **Search Path Speed:** Never invoke OCR or synchronous filesystem walks during keystroke search; retrieval reads from pre-built Tantivy and SQLite (`state.db`, `intelli.db`) indexes.
- **Performance Regression Measurement:** PRs affecting indexing, OCR/semantic inference, or UI rendering should report before/after RSS memory or latency measurements (e.g., `latency_bench` or headless RSS checks).

---

## G. Security & Privacy Requirements

- **Never log sensitive contents:** Do not emit API keys, clipboard text/screenshots, file contents, or user query secrets via `tracing` or stdout/stderr.
- **No silent outbound calls:** Respect local-only defaults; network calls belong strictly to user-configured Groq, Ollama, SerpAPI, or explicit Web Search browser launches.
- **Safe subprocesses:** Use explicit `.args([...])` arrays—never pass filenames or queries through `cmd /C` or `sh -c`.
- **Validate paths & imports:** Guard custom theme imports, folder selection, and IPC messages against traversal and invalid paths.
- **Report security bugs privately** per [`SECURITY.md`](SECURITY.md).

---

## H. Dependency, Model, & Packaging Policy

Before adding a crate to `Cargo.toml`, adding a system package dependency in `scripts/build-linux-deb.sh` / `scripts/build-linux-rpm.sh`, or changing bundled files in `assets/`:

1. Explain why existing workspace dependencies cannot cover the requirement cleanly.
2. Document exact upstream licence compatibility (`THIRD_PARTY_NOTICES.md` and `LICENSE` Section 8).
3. Verify offline/CI impact on build speed, binary size, RSS footprint, and both Windows (`x86_64-pc-windows-msvc`/`gnu`, `installer/windows/aqiro.iss`) and Linux (`.deb`/`.rpm`) builds.

Do **not** download models or binaries automatically at runtime or during build scripts.

---

## I. Commit Message Policy

Use descriptive Conventional Commit messages:

```text
feat: add folder picker window-level guard for native dialogs
fix: prevent Win32 STA COM double-uninitialize in folder picker
perf: unload idle OCR/semantic models after indexing batch
security: validate custom theme import paths
docs: update installation and release documentation for AQIRO
test: verify portal file URI percent-decoding
```

---

## J. Contributor & Maintainer Acceptance

- Every pull request must abide by [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) and [`CLA.md`](CLA.md) for distribution under [`LICENSE`](LICENSE).
- Opening a pull request is a proposal for review, not a guarantee of acceptance. Maintainers hold final discretion over merges into `test`, promotions to `main`, and versioned releases in [`.github/workflows/release.yml`](.github/workflows/release.yml).

### Recommended GitHub Repository Rules (Maintainers)

- Protect **`main`** (maintainer-only promotions from `test`, require `.github/workflows/release.yml` status checks, disallow force pushes).
- Protect **`test`** (require pull request review, require `cargo fmt`, `clippy`, and `cargo test` checks before merge, disallow force pushes).
- Enable **Private vulnerability reporting** under repository **Security** settings alongside `.github/ISSUE_TEMPLATE/security_report.md`.
