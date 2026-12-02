use chrono::Local;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const DEFAULT_MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
pub const DEFAULT_MAX_LOG_FILES: usize = 5;

struct RotatingState {
    dir: PathBuf,
    base_name: String,
    max_bytes: u64,
    max_files: usize,
    file: Option<File>,
    current_size: u64,
    disabled_due_to_io_error: bool,
}

impl RotatingState {
    fn active_path(&self) -> PathBuf {
        self.dir.join(&self.base_name)
    }

    fn rotated_path(&self, index: usize) -> PathBuf {
        let stem = self
            .base_name
            .strip_suffix(".log")
            .unwrap_or(&self.base_name);
        self.dir.join(format!("{stem}.{index}.log"))
    }

    fn ensure_open(&mut self) -> io::Result<&mut File> {
        if self.file.is_none() {
            fs::create_dir_all(&self.dir)?;
            let path = self.active_path();
            let file = OpenOptions::new().create(true).append(true).open(&path)?;
            self.current_size = file.metadata().map(|m| m.len()).unwrap_or(0);
            self.file = Some(file);
        }
        Ok(self.file.as_mut().expect("log file initialized"))
    }

    fn rotate(&mut self) -> io::Result<()> {
        if let Some(mut f) = self.file.take() {
            let _ = f.flush();
        }
        if self.max_files > 1 {
            let oldest = self.rotated_path(self.max_files - 1);
            if oldest.exists() {
                let _ = fs::remove_file(&oldest);
            }
            for idx in (1..self.max_files - 1).rev() {
                let src = self.rotated_path(idx);
                let dst = self.rotated_path(idx + 1);
                if src.exists() {
                    let _ = fs::rename(&src, &dst);
                }
            }
            let active = self.active_path();
            if active.exists() {
                let _ = fs::rename(&active, self.rotated_path(1));
            }
        } else {
            let _ = fs::remove_file(self.active_path());
        }
        self.current_size = 0;
        self.ensure_open().map(|_| ())
    }

    fn write_bytes(&mut self, buf: &[u8]) -> io::Result<()> {
        if buf.is_empty() || self.disabled_due_to_io_error {
            return Ok(());
        }
        if self.current_size > 0
            && self.current_size.saturating_add(buf.len() as u64) > self.max_bytes
        {
            self.rotate()?;
        }
        let file = self.ensure_open()?;
        file.write_all(buf)?;
        self.current_size = self.current_size.saturating_add(buf.len() as u64);
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(f) = &mut self.file {
            f.flush()?;
        }
        Ok(())
    }
}

/// Size-rotating persistent log file sink bounded to `max_bytes * max_files`.
pub struct RotatingLogFile {
    state: Mutex<RotatingState>,
    also_stderr: bool,
}

impl RotatingLogFile {
    pub fn new(
        dir: impl Into<PathBuf>,
        base_name: impl Into<String>,
        max_bytes: u64,
        max_files: usize,
        also_stderr: bool,
    ) -> Self {
        Self {
            state: Mutex::new(RotatingState {
                dir: dir.into(),
                base_name: base_name.into(),
                max_bytes: max_bytes.max(1024),
                max_files: max_files.max(1),
                file: None,
                current_size: 0,
                disabled_due_to_io_error: false,
            }),
            also_stderr,
        }
    }

    pub fn log_dir(&self) -> PathBuf {
        self.state.lock().map(|s| s.dir.clone()).unwrap_or_default()
    }

    pub fn active_log_path(&self) -> PathBuf {
        self.state
            .lock()
            .map(|s| s.active_path())
            .unwrap_or_default()
    }

    pub fn write_all_and_flush(&self, bytes: &[u8]) {
        if let Ok(mut guard) = self.state.lock() {
            if guard.write_bytes(bytes).is_err() {
                guard.disabled_due_to_io_error = true;
            } else {
                let _ = guard.flush();
            }
        }
        if self.also_stderr {
            let _ = io::stderr().write_all(bytes);
        }
    }
}

pub struct LogSinkWriter {
    target: Arc<RotatingLogFile>,
}

impl LogSinkWriter {
    pub fn new(target: Arc<RotatingLogFile>) -> Self {
        Self { target }
    }
}

impl Write for LogSinkWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Ok(mut guard) = self.target.state.lock()
            && guard.write_bytes(buf).is_err()
        {
            guard.disabled_due_to_io_error = true;
        }
        if self.target.also_stderr {
            let _ = io::stderr().write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Ok(mut guard) = self.target.state.lock() {
            guard.flush()?;
        }
        if self.target.also_stderr {
            let _ = io::stderr().flush();
        }
        Ok(())
    }
}

/// Installs a panic hook that appends panic diagnostics directly to the persistent log file
/// before delegating to any previously installed panic hook.
pub fn install_panic_hook(log_file: Arc<RotatingLogFile>) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "<unknown location>".to_string());
        let thread_name = std::thread::current()
            .name()
            .unwrap_or("<unnamed>")
            .to_string();
        let backtrace = std::backtrace::Backtrace::capture();

        let record = format!(
            "{timestamp} PANIC thread={thread_name} location={location} message={payload}\nbacktrace:\n{backtrace}\n"
        );
        log_file.write_all_and_flush(record.as_bytes());
        tracing::error!(
            thread = %thread_name,
            location = %location,
            message = %payload,
            "application panic captured"
        );

        previous(info);
    }));
}

pub fn ensure_log_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_logs_and_bounds_file_count() {
        let dir = std::env::temp_dir().join(format!("aqiro-log-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let sink = Arc::new(RotatingLogFile::new(&dir, "aqiro.log", 1024, 3, false));
        let mut writer = LogSinkWriter::new(sink.clone());

        let chunk = vec![b'A'; 400];
        for _ in 0..10 {
            writer.write_all(&chunk).expect("write log chunk");
            writer.write_all(b"\n").expect("write newline");
        }
        writer.flush().expect("flush");

        assert!(dir.join("aqiro.log").exists());
        assert!(dir.join("aqiro.1.log").exists());
        assert!(dir.join("aqiro.2.log").exists());
        assert!(!dir.join("aqiro.3.log").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
