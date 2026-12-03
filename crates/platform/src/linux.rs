use crate::actions::ActionOutcome;
use crate::app_discovery::DiscoveredApp;
use crate::error::{PlatformError, Result};
use crate::ipc::IpcCommand;
use crate::startup::StartupRegistrationState;
use crate::wallpaper::{WallpaperDescriptor, build_wallpaper_source_key};
use aqiro_core::ActionKind;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use walkdir::WalkDir;

pub struct UnixIpcGuard {
    socket_path: PathBuf,
}

impl Drop for UnixIpcGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

fn ipc_socket_path() -> PathBuf {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        PathBuf::from(runtime_dir).join("aqiro.sock")
    } else {
        let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
        PathBuf::from(format!("/tmp/aqiro-{user}.sock"))
    }
}

pub fn start_ipc_listener(sender: Sender<IpcCommand>) -> Option<UnixIpcGuard> {
    let socket_path = ipc_socket_path();
    let _ = std::fs::remove_file(&socket_path);
    let listener = match UnixListener::bind(&socket_path) {
        Ok(l) => l,
        Err(err) => {
            tracing::warn!(?err, path = %socket_path.display(), "failed to bind IPC socket");
            return None;
        }
    };

    std::thread::Builder::new()
        .name("aqiro-ipc".to_string())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buf = [0_u8; 32];
                if let Ok(n) = stream.read(&mut buf) {
                    let msg = String::from_utf8_lossy(&buf[..n]);
                    let cmd = match msg.trim() {
                        "toggle" => Some(IpcCommand::Toggle),
                        "show" => Some(IpcCommand::Show),
                        "settings" => Some(IpcCommand::OpenSettings),
                        "quit" => Some(IpcCommand::Quit),
                        _ => None,
                    };
                    if let Some(cmd) = cmd {
                        let _ = sender.send(cmd);
                    }
                }
            }
        })
        .ok()?;

    Some(UnixIpcGuard { socket_path })
}

pub fn send_ipc_command(cmd: IpcCommand) -> bool {
    let socket_path = ipc_socket_path();
    let Ok(mut stream) = UnixStream::connect(&socket_path) else {
        return false;
    };
    let payload = match cmd {
        IpcCommand::Toggle => b"toggle".as_slice(),
        IpcCommand::Show => b"show".as_slice(),
        IpcCommand::OpenSettings => b"settings".as_slice(),
        IpcCommand::Quit => b"quit".as_slice(),
    };
    stream.write_all(payload).is_ok()
}

pub fn discover_applications() -> Vec<DiscoveredApp> {
    let mut dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
    ];

    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local/share/applications"));
        dirs.push(home.join(".local/share/flatpak/exports/share/applications"));
    }

    let mut seen_ids = HashSet::new();
    let mut apps = Vec::new();

    for dir in dirs {
        if !dir.exists() {
            continue;
        }
        for entry in WalkDir::new(&dir).max_depth(3).into_iter().flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Some(app) = parse_desktop_file(path)
                && seen_ids.insert(app.id.clone())
            {
                apps.push(app);
            }
        }
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

fn parse_desktop_file(path: &Path) -> Option<DiscoveredApp> {
    let content = std::fs::read_to_string(path).ok()?;
    let mut in_desktop_entry = false;
    let mut name: Option<String> = None;
    let mut generic_name: Option<String> = None;
    let mut exec_raw: Option<String> = None;
    let mut icon: Option<String> = None;
    let mut working_dir: Option<PathBuf> = None;
    let mut no_display = false;
    let mut hidden = false;
    let mut entry_type: Option<String> = None;

    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        match key {
            "Type" => entry_type = Some(val.to_string()),
            "Name" if name.is_none() => name = Some(val.to_string()),
            "GenericName" if generic_name.is_none() => generic_name = Some(val.to_string()),
            "Exec" => exec_raw = Some(val.to_string()),
            "Icon" => icon = Some(val.to_string()),
            "Path" if !val.is_empty() => working_dir = Some(PathBuf::from(val)),
            "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if no_display || hidden || entry_type.as_deref() != Some("Application") {
        return None;
    }

    let name = name?;
    let exec_raw = exec_raw?;
    let mut parts = split_exec_line(&exec_raw);
    if parts.is_empty() {
        return None;
    }
    let executable = PathBuf::from(parts.remove(0));
    let id = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| name.clone());

    Some(DiscoveredApp {
        id,
        name,
        generic_name,
        executable,
        args: parts,
        working_dir,
        icon_hint: icon,
        source_path: path.to_path_buf(),
    })
}

