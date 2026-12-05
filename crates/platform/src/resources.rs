#[derive(Debug, Clone, Copy, Default)]
pub struct SystemResourceState {
    pub on_battery: bool,
    pub cpu_load_ratio: f32,
    pub user_idle_secs: u64,
}

impl SystemResourceState {
    pub fn sample() -> Self {
        #[cfg(windows)]
        {
            sample_windows()
        }
        #[cfg(target_os = "linux")]
        {
            sample_linux()
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            Self::default()
        }
    }
}

#[cfg(target_os = "linux")]
fn sample_linux() -> SystemResourceState {
    let mut on_battery = false;
    if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
        let mut saw_ac_online = None;
        let mut saw_bat_discharging = false;
        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(ty) = std::fs::read_to_string(p.join("type")) {
                let t = ty.trim();
                if t == "Mains"
                    && let Ok(online) = std::fs::read_to_string(p.join("online"))
                {
                    saw_ac_online = Some(online.trim() == "1");
                } else if t == "Battery"
                    && let Ok(status) = std::fs::read_to_string(p.join("status"))
                    && status.trim().eq_ignore_ascii_case("Discharging")
                {
                    saw_bat_discharging = true;
                }
            }
        }
        on_battery = saw_ac_online.map(|ac| !ac).unwrap_or(saw_bat_discharging);
    }

    let cpu_load_ratio = std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f32>().ok())
        .map(|load1| {
            let cpus = std::thread::available_parallelism()
                .map(|n| n.get() as f32)
                .unwrap_or(4.0);
            load1 / cpus.max(1.0)
        })
        .unwrap_or(0.0);

    SystemResourceState {
        on_battery,
        cpu_load_ratio,
        user_idle_secs: 60, // Conservative default when X11/Wayland compositor hides global input timestamps
    }
}

#[cfg(windows)]
fn sample_windows() -> SystemResourceState {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    let mut on_battery = false;
    let mut pwr = SYSTEM_POWER_STATUS::default();
    unsafe {
        if GetSystemPowerStatus(&mut pwr).is_ok() {
            // ACLineStatus == 0 means offline / running on battery (255 = unknown/desktop)
            on_battery = pwr.ACLineStatus == 0;
        }
    }

    let mut user_idle_secs = 0u64;
    let mut lii = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if GetLastInputInfo(&mut lii).as_bool() {
            let now = GetTickCount();
            user_idle_secs = u64::from(now.wrapping_sub(lii.dwTime)) / 1000;
        }
    }

    SystemResourceState {
        on_battery,
        cpu_load_ratio: 0.25,
        user_idle_secs,
    }
}
