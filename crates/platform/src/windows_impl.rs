use crate::actions::ActionOutcome;
use crate::app_discovery::DiscoveredApp;
use crate::error::{PlatformError, Result};
use crate::ipc::IpcCommand;
use crate::startup::StartupRegistrationState;
use crate::wallpaper::{WallpaperDescriptor, build_wallpaper_source_key};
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
use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, HANDLE, HWND, MAX_PATH, RPC_E_CHANGED_MODE, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_NONE,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HDC,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_NOTIFY, KEY_QUERY_VALUE, KEY_READ,
    KEY_SET_VALUE, REG_NOTIFY_CHANGE_LAST_SET, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumKeyExW, RegNotifyChangeKeyValue,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, INFINITE, OpenEventW, ResetEvent,
    SYNCHRONIZATION_ACCESS_RIGHTS, SetEvent, SetProcessWorkingSetSize, WaitForMultipleObjects,
    WaitForSingleObject,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST,
    FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, IShellLinkW,
    SHCreateItemFromParsingName, SHFILEINFOW, SHFILEOPSTRUCTW, SHFileOperationW, SHGFI_ICON,
    SHGFI_LARGEICON, SHGetFileInfoW, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH,
    SLGP_RAWPATH, SetCurrentProcessExplicitAppUserModelID, ShellExecuteW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, MB_ICONERROR, MB_OK, MessageBoxW,
    SPI_GETCLIENTAREAANIMATION, SPI_GETDESKWALLPAPER, SW_SHOWNORMAL,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR, w};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const INSTANCE_MUTEX_NAME: &str = "Local\\AqiroRunningMutex";
const TOGGLE_EVENT_NAME: &str = "Local\\AqiroToggleEvent";
const SHOW_EVENT_NAME: &str = "Local\\AqiroShowEvent";
const SETTINGS_EVENT_NAME: &str = "Local\\AqiroSettingsEvent";
const QUIT_EVENT_NAME: &str = "Local\\AqiroQuitEvent";

pub struct WinInstanceGuard {
    handle: usize,
}

impl Drop for WinInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(HANDLE(self.handle as *mut _));
        }
    }
}

pub fn acquire_single_instance_lock() -> Option<WinInstanceGuard> {
    let mutex_name = HSTRING::from(INSTANCE_MUTEX_NAME);
    let handle = unsafe { CreateMutexW(None, false, &mutex_name) }.ok()?;
    Some(WinInstanceGuard {
        handle: handle.0 as usize,
    })
}

pub fn set_app_user_model_id(app_id: &str) {
    let wide = HSTRING::from(app_id);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&wide);
    }
}

pub fn show_fatal_error_dialog(title: &str, message: &str) {
    let wide_title = HSTRING::from(title);
    let wide_msg = HSTRING::from(message);
    unsafe {
        let _ = MessageBoxW(
            HWND::default(),
            &wide_msg,
            &wide_title,
            MB_OK | MB_ICONERROR,
        );
    }
}

pub struct WinIpcGuard {
    handles: [usize; 4],
}

impl Drop for WinIpcGuard {
    fn drop(&mut self) {
        for raw in self.handles {
            unsafe {
                let _ = CloseHandle(HANDLE(raw as *mut _));
            }
        }
    }
}

fn ipc_event_name(cmd: IpcCommand) -> &'static str {
    match cmd {
        IpcCommand::Toggle => TOGGLE_EVENT_NAME,
        IpcCommand::Show => SHOW_EVENT_NAME,
        IpcCommand::OpenSettings => SETTINGS_EVENT_NAME,
        IpcCommand::Quit => QUIT_EVENT_NAME,
    }
}