fn split_exec_line(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut quote_char = '"';

    for ch in raw.chars() {
        if in_quotes {
            if ch == quote_char {
                in_quotes = false;
            } else {
                current.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quotes = true;
            quote_char = ch;
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                push_cleaned_arg(&mut out, std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        push_cleaned_arg(&mut out, current);
    }
    out
}

fn push_cleaned_arg(out: &mut Vec<String>, token: String) {
    if matches!(
        token.as_str(),
        "%f" | "%F" | "%u" | "%U" | "%i" | "%c" | "%k" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m"
    ) {
        return;
    }
    out.push(token);
}

pub fn execute_action(kind: &ActionKind) -> Result<ActionOutcome> {
    match kind {
        ActionKind::LaunchApp {
            executable,
            args,
            working_dir,
            run_as_admin,
        } => {
            let mut cmd = if *run_as_admin {
                let mut c = Command::new("pkexec");
                c.arg(executable);
                c
            } else {
                Command::new(executable)
            };
            cmd.args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if let Some(dir) = working_dir
                && dir.exists()
            {
                cmd.current_dir(dir);
            }
            cmd.spawn()?;
            Ok(ActionOutcome::Launched(executable.display().to_string()))
        }
        ActionKind::OpenPath { path } | ActionKind::OpenWith { path } => {
            Command::new("xdg-open")
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            Ok(ActionOutcome::Launched(path.display().to_string()))
        }
        ActionKind::RevealInFileManager { path } => {
            let uri = format!("file://{}", path.display());
            let dbus_ok = Command::new("dbus-send")
                .args([
                    "--session",
                    "--dest=org.freedesktop.FileManager1",
                    "--type=method_call",
                    "/org/freedesktop/FileManager1",
                    "org.freedesktop.FileManager1.ShowItems",
                    &format!("array:string:{uri}"),
                    "string:",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);

            if !dbus_ok {
                let target = if path.is_dir() {
                    path.as_path()
                } else {
                    path.parent().unwrap_or(path.as_path())
                };
                Command::new("xdg-open")
                    .arg(target)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()?;
            }
            Ok(ActionOutcome::Launched(path.display().to_string()))
        }
        ActionKind::CopyText { text } => {
            copy_text_linux(text);
            Ok(ActionOutcome::CopiedToClipboard(text.clone()))
        }
        ActionKind::DeletePath { path } => {
            let gio_ok = Command::new("gio")
                .arg("trash")
                .arg(path)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !gio_ok {
                if path.is_dir() {
                    std::fs::remove_dir_all(path)?;
                } else {
                    std::fs::remove_file(path)?;
                }
            }
            Ok(ActionOutcome::Deleted(path.display().to_string()))
        }
        ActionKind::OpenUrl { url } => {
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err(PlatformError::ActionFailed(
                    "only http/https URLs are supported".to_string(),
                ));
            }
            Command::new("xdg-open")
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            Ok(ActionOutcome::Launched(url.clone()))
        }
    }
}

fn copy_text_linux(text: &str) {
    for (bin, args) in [
        ("wl-copy", &[][..]),
        ("xclip", &["-selection", "clipboard"][..]),
        ("xsel", &["--clipboard", "--input"][..]),
    ] {
        if let Ok(mut child) = Command::new(bin)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            return;
        }
    }
}

pub fn install_gnome_shortcut_binding(spec: &str) -> Result<String> {
    let exe = std::env::current_exe()?;
    let binding = to_gsettings_accel(spec);
    let slot_path = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/aqiro/";
    let schema = "org.gnome.settings-daemon.plugins.media-keys";

    let existing_out = Command::new("gsettings")
        .args(["get", schema, "custom-keybindings"])
        .output()?;
    if !existing_out.status.success() {
        return Err(PlatformError::ActionFailed(
            "gsettings unavailable (not running GNOME desktop)".to_string(),
        ));
    }

    let existing = String::from_utf8_lossy(&existing_out.stdout)
        .trim()
        .to_string();
    let updated_list = if existing == "@as []" || existing.is_empty() {
        format!("['{slot_path}']")
    } else if existing.contains(slot_path) {
        existing
    } else if let Some(prefix) = existing.strip_suffix(']') {
        format!("{prefix}, '{slot_path}']")
    } else {
        format!("['{slot_path}']")
    };

    let slot_schema = format!("{schema}.custom-keybinding:{slot_path}");
    let cmd_str = format!("{} --toggle", exe.display());

    for args in [
        vec!["set", schema, "custom-keybindings", &updated_list],
        vec!["set", &slot_schema, "name", "AQIRO Launcher"],
        vec!["set", &slot_schema, "command", &cmd_str],
        vec!["set", &slot_schema, "binding", &binding],
    ] {
        let status = Command::new("gsettings").args(&args).status()?;
        if !status.success() {
            return Err(PlatformError::ActionFailed(format!(
                "gsettings command failed: {:?}",
                args
            )));
        }
    }

    Ok(format!(
        "Installed GNOME shortcut '{binding}' -> `{cmd_str}`"
    ))
}

fn to_gsettings_accel(spec: &str) -> String {
    let mut mods = String::new();
    let mut key = "space".to_string();
    for raw in spec.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "alt" | "option" => mods.push_str("<Alt>"),
            "ctrl" | "control" => mods.push_str("<Control>"),
            "shift" => mods.push_str("<Shift>"),
            "super" | "meta" | "win" | "cmd" => mods.push_str("<Super>"),
            k => key = k.to_ascii_lowercase(),
        }
    }
    format!("{mods}{key}")
}

