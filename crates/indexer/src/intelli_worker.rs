use crate::FileIndex;
use crate::extractor::{
    ContentSourceKind, SupportedFileKind, classify_supported_extension, extract_file_content,
    fast_file_fingerprint,
};
use crate::intelli_store::{ChunkToPersist, IntelliProgressDetails, IntelliStore, QueuedJob};
use aqiro_core::{
    INTELLI_EXTRACTION_VERSION, IntelliIndexingStage, IntelliSearchConfig, IntelliStatsSnapshot,
    PerformanceProfile, SearchConfig,
};
use aqiro_ocr::OcrService;
use aqiro_platform::SystemResourceState;
use aqiro_semantic::{SEMANTIC_MODEL_VERSION, SemanticService, TextSegmentInput, chunk_segments};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, UNIX_EPOCH};
use walkdir::WalkDir;

type PendingQuerySender = Sender<Result<Vec<f32>, String>>;
type PendingQueries = Arc<Mutex<std::collections::HashMap<u64, PendingQuerySender>>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum WorkerCmd {
    ScanFileIndex,
    NotifyPathsChanged {
        upserts: Vec<PathBuf>,
        removals: Vec<PathBuf>,
    },
    Pause,
    Resume,
    RebuildAll,
    ClearIndex,
    UpdateConfig {
        search: Box<SearchConfig>,
        intelli: Box<IntelliSearchConfig>,
    },
    LoadModels {
        load_ocr: bool,
        load_semantic: bool,
    },
    UnloadModels,
    EmbedQuery {
        request_id: u64,
        query: String,
    },
    Shutdown,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
enum WorkerIpcMessage {
    Status(IntelliStatsSnapshot),
    QueryEmbedding {
        request_id: u64,
        result: Result<Vec<f32>, String>,
    },
}

enum WorkerManagerEvent {
    Command(WorkerCmd),
    Restart,
    Ipc {
        generation: u64,
        message: WorkerIpcMessage,
    },
    Stderr {
        generation: u64,
        line: String,
    },
}

struct RunningIndexerProcess {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
}

#[derive(Clone)]
pub struct IntelliWorkerHandle {
    store: IntelliStore,
    cmd_tx: Sender<WorkerCmd>,
    paused: Arc<AtomicBool>,
    background_indexing_enabled: Arc<AtomicBool>,
    keep_ocr_loaded: Arc<AtomicBool>,
    live_state: Arc<RwLock<WorkerLiveState>>,
    cached_db_stats: Arc<RwLock<crate::intelli_store::DbAggregateStats>>,
    remote_stats: Arc<RwLock<Option<IntelliStatsSnapshot>>>,
    remote_stats_live: Arc<AtomicBool>,
    lifetime: Arc<()>,
    next_query_id: Arc<std::sync::atomic::AtomicU64>,
    pending_queries: PendingQueries,
    restart_tx: Option<Sender<WorkerManagerEvent>>,
}

struct WorkerLiveState {
    stage: IntelliIndexingStage,
    status_detail: String,
    total_discovered_files: usize,
    on_battery: bool,
    active_file: Option<String>,
    batch_completed: usize,
    batch_total: usize,
}

impl Default for WorkerLiveState {
    fn default() -> Self {
        Self {
            stage: IntelliIndexingStage::Idle,
            status_detail: "Ready".to_string(),
            total_discovered_files: 0,
            on_battery: false,
            active_file: None,
            batch_completed: 0,
            batch_total: 0,
        }
    }
}

impl IntelliWorkerHandle {
    pub fn start(
        store: IntelliStore,
        file_index: FileIndex,
        search_cfg: SearchConfig,
        intelli_cfg: IntelliSearchConfig,
    ) -> Self {
        Self::start_with_mode(store, file_index, search_cfg, intelli_cfg, true)
    }

    fn start_local(
        store: IntelliStore,
        file_index: FileIndex,
        search_cfg: SearchConfig,
        intelli_cfg: IntelliSearchConfig,
    ) -> Self {
        Self::start_with_mode(store, file_index, search_cfg, intelli_cfg, false)
    }

    fn start_with_mode(
        store: IntelliStore,
        file_index: FileIndex,
        search_cfg: SearchConfig,
        intelli_cfg: IntelliSearchConfig,
        process_backed: bool,
    ) -> Self {
        let (cmd_tx, cmd_rx) = channel::<WorkerCmd>();
        let paused = Arc::new(AtomicBool::new(!intelli_cfg.background_indexing_enabled));
        let background_indexing_enabled =
            Arc::new(AtomicBool::new(intelli_cfg.background_indexing_enabled));
        let keep_ocr_loaded = Arc::new(AtomicBool::new(true));
        let live_state = Arc::new(RwLock::new(WorkerLiveState::default()));
        let cached_db_stats = Arc::new(RwLock::new(store.stats()));
        let remote_stats = Arc::new(RwLock::new(None));
        let remote_stats_live = Arc::new(AtomicBool::new(false));
        let lifetime = Arc::new(());
        let next_query_id = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let pending_queries: PendingQueries =
            Arc::new(Mutex::new(std::collections::HashMap::new()));

        // In the UI process, index work runs in a child process. The child is
        // the sole SQLite/Tantivy writer; the UI talks to it over a compact
        // line-oriented JSON protocol on stdin/stdout.
        if process_backed {
            let (manager_tx, manager_rx) = channel::<WorkerManagerEvent>();
            let command_forwarder = manager_tx.clone();
            std::thread::Builder::new()
                .name("aqiro-intelli-ipc-command".into())
                .spawn(move || {
                    while let Ok(command) = cmd_rx.recv() {
                        let shutdown = matches!(command, WorkerCmd::Shutdown);
                        if command_forwarder
                            .send(WorkerManagerEvent::Command(command))
                            .is_err()
                            || shutdown
                        {
                            break;
                        }
                    }
                })
                .ok();

            if let Ok(mut slot) = remote_stats.write() {
                let db = cached_db_stats
                    .read()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                let mut initial = IntelliStatsSnapshot {
                    status_detail: "Starting IntelliSearch worker...".into(),
                    storage_bytes: store.storage_bytes(),
                    ..IntelliStatsSnapshot::default()
                };
                apply_db_stats_to_snapshot(&mut initial, db, store.storage_bytes());
                *slot = Some(initial);
            }
            let manager_status = remote_stats.clone();
            let manager_live = remote_stats_live.clone();
            let manager_pending = pending_queries.clone();
            let event_tx = manager_tx.clone();
            std::thread::Builder::new()
                .name("aqiro-intelli-process-manager".into())
                .spawn(move || {
                    run_worker_process_manager(
                        manager_rx,
                        event_tx,
                        manager_status,
                        manager_live,
                        manager_pending,
                    );
                })
                .ok();

            return Self {
                store,
                cmd_tx,
                paused,
                background_indexing_enabled,
                keep_ocr_loaded,
                live_state,
                cached_db_stats,
                remote_stats,
                remote_stats_live,
                lifetime,
                next_query_id,
                pending_queries,
                restart_tx: Some(manager_tx),
            };
        }

        let store_bg = store.clone();
        let paused_bg = paused.clone();
        let keep_ocr_bg = keep_ocr_loaded.clone();
        let live_bg = live_state.clone();

        std::thread::Builder::new()
            .name("aqiro-intelli-worker".to_string())
            .spawn(move || {
                run_worker_loop(
                    store_bg,
                    file_index,
                    search_cfg,
                    intelli_cfg,
                    cmd_rx,
                    paused_bg,
                    keep_ocr_bg,
                    live_bg,
                );
            })
            .ok();

        let _ = cmd_tx.send(WorkerCmd::LoadModels {
            load_ocr: true,
            load_semantic: false,
        });

        Self {
            store,
            cmd_tx,
            paused,
            background_indexing_enabled,
            keep_ocr_loaded,
            live_state,
            cached_db_stats,
            remote_stats,
            remote_stats_live,
            lifetime,
            next_query_id,
            pending_queries,
            restart_tx: None,
        }
    }

    pub fn store(&self) -> &IntelliStore {
        &self.store
    }

    pub fn request_scan(&self) {
        let _ = self.cmd_tx.send(WorkerCmd::ScanFileIndex);
    }

    pub fn notify_paths_changed(&self, upserts: Vec<PathBuf>, removals: Vec<PathBuf>) {
        if upserts.is_empty() && removals.is_empty() {
            return;
        }
        let _ = self
            .cmd_tx
            .send(WorkerCmd::NotifyPathsChanged { upserts, removals });
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.send(WorkerCmd::Pause);
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
        let _ = self.cmd_tx.send(WorkerCmd::Resume);
    }

    pub fn rebuild(&self) {
        self.paused.store(false, Ordering::SeqCst);
        let _ = self.cmd_tx.send(WorkerCmd::RebuildAll);
    }

    pub fn clear_index(&self) {
        let _ = self.cmd_tx.send(WorkerCmd::ClearIndex);
    }

    pub fn update_config(&self, search: SearchConfig, intelli: IntelliSearchConfig) {
        let background_enabled = intelli.background_indexing_enabled;
        let previous = self
            .background_indexing_enabled
            .swap(background_enabled, Ordering::SeqCst);
        if previous != background_enabled {
            self.paused.store(!background_enabled, Ordering::SeqCst);
        }
        let _ = self.cmd_tx.send(WorkerCmd::UpdateConfig {
            search: Box::new(search),
            intelli: Box::new(intelli),
        });
    }

    pub fn load_models_now(&self) {
        self.keep_ocr_loaded.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.send(WorkerCmd::LoadModels {
            load_ocr: true,
            load_semantic: true,
        });
    }

    pub fn unload_models_now(&self) {
        self.keep_ocr_loaded.store(false, Ordering::SeqCst);
        let _ = self.cmd_tx.send(WorkerCmd::UnloadModels);
    }

    pub fn retry_worker(&self) {
        if let Some(restart_tx) = &self.restart_tx {
            let _ = restart_tx.send(WorkerManagerEvent::Restart);
        }
    }

    /// Runs query embedding in the worker process so inference cannot occupy
    /// the UI process or its async search runtime.
    pub fn embed_query_sync(&self, query: &str) -> Result<Vec<f32>, String> {
        let request_id = self.next_query_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending_queries
            .lock()
            .map_err(|_| "query queue poisoned")?
            .insert(request_id, tx);
        if self
            .cmd_tx
            .send(WorkerCmd::EmbedQuery {
                request_id,
                query: query.to_string(),
            })
            .is_err()
        {
            self.pending_queries
                .lock()
                .ok()
                .map(|mut q| q.remove(&request_id));
            return Err("IntelliSearch worker is unavailable".into());
        }
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(result) => result,
            Err(_) => {
                if let Ok(mut pending) = self.pending_queries.lock() {
                    pending.remove(&request_id);
                }
                Err("IntelliSearch worker query timed out".to_string())
            }
        }
    }

    pub fn models_available(&self) -> (bool, bool) {
        (OcrService::is_available(), SemanticService::is_available())
    }

    pub fn progress_details(&self, pending_offset: usize) -> IntelliProgressDetails {
        self.store.progress_details(pending_offset, 64, 10)
    }

    pub fn stats_snapshot(&self) -> IntelliStatsSnapshot {
        if let Some(mut snapshot) = self.remote_stats.read().ok().and_then(|s| s.clone()) {
            let has_live_ipc = self.remote_stats_live.load(Ordering::Relaxed);
            if !has_live_ipc || snapshot.stage == IntelliIndexingStage::Failed {
                let db = self.read_or_cached_db_stats();
                apply_db_stats_to_snapshot(&mut snapshot, db, self.store.storage_bytes());
            }
            return snapshot;
        }
        let db = self.read_or_cached_db_stats();
        let live = self.live_state.read().expect("intelli live state lock");
        let is_paused = self.paused.load(Ordering::Relaxed);
        let stage = if is_paused {
            IntelliIndexingStage::Paused
        } else {
            live.stage
        };
        let active = usize::from(live.active_file.is_some());
        let batch_completed = live.batch_completed.max(db.total_indexed_documents);
        let batch_total = live.batch_total.max(
            batch_completed
                .saturating_add(db.queued_jobs)
                .saturating_add(active),
        );
        IntelliStatsSnapshot {
            stage,
            is_paused,
            total_discovered_files: live.total_discovered_files,
            active_file: live.active_file.clone(),
            batch_completed,
            batch_total,
            total_indexed_documents: db.total_indexed_documents,
            images_processed: db.images_processed,
            pdfs_processed: db.pdfs_processed,
            text_files_processed: db.text_files_processed,
            ocr_jobs_completed: db.ocr_jobs_completed,
            semantic_chunks_created: db.semantic_chunks_created,
            queued_jobs: db.queued_jobs,
            storage_bytes: self.store.storage_bytes(),
            last_indexed_epoch: db.last_indexed_epoch,
            failures: db.failures,
            ocr_model_loaded: OcrService::is_loaded(),
            semantic_model_loaded: SemanticService::is_loaded(),
            on_battery: live.on_battery,
            status_detail: live.status_detail.clone(),
        }
    }

    fn read_or_cached_db_stats(&self) -> crate::intelli_store::DbAggregateStats {
        if let Some(fresh) = self.store.try_stats() {
            if let Ok(mut cached) = self.cached_db_stats.write() {
                *cached = fresh.clone();
            }
            fresh
        } else {
            self.cached_db_stats
                .read()
                .map(|cached| cached.clone())
                .unwrap_or_default()
        }
    }
}

