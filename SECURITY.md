# Security Policy

## Scope & Security Model

**AQIRO** is a local-first Windows and Linux desktop search launcher. It indexes filenames, optional user-selected document/image folders (**Intelli Search** with local OCR and semantic embeddings), local clipboard history, and optional web/AI workflows. Security and privacy are foundational constraints:

- **Local-only storage by default:** Settings (`config.toml`), usage/file state (`state.db`), clipboard history (`clipboard.db`), Intelli Search metadata/vectors (`intelli.db`), and Tantivy full-text indexes (`tantivy_index/`) stay on your local machine under `%LOCALAPPDATA%\AQIRO\` on Windows or `$XDG_CONFIG_HOME/aqiro/` / `$XDG_DATA_HOME/aqiro/` on Linux. AQIRO sends no analytics or telemetry.
- **On-device AI inference (no external model calls):** Intelli Search OCR (`PP-OCRv5` in `crates/ocr`) and semantic embeddings (`All-MiniLM-L6-v2` in `crates/semantic`) run entirely locally on CPU with bundled model files (`assets/models/`). Intelli Search indexes **only** folders you explicitly select.
- **Optional user-configured network features:**
  - **AI Assistant:** Requests are sent only when you invoke AI mode against an explicitly configured provider (`Groq Cloud` HTTPS API, optional `SerpAPI` web grounding, or local `Ollama`).
  - **Web Search:** Selecting a web engine opens your configured query URL in your default browser only when submitted.
  - **No automatic update polling:** AQIRO does not phone home or download updates automatically in the background.
- **OS Credential Manager for secrets:** API keys (such as Groq or SerpAPI keys) are stored via the platform `keyring` backend (Windows Credential Manager or Linux Secret Service) rather than plaintext `config.toml` or logs.
- **Local storage encryption:** AQIRO does not encrypt its local SQLite databases or Tantivy index files on disk. Protect your device with full-disk encryption (BitLocker on Windows, LUKS on Linux) and standard OS account permissions.
- **Release artifact verification:** Release builds publish combined SHA-256 checksums (`SHA256SUMS`) and report Windows Authenticode signing status per release; see [`RELEASE_PROCESS.md`](RELEASE_PROCESS.md) and [`INSTALLATION.md`](INSTALLATION.md).

---

## Reporting a Security Issue

Please use the [Security Report issue template](https://github.com/NobinSijo7T/aqiro/issues/new?template=security_report.md) (or GitHub Private Vulnerability Reporting if enabled on the repository). **GitHub Issues are public**—do not include real API keys, private clipboard entries, sensitive indexed files, personal paths, or actionable exploit payloads in public issue comments.

For any vulnerability that could expose user credentials, bypass local folder/privacy boundaries, escalate privileges, or execute arbitrary code, post only a brief non-sensitive summary through the template and request a private channel before sharing technical details or proof-of-concept steps.

### What to Include

1. AQIRO version and platform (`Windows 10/11 x64` Installer/Portable, or Linux distribution + `Wayland` / `XWayland` / `X11` session).
2. Affected subsystem (e.g., Search / Intelli Search OCR & Semantic, Clipboard, Keyring / Secrets, AI / Web Providers, Theme Import, Installer / Packaging).
3. Brief summary of potential security impact using synthetic placeholder data only.
4. Any suggested mitigation or affected crate/module, if known.

---

## Security Guidelines for Contributors

- Never log API keys, clipboard text/images, raw indexed document snippets, or personal paths via `tracing` or `println!`.
- Validate all imported file paths and inputs (such as custom theme JSON imports under `crates/theme`, folder picker outputs, and CLI/IPC commands) to guard against path traversal or oversized allocations.
- Never invoke shell interpreters (`cmd /C`, `powershell`, or `sh -c`) with untrusted user filenames, queries, or clipboard content; use explicit argument arrays (`Command::new(...).args([...])`) and native APIs (`CREATE_NO_WINDOW` on Windows).
- Respect Windows UAC boundaries (`asInvoker` manifest unless explicitly requested by user action) and Linux Wayland/X11 security boundaries.
- Maintainers may coordinate fixes privately before merging into `test` and promoting to `main`.
