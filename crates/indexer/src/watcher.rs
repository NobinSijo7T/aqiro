use crate::{FileIndex, IntelliWorkerHandle, build_entry_from_path};
use aqiro_core::SearchConfig;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

pub struct LiveFileWatcher {
    watcher: Mutex<RecommendedWatcher>,
    stop_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    exclusions: Arc<RwLock<(Vec<String>, Vec<PathBuf>)>>,
}

impl LiveFileWatcher {
    pub fn start(index: FileIndex, config: SearchConfig) -> Option<Arc<Self>> {
        Self::start_with_intelli(index, config, None)
    }

    pub fn start_with_intelli(
        index: FileIndex,
        config: SearchConfig,
        intelli_worker: Option<IntelliWorkerHandle>,
    ) -> Option<Arc<Self>> {
        let (ev_tx, ev_rx) = channel::<notify::Result<Event>>();
        let (stop_tx, stop_rx) = channel::<()>();

        let mut watcher = match notify::recommended_watcher(move |res| {
            let _ = ev_tx.send(res);
        }) {
            Ok(w) => w,
            Err(err) => {
                tracing::warn!(?err, "failed to create filesystem watcher");
                return None;
            }
        };

        let mut watched_count = 0_usize;
        for dir in &config.indexed_directories {
            if dir.exists() {
                if let Err(err) = watcher.watch(dir, RecursiveMode::Recursive) {
                    tracing::warn!(?err, path = %dir.display(), "failed to watch directory");
                } else {
                    watched_count += 1;
                }
            }
        }
        index.set_watching(watched_count > 0);

        let excluded_lower: Vec<String> = config
            .excluded_directories
            .iter()
            .map(|s| s.to_ascii_lowercase())
            .collect();
        let exclusions = Arc::new(RwLock::new((excluded_lower, config.excluded_paths.clone())));
        let thread_exclusions = exclusions.clone();

        std::thread::Builder::new()
            .name("aqiro-fs-watcher".to_string())
            .spawn(move || {
                let mut pending_upserts: HashSet<PathBuf> = HashSet::new();
                let mut pending_removals: HashSet<PathBuf> = HashSet::new();
                let mut batch_start: Option<Instant> = None;

                loop {
                    if stop_rx.try_recv().is_ok() {
                        break;
                    }

                    let timeout = if batch_start.is_some() {
                        Duration::from_millis(120)
                    } else {
                        Duration::from_millis(400)
                    };

                    match ev_rx.recv_timeout(timeout) {
                        Ok(Ok(event)) => {
                            let is_remove = matches!(event.kind, EventKind::Remove(_));
                            let (excluded_lower, excluded_paths) = thread_exclusions
                                .read()
                                .map(|exclusions| exclusions.clone())
                                .unwrap_or_default();
                            for path in event.paths {
                                if is_path_excluded(&path, &excluded_lower, &excluded_paths) {
                                    continue;
                                }
                                if is_remove || !path.exists() {
                                    pending_upserts.remove(&path);
                                    pending_removals.insert(path);
                                } else {
                                    pending_removals.remove(&path);
                                    pending_upserts.insert(path);
                                }
                                batch_start.get_or_insert_with(Instant::now);
                            }
                        }
                        Ok(Err(err)) => {
                            tracing::debug!(?err, "filesystem watcher event error");
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }

                    if let Some(started) = batch_start
                        && (started.elapsed() >= Duration::from_millis(220)
                            || pending_upserts.len() + pending_removals.len() >= 128)
                    {
                        let upserts: Vec<_> = pending_upserts
                            .drain()
                            .filter_map(|p| build_entry_from_path(&p))
                            .collect();
                        let removals: Vec<_> = pending_removals.drain().collect();
                        batch_start = None;
                        if !upserts.is_empty() || !removals.is_empty() {
                            if let Some(worker) = &intelli_worker {
                                let upsert_paths = upserts.iter().map(|e| e.path.clone()).collect();
                                worker.notify_paths_changed(upsert_paths, removals.clone());
                            }
                            index.apply_incremental_batch(&upserts, &removals);
                        }
                    }
                }
                index.set_watching(false);
            })
            .ok()?;

        Some(Arc::new(Self {
            watcher: Mutex::new(watcher),
            stop_tx: Mutex::new(Some(stop_tx)),
            exclusions,
        }))
    }

    pub fn reconfigure(&self, config: &SearchConfig) {
        let excluded_lower = config
            .excluded_directories
            .iter()
            .map(|s| s.to_ascii_lowercase())
            .collect();
        if let Ok(mut exclusions) = self.exclusions.write() {
            *exclusions = (excluded_lower, config.excluded_paths.clone());
        }
        let Ok(mut w) = self.watcher.lock() else {
            return;
        };
        for dir in &config.indexed_directories {
            if dir.exists() {
                let _ = w.watch(dir, RecursiveMode::Recursive);
            }
        }
    }
}

impl Drop for LiveFileWatcher {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.stop_tx.lock()
            && let Some(tx) = guard.take()
        {
            let _ = tx.send(());
        }
    }
}

fn is_path_excluded(path: &Path, excluded_lower: &[String], excluded_paths: &[PathBuf]) -> bool {
    if excluded_paths
        .iter()
        .any(|excluded| super::path_is_within(path, excluded))
    {
        return true;
    }
    for comp in path.components() {
        let s = comp.as_os_str().to_string_lossy().to_ascii_lowercase();
        if s.starts_with('.') && s != ".env" {
            return true;
        }
        if excluded_lower.iter().any(|ex| ex == &s) {
            return true;
        }
    }
    false
}
