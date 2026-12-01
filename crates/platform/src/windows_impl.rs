use crate::actions::ActionOutcome;
use crate::app_discovery::DiscoveredApp;
use crate::error::{PlatformError, Result};
use crate::ipc::IpcCommand;
use aqiro_core::{ActionKind, AppearanceConfig};
use raw_window_handle::RawWindowHandle;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use walkdir::WalkDir;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, MAX_PATH, WAIT_OBJECT_0};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, OpenEventW, SYNCHRONIZATION_ACCESS_RIGHTS, SetEvent,
    WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, IShellLinkW, SHFILEOPSTRUCTW,
    SHFileOperationW, SLGP_RAWPATH, ShellExecuteW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR};

const TOGGLE_EVENT_NAME: &str = "Local\\AqiroToggleEvent";

pub struct WinIpcGuard {
    handle: usize,
}

impl Drop for WinIpcGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(HANDLE(self.handle as *mut _));
        }
    }
}

pub fn start_ipc_listener(sender: Sender<IpcCommand>) -> Option<WinIpcGuard> {
    let event_name = HSTRING::from(TOGGLE_EVENT_NAME);
    let handle = unsafe { CreateEventW(None, false, false, &event_name) }.ok()?;
    let raw = handle.0 as usize;

    std::thread::Builder::new()
        .name("aqiro-win-ipc".to_string())
        .spawn(move || {
            let h = HANDLE(raw as *mut _);
            loop {
                let wait = unsafe { WaitForSingleObject(h, INFINITE) };
                if wait == WAIT_OBJECT_0 {
                    if sender.send(IpcCommand::Toggle).is_err() {
                        break;
                    }
                } else {
                    break;
                }
            }
        })
        .ok()?;

    Some(WinIpcGuard { handle: raw })
}

pub fn send_ipc_command(_cmd: IpcCommand) -> bool {
    let event_name = HSTRING::from(TOGGLE_EVENT_NAME);
    // EVENT_MODIFY_STATE = 0x0002
    let Ok(handle) =
        (unsafe { OpenEventW(SYNCHRONIZATION_ACCESS_RIGHTS(0x0002), false, &event_name) })
    else {
        return false;
    };
    let ok = unsafe { SetEvent(handle) }.is_ok();
    unsafe {
        let _ = CloseHandle(handle);
    }
    ok
}

pub fn apply_native_window_effects(
    handle: RawWindowHandle,
    appearance: &AppearanceConfig,
    is_dark: bool,
) {
    let RawWindowHandle::Win32(win32) = handle else {
        return;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut _);

    let dark_val: i32 = i32::from(is_dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark_val).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }

    if appearance.enable_windows_backdrop {
        let backdrop: DWM_SYSTEMBACKDROP_TYPE = if appearance.blur_intensity >= 0.5 {
            DWMSBT_TRANSIENTWINDOW
        } else {
            DWMSBT_MAINWINDOW
        };
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const backdrop).cast(),
                std::mem::size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            );
        }
    }
}