fn apply_db_stats_to_snapshot(
    snapshot: &mut IntelliStatsSnapshot,
    db: crate::intelli_store::DbAggregateStats,
    storage_bytes: u64,
) {
    snapshot.total_indexed_documents = db.total_indexed_documents;
    snapshot.images_processed = db.images_processed;
    snapshot.pdfs_processed = db.pdfs_processed;
    snapshot.text_files_processed = db.text_files_processed;
    snapshot.ocr_jobs_completed = db.ocr_jobs_completed;
    snapshot.semantic_chunks_created = db.semantic_chunks_created;
    snapshot.queued_jobs = db.queued_jobs;
    snapshot.last_indexed_epoch = db.last_indexed_epoch;
    snapshot.failures = db.failures;
    if storage_bytes > 0 || snapshot.storage_bytes == 0 {
        snapshot.storage_bytes = storage_bytes;
    }
}

const WORKER_STARTUP_TIMEOUT: Duration = Duration::from_secs(20);

fn spawn_indexer_process() -> Result<
    (
        std::process::Child,
        std::process::ChildStdin,
        std::process::ChildStdout,
        std::process::ChildStderr,
    ),
    String,
> {
    use std::process::{Command, Stdio};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.arg("--intelli-worker")
        .env("AQIRO_INTELLI_WORKER_CHILD", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "worker stdin unavailable".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "worker stdout unavailable".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "worker stderr unavailable".to_string())?;
    Ok((child, stdin, stdout, stderr))
}

