use aqiro_core::{ClipboardEntry, ClipboardStore, clipboard_hash_bytes};
use arboard::{Clipboard, ImageData};
use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum ClipboardEvent {
    Captured(ClipboardEntry),
    HistoryChanged,
    PasteCompleted { auto_pasted: bool, detail: String },
    Error(String),
}

enum ClipboardWorkerCmd {
    PollNow,
    PasteText { text: String, auto_paste: bool },
    PasteImage { path: PathBuf, auto_paste: bool },
    SetTextOnly { text: String },
}

pub struct ClipboardServiceHandle {
    stop: Arc<AtomicBool>,
    cmd_tx: Sender<ClipboardWorkerCmd>,
    capture_enabled: Arc<AtomicBool>,
    capture_images: Arc<AtomicBool>,
    max_items: Arc<std::sync::atomic::AtomicUsize>,
    _thread: Option<std::thread::JoinHandle<()>>,
}

impl ClipboardServiceHandle {
    pub fn start(
        store: ClipboardStore,
        event_tx: Sender<ClipboardEvent>,
        enabled: bool,
        capture_images: bool,
        max_items: usize,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let capture_enabled = Arc::new(AtomicBool::new(enabled));
        let cap_en_bg = capture_enabled.clone();
        let capture_imgs = Arc::new(AtomicBool::new(capture_images));
        let cap_img_bg = capture_imgs.clone();
        let max_items_atomic = Arc::new(std::sync::atomic::AtomicUsize::new(max_items.max(10)));
        let max_bg = max_items_atomic.clone();
        let (cmd_tx, cmd_rx) = channel::<ClipboardWorkerCmd>();

        let handle = std::thread::Builder::new()
            .name("aqiro-clipboard-monitor".to_string())
            .spawn(move || {
                let mut cb = Clipboard::new().ok();
                let mut last_hash = String::new();
                // Keep any child `wl-copy` / internal owner state cleanly on Linux if needed
                while !stop_bg.load(Ordering::Relaxed) {
                    while let Ok(cmd) = cmd_rx.try_recv() {
                        match cmd {
                            ClipboardWorkerCmd::PollNow => {
                                if cap_en_bg.load(Ordering::Relaxed) {
                                    poll_once(
                                        &mut cb,
                                        &store,
                                        &event_tx,
                                        &mut last_hash,
                                        cap_img_bg.load(Ordering::Relaxed),
                                        max_bg.load(Ordering::Relaxed),
                                    );
                                }
                            }
                            other => {
                                handle_urgent_cmd(other, &mut cb, &event_tx, &mut last_hash);
                            }
                        }
                    }

                    if cap_en_bg.load(Ordering::Relaxed) {
                        poll_once(
                            &mut cb,
                            &store,
                            &event_tx,
                            &mut last_hash,
                            cap_img_bg.load(Ordering::Relaxed),
                            max_bg.load(Ordering::Relaxed),
                        );
                    }

                    if let Ok(cmd) = cmd_rx.recv_timeout(Duration::from_millis(380)) {
                        match cmd {
                            ClipboardWorkerCmd::PollNow => {
                                if cap_en_bg.load(Ordering::Relaxed) {
                                    poll_once(
                                        &mut cb,
                                        &store,
                                        &event_tx,
                                        &mut last_hash,
                                        cap_img_bg.load(Ordering::Relaxed),
                                        max_bg.load(Ordering::Relaxed),
                                    );
                                }
                            }
                            other => {
                                handle_urgent_cmd(other, &mut cb, &event_tx, &mut last_hash);
                            }
                        }
                    }
                }
            })
            .ok();

        Self {
            stop,
            cmd_tx,
            capture_enabled,
            capture_images: capture_imgs,
            max_items: max_items_atomic,
            _thread: handle,
        }
    }

    pub fn update_config(&self, enabled: bool, capture_images: bool, max_items: usize) {
        self.capture_enabled.store(enabled, Ordering::Relaxed);
        self.capture_images.store(capture_images, Ordering::Relaxed);
        self.max_items.store(max_items.max(10), Ordering::Relaxed);
    }

    pub fn poll_now(&self) {
        let _ = self.cmd_tx.send(ClipboardWorkerCmd::PollNow);
    }

    pub fn set_text_only(&self, text: String) {
        let _ = self.cmd_tx.send(ClipboardWorkerCmd::SetTextOnly { text });
    }

    pub fn paste_text_to_active_input(&self, text: String, auto_paste: bool) {
        let _ = self
            .cmd_tx
            .send(ClipboardWorkerCmd::PasteText { text, auto_paste });
    }

