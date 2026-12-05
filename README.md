<p align="center">
  <img src="assets/banner.png" alt="AQIRO banner" width="100%">
</p>

# AQIRO

> *"Everything, one search away."*

<p align="center">
  <video src="[assets/demo.mp4](https://github.com/user-attachments/assets/8527ce88-ea2b-48a8-b39c-e8fca9bfb837)" controls width="720" aria-label="AQIRO demo"></video>
  
</p>

<p align="center">
  <a href="https://github.com/NobinSijo7T/aqiro/releases/latest"><img src="assets/buttons/download.svg" alt="Download AQIRO" height="46"></a>
  &nbsp;&nbsp;
  <a href="https://buymeacoffee.com/nobinsijo3m"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Buy Me A Coffee" height="46"></a>
</p>

A lightweight, customizable Windows 10/11 and Linux productivity search launcher written in Rust (`eframe`/`egui` + `tantivy` + `nucleo-matcher` + `notify` + `SQLite` + native Windows APIs), developed on Fedora Linux.

## Tech Stack

<table>
  <thead>
    <tr><th>Logo</th><th>Technology</th><th>Role</th></tr>
  </thead>
  <tbody>
    <tr><td><img src="https://cdn.simpleicons.org/rust" alt="Rust logo" width="32"></td><td>Rust</td><td>Core language</td></tr>
    <tr><td><img src="https://cdn.simpleicons.org/sqlite" alt="SQLite logo" width="32"></td><td>SQLite</td><td>Local data storage</td></tr>
    <tr><td><img src="https://cdn.simpleicons.org/ollama" alt="Ollama logo" width="32"></td><td>Ollama</td><td>Optional local LLM runtime for AI chat</td></tr>
    <tr><td>—</td><td><strong>egui / eframe</strong></td><td>Cross-platform desktop UI</td></tr>
    <tr><td>—</td><td><strong>Tantivy</strong></td><td>Full-text search indexing</td></tr>
    <tr><td>—</td><td><strong>nucleo-matcher</strong></td><td>Fuzzy matching for fast search</td></tr>
    <tr><td>—</td><td><strong>PP-OCRv5</strong> and <strong>All-MiniLM-L6-v2</strong></td><td>On-device OCR and semantic search models</td></tr>
  </tbody>
</table>

## Search Speed & Memory

Search time and RAM use depend on the computer, storage speed, file set, and whether local AI models are loaded. The Windows figure below is a published hands-on observation, not a controlled benchmark; AQIRO and Windows File Manager have not yet been compared on the same machine and file set.