pub fn start_ipc_listener(sender: Sender<IpcCommand>) -> Option<WinIpcGuard> {
    let cmds = [
        IpcCommand::Toggle,
        IpcCommand::Show,
        IpcCommand::OpenSettings,
        IpcCommand::Quit,
    ];
    let mut created = Vec::with_capacity(4);
    for cmd in cmds {
        let event_name = HSTRING::from(ipc_event_name(cmd));
        let Ok(handle) = (unsafe { CreateEventW(None, false, false, &event_name) }) else {
            for h in created {
                unsafe {
                    let _ = CloseHandle(HANDLE(h as *mut _));
                }
            }
            return None;
        };
        created.push(handle.0 as usize);
    }
    let handles: [usize; 4] = [created[0], created[1], created[2], created[3]];

    std::thread::Builder::new()
        .name("aqiro-win-ipc".to_string())
        .spawn(move || {
            let wait_handles = [
                HANDLE(handles[0] as *mut _),
                HANDLE(handles[1] as *mut _),
                HANDLE(handles[2] as *mut _),
                HANDLE(handles[3] as *mut _),
            ];
            loop {
                let wait = unsafe { WaitForMultipleObjects(&wait_handles, false, INFINITE) };
                let idx = wait.0.wrapping_sub(WAIT_OBJECT_0.0);
                if let Some(&cmd) = cmds.get(idx as usize) {
                    if sender.send(cmd).is_err() || cmd == IpcCommand::Quit {
                        break;
                    }
                } else {
                    break;
                }
            }
        })
        .ok()?;

    Some(WinIpcGuard { handles })
}

pub fn send_ipc_command(cmd: IpcCommand) -> bool {
    let event_name = HSTRING::from(ipc_event_name(cmd));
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
    let corner_pref: DWM_WINDOW_CORNER_PREFERENCE =
        if appearance.enable_windows_backdrop || appearance.border_radius >= 4.0 {
            DWMWCP_ROUND
        } else {
            DWMWCP_DONOTROUND
        };
    let (margins, backdrop) = if appearance.enable_windows_backdrop {
        let bt = if appearance.blur_intensity >= 0.45 {
            DWMSBT_TRANSIENTWINDOW
        } else {
            DWMSBT_MAINWINDOW
        };
        (
            MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            },
            bt,
        )
    } else {
        (
            MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: 0,
            },
            DWMSBT_NONE,
        )
    };

    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark_val).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner_pref).cast(),
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        // Frameless transparent windows on Windows 11 require extending DWM frame
        // margins into the entire client area before DWMWA_SYSTEMBACKDROP_TYPE renders.
        let _ = DwmExtendFrameIntoClientArea(hwnd, &raw const margins);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const backdrop).cast(),
            std::mem::size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        );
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
            // Note: UI also mirrors copy via egui::Context::copy_text; hidden cmd.exe fallback for non-UI callers.
            let _ = Command::new("cmd.exe")
                .creation_flags(CREATE_NO_WINDOW)
                .args([
                    "/C",
                    &format!("echo | set /p=\"{}\" | clip", text.replace('"', "")),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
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

const RUN_SUBKEY: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "AQIRO";

pub fn set_launch_at_login(enabled: bool) -> Result<StartupRegistrationState> {
    let subkey = HSTRING::from(RUN_SUBKEY);
    let val_name = HSTRING::from(RUN_VALUE_NAME);

    if enabled {
        let exe = std::env::current_exe()?;
        let cmd_str = format!("\"{}\" --hidden", exe.display());
        let mut wide: Vec<u16> = OsStr::new(&cmd_str).encode_wide().collect();
        wide.push(0);
        let bytes: Vec<u8> = wide.iter().flat_map(|u| u.to_le_bytes()).collect();

        let mut hkey = HKEY::default();
        let open_res = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &subkey,
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_QUERY_VALUE,
                None,
                &raw mut hkey,
                None,
            )
        };
        if open_res.is_err() {
            return Err(PlatformError::ActionFailed(format!(
                "failed to open HKCU Run registry key: {:?}",
                open_res
            )));
        }

        let set_res = unsafe { RegSetValueExW(hkey, &val_name, 0, REG_SZ, Some(&bytes)) };
        let mut verify_type = REG_VALUE_TYPE::default();
        let mut verify_len = 0_u32;
        let verify_res = unsafe {
            RegQueryValueExW(
                hkey,
                &val_name,
                None,
                Some(&raw mut verify_type),
                None,
                Some(&raw mut verify_len),
            )
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }

        if set_res.is_err() || verify_res.is_err() || verify_type != REG_SZ || verify_len == 0 {
            return Err(PlatformError::ActionFailed(
                "Windows startup registry write verification failed".to_string(),
            ));
        }

        Ok(StartupRegistrationState::Enabled(format!(
            "Registered in HKCU\\{RUN_SUBKEY}\\{RUN_VALUE_NAME}"
        )))
    } else {
        let mut hkey = HKEY::default();
        let open_res =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, 0, KEY_SET_VALUE, &raw mut hkey) };
        if open_res == ERROR_FILE_NOT_FOUND {
            return Ok(StartupRegistrationState::Disabled(
                "Windows startup entry is not present".to_string(),
            ));
        }
        if open_res.is_err() {
            return Err(PlatformError::ActionFailed(format!(
                "failed to open HKCU Run key for removal: {:?}",
                open_res
            )));
        }

        let del_res = unsafe { RegDeleteValueW(hkey, &val_name) };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if del_res.is_err() && del_res != ERROR_FILE_NOT_FOUND {
            return Err(PlatformError::ActionFailed(format!(
                "failed to remove Windows startup registry entry: {:?}",
                del_res
            )));
        }
        Ok(StartupRegistrationState::Disabled(
            "Removed from Windows startup (HKCU Run)".to_string(),
        ))
    }
}

