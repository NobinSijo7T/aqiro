# Installing AQIRO

AQIRO currently targets **64-bit Windows (10/11)** and **64-bit Linux (Fedora/RPM and Debian/Ubuntu DEB)** systems. Official release packages are published on the [GitHub Releases](https://github.com/NobinSijo7T/aqiro/releases) page.

Each release includes a combined `SHA256SUMS` file so you can verify download integrity before installing.

---

## Windows (10 / 11 x64)

Choose either the Windows Installer or the Portable Archive from the desired release:

### Option A: Windows Installer (`AQIRO-Setup-<version>-x64.exe`)

1. Download `AQIRO-Setup-<version>-x64.exe` from [GitHub Releases](https://github.com/NobinSijo7T/aqiro/releases).
2. *(Optional)* Verify its SHA-256 checksum against `SHA256SUMS` in PowerShell:

```powershell
Get-FileHash .\AQIRO-Setup-<version>-x64.exe -Algorithm SHA256
```

3. Run `AQIRO-Setup-<version>-x64.exe` and follow the setup wizard:
   - Installs to `C:\Program Files\AQIRO\` (with Start Menu shortcuts and an optional Desktop shortcut).
   - Runs under standard-user permissions (`asInvoker` manifest) once installed.
   - Note: If a release was built without an Authenticode signing certificate configured (see the release notes), Windows SmartScreen may warn on first launch; verify the checksum before proceeding.

### Option B: Portable Archive (`AQIRO-Portable-<version>-x64.zip`)

1. Download `AQIRO-Portable-<version>-x64.zip` and verify its SHA-256 checksum against `SHA256SUMS`.
2. Extract the entire archive into a persistent directory (for example `C:\Tools\AQIRO\`).
3. Keep `AQIRO.exe` together with the bundled `assets\` directory (which contains bundled fonts, themes, icons, and the local PP-OCRv5 / All-MiniLM-L6-v2 models) and run `AQIRO.exe`.

---

## Linux (x86_64)

Download the package matching your distribution from [GitHub Releases](https://github.com/NobinSijo7T/aqiro/releases), optionally verify against `SHA256SUMS` (`sha256sum -c --ignore-missing SHA256SUMS`), and install:

```bash
# Fedora and other DNF-based distributions
sudo dnf install ./aqiro-<version>-1.x86_64.rpm

# Debian and Ubuntu
sudo apt install ./aqiro_<version>_amd64.deb
```

Replace `<version>` with the exact release version (for example `0.1.0`). Packages install:

- Binary: `/usr/bin/aqiro`
- Desktop entry & icon: `/usr/share/applications/aqiro.desktop` and `/usr/share/pixmaps/aqiro.png`
- Bundled local AI models (`PP-OCRv5` & `All-MiniLM-L6-v2`): `/usr/share/aqiro/assets/models/`
- Documentation & notices: `/usr/share/doc/aqiro/`

---

## Building From Source

For Fedora Workstation (40+) or cross-compiling Windows builds from Linux, see the dependency and build instructions in [`README.md`](README.md) and [`CONTRIBUTING.md`](CONTRIBUTING.md).

---

## User Data, Privacy, and Uninstalling

- **Windows data directory:** `%LOCALAPPDATA%\AQIRO\` (`config.toml`, `themes\`, `state.db`, `clipboard.db`, `intelli.db`, `tantivy_index\`, and rotating `logs\`).
- **Linux data & config directories:** `$XDG_CONFIG_HOME/aqiro/` (usually `~/.config/aqiro/`) and `$XDG_DATA_HOME/aqiro/` (usually `~/.local/share/aqiro/`).
- **Preserved across upgrades:** Installing or upgrading AQIRO keeps your settings, indexed data, and clipboard history intact.
- **Uninstalling on Windows:** Running the Windows uninstaller stops AQIRO cleanly and prompts whether to keep or remove `%LOCALAPPDATA%\AQIRO\`.
- For network, credential storage, and local AI privacy details, see [`SECURITY.md`](SECURITY.md) and [`UPDATING.md`](UPDATING.md).
