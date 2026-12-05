# FindAnything Architecture

## 1. Vision & Design Philosophy
FindAnything is a lightweight, keyboard-first universal desktop productivity launcher targeting Windows 10/11 (x86_64 MSVC) while being actively developed and tested on Fedora Linux.

Core principles:
- **Zero WebView / Electron overhead**: Native Rust rendering via `eframe` + `egui` (`glow` OpenGL backend).
- **Platform isolation**: Shared domain, search, indexing, and UI code never calls OS APIs directly. All Windows and Linux implementations live in `findanything-platform` behind `#[cfg(windows)]` / `#[cfg(target_os = "linux")]`.
- **Non-blocking responsiveness**: Interactive queries run asynchronously on a Tokio runtime with generation-based cancellation so stale searches abort immediately without touching the UI thread.
- **Offline-first privacy**: All indexing, configuration, and usage history stay local in user app data (`TOML` + `SQLite`).

## 2. UI Framework & Dependency Evaluation
| Component | Selection | License | Rationale |
|---|---|---|---|
| GUI | `eframe` / `egui` 0.37 (`glow`) | MIT OR Apache-2.0 | Permissive license, frameless transparent windows, low idle RAM, fast compilation, native Linux Wayland/X11 and Windows OpenGL support, zero DSL sync boilerplate. |
| Fuzzy Matcher | `nucleo-matcher` 0.3 | MPL-2.0 | Helix-grade SIMD/UTF-32 fuzzy scoring with character match indices for UI highlighting. |
| Storage | `rusqlite` 0.43 (`bundled`) | MIT | Self-contained SQLite (no external `sqlite3.dll` required on Windows) for usage ranking and incremental metadata. |
| Global Hotkeys | `global-hotkey` 0.10 + `zbus` 5.19 | Apache-2.0 OR MIT / MIT | Native Win32 `RegisterHotKey` on Windows, X11 grab on Linux X11, and `org.freedesktop.portal.GlobalShortcuts` + GNOME shortcut helper on Linux Wayland. |
| Full-Text Index | `tantivy` 0.27 (`mmap` + `lz4-compression`) | MIT | Inverted filename/path/extension/range index with persistent Mmap storage and RAM fallback. |
| FS Watcher | `notify` 9.0 | CC0-1.0 | Native inotify (Linux) and `ReadDirectoryChangesW` (Windows) incremental batched index updates. |
| Tray Icon | `tray-icon` 0.27 | Apache-2.0 OR MIT | Native Windows system tray integration and Linux AppIndicator/X11 support where available. |
| Windows APIs | `windows` 0.58 | MIT OR Apache-2.0 | Official Microsoft Rust projections for DWM Mica/Acrylic, ShellExecute, Explorer reveal, Start Menu `.lnk` resolution, and Registry App Paths. |

*(Milestone 2 will integrate `tantivy` [MIT] for inverted full-text indexing and `notify` [CC0-1.0] for live filesystem monitoring.)*

## 3. Workspace Crate Layout
- `crates/core` (`findanything-core`): Shared result/query/action models, TOML configuration & appearance tokens, query syntax parser (`app:`, `file:`, `ext:`, `path:`, `size:`, `modified:`, `-exclude`), and SQLite usage store.
- `crates/platform` (`findanything-platform`): OS-specific abstractions for hotkey registration, application discovery (Start Menu `.lnk` + Registry on Windows; XDG `.desktop` on Linux), file/app execution, reveal in file manager, clipboard text copy, window transparency/Mica backdrop hooks, and Linux IPC toggle socket.
- `crates/indexer` (`findanything-indexer`): Bounded background directory scanner with exclusion rules, extension/size/mtime metadata tracking, and thread-safe in-memory snapshot for sub-10ms filename/path search.
- `crates/providers` (`findanything-providers`): `SearchProvider` implementations (`AppProvider`, `FileProvider`, with future providers in subsequent milestones).
- `crates/search` (`findanything-search`): Concurrent async `SearchEngine`, `nucleo-matcher` fuzzy ranking, usage boost fusion, and cancellation.
- `crates/ui` (`findanything-ui`): Floating rounded Spotlight/Raycast-inspired UI, dark/light themes, character match highlighting, category filter pills, preview/action drawer, and live Settings view.
- `crates/app` (`findanything`): Binary entry point, CLI flags (`--toggle`, `--show`, `--hidden`, `--settings`), Tokio runtime orchestration, hotkey/tray event loop.

## IntelliSearch process boundary

The launcher starts a hidden `--intelli-worker` child process for OCR, document
embedding, queue management, and index writes. The child is the sole writer for
`intelli.db` and `intelli_tantivy/`; the UI opens SQLite read-only and Tantivy
without a writer. SQLite WAL allows the UI to read committed rows while the
worker continues writing, and the UI reloads Tantivy's reader to see committed
segments. The UI and child exchange worker commands and status snapshots over
newline-delimited JSON on the child's standard input/output. Semantic query
embedding requests use the same channel and run in the worker process, keeping
native inference out of the UI process. The files remain in the user's local
AQIRO data directory and are available to the UI immediately after commit.