pub fn query_launch_at_login() -> Result<StartupRegistrationState> {
    let subkey = HSTRING::from(RUN_SUBKEY);
    let val_name = HSTRING::from(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    let open_res = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &subkey,
            0,
            KEY_QUERY_VALUE,
            &raw mut hkey,
        )
    };
    if open_res.is_err() {
        return Ok(StartupRegistrationState::Disabled(
            "Windows startup is disabled".to_string(),
        ));
    }
    let mut val_type = REG_VALUE_TYPE::default();
    let mut data_len = 0_u32;
    let query_res = unsafe {
        RegQueryValueExW(
            hkey,
            &val_name,
            None,
            Some(&raw mut val_type),
            None,
            Some(&raw mut data_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if query_res.is_ok() && val_type == REG_SZ && data_len > 0 {
        Ok(StartupRegistrationState::Enabled(format!(
            "Registered in HKCU\\{RUN_SUBKEY}\\{RUN_VALUE_NAME}"
        )))
    } else {
        Ok(StartupRegistrationState::Disabled(
            "Windows startup is disabled".to_string(),
        ))
    }
}

/// Ensures the HKCU Run entry points to the current installed executable when the user
/// has opted into launch-at-login (e.g. after upgrading or moving from a standalone binary).
pub fn sync_launch_at_login_if_enabled(enabled_in_config: bool) -> Result<()> {
    if !enabled_in_config {
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let expected = format!("\"{}\" --hidden", exe.display());

    let subkey = HSTRING::from(RUN_SUBKEY);
    let val_name = HSTRING::from(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    let open_res = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &subkey,
            0,
            KEY_QUERY_VALUE,
            &raw mut hkey,
        )
    };
    let needs_update = if open_res.is_err() {
        true
    } else {
        let mut val_type = REG_VALUE_TYPE::default();
        let mut buf = vec![0u8; 1024];
        let mut data_len = buf.len() as u32;
        let query_ok = unsafe {
            RegQueryValueExW(
                hkey,
                &val_name,
                None,
                Some(&raw mut val_type),
                Some(buf.as_mut_ptr()),
                Some(&raw mut data_len),
            )
        }
        .is_ok();
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if query_ok && val_type == REG_SZ && data_len >= 2 {
            let u16_len = (data_len as usize) / 2;
            let (chunks, _) = buf.as_chunks::<2>();
            let u16_slice: Vec<u16> = chunks
                .iter()
                .take(u16_len)
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            utf16_z_to_string(&u16_slice) != expected
        } else {
            true
        }
    };

    if needs_update {
        let _ = set_launch_at_login(true)?;
    }
    Ok(())
}

pub fn extract_icon_rgba(path: &Path) -> Option<(Vec<u8>, u32, u32)> {
    let com_init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut sfi = SHFILEINFOW::default();
    let wide_path = HSTRING::from(path.as_os_str());
    let ok = unsafe {
        SHGetFileInfoW(
            &wide_path,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&raw mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    let result = if ok != 0 && !sfi.hIcon.is_invalid() {
        hicon_to_rgba(sfi.hIcon)
    } else {
        None
    };
    if com_init.is_ok() {
        unsafe {
            CoUninitialize();
        }
    }
    result
}

fn hicon_to_rgba(hicon: HICON) -> Option<(Vec<u8>, u32, u32)> {
    let mut icon_info = ICONINFO::default();
    if unsafe { GetIconInfo(hicon, &raw mut icon_info) }.is_err() {
        unsafe {
            let _ = DestroyIcon(hicon);
        }
        return None;
    }

    let rgba_opt = extract_icon_bitmaps(&icon_info);

    unsafe {
        if !icon_info.hbmColor.is_invalid() {
            let _ = DeleteObject(icon_info.hbmColor);
        }
        if !icon_info.hbmMask.is_invalid() {
            let _ = DeleteObject(icon_info.hbmMask);
        }
        let _ = DestroyIcon(hicon);
    }

    rgba_opt
}

fn extract_icon_bitmaps(icon_info: &ICONINFO) -> Option<(Vec<u8>, u32, u32)> {
    if icon_info.hbmColor.is_invalid() {
        return None;
    }

    let mut bm = BITMAP::default();
    let got_bm = unsafe {
        GetObjectW(
            icon_info.hbmColor,
            std::mem::size_of::<BITMAP>() as i32,
            Some((&raw mut bm).cast()),
        )
    };
    if got_bm == 0 {
        return None;
    }

    let width = u32::try_from(bm.bmWidth)
        .ok()
        .filter(|&w| w > 0 && w <= 512)?;
    let height = u32::try_from(bm.bmHeight)
        .ok()
        .filter(|&h| h > 0 && h <= 512)?;

    let hdc = unsafe { CreateCompatibleDC(HDC::default()) };
    if hdc.is_invalid() {
        return None;
    }

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let byte_len = (width as usize) * (height as usize) * 4;
    let mut bgra = vec![0_u8; byte_len];
    let lines = unsafe {
        GetDIBits(
            hdc,
            icon_info.hbmColor,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &raw mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        unsafe {
            let _ = DeleteDC(hdc);
        }
        return None;
    }

    let has_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    if !has_alpha && !icon_info.hbmMask.is_invalid() {
        let mut mask_bgra = vec![0_u8; byte_len];
        let mask_lines = unsafe {
            GetDIBits(
                hdc,
                icon_info.hbmMask,
                0,
                height,
                Some(mask_bgra.as_mut_ptr().cast()),
                &raw mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if mask_lines != 0 {
            for (px, mask_px) in bgra
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(mask_bgra.as_chunks::<4>().0.iter())
            {
                px[3] = if mask_px[0] == 0 { 255 } else { 0 };
            }
        } else {
            for px in bgra.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
    } else if !has_alpha {
        for px in bgra.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }

    unsafe {
        let _ = DeleteDC(hdc);
    }

    // Convert BGRA to RGBA
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }

    Some((bgra, width, height))
}

pub fn prefers_reduced_motion() -> bool {
    let mut client_area_animation: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut client_area_animation).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();
    ok && client_area_animation == 0
}

pub fn available_wallpaper_monitors() -> Vec<String> {
    let mut monitors = vec!["Primary Monitor".to_string()];
    let subkey = HSTRING::from("Control Panel\\Desktop");
    let mut hkey = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &subkey,
            0,
            KEY_QUERY_VALUE,
            &raw mut hkey,
        )
    }
    .is_ok()
    {
        for idx in 1..4_u32 {
            let val_name = HSTRING::from(format!("TranscodedImageCache_{idx:03}"));
            let mut val_type = REG_VALUE_TYPE::default();
            let mut len = 0_u32;
            let exists = unsafe {
                RegQueryValueExW(
                    hkey,
                    &val_name,
                    None,
                    Some(&raw mut val_type),
                    None,
                    Some(&raw mut len),
                )
            }
            .is_ok();
            if exists && len > 0 {
                monitors.push(format!("Display {}", idx + 1));
            }
        }
        unsafe {
            let _ = RegCloseKey(hkey);
        }
    }
    monitors
}

pub fn query_desktop_wallpaper(selected_monitor: Option<usize>) -> WallpaperDescriptor {
    let monitor_idx = selected_monitor.unwrap_or(0);
    let monitor_label = if monitor_idx == 0 {
        "Primary Monitor".to_string()
    } else {
        format!("Display {}", monitor_idx + 1)
    };

    // 1. Check monitor-specific TranscodedImageCache entry when multi-monitor > 0
    if monitor_idx > 0
        && let Some(p) = read_transcoded_cache_path(Some(monitor_idx))
        && p.is_file()
    {
        return WallpaperDescriptor {
            source_key: build_wallpaper_source_key(&p),
            path: Some(p),
            monitor_label,
            status_detail: "Wallpaper detected (Windows Display Cache)".to_string(),
            auto_detection_available: true,
        };
    }

    // 2. Standard Win32 SystemParametersInfoW(SPI_GETDESKWALLPAPER)
    let mut buf = vec![0_u16; 1024];
    let spi_ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();
    if spi_ok {
        let raw = utf16_z_to_string(&buf);
        let candidate = PathBuf::from(raw.trim());
        if !raw.trim().is_empty() && candidate.is_file() {
            return WallpaperDescriptor {
                source_key: build_wallpaper_source_key(&candidate),
                path: Some(candidate),
                monitor_label,
                status_detail: "Wallpaper detected (Windows Desktop API)".to_string(),
                auto_detection_available: true,
            };
        }
    }

    // 3. Fallback: %APPDATA%\Microsoft\Windows\Themes\TranscodedWallpaper (handles Windows Spotlight/Slideshow)
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let themes_dir = PathBuf::from(appdata).join("Microsoft/Windows/Themes");
        let transcoded = themes_dir.join("TranscodedWallpaper");
        if transcoded.is_file() {
            return WallpaperDescriptor {
                source_key: build_wallpaper_source_key(&transcoded),
                path: Some(transcoded),
                monitor_label,
                status_detail: "Wallpaper detected (Windows TranscodedWallpaper)".to_string(),
                auto_detection_available: true,
            };
        }
        let cached_files = themes_dir.join("CachedFiles");
        if let Ok(entries) = std::fs::read_dir(cached_files) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    return WallpaperDescriptor {
                        source_key: build_wallpaper_source_key(&p),
                        path: Some(p),
                        monitor_label,
                        status_detail: "Wallpaper detected (Windows CachedFiles)".to_string(),
                        auto_detection_available: true,
                    };
                }
            }
        }
    }

    // 4. Fallback: decode UTF-16 path from HKCU\Control Panel\Desktop\TranscodedImageCache
    if let Some(p) = read_transcoded_cache_path(None)
        && p.is_file()
    {
        return WallpaperDescriptor {
            source_key: build_wallpaper_source_key(&p),
            path: Some(p),
            monitor_label,
            status_detail: "Wallpaper detected (Windows Registry Cache)".to_string(),
            auto_detection_available: true,
        };
    }

    WallpaperDescriptor::unavailable(
        "Desktop wallpaper file unavailable (solid color or inaccessible path). Choose a manual image instead.",
        true,
    )
}

