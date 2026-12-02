use std::sync::mpsc::Sender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcCommand {
    Toggle,
    Show,
    OpenSettings,
    Quit,
}

pub struct InstanceLock {
    #[cfg(windows)]
    _guard: Option<crate::windows_impl::WinInstanceGuard>,
}

pub fn acquire_single_instance_lock() -> InstanceLock {
    #[cfg(windows)]
    {
        InstanceLock {
            _guard: crate::windows_impl::acquire_single_instance_lock(),
        }
    }
    #[cfg(not(windows))]
    {
        InstanceLock {}
    }
}

pub struct IpcListener {
    #[cfg(target_os = "linux")]
    _guard: Option<crate::linux::UnixIpcGuard>,
    #[cfg(windows)]
    _guard: Option<crate::windows_impl::WinIpcGuard>,
}

impl IpcListener {
    pub fn start(sender: Sender<IpcCommand>) -> Self {
        #[cfg(target_os = "linux")]
        {
            Self {
                _guard: crate::linux::start_ipc_listener(sender),
            }
        }
        #[cfg(windows)]
        {
            Self {
                _guard: crate::windows_impl::start_ipc_listener(sender),
            }
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = sender;
            Self {}
        }
    }
}

pub fn send_ipc_command(cmd: IpcCommand) -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::linux::send_ipc_command(cmd)
    }
    #[cfg(windows)]
    {
        crate::windows_impl::send_ipc_command(cmd)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = cmd;
        false
    }
}