fn start_managed_indexer_process(
    generation: u64,
    manager_tx: &Sender<WorkerManagerEvent>,
) -> Result<RunningIndexerProcess, String> {
    use std::io::{BufRead, BufReader};

    let (mut child, stdin, stdout, stderr) = spawn_indexer_process()?;
    let (ready_tx, ready_rx) = channel::<()>();
    let stdout_tx = manager_tx.clone();
    std::thread::Builder::new()
        .name(format!("aqiro-intelli-stdout-{generation}"))
        .spawn(move || {
            let mut ready_tx = Some(ready_tx);
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(message) = serde_json::from_str::<WorkerIpcMessage>(&line) {
                    if matches!(message, WorkerIpcMessage::Status(_))
                        && let Some(tx) = ready_tx.take()
                    {
                        let _ = tx.send(());
                    }
                    if stdout_tx
                        .send(WorkerManagerEvent::Ipc {
                            generation,
                            message,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
        })
        .map_err(|err| {
            let _ = child.kill();
            let _ = child.wait();
            format!("failed to start worker status reader: {err}")
        })?;

    let stderr_tx = manager_tx.clone();
    let startup_stderr = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured_stderr = startup_stderr.clone();
    std::thread::Builder::new()
        .name(format!("aqiro-intelli-stderr-{generation}"))
        .spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                tracing::error!(worker_stderr = %line, "IntelliSearch worker reported an error");
                if let Ok(mut lines) = captured_stderr.lock() {
                    lines.push(line.clone());
                }
                if stderr_tx
                    .send(WorkerManagerEvent::Stderr { generation, line })
                    .is_err()
                {
                    break;
                }
            }
        })
        .map_err(|err| {
            let _ = child.kill();
            let _ = child.wait();
            format!("failed to start worker error reader: {err}")
        })?;

    let startup_deadline = Instant::now() + WORKER_STARTUP_TIMEOUT;
    loop {
        match ready_rx.try_recv() {
            Ok(()) => {
                return Ok(RunningIndexerProcess {
                    child,
                    stdin: Some(stdin),
                });
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        if let Some(exit_status) = child.try_wait().map_err(|err| err.to_string())? {
            let _ = child.wait();
            let stderr = startup_stderr
                .lock()
                .map(|lines| lines.join("; "))
                .unwrap_or_default();
            return Err(if stderr.is_empty() {
                format!("worker exited with {exit_status}")
            } else {
                format!("worker exited with {exit_status}: {stderr}")
            });
        }
        if Instant::now() >= startup_deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    let stderr = startup_stderr
        .lock()
        .map(|lines| lines.join("; "))
        .unwrap_or_default();
    if stderr.is_empty() {
        Err("worker did not publish startup status".into())
    } else {
        Err(format!("worker did not publish startup status: {stderr}"))
    }
}

fn launch_with_lock_retry(
    generation: u64,
    manager_tx: &Sender<WorkerManagerEvent>,
) -> Result<RunningIndexerProcess, String> {
    let mut last_error = None;
    let mut timeout_retries = 0_u8;
    for attempt in 0..8 {
        match start_managed_indexer_process(generation, manager_tx) {
            Ok(process) => return Ok(process),
            Err(err) => {
                let is_lock_busy =
                    err.contains("LockBusy") || err.contains("Failed to acquire index lock");
                let is_startup_timeout = err.contains("worker did not publish startup status");
                let can_retry = if is_lock_busy {
                    true
                } else if is_startup_timeout && timeout_retries < 1 {
                    timeout_retries += 1;
                    true
                } else {
                    false
                };
                last_error = Some(err);
                if !can_retry || attempt == 7 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
    Err(last_error.unwrap_or_else(|| "worker failed to start".into()))
}

fn set_remote_worker_status(
    status: &Arc<RwLock<Option<IntelliStatsSnapshot>>>,
    live: &Arc<AtomicBool>,
    stage: IntelliIndexingStage,
    detail: String,
) {
    live.store(false, Ordering::Relaxed);
    if let Ok(mut slot) = status.write() {
        let mut snapshot = slot.clone().unwrap_or_default();
        snapshot.stage = stage;
        snapshot.status_detail = detail;
        if stage == IntelliIndexingStage::Failed {
            snapshot.active_file = None;
            snapshot.is_paused = false;
        }
        *slot = Some(snapshot);
    }
}

fn fail_pending_queries(pending: &PendingQueries, error: &str) {
    if let Ok(mut requests) = pending.lock() {
        for (_, tx) in requests.drain() {
            let _ = tx.send(Err(error.to_string()));
        }
    }
}

fn stop_managed_process(process: &mut RunningIndexerProcess) {
    if let Some(stdin) = process.stdin.take() {
        drop(stdin);
    }
    let _ = process.child.kill();
    let _ = process.child.wait();
}

fn run_worker_process_manager(
    event_rx: Receiver<WorkerManagerEvent>,
    event_tx: Sender<WorkerManagerEvent>,
    status: Arc<RwLock<Option<IntelliStatsSnapshot>>>,
    live: Arc<AtomicBool>,
    pending: PendingQueries,
) {
    use std::io::Write;

    let mut generation = 1_u64;
    let mut last_error: Option<String> = None;
    let mut running = match launch_with_lock_retry(generation, &event_tx) {
        Ok(process) => Some(process),
        Err(err) => {
            set_remote_worker_status(
                &status,
                &live,
                IntelliIndexingStage::Failed,
                format!("Indexer process failed to start: {err}"),
            );
            None
        }
    };

    loop {
        match event_rx.recv_timeout(Duration::from_millis(250)) {
            Ok(WorkerManagerEvent::Command(WorkerCmd::Shutdown))
            | Err(RecvTimeoutError::Disconnected) => {
                if let Some(mut process) = running.take() {
                    if let Some(stdin) = process.stdin.as_mut() {
                        let command = WorkerCmd::Shutdown;
                        let _ = serde_json::to_writer(&mut *stdin, &command);
                        let _ = stdin.write_all(b"\n");
                        let _ = stdin.flush();
                    }
                    process.stdin.take();
                    let deadline = Instant::now() + Duration::from_secs(2);
                    while Instant::now() < deadline {
                        if process.child.try_wait().ok().flatten().is_some() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    if process.child.try_wait().ok().flatten().is_none() {
                        stop_managed_process(&mut process);
                    }
                }
                fail_pending_queries(&pending, "IntelliSearch worker stopped");
                break;
            }
            Ok(WorkerManagerEvent::Restart) => {
                if let Some(mut process) = running.take() {
                    stop_managed_process(&mut process);
                }
                fail_pending_queries(&pending, "IntelliSearch worker restarted");
                generation = generation.saturating_add(1);
                last_error = None;
                set_remote_worker_status(
                    &status,
                    &live,
                    IntelliIndexingStage::Idle,
                    "Restarting IntelliSearch worker...".into(),
                );
                match launch_with_lock_retry(generation, &event_tx) {
                    Ok(process) => running = Some(process),
                    Err(err) => set_remote_worker_status(
                        &status,
                        &live,
                        IntelliIndexingStage::Failed,
                        format!("Indexer retry failed: {err}"),
                    ),
                }
            }
            Ok(WorkerManagerEvent::Command(command)) => {
                if let Some(process) = running.as_mut() {
                    let Some(stdin) = process.stdin.as_mut() else {
                        continue;
                    };
                    if serde_json::to_writer(&mut *stdin, &command).is_err()
                        || stdin.write_all(b"\n").is_err()
                        || stdin.flush().is_err()
                    {
                        let detail = "failed to send command to IntelliSearch worker".to_string();
                        stop_managed_process(process);
                        running = None;
                        set_remote_worker_status(
                            &status,
                            &live,
                            IntelliIndexingStage::Failed,
                            detail.clone(),
                        );
                        fail_pending_queries(&pending, &detail);
                    }
                }
            }
            Ok(WorkerManagerEvent::Ipc {
                generation: event_generation,
                message,
            }) if event_generation == generation => match message {
                WorkerIpcMessage::Status(snapshot) => {
                    live.store(true, Ordering::Relaxed);
                    if let Ok(mut slot) = status.write() {
                        *slot = Some(snapshot);
                    }
                }
                WorkerIpcMessage::QueryEmbedding { request_id, result } => {
                    if let Ok(mut requests) = pending.lock()
                        && let Some(tx) = requests.remove(&request_id)
                    {
                        let _ = tx.send(result);
                    }
                }
            },
            Ok(WorkerManagerEvent::Stderr {
                generation: event_generation,
                line,
            }) if event_generation == generation => {
                tracing::error!(worker_stderr = %line, "IntelliSearch worker reported an error");
                last_error = Some(line);
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
        }

        if let Some(process) = running.as_mut()
            && let Ok(Some(exit_status)) = process.child.try_wait()
        {
            let detail = last_error
                .take()
                .map(|line| format!(": {line}"))
                .unwrap_or_default();
            set_remote_worker_status(
                &status,
                &live,
                IntelliIndexingStage::Failed,
                format!("Indexer process exited with {exit_status}{detail}"),
            );
            fail_pending_queries(&pending, "IntelliSearch worker exited unexpectedly");
            running = None;
        }
    }
}

/// Entry point for the hidden `--intelli-worker` child process.
pub fn run_worker_process() -> Result<(), String> {
    use std::io::{BufRead, Write};
    let config = aqiro_core::AppConfig::load_or_default();
    let paths = aqiro_core::AppConfig::paths();
    let store = IntelliStore::open(&paths.intelli_db_path(), &paths.intelli_tantivy_dir())?;
    let shutdown_store = store.clone();
    // FileIndex is not used for discovery by the Intelli worker; its selected
    // folders are walked directly. Avoid opening the UI's filename Tantivy index.
    let file_index = FileIndex::new();
    let handle = IntelliWorkerHandle::start_local(
        store,
        file_index,
        config.search.clone(),
        config.intelli.clone(),
    );

    let (shutdown_tx, shutdown_rx) = channel::<()>();
    let status_handle = handle.clone();
    let stdout = std::sync::Arc::new(Mutex::new(std::io::stdout()));
    let status_out = stdout.clone();
    let status_thread = std::thread::Builder::new()
        .name("aqiro-intelli-ipc-publish".into())
        .spawn(move || {
            loop {
                let snapshot = status_handle.stats_snapshot();
                let Ok(mut out) = status_out.lock() else {
                    break;
                };
                if serde_json::to_writer(&mut *out, &WorkerIpcMessage::Status(snapshot)).is_err()
                    || out.write_all(b"\n").is_err()
                    || out.flush().is_err()
                {
                    break;
                }
                drop(out);
                if shutdown_rx.recv_timeout(Duration::from_millis(500)).is_ok() {
                    break;
                }
            }
        })
        .map_err(|e| e.to_string())?;

    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let command: WorkerCmd = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        match command {
            WorkerCmd::EmbedQuery { request_id, query } => {
                let query_out = stdout.clone();
                std::thread::Builder::new()
                    .name("aqiro-intelli-query-embedding".into())
                    .spawn(move || {
                        let result = SemanticService::embed_query(&query);
                        if let Ok(mut out) = query_out.lock()
                            && serde_json::to_writer(
                                &mut *out,
                                &WorkerIpcMessage::QueryEmbedding { request_id, result },
                            )
                            .is_ok()
                        {
                            let _ = out.write_all(b"\n");
                            let _ = out.flush();
                        }
                    })
                    .map_err(|e| e.to_string())?;
            }
            command => {
                let shutdown = matches!(command, WorkerCmd::Shutdown);
                handle.cmd_tx.send(command).map_err(|e| e.to_string())?;
                if shutdown {
                    break;
                }
            }
        }
    }
    let _ = handle.cmd_tx.send(WorkerCmd::Shutdown);
    let _ = shutdown_tx.send(());
    let _ = status_thread.join();
    shutdown_store.checkpoint_wal();
    Ok(())
}

impl Drop for IntelliWorkerHandle {
    fn drop(&mut self) {
        if Arc::strong_count(&self.lifetime) == 1 {
            let _ = self.cmd_tx.send(WorkerCmd::Shutdown);
        }
    }
}

fn handle_load_models(load_ocr: bool, load_semantic: bool) {
    if load_ocr && let Err(err) = OcrService::preload() {
        tracing::warn!(%err, "failed preloading PP-OCRv5 model");
    }
    if load_semantic && let Err(err) = SemanticService::preload() {
        tracing::warn!(%err, "failed preloading semantic model");
    }
}

#[allow(clippy::too_many_arguments)]
fn run_worker_loop(
    store: IntelliStore,
    file_index: FileIndex,
    mut search_cfg: SearchConfig,
    mut intelli_cfg: IntelliSearchConfig,
    cmd_rx: Receiver<WorkerCmd>,
    paused: Arc<AtomicBool>,
    keep_ocr_loaded: Arc<AtomicBool>,
    live: Arc<RwLock<WorkerLiveState>>,
) {
    let mut last_scan = Instant::now();
    let mut did_initial_sync = false;
    let mut needs_refill = false;
    let mut last_file_epoch: Option<i64> = None;
    let mut tokenizer_cache = None;
    let mut last_resource_check = Instant::now() - Duration::from_secs(60);
    let mut last_storage_refresh = Instant::now();
    let mut sys_res = SystemResourceState::default();

    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                WorkerCmd::Shutdown => return,
                WorkerCmd::Pause => {
                    set_live(&live, IntelliIndexingStage::Paused, "Paused by user", None);
                }
                WorkerCmd::Resume => {
                    set_live(&live, IntelliIndexingStage::Idle, "Resuming...", None);
                }
                WorkerCmd::UpdateConfig { search, intelli } => {
                    let had_dirs = !intelli_cfg.indexed_directories.is_empty();
                    search_cfg = *search;
                    intelli_cfg = *intelli;
                    if had_dirs && intelli_cfg.indexed_directories.is_empty() {
                        clear_store_and_reset_progress(&store, &live);
                    }
                    did_initial_sync = false;
                }
                WorkerCmd::ClearIndex => {
                    clear_store_and_reset_progress(&store, &live);
                    OcrService::unload_now();
                    SemanticService::unload_now();
                    set_live(&live, IntelliIndexingStage::Idle, "Index cleared", None);
                }
                WorkerCmd::RebuildAll => {
                    clear_store_and_reset_progress(&store, &live);
                    needs_refill = sync_file_index_into_queue(
                        &store,
                        &file_index,
                        &search_cfg,
                        &intelli_cfg,
                        &live,
                    );
                    did_initial_sync = true;
                    last_file_epoch = file_index.stats().last_indexed_epoch;
                    last_scan = Instant::now();
                }
                WorkerCmd::ScanFileIndex => {
                    needs_refill = sync_file_index_into_queue(
                        &store,
                        &file_index,
                        &search_cfg,
                        &intelli_cfg,
                        &live,
                    );
                    did_initial_sync = true;
                    last_file_epoch = file_index.stats().last_indexed_epoch;
                    last_scan = Instant::now();
                }
                WorkerCmd::NotifyPathsChanged { upserts, removals } => {
                    let _ = store.remove_paths(&removals);
                    let jobs = collect_eligible_jobs(upserts, &search_cfg, &intelli_cfg);
                    if !jobs.is_empty() {
                        let enqueued = store
                            .enqueue_jobs(&jobs, intelli_cfg.max_queued_jobs.max(1))
                            .unwrap_or(0);
                        needs_refill |= enqueued < jobs.len();
                    }
                }
                WorkerCmd::LoadModels {
                    load_ocr,
                    load_semantic,
                } => {
                    keep_ocr_loaded.store(load_ocr, Ordering::SeqCst);
                    handle_load_models(load_ocr, load_semantic);
                }
                WorkerCmd::UnloadModels => {
                    keep_ocr_loaded.store(false, Ordering::SeqCst);
                    OcrService::unload_now();
                    SemanticService::unload_now();
                    aqiro_platform::trim_process_memory();
                }
                WorkerCmd::EmbedQuery { .. } => {}
            }
        }

        if last_resource_check.elapsed() >= Duration::from_secs(3) {
            sys_res = SystemResourceState::sample();
            last_resource_check = Instant::now();
            if let Ok(mut g) = live.write() {
                g.on_battery = sys_res.on_battery;
            }
        }

        // Unload heavy ML sessions after configured idle period and trim memory.
        let idle_dur = Duration::from_secs(intelli_cfg.model_idle_unload_secs.max(10));
        let ocr_unloaded = if !keep_ocr_loaded.load(Ordering::Relaxed) {
            OcrService::unload_if_idle(idle_dur)
        } else {
            false
        };
        let sem_unloaded = SemanticService::unload_if_idle(idle_dur);
        if sem_unloaded {
            tokenizer_cache = None;
        }
        if ocr_unloaded || sem_unloaded {
            aqiro_platform::trim_process_memory();
        }

        if paused.load(Ordering::Relaxed) || intelli_cfg.indexed_directories.is_empty() {
            if intelli_cfg.indexed_directories.is_empty() {
                set_live(
                    &live,
                    IntelliIndexingStage::Idle,
                    "No Intelli Search folders selected",
                    Some(0),
                );
            }
            match cmd_rx.recv_timeout(Duration::from_secs(2)) {
                Ok(WorkerCmd::Shutdown) => return,
                Ok(other) => match other {
                    WorkerCmd::Pause => {
                        set_live(&live, IntelliIndexingStage::Paused, "Paused by user", None);
                    }
                    WorkerCmd::Resume => {
                        set_live(&live, IntelliIndexingStage::Idle, "Resuming...", None);
                    }
                    WorkerCmd::UpdateConfig { search, intelli } => {
                        let had_dirs = !intelli_cfg.indexed_directories.is_empty();
                        search_cfg = *search;
                        intelli_cfg = *intelli;
                        if had_dirs && intelli_cfg.indexed_directories.is_empty() {
                            clear_store_and_reset_progress(&store, &live);
                        }
                        did_initial_sync = false;
                    }
                    WorkerCmd::ClearIndex => {
                        clear_store_and_reset_progress(&store, &live);
                        OcrService::unload_now();
                        SemanticService::unload_now();
                        tokenizer_cache = None;
                        aqiro_platform::trim_process_memory();
                        set_live(&live, IntelliIndexingStage::Idle, "Index cleared", None);
                    }
                    WorkerCmd::RebuildAll => {
                        clear_store_and_reset_progress(&store, &live);
                        needs_refill = sync_file_index_into_queue(
                            &store,
                            &file_index,
                            &search_cfg,
                            &intelli_cfg,
                            &live,
                        );
                        did_initial_sync = true;
                        last_file_epoch = file_index.stats().last_indexed_epoch;
                        last_scan = Instant::now();
                    }
                    WorkerCmd::ScanFileIndex => {
                        needs_refill = sync_file_index_into_queue(
                            &store,
                            &file_index,
                            &search_cfg,
                            &intelli_cfg,
                            &live,
                        );
                        did_initial_sync = true;
                        last_file_epoch = file_index.stats().last_indexed_epoch;
                        last_scan = Instant::now();
                    }
                    WorkerCmd::NotifyPathsChanged { upserts, removals } => {
                        let _ = store.remove_paths(&removals);
                        let jobs = collect_eligible_jobs(upserts, &search_cfg, &intelli_cfg);
                        if !jobs.is_empty() {
                            let enqueued = store
                                .enqueue_jobs(&jobs, intelli_cfg.max_queued_jobs.max(1))
                                .unwrap_or(0);
                            needs_refill |= enqueued < jobs.len();
                        }
                    }
                    WorkerCmd::LoadModels {
                        load_ocr,
                        load_semantic,
                    } => {
                        keep_ocr_loaded.store(load_ocr, Ordering::SeqCst);
                        handle_load_models(load_ocr, load_semantic);
                    }
                    WorkerCmd::UnloadModels => {
                        keep_ocr_loaded.store(false, Ordering::SeqCst);
                        OcrService::unload_now();
                        SemanticService::unload_now();
                        aqiro_platform::trim_process_memory();
                    }
                    WorkerCmd::EmbedQuery { .. } => {}
                    WorkerCmd::Shutdown => return,
                },
                Err(_) => {}
            }
            continue;
        }

        // Resource policy throttling (Battery Saver / Balanced / Performance)
        if should_yield_for_resources(&intelli_cfg, &sys_res) {
            set_live(
                &live,
                IntelliIndexingStage::Paused,
                if sys_res.on_battery {
                    "Throttled / Paused on battery"
                } else {
                    "Yielding during high system load"
                },
                None,
            );
            std::thread::sleep(Duration::from_millis(800));
            continue;
        }

        // Sync directly from user-chosen Intelli Search folders on startup or 30m fallback.
        let fi_stats = file_index.stats();
        let should_sync = !did_initial_sync
            || (fi_stats.last_indexed_epoch.is_some()
                && fi_stats.last_indexed_epoch != last_file_epoch)
            || (needs_refill && store.stats().queued_jobs == 0)
            || last_scan.elapsed() >= Duration::from_secs(1800);
        if should_sync {
            needs_refill =
                sync_file_index_into_queue(&store, &file_index, &search_cfg, &intelli_cfg, &live);
            did_initial_sync = true;
            last_file_epoch = fi_stats.last_indexed_epoch;
            last_scan = Instant::now();
        }

        if let Some(job) = store.pop_next_queued_job() {
            if let Ok(mut state) = live.write() {
                state.active_file = Some(job.path.to_string_lossy().into_owned());
            }
            if tokenizer_cache.is_none() {
                tokenizer_cache = SemanticService::load_tokenizer_only().ok();
            }
            process_single_job(
                &store,
                &job,
                &search_cfg,
                &intelli_cfg,
                tokenizer_cache.as_ref(),
                &live,
            );
            if let Ok(mut state) = live.write() {
                state.batch_completed = state.batch_completed.saturating_add(1);
                state.active_file = None;
            }
            if last_storage_refresh.elapsed() >= Duration::from_secs(30) {
                store.refresh_storage_bytes();
                last_storage_refresh = Instant::now();
            }

            // Inter-job pacing keeps CPU spikes smooth across files
            let sleep_ms = match intelli_cfg.performance_profile {
                PerformanceProfile::BatterySaver => 180,
                PerformanceProfile::Balanced => 30,
                PerformanceProfile::Performance => 5,
            };
            std::thread::sleep(Duration::from_millis(sleep_ms));
        } else {
            set_live(
                &live,
                IntelliIndexingStage::Completed,
                "Index up to date",
                None,
            );
            match cmd_rx.recv_timeout(Duration::from_secs(2)) {
                Ok(WorkerCmd::Shutdown) => return,
                Ok(other) => {
                    // Push back cleanly by executing inline on next wakeup
                    match other {
                        WorkerCmd::Pause => {
                            set_live(&live, IntelliIndexingStage::Paused, "Paused by user", None);
                        }
                        WorkerCmd::RebuildAll => {
                            clear_store_and_reset_progress(&store, &live);
                            needs_refill = sync_file_index_into_queue(
                                &store,
                                &file_index,
                                &search_cfg,
                                &intelli_cfg,
                                &live,
                            );
                            last_scan = Instant::now();
                        }
                        WorkerCmd::ScanFileIndex => {
                            needs_refill = sync_file_index_into_queue(
                                &store,
                                &file_index,
                                &search_cfg,
                                &intelli_cfg,
                                &live,
                            );
                            last_scan = Instant::now();
                        }
                        WorkerCmd::ClearIndex => {
                            clear_store_and_reset_progress(&store, &live);
                            OcrService::unload_now();
                            SemanticService::unload_now();
                            set_live(&live, IntelliIndexingStage::Idle, "Index cleared", None);
                        }
                        WorkerCmd::UpdateConfig { search, intelli } => {
                            let had_dirs = !intelli_cfg.indexed_directories.is_empty();
                            search_cfg = *search;
                            intelli_cfg = *intelli;
                            if had_dirs && intelli_cfg.indexed_directories.is_empty() {
                                clear_store_and_reset_progress(&store, &live);
                            }
                        }
                        WorkerCmd::LoadModels {
                            load_ocr,
                            load_semantic,
                        } => {
                            keep_ocr_loaded.store(load_ocr, Ordering::SeqCst);
                            handle_load_models(load_ocr, load_semantic);
                        }
                        WorkerCmd::UnloadModels => {
                            keep_ocr_loaded.store(false, Ordering::SeqCst);
                            OcrService::unload_now();
                            SemanticService::unload_now();
                            aqiro_platform::trim_process_memory();
                        }
                        _ => {}
                    };
                }
                Err(_) => {}
            }
        }
    }
}

fn should_yield_for_resources(cfg: &IntelliSearchConfig, sys: &SystemResourceState) -> bool {
    match cfg.performance_profile {
        PerformanceProfile::BatterySaver => {
            (cfg.pause_on_battery && sys.on_battery)
                || sys.cpu_load_ratio > 0.70
                || (cfg.prefer_idle_periods && sys.user_idle_secs < 4)
        }
        PerformanceProfile::Balanced => {
            (cfg.pause_on_battery && sys.on_battery && sys.cpu_load_ratio > 0.50)
                || sys.cpu_load_ratio > 0.90
        }
        PerformanceProfile::Performance => sys.cpu_load_ratio > 1.25,
    }
}

fn collect_eligible_jobs(
    paths: Vec<PathBuf>,
    search_cfg: &SearchConfig,
    intelli_cfg: &IntelliSearchConfig,
) -> Vec<QueuedJob> {
    paths
        .into_iter()
        .filter(|p| is_path_eligible(p, search_cfg, intelli_cfg))
        .filter_map(|p| {
            let m = std::fs::metadata(&p).ok()?;
            if !m.is_file() {
                return None;
            }
            let mtime = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            Some(QueuedJob {
                path: p,
                size_bytes: m.len(),
                modified_epoch: mtime,
            })
        })
        .collect()
}

fn sync_file_index_into_queue(
    store: &IntelliStore,
    _file_index: &FileIndex,
    search_cfg: &SearchConfig,
    intelli_cfg: &IntelliSearchConfig,
    live: &Arc<RwLock<WorkerLiveState>>,
) -> bool {
    if intelli_cfg.indexed_directories.is_empty() {
        set_live(
            live,
            IntelliIndexingStage::Idle,
            "No Intelli Search folders selected",
            Some(0),
        );
        return false;
    }

    set_live(
        live,
        IntelliIndexingStage::Discovering,
        "Scanning selected Intelli Search folders...",
        None,
    );

    let queue_cap = intelli_cfg.max_queued_jobs.max(1);
    let initial_stats = store.stats();
    let available_slots = queue_cap.saturating_sub(initial_stats.queued_jobs);
    if available_slots == 0 {
        if let Ok(mut state) = live.write() {
            state.batch_completed = state
                .batch_completed
                .max(initial_stats.total_indexed_documents);
            state.batch_total = state
                .batch_completed
                .saturating_add(initial_stats.queued_jobs);
        }
        return true;
    }

    let max_depth = search_cfg.max_index_depth.max(1);
    let max_files = search_cfg.max_indexed_files.max(1);
    let mut discovered = 0usize;
    let mut to_enqueue = Vec::with_capacity(available_slots.min(2048));
    let mut queued_paths = HashSet::with_capacity(available_slots.min(2048));
    let mut stopped_early = false;

    'roots: for root in &intelli_cfg.indexed_directories {
        if !root.exists() {
            continue;
        }
        let walker = WalkDir::new(root)
            .follow_links(false)
            .max_depth(max_depth)
            .into_iter();
        for entry in walker.flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if !is_path_eligible(path, search_cfg, intelli_cfg) {
                continue;
            }
            discovered += 1;
            if discovered > max_files {
                discovered = max_files;
                break 'roots;
            }
            if let Ok(meta) = entry.metadata() {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let path_buf = path.to_path_buf();
                if !store.is_up_to_date(
                    &path_buf,
                    meta.len(),
                    mtime,
                    INTELLI_EXTRACTION_VERSION,
                    SEMANTIC_MODEL_VERSION,
                ) && queued_paths.insert(path_buf.clone())
                {
                    to_enqueue.push(QueuedJob {
                        path: path_buf,
                        size_bytes: meta.len(),
                        modified_epoch: mtime,
                    });
                    if to_enqueue.len() >= available_slots {
                        stopped_early = true;
                        break 'roots;
                    }
                }
            }
        }
    }

    if let Ok(mut g) = live.write() {
        g.total_discovered_files = discovered;
    }

    if !stopped_early {
        // Prune only after a full pass; an early queue batch must not make
        // unvisited paths look stale.
        let stale_paths: Vec<PathBuf> = store
            .list_all_indexed_paths()
            .into_iter()
            .filter(|p| !is_path_eligible(p, search_cfg, intelli_cfg))
            .collect();
        if !stale_paths.is_empty() {
            let _ = store.remove_paths(&stale_paths);
        }
    }

    // Queue a bounded batch. Once it drains, the worker repeats this scan and
    // skips completed documents until every eligible path has been visited.
    let enqueued = store.enqueue_jobs(&to_enqueue, queue_cap).unwrap_or(0);
    let updated_stats = store.stats();
    if (enqueued > 0 || updated_stats.queued_jobs > 0)
        && let Ok(mut state) = live.write()
    {
        state.batch_completed = state
            .batch_completed
            .max(updated_stats.total_indexed_documents);
        state.batch_total = state
            .batch_completed
            .saturating_add(updated_stats.queued_jobs);
    }
    stopped_early || enqueued < to_enqueue.len()
}

pub fn process_job_sync(
    store: &IntelliStore,
    job: &QueuedJob,
    search_cfg: &SearchConfig,
    intelli_cfg: &IntelliSearchConfig,
    tokenizer: Option<&aqiro_semantic::BertWordPieceTokenizer>,
) {
    let live = Arc::new(RwLock::new(WorkerLiveState::default()));
    process_single_job(store, job, search_cfg, intelli_cfg, tokenizer, &live);
}

fn process_single_job(
    store: &IntelliStore,
    job: &QueuedJob,
    search_cfg: &SearchConfig,
    intelli_cfg: &IntelliSearchConfig,
    tokenizer: Option<&aqiro_semantic::BertWordPieceTokenizer>,
    live: &Arc<RwLock<WorkerLiveState>>,
) {
    if !job.path.exists() {
        let _ = store.remove_paths(std::slice::from_ref(&job.path));
        return;
    }
    if !is_path_eligible(&job.path, search_cfg, intelli_cfg) {
        return;
    }
    if store.is_up_to_date(
        &job.path,
        job.size_bytes,
        job.modified_epoch,
        INTELLI_EXTRACTION_VERSION,
        SEMANTIC_MODEL_VERSION,
    ) {
        return;
    }

    let kind = classify_supported_extension(&job.path);
    let kind_str = match kind {
        SupportedFileKind::Image => "image",
        SupportedFileKind::Pdf => "pdf",
        SupportedFileKind::Text => "text",
        SupportedFileKind::Unsupported => return,
    };

    let fp = match fast_file_fingerprint(&job.path, job.size_bytes, job.modified_epoch) {
        Ok(fp) => fp,
        Err(err) => {
            let _ = store.mark_failed(
                &job.path,
                kind_str,
                job.size_bytes,
                job.modified_epoch,
                &err,
                INTELLI_EXTRACTION_VERSION,
            );
            return;
        }
    };

    let resume_page = store.get_resume_page(&job.path, &fp);
    let _ = store.mark_in_progress(
        &job.path,
        kind_str,
        job.size_bytes,
        job.modified_epoch,
        &fp,
        INTELLI_EXTRACTION_VERSION,
        resume_page,
    );

    let file_label = job
        .path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let stage = if kind == SupportedFileKind::Image {
        IntelliIndexingStage::ProcessingOcr
    } else {
        IntelliIndexingStage::Extracting
    };
    set_live(live, stage, &format!("Indexing {file_label}"), None);

    let outcome = match extract_file_content(
        &job.path,
        intelli_cfg.max_file_size_mb,
        intelli_cfg.max_image_dimension,
        intelli_cfg.max_pdf_pages,
        resume_page,
        |done_page| {
            let _ = store.mark_in_progress(
                &job.path,
                kind_str,
                job.size_bytes,
                job.modified_epoch,
                &fp,
                INTELLI_EXTRACTION_VERSION,
                done_page,
            );
        },
    ) {
        Ok(out) => out,
        Err(err) => {
            OcrService::unload_now();
            aqiro_platform::trim_process_memory();
            let _ = store.mark_failed(
                &job.path,
                kind_str,
                job.size_bytes,
                job.modified_epoch,
                &err,
                INTELLI_EXTRACTION_VERSION,
            );
            return;
        }
    };

    // OCR and MiniLM are both native inference sessions. Release the OCR
    // session before loading MiniLM so indexing a scan never keeps both large
    // models resident at the same time.
    if outcome.ocr_jobs_completed > 0 {
        OcrService::unload_now();
        aqiro_platform::trim_process_memory();
    }

    set_live(
        live,
        IntelliIndexingStage::GeneratingEmbeddings,
        &format!("Embedding {file_label}"),
        None,
    );

    // Build chunks and compute All-MiniLM-L6-v2 embeddings sequentially inside bounded memory.
    let mut chunks_to_persist = Vec::new();
    if !outcome.segments.is_empty() {
        let seg_inputs: Vec<TextSegmentInput> = outcome
            .segments
            .iter()
            .map(|s| TextSegmentInput {
                text: s.text.clone(),
                page_number: s.page_number,
                line_start: s.line_start,
                source_kind: s.source_kind.as_str().to_string(),
            })
            .collect();

        let fallback_tok = if tokenizer.is_none() {
            SemanticService::load_tokenizer_only().ok()
        } else {
            None
        };
        let active_tok = tokenizer.or(fallback_tok.as_ref());

        if let Some(tok) = active_tok {
            let doc_chunks = chunk_segments(
                &seg_inputs,
                tok,
                intelli_cfg.chunk_target_tokens,
                intelli_cfg.chunk_overlap_tokens,
                96,
            );
            for ch in doc_chunks {
                let embedding = SemanticService::embed_chunk_tokens(&ch.token_ids)
                    .unwrap_or_else(|_| Vec::new());
                chunks_to_persist.push(ChunkToPersist {
                    chunk_index: ch.chunk_index,
                    source_kind: ContentSourceKind::from_db(&ch.source_kind),
                    page_number: ch.page_number,
                    line_start: ch.line_start,
                    content_text: ch.text,
                    embedding,
                });
            }
        } else {
            // Graceful fallback when semantic tokenizer is absent: still index full lexical & OCR text.
            for (idx, seg) in outcome.segments.iter().enumerate() {
                chunks_to_persist.push(ChunkToPersist {
                    chunk_index: idx,
                    source_kind: seg.source_kind,
                    page_number: seg.page_number,
                    line_start: seg.line_start,
                    content_text: seg.text.clone(),
                    embedding: Vec::new(),
                });
            }
        }
    }

    set_live(
        live,
        IntelliIndexingStage::UpdatingIndex,
        &format!("Committing {file_label}"),
        None,
    );

    if let Err(err) = store.commit_indexed_document(
        &job.path,
        kind_str,
        job.size_bytes,
        job.modified_epoch,
        &fp,
        INTELLI_EXTRACTION_VERSION,
        outcome.page_count,
        outcome.ocr_jobs_completed,
        &chunks_to_persist,
    ) {
        let _ = store.mark_failed(
            &job.path,
            kind_str,
            job.size_bytes,
            job.modified_epoch,
            &err,
            INTELLI_EXTRACTION_VERSION,
        );
    }
}

pub fn is_path_eligible(
    path: &Path,
    search_cfg: &SearchConfig,
    intelli_cfg: &IntelliSearchConfig,
) -> bool {
    if search_cfg
        .excluded_paths
        .iter()
        .any(|excluded| crate::path_is_within(path, excluded))
    {
        return false;
    }
    if intelli_cfg.indexed_directories.is_empty()
        || !intelli_cfg
            .indexed_directories
            .iter()
            .any(|root| path.starts_with(root))
    {
        return false;
    }

    // Reject symlinks cleanly for security & cycle prevention
    if std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return false;
    }

    let kind = classify_supported_extension(path);
    if kind == SupportedFileKind::Unsupported {
        return false;
    }

    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let ext_l = ext.to_ascii_lowercase();
        if intelli_cfg
            .excluded_extensions
            .iter()
            .any(|ex| ex.trim_start_matches('.').eq_ignore_ascii_case(&ext_l))
        {
            return false;
        }
    }

    // Exclusions describe folders inside the selected indexing root. Checking
    // the full absolute path incorrectly rejects roots whose ancestors happen
    // to have an excluded name (for example Windows' `%LOCALAPPDATA%\Temp`).
    let relative_path = intelli_cfg
        .indexed_directories
        .iter()
        .find_map(|root| path.strip_prefix(root).ok());
    for comp in relative_path.into_iter().flat_map(Path::components) {
        let s = comp.as_os_str().to_string_lossy().to_ascii_lowercase();
        if s.starts_with('.') && s != ".env" {
            return false;
        }
        if search_cfg
            .excluded_directories
            .iter()
            .any(|ex| ex.eq_ignore_ascii_case(&s))
        {
            return false;
        }
    }
    true
}