fn read_transcoded_cache_path(monitor_idx: Option<usize>) -> Option<PathBuf> {
    let subkey = HSTRING::from("Control Panel\\Desktop");
    let val_name = HSTRING::from(match monitor_idx {
        Some(idx) => format!("TranscodedImageCache_{idx:03}"),
        None => "TranscodedImageCache".to_string(),
    });
    let mut hkey = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &subkey,
            0,
            KEY_QUERY_VALUE,
            &raw mut hkey,
        )
    }
    .is_err()
    {
        return None;
    }
    let mut val_type = REG_VALUE_TYPE::default();
    let mut buf = vec![0_u8; 2048];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            &val_name,
            None,
            Some(&raw mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&raw mut len),
        )
    }
    .is_ok();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if !ok || (len as usize) <= 24 {
        return None;
    }
    // Windows TranscodedImageCache prefixes a 24-byte header before null-terminated UTF-16LE path
    let payload = &buf[24..(len as usize).min(buf.len())];
    let u16s: Vec<u16> = payload
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let decoded = utf16_z_to_string(&u16s);
    let trimmed = decoded.trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

pub struct WinWallpaperWatcher {
    stop_event: usize,
}

impl Drop for WinWallpaperWatcher {
    fn drop(&mut self) {
        unsafe {
            let h = HANDLE(self.stop_event as *mut _);
            if !h.is_invalid() {
                let _ = SetEvent(h);
                let _ = CloseHandle(h);
            }
        }
    }
}

