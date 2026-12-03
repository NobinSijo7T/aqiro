# Updating AQIRO

AQIRO does **not** automatically phone home, check for updates in the background, or auto-install application binaries. New versions are published directly on the official [GitHub Releases](https://github.com/NobinSijo7T/aqiro/releases) page.

---

## Updating on Windows

Before updating, check whether AQIRO is running in the system tray (`aqiro --quit` closes a running instance cleanly).

### Option A: Windows Installer (`AQIRO-Setup-<version>-x64.exe`)

1. Download the latest `AQIRO-Setup-<version>-x64.exe` and `SHA256SUMS` from [GitHub Releases](https://github.com/NobinSijo7T/aqiro/releases).
2. Verify the SHA-256 hash:

```powershell
Get-FileHash .\AQIRO-Setup-<version>-x64.exe -Algorithm SHA256
```

3. Run the new installer. It stops any running `AQIRO.exe`, updates the installation in `C:\Program Files\AQIRO\`, and preserves your user configuration, search indexes, and databases under `%LOCALAPPDATA%\AQIRO\`.

### Option B: Portable Archive (`AQIRO-Portable-<version>-x64.zip`)

1. Quit AQIRO (`aqiro --quit` or via the tray menu).
2. Download and verify `AQIRO-Portable-<version>-x64.zip`.
3. Extract the new archive over your portable folder (ensuring both `AQIRO.exe` and the bundled `assets\` directory—including themes, fonts, and local AI models—are updated together).

---

## Updating on Linux

Download the matching package for the target version from [GitHub Releases](https://github.com/NobinSijo7T/aqiro/releases), verify against `SHA256SUMS` (`sha256sum -c --ignore-missing SHA256SUMS`), and install:

```bash
# Fedora and other DNF-based distributions
sudo dnf install ./aqiro-<version>-1.x86_64.rpm

# Debian and Ubuntu
sudo apt install ./aqiro_<version>_amd64.deb
```

Both package managers upgrade `/usr/bin/aqiro`, desktop metadata, and `/usr/share/aqiro/assets/models/` cleanly while leaving your personal files under `~/.config/aqiro/` and `~/.local/share/aqiro/` untouched.

---

## Preserving & Backing Up User Data

- Upgrading preserves your configuration (`config.toml`), custom themes, stored usage/file index (`state.db`), clipboard history (`clipboard.db`), Intelli Search index (`intelli.db`), and Tantivy full-text index (`tantivy_index/`).
- Stored API keys in your OS credential manager (Windows Credential Manager / Linux Secret Service) remain intact across application updates.
- Before jumping across major versions or rolling back to an older version, back up your AQIRO data directory (`%LOCALAPPDATA%\AQIRO\` on Windows or `~/.config/aqiro/` + `~/.local/share/aqiro/` on Linux).
- After updating, you can verify headless startup & indexing health with:

```bash
aqiro --check-headless
```
