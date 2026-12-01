# FindAnything Implementation Plan

## Milestone 1: Foundation (Completed)
- [x] Evaluate Fedora environment, Rust toolchain, system libraries, and crate licenses
- [x] Workspace layout & Cargo configuration (`core`, `platform`, `indexer`, `providers`, `search`, `ui`, `app`)
- [x] `findanything-core`: Config + theme tokens, unified `SearchResult`/`ResultAction` model, extensible query parser, SQLite usage frequency store
- [x] `findanything-platform`: Global hotkey (`Alt+Space` on Windows/X11, XDG `GlobalShortcuts` portal + GNOME shortcut helper + `--toggle` IPC on Wayland), app discovery (`.desktop` on Linux, Start Menu `.lnk` + Registry on Windows), native file actions, Windows DWM Mica/Acrylic backdrop hook
- [x] `findanything-indexer`: Bounded background file/folder walker with exclusion rules and fast snapshot queries
- [x] `findanything-providers` & `findanything-search`: `AppProvider` + `FileProvider` + async cancellable `SearchEngine` with `nucleo-matcher` and usage ranking
- [x] `findanything-ui`: Spotlight/Raycast-inspired floating launcher with character match highlighting, category tabs, preview & action panel, remembered window position, `egui` UI frame tests, and interactive Settings view
- [x] Verification: `cargo fmt`, `cargo clippy -D warnings`, workspace unit/integration tests, `x86_64-pc-windows-gnu` `.exe` build

## Milestone 2: Search Engine & Live Indexing (Completed)
- [x] Integrate `tantivy` inverted index for scalable multi-hundred-thousand-file indexing (with persistent Mmap directory & RAM fallback)
- [x] Integrate `notify` filesystem watcher with batched debouncing for incremental updates without full rescans
- [x] Add wildcard & boolean (`AND`/`OR`/`NOT`/parentheses) query evaluation + 25k-file latency benchmark (<100ms p95 target)

## Milestone 3: Content Search & OCR
- Text extraction for PDF, DOCX, XLSX, PPTX, Markdown, code, CSV, JSON, XML, HTML, RTF
- Background OCR abstraction (`Windows.Media.Ocr` on Windows; pluggable local OCR engine on Linux)
- Snippet extraction, content match highlighting, and rich document/image preview pane

## Milestone 4: Productivity Providers
- Opt-in clipboard history provider (text/image/file, sensitive app exclusions, pause/retention)
- Recent activity provider, Windows Settings & control panel shortcuts, Web search shortcuts (`g `, `ddg `, `yt `), Developer search (Git repos, code, env vars), Command execution with confirmation

## Milestone 5: Deep Customization & Profiles
- Profiles (Work, Personal, Development, Study) with independent scopes, themes, shortcuts, and ranking weights
- Full hotkey remapper, custom aliases UI, config import/export

## Milestone 6: Plugin Architecture
- JSON-RPC 2.0 over local IPC (named pipes on Windows, Unix domain sockets on Linux)
- Manifest & permission model, timeouts, process isolation, Plugin Manager UI, example plugin

## Milestone 7: Windows Release & CI/CD
- GitHub Actions MSVC build, Inno Setup / WiX installer, portable ZIP, SHA-256 checksums, optional Authenticode signing, Windows integration tests