pub fn start_wallpaper_watcher(
    tx: Sender<WallpaperDescriptor>,
    selected_monitor: Option<usize>,
) -> Option<WinWallpaperWatcher> {
    let stop_event = unsafe { CreateEventW(None, true, false, None).ok()? };
    let stop_val = stop_event.0 as usize;

    let spawn_res = std::thread::Builder::new()
        .name("aqiro-win-wallpaper-watch".to_string())
        .spawn(move || {
            let stop_h = HANDLE(stop_val as *mut _);
            let subkey = HSTRING::from("Control Panel\\Desktop");
            let mut hkey = HKEY::default();
            if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, 0, KEY_NOTIFY, &raw mut hkey) }
                .is_err()
            {
                return;
            }
            let Ok(reg_ev) = (unsafe { CreateEventW(None, true, false, None) }) else {
                unsafe {
                    let _ = RegCloseKey(hkey);
                }
                return;
            };

            let mut last_key = query_desktop_wallpaper(selected_monitor).source_key;
            loop {
                unsafe {
                    let _ = ResetEvent(reg_ev);
                }
                let notify_ok = unsafe {
                    RegNotifyChangeKeyValue(hkey, false, REG_NOTIFY_CHANGE_LAST_SET, reg_ev, true)
                }
                .is_ok();
                if !notify_ok {
                    break;
                }

                let wait = unsafe { WaitForMultipleObjects(&[stop_h, reg_ev], false, INFINITE) };
                if wait == WAIT_OBJECT_0 {
                    break;
                }

                // Debounce rapid Windows slideshow/TranscodedWallpaper writes (~500ms)
                let debounce = unsafe { WaitForSingleObject(stop_h, 500) };
                if debounce != WAIT_TIMEOUT {
                    break;
                }

                let desc = query_desktop_wallpaper(selected_monitor);
                if desc.source_key != last_key {
                    last_key = desc.source_key.clone();
                    if tx.send(desc).is_err() {
                        break;
                    }
                }
            }

            unsafe {
                let _ = CloseHandle(reg_ev);
                let _ = RegCloseKey(hkey);
            }
        });

    if spawn_res.is_err() {
        unsafe {
            let _ = CloseHandle(stop_event);
        }
        return None;
    }

    Some(WinWallpaperWatcher {
        stop_event: stop_val,
    })
}