pub fn discover_applications() -> Vec<DiscoveredApp> {
    let mut apps = Vec::new();
    let mut seen_names = HashSet::new();

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let mut roots = Vec::new();
    if let Some(program_data) = std::env::var_os("ProgramData") {
        roots.push(PathBuf::from(program_data).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    if let Some(app_data) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(app_data).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }

    for root in roots {
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(&root).max_depth(5).into_iter().flatten() {
            let path = entry.path();
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            {
                continue;
            }
            let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().to_string()) else {
                continue;
            };
            let lower = stem.to_ascii_lowercase();
            if lower.contains("uninstall") || seen_names.contains(&lower) {
                continue;
            }
            if let Some(app) = resolve_shortcut(path, &stem) {
                seen_names.insert(lower);
                apps.push(app);
            }
        }
    }

    unsafe {
        CoUninitialize();
    }

    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        collect_registry_app_paths(hive, &mut apps, &mut seen_names);
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

fn resolve_shortcut(lnk_path: &Path, display_name: &str) -> Option<DiscoveredApp> {
    let resolved = unsafe {
        let shell_link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist_file: IPersistFile = shell_link.cast().ok()?;
        let wide_lnk = HSTRING::from(lnk_path.as_os_str());
        persist_file.Load(&wide_lnk, STGM_READ).ok()?;

        let mut target_buf = vec![0u16; MAX_PATH as usize];
        let mut find_data = std::mem::zeroed();
        let target = if shell_link
            .GetPath(&mut target_buf, &raw mut find_data, SLGP_RAWPATH.0 as u32)
            .is_ok()
        {
            let s = utf16_z_to_string(&target_buf);
            if s.is_empty() {
                lnk_path.to_path_buf()
            } else {
                PathBuf::from(s)
            }
        } else {
            lnk_path.to_path_buf()
        };

        let mut dir_buf = vec![0u16; MAX_PATH as usize];
        let working_dir = if shell_link.GetWorkingDirectory(&mut dir_buf).is_ok() {
            let s = utf16_z_to_string(&dir_buf);
            (!s.is_empty()).then(|| PathBuf::from(s))
        } else {
            None
        };

        (target, working_dir)
    };

    Some(DiscoveredApp {
        id: lnk_path.display().to_string(),
        name: display_name.to_string(),
        generic_name: Some("Start Menu App".to_string()),
        executable: resolved.0,
        args: Vec::new(),
        working_dir: resolved.1,
        icon_hint: Some(lnk_path.display().to_string()),
        source_path: lnk_path.to_path_buf(),
    })
}

fn collect_registry_app_paths(
    hive: HKEY,
    apps: &mut Vec<DiscoveredApp>,
    seen_names: &mut HashSet<String>,
) {
    let subkey = HSTRING::from("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths");
    let mut root_key = HKEY::default();
    if unsafe { RegOpenKeyExW(hive, &subkey, 0, KEY_READ, &raw mut root_key) }.is_err() {
        return;
    }

    let mut index = 0_u32;
    loop {
        let mut name_buf = vec![0u16; 260];
        let mut name_len = name_buf.len() as u32;
        let res = unsafe {
            RegEnumKeyExW(
                root_key,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &raw mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if res.is_err() {
            break;
        }
        index += 1;
        let key_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let display_name = key_name.strip_suffix(".exe").unwrap_or(&key_name);
        let lower = display_name.to_ascii_lowercase();
        if seen_names.contains(&lower) {
            continue;
        }

        let mut app_key = HKEY::default();
        let wide_name = HSTRING::from(key_name.as_str());
        if unsafe { RegOpenKeyExW(root_key, &wide_name, 0, KEY_READ, &raw mut app_key) }.is_err() {
            continue;
        }

        let mut val_type = REG_VALUE_TYPE::default();
        let mut data_buf = vec![0u8; 1024];
        let mut data_len = data_buf.len() as u32;
        let query_ok = unsafe {
            RegQueryValueExW(
                app_key,
                PCWSTR::null(),
                None,
                Some(&raw mut val_type),
                Some(data_buf.as_mut_ptr()),
                Some(&raw mut data_len),
            )
        }
        .is_ok();
        unsafe {
            let _ = RegCloseKey(app_key);
        }

        if query_ok && val_type == REG_SZ && data_len >= 2 {
            let u16_len = (data_len as usize) / 2;
            let (chunks, _) = data_buf.as_chunks::<2>();
            let u16_slice: Vec<u16> = chunks
                .iter()
                .take(u16_len)
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            let exe_path = utf16_z_to_string(&u16_slice).trim_matches('"').to_string();
            if !exe_path.is_empty() && Path::new(&exe_path).exists() {
                seen_names.insert(lower);
                apps.push(DiscoveredApp {
                    id: format!("reg::{key_name}"),
                    name: display_name.to_string(),
                    generic_name: Some("Installed Program".to_string()),
                    executable: PathBuf::from(&exe_path),
                    args: Vec::new(),
                    working_dir: None,
                    icon_hint: Some(exe_path.clone()),
                    source_path: PathBuf::from(exe_path),
                });
            }
        }
    }

    unsafe {
        let _ = RegCloseKey(root_key);
    }
}

fn utf16_z_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn execute_action(kind: &ActionKind) -> Result<ActionOutcome> {
    match kind {
        ActionKind::LaunchApp {
            executable,
            args,
            working_dir,
            run_as_admin,
        } => {
            if *run_as_admin {
                let verb = HSTRING::from("runas");
                let file = HSTRING::from(executable.as_os_str());
                let params_str = args.join(" ");
                let params = HSTRING::from(params_str.as_str());
                let dir = working_dir.as_ref().map(|d| HSTRING::from(d.as_os_str()));
                let dir_ptr = dir.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
                let res = unsafe {
                    ShellExecuteW(
                        HWND::default(),
                        &verb,
                        &file,
                        if params_str.is_empty() {
                            PCWSTR::null()
                        } else {
                            PCWSTR(params.as_ptr())
                        },
                        dir_ptr,
                        SW_SHOWNORMAL,
                    )
                };
                if (res.0 as isize) <= 32 {
                    return Err(PlatformError::ActionFailed(format!(
                        "elevated launch failed (code {})",
                        res.0 as isize
                    )));
                }
            } else {
                let mut cmd = Command::new(executable);
                cmd.args(args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                if let Some(dir) = working_dir
                    && dir.exists()
                {
                    cmd.current_dir(dir);
                }
                if cmd.spawn().is_err() {
                    shell_open(executable.as_os_str())?;
                }
            }
            Ok(ActionOutcome::Launched(executable.display().to_string()))
        }
        ActionKind::OpenPath { path } => {
            shell_open(path.as_os_str())?;
            Ok(ActionOutcome::Launched(path.display().to_string()))
        }
        ActionKind::OpenWith { path } => {
            Command::new("rundll32.exe")
                .args(["shell32.dll,OpenAs_RunDLL", &path.display().to_string()])
                .spawn()?;
            Ok(ActionOutcome::Launched(path.display().to_string()))
        }
        ActionKind::RevealInFileManager { path } => {
            let arg = format!("/select,\"{}\"", path.display());
            Command::new("explorer.exe")
                .raw_arg(&arg)
                .spawn()
                .or_else(|_| {
                    Command::new("explorer.exe")
                        .arg(format!("/select,{}", path.display()))
                        .spawn()
                })?;
            Ok(ActionOutcome::Launched(path.display().to_string()))
        }
        ActionKind::CopyText { text } => {
            // Note: UI also mirrors copy via egui::Context::copy_text; PowerShell fallback for non-UI callers.
            let _ = Command::new("cmd.exe")
                .args([
                    "/C",
                    &format!("echo | set /p=\"{}\" | clip", text.replace('"', "")),
                ])
                .spawn();
            Ok(ActionOutcome::CopiedToClipboard(text.clone()))
        }
        ActionKind::DeletePath { path } => {
            let mut from_wide: Vec<u16> = path.as_os_str().encode_wide().collect();
            from_wide.push(0);
            from_wide.push(0);
            let mut op = SHFILEOPSTRUCTW {
                hwnd: HWND::default(),
                wFunc: FO_DELETE,
                pFrom: PCWSTR(from_wide.as_ptr()),
                pTo: PCWSTR::null(),
                fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT).0 as u16,
                fAnyOperationsAborted: false.into(),
                hNameMappings: std::ptr::null_mut(),
                lpszProgressTitle: PCWSTR::null(),
            };
            let code = unsafe { SHFileOperationW(&raw mut op) };
            if code != 0 {
                return Err(PlatformError::ActionFailed(format!(
                    "SHFileOperationW delete failed with code {code}"
                )));
            }
            Ok(ActionOutcome::Deleted(path.display().to_string()))
        }
        ActionKind::OpenUrl { url } => {
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err(PlatformError::ActionFailed(
                    "only http/https URLs are supported".to_string(),
                ));
            }
            shell_open(OsStr::new(url))?;
            Ok(ActionOutcome::Launched(url.clone()))
        }
    }
}

fn shell_open(target: &OsStr) -> Result<()> {
    let verb = HSTRING::from("open");
    let file = HSTRING::from(target);
    let res = unsafe {
        ShellExecuteW(
            HWND::default(),
            &verb,
            &file,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) <= 32 {
        return Err(PlatformError::ActionFailed(format!(
            "ShellExecuteW failed with code {}",
            res.0 as isize
        )));
    }
    Ok(())
}