    pub fn paste_image_to_active_input(&self, path: PathBuf, auto_paste: bool) {
        let _ = self
            .cmd_tx
            .send(ClipboardWorkerCmd::PasteImage { path, auto_paste });
    }
}

impl Drop for ClipboardServiceHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn handle_urgent_cmd(
    cmd: ClipboardWorkerCmd,
    cb: &mut Option<Clipboard>,
    event_tx: &Sender<ClipboardEvent>,
    last_hash: &mut String,
) {
    match cmd {
        ClipboardWorkerCmd::SetTextOnly { text } => {
            *last_hash = clipboard_hash_bytes(b"text:", text.as_bytes());
            if let Err(err) = write_clipboard_text(cb, &text) {
                let _ = event_tx.send(ClipboardEvent::Error(err));
            }
        }
        ClipboardWorkerCmd::PasteText { text, auto_paste } => {
            *last_hash = clipboard_hash_bytes(b"text:", text.as_bytes());
            match write_clipboard_text(cb, &text) {
                Ok(()) => {
                    let auto_pasted = if auto_paste {
                        std::thread::sleep(Duration::from_millis(95));
                        simulate_ctrl_v()
                    } else {
                        false
                    };
                    let detail = if auto_pasted {
                        "Pasted text to active input".to_string()
                    } else {
                        "Copied text — press Ctrl+V to paste".to_string()
                    };
                    let _ = event_tx.send(ClipboardEvent::PasteCompleted {
                        auto_pasted,
                        detail,
                    });
                }
                Err(err) => {
                    let _ = event_tx.send(ClipboardEvent::Error(err));
                }
            }
        }
        ClipboardWorkerCmd::PasteImage { path, auto_paste } => match image::open(&path) {
            Ok(dyn_img) => {
                let rgba = dyn_img.to_rgba8();
                let (w, h) = rgba.dimensions();
                let raw = rgba.into_raw();
                *last_hash = clipboard_hash_bytes(b"img:", &raw);
                let img_data = ImageData {
                    width: w as usize,
                    height: h as usize,
                    bytes: Cow::Owned(raw),
                };
                match write_clipboard_image(cb, img_data) {
                    Ok(()) => {
                        let auto_pasted = if auto_paste {
                            std::thread::sleep(Duration::from_millis(105));
                            simulate_ctrl_v()
                        } else {
                            false
                        };
                        let detail = if auto_pasted {
                            "Pasted screenshot to active input".to_string()
                        } else {
                            "Copied screenshot — press Ctrl+V to paste".to_string()
                        };
                        let _ = event_tx.send(ClipboardEvent::PasteCompleted {
                            auto_pasted,
                            detail,
                        });
                    }
                    Err(err) => {
                        let _ = event_tx.send(ClipboardEvent::Error(err));
                    }
                }
            }
            Err(err) => {
                let _ = event_tx.send(ClipboardEvent::Error(format!(
                    "Failed loading screenshot {}: {err}",
                    path.display()
                )));
            }
        },
        ClipboardWorkerCmd::PollNow => {}
    }
}

fn poll_once(
    cb: &mut Option<Clipboard>,
    store: &ClipboardStore,
    event_tx: &Sender<ClipboardEvent>,
    last_hash: &mut String,
    capture_images: bool,
    max_items: usize,
) {
    if cb.is_none() {
        *cb = Clipboard::new().ok();
    }

    // 1. Check images (screenshots) first when enabled
    if capture_images {
        if let Some(c) = cb.as_mut()
            && let Ok(img) = c.get_image()
            && img.width > 0
            && img.height > 0
            && !img.bytes.is_empty()
        {
            let hash = clipboard_hash_bytes(b"img:", &img.bytes);
            if hash != *last_hash {
                *last_hash = hash.clone();
                if let Some(png) =
                    encode_rgba_png_fast(&img.bytes, img.width as u32, img.height as u32)
                    && let Ok(entry) = store.record_image_png(
                        &hash,
                        &png,
                        img.width as u32,
                        img.height as u32,
                        max_items,
                    )
                {
                    let _ = event_tx.send(ClipboardEvent::Captured(entry));
                    return;
                }
            } else {
                return;
            }
        }

        #[cfg(target_os = "linux")]
        if let Some((png_bytes, w, h, hash)) = try_wl_paste_image()
            && hash != *last_hash
        {
            *last_hash = hash.clone();
            if let Ok(entry) = store.record_image_png(&hash, &png_bytes, w, h, max_items) {
                let _ = event_tx.send(ClipboardEvent::Captured(entry));
                return;
            }
        }
    }

    // 2. Check text clipboard
    let text_opt = cb
        .as_mut()
        .and_then(|c| c.get_text().ok())
        .filter(|t| !t.trim().is_empty());

    #[cfg(target_os = "linux")]
    let text_opt = text_opt.or_else(|| try_wl_paste_text().filter(|t| !t.trim().is_empty()));

    if let Some(text) = text_opt {
        let hash = clipboard_hash_bytes(b"text:", text.as_bytes());
        if hash != *last_hash {
            *last_hash = hash;
            if let Ok(entry) = store.record_text(&text, max_items) {
                let _ = event_tx.send(ClipboardEvent::Captured(entry));
            }
        }
    }
}

