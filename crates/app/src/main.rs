#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use aqiro_core::{AppConfig, CategoryFilter, UsageStore};
use aqiro_indexer::FileIndex;
use aqiro_platform::{IpcCommand, send_ipc_command};
use aqiro_providers::{AppProvider, FileProvider, SearchProvider};
use aqiro_search::SearchEngine;
use aqiro_ui::{LauncherApp, LauncherLaunchArgs};
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuId, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--toggle") && send_ipc_command(IpcCommand::Toggle) {
        return Ok(());
    }
    if args.iter().any(|a| a == "--show") && send_ipc_command(IpcCommand::Show) {
        return Ok(());
    }
    if args.iter().any(|a| a == "--settings") && send_ipc_command(IpcCommand::OpenSettings) {
        return Ok(());
    }

    let config = AppConfig::load_or_default();
    let usage_store = UsageStore::open(&AppConfig::db_path()).unwrap_or_else(|err| {
        tracing::warn!(
            ?err,
            "failed to open sqlite state db; using in-memory store"
        );
        UsageStore::open_in_memory().expect("in-memory sqlite store")
    });

    let index_dir = AppConfig::data_dir().join("tantivy_index");
    let file_index = FileIndex::with_index_dir(Some(&index_dir));
    let app_provider = Arc::new(AppProvider::new());
    let file_provider = Arc::new(FileProvider::new(file_index.clone()));

    let providers: Vec<Arc<dyn SearchProvider>> = vec![app_provider.clone(), file_provider];
    let search_engine = SearchEngine::new(providers, usage_store.clone());

    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to build tokio runtime"),
    );

    if args.iter().any(|a| a == "--check-headless") {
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

    // Start background discovery and file indexing without blocking UI startup
    app_provider.spawn_refresh();
    file_index.spawn_rebuild(config.search.clone());

    let start_hidden = args.iter().any(|a| a == "--hidden");
    let start_in_settings = args.iter().any(|a| a == "--settings");
    let quit_on_escape = args.iter().any(|a| a == "--quit-on-esc");

    let (tray_icon, tray_ids) = init_tray_icon();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("AQIRO")
        .with_inner_size([config.layout.window_width, config.layout.window_height])
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_resizable(false)
        .with_visible(!start_hidden);

    let has_saved_pos =
        if let (Some(x), Some(y)) = (config.layout.remembered_x, config.layout.remembered_y) {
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

    eframe::run_native(
        "AQIRO",
        options,
        Box::new(move |cc| {
            Ok(Box::new(LauncherApp::new(
                cc,
                config,
                usage_store,
                file_index,
                app_provider,
                search_engine,
                runtime,
                LauncherLaunchArgs {
                    start_visible: !start_hidden,
                    start_in_settings,
                    quit_on_escape,
                },
                tray_icon,
                tray_ids,
            )))
        }),
    )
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

    let Ok(icon) = create_tray_icon_bitmap() else {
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

fn create_tray_icon_bitmap() -> Result<Icon, tray_icon::BadIcon> {
    let size = 32_u32;
    let mut rgba = vec![0_u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let dx = x as f32 - 15.5;
            let dy = y as f32 - 15.5;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= 14.0 {
                let is_ring = (dist - 7.5).abs() <= 2.0 && dx <= 3.0 && dy <= 3.0;
                if is_ring {
                    rgba[idx] = 255;
                    rgba[idx + 1] = 255;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = 255;
                } else {
                    rgba[idx] = 79;
                    rgba[idx + 1] = 140;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }
    Icon::from_rgba(rgba, size, size)
}