fn autostart_dir() -> Result<PathBuf> {
    if let Some(cfg) = std::env::var_os("XDG_CONFIG_HOME") {
        return Ok(PathBuf::from(cfg).join("autostart"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        return Ok(PathBuf::from(home).join(".config/autostart"));
    }
    Err(PlatformError::ActionFailed(
        "could not determine XDG autostart directory".to_string(),
    ))
}

pub fn set_launch_at_login_in(dir: &Path, enabled: bool) -> Result<StartupRegistrationState> {
    let desktop_file = dir.join("aqiro.desktop");
    if enabled {
        std::fs::create_dir_all(dir)?;
        let exe = std::env::current_exe()?;
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=AQIRO\nComment=Everything, one search away.\nExec=\"{}\" --hidden\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        std::fs::write(&desktop_file, body)?;
        Ok(StartupRegistrationState::Enabled(format!(
            "Linux XDG autostart registered at {}",
            desktop_file.display()
        )))
    } else {
        if desktop_file.exists() {
            std::fs::remove_file(&desktop_file)?;
        }
        Ok(StartupRegistrationState::Disabled(
            "Autostart entry removed".to_string(),
        ))
    }
}

pub fn set_launch_at_login(enabled: bool) -> Result<StartupRegistrationState> {
    let dir = autostart_dir()?;
    set_launch_at_login_in(&dir, enabled)
}

pub fn query_launch_at_login() -> Result<StartupRegistrationState> {
    let dir = autostart_dir()?;
    let desktop_file = dir.join("aqiro.desktop");
    if desktop_file.exists() {
        Ok(StartupRegistrationState::Enabled(format!(
            "Linux XDG autostart active at {}",
            desktop_file.display()
        )))
    } else {
        Ok(StartupRegistrationState::Disabled(
            "Autostart is disabled".to_string(),
        ))
    }
}

pub fn prefers_reduced_motion() -> bool {
    let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    String::from_utf8_lossy(&out.stdout).trim() == "false"
}

pub fn query_desktop_wallpaper(
    prefer_dark: bool,
    _selected_monitor: Option<usize>,
) -> WallpaperDescriptor {
    // 1. GNOME / Cinnamon / Budgie via gsettings
    if let Some(desc) = try_gsettings_wallpaper(prefer_dark) {
        return desc;
    }

    // 2. KDE Plasma wallpaper config
    if let Some(desc) = try_kde_wallpaper() {
        return desc;
    }

    // 3. XFCE desktop backdrop
    if let Some(desc) = try_xfce_wallpaper() {
        return desc;
    }

    WallpaperDescriptor::unavailable(
        "Automatic desktop wallpaper detection is unavailable for this Linux session. Choose a manual image instead.",
        false,
    )
}

fn try_gsettings_wallpaper(prefer_dark: bool) -> Option<WallpaperDescriptor> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let desktop_lower = desktop.to_ascii_lowercase();
    if !(desktop_lower.contains("gnome")
        || desktop_lower.contains("unity")
        || desktop_lower.contains("cinnamon")
        || desktop_lower.contains("budgie")
        || desktop_lower.is_empty())
    {
        return None;
    }

    let keys = if prefer_dark {
        ["picture-uri-dark", "picture-uri"]
    } else {
        ["picture-uri", "picture-uri-dark"]
    };

    for key in keys {
        let Ok(out) = Command::new("gsettings")
            .args(["get", "org.gnome.desktop.background", key])
            .output()
        else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let raw = String::from_utf8_lossy(&out.stdout);
        let unquoted = raw.trim().trim_matches('\'').trim_matches('"');
        if let Some(path) = parse_file_uri(unquoted)
            && path.is_file()
        {
            return Some(WallpaperDescriptor {
                source_key: build_wallpaper_source_key(&path),
                path: Some(path),
                monitor_label: "GNOME Desktop".to_string(),
                status_detail: format!("Wallpaper detected (gsettings {key})"),
                auto_detection_available: true,
            });
        }
    }
    None
}

fn try_kde_wallpaper() -> Option<WallpaperDescriptor> {
    let cfg_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    let plasma_cfg = cfg_home.join("plasma-org.kde.plasma.desktop-appletsrc");
    let raw = std::fs::read_to_string(plasma_cfg).ok()?;
    for line in raw.lines() {
        if let Some(val) = line.trim().strip_prefix("Image=")
            && let Some(path) = parse_file_uri(val.trim())
            && path.is_file()
        {
            return Some(WallpaperDescriptor {
                source_key: build_wallpaper_source_key(&path),
                path: Some(path),
                monitor_label: "KDE Plasma".to_string(),
                status_detail: "Wallpaper detected (KDE Plasma config)".to_string(),
                auto_detection_available: true,
            });
        }
    }
    None
}

fn try_xfce_wallpaper() -> Option<WallpaperDescriptor> {
    let out = Command::new("xfconf-query")
        .args(["-c", "xfce4-desktop", "-l", "-v"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        if line.contains("last-image")
            && let Some((_, path_part)) = line.split_once(char::is_whitespace)
            && let Some(path) = parse_file_uri(path_part.trim())
            && path.is_file()
        {
            return Some(WallpaperDescriptor {
                source_key: build_wallpaper_source_key(&path),
                path: Some(path),
                monitor_label: "XFCE Desktop".to_string(),
                status_detail: "Wallpaper detected (xfconf)".to_string(),
                auto_detection_available: true,
            });
        }
    }
    None
}

fn parse_file_uri(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_scheme = trimmed.strip_prefix("file://").unwrap_or(trimmed);
    let mut decoded = String::with_capacity(without_scheme.len());
    let bytes = without_scheme.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(byte) = u8::from_str_radix(hex_str, 16)
        {
            decoded.push(byte as char);
            i += 3;
            continue;
        }
        decoded.push(bytes[i] as char);
        i += 1;
    }
    Some(PathBuf::from(decoded))
}

pub struct LinuxWallpaperWatcher {
    stop_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    child_pid: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

impl Drop for LinuxWallpaperWatcher {
    fn drop(&mut self) {
        self.stop_flag
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let pid = self.child_pid.load(std::sync::atomic::Ordering::SeqCst);
        if pid > 0 {
            let _ = Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

pub fn start_wallpaper_watcher(
    tx: Sender<WallpaperDescriptor>,
    prefer_dark: bool,
    selected_monitor: Option<usize>,
) -> Option<LinuxWallpaperWatcher> {
    if !query_desktop_wallpaper(prefer_dark, selected_monitor).auto_detection_available {
        return None;
    }
    let stop_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let child_pid = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let stop_clone = stop_flag.clone();
    let pid_clone = child_pid.clone();

    // Use `dconf watch` on GNOME (zero polling); exits cleanly if dconf is unavailable
    std::thread::Builder::new()
        .name("aqiro-linux-wallpaper-watch".to_string())
        .spawn(move || {
            let Ok(mut child) = Command::new("dconf")
                .args(["watch", "/org/gnome/desktop/background/"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                return;
            };
            pid_clone.store(child.id(), std::sync::atomic::Ordering::SeqCst);
            if let Some(stdout) = child.stdout.take() {
                use std::io::BufRead;
                let reader = std::io::BufReader::new(stdout);
                let mut last_key =
                    query_desktop_wallpaper(prefer_dark, selected_monitor).source_key;
                for line in reader.lines() {
                    if stop_clone.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                    let Ok(l) = line else { break };
                    if l.contains("picture-uri") {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        let desc = query_desktop_wallpaper(prefer_dark, selected_monitor);
                        if desc.source_key != last_key {
                            last_key = desc.source_key.clone();
                            if tx.send(desc).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        })
        .ok()?;

    Some(LinuxWallpaperWatcher {
        stop_flag,
        child_pid,
    })
}

fn default_picker_start_dir() -> String {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| ".".to_string())
}

enum DialogCommandResult {
    Selected(PathBuf),
    Cancelled,
    Unavailable,
}

fn run_picker_command(program: &str, args: &[&str]) -> DialogCommandResult {
    let Ok(out) = Command::new(program)
        .args(args)
        .stderr(Stdio::null())
        .output()
    else {
        return DialogCommandResult::Unavailable;
    };
    if out.status.success() {
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !p.is_empty() {
            return DialogCommandResult::Selected(PathBuf::from(p));
        }
        return DialogCommandResult::Cancelled;
    }
    if out.status.code() == Some(1) {
        return DialogCommandResult::Cancelled;
    }
    DialogCommandResult::Unavailable
}

fn pick_via_linux_backends(title: &str, directory: bool) -> Option<PathBuf> {
    let start_dir = default_picker_start_dir();
    let title_arg = format!("--title={title}");
    let zenity_filename = format!("--filename={}/", start_dir.trim_end_matches('/'));
    let mut zenity_args = vec!["--file-selection", &title_arg, &zenity_filename];
    if directory {
        zenity_args.push("--directory");
    } else {
        zenity_args.push(
            "--file-filter=Images | *.png *.jpg *.jpeg *.webp *.bmp *.PNG *.JPG *.JPEG *.WEBP *.BMP",
        );
    }

    match run_picker_command("zenity", &zenity_args) {
        DialogCommandResult::Selected(path) => return Some(path),
        DialogCommandResult::Cancelled => return None,
        DialogCommandResult::Unavailable => {}
    }

    let kdialog_res = if directory {
        run_picker_command(
            "kdialog",
            &["--title", title, "--getexistingdirectory", &start_dir],
        )
    } else {
        run_picker_command(
            "kdialog",
            &[
                "--title",
                title,
                "--getopenfilename",
                &start_dir,
                "*.png *.jpg *.jpeg *.webp *.bmp|Image Files",
            ],
        )
    };
    match kdialog_res {
        DialogCommandResult::Selected(path) => return Some(path),
        DialogCommandResult::Cancelled => return None,
        DialogCommandResult::Unavailable => {}
    }

    match crate::wayland_portal::pick_path_via_portal(title, directory) {
        crate::wayland_portal::PortalFilePick::Selected(path) => Some(path),
        crate::wayland_portal::PortalFilePick::Cancelled
        | crate::wayland_portal::PortalFilePick::Unavailable => None,
    }
}

pub fn pick_image_file() -> Option<PathBuf> {
    pick_via_linux_backends("Select Wallpaper Image", false)
}

pub fn pick_folder(title: &str) -> Option<PathBuf> {
    pick_via_linux_backends(title, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_autostart_creates_and_removes_desktop_entry() {
        let dir = std::env::temp_dir().join(format!("aqiro-autostart-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let enabled = set_launch_at_login_in(&dir, true).expect("enable autostart");
        assert!(matches!(enabled, StartupRegistrationState::Enabled(_)));
        let entry = dir.join("aqiro.desktop");
        assert!(entry.exists());
        let contents = std::fs::read_to_string(&entry).expect("read desktop");
        assert!(contents.contains("--hidden"));

        let disabled = set_launch_at_login_in(&dir, false).expect("disable autostart");
        assert!(matches!(disabled, StartupRegistrationState::Disabled(_)));
        assert!(!entry.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