| Operation | Windows File Manager | AQIRO |
|---|---:|---:|
| File-name search | **A couple of seconds** in one hands-on test ([How-To Geek](https://www.howtogeek.com/windows-11-file-explorer-fixes-not-worth-the-trade-off/)); hardware and test conditions differ | Synthetic 25,000-file benchmark is required to stay under **0.10 seconds** (p95); this is a benchmark target, not a published real-world result |

### AQIRO RAM Usage

| Activity | RAM usage |
|---|---:|
| Idle | 8–15 MB |
| Regular file indexing | 50–85 MB |
| Intelli Search indexing | Around 150 MB |
| File search | 60–90 MB |
| OCR text extraction | 120–160 MB |

<blockquote>
<strong>NOTE</strong><br><br>
Intelli Search indexing can take time depending on how many files are in the folders selected for Intelli indexing, since it extracts text and builds OCR and semantic data. Regular file indexing is comparatively fast.
</blockquote>

## Privacy-First & On-Device Local AI

AQIRO is designed around **local inference and offline privacy** so your files, screenshots, and queries stay on your machine:

- **Intelli Search (100% Local AI):** Uses bundled on-device **PP-OCRv5** text recognition (`crates/ocr`) and quantized **All-MiniLM-L6-v2** semantic embeddings (`crates/semantic`) directly on CPU to search inside PDFs, images, screenshots, and documents—with **zero external API calls**. Indexing is strictly opt-in per chosen folder, and local models unload automatically when idle to keep RAM low.
- **Clipboard History & Local Screenshot Text Extraction:** Capture text and screenshots cleanly, auto-paste to active inputs, and extract selectable text from screenshots offline on-device.
- **Local AI Chat with Ollama:** Built for private local LLM inference via **Ollama** (`http://localhost:11434`) right on your PC—no cloud account or API keys needed. *(Optional cloud providers remain completely inactive unless explicitly configured by you.)*
- **Zero Telemetry & Local Storage:** Settings, SQLite databases (`state.db`, `clipboard.db`, `intelli.db`), Tantivy indexes, and OS Credential Manager keys stay local (`%LOCALAPPDATA%\AQIRO\` on Windows, XDG directories on Linux) with no analytics or background update polling.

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

## Creating & Importing Custom Themes (JSON)

Custom themes appear alongside built-in themes inside **Settings → Appearance → Themes Collection**.

### Quick Start (Recommended)

1. Open **Settings → Appearance → Theme Import & Export**.
2. Click **EXPORT ACTIVE THEME JSON** — AQIRO copies a complete JSON template to your clipboard and writes `<active_theme_id>.export.json` to your custom themes directory:
   - **Windows**: `%LOCALAPPDATA%\AQIRO\config\themes\`
   - **Linux**: `$XDG_CONFIG_HOME/aqiro/themes/` (usually `~/.config/aqiro/themes/`)
3. Change `id`, `name`, colors, or pattern settings, then either:
   - Paste the JSON (or enter the `.json` file path) into **Theme Import & Export** and click **IMPORT THEME**, or
   - Save `<your_theme_id>.json` in your custom themes directory (loaded automatically on startup).

---

### Bundle Structure & Validation Rules

Every custom theme uses the `aqiro-theme` bundle format (`schema_version: 2`, max file size **256 KB**):

- **Colors**: `#RRGGBB` or `#RRGGBBAA` hex strings.
- **`definition.id`**: `2–48` characters, lowercase `a–z`, `0–9`, `_`, and `-` only (no `/`, `\`, or `..`). If an imported ID matches a built-in theme ID (`kage_protocol`, `matcha_mist`, `mochi_bloom`, `showa_afterglow`, `sumi_no_kaze`, `aqiro_classic`), it is automatically prefixed with `custom_`.
- **Lengths & Variants**: `name` (`1–80` chars), `subtitle` (`<= 120` chars), `description` (`<= 240` chars); at least one of `supports_light` or `supports_dark` must be `true`.
- **Bounds**:
  - `default_pattern_opacity`: `0.0..=0.6`
  - `effect.opacity`: `0.3..=1.0`
  - `effect.corner_radius`: `0.0..=32.0`
  - `motion.duration_fast`, `duration_normal`, `duration_slow`: `0.0..=2.0` (seconds)
- **Enum Values**:
  - `default_polarity`: `"light"` or `"dark"`
  - `default_pattern`: `"seigaiha"`, `"asanoha"`, `"ink_wash"`, `"bamboo"`, `"paper_grain"`, `"retro_grid"`, `"mochi_circles"`, `"brushstroke"`, `"none"`, or `"theme_default"`
  - `motion.easing_standard` / `easing_enter` / `easing_exit`: `"cubic_out"`, `"quart_out"`, `"linear"`, or `"soft_spring"`
- **Accessibility**: On import, AQIRO runs `ContrastValidator` across both `dark` and `light` token blocks so text, controls, and focus indicators always meet readable contrast ratios.

---

### CUSTOM THEME

Use this example as a starting point for your own design. Edit the colors, patterns, and other theme settings, then save the JSON and import it in **Settings → Appearance → Theme Import & Export** to customize AQIRO. You can also paste the JSON directly into that screen.

<details>
<summary>View and customize the example JSON</summary>

```json
{
  "schema_version": 2,
  "kind": "aqiro-theme",
  "definition": {
    "id": "kyoto_dusk",
    "name": "Kyoto Dusk",
    "subtitle": "Twilight Cedar & Lantern",
    "description": "Warm indigo twilight with lantern amber highlights.",
    "default_polarity": "dark",
    "supports_light": true,
    "supports_dark": true,
    "default_pattern": "seigaiha",
    "default_pattern_opacity": 0.12,
    "adaptive_compatible": true,
    "is_builtin": false,
    "dark": {
      "is_dark": true,
      "background": {
        "primary": "#14161F",
        "secondary": "#1C1F2B",
        "tertiary": "#242838",
        "overlay": "#14161FE6",
        "wallpaper_tint": "#00000000"
      },
      "surface": {
        "default": "#1C1F2B",
        "elevated": "#262A3B",
        "hover": "#2E3347",
        "active": "#383E56",
        "selected": "#3D2B24",
        "disabled": "#1A1C26"
      },
      "text": {
        "primary": "#F4EFE6",
        "secondary": "#B4B0A8",
        "muted": "#8C8984",
        "inverse": "#FFFFFF",
        "accent": "#E88450"
      },
      "accent": {
        "primary": "#E88450",
        "secondary": "#7CA89E",
        "tertiary": "#C4634A",
        "subtle": "#3D2B24"
      },
      "border": {
        "default": "#34394E",
        "subtle": "#272B3B",
        "focus": "#E88450",
        "active": "#E88450"
      },
      "control": {
        "background": "#262A3B",
        "hover": "#31364C",
        "active": "#E88450",
        "disabled": "#1C1F2B",
        "focus": "#E88450"
      },
      "search": {
        "background": "#1C1F2B",
        "border": "#34394E",
        "text": "#F4EFE6",
        "placeholder": "#8C8984",
        "icon": "#E88450",
        "focus": "#E88450",
        "selection": "#3D2B24"
      },
      "result": {
        "background": "#14161F",
        "hover": "#262A3B",
        "selected": "#3D2B24",
        "title": "#F4EFE6",
        "description": "#B4B0A8",
        "icon_background": "#262A3B"
      },
      "effect": {
        "shadow": "#00000066",
        "blur": 0.0,
        "glow": "#E8845040",
        "opacity": 1.0,
        "corner_radius": 6.0,
        "capsule_radius": 18.0
      },
      "motion": {
        "duration_fast": 0.11,
        "duration_normal": 0.2,
        "duration_slow": 0.32,
        "easing_standard": "cubic_out",
        "easing_enter": "quart_out",
        "easing_exit": "cubic_out"
      },
      "status": {
        "error": "#E05A5A",
        "warning": "#E0A44B",
        "success": "#5CB87A",
        "info": "#5CA0D8"
      }
    },
    "light": {
      "is_dark": false,
      "background": {
        "primary": "#FAF6EE",
        "secondary": "#F1EAE0",
        "tertiary": "#E7DDD0",
        "overlay": "#FAF6EEE6",
        "wallpaper_tint": "#00000000"
      },
      "surface": {
        "default": "#F1EAE0",
        "elevated": "#FFFFFF",
        "hover": "#EAE1D4",
        "active": "#E0D4C4",
        "selected": "#F3DFD3",
        "disabled": "#EDE7DD"
      },
      "text": {
        "primary": "#232530",
        "secondary": "#5E5A55",
        "muted": "#7B7670",
        "inverse": "#FFFFFF",
        "accent": "#B85124"
      },
      "accent": {
        "primary": "#B85124",
        "secondary": "#43756C",
        "tertiary": "#8F4035",
        "subtle": "#F3DFD3"
      },
      "border": {
        "default": "#D6CBBF",
        "subtle": "#E6DDD2",
        "focus": "#B85124",
        "active": "#B85124"
      },
      "control": {
        "background": "#EFE8DD",
        "hover": "#E6DDD0",
        "active": "#B85124",
        "disabled": "#F5F0E8",
        "focus": "#B85124"
      },
      "search": {
        "background": "#FFFFFF",
        "border": "#D6CBBF",
        "text": "#232530",
        "placeholder": "#7B7670",
        "icon": "#B85124",
        "focus": "#B85124",
        "selection": "#F3DFD3"
      },
      "result": {
        "background": "#FAF6EE",
        "hover": "#F1EAE0",
        "selected": "#F3DFD3",
        "title": "#232530",
        "description": "#5E5A55",
        "icon_background": "#EFE8DD"
      },
      "effect": {
        "shadow": "#2325301F",
        "blur": 0.0,
        "glow": "#B8512433",
        "opacity": 1.0,
        "corner_radius": 6.0,
        "capsule_radius": 18.0
      },
      "motion": {
        "duration_fast": 0.11,
        "duration_normal": 0.2,
        "duration_slow": 0.32,
        "easing_standard": "cubic_out",
        "easing_enter": "quart_out",
        "easing_exit": "cubic_out"
      },
      "status": {
        "error": "#B93838",
        "warning": "#9C6514",
        "success": "#2D7A4A",
        "info": "#2C6396"
      }
    }
  }
}
```

</details>
