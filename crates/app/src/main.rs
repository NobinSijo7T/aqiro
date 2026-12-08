#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use aqiro_core::{
    AppConfig, CategoryFilter, DEFAULT_MAX_LOG_BYTES, DEFAULT_MAX_LOG_FILES, LogSinkWriter,
    RotatingLogFile, UsageStore, install_panic_hook,
};
use aqiro_indexer::{FileIndex, IntelliStore, IntelliWorkerHandle};
use aqiro_platform::{
    IpcCommand, acquire_single_instance_lock, send_ipc_command, set_app_user_model_id,
    show_fatal_error_dialog, sync_launch_at_login_if_enabled,
};
use aqiro_providers::{AppProvider, FileProvider, IntelliSearchProvider, SearchProvider};
use aqiro_search::SearchEngine;
use aqiro_ui::{LauncherApp, LauncherLaunchArgs};
use std::sync::Arc;
use tracing_subscriber::fmt::writer::MakeWriter;
use tray_icon::menu::{Menu, MenuId, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Clone)]
struct RotatingMakeWriter {
    sink: Arc<RotatingLogFile>,
}

impl<'a> MakeWriter<'a> for RotatingMakeWriter {
    type Writer = LogSinkWriter;

    fn make_writer(&'a self) -> Self::Writer {
        LogSinkWriter::new(self.sink.clone())
    }
}