struct ComApartmentGuard(bool);

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

unsafe fn shell_item_display_name(item: &IShellItem, sigdn: SIGDN) -> Option<String> {
    let pwstr = unsafe { item.GetDisplayName(sigdn) }.ok()?;
    let text = unsafe { pwstr.to_string() }.ok();
    unsafe {
        CoTaskMemFree(Some(pwstr.as_ptr().cast()));
    }
    text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

unsafe fn shell_item_to_path(item: &IShellItem, expect_dir: bool) -> Option<PathBuf> {
    if let Some(fs_path) = unsafe { shell_item_display_name(item, SIGDN_FILESYSPATH) } {
        let candidate = PathBuf::from(&fs_path);
        if !expect_dir || candidate.is_dir() {
            return Some(candidate);
        }
    }
    if let Some(parsing_name) =
        unsafe { shell_item_display_name(item, SIGDN_DESKTOPABSOLUTEPARSING) }
        && !parsing_name.starts_with("::{")
    {
        let candidate = PathBuf::from(&parsing_name);
        if (!expect_dir && candidate.is_file()) || (expect_dir && candidate.is_dir()) {
            return Some(candidate);
        }
    }
    None
}

unsafe fn run_file_open_dialog_sta(title: &str, folder_picker: bool) -> Option<PathBuf> {
    let dialog_res = unsafe {
        CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
    };
    let Ok(dialog) = dialog_res else {
        return None;
    };

    if let Ok(opts) = unsafe { dialog.GetOptions() } {
        let mut next = opts | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
        if folder_picker {
            next |= FOS_PICKFOLDERS;
        }
        let _ = unsafe { dialog.SetOptions(next) };
    }

    if !folder_picker {
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("Image Files (*.png;*.jpg;*.jpeg;*.webp;*.bmp)"),
            pszSpec: w!("*.png;*.jpg;*.jpeg;*.webp;*.bmp"),
        }];
        let _ = unsafe { dialog.SetFileTypes(&filters) };
    }

    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        let h_default = HSTRING::from(user_profile);
        if let Ok(default_item) =
            unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&h_default, None) }
        {
            let _ = unsafe { dialog.SetDefaultFolder(&default_item) };
        }
    }

    let h_title = HSTRING::from(title);
    let _ = unsafe { dialog.SetTitle(&h_title) };

    // Always pass HWND::default() from a background STA thread; passing a main-thread
    // HWND across threads deadlocks IFileOpenDialog's modal message loop.
    match unsafe { dialog.Show(HWND::default()) } {
        Ok(()) => {
            if let Ok(item) = unsafe { dialog.GetResult() } {
                return unsafe { shell_item_to_path(&item, folder_picker) };
            }
            return None;
        }
        Err(err) => {
            // HRESULT_FROM_WIN32(ERROR_CANCELLED) == 0x800704C7
            const HRESULT_ERROR_CANCELLED: i32 = 0x8007_04C7_u32 as i32;
            if err.code().0 == HRESULT_ERROR_CANCELLED {
                return None;
            }
            tracing::warn!(
                ?err,
                "IFileOpenDialog::Show failed; retrying minimal dialog"
            );
        }
    }

    // Minimal fallback without SetDefaultFolder / extra flags in case shell state rejected them.
    let retry_res = unsafe {
        CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
    };
    if let Ok(retry_dialog) = retry_res {
        if folder_picker {
            let _ = unsafe { retry_dialog.SetOptions(FOS_PICKFOLDERS) };
        }
        let _ = unsafe { retry_dialog.SetTitle(&h_title) };
        if unsafe { retry_dialog.Show(HWND::default()) }.is_ok()
            && let Ok(item) = unsafe { retry_dialog.GetResult() }
        {
            return unsafe { shell_item_to_path(&item, folder_picker) };
        }
    }
    None
}

fn run_file_open_dialog(title: &str, folder_picker: bool) -> Option<PathBuf> {
    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if com_hr == RPC_E_CHANGED_MODE {
        // IFileOpenDialog requires STA; spawn a clean worker thread when the caller is MTA.
        let owned_title = title.to_string();
        return std::thread::Builder::new()
            .name("aqiro-win32-sta-dialog".to_string())
            .spawn(move || {
                let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let _guard = ComApartmentGuard(hr.is_ok());
                if hr.is_err() {
                    return None;
                }
                unsafe { run_file_open_dialog_sta(&owned_title, folder_picker) }
            })
            .ok()
            .and_then(|handle| handle.join().ok().flatten());
    }
    let _guard = ComApartmentGuard(com_hr.is_ok());
    if com_hr.is_err() {
        return None;
    }
    unsafe { run_file_open_dialog_sta(title, folder_picker) }
}

pub fn pick_image_file() -> Option<PathBuf> {
    run_file_open_dialog("Select Wallpaper Image", false)
}

pub fn pick_folder(title: &str) -> Option<PathBuf> {
    run_file_open_dialog(title, true)
}

pub fn trim_process_memory() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}