fn encode_rgba_png_fast(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let enc = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::NoFilter);
    enc.write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

fn write_clipboard_text(cb: &mut Option<Clipboard>, text: &str) -> Result<(), String> {
    if cb.is_none() {
        *cb = Clipboard::new().ok();
    }
    if let Some(c) = cb.as_mut()
        && c.set_text(text.to_string()).is_ok()
    {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};
        if let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if let Ok(st) = child.wait()
                && st.success()
            {
                return Ok(());
            }
        }
    }
    Err("Failed writing text to OS clipboard".to_string())
}

fn write_clipboard_image(
    cb: &mut Option<Clipboard>,
    img: ImageData<'static>,
) -> Result<(), String> {
    if cb.is_none() {
        *cb = Clipboard::new().ok();
    }
    if let Some(c) = cb.as_mut()
        && c.set_image(img.clone()).is_ok()
    {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};
        if let Some(png) = encode_rgba_png_fast(&img.bytes, img.width as u32, img.height as u32)
            && let Ok(mut child) = Command::new("wl-copy")
                .args(["-t", "image/png"])
                .stdin(Stdio::piped())
                .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(&png);
            }
            if let Ok(st) = child.wait()
                && st.success()
            {
                return Ok(());
            }
        }
    }
    Err("Failed writing screenshot to OS clipboard".to_string())
}

#[cfg(target_os = "linux")]
fn try_wl_paste_image() -> Option<(Vec<u8>, u32, u32, String)> {
    use std::process::Command;
    std::env::var_os("WAYLAND_DISPLAY")?;
    let types = Command::new("wl-paste").arg("--list-types").output().ok()?;
    if !types.status.success() {
        return None;
    }
    let list = String::from_utf8_lossy(&types.stdout);
    let mime = if list.lines().any(|l| l.trim() == "image/png") {
        "image/png"
    } else if list.lines().any(|l| l.trim() == "image/bmp") {
        "image/bmp"
    } else {
        return None;
    };
    let data = Command::new("wl-paste").args(["-t", mime]).output().ok()?;
    if !data.status.success() || data.stdout.is_empty() {
        return None;
    }
    let decoded = image::load_from_memory(&data.stdout).ok()?;
    let rgba = decoded.to_rgba8();
    let (w, h) = rgba.dimensions();
    let hash = clipboard_hash_bytes(b"img:", rgba.as_raw());
    let png = if mime == "image/png" {
        data.stdout
    } else {
        encode_rgba_png_fast(rgba.as_raw(), w, h)?
    };
    Some((png, w, h, hash))
}

#[cfg(target_os = "linux")]
fn try_wl_paste_text() -> Option<String> {
    use std::process::Command;
    std::env::var_os("WAYLAND_DISPLAY")?;
    let out = Command::new("wl-paste").arg("--no-newline").output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn simulate_ctrl_v() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL,
            VK_V,
        };
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_CONTROL,
                        wScan: 0,
                        dwFlags: Default::default(),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_V,
                        wScan: 0,
                        dwFlags: Default::default(),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_V,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_CONTROL,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) == inputs.len() as u32 }
    }
    #[cfg(target_os = "linux")]
    {
        use std::process::Command;
        if let Ok(st) = Command::new("wtype")
            .args(["-M", "ctrl", "-k", "v", "-m", "ctrl"])
            .status()
            && st.success()
        {
            return true;
        }
        if let Ok(st) = Command::new("ydotool")
            .args(["key", "29:1", "47:1", "47:0", "29:0"])
            .status()
            && st.success()
        {
            return true;
        }
        if let Ok(st) = Command::new("xdotool")
            .args(["key", "--clearmodifiers", "ctrl+v"])
            .status()
            && st.success()
        {
            return true;
        }
        false
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        false
    }
}