#[cfg(all(windows, feature = "dev-console"))]
fn attach_dev_console_if_present() {
    unsafe extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn init_logging() -> Arc<RotatingLogFile> {
    #[cfg(all(windows, feature = "dev-console"))]
    attach_dev_console_if_present();

    let logs_dir = AppConfig::logs_dir();
    let also_stderr = cfg!(not(windows)) || cfg!(feature = "dev-console");
    let log_name = if std::env::var_os("AQIRO_INTELLI_WORKER_CHILD").is_some() {
        "intelli-worker.log"
    } else {
        "aqiro.log"
    };
    let sink = Arc::new(RotatingLogFile::new(
        &logs_dir,
        log_name,
        DEFAULT_MAX_LOG_BYTES,
        DEFAULT_MAX_LOG_FILES,
        also_stderr,
    ));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_ansi(false)
        .with_writer(RotatingMakeWriter { sink: sink.clone() })
        .try_init();

    install_panic_hook(sink.clone());
    sink
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    // Fast IPC path for secondary invocations (no log file lock or duplicate setup needed)
    if args.iter().any(|a| a == "--toggle") && send_ipc_command(IpcCommand::Toggle) {
        return Ok(());
    }
    if args.iter().any(|a| a == "--show") && send_ipc_command(IpcCommand::Show) {
        return Ok(());
    }
    if args.iter().any(|a| a == "--settings") && send_ipc_command(IpcCommand::OpenSettings) {
        return Ok(());
    }
    if args.iter().any(|a| a == "--quit") {
        let _ = send_ipc_command(IpcCommand::Quit);
        return Ok(());
    }

    if args.iter().any(|a| a == "--intelli-worker") {
        init_logging();
        if let Err(err) = AppConfig::ensure_data_dirs() {
            eprintln!("failed to initialize AQIRO data directories: {err}");
            std::process::exit(1);
        }
        if let Err(err) = aqiro_indexer::run_worker_process() {
            eprintln!("IntelliSearch worker stopped: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    set_app_user_model_id("AQIRO.DesktopLauncher");
    let log_sink = init_logging();

    if let Err(err) = AppConfig::ensure_data_dirs() {
        tracing::error!(?err, "failed to create AQIRO user data directories");
    }

    let migration = AppConfig::migrate_legacy_data_if_needed();
    if migration.migrated_config.is_some()
        || migration.migrated_database.is_some()
        || migration.migrated_index.is_some()
    {
        tracing::info!(?migration, "migrated legacy AQIRO user data");
    }

    let is_headless_check = args.iter().any(|a| a == "--check-headless");
    let _instance_lock = (!is_headless_check).then(acquire_single_instance_lock);

    let config = AppConfig::load_or_default();

    if !is_headless_check
        && let Err(err) = sync_launch_at_login_if_enabled(config.behavior.start_on_login)
    {
        tracing::warn!(?err, "failed to sync Windows startup registration path");
    }

    let usage_store = UsageStore::open(&AppConfig::db_path()).unwrap_or_else(|err| {
        tracing::warn!(
            ?err,
            "failed to open sqlite state db; using in-memory store"
        );
        UsageStore::open_in_memory().expect("in-memory sqlite store")
    });

    let index_dir = AppConfig::index_dir();
    let file_index = FileIndex::with_index_dir(Some(&index_dir));
    let paths = AppConfig::paths();
    let intelli_store = if is_headless_check {
        IntelliStore::open(&paths.intelli_db_path(), &paths.intelli_tantivy_dir())
    } else {
        open_ui_intelli_store(&paths.intelli_db_path(), &paths.intelli_tantivy_dir())
    }
    .unwrap_or_else(|err| {
        tracing::warn!(
            ?err,
            "failed to open IntelliSearch index; using in-memory store"
        );
        IntelliStore::open_in_memory().expect("in-memory IntelliSearch store")
    });
    let app_provider = Arc::new(AppProvider::new());
    let file_provider = Arc::new(FileProvider::new(file_index.clone()));
    let intelli_provider = Arc::new(IntelliSearchProvider::new(intelli_store.clone()));

    let providers: Vec<Arc<dyn SearchProvider>> = vec![
        app_provider.clone(),
        file_provider.clone(),
        intelli_provider,
    ];
    let search_engine = SearchEngine::new(providers, usage_store.clone());

    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to build tokio runtime"),
    );

    if is_headless_check {
        app_provider.refresh_sync();
        file_index.rebuild_sync(&config.search);
        let resp = runtime.block_on(search_engine.search_once("", CategoryFilter::All, &config));
        tracing::info!(
            apps = app_provider.count(),
            files = file_index.stats().total_entries,
            results = resp.results.len(),
            elapsed_ms = resp.elapsed_ms,
            "headless smoke check passed"
        );
        return Ok(());
    }

    let intelli_worker = IntelliWorkerHandle::start(
        intelli_store.clone(),
        file_index.clone(),
        config.search.clone(),
        config.intelli.clone(),
    );
    // Runtime searches delegate embedding inference to the worker process.
    let intelli_provider = Arc::new(IntelliSearchProvider::with_worker(
        intelli_store,
        intelli_worker.clone(),
    ));
    let providers: Vec<Arc<dyn SearchProvider>> =
        vec![app_provider.clone(), file_provider, intelli_provider];
    let search_engine = SearchEngine::new(providers, usage_store.clone());

    let start_hidden = args.iter().any(|a| a == "--hidden");
    let start_in_settings = args.iter().any(|a| a == "--settings");
    let force_onboarding = args.iter().any(|a| a == "--onboarding");
    let force_launcher = args.iter().any(|a| a == "--launcher");
    let quit_on_escape = args.iter().any(|a| a == "--quit-on-esc");
    let start_in_onboarding = force_onboarding
        || (!config.onboarding.onboarding_completed
            && !start_in_settings
            && !force_launcher
            && !start_hidden);

    // Defer background indexing until first-run onboarding finishes so users choose scope first
    if !start_in_onboarding {
        if config.search.enable_app_provider {
            app_provider.spawn_refresh();
        }
        if config.search.enable_file_provider {
            file_index.spawn_rebuild(config.search.clone());
        }
        if config.intelli.background_indexing_enabled
            && !config.intelli.indexed_directories.is_empty()
        {
            intelli_worker.request_scan();
        }
    }

    let (tray_icon, tray_ids) = init_tray_icon();

    let initial_size = if start_in_onboarding {
        [
            aqiro_ui::app::ONBOARDING_WINDOW_WIDTH,
            aqiro_ui::app::ONBOARDING_WINDOW_HEIGHT,
        ]
    } else {
        [config.layout.window_width, config.layout.window_height]
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("AQIRO")
        .with_inner_size(initial_size)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_resizable(false)
        .with_visible(!start_hidden);

    if let Some((rgba, width, height)) = aqiro_ui::assets::decode_ico_rgba(256, true) {
        viewport = viewport.with_icon(Arc::new(eframe::egui::IconData {
            rgba,
            width,
            height,
        }));
    }

    let has_saved_pos = if !start_in_onboarding
        && let (Some(x), Some(y)) = (config.layout.remembered_x, config.layout.remembered_y)
    {
        viewport = viewport.with_position([x, y]);
        true
    } else {
        false
    };

    let options = eframe::NativeOptions {
        viewport,
        centered: !has_saved_pos,
        ..Default::default()
    };

    let res = eframe::run_native(
        "AQIRO",
        options,
        Box::new(move |cc| {
            Ok(Box::new(LauncherApp::new(
                cc,
                config,
                usage_store,
                file_index,
                intelli_worker,
                app_provider,
                search_engine,
                runtime,
                LauncherLaunchArgs {
                    start_visible: !start_hidden,
                    start_in_settings,
                    start_in_onboarding,
                    quit_on_escape,
                },
                tray_icon,
                tray_ids,
            )))
        }),
    );

    if let Err(err) = &res {
        let log_path = log_sink.active_log_path();
        tracing::error!(?err, log_path = %log_path.display(), "AQIRO failed to start GUI");
        show_fatal_error_dialog(
            "AQIRO Startup Error",
            &format!(
                "AQIRO failed to initialize its desktop window:\n\n{err}\n\nDiagnostic logs were saved to:\n{}",
                log_path.display()
            ),
        );
    }

    res
}

fn open_ui_intelli_store(
    db_path: &std::path::Path,
    tantivy_dir: &std::path::Path,
) -> Result<IntelliStore, String> {
    if db_path.exists()
        && tantivy_dir.exists()
        && let Ok(store) = IntelliStore::open_read_only(db_path, tantivy_dir)
    {
        return Ok(store);
    }

    let mut last_err = None;
    for attempt in 0..3 {
        match IntelliStore::open(db_path, tantivy_dir) {
            Ok(store) => {
                drop(store);
                return IntelliStore::open_read_only(db_path, tantivy_dir);
            }
            Err(err) => {
                last_err = Some(err);
                if attempt < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
        }
    }

    IntelliStore::open_read_only(db_path, tantivy_dir).map_err(|ro_err| {
        last_err
            .map(|open_err| format!("{open_err}; read-only fallback also failed: {ro_err}"))
            .unwrap_or(ro_err)
    })
}

fn init_tray_icon() -> (Option<TrayIcon>, Option<(MenuId, MenuId, MenuId)>) {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("DISPLAY").is_none() {
            return (None, None);
        }
    }

    let menu = Menu::new();
    let toggle_item = MenuItem::new("Toggle AQIRO", true, None);
    let settings_item = MenuItem::new("Settings", true, None);
    let quit_item = MenuItem::new("Quit", true, None);

    let ids = (
        toggle_item.id().clone(),
        settings_item.id().clone(),
        quit_item.id().clone(),
    );

    if menu.append(&toggle_item).is_err()
        || menu.append(&settings_item).is_err()
        || menu.append(&quit_item).is_err()
    {
        return (None, None);
    }

    let Some(icon) = create_tray_icon_bitmap() else {
        return (None, None);
    };

    match TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("AQIRO")
        .with_icon(icon)
        .build()
    {
        Ok(tray) => (Some(tray), Some(ids)),
        Err(err) => {
            tracing::debug!(?err, "tray icon unavailable in current desktop session");
            (None, None)
        }
    }
}

fn create_tray_icon_bitmap() -> Option<Icon> {
    let (rgba, width, height) = aqiro_ui::assets::decode_ico_rgba(32, true)?;
    Icon::from_rgba(rgba, width, height).ok()
}