fn clear_store_and_reset_progress(store: &IntelliStore, live: &Arc<RwLock<WorkerLiveState>>) {
    let _ = store.clear_all();
    if let Ok(mut g) = live.write() {
        g.batch_completed = 0;
        g.batch_total = 0;
        g.active_file = None;
    }
}

fn set_live(
    live: &Arc<RwLock<WorkerLiveState>>,
    stage: IntelliIndexingStage,
    detail: &str,
    discovered: Option<usize>,
) {
    if let Ok(mut g) = live.write() {
        g.stage = stage;
        g.status_detail = detail.to_string();
        if let Some(d) = discovered {
            g.total_discovered_files = d;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_refills_bounded_queue_until_all_selected_files_are_visited() {
        let root =
            std::env::temp_dir().join(format!("aqiro-intelli-queue-refill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create selected folder");
        for i in 0..40 {
            std::fs::write(
                root.join(format!("note-{i:02}.txt")),
                "selected folder note",
            )
            .expect("write note");
        }

        let store = IntelliStore::open_in_memory().expect("intelli store");
        let search_cfg = SearchConfig {
            max_indexed_files: 100,
            ..SearchConfig::default()
        };
        let intelli_cfg = IntelliSearchConfig {
            indexed_directories: vec![root.clone()],
            max_queued_jobs: 32,
            ..IntelliSearchConfig::default()
        };
        let live = Arc::new(RwLock::new(WorkerLiveState::default()));
        let file_index = FileIndex::new();

        let needs_refill =
            sync_file_index_into_queue(&store, &file_index, &search_cfg, &intelli_cfg, &live);
        assert!(needs_refill);
        assert_eq!(store.stats().queued_jobs, 32);

        // Mark the first bounded batch terminal so the next pass advances to
        // the remaining paths without needing heavy OCR or embedding models.
        for _ in 0..32 {
            let job = store.pop_next_queued_job().expect("queued batch item");
            store
                .mark_failed(
                    &job.path,
                    "text",
                    job.size_bytes,
                    job.modified_epoch,
                    "fixture",
                    INTELLI_EXTRACTION_VERSION,
                )
                .expect("mark fixture complete");
        }

        let needs_refill =
            sync_file_index_into_queue(&store, &file_index, &search_cfg, &intelli_cfg, &live);
        assert!(!needs_refill);
        assert_eq!(store.stats().queued_jobs, 8);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_indexed_directories_on_startup_does_not_wipe_existing_store() {
        let store = IntelliStore::open_in_memory().expect("intelli store");
        let doc_path = PathBuf::from("/tmp/aqiro-persisted-doc.txt");
        let chunk = ChunkToPersist {
            chunk_index: 0,
            source_kind: ContentSourceKind::TextFile,
            page_number: None,
            line_start: Some(1),
            content_text: "persisted reboot content".to_string(),
            embedding: vec![0.1, 0.2, 0.3],
        };
        store
            .commit_indexed_document(
                &doc_path,
                "text",
                32,
                1_700_000_000,
                "fp",
                1,
                1,
                0,
                &[chunk],
            )
            .expect("commit doc");
        assert_eq!(store.stats().total_indexed_documents, 1);

        let search_cfg = SearchConfig::default();
        let intelli_cfg = IntelliSearchConfig::default();
        let live = Arc::new(RwLock::new(WorkerLiveState::default()));
        let file_index = FileIndex::new();

        let needs_refill =
            sync_file_index_into_queue(&store, &file_index, &search_cfg, &intelli_cfg, &live);
        assert!(!needs_refill);
        assert_eq!(store.stats().total_indexed_documents, 1);
    }

    #[test]
    fn remote_failed_status_preserves_on_disk_db_stats() {
        let store = IntelliStore::open_in_memory().expect("intelli store");
        let doc_path = PathBuf::from("/tmp/aqiro-failed-worker-doc.txt");
        let chunk = ChunkToPersist {
            chunk_index: 0,
            source_kind: ContentSourceKind::TextFile,
            page_number: None,
            line_start: Some(1),
            content_text: "hello reboot".to_string(),
            embedding: vec![0.1, 0.2, 0.3],
        };
        store
            .commit_indexed_document(
                &doc_path,
                "text",
                16,
                1_700_000_000,
                "fp",
                1,
                1,
                0,
                &[chunk],
            )
            .expect("commit doc");

        let (cmd_tx, _cmd_rx) = channel::<WorkerCmd>();
        let remote_stats = Arc::new(RwLock::new(Some(IntelliStatsSnapshot::default())));
        let remote_stats_live = Arc::new(AtomicBool::new(true));
        set_remote_worker_status(
            &remote_stats,
            &remote_stats_live,
            IntelliIndexingStage::Failed,
            "Indexer retry failed: worker did not publish startup status".into(),
        );

        let handle = IntelliWorkerHandle {
            store: store.clone(),
            cmd_tx,
            paused: Arc::new(AtomicBool::new(false)),
            background_indexing_enabled: Arc::new(AtomicBool::new(true)),
            keep_ocr_loaded: Arc::new(AtomicBool::new(true)),
            live_state: Arc::new(RwLock::new(WorkerLiveState::default())),
            cached_db_stats: Arc::new(RwLock::new(store.stats())),
            remote_stats,
            remote_stats_live,
            lifetime: Arc::new(()),
            next_query_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            pending_queries: Arc::new(Mutex::new(std::collections::HashMap::new())),
            restart_tx: None,
        };

        let snap = handle.stats_snapshot();
        assert_eq!(snap.stage, IntelliIndexingStage::Failed);
        assert_eq!(snap.total_indexed_documents, 1);
        assert_eq!(snap.text_files_processed, 1);
        assert_eq!(snap.semantic_chunks_created, 1);
    }

    #[test]
    fn batch_progress_tracks_total_indexed_docs_across_sync_and_full_queue() {
        let root = std::env::temp_dir().join(format!("aqiro-intelli-prog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create folder");
        for i in 0..5 {
            std::fs::write(root.join(format!("doc-{i}.txt")), "hello progress").expect("write doc");
        }

        let store = IntelliStore::open_in_memory().expect("intelli store");
        for i in 0..2 {
            let p = root.join(format!("doc-{i}.txt"));
            let meta = std::fs::metadata(&p).expect("meta");
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let chunk = ChunkToPersist {
                chunk_index: 0,
                source_kind: ContentSourceKind::TextFile,
                page_number: None,
                line_start: Some(1),
                content_text: "hello progress".to_string(),
                embedding: vec![0.1, 0.2, 0.3],
            };
            store
                .commit_indexed_document(
                    &p,
                    "text",
                    meta.len(),
                    mtime,
                    &format!("fp-{i}"),
                    INTELLI_EXTRACTION_VERSION,
                    1,
                    0,
                    &[chunk],
                )
                .expect("commit completed doc");
        }

        let search_cfg = SearchConfig::default();
        let intelli_cfg = IntelliSearchConfig {
            indexed_directories: vec![root.clone()],
            max_queued_jobs: 3,
            ..IntelliSearchConfig::default()
        };
        let live = Arc::new(RwLock::new(WorkerLiveState::default()));
        let file_index = FileIndex::new();

        // First sync enqueues the remaining 3 files while preserving the 2 completed docs.
        sync_file_index_into_queue(&store, &file_index, &search_cfg, &intelli_cfg, &live);
        {
            let guard = live.read().expect("live lock");
            assert_eq!(guard.batch_completed, 2);
            assert_eq!(guard.batch_total, 5);
        }

        // Second sync with available_slots == 0 still preserves progress.
        sync_file_index_into_queue(&store, &file_index, &search_cfg, &intelli_cfg, &live);
        {
            let guard = live.read().expect("live lock");
            assert_eq!(guard.batch_completed, 2);
            assert_eq!(guard.batch_total, 5);
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
