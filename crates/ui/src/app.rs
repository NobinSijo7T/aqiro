use crate::ai_state::{AiRuntimeUiState, AiTurn, SecretUiState};
use crate::assets::BrandAssets;
use crate::fonts::install_editorial_fonts;
use crate::onboarding::{
    OnboardingCommand, OnboardingState, OnboardingStep, render_onboarding_view,
};
use crate::theme::ThemePalette;
use crate::views::clipboard::{ClipboardFilter, ClipboardUiState};
use crate::views::launcher::{LauncherUiCommand, LauncherViewState, render_launcher_view};
use crate::views::settings::{
    SettingsCommand, SettingsTab, SettingsViewState, ShortcutTarget, render_settings_view,
};
use crate::views::theme_studio::{ThemeStudioCommand, ThemeStudioUiState};
use crate::views::updates::{
    UpdateDownloadState, UpdateUiAction, UpdateUiState, render_update_modals,
};
use aqiro_ai::{
    AiError, AiModelInfo, AiOrchestrator, AiProvider, AiRequest, AiStreamEvent, CancellationToken,
    ChatMessage, ChatRole, GroqProvider, ModelCache, OllamaProvider, SerpApiClient,
    build_http_client,
};
use aqiro_core::{
    ActionKind, AdaptiveMode, AdaptiveSource, AdaptiveUpdateBehavior, AiProviderKind, AppConfig,
    AppearanceConfig, CategoryFilter, ClipboardEntry, ClipboardEntryKind, ClipboardStore, IconHint,
    IntelliIndexingStage, ResultAction, SearchMode, SearchResult, UsageStore, WebSearchEngine,
};
use aqiro_indexer::{FileIndex, IntelliProgressDetails, IntelliWorkerHandle, LiveFileWatcher};
use aqiro_ocr::OcrService;
use aqiro_platform::{
    ClipboardEvent, ClipboardServiceHandle, HotkeyHandle, HotkeyStatus, IpcCommand, IpcListener,
    OsSecretStore, SecretId, SecretStore, StartupRegistrationState, WallpaperDescriptor,
    WallpaperWatcherHandle, apply_native_window_effects, available_wallpaper_monitors,
    build_wallpaper_source_key, execute_action, install_desktop_shortcut_binding,
    mask_secret_preview, normalize_shortcut_spec, parse_hotkey_string, pick_directory_path,
    pick_wallpaper_image_file, prefers_reduced_motion, query_current_wallpaper,
    query_launch_at_login, register_global_hotkey, set_launch_at_login, shortcuts_conflict,
    start_wallpaper_watcher, trim_process_memory,
};
use aqiro_providers::{AppProvider, provider_for_engine};
use aqiro_search::{SearchEngine, SearchResponse};
use aqiro_theme::{
    ExtractedWallpaperPalette, ThemeManager, ThemeRegistry, export_theme_json, import_theme_json,
};
use aqiro_updater::{
    DownloadProgress, DownloadResult, GITHUB_OWNER, GITHUB_REPO, PackageDetector,
    UpdateCheckOutcome, UpdateChecker, UpdateDownloader, UpdateNotification,
    default_update_download_dir, validate_release_url, verify_downloaded_installer,
};
use eframe::egui;
use egui::{
    Color32, ColorImage, Key, Margin, Shadow, TextureHandle, TextureOptions, Vec2, ViewportCommand,
};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use raw_window_handle::HasWindowHandle;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;
use tokio::sync::mpsc as tokio_mpsc;
use tray_icon::TrayIcon;
use tray_icon::menu::{MenuEvent, MenuId};

pub const ONBOARDING_WINDOW_WIDTH: f32 = 920.0;
pub const ONBOARDING_WINDOW_HEIGHT: f32 = 600.0;

pub struct LauncherLaunchArgs {
    pub start_visible: bool,
    pub start_in_settings: bool,
    pub start_in_onboarding: bool,
    pub quit_on_escape: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveScreen {
    Onboarding,
    Launcher,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnTestTarget {
    Groq,
    Ollama,
    SerpApi,
}

type IconLoadResult = (String, Option<(Vec<u8>, u32, u32)>);
type ModelsFetchResult = (AiProviderKind, String, Result<Vec<AiModelInfo>, String>);
type ConnTestMsg = (
    ConnTestTarget,
    bool,
    String,
    Option<(String, Vec<AiModelInfo>)>,
);

type PaletteExtractMsg = (
    String,
    String,
    Result<ExtractedWallpaperPalette, String>,
    bool,
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingImageTarget {
    AdaptivePalette,
    LauncherBackground,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingPicker {
    Folder { target: FolderPickerTarget },
    Image(PendingImageTarget),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderPickerTarget {
    SearchIndex,
    IntelliSearch,
    SearchExclusion,
}

struct PickerSendGuard<T> {
    tx: Option<Sender<T>>,
    fallback: Option<T>,
    ctx: egui::Context,
}

impl<T> PickerSendGuard<T> {
    fn new(tx: Sender<T>, fallback: T, ctx: egui::Context) -> Self {
        Self {
            tx: Some(tx),
            fallback: Some(fallback),
            ctx,
        }
    }

    fn finish(mut self, value: T) {
        if let Some(tx) = self.tx.take() {
            self.fallback = None;
            let _ = tx.send(value);
            self.ctx.request_repaint();
        }
    }
}

impl<T> Drop for PickerSendGuard<T> {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take()
            && let Some(fallback) = self.fallback.take()
        {
            let _ = tx.send(fallback);
            self.ctx.request_repaint();
        }
    }
}

type OcrResultMsg = (i64, u64, Result<String, String>);

enum UpdateEvent {
    CheckCompleted {
        manual: bool,
        checked_at: i64,
        res: Box<Result<UpdateCheckOutcome, String>>,
    },
    DownloadProgress {
        version: String,
        progress: DownloadProgress,
    },
    DownloadFinished {
        version: String,
        res: Result<DownloadResult, String>,
    },
}

struct PendingConfirmation {
    result: SearchResult,
    action: ResultAction,
}

pub struct LauncherApp {
    config: AppConfig,
    usage_store: UsageStore,
    file_index: FileIndex,
    intelli_worker: IntelliWorkerHandle,
    file_watcher: Option<Arc<LiveFileWatcher>>,
    app_provider: Arc<AppProvider>,
    search_engine: SearchEngine,
    runtime: Arc<Runtime>,
    search_tx: tokio_mpsc::UnboundedSender<SearchResponse>,
    search_rx: tokio_mpsc::UnboundedReceiver<SearchResponse>,
    ipc_rx: Receiver<IpcCommand>,
    _ipc_listener: IpcListener,
    hotkey_handle: HotkeyHandle,
    _tray_icon: Option<TrayIcon>,
    tray_toggle_id: Option<MenuId>,
    tray_settings_id: Option<MenuId>,
    tray_quit_id: Option<MenuId>,

    secret_store: Arc<dyn SecretStore>,
    model_cache: ModelCache,
    active_mode: SearchMode,
    active_engine: WebSearchEngine,
    ai_web_search: bool,
    ai_state: AiRuntimeUiState,
    secrets_ui: SecretUiState,
    ai_stream_tx: tokio_mpsc::UnboundedSender<AiStreamEvent>,
    ai_stream_rx: tokio_mpsc::UnboundedReceiver<AiStreamEvent>,
    ai_cancel_token: Option<CancellationToken>,
    models_tx: tokio_mpsc::UnboundedSender<ModelsFetchResult>,
    models_rx: tokio_mpsc::UnboundedReceiver<ModelsFetchResult>,
    conn_test_tx: tokio_mpsc::UnboundedSender<ConnTestMsg>,
    conn_test_rx: tokio_mpsc::UnboundedReceiver<ConnTestMsg>,
    capturing_settings_shortcut: Option<ShortcutTarget>,
    mode_shortcut_status: Option<(bool, String)>,

    theme_manager: ThemeManager,
    theme_studio_ui: ThemeStudioUiState,
    wallpaper_watcher: Option<WallpaperWatcherHandle>,
    wallpaper_watch_rx: Option<Receiver<WallpaperDescriptor>>,
    palette_extract_tx: Sender<PaletteExtractMsg>,
    palette_extract_rx: Receiver<PaletteExtractMsg>,
    image_pick_tx: Sender<(PendingImageTarget, Option<PathBuf>)>,
    image_pick_rx: Receiver<(PendingImageTarget, Option<PathBuf>)>,
    folder_pick_tx: Sender<(FolderPickerTarget, Option<PathBuf>)>,
    folder_pick_rx: Receiver<(FolderPickerTarget, Option<PathBuf>)>,
    folder_browsing: bool,
    background_wallpaper: Option<(PathBuf, TextureHandle)>,
    active_extracted_palette: Option<(String, String, ExtractedWallpaperPalette)>,
    theme_anim_active: bool,
    last_resolved_theme_key: Option<String>,

    screen: ActiveScreen,
    settings_tab: SettingsTab,
    is_visible: bool,
    quit_on_escape: bool,
    query: String,
    active_tab: CategoryFilter,
    results: Vec<SearchResult>,
    selected_index: usize,
    last_elapsed_ms: f64,
    show_actions_drawer: bool,
    show_intelli_progress_details: bool,
    intelli_progress_details: Option<IntelliProgressDetails>,
    intelli_progress_page: usize,
    intelli_progress_tab: usize,
    intelli_progress_sort_by_extension: bool,
    request_focus_input: bool,
    pending_confirm: Option<PendingConfirmation>,
    status_banner: Option<(String, Instant)>,
    debounce_deadline: Option<Instant>,
    last_theme_dark: Option<bool>,
    effects_applied: bool,
    applied_index_snapshot: (Vec<PathBuf>, Vec<String>, Vec<PathBuf>, usize, bool),
    applied_default_mode: SearchMode,
    applied_web_grounding_default: bool,
    applied_intelli_config: aqiro_core::IntelliSearchConfig,
    ai_tab_autoloaded: bool,
    preview_cache_path: Option<String>,
    preview_cache_text: Option<String>,
    preview_cache_image: Option<TextureHandle>,
    new_dir_input: String,
    new_excl_input: String,
    new_intelli_dir_input: String,
    new_intelli_ext_input: String,
    confirm_rebuild_intelli: bool,

    brand_assets: BrandAssets,
    app_icons: HashMap<String, TextureHandle>,
    icon_requested: HashSet<String>,
    icon_req_tx: Sender<(String, PathBuf)>,
    icon_res_rx: Receiver<IconLoadResult>,
    clipboard_store: ClipboardStore,
    clipboard_service: ClipboardServiceHandle,
    clipboard_rx: Receiver<ClipboardEvent>,
    clipboard_entries: Vec<ClipboardEntry>,
    clipboard_filter: ClipboardFilter,
    clipboard_selected_index: usize,
    clipboard_thumbnails: HashMap<i64, TextureHandle>,
    ocr_busy_id: Option<i64>,
    ocr_last_elapsed_ms: Option<(i64, u64)>,
    ocr_tx: Sender<OcrResultMsg>,
    ocr_rx: Receiver<OcrResultMsg>,
    onboarding_state: OnboardingState,
    startup_status_msg: Option<String>,
    reduced_motion_os: bool,
    update_state: UpdateUiState,
    update_tx: tokio_mpsc::UnboundedSender<UpdateEvent>,
    update_rx: tokio_mpsc::UnboundedReceiver<UpdateEvent>,
    update_download_cancel: Option<Arc<AtomicBool>>,
}

impl LauncherApp {
    fn refresh_intelli_progress_details(&mut self) {
        let offset = self.intelli_progress_page.saturating_mul(64);
        let mut details = self.intelli_worker.progress_details(offset);
        if self.intelli_progress_sort_by_extension {
            details.sort_by_extension();
        }
        self.intelli_progress_details = Some(details);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config: AppConfig,
        usage_store: UsageStore,
        file_index: FileIndex,
        intelli_worker: IntelliWorkerHandle,
        app_provider: Arc<AppProvider>,
        search_engine: SearchEngine,
        runtime: Arc<Runtime>,
        launch: LauncherLaunchArgs,
        tray_icon: Option<TrayIcon>,
        tray_ids: Option<(MenuId, MenuId, MenuId)>,
    ) -> Self {
        let (search_tx, search_rx) = tokio_mpsc::unbounded_channel();
        let (ai_stream_tx, ai_stream_rx) = tokio_mpsc::unbounded_channel();
        let (models_tx, models_rx) = tokio_mpsc::unbounded_channel();
        let (conn_test_tx, conn_test_rx) = tokio_mpsc::unbounded_channel();
        let (ipc_tx, ipc_rx) = channel();
        let (icon_req_tx, icon_req_rx) = channel::<(String, PathBuf)>();
        let (icon_res_tx, icon_res_rx) = channel::<IconLoadResult>();
        let _ = std::thread::Builder::new()
            .name("aqiro-icon-loader".to_string())
            .spawn(move || {
                while let Ok((key, path)) = icon_req_rx.recv() {
                    let rgba = crate::assets::decode_app_icon_rgba(&path);
                    if icon_res_tx.send((key, rgba)).is_err() {
                        break;
                    }
                }
            });
        let ipc_listener = IpcListener::start(ipc_tx);
        let hotkey_handle = register_global_hotkey(&config.hotkeys.toggle_launcher);
        let reduced_motion_os = prefers_reduced_motion();
        let file_watcher = if !launch.start_in_onboarding && config.search.enable_file_provider {
            let mut watch_cfg = config.search.clone();
            for p in &config.intelli.indexed_directories {
                if !watch_cfg.indexed_directories.contains(p) {
                    watch_cfg.indexed_directories.push(p.clone());
                }
            }
            LiveFileWatcher::start_with_intelli(
                file_index.clone(),
                watch_cfg,
                Some(intelli_worker.clone()),
            )
        } else {
            None
        };

        let initial_screen = if launch.start_in_onboarding {
            ActiveScreen::Onboarding
        } else if launch.start_in_settings {
            ActiveScreen::Settings
        } else {
            ActiveScreen::Launcher
        };

        let onboarding_state = OnboardingState::from_config(&config);
        let startup_status_msg = match query_launch_at_login() {
            Ok(StartupRegistrationState::Enabled(msg)) => Some(msg),
            Ok(StartupRegistrationState::Disabled(_)) => None,
            Ok(StartupRegistrationState::Unsupported(msg)) => Some(msg),
            Err(err) => Some(err.to_string()),
        };

        let secret_store: Arc<dyn SecretStore> = Arc::new(OsSecretStore);
        let active_mode = config.default_search_mode;
        let active_engine = config.web_search.default_engine;
        let ai_web_search = config.ai.web_grounding.enabled_by_default;

        let theme_registry = ThemeRegistry::new(Some(AppConfig::custom_themes_dir()));
        let theme_manager = ThemeManager::new(theme_registry);
        let (palette_extract_tx, palette_extract_rx) = channel();
        let (image_pick_tx, image_pick_rx) = channel();
        let (folder_pick_tx, folder_pick_rx) = channel();
        let (clipboard_tx, clipboard_rx) = channel();
        let (ocr_tx, ocr_rx) = channel();
        let (update_tx, update_rx) = tokio_mpsc::unbounded_channel();
        let paths = AppConfig::paths();
        let cached_update = UpdateChecker::load_cache(&paths.update_cache_path());
        let update_state = UpdateUiState {
            install_kind: PackageDetector::detect(),
            latest_release: cached_update
                .as_ref()
                .and_then(|c| c.latest_release.clone()),
            last_error: cached_update.and_then(|c| c.last_error),
            ..Default::default()
        };
        let clipboard_store =
            ClipboardStore::open(&paths.clipboard_db_path(), &paths.clipboard_images_dir())
                .unwrap_or_else(|err| {
                    tracing::error!(
                        ?err,
                        "failed opening clipboard.db; using in-memory fallback"
                    );
                    ClipboardStore::open_in_memory(&paths.clipboard_images_dir())
                        .expect("in-memory clipboard store")
                });
        let clipboard_entries = clipboard_store
            .list_recent(config.clipboard.max_history_items)
            .unwrap_or_default();
        let clipboard_service = ClipboardServiceHandle::start(
            clipboard_store.clone(),
            clipboard_tx,
            config.clipboard.enabled,
            config.clipboard.capture_images,
            config.clipboard.max_history_items,
        );
        let system_is_dark = cc.egui_ctx.system_theme() == Some(egui::Theme::Dark);
        let init_wp = query_current_wallpaper(
            ThemeManager::resolve_is_dark(&config.appearance, system_is_dark),
            config.appearance.adaptive.selected_monitor_index,
        );
        let manual_input_init = config
            .appearance
            .adaptive
            .manual_wallpaper_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let theme_studio_ui = ThemeStudioUiState {
            preview_theme_id: None,
            adaptive_status: if config.appearance.adaptive.cached_snapshot.is_some() {
                "Loaded cached adaptive palette".to_string()
            } else {
                init_wp.status_detail.clone()
            },
            adaptive_extracting: false,
            adaptive_browsing: false,
            background_image_input: config
                .appearance
                .background_image_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            background_image_browsing: false,
            adaptive_source_label: init_wp.monitor_label.clone(),
            adaptive_auto_supported: init_wp.auto_detection_available,
            available_monitors: available_wallpaper_monitors(),
            manual_image_input: manual_input_init,
            pending_snapshot: None,
            import_json_input: String::new(),
            feedback: None,
        };

        install_editorial_fonts(&cc.egui_ctx);
        let init_tokens = theme_manager.resolve_base_tokens(&config.appearance, system_is_dark);
        let palette = ThemePalette::from_tokens(init_tokens, config.appearance.font_size);
        palette.apply_to_ctx(&cc.egui_ctx);
        let init_index_snapshot = (
            config.search.indexed_directories.clone(),
            config.search.excluded_directories.clone(),
            config.search.excluded_paths.clone(),
            config.search.max_index_depth,
            config.search.enable_file_provider,
        );
        let init_default_mode = config.default_search_mode;
        let init_web_grounding_default = config.ai.web_grounding.enabled_by_default;
        let init_intelli_config = config.intelli.clone();

        let mut app = Self {
            config,
            usage_store,
            file_index,
            intelli_worker,
            file_watcher,
            app_provider,
            search_engine,
            runtime,
            search_tx,
            search_rx,
            ipc_rx,
            _ipc_listener: ipc_listener,
            hotkey_handle,
            _tray_icon: tray_icon,
            tray_toggle_id: tray_ids.as_ref().map(|t| t.0.clone()),
            tray_settings_id: tray_ids.as_ref().map(|t| t.1.clone()),
            tray_quit_id: tray_ids.as_ref().map(|t| t.2.clone()),

            secret_store,
            model_cache: ModelCache::new(),
            active_mode,
            active_engine,
            ai_web_search,
            ai_state: AiRuntimeUiState::default(),
            secrets_ui: SecretUiState::default(),
            ai_stream_tx,
            ai_stream_rx,
            ai_cancel_token: None,
            models_tx,
            models_rx,
            conn_test_tx,
            conn_test_rx,
            capturing_settings_shortcut: None,
            mode_shortcut_status: None,

            theme_manager,
            theme_studio_ui,
            wallpaper_watcher: None,
            wallpaper_watch_rx: None,
            palette_extract_tx,
            palette_extract_rx,
            image_pick_tx,
            image_pick_rx,
            folder_pick_tx,
            folder_pick_rx,
            folder_browsing: false,
            background_wallpaper: None,
            active_extracted_palette: None,
            theme_anim_active: false,
            last_resolved_theme_key: None,

            screen: initial_screen,
            settings_tab: SettingsTab::Appearance,
            is_visible: launch.start_visible,
            quit_on_escape: launch.quit_on_escape,
            query: String::new(),
            active_tab: CategoryFilter::All,
            results: Vec::new(),
            selected_index: 0,
            last_elapsed_ms: 0.0,
            show_actions_drawer: false,
            show_intelli_progress_details: false,
            intelli_progress_details: None,
            intelli_progress_page: 0,
            intelli_progress_tab: 0,
            intelli_progress_sort_by_extension: false,
            request_focus_input: launch.start_visible && initial_screen == ActiveScreen::Launcher,
            pending_confirm: None,
            status_banner: None,
            debounce_deadline: None,
            last_theme_dark: Some(palette.is_dark),
            effects_applied: false,
            applied_index_snapshot: init_index_snapshot,
            applied_default_mode: init_default_mode,
            applied_web_grounding_default: init_web_grounding_default,
            applied_intelli_config: init_intelli_config,
            ai_tab_autoloaded: false,
            preview_cache_path: None,
            preview_cache_text: None,
            preview_cache_image: None,
            new_dir_input: String::new(),
            new_excl_input: String::new(),
            new_intelli_dir_input: String::new(),
            new_intelli_ext_input: String::new(),
            confirm_rebuild_intelli: false,
            brand_assets: BrandAssets::default(),
            app_icons: HashMap::new(),
            icon_requested: HashSet::new(),
            icon_req_tx,
            icon_res_rx,
            clipboard_store,
            clipboard_service,
            clipboard_rx,
            clipboard_entries,
            clipboard_filter: ClipboardFilter::All,
            clipboard_selected_index: 0,
            clipboard_thumbnails: HashMap::new(),
            ocr_busy_id: None,
            ocr_last_elapsed_ms: None,
            ocr_tx,
            ocr_rx,
            onboarding_state,
            startup_status_msg,
            reduced_motion_os,
            update_state,
            update_tx,
            update_rx,
            update_download_cancel: None,
        };

        app.sync_secrets_ui();
        app.sync_wallpaper_watcher(&cc.egui_ctx);
        app.sync_background_wallpaper_texture(&cc.egui_ctx);
        if let Some(bg) = &app.config.appearance.background_image_path {
            app.theme_studio_ui.background_image_input = bg.display().to_string();
        }
        if app.config.appearance.adaptive.enabled
            && app.config.appearance.adaptive.source != AdaptiveSource::Disabled
        {
            app.refresh_wallpaper_palette(&cc.egui_ctx, false);
        }

        if app.config.onboarding.onboarding_completed
            && UpdateChecker::should_auto_check(&app.config.updates, chrono::Utc::now().timestamp())
        {
            app.spawn_update_check(false, Duration::from_secs(4));
        }

        if launch.start_visible && app.screen == ActiveScreen::Launcher {
            if app.active_mode == SearchMode::Default {
                app.dispatch_search();
            } else if app.active_mode == SearchMode::Ai {
                let provider = app.config.ai.provider;
                app.ensure_models_loaded(provider, false);
            }
        } else if !launch.start_visible {
            cc.egui_ctx
                .send_viewport_cmd(ViewportCommand::Visible(false));
        }

        app
    }

    fn hotkey_summary(&self) -> String {
        match &self.hotkey_handle.status {
            HotkeyStatus::Registered(spec) => format!("Hotkey: {spec}"),
            HotkeyStatus::WaylandPortal(spec) => format!("Portal: {spec}"),
            HotkeyStatus::UnavailableWayland(_) => "Wayland: bind `aqiro --toggle`".to_string(),
            HotkeyStatus::Failed(_) => String::new(),
        }
    }

    fn hotkey_detail(&self) -> String {
        match &self.hotkey_handle.status {
            HotkeyStatus::Registered(spec) => format!("Active global shortcut: {spec}"),
            HotkeyStatus::WaylandPortal(spec) => {
                format!("Active via Wayland GlobalShortcuts portal: {spec}")
            }
            HotkeyStatus::UnavailableWayland(msg) => msg.clone(),
            HotkeyStatus::Failed(msg) => msg.clone(),
        }
    }

    fn dispatch_search(&self) {
        self.search_engine.spawn_search(
            self.runtime.handle(),
            self.query.clone(),
            self.active_tab,
            self.config.clone(),
            self.search_tx.clone(),
        );
    }

    fn set_visible(&mut self, ctx: &egui::Context, visible: bool) {
        self.is_visible = visible;
        ctx.send_viewport_cmd(ViewportCommand::Visible(visible));
        if visible {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            self.clipboard_service.poll_now();
            self.reload_clipboard_entries();
            if self.screen == ActiveScreen::Launcher {
                self.request_focus_input = true;
                if self.active_mode == SearchMode::Default {
                    self.dispatch_search();
                }
            }
            if self.config.appearance.adaptive.enabled
                && self.config.appearance.adaptive.update_behavior == AdaptiveUpdateBehavior::OnOpen
                && self.config.appearance.adaptive.mode == AdaptiveMode::AutoAdapt
            {
                self.refresh_wallpaper_palette(ctx, false);
            }
        } else {
            self.pending_confirm = None;
            self.show_actions_drawer = false;
            self.results.clear();
            self.preview_cache_path = None;
            self.preview_cache_text = None;
            self.preview_cache_image = None;
            self.clipboard_thumbnails.clear();
            if self.app_icons.len() > 32 {
                self.app_icons.clear();
                self.icon_requested.clear();
            }
            if self.screen != ActiveScreen::Onboarding {
                self.brand_assets.release_onboarding_bg();
            }
            trim_process_memory();
        }
    }

    fn restore_window_level_if_idle(&self, ctx: &egui::Context) {
        if !self.folder_browsing
            && !self.theme_studio_ui.adaptive_browsing
            && !self.theme_studio_ui.background_image_browsing
        {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
            if self.is_visible {
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
        }
    }

    fn begin_picker_launch(&mut self, ctx: &egui::Context, picker: PendingPicker) {
        match picker {
            PendingPicker::Folder { target } => {
                if self.folder_browsing {
                    return;
                }
                self.folder_browsing = true;
                self.set_status("Opening folder picker...");
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
                ctx.request_repaint();
                let guard =
                    PickerSendGuard::new(self.folder_pick_tx.clone(), (target, None), ctx.clone());
                if let Err(err) = std::thread::Builder::new()
                    .name("aqiro-folder-picker".to_string())
                    .spawn(move || {
                        std::thread::sleep(Duration::from_millis(50));
                        let title = match target {
                            FolderPickerTarget::IntelliSearch => "Select Folder for Intelli Search",
                            FolderPickerTarget::SearchIndex => "Select Folder to Index",
                            FolderPickerTarget::SearchExclusion => "Select Folder to Exclude",
                        };
                        let picked = pick_directory_path(title);
                        guard.finish((target, picked));
                    })
                {
                    tracing::warn!(%err, "failed to spawn folder picker thread");
                    self.folder_browsing = false;
                    self.restore_window_level_if_idle(ctx);
                    self.set_status("Could not open folder picker");
                }
            }
            PendingPicker::Image(target) => {
                match target {
                    PendingImageTarget::AdaptivePalette => {
                        if self.theme_studio_ui.adaptive_browsing {
                            return;
                        }
                        self.theme_studio_ui.adaptive_browsing = true;
                    }
                    PendingImageTarget::LauncherBackground => {
                        if self.theme_studio_ui.background_image_browsing {
                            return;
                        }
                        self.theme_studio_ui.background_image_browsing = true;
                    }
                }
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
                ctx.request_repaint();
                let guard =
                    PickerSendGuard::new(self.image_pick_tx.clone(), (target, None), ctx.clone());
                if let Err(err) = std::thread::Builder::new()
                    .name("aqiro-image-picker".to_string())
                    .spawn(move || {
                        std::thread::sleep(Duration::from_millis(50));
                        let picked = pick_wallpaper_image_file();
                        guard.finish((target, picked));
                    })
                {
                    tracing::warn!(%err, "failed to spawn image picker thread");
                    match target {
                        PendingImageTarget::AdaptivePalette => {
                            self.theme_studio_ui.adaptive_browsing = false;
                            self.theme_studio_ui.adaptive_status =
                                "Could not open image picker".to_string();
                        }
                        PendingImageTarget::LauncherBackground => {
                            self.theme_studio_ui.background_image_browsing = false;
                            self.set_status("Could not open image picker");
                        }
                    }
                    self.restore_window_level_if_idle(ctx);
                }
            }
        }
    }

    fn spawn_folder_picker(&mut self, ctx: &egui::Context, target: FolderPickerTarget) {
        self.begin_picker_launch(ctx, PendingPicker::Folder { target });
    }

    fn watch_search_config(&self) -> aqiro_core::SearchConfig {
        let mut cfg = self.config.search.clone();
        for p in &self.config.intelli.indexed_directories {
            if !cfg.indexed_directories.contains(p) {
                cfg.indexed_directories.push(p.clone());
            }
        }
        cfg
    }

    fn effective_appearance_config(&self) -> AppearanceConfig {
        let mut eff = self.config.appearance.clone();
        if let Some(prev) = &self.theme_studio_ui.preview_theme_id {
            eff.active_theme_id = prev.clone();
        }
        eff
    }

    fn build_current_palette(&mut self, ctx: &egui::Context) -> ThemePalette {
        let system_is_dark = ctx.system_theme() == Some(egui::Theme::Dark);
        let eff = self.effective_appearance_config();
        let target_tokens = if eff.adaptive.enabled
            && eff.adaptive.source != AdaptiveSource::Disabled
            && let Some((src_key, src_label, extracted)) = &self.active_extracted_palette
        {
            let res = self.theme_manager.generate_adaptive(
                &eff,
                system_is_dark,
                extracted,
                src_key,
                src_label,
            );
            res.tokens
        } else {
            self.theme_manager.resolve_base_tokens(&eff, system_is_dark)
        };

        let key = (
            eff.active_theme_id.clone(),
            target_tokens.is_dark,
            eff.adaptive.enabled,
        );
        let animate = self.config.appearance.show_animations && !self.reduced_motion_os;
        let (animated_tokens, still_animating) =
            self.theme_manager
                .sample_animated_tokens(target_tokens, key, animate);
        self.theme_anim_active = still_animating;
        ThemePalette::from_tokens(animated_tokens, eff.font_size)
    }

    fn sync_wallpaper_watcher(&mut self, ctx: &egui::Context) {
        let should_watch = self.config.appearance.adaptive.enabled
            && self.config.appearance.adaptive.mode == AdaptiveMode::AutoAdapt
            && self.config.appearance.adaptive.source == AdaptiveSource::DesktopWallpaper
            && self.config.appearance.adaptive.update_behavior == AdaptiveUpdateBehavior::Immediate;

        if !should_watch {
            self.wallpaper_watcher = None;
            self.wallpaper_watch_rx = None;
            return;
        }
        if self.wallpaper_watcher.is_some() {
            return;
        }
        let system_is_dark = ctx.system_theme() == Some(egui::Theme::Dark);
        let prefer_dark = ThemeManager::resolve_is_dark(&self.config.appearance, system_is_dark);
        let (tx, rx) = channel();
        let handle = start_wallpaper_watcher(
            tx,
            prefer_dark,
            self.config.appearance.adaptive.selected_monitor_index,
        );
        if handle.is_some() {
            self.wallpaper_watcher = handle;
            self.wallpaper_watch_rx = Some(rx);
        }
    }

    fn refresh_wallpaper_palette(&mut self, ctx: &egui::Context, as_preview: bool) {
        let system_is_dark = ctx.system_theme() == Some(egui::Theme::Dark);
        let prefer_dark = ThemeManager::resolve_is_dark(&self.config.appearance, system_is_dark);

        let (img_path, src_key, src_label, auto_ok) = match self.config.appearance.adaptive.source {
            AdaptiveSource::Disabled => {
                self.theme_studio_ui.adaptive_status = "Adaptation is disabled".to_string();
                return;
            }
            AdaptiveSource::ManualImage => {
                let Some(p) = self
                    .config
                    .appearance
                    .adaptive
                    .manual_wallpaper_path
                    .clone()
                else {
                    self.theme_studio_ui.adaptive_status =
                        "Choose a manual image path above first.".to_string();
                    return;
                };
                let key = build_wallpaper_source_key(&p);
                (p.clone(), key, format!("Manual: {}", p.display()), true)
            }
            AdaptiveSource::DesktopWallpaper => {
                let desc = query_current_wallpaper(
                    prefer_dark,
                    self.config.appearance.adaptive.selected_monitor_index,
                );
                self.theme_studio_ui.adaptive_auto_supported = desc.auto_detection_available;
                self.theme_studio_ui.adaptive_source_label = desc.monitor_label.clone();
                let Some(p) = desc.path else {
                    self.theme_studio_ui.adaptive_status = desc.status_detail;
                    self.theme_studio_ui.adaptive_extracting = false;
                    return;
                };
                (
                    p,
                    desc.source_key,
                    desc.status_detail,
                    desc.auto_detection_available,
                )
            }
        };
        let _ = auto_ok;

        // Avoid redundant extraction when cached in ThemeManager or matches active key
        if let Some((cur_key, _, _)) = &self.active_extracted_palette
            && cur_key == &src_key
            && !as_preview
        {
            self.theme_studio_ui.adaptive_status = "Palette ready (cached)".to_string();
            return;
        }

        self.theme_studio_ui.adaptive_extracting = true;
        self.theme_studio_ui.adaptive_status = "Extracting colours...".to_string();
        let tx = self.palette_extract_tx.clone();
        let ctx_clone = ctx.clone();
        std::thread::Builder::new()
            .name("aqiro-wallpaper-extract".to_string())
            .spawn(move || {
                let res = aqiro_theme::extract_palette_from_image_path(&img_path)
                    .map_err(|e| e.to_string());
                let _ = tx.send((src_key, src_label, res, as_preview));
                ctx_clone.request_repaint();
            })
            .ok();
    }

    fn handle_theme_studio_command(&mut self, ctx: &egui::Context, cmd: ThemeStudioCommand) {
        let system_is_dark = ctx.system_theme() == Some(egui::Theme::Dark);
        match cmd {
            ThemeStudioCommand::ApplyTheme(id) => {
                if self.config.appearance.active_theme_id != id {
                    self.config.appearance.previous_theme_id =
                        Some(self.config.appearance.active_theme_id.clone());
                    self.config.appearance.active_theme_id = id.clone();
                }
                self.config.appearance.border_radius = self
                    .theme_manager
                    .registry
                    .get(&id)
                    .signature_tokens()
                    .effect
                    .corner_radius;
                self.theme_studio_ui.preview_theme_id = None;
                self.onboarding_state.preview_theme_id = None;
                self.theme_manager.invalidate_derived_cache();
                self.effects_applied = false;
                let _ = self.config.save();
                self.set_status("Theme applied");
            }
            ThemeStudioCommand::PreviewTheme(opt_id) => {
                self.theme_studio_ui.preview_theme_id = opt_id;
                self.theme_manager.invalidate_derived_cache();
                self.effects_applied = false;
            }
            ThemeStudioCommand::RestorePreviousTheme => {
                if let Some(prev) = self.config.appearance.previous_theme_id.take() {
                    let cur = self.config.appearance.active_theme_id.clone();
                    self.config.appearance.active_theme_id = prev.clone();
                    self.config.appearance.previous_theme_id = Some(cur);
                    self.config.appearance.border_radius = self
                        .theme_manager
                        .registry
                        .get(&prev)
                        .signature_tokens()
                        .effect
                        .corner_radius;
                    self.theme_studio_ui.preview_theme_id = None;
                    self.theme_manager.invalidate_derived_cache();
                    self.effects_applied = false;
                    let _ = self.config.save();
                    self.set_status("Restored previous theme");
                }
            }
            ThemeStudioCommand::ResetAqiroDefault => {
                self.config.appearance = AppearanceConfig::default();
                self.theme_studio_ui.preview_theme_id = None;
                self.theme_studio_ui.pending_snapshot = None;
                self.theme_studio_ui.background_image_input.clear();
                self.background_wallpaper = None;
                self.active_extracted_palette = None;
                self.theme_manager.invalidate_derived_cache();
                self.sync_wallpaper_watcher(ctx);
                self.effects_applied = false;
                let _ = self.config.save();
                self.set_status("Reset to AQIRO Editorial default");
            }
            ThemeStudioCommand::BrightnessChanged | ThemeStudioCommand::PatternChanged => {
                self.theme_manager.invalidate_derived_cache();
                self.effects_applied = false;
                let _ = self.config.save();
            }
            ThemeStudioCommand::AdaptiveConfigChanged => {
                self.theme_manager.invalidate_derived_cache();
                self.sync_wallpaper_watcher(ctx);
                if self.config.appearance.adaptive.enabled
                    && self.config.appearance.adaptive.source != AdaptiveSource::Disabled
                {
                    if self.active_extracted_palette.is_none() {
                        self.refresh_wallpaper_palette(ctx, false);
                    } else if let Some((k, l, ext)) = &self.active_extracted_palette {
                        let res = self.theme_manager.generate_adaptive(
                            &self.config.appearance,
                            system_is_dark,
                            ext,
                            k,
                            l,
                        );
                        self.config.appearance.adaptive.cached_snapshot = Some(res.snapshot);
                        self.theme_studio_ui.adaptive_status =
                            if res.contrast_audit.adjusted_tokens > 0 {
                                "Theme updated (Contrast adjustment applied)".to_string()
                            } else {
                                "Theme updated".to_string()
                            };
                    }
                } else {
                    self.theme_studio_ui.adaptive_status = "Adaptive Theme disabled".to_string();
                }
                self.effects_applied = false;
                let _ = self.config.save();
            }
            ThemeStudioCommand::RefreshWallpaperPalette => {
                self.active_extracted_palette = None;
                self.theme_manager.invalidate_derived_cache();
                self.refresh_wallpaper_palette(ctx, false);
            }
            ThemeStudioCommand::BrowseManualWallpaper => {
                self.begin_picker_launch(
                    ctx,
                    PendingPicker::Image(PendingImageTarget::AdaptivePalette),
                );
            }
            ThemeStudioCommand::BrowseBackgroundImage => {
                self.begin_picker_launch(
                    ctx,
                    PendingPicker::Image(PendingImageTarget::LauncherBackground),
                );
            }
            ThemeStudioCommand::SetBackgroundImage(raw_path) => {
                let p = normalize_manual_image_path(&raw_path);
                if !p.is_file() {
                    let msg = format!(
                        "Background image not found: {} (check path or use Browse).",
                        p.display()
                    );
                    self.theme_studio_ui.feedback = Some((false, msg.clone()));
                    self.set_status(msg);
                } else {
                    self.theme_studio_ui.background_image_input = p.display().to_string();
                    self.config.appearance.background_image_path = Some(p);
                    self.sync_background_wallpaper_texture(ctx);
                    let _ = self.config.save();
                    if self.background_wallpaper.is_some() {
                        self.set_status("Applied background wallpaper");
                    } else {
                        self.set_status("Could not decode image file");
                    }
                }
            }
            ThemeStudioCommand::ClearBackgroundImage => {
                self.config.appearance.background_image_path = None;
                self.theme_studio_ui.background_image_input.clear();
                self.background_wallpaper = None;
                let _ = self.config.save();
                self.set_status("Cleared background wallpaper");
            }
            ThemeStudioCommand::BackgroundImageChanged => {
                let _ = self.config.save();
            }
            ThemeStudioCommand::LoadManualWallpaper(raw_path) => {
                let p = normalize_manual_image_path(&raw_path);
                if !p.is_file() {
                    let msg = format!(
                        "Image file not found: {} (check path or use Browse).",
                        p.display()
                    );
                    self.theme_studio_ui.adaptive_status = msg.clone();
                    self.theme_studio_ui.feedback = Some((false, msg));
                } else {
                    self.theme_studio_ui.manual_image_input = p.display().to_string();
                    self.config.appearance.adaptive.source = AdaptiveSource::ManualImage;
                    self.config.appearance.adaptive.mode = AdaptiveMode::ManualWallpaper;
                    self.config.appearance.adaptive.manual_wallpaper_path = Some(p);
                    self.config.appearance.adaptive.enabled = true;
                    self.active_extracted_palette = None;
                    self.theme_manager.invalidate_derived_cache();
                    self.sync_wallpaper_watcher(ctx);
                    self.refresh_wallpaper_palette(ctx, false);
                    let _ = self.config.save();
                }
            }
            ThemeStudioCommand::ApplyAdaptivePreview => {
                if let Some(snap) = self.theme_studio_ui.pending_snapshot.take() {
                    self.config.appearance.adaptive.enabled = true;
                    self.config.appearance.adaptive.cached_snapshot = Some(snap);
                    self.theme_studio_ui.adaptive_status = "Theme updated".to_string();
                    self.effects_applied = false;
                    let _ = self.config.save();
                }
            }
            ThemeStudioCommand::CancelAdaptivePreview => {
                self.theme_studio_ui.pending_snapshot = None;
            }
            ThemeStudioCommand::ResetAdaptive => {
                self.config.appearance.adaptive = Default::default();
                self.active_extracted_palette = None;
                self.theme_studio_ui.pending_snapshot = None;
                self.theme_manager.invalidate_derived_cache();
                self.sync_wallpaper_watcher(ctx);
                self.theme_studio_ui.adaptive_status = "Adaptive settings reset".to_string();
                self.effects_applied = false;
                let _ = self.config.save();
            }
            ThemeStudioCommand::ExportCurrentTheme => {
                let def = self
                    .theme_manager
                    .active_definition(&self.config.appearance)
                    .clone();
                match export_theme_json(&def) {
                    Ok(json) => {
                        ctx.copy_text(json.clone());
                        let export_dir = AppConfig::custom_themes_dir();
                        let _ = std::fs::create_dir_all(&export_dir);
                        let file_path = export_dir.join(format!("{}.export.json", def.id));
                        let _ = std::fs::write(&file_path, json);
                        self.theme_studio_ui.feedback = Some((
                            true,
                            format!(
                                "Copied JSON to clipboard & saved to {}",
                                file_path.display()
                            ),
                        ));
                    }
                    Err(err) => {
                        self.theme_studio_ui.feedback = Some((false, err.to_string()));
                    }
                }
            }
            ThemeStudioCommand::ImportThemeJson(input) => {
                let raw = if input.trim_start().starts_with('{') {
                    Ok(input)
                } else {
                    std::fs::read_to_string(PathBuf::from(input.trim()))
                        .map_err(|e| format!("Could not read file: {e}"))
                };
                match raw {
                    Ok(json_str) => match import_theme_json(&json_str) {
                        Ok(def) => {
                            let new_id = def.id.clone();
                            let new_name = def.name.clone();
                            match self.theme_manager.registry.register_custom(def) {
                                Ok(_) => {
                                    self.config.appearance.previous_theme_id =
                                        Some(self.config.appearance.active_theme_id.clone());
                                    self.config.appearance.active_theme_id = new_id;
                                    self.theme_studio_ui.import_json_input.clear();
                                    self.theme_studio_ui.feedback = Some((
                                        true,
                                        format!("Imported custom theme \"{new_name}\"."),
                                    ));
                                    self.effects_applied = false;
                                    let _ = self.config.save();
                                }
                                Err(err) => {
                                    self.theme_studio_ui.feedback = Some((false, err.to_string()));
                                }
                            }
                        }
                        Err(err) => {
                            self.theme_studio_ui.feedback = Some((false, err.to_string()));
                        }
                    },
                    Err(err) => {
                        self.theme_studio_ui.feedback = Some((false, err));
                    }
                }
            }
        }
    }

    fn is_reduced_motion(&self) -> bool {
        self.reduced_motion_os
            || !self.config.appearance.show_animations
            || self.config.onboarding.reduced_motion_override == Some(true)
    }

    fn apply_startup_registration(&mut self, enabled: bool) -> (bool, String) {
        let outcome = match set_launch_at_login(enabled) {
            Ok(StartupRegistrationState::Enabled(msg)) => {
                self.config.behavior.start_on_login = true;
                (true, msg)
            }
            Ok(StartupRegistrationState::Disabled(msg)) => {
                self.config.behavior.start_on_login = false;
                (true, msg)
            }
            Ok(StartupRegistrationState::Unsupported(reason)) => {
                self.config.behavior.start_on_login = false;
                (false, reason)
            }
            Err(err) => {
                self.config.behavior.start_on_login = false;
                (false, format!("Startup registration error: {err}"))
            }
        };
        self.startup_status_msg = Some(outcome.1.clone());
        let _ = self.config.save();
        outcome
    }

    fn sync_secrets_ui(&mut self) {
        match self.secret_store.get_secret(SecretId::GroqApiKey) {
            Ok(Some(v)) => {
                self.secrets_ui.groq_key_present = true;
                self.secrets_ui.groq_key_preview = mask_secret_preview(&v);
            }
            Ok(None) => {
                self.secrets_ui.groq_key_present = false;
                self.secrets_ui.groq_key_preview.clear();
            }
            Err(err) => {
                tracing::warn!(?err, "failed to read Groq secret state");
                self.secrets_ui.groq_key_present = false;
            }
        }
        match self.secret_store.get_secret(SecretId::SerpApiKey) {
            Ok(Some(v)) => {
                self.secrets_ui.serpapi_key_present = true;
                self.secrets_ui.serpapi_key_preview = mask_secret_preview(&v);
            }
            Ok(None) => {
                self.secrets_ui.serpapi_key_present = false;
                self.secrets_ui.serpapi_key_preview.clear();
            }
            Err(err) => {
                tracing::warn!(?err, "failed to read SerpAPI secret state");
                self.secrets_ui.serpapi_key_present = false;
            }
        }
    }

    fn ai_scope(&self, provider: AiProviderKind) -> String {
        match provider {
            AiProviderKind::Groq => {
                if self.secrets_ui.groq_key_present {
                    format!("groq:{}", self.secrets_ui.groq_key_preview)
                } else {
                    "groq:none".to_string()
                }
            }
            AiProviderKind::Ollama => {
                format!("ollama:{}", self.config.ai.ollama.server_url.trim())
            }
        }
    }

    fn current_ai_model(&self) -> Option<&str> {
        let s = match self.config.ai.provider {
            AiProviderKind::Groq => self.config.ai.groq.preferred_model.as_deref(),
            AiProviderKind::Ollama => self.config.ai.ollama.preferred_model.as_deref(),
        };
        s.map(str::trim).filter(|m| !m.is_empty())
    }

    fn reconcile_selected_model(&mut self, provider: AiProviderKind, models: &[AiModelInfo]) {
        if models.is_empty() {
            return;
        }
        let has_llama = provider == AiProviderKind::Groq
            && models
                .iter()
                .any(|m| m.id.to_ascii_lowercase().contains("llama"));
        let selected = match provider {
            AiProviderKind::Groq => &mut self.config.ai.groq.preferred_model,
            AiProviderKind::Ollama => &mut self.config.ai.ollama.preferred_model,
        };
        let is_legacy_allam = provider == AiProviderKind::Groq
            && has_llama
            && selected
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("allam-2-7b"));
        let still_exists = !is_legacy_allam
            && selected
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty() && models.iter().any(|m| m.id == s));
        if !still_exists {
            let preferred = if provider == AiProviderKind::Groq {
                models
                    .iter()
                    .find(|m| m.id.to_ascii_lowercase().contains("llama"))
                    .unwrap_or(&models[0])
            } else {
                &models[0]
            };
            *selected = Some(preferred.id.clone());
            let _ = self.config.save();
        }
    }

    fn build_ai_provider(&self, provider: AiProviderKind) -> Result<Arc<dyn AiProvider>, AiError> {
        let timeout = self.config.ai.timeout_secs;
        let client = build_http_client(timeout)?;
        match provider {
            AiProviderKind::Groq => {
                let key = self
                    .secret_store
                    .get_secret(SecretId::GroqApiKey)
                    .map_err(|e| AiError::Other(e.to_string()))?;
                Ok(Arc::new(GroqProvider::with_client(client, key, None)))
            }
            AiProviderKind::Ollama => {
                let p = OllamaProvider::with_client(client, &self.config.ai.ollama.server_url)?;
                Ok(Arc::new(p))
            }
        }
    }

    fn ensure_models_loaded(&mut self, provider: AiProviderKind, force_refresh: bool) {
        if force_refresh {
            self.model_cache.invalidate(provider);
        }
        let scope = self.ai_scope(provider);
        if !force_refresh && let Some(cached) = self.model_cache.get(provider, &scope) {
            match provider {
                AiProviderKind::Groq => self.ai_state.groq_models = cached.clone(),
                AiProviderKind::Ollama => self.ai_state.ollama_models = cached.clone(),
            }
            self.reconcile_selected_model(provider, &cached);
            self.ai_state.models_error = None;
            return;
        }

        if provider == AiProviderKind::Groq && !self.secrets_ui.groq_key_present {
            self.ai_state.groq_models.clear();
            self.ai_state.models_loading = false;
            self.ai_state.models_error = Some(
                "Add a Groq API key in Settings → AI to discover available Groq chat models."
                    .to_string(),
            );
            return;
        }

        let built = self.build_ai_provider(provider);
        match built {
            Ok(p) => {
                self.ai_state.models_loading = true;
                self.ai_state.models_error = None;
                let tx = self.models_tx.clone();
                self.runtime.spawn(async move {
                    let cancel = CancellationToken::new();
                    let res = p.list_models(&cancel).await.map_err(|e| e.to_string());
                    let _ = tx.send((provider, scope, res));
                });
            }
            Err(err) => {
                self.ai_state.models_loading = false;
                self.ai_state.models_error = Some(err.to_string());
            }
        }
    }

    fn start_connection_test(&mut self, target: ConnTestTarget) {
        let tx = self.conn_test_tx.clone();
        let timeout = self.config.ai.timeout_secs;
        match target {
            ConnTestTarget::Groq => {
                self.secrets_ui.groq_testing = true;
                self.secrets_ui.groq_status = None;
                let scope = self.ai_scope(AiProviderKind::Groq);
                let res = self.build_ai_provider(AiProviderKind::Groq);
                self.runtime.spawn(async move {
                    let cancel = CancellationToken::new();
                    match res {
                        Ok(p) => match p.test_connection(&cancel).await {
                            Ok(ok) => {
                                let _ = tx.send((
                                    ConnTestTarget::Groq,
                                    true,
                                    ok.summary,
                                    Some((scope, ok.models)),
                                ));
                            }
                            Err(err) => {
                                let _ =
                                    tx.send((ConnTestTarget::Groq, false, err.to_string(), None));
                            }
                        },
                        Err(err) => {
                            let _ = tx.send((ConnTestTarget::Groq, false, err.to_string(), None));
                        }
                    }
                });
            }
            ConnTestTarget::Ollama => {
                self.secrets_ui.ollama_testing = true;
                self.secrets_ui.ollama_status = None;
                let scope = self.ai_scope(AiProviderKind::Ollama);
                let res = self.build_ai_provider(AiProviderKind::Ollama);
                self.runtime.spawn(async move {
                    let cancel = CancellationToken::new();
                    match res {
                        Ok(p) => match p.test_connection(&cancel).await {
                            Ok(ok) => {
                                let _ = tx.send((
                                    ConnTestTarget::Ollama,
                                    true,
                                    ok.summary,
                                    Some((scope, ok.models)),
                                ));
                            }
                            Err(err) => {
                                let _ =
                                    tx.send((ConnTestTarget::Ollama, false, err.to_string(), None));
                            }
                        },
                        Err(err) => {
                            let _ = tx.send((ConnTestTarget::Ollama, false, err.to_string(), None));
                        }
                    }
                });
            }
            ConnTestTarget::SerpApi => {
                self.secrets_ui.serpapi_testing = true;
                self.secrets_ui.serpapi_status = None;
                let key = self
                    .secret_store
                    .get_secret(SecretId::SerpApiKey)
                    .ok()
                    .flatten();
                self.runtime.spawn(async move {
                    let cancel = CancellationToken::new();
                    match SerpApiClient::new(key, timeout) {
                        Ok(client) => match client.test_connection(&cancel).await {
                            Ok(summary) => {
                                let _ = tx.send((ConnTestTarget::SerpApi, true, summary, None));
                            }
                            Err(err) => {
                                let _ = tx.send((
                                    ConnTestTarget::SerpApi,
                                    false,
                                    err.to_string(),
                                    None,
                                ));
                            }
                        },
                        Err(err) => {
                            let _ =
                                tx.send((ConnTestTarget::SerpApi, false, err.to_string(), None));
                        }
                    }
                });
            }
        }
    }

    fn save_secret_from_ui(&mut self, id: SecretId, raw: String) -> (bool, String) {
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            return (false, format!("{} cannot be empty.", id.label()));
        }
        match self.secret_store.set_secret(id, &trimmed) {
            Ok(()) => {
                self.sync_secrets_ui();
                match id {
                    SecretId::GroqApiKey => {
                        self.secrets_ui.groq_key_input.clear();
                        let ok = (
                            true,
                            "Saved Groq API key in OS credential store.".to_string(),
                        );
                        self.secrets_ui.groq_status = Some(ok.clone());
                        self.ensure_models_loaded(AiProviderKind::Groq, true);
                        ok
                    }
                    SecretId::SerpApiKey => {
                        self.secrets_ui.serpapi_key_input.clear();
                        let ok = (
                            true,
                            "Saved SerpAPI key in OS credential store.".to_string(),
                        );
                        self.secrets_ui.serpapi_status = Some(ok.clone());
                        ok
                    }
                }
            }
            Err(err) => {
                tracing::error!(?err, "failed to store credential in keyring");
                let msg = (false, err.to_string());
                match id {
                    SecretId::GroqApiKey => self.secrets_ui.groq_status = Some(msg.clone()),
                    SecretId::SerpApiKey => self.secrets_ui.serpapi_status = Some(msg.clone()),
                }
                msg
            }
        }
    }

    fn delete_secret_from_ui(&mut self, id: SecretId) {
        match self.secret_store.delete_secret(id) {
            Ok(()) => {
                self.sync_secrets_ui();
                match id {
                    SecretId::GroqApiKey => {
                        self.ai_state.groq_models.clear();
                        self.model_cache.invalidate(AiProviderKind::Groq);
                        self.secrets_ui.groq_status =
                            Some((true, "Removed stored Groq API key.".to_string()));
                    }
                    SecretId::SerpApiKey => {
                        self.secrets_ui.serpapi_status =
                            Some((true, "Removed stored SerpAPI key.".to_string()));
                    }
                }
            }
            Err(err) => {
                let msg = (false, err.to_string());
                match id {
                    SecretId::GroqApiKey => self.secrets_ui.groq_status = Some(msg),
                    SecretId::SerpApiKey => self.secrets_ui.serpapi_status = Some(msg),
                }
            }
        }
    }

    fn stop_ai_generation(&mut self) {
        if let Some(cancel) = self.ai_cancel_token.take() {
            cancel.cancel();
        }
        if let Some(last) = self.ai_state.turns.last_mut() {
            last.is_streaming = false;
            last.is_searching_web = false;
        }
    }

    fn submit_ai_prompt(&mut self, prompt: String, web_search: bool) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        self.stop_ai_generation();

        let provider_kind = self.config.ai.provider;
        let selected_model = self
            .current_ai_model()
            .map(str::to_string)
            .or_else(|| {
                self.ai_state
                    .models_for(provider_kind)
                    .first()
                    .map(|m| m.id.clone())
            })
            .unwrap_or_default();

        if provider_kind == AiProviderKind::Groq && !self.secrets_ui.groq_key_present {
            self.ai_state.turns.push(AiTurn {
                question: trimmed,
                provider: provider_kind,
                model: selected_model,
                web_grounded: web_search,
                answer: String::new(),
                citations: Vec::new(),
                is_streaming: false,
                is_searching_web: false,
                error: Some(AiError::MissingProviderKey("Groq".to_string()).to_string()),
                missing_groq_key: true,
                missing_serpapi_key: false,
                web_search_failed: false,
            });
            return;
        }

        if web_search && !self.secrets_ui.serpapi_key_present {
            self.ai_state.turns.push(AiTurn {
                question: trimmed,
                provider: provider_kind,
                model: selected_model,
                web_grounded: true,
                answer: String::new(),
                citations: Vec::new(),
                is_streaming: false,
                is_searching_web: false,
                error: Some(AiError::MissingSerpApiKey.to_string()),
                missing_groq_key: false,
                missing_serpapi_key: true,
                web_search_failed: true,
            });
            return;
        }

        if selected_model.trim().is_empty() {
            self.ai_state.turns.push(AiTurn {
                question: trimmed,
                provider: provider_kind,
                model: String::new(),
                web_grounded: web_search,
                answer: String::new(),
                citations: Vec::new(),
                is_streaming: false,
                is_searching_web: false,
                error: Some(format!(
                    "No {} model available yet. Click REFRESH MODELS or check provider settings.",
                    provider_kind.display_name()
                )),
                missing_groq_key: false,
                missing_serpapi_key: false,
                web_search_failed: false,
            });
            self.ensure_models_loaded(provider_kind, true);
            return;
        }

        let provider = match self.build_ai_provider(provider_kind) {
            Ok(p) => p,
            Err(err) => {
                self.ai_state.turns.push(AiTurn {
                    question: trimmed,
                    provider: provider_kind,
                    model: selected_model,
                    web_grounded: web_search,
                    answer: String::new(),
                    citations: Vec::new(),
                    is_streaming: false,
                    is_searching_web: false,
                    error: Some(err.to_string()),
                    missing_groq_key: false,
                    missing_serpapi_key: false,
                    web_search_failed: false,
                });
                return;
            }
        };

        let serpapi = if web_search {
            let key = self
                .secret_store
                .get_secret(SecretId::SerpApiKey)
                .ok()
                .flatten();
            match SerpApiClient::new(key, self.config.ai.timeout_secs) {
                Ok(c) => Some(c),
                Err(err) => {
                    self.ai_state.turns.push(AiTurn {
                        question: trimmed,
                        provider: provider_kind,
                        model: selected_model,
                        web_grounded: true,
                        answer: String::new(),
                        citations: Vec::new(),
                        is_streaming: false,
                        is_searching_web: false,
                        error: Some(err.to_string()),
                        missing_groq_key: false,
                        missing_serpapi_key: false,
                        web_search_failed: true,
                    });
                    return;
                }
            }
        } else {
            None
        };

        // Keep session-only history bounded (last 4 completed turns)
        let today = chrono::Local::now().format("%Y-%m-%d");
        let mut messages = vec![ChatMessage {
            role: ChatRole::System,
            content: format!(
                "You are AQIRO Assistant, a concise, accurate desktop assistant. Today's date is {today}. Format answers cleanly using standard Markdown (headings, **bold** emphasis, bullet/numbered lists, fenced code blocks, and descriptive [Title](https://...) links)."
            ),
        }];
        let completed_len = self.ai_state.turns.len();
        let start = completed_len.saturating_sub(4);
        for turn in &self.ai_state.turns[start..] {
            if turn.error.is_none() && !turn.answer.trim().is_empty() {
                messages.push(ChatMessage {
                    role: ChatRole::User,
                    content: turn.question.clone(),
                });
                messages.push(ChatMessage {
                    role: ChatRole::Assistant,
                    content: turn.answer.clone(),
                });
            }
        }
        messages.push(ChatMessage {
            role: ChatRole::User,
            content: trimmed.clone(),
        });

        self.ai_state.turns.push(AiTurn {
            question: trimmed,
            provider: provider_kind,
            model: selected_model.clone(),
            web_grounded: web_search,
            answer: String::new(),
            citations: Vec::new(),
            is_streaming: true,
            is_searching_web: web_search,
            error: None,
            missing_groq_key: false,
            missing_serpapi_key: false,
            web_search_failed: false,
        });

        let cancel = CancellationToken::new();
        self.ai_cancel_token = Some(cancel.clone());
        let req = AiRequest {
            model: selected_model,
            messages,
            stream: self.config.ai.streaming,
            max_tokens: self.config.ai.max_tokens,
            timeout_secs: self.config.ai.timeout_secs,
            web_search,
        };
        let max_web = self.config.ai.web_grounding.max_results;
        let ctx_chars = self.config.ai.web_grounding.context_char_limit;
        let tx = self.ai_stream_tx.clone();
        self.runtime.spawn(async move {
            AiOrchestrator::run_chat(provider, serpapi, req, max_web, ctx_chars, tx, cancel).await;
        });
    }

    fn apply_mode_shortcuts(&mut self, next_mode: &str, prev_mode: &str) -> (bool, String) {
        let next_t = next_mode.trim();
        let prev_t = prev_mode.trim();
        if let Err(err) = parse_hotkey_string(next_t) {
            return (false, format!("Invalid Next Mode shortcut: {err}"));
        }
        if let Err(err) = parse_hotkey_string(prev_t) {
            return (false, format!("Invalid Previous Mode shortcut: {err}"));
        }
        if shortcuts_conflict(next_t, prev_t) {
            return (
                false,
                "Next Mode and Previous Mode shortcuts cannot be identical.".to_string(),
            );
        }
        if shortcuts_conflict(next_t, &self.config.hotkeys.toggle_launcher) {
            return (
                false,
                format!(
                    "\"{next_t}\" conflicts with the global launcher shortcut ({}).",
                    self.config.hotkeys.toggle_launcher
                ),
            );
        }
        if shortcuts_conflict(prev_t, &self.config.hotkeys.toggle_launcher) {
            return (
                false,
                format!(
                    "\"{prev_t}\" conflicts with the global launcher shortcut ({}).",
                    self.config.hotkeys.toggle_launcher
                ),
            );
        }
        if shortcuts_conflict(next_t, &self.config.hotkeys.toggle_intelli)
            || shortcuts_conflict(prev_t, &self.config.hotkeys.toggle_intelli)
        {
            return (
                false,
                format!(
                    "Mode shortcuts cannot conflict with the Intelli Search shortcut ({}).",
                    self.config.hotkeys.toggle_intelli
                ),
            );
        }

        let next_norm = normalize_shortcut_spec(next_t).unwrap_or_else(|_| next_t.to_string());
        let prev_norm = normalize_shortcut_spec(prev_t).unwrap_or_else(|_| prev_t.to_string());
        self.config.hotkeys.next_mode = next_norm.clone();
        self.config.hotkeys.prev_mode = prev_norm.clone();
        let _ = self.config.save();
        (
            true,
            format!("Mode switching shortcuts active: {prev_norm} / {next_norm}"),
        )
    }

    fn open_external_url(&mut self, ctx: &egui::Context, url: String) {
        match execute_action(&ActionKind::OpenUrl { url }) {
            Ok(_) => {
                if self.screen == ActiveScreen::Launcher && self.config.behavior.hide_on_launch {
                    self.set_visible(ctx, false);
                }
            }
            Err(err) => {
                tracing::warn!(?err, "failed to open URL");
                self.set_status(format!("Failed to open browser: {err}"));
            }
        }
    }

    fn apply_hotkey_setting(&mut self, spec: &str) -> (bool, String) {
        let trimmed = spec.trim();
        if let Err(err) = parse_hotkey_string(trimmed) {
            return (false, format!("Invalid shortcut: {err}"));
        }
        if shortcuts_conflict(trimmed, &self.config.hotkeys.next_mode)
            || shortcuts_conflict(trimmed, &self.config.hotkeys.prev_mode)
            || shortcuts_conflict(trimmed, &self.config.hotkeys.toggle_intelli)
        {
            return (false, "Conflicts with another AQIRO shortcut.".to_string());
        }

        // Drop the previous hotkey registration before registering the new one so
        // re-applying the same shortcut (e.g. Alt+Space) does not self-collide.
        self.hotkey_handle = HotkeyHandle::empty();
        self.hotkey_handle = register_global_hotkey(trimmed);
        self.config.hotkeys.toggle_launcher = trimmed.to_string();
        let _ = self.config.save();

        match &self.hotkey_handle.status {
            HotkeyStatus::Registered(s) => (true, format!("Active global shortcut: {s}")),
            HotkeyStatus::WaylandPortal(s) => (
                true,
                format!("Saved {s} via Wayland GlobalShortcuts portal."),
            ),
            HotkeyStatus::UnavailableWayland(msg) => (true, format!("Saved \"{trimmed}\" ({msg})")),
            HotkeyStatus::Failed(err) => {
                (false, format!("Could not register \"{trimmed}\": {err}"))
            }
        }
    }

    fn apply_intelli_shortcut(&mut self, spec: &str) -> (bool, String) {
        let trimmed = spec.trim();
        if let Err(err) = parse_hotkey_string(trimmed) {
            return (false, format!("Invalid Intelli Search shortcut: {err}"));
        }
        if [
            &self.config.hotkeys.toggle_launcher,
            &self.config.hotkeys.next_mode,
            &self.config.hotkeys.prev_mode,
        ]
        .into_iter()
        .any(|existing| shortcuts_conflict(trimmed, existing))
        {
            return (
                false,
                "Intelli Search shortcut conflicts with another AQIRO shortcut.".to_string(),
            );
        }
        let normalized = normalize_shortcut_spec(trimmed).unwrap_or_else(|_| trimmed.to_string());
        self.config.hotkeys.toggle_intelli = normalized.clone();
        let _ = self.config.save();
        (true, format!("Intelli Search shortcut set to {normalized}"))
    }

    fn finish_onboarding(&mut self, ctx: &egui::Context) {
        if self.config.behavior.start_on_login {
            let feedback = self.apply_startup_registration(true);
            self.onboarding_state.startup_feedback = Some(feedback);
        } else {
            let _ = set_launch_at_login(false);
        }

        let target_hotkey = self.config.hotkeys.toggle_launcher.clone();
        let already_active = matches!(
            &self.hotkey_handle.status,
            HotkeyStatus::Registered(s) if s.eq_ignore_ascii_case(target_hotkey.trim())
        );
        if !already_active && parse_hotkey_string(&target_hotkey).is_ok() {
            self.hotkey_handle = HotkeyHandle::empty();
            self.hotkey_handle = register_global_hotkey(&target_hotkey);
        }

        self.config.onboarding.onboarding_completed = true;
        self.config.onboarding.last_completed_step = OnboardingStep::Ready.index();
        let _ = self.config.save();

        if self.config.search.enable_app_provider {
            self.app_provider.spawn_refresh();
        }
        if self.config.search.enable_file_provider {
            self.file_index.spawn_rebuild(self.config.search.clone());
            let watch_cfg = self.watch_search_config();
            if let Some(w) = &self.file_watcher {
                w.reconfigure(&watch_cfg);
            } else {
                self.file_watcher = LiveFileWatcher::start_with_intelli(
                    self.file_index.clone(),
                    watch_cfg,
                    Some(self.intelli_worker.clone()),
                );
            }
        }
        self.intelli_worker
            .update_config(self.config.search.clone(), self.config.intelli.clone());
        if self.config.intelli.background_indexing_enabled
            && !self.config.intelli.indexed_directories.is_empty()
        {
            self.intelli_worker.request_scan();
        }

        self.brand_assets.release_onboarding_bg();
        self.active_mode = self.config.default_search_mode;
        self.active_engine = self.config.web_search.default_engine;
        self.ai_web_search = self.config.ai.web_grounding.enabled_by_default;
        self.screen = ActiveScreen::Launcher;
        self.effects_applied = false;
        self.request_focus_input = true;
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(
            self.config.layout.window_width,
            self.config.layout.window_height,
        )));
        if self.config.updates.automatic_update_checks
            && UpdateChecker::should_auto_check(
                &self.config.updates,
                chrono::Utc::now().timestamp(),
            )
        {
            self.spawn_update_check(false, Duration::from_secs(3));
        }
        if self.active_mode == SearchMode::Default {
            self.dispatch_search();
        } else if self.active_mode == SearchMode::Ai {
            let p = self.config.ai.provider;
            self.ensure_models_loaded(p, false);
        }
        ctx.request_repaint();
    }

    fn toggle_visible(&mut self, ctx: &egui::Context) {
        let next = !self.is_visible;
        self.set_visible(ctx, next);
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_banner = Some((msg.into(), Instant::now() + Duration::from_secs(3)));
    }

    fn queue_missing_icons(&mut self) {
        for item in &self.results {
            if let IconHint::App { path: Some(path) } = &item.icon {
                let key = path.to_string_lossy().into_owned();
                if self.icon_requested.insert(key.clone()) {
                    let _ = self.icon_req_tx.send((key, path.clone()));
                }
            }
        }
    }

    fn poll_background_events(&mut self, ctx: &egui::Context) {
        let mut results_updated = false;
        while let Ok(resp) = self.search_rx.try_recv() {
            if resp.generation == self.search_engine.current_generation() {
                self.results = resp.results;
                self.last_elapsed_ms = resp.elapsed_ms;
                if self.selected_index >= self.results.len() {
                    self.selected_index = 0;
                }
                results_updated = true;
            }
        }
        if results_updated {
            self.queue_missing_icons();
        }

        let mut loaded_icons = false;
        while let Ok((key, decoded)) = self.icon_res_rx.try_recv() {
            if let Some((rgba, w, h)) = decoded {
                let img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                let tex = ctx.load_texture(
                    format!("aqiro_app_icon::{key}"),
                    img,
                    TextureOptions::LINEAR,
                );
                self.app_icons.insert(key, tex);
                loaded_icons = true;
            }
        }
        if loaded_icons {
            ctx.request_repaint();
        }

        let mut ai_updated = false;
        while let Ok(ev) = self.ai_stream_rx.try_recv() {
            ai_updated = true;
            match ev {
                AiStreamEvent::Started { .. } => {}
                AiStreamEvent::WebSearchStarted => {
                    if let Some(last) = self.ai_state.turns.last_mut() {
                        last.is_searching_web = true;
                    }
                }
                AiStreamEvent::Citations(citations) => {
                    if let Some(last) = self.ai_state.turns.last_mut() {
                        last.is_searching_web = false;
                        last.citations = citations;
                    }
                }
                AiStreamEvent::Delta(chunk) => {
                    if let Some(last) = self.ai_state.turns.last_mut() {
                        last.is_searching_web = false;
                        last.answer.push_str(&chunk);
                    }
                }
                AiStreamEvent::Completed { full_text } => {
                    self.ai_cancel_token = None;
                    if let Some(last) = self.ai_state.turns.last_mut() {
                        last.is_searching_web = false;
                        last.is_streaming = false;
                        if last.answer.is_empty() && !full_text.is_empty() {
                            last.answer = full_text;
                        }
                    }
                }
                AiStreamEvent::Error(err) => {
                    self.ai_cancel_token = None;
                    if let Some(last) = self.ai_state.turns.last_mut() {
                        last.is_searching_web = false;
                        last.is_streaming = false;
                        last.missing_groq_key = matches!(
                            err,
                            AiError::MissingProviderKey(_) | AiError::InvalidApiKey(_)
                        );
                        last.missing_serpapi_key = matches!(err, AiError::MissingSerpApiKey);
                        last.web_search_failed = last.web_grounded
                            && (last.citations.is_empty()
                                || matches!(
                                    err,
                                    AiError::MissingSerpApiKey | AiError::QuotaExhausted(_)
                                ));
                        last.error = Some(err.to_string());
                    }
                }
                AiStreamEvent::Cancelled => {
                    self.ai_cancel_token = None;
                    if let Some(last) = self.ai_state.turns.last_mut() {
                        last.is_searching_web = false;
                        last.is_streaming = false;
                    }
                }
            }
        }

        while let Ok((provider, scope, res)) = self.models_rx.try_recv() {
            ai_updated = true;
            self.ai_state.models_loading = false;
            match res {
                Ok(models) => {
                    self.ai_state.models_error = None;
                    self.model_cache.insert(provider, &scope, models.clone());
                    match provider {
                        AiProviderKind::Groq => self.ai_state.groq_models = models.clone(),
                        AiProviderKind::Ollama => self.ai_state.ollama_models = models.clone(),
                    }
                    self.reconcile_selected_model(provider, &models);
                }
                Err(err) => {
                    self.ai_state.models_error = Some(err);
                }
            }
        }

        while let Ok((target, ok, msg, cached)) = self.conn_test_rx.try_recv() {
            ai_updated = true;
            match target {
                ConnTestTarget::Groq => {
                    self.secrets_ui.groq_testing = false;
                    self.secrets_ui.groq_status = Some((ok, msg));
                    if let Some((scope, models)) = cached {
                        self.model_cache
                            .insert(AiProviderKind::Groq, &scope, models.clone());
                        self.ai_state.groq_models = models.clone();
                        self.reconcile_selected_model(AiProviderKind::Groq, &models);
                    }
                }
                ConnTestTarget::Ollama => {
                    self.secrets_ui.ollama_testing = false;
                    self.secrets_ui.ollama_status = Some((ok, msg));
                    if let Some((scope, models)) = cached {
                        self.model_cache
                            .insert(AiProviderKind::Ollama, &scope, models.clone());
                        self.ai_state.ollama_models = models.clone();
                        self.reconcile_selected_model(AiProviderKind::Ollama, &models);
                    }
                }
                ConnTestTarget::SerpApi => {
                    self.secrets_ui.serpapi_testing = false;
                    self.secrets_ui.serpapi_status = Some((ok, msg));
                }
            }
        }

        let mut theme_updated = false;
        while let Ok((src_key, src_label, res, as_preview)) = self.palette_extract_rx.try_recv() {
            theme_updated = true;
            self.theme_studio_ui.adaptive_extracting = false;
            match res {
                Ok(extracted) => {
                    let system_is_dark = ctx.system_theme() == Some(egui::Theme::Dark);
                    let res = self.theme_manager.generate_adaptive(
                        &self.config.appearance,
                        system_is_dark,
                        &extracted,
                        &src_key,
                        &src_label,
                    );
                    self.active_extracted_palette = Some((src_key, src_label, extracted));
                    if as_preview {
                        self.theme_studio_ui.pending_snapshot = Some(res.snapshot);
                        self.theme_studio_ui.adaptive_status = "Palette ready".to_string();
                    } else {
                        let adjusted = res.contrast_audit.adjusted_tokens > 0;
                        self.config.appearance.adaptive.cached_snapshot = Some(res.snapshot);
                        self.theme_studio_ui.adaptive_status = if adjusted {
                            "Theme updated (Contrast adjustment applied)".to_string()
                        } else {
                            "Theme updated".to_string()
                        };
                        let _ = self.config.save();
                    }
                    self.effects_applied = false;
                }
                Err(err) => {
                    self.theme_studio_ui.adaptive_status = format!("Wallpaper unavailable: {err}");
                }
            }
        }

        let mut pending_wp_refresh = false;
        if let Some(rx) = &self.wallpaper_watch_rx {
            while let Ok(desc) = rx.try_recv() {
                if desc.path.is_some()
                    && self
                        .active_extracted_palette
                        .as_ref()
                        .is_none_or(|(k, _, _)| k != &desc.source_key)
                {
                    pending_wp_refresh = true;
                }
            }
        }
        if pending_wp_refresh {
            self.refresh_wallpaper_palette(ctx, false);
            theme_updated = true;
        }

        let mut pending_manual_picks: Vec<(PendingImageTarget, PathBuf)> = Vec::new();
        let mut image_picker_closed = false;
        while let Ok((target, picked)) = self.image_pick_rx.try_recv() {
            match target {
                PendingImageTarget::AdaptivePalette => {
                    self.theme_studio_ui.adaptive_browsing = false;
                }
                PendingImageTarget::LauncherBackground => {
                    self.theme_studio_ui.background_image_browsing = false;
                }
            }
            image_picker_closed = true;
            theme_updated = true;
            if let Some(p) = picked {
                pending_manual_picks.push((target, p));
            }
        }
        if image_picker_closed {
            self.restore_window_level_if_idle(ctx);
        }
        for (target, p) in pending_manual_picks {
            let cmd = match target {
                PendingImageTarget::AdaptivePalette => {
                    ThemeStudioCommand::LoadManualWallpaper(p.display().to_string())
                }
                PendingImageTarget::LauncherBackground => {
                    ThemeStudioCommand::SetBackgroundImage(p.display().to_string())
                }
            };
            self.handle_theme_studio_command(ctx, cmd);
        }

        let mut picked_folders = Vec::new();
        let mut folder_picker_closed = false;
        while let Ok((target, opt_path)) = self.folder_pick_rx.try_recv() {
            self.folder_browsing = false;
            folder_picker_closed = true;
            if let Some(path) = opt_path {
                picked_folders.push((target, path));
            }
            ctx.request_repaint();
        }
        if folder_picker_closed {
            self.restore_window_level_if_idle(ctx);
        }
        if !picked_folders.is_empty() {
            let mut added = false;
            let mut added_to_intelli = false;
            let mut added_to_exclusions = false;
            let mut already_present = false;
            let mut invalid = false;
            for (target, path) in picked_folders {
                if !path.is_dir() {
                    invalid = true;
                    continue;
                }
                match target {
                    FolderPickerTarget::IntelliSearch => {
                        if !self.config.intelli.indexed_directories.contains(&path) {
                            self.config.intelli.indexed_directories.push(path);
                            self.config.intelli.enabled = true;
                            added = true;
                            added_to_intelli = true;
                        } else {
                            already_present = true;
                        }
                    }
                    FolderPickerTarget::SearchIndex => {
                        if !self.config.search.indexed_directories.contains(&path) {
                            self.config.search.indexed_directories.push(path);
                            added = true;
                        } else {
                            already_present = true;
                        }
                    }
                    FolderPickerTarget::SearchExclusion => {
                        if !self.config.search.excluded_paths.contains(&path) {
                            self.config.search.excluded_paths.push(path);
                            added = true;
                            added_to_exclusions = true;
                        } else {
                            already_present = true;
                        }
                    }
                }
            }
            if added {
                let _ = self.config.save();
                self.sync_after_settings_edit(ctx);
                self.set_status(if added_to_exclusions {
                    "Added folder exclusion"
                } else if added_to_intelli {
                    "Added folder to Intelli Search"
                } else {
                    "Added folder to search index"
                });
            } else if already_present {
                self.set_status("Folder is already indexed");
            } else if invalid {
                self.set_status("Selected path is not an accessible folder");
            }
        }

        if ai_updated || theme_updated {
            ctx.request_repaint();
        }

        let mut clip_updated = false;
        while let Ok(ev) = self.clipboard_rx.try_recv() {
            clip_updated = true;
            match ev {
                ClipboardEvent::Captured(_) | ClipboardEvent::HistoryChanged => {
                    self.reload_clipboard_entries();
                }
                ClipboardEvent::PasteCompleted { detail, .. } => {
                    self.set_status(detail);
                }
                ClipboardEvent::Error(err) => {
                    self.set_status(format!("Clipboard error: {err}"));
                }
            }
        }
        while let Ok((entry_id, elapsed_ms, res)) = self.ocr_rx.try_recv() {
            clip_updated = true;
            if self.ocr_busy_id == Some(entry_id) {
                self.ocr_busy_id = None;
            }
            match res {
                Ok(text) => {
                    let _ = self.clipboard_store.set_extracted_text(entry_id, &text);
                    self.reload_clipboard_entries();
                    self.ocr_last_elapsed_ms = Some((entry_id, elapsed_ms));
                    if text.trim().is_empty() {
                        self.set_status(format!("OCR complete ({elapsed_ms} ms) — no text found"));
                    } else {
                        self.set_status(format!("Extracted text ({elapsed_ms} ms)"));
                    }
                }
                Err(err) => {
                    self.set_status(format!("OCR failed: {err}"));
                }
            }
        }
        if clip_updated {
            ctx.request_repaint();
        }

        let mut update_events = Vec::new();
        while let Ok(ev) = self.update_rx.try_recv() {
            update_events.push(ev);
        }
        if !update_events.is_empty() {
            for ev in update_events {
                match ev {
                    UpdateEvent::CheckCompleted {
                        manual,
                        checked_at,
                        res,
                    } => {
                        self.update_state.checking = false;
                        self.config.updates.last_update_check = Some(checked_at);
                        match *res {
                            Ok(outcome) => {
                                self.config.updates.last_successful_update_check = Some(checked_at);
                                self.update_state.last_error = None;
                                if let Some(rel) = outcome.latest_release {
                                    self.update_state.latest_release = Some(rel);
                                }
                                let _ = self.config.save();
                                if let Some(notif) = outcome.notification {
                                    let already_shown_session = !manual
                                        && self.update_state.session_notified_version.as_deref()
                                            == Some(notif.available_version.as_str());
                                    if !already_shown_session {
                                        self.update_state.session_notified_version =
                                            Some(notif.available_version.clone());
                                        self.update_state.active_notification = Some(notif.clone());
                                        self.update_state.show_available_modal = !manual;
                                        if self.config.updates.effective_automatic_downloads()
                                            && notif.recommended_asset.is_some()
                                            && matches!(
                                                self.update_state.download_state,
                                                UpdateDownloadState::Idle
                                                    | UpdateDownloadState::Failed(_)
                                            )
                                        {
                                            self.start_update_download(&notif);
                                        }
                                    }
                                } else {
                                    self.update_state.active_notification = None;
                                    if manual {
                                        self.set_status("AQIRO is up to date");
                                    }
                                }
                            }
                            Err(err) => {
                                let _ = self.config.save();
                                self.update_state.last_error = Some(err.clone());
                                if manual {
                                    self.set_status(format!("Update check failed: {err}"));
                                }
                            }
                        }
                    }
                    UpdateEvent::DownloadProgress { version, progress } => {
                        self.update_state.download_state = UpdateDownloadState::Downloading {
                            version,
                            downloaded_bytes: progress.downloaded_bytes,
                            total_bytes: progress.total_bytes,
                        };
                    }
                    UpdateEvent::DownloadFinished { version, res } => {
                        self.update_download_cancel = None;
                        match res {
                            Ok(dl) => {
                                self.update_state.download_state =
                                    UpdateDownloadState::ReadyToInstall {
                                        version: version.clone(),
                                        installer_path: dl.path,
                                        sha256: dl.sha256,
                                    };
                                self.set_status(format!(
                                    "AQIRO v{version} installer downloaded and checksum verified"
                                ));
                            }
                            Err(err) => {
                                self.update_state.download_state =
                                    UpdateDownloadState::Failed(err.clone());
                                self.set_status(format!("Update download failed: {err}"));
                            }
                        }
                    }
                }
            }
            ctx.request_repaint();
        }

        while let Ok(cmd) = self.ipc_rx.try_recv() {
            match cmd {
                IpcCommand::Toggle => self.toggle_visible(ctx),
                IpcCommand::Show => self.set_visible(ctx, true),
                IpcCommand::OpenSettings => {
                    self.screen = ActiveScreen::Settings;
                    self.set_visible(ctx, true);
                }
                IpcCommand::Quit => {
                    tracing::info!("received IPC quit command; shutting down cleanly");
                    let _ = self.config.save();
                    self.file_watcher = None;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }

        while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
            if ev.state == HotKeyState::Pressed && self.hotkey_handle.hotkey_id() == Some(ev.id) {
                self.toggle_visible(ctx);
            }
        }

        if self.hotkey_handle.try_recv_portal_toggle() {
            self.toggle_visible(ctx);
        }

        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if self.tray_toggle_id.as_ref() == Some(&ev.id) {
                self.toggle_visible(ctx);
            } else if self.tray_settings_id.as_ref() == Some(&ev.id) {
                self.screen = ActiveScreen::Settings;
                self.set_visible(ctx, true);
            } else if self.tray_quit_id.as_ref() == Some(&ev.id) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn execute_or_confirm(
        &mut self,
        ctx: &egui::Context,
        result: SearchResult,
        action: ResultAction,
    ) {
        if action.requires_confirmation {
            self.pending_confirm = Some(PendingConfirmation { result, action });
            return;
        }
        self.run_confirmed_action(ctx, &result, &action);
    }

    fn run_confirmed_action(
        &mut self,
        ctx: &egui::Context,
        result: &SearchResult,
        action: &ResultAction,
    ) {
        if let ActionKind::CopyText { text } = &action.kind {
            ctx.copy_text(text.clone());
        }
        match execute_action(&action.kind) {
            Ok(_) => {
                if let ActionKind::DeletePath { path } = &action.kind {
                    self.file_index.remove_path(path);
                    self.dispatch_search();
                    self.set_status("Moved item to trash");
                } else if matches!(action.kind, ActionKind::CopyText { .. }) {
                    self.set_status("Copied to clipboard");
                } else {
                    if self.config.behavior.track_usage_history {
                        let _ = self
                            .usage_store
                            .record_activation(&result.provider_id, &result.result_id);
                        let _ = self.usage_store.record_query(&self.query);
                    }
                    if self.config.behavior.hide_on_launch {
                        self.set_visible(ctx, false);
                    }
                }
            }
            Err(err) => {
                tracing::error!(?err, "action execution failed");
                self.set_status(format!("Action error: {err}"));
            }
        }
    }

    fn sync_after_settings_edit(&mut self, _ctx: &egui::Context) {
        let cur_snapshot = (
            self.config.search.indexed_directories.clone(),
            self.config.search.excluded_directories.clone(),
            self.config.search.excluded_paths.clone(),
            self.config.search.max_index_depth,
            self.config.search.enable_file_provider,
        );
        if cur_snapshot != self.applied_index_snapshot {
            self.applied_index_snapshot = cur_snapshot;
            if self.config.search.enable_file_provider {
                self.file_index.spawn_rebuild(self.config.search.clone());
                let watch_cfg = self.watch_search_config();
                if let Some(w) = &self.file_watcher {
                    w.reconfigure(&watch_cfg);
                } else {
                    self.file_watcher = LiveFileWatcher::start_with_intelli(
                        self.file_index.clone(),
                        watch_cfg,
                        Some(self.intelli_worker.clone()),
                    );
                }
            } else {
                self.file_watcher = None;
            }
            self.intelli_worker
                .update_config(self.config.search.clone(), self.config.intelli.clone());
        }
        if self.config.intelli != self.applied_intelli_config {
            self.applied_intelli_config = self.config.intelli.clone();
            if self.config.search.enable_file_provider {
                let watch_cfg = self.watch_search_config();
                if let Some(w) = &self.file_watcher {
                    w.reconfigure(&watch_cfg);
                }
            }
            self.intelli_worker
                .update_config(self.config.search.clone(), self.config.intelli.clone());
        }
        if self.config.search.enable_app_provider && self.app_provider.count() == 0 {
            self.app_provider.spawn_refresh();
        }
        if self.config.default_search_mode != self.applied_default_mode {
            self.applied_default_mode = self.config.default_search_mode;
            self.active_mode = self.config.default_search_mode;
        }
        if self.config.ai.web_grounding.enabled_by_default != self.applied_web_grounding_default {
            self.applied_web_grounding_default = self.config.ai.web_grounding.enabled_by_default;
            self.ai_web_search = self.config.ai.web_grounding.enabled_by_default;
        }
        self.clipboard_service.update_config(
            self.config.clipboard.enabled,
            self.config.clipboard.capture_images,
            self.config.clipboard.max_history_items,
        );
        self.active_engine = self.config.web_search.default_engine;
        if self.active_mode == SearchMode::Default {
            self.dispatch_search();
        }
    }

    fn reload_clipboard_entries(&mut self) {
        if let Ok(entries) = self
            .clipboard_store
            .list_recent(self.config.clipboard.max_history_items)
        {
            self.clipboard_entries = entries;
        }
    }

    fn paste_clipboard_entry(&mut self, ctx: &egui::Context, id: i64) {
        let Some(entry) = self.clipboard_entries.iter().find(|e| e.id == id).cloned() else {
            return;
        };
        let _ = self.clipboard_store.mark_used(id);
        self.reload_clipboard_entries();
        let auto_paste = self.config.clipboard.auto_paste_on_select;
        if auto_paste {
            self.set_visible(ctx, false);
        }
        match entry.kind {
            ClipboardEntryKind::Text => {
                if let Some(txt) = entry.text_content {
                    self.clipboard_service
                        .paste_text_to_active_input(txt, auto_paste);
                }
            }
            ClipboardEntryKind::Image => {
                if let Some(path) = entry.image_path {
                    self.clipboard_service
                        .paste_image_to_active_input(path, auto_paste);
                }
            }
        }
    }

    fn paste_text_to_active(&mut self, ctx: &egui::Context, text: String) {
        let auto_paste = self.config.clipboard.auto_paste_on_select;
        if auto_paste {
            self.set_visible(ctx, false);
        }
        self.clipboard_service
            .paste_text_to_active_input(text, auto_paste);
    }

    fn start_ocr_extraction(&mut self, id: i64) {
        let Some(entry) = self.clipboard_entries.iter().find(|e| e.id == id).cloned() else {
            return;
        };
        if entry.kind != ClipboardEntryKind::Image {
            return;
        }
        let Some(path) = entry.image_path else {
            self.set_status("Screenshot file missing on disk");
            return;
        };
        self.ocr_busy_id = Some(id);
        let tx = self.ocr_tx.clone();
        let _ = std::thread::Builder::new()
            .name("aqiro-ocr-extract".to_string())
            .spawn(move || {
                let res = OcrService::extract_text_from_path(&path);
                let elapsed = res.as_ref().map(|o| o.elapsed_ms).unwrap_or(0);
                let payload = res.map(|o| o.text);
                let _ = tx.send((id, elapsed, payload));
            });
    }
}

impl eframe::App for LauncherApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Color32::TRANSPARENT.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll_background_events(ctx);

        // Support dragging a wallpaper image onto Settings -> Appearance
        if self.screen == ActiveScreen::Settings && self.settings_tab == SettingsTab::Appearance {
            let dropped_img = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path())
                    .find(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.to_ascii_lowercase())
                            .is_some_and(|e| {
                                matches!(e.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp")
                            })
                    })
                    .map(|p| p.to_path_buf())
            });
            if let Some(img_path) = dropped_img {
                self.handle_theme_studio_command(
                    ctx,
                    ThemeStudioCommand::LoadManualWallpaper(img_path.display().to_string()),
                );
            }
        }

        // Wake up periodically for hotkey/tray/IPC events even while window is hidden;
        // stream AI responses or animate theme transitions smoothly at ~60Hz while active.
        if self.is_visible
            && (self.ai_state.is_streaming()
                || self.ai_state.models_loading
                || self.theme_anim_active
                || self.ocr_busy_id.is_some()
                || self.update_state.checking
                || matches!(
                    self.update_state.download_state,
                    UpdateDownloadState::Downloading { .. }
                ))
        {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        if let Some(deadline) = self.debounce_deadline
            && Instant::now() >= deadline
        {
            self.debounce_deadline = None;
            self.dispatch_search();
        }

        if let Some((_, until)) = &self.status_banner
            && Instant::now() >= *until
        {
            self.status_banner = None;
        }

        let eff = self.effective_appearance_config();
        let resolved_key = format!(
            "{}:{:?}:{}",
            eff.active_theme_id,
            eff.theme,
            self.theme_studio_ui
                .preview_theme_id
                .as_deref()
                .unwrap_or("")
        );
        let palette = self.build_current_palette(ctx);
        if self.last_theme_dark != Some(palette.is_dark)
            || self.last_resolved_theme_key.as_deref() != Some(resolved_key.as_str())
            || !self.effects_applied
        {
            palette.apply_to_ctx(ctx);
            self.last_theme_dark = Some(palette.is_dark);
            self.last_resolved_theme_key = Some(resolved_key);
            if let Ok(wh) = frame.window_handle() {
                apply_native_window_effects(wh.as_raw(), &self.config.appearance, palette.is_dark);
                self.effects_applied = true;
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.is_visible {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |_| {});
            return;
        }
        let ctx = ui.ctx().clone();
        let system_is_dark = ctx.system_theme() == Some(egui::Theme::Dark);
        let palette = self.build_current_palette(&ctx);

        // Escape handling
        let esc_pressed = ctx.input(|i| i.key_pressed(Key::Escape));
        if esc_pressed {
            if self.pending_confirm.is_some() {
                self.pending_confirm = None;
            } else if self.screen == ActiveScreen::Onboarding {
                if self.onboarding_state.capturing_target.is_some() {
                    self.onboarding_state.capturing_target = None;
                } else if self.onboarding_state.explore_open {
                    self.onboarding_state.explore_open = false;
                } else if self.quit_on_escape {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else {
                    self.set_visible(&ctx, false);
                }
            } else if self.screen == ActiveScreen::Settings {
                if self.capturing_settings_shortcut.is_some() {
                    self.capturing_settings_shortcut = None;
                } else {
                    self.sync_after_settings_edit(&ctx);
                    let _ = self.config.save();
                    self.effects_applied = false;
                    self.screen = ActiveScreen::Launcher;
                    self.request_focus_input = true;
                }
            } else if self.config.behavior.hide_on_escape {
                if self.quit_on_escape {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else {
                    self.set_visible(&ctx, false);
                }
            }
        }

        // Keep window dimensions synced with layout config and remember position
        let target_size = if self.screen == ActiveScreen::Onboarding {
            Vec2::new(ONBOARDING_WINDOW_WIDTH, ONBOARDING_WINDOW_HEIGHT)
        } else {
            let mut h = self.config.layout.window_height;
            if self.screen == ActiveScreen::Launcher
                && self.active_mode == SearchMode::Ai
                && (!self.ai_state.turns.is_empty() || self.ai_state.is_streaming())
            {
                h = h.max(660.0);
            }
            Vec2::new(self.config.layout.window_width, h)
        };
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(target_size));
        if self.screen != ActiveScreen::Onboarding
            && let Some(outer) = ctx.input(|i| i.viewport().outer_rect)
        {
            self.config.layout.remembered_x = Some(outer.min.x);
            self.config.layout.remembered_y = Some(outer.min.y);
        }

        let shadow = Shadow::NONE;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.canvas)
                    .stroke(palette.hairline_stroke())
                    .corner_radius(palette.panel_radius)
                    .shadow(shadow)
                    .inner_margin(Margin::ZERO),
            )
            .show(ui, |ui| {
                // Allow dragging from top margin
                let drag_rect = egui::Rect::from_min_size(
                    ui.max_rect().min,
                    Vec2::new(ui.max_rect().width(), 10.0),
                );
                if ui
                    .interact(drag_rect, egui::Id::unique("drag_bar"), egui::Sense::drag())
                    .dragged()
                {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }

                match self.screen {
                    ActiveScreen::Onboarding => {
                        let reduced_motion = self.is_reduced_motion();
                        let hotkey_detail = self.hotkey_detail();
                        let cmds = render_onboarding_view(
                            ui,
                            &palette,
                            &mut self.config,
                            &mut self.onboarding_state,
                            &mut self.brand_assets,
                            reduced_motion,
                            &hotkey_detail,
                            &mut self.secrets_ui,
                            &self.ai_state,
                            &self.theme_manager.registry,
                            system_is_dark,
                        );
                        for cmd in cmds {
                            match cmd {
                                OnboardingCommand::StepChanged(step) => {
                                    self.config.onboarding.last_completed_step = step.index();
                                    let _ = self.config.save();
                                    if step == OnboardingStep::AiSetup {
                                        let p = self.config.ai.provider;
                                        self.ensure_models_loaded(p, false);
                                    }
                                }
                                OnboardingCommand::SetStartupEnabled(enabled) => {
                                    let feedback = self.apply_startup_registration(enabled);
                                    self.onboarding_state.startup_feedback = Some(feedback);
                                }
                                OnboardingCommand::ApplyHotkey(spec) => {
                                    let feedback = self.apply_hotkey_setting(&spec);
                                    self.onboarding_state.shortcut_feedback = Some(feedback);
                                }
                                OnboardingCommand::ApplyIntelliShortcut(spec) => {
                                    let feedback = self.apply_intelli_shortcut(&spec);
                                    self.onboarding_state.mode_shortcut_feedback = Some(feedback);
                                }
                                OnboardingCommand::RestoreDefaultHotkey => {
                                    let feedback = self.apply_hotkey_setting("Alt+Space");
                                    self.onboarding_state.shortcut_feedback = Some(feedback);
                                }
                                OnboardingCommand::ApplyModeShortcuts {
                                    next_mode,
                                    prev_mode,
                                } => {
                                    let feedback =
                                        self.apply_mode_shortcuts(&next_mode, &prev_mode);
                                    self.onboarding_state.mode_shortcut_feedback = Some(feedback);
                                }
                                OnboardingCommand::RestoreDefaultModeShortcuts => {
                                    let intelli_feedback =
                                        self.apply_intelli_shortcut("Ctrl+Shift+I");
                                    let feedback =
                                        self.apply_mode_shortcuts("Alt+Right", "Alt+Left");
                                    let feedback = if feedback.0 && !intelli_feedback.0 {
                                        intelli_feedback
                                    } else if feedback.0 {
                                        (true, "Restored default mode and Intelli shortcuts.".to_string())
                                    } else {
                                        feedback
                                    };
                                    self.onboarding_state.mode_shortcut_feedback = Some(feedback);
                                }
                                OnboardingCommand::SaveGroqKey(val) => {
                                    let _ = self.save_secret_from_ui(SecretId::GroqApiKey, val);
                                }
                                OnboardingCommand::TestGroqConnection => {
                                    self.start_connection_test(ConnTestTarget::Groq);
                                }
                                OnboardingCommand::SwitchAiProvider(kind) => {
                                    self.config.ai.provider = kind;
                                    let _ = self.config.save();
                                    self.ensure_models_loaded(kind, false);
                                }
                                OnboardingCommand::TestOllamaConnection => {
                                    self.start_connection_test(ConnTestTarget::Ollama);
                                }
                                OnboardingCommand::RefreshAiModels(kind) => {
                                    self.ensure_models_loaded(kind, true);
                                }
                                OnboardingCommand::SaveSerpApiKey(val) => {
                                    let _ = self.save_secret_from_ui(SecretId::SerpApiKey, val);
                                }
                                OnboardingCommand::TestSerpApiConnection => {
                                    self.start_connection_test(ConnTestTarget::SerpApi);
                                }
                                OnboardingCommand::OpenUrl(url) => {
                                    self.open_external_url(&ctx, url);
                                }
                                OnboardingCommand::BrowseIntelliFolder => {
                                    self.spawn_folder_picker(&ctx, FolderPickerTarget::IntelliSearch);
                                }
                                OnboardingCommand::BrowseSearchFolder => {
                                    self.spawn_folder_picker(&ctx, FolderPickerTarget::SearchIndex);
                                }
                                OnboardingCommand::BrowseExcludeFolder => {
                                    self.spawn_folder_picker(&ctx, FolderPickerTarget::SearchExclusion);
                                }
                                OnboardingCommand::SelectTheme(id) => {
                                    self.handle_theme_studio_command(
                                        &ctx,
                                        ThemeStudioCommand::ApplyTheme(id),
                                    );
                                }
                                OnboardingCommand::PreviewTheme(opt) => {
                                    self.handle_theme_studio_command(
                                        &ctx,
                                        ThemeStudioCommand::PreviewTheme(opt),
                                    );
                                }
                                OnboardingCommand::ToggleAdaptive(enabled) => {
                                    self.config.appearance.adaptive.enabled = enabled;
                                    self.handle_theme_studio_command(
                                        &ctx,
                                        ThemeStudioCommand::AdaptiveConfigChanged,
                                    );
                                }
                                OnboardingCommand::ThemeChanged => {
                                    self.theme_manager.invalidate_derived_cache();
                                    self.effects_applied = false;
                                    let _ = self.config.save();
                                }
                                OnboardingCommand::SaveProgress => {
                                    let _ = self.config.save();
                                }
                                OnboardingCommand::CompleteOnboarding => {
                                    self.theme_studio_ui.preview_theme_id = None;
                                    self.onboarding_state.preview_theme_id = None;
                                    self.finish_onboarding(&ctx);
                                }
                            }
                        }
                    }
                    ActiveScreen::Launcher => {
                        let stats = self.file_index.stats();
                        let hotkey_badge = self.hotkey_summary();
                        let banner = self.status_banner.as_ref().map(|(s, _)| s.as_str());
                        let reduced_motion = self.is_reduced_motion();
                        let active_model = self.current_ai_model().map(str::to_string);
                        let theme_def_pattern = self
                            .theme_manager
                            .active_definition(&self.config.appearance)
                            .default_pattern;
                        let intelli_stats = if self.config.intelli.enabled {
                            Some(self.intelli_worker.stats_snapshot())
                        } else {
                            None
                        };
                        let mut view_state = LauncherViewState {
                            active_mode: self.active_mode,
                            active_engine: self.active_engine,
                            web_search_cfg: &self.config.web_search,
                            ai_provider: self.config.ai.provider,
                            active_ai_model: active_model.as_deref(),
                            ai_web_search: self.ai_web_search,
                            show_ai_citations: self.config.ai.web_grounding.show_citations,
                            groq_key_configured: self.secrets_ui.groq_key_present,
                            serpapi_key_configured: self.secrets_ui.serpapi_key_present,
                            ai_state: &self.ai_state,
                            next_mode_shortcut: &self.config.hotkeys.next_mode,
                            prev_mode_shortcut: &self.config.hotkeys.prev_mode,
                            intelli_shortcut: &self.config.hotkeys.toggle_intelli,
                            reduced_motion,
                            pattern_cfg: &self.config.appearance.pattern,
                            theme_default_pattern: theme_def_pattern,

                            query: &mut self.query,
                            active_tab: self.active_tab,
                            results: &self.results,
                            selected_index: &mut self.selected_index,
                            show_actions_drawer: &mut self.show_actions_drawer,
                            show_preview_pane: self.config.layout.show_preview_pane,
                            show_category_tabs: self.config.layout.show_category_tabs,
                            density: self.config.layout.density,
                            row_height: self.config.layout.row_height,
                            icon_size: self.config.appearance.icon_size,
                            last_elapsed_ms: self.last_elapsed_ms,
                            is_indexing: stats.is_indexing,
                            is_watching: stats.is_watching,
                            indexed_files_count: stats.total_entries,
                            discovered_apps_count: self.app_provider.count(),
                            hotkey_badge: &hotkey_badge,
                            status_banner: banner,
                            request_focus_input: &mut self.request_focus_input,
                            intelli_search_enabled: self.config.intelli.enabled,
                            intelli_stats: intelli_stats.as_ref(),
                            show_intelli_progress_details: self.show_intelli_progress_details,
                            intelli_progress_details: self.intelli_progress_details.as_ref(),
                            intelli_progress_tab: self.intelli_progress_tab,
                            intelli_progress_sort_by_extension: self.intelli_progress_sort_by_extension,
                            preview_cache_path: &mut self.preview_cache_path,
                            preview_cache_text: &mut self.preview_cache_text,
                            preview_cache_image: &mut self.preview_cache_image,
                            app_icons: &self.app_icons,
                            brand_assets: &mut self.brand_assets,
                            clipboard: ClipboardUiState {
                                entries: &self.clipboard_entries,
                                filter: &mut self.clipboard_filter,
                                selected_index: &mut self.clipboard_selected_index,
                                ocr_busy_id: self.ocr_busy_id,
                                ocr_last_elapsed_ms: self.ocr_last_elapsed_ms,
                                thumbnails: &mut self.clipboard_thumbnails,
                            },
                            update_state: &self.update_state,
                            background_image: self
                                .background_wallpaper
                                .as_ref()
                                .map(|(_, tex)| tex),
                            background_image_opacity: self
                                .config
                                .appearance
                                .background_image_opacity,
                        };

                        let cmds = render_launcher_view(ui, &palette, &mut view_state);
                        for cmd in cmds {
                            match cmd {
                                LauncherUiCommand::QueryChanged => {
                                    if self.active_mode == SearchMode::Default {
                                        let delay = self.config.behavior.search_debounce_ms;
                                        if delay == 0 {
                                            self.dispatch_search();
                                        } else {
                                            self.debounce_deadline =
                                                Some(Instant::now() + Duration::from_millis(delay));
                                        }
                                    }
                                }
                                LauncherUiCommand::CategorySelected(cat) => {
                                    self.active_tab = cat;
                                    self.selected_index = 0;
                                    self.dispatch_search();
                                }
                                LauncherUiCommand::ModeSelected(next_mode) => {
                                    self.active_mode = next_mode;
                                    self.show_actions_drawer = false;
                                    self.request_focus_input = true;
                                    match next_mode {
                                        SearchMode::Default => self.dispatch_search(),
                                        SearchMode::SearchEngine => {}
                                        SearchMode::Ai => {
                                            let p = self.config.ai.provider;
                                            self.ensure_models_loaded(p, false);
                                        }
                                        SearchMode::Clipboard => {
                                            self.clipboard_service.poll_now();
                                            self.reload_clipboard_entries();
                                        }
                                    }
                                }
                                LauncherUiCommand::EngineSelected(engine) => {
                                    self.active_engine = engine;
                                    self.config.web_search.set_default_engine(engine);
                                    let _ = self.config.save();
                                    self.request_focus_input = true;
                                }
                                LauncherUiCommand::SubmitWebSearch { engine, query } => {
                                    let provider = provider_for_engine(engine);
                                    match provider.build_url(&query) {
                                        Some(url) => self.open_external_url(&ctx, url),
                                        None => {
                                            self.set_status("Enter a search query first.");
                                        }
                                    }
                                }
                                LauncherUiCommand::AiProviderModelSelected(model_id) => {
                                    self.config.ai.set_active_model(Some(model_id));
                                    let _ = self.config.save();
                                    self.request_focus_input = true;
                                }
                                LauncherUiCommand::ToggleAiWebSearch(enabled) => {
                                    self.ai_web_search = enabled;
                                    self.request_focus_input = true;
                                }
                                LauncherUiCommand::ToggleIntelliSearch(enabled) => {
                                    self.config.intelli.enabled = enabled;
                                    if !enabled {
                                        self.show_intelli_progress_details = false;
                                        self.intelli_progress_details = None;
                                    }
                                    self.applied_intelli_config = self.config.intelli.clone();
                                    let _ = self.config.save();
                                    self.selected_index = 0;
                                    self.request_focus_input = true;
                                    if enabled {
                                        if self.config.intelli.indexed_directories.is_empty() {
                                            self.set_status(
                                                "Select Intelli folders in Settings -> Search",
                                            );
                                        } else if self.config.intelli.background_indexing_enabled {
                                            let snap = self.intelli_worker.stats_snapshot();
                                            if snap.total_indexed_documents == 0 && !snap.is_paused
                                            {
                                                self.intelli_worker.request_scan();
                                            }
                                        }
                                    }
                                    self.dispatch_search();
                                }
                                LauncherUiCommand::ToggleIntelliProgressDetails => {
                                    self.show_intelli_progress_details =
                                        !self.show_intelli_progress_details;
                                    if self.show_intelli_progress_details {
                                        self.intelli_progress_page = 0;
                                        self.intelli_progress_tab = 0;
                                        self.refresh_intelli_progress_details();
                                    }
                                }
                                LauncherUiCommand::RefreshIntelliProgressDetails => {
                                    self.refresh_intelli_progress_details();
                                }
                                LauncherUiCommand::IntelliPendingPage(page) => {
                                    self.intelli_progress_page = page;
                                    self.refresh_intelli_progress_details();
                                }
                                LauncherUiCommand::IntelliProgressTab(tab) => {
                                    self.intelli_progress_tab = tab.min(2);
                                }
                                LauncherUiCommand::ToggleIntelliProgressSort => {
                                    self.intelli_progress_sort_by_extension =
                                        !self.intelli_progress_sort_by_extension;
                                    self.refresh_intelli_progress_details();
                                }
                                LauncherUiCommand::RetryIntelliWorker => {
                                    self.intelli_worker.retry_worker();
                                    self.set_status("Restarting IntelliSearch worker...");
                                }
                                LauncherUiCommand::RefreshAiModels => {
                                    let p = self.config.ai.provider;
                                    self.ensure_models_loaded(p, true);
                                    self.request_focus_input = true;
                                }
                                LauncherUiCommand::SubmitAiPrompt { prompt, web_search } => {
                                    self.submit_ai_prompt(prompt, web_search);
                                    self.query.clear();
                                    self.request_focus_input = true;
                                }
                                LauncherUiCommand::StopAiGeneration => {
                                    self.stop_ai_generation();
                                    self.set_status("Stopped AI response");
                                }
                                LauncherUiCommand::RegenerateAi => {
                                    if let Some(last) = self.ai_state.turns.pop() {
                                        let prompt = last.question;
                                        let web = self.ai_web_search;
                                        self.submit_ai_prompt(prompt, web);
                                    }
                                }
                                LauncherUiCommand::ClearAiConversation => {
                                    self.stop_ai_generation();
                                    self.ai_state.turns.clear();
                                    self.request_focus_input = true;
                                    self.set_status("Cleared AI session");
                                }
                                LauncherUiCommand::ClipboardFilterSelected(filter) => {
                                    self.clipboard_filter = filter;
                                    self.clipboard_selected_index = 0;
                                    self.request_focus_input = true;
                                }
                                LauncherUiCommand::ClipboardPasteItem(id) => {
                                    self.paste_clipboard_entry(&ctx, id);
                                }
                                LauncherUiCommand::ClipboardPasteText(text) => {
                                    self.paste_text_to_active(&ctx, text);
                                }
                                LauncherUiCommand::ClipboardExtractText(id) => {
                                    self.start_ocr_extraction(id);
                                }
                                LauncherUiCommand::ClipboardTogglePin(id) => {
                                    if let Some(cur) =
                                        self.clipboard_entries.iter().find(|e| e.id == id)
                                    {
                                        let next_pin = !cur.pinned;
                                        let _ = self.clipboard_store.set_pinned(id, next_pin);
                                        self.reload_clipboard_entries();
                                        self.set_status(if next_pin {
                                            "Pinned clipboard item"
                                        } else {
                                            "Unpinned clipboard item"
                                        });
                                    }
                                }
                                LauncherUiCommand::ClipboardDeleteItem(id) => {
                                    let _ = self.clipboard_store.delete(id);
                                    self.clipboard_thumbnails.remove(&id);
                                    self.reload_clipboard_entries();
                                    self.set_status("Removed clipboard item");
                                }
                                LauncherUiCommand::ClipboardClearUnpinned => {
                                    let _ = self.clipboard_store.clear_unpinned();
                                    self.clipboard_thumbnails.clear();
                                    self.clipboard_selected_index = 0;
                                    self.reload_clipboard_entries();
                                    self.set_status("Cleared unpinned clipboard history");
                                }
                                LauncherUiCommand::ClipboardAskAi(text) => {
                                    self.active_mode = SearchMode::Ai;
                                    self.query = text;
                                    self.request_focus_input = true;
                                    let p = self.config.ai.provider;
                                    self.ensure_models_loaded(p, false);
                                }
                                LauncherUiCommand::CopyText(text) => {
                                    ctx.copy_text(text.clone());
                                    self.clipboard_service.set_text_only(text);
                                    self.set_status("Copied to clipboard");
                                }
                                LauncherUiCommand::OpenUrl(url) => {
                                    self.open_external_url(&ctx, url);
                                }
                                LauncherUiCommand::TriggerAction { result, action } => {
                                    self.execute_or_confirm(&ctx, *result, *action);
                                }
                                LauncherUiCommand::OpenSettings => {
                                    self.screen = ActiveScreen::Settings;
                                }
                                LauncherUiCommand::OpenSettingsTab(tab) => {
                                    self.settings_tab = tab;
                                    self.screen = ActiveScreen::Settings;
                                    if tab == SettingsTab::Ai {
                                        let p = self.config.ai.provider;
                                        self.ensure_models_loaded(p, false);
                                    }
                                }
                                LauncherUiCommand::RebuildIndex => {
                                    self.app_provider.spawn_refresh();
                                    self.file_index.spawn_rebuild(self.config.search.clone());
                                    self.set_status("Rebuilding index in background...");
                                }
                                LauncherUiCommand::ClearQuery => {
                                    self.query.clear();
                                    self.selected_index = 0;
                                    self.request_focus_input = true;
                                    if self.active_mode == SearchMode::Default {
                                        self.dispatch_search();
                                    }
                                }
                                LauncherUiCommand::CloseRequested => {
                                    if self.quit_on_escape {
                                        ctx.send_viewport_cmd(ViewportCommand::Close);
                                    } else {
                                        self.set_visible(&ctx, false);
                                    }
                                }
                                LauncherUiCommand::UpdateAction(act) => {
                                    self.handle_update_action(&ctx, act);
                                }
                            }
                        }
                    }
                    ActiveScreen::Settings => {
                        if self.settings_tab == SettingsTab::Ai && !self.ai_tab_autoloaded {
                            self.ai_tab_autoloaded = true;
                            if self.secrets_ui.groq_key_present
                                && self.ai_state.groq_models.is_empty()
                            {
                                self.ensure_models_loaded(AiProviderKind::Groq, false);
                            }
                            if self.config.ai.provider == AiProviderKind::Ollama
                                && self.ai_state.ollama_models.is_empty()
                            {
                                self.ensure_models_loaded(AiProviderKind::Ollama, false);
                            }
                        }
                        let stats = self.file_index.stats();
                        let intelli_stats = self.intelli_worker.stats_snapshot();
                        let intelli_models_available = self.intelli_worker.models_available();
                        let detail = self.hotkey_detail();
                        let mut settings_state = SettingsViewState {
                            config: &mut self.config,
                            tab: &mut self.settings_tab,
                            new_dir_input: &mut self.new_dir_input,
                            new_excl_input: &mut self.new_excl_input,
                            new_intelli_dir_input: &mut self.new_intelli_dir_input,
                            new_intelli_ext_input: &mut self.new_intelli_ext_input,
                            confirm_rebuild_intelli: &mut self.confirm_rebuild_intelli,
                            index_stats: &stats,
                            intelli_stats: Some(&intelli_stats),
                            intelli_models_available,
                            apps_count: self.app_provider.count(),
                            hotkey_status: &detail,
                            mode_shortcut_status: self.mode_shortcut_status.as_ref(),
                            capturing_shortcut: &mut self.capturing_settings_shortcut,
                            startup_status: self.startup_status_msg.as_deref(),
                            secrets_ui: &mut self.secrets_ui,
                            ai_state: &self.ai_state,
                            brand_assets: &mut self.brand_assets,
                            theme_registry: &self.theme_manager.registry,
                            theme_studio: &mut self.theme_studio_ui,
                            system_is_dark,
                            update_state: &self.update_state,
                        };
                        let cmds = render_settings_view(ui, &palette, &mut settings_state);
                        for cmd in cmds {
                            match cmd {
                                SettingsCommand::Close => {
                                    self.capturing_settings_shortcut = None;
                                    self.sync_after_settings_edit(&ctx);
                                    self.screen = ActiveScreen::Launcher;
                                    self.request_focus_input = true;
                                }
                                SettingsCommand::SaveConfig => {
                                    self.sync_after_settings_edit(&ctx);
                                    if let Err(err) = self.config.save() {
                                        self.set_status(format!("Failed to save config: {err}"));
                                    } else {
                                        self.effects_applied = false;
                                        self.set_status("Settings saved");
                                    }
                                }
                                SettingsCommand::ResetDefaults => {
                                    self.config = AppConfig::default();
                                    self.config.onboarding.onboarding_completed = true;
                                    self.active_mode = self.config.default_search_mode;
                                    self.active_engine = self.config.web_search.default_engine;
                                    self.ai_web_search =
                                        self.config.ai.web_grounding.enabled_by_default;
                                    self.applied_default_mode = self.config.default_search_mode;
                                    self.applied_web_grounding_default =
                                        self.config.ai.web_grounding.enabled_by_default;
                                    self.active_extracted_palette = None;
                                    self.theme_studio_ui.pending_snapshot = None;
                                    self.theme_studio_ui.preview_theme_id = None;
                                    self.theme_studio_ui.manual_image_input.clear();
                                    self.theme_studio_ui.adaptive_status.clear();
                                    self.theme_manager.invalidate_derived_cache();
                                    self.sync_wallpaper_watcher(&ctx);
                                    let _ = self.apply_hotkey_setting("Alt+Space");
                                    let _ = self.apply_mode_shortcuts("Alt+Right", "Alt+Left");
                                    let _ = set_launch_at_login(false);
                                    self.startup_status_msg = None;
                                    self.mode_shortcut_status = None;
                                    self.sync_after_settings_edit(&ctx);
                                    let _ = self.config.save();
                                    self.effects_applied = false;
                                    self.set_status("Restored default settings");
                                }
                                SettingsCommand::RebuildIndex => {
                                    self.app_provider.spawn_refresh();
                                    self.file_index.spawn_rebuild(self.config.search.clone());
                                    let watch_cfg = self.watch_search_config();
                                    if let Some(w) = &self.file_watcher {
                                        w.reconfigure(&watch_cfg);
                                    } else {
                                        self.file_watcher = LiveFileWatcher::start_with_intelli(
                                            self.file_index.clone(),
                                            watch_cfg,
                                            Some(self.intelli_worker.clone()),
                                        );
                                    }
                                }
                                SettingsCommand::ApplyHotkey(spec) => {
                                    let res = self.apply_hotkey_setting(&spec);
                                    self.mode_shortcut_status = Some(res.clone());
                                    self.set_status(res.1);
                                }
                                SettingsCommand::ApplyIntelliShortcut(spec) => {
                                    let res = self.apply_intelli_shortcut(&spec);
                                    self.mode_shortcut_status = Some(res.clone());
                                    self.set_status(res.1);
                                }
                                SettingsCommand::ApplyModeShortcuts {
                                    next_mode,
                                    prev_mode,
                                } => {
                                    let res = self.apply_mode_shortcuts(&next_mode, &prev_mode);
                                    self.mode_shortcut_status = Some(res.clone());
                                    self.set_status(res.1);
                                }
                                SettingsCommand::RestoreDefaultShortcuts => {
                                    self.config.hotkeys.toggle_intelli = "Ctrl+Shift+I".to_string();
                                    let _ = self.config.save();
                                    let hk_res = self.apply_hotkey_setting("Alt+Space");
                                    let mode_res = self.apply_mode_shortcuts("Alt+Right", "Alt+Left");
                                    let intelli_res = self.apply_intelli_shortcut("Ctrl+Shift+I");
                                    let combined = if hk_res.0 && mode_res.0 && intelli_res.0 {
                                        (
                                            true,
                                            "Restored default shortcuts (Alt+Space, Alt+Left, Alt+Right, Ctrl+Shift+I)."
                                                .to_string(),
                                        )
                                    } else if !hk_res.0 {
                                        hk_res
                                    } else if !mode_res.0 {
                                        mode_res
                                    } else {
                                        intelli_res
                                    };
                                    self.mode_shortcut_status = Some(combined.clone());
                                    self.set_status(combined.1);
                                }
                                SettingsCommand::InstallDesktopShortcut => {
                                    match install_desktop_shortcut_binding(
                                        &self.config.hotkeys.toggle_launcher,
                                    ) {
                                        Ok(msg) => self.set_status(msg),
                                        Err(err) => {
                                            self.set_status(format!("Shortcut error: {err}"))
                                        }
                                    }
                                }
                                SettingsCommand::SetStartupEnabled(enabled) => {
                                    let (_ok, msg) = self.apply_startup_registration(enabled);
                                    self.set_status(msg);
                                }
                                SettingsCommand::ReopenOnboarding => {
                                    self.config.onboarding.last_completed_step = 0;
                                    self.onboarding_state =
                                        OnboardingState::from_config(&self.config);
                                    self.screen = ActiveScreen::Onboarding;
                                    let _ = self.config.save();
                                }
                                SettingsCommand::OpenLogsDir => {
                                    let logs_dir = AppConfig::logs_dir();
                                    let _ = std::fs::create_dir_all(&logs_dir);
                                    if let Err(err) =
                                        execute_action(&ActionKind::OpenPath { path: logs_dir })
                                    {
                                        tracing::warn!(?err, "failed to open logs directory");
                                        self.set_status(format!("Failed to open logs: {err}"));
                                    }
                                }
                                SettingsCommand::OpenUrl(url) => {
                                    self.open_external_url(&ctx, url);
                                }
                                SettingsCommand::SaveGroqKey(val) => {
                                    let res = self.save_secret_from_ui(SecretId::GroqApiKey, val);
                                    self.set_status(res.1);
                                }
                                SettingsCommand::DeleteGroqKey => {
                                    self.delete_secret_from_ui(SecretId::GroqApiKey);
                                }
                                SettingsCommand::TestGroqConnection => {
                                    self.start_connection_test(ConnTestTarget::Groq);
                                }
                                SettingsCommand::RefreshAiModels(kind) => {
                                    self.ensure_models_loaded(kind, true);
                                }
                                SettingsCommand::TestOllamaConnection => {
                                    self.start_connection_test(ConnTestTarget::Ollama);
                                }
                                SettingsCommand::SaveSerpApiKey(val) => {
                                    let res = self.save_secret_from_ui(SecretId::SerpApiKey, val);
                                    self.set_status(res.1);
                                }
                                SettingsCommand::DeleteSerpApiKey => {
                                    self.delete_secret_from_ui(SecretId::SerpApiKey);
                                }
                                SettingsCommand::TestSerpApiConnection => {
                                    self.start_connection_test(ConnTestTarget::SerpApi);
                                }
                                SettingsCommand::ClearAiConversation => {
                                    self.stop_ai_generation();
                                    self.ai_state.turns.clear();
                                    self.set_status("Cleared AI session");
                                }
                                SettingsCommand::SwitchAiProvider(kind) => {
                                    self.config.ai.provider = kind;
                                    let _ = self.config.save();
                                    self.ensure_models_loaded(kind, false);
                                }
                                SettingsCommand::ThemeStudio(sc) => {
                                    self.handle_theme_studio_command(&ctx, sc);
                                }
                                SettingsCommand::IntelliStartOrScan => {
                                    self.intelli_worker.resume();
                                    self.intelli_worker.request_scan();
                                    self.set_status("Started Intelli Search background scan");
                                }
                                SettingsCommand::IntelliPause => {
                                    self.intelli_worker.pause();
                                    self.set_status("Paused Intelli Search indexing");
                                }
                                SettingsCommand::IntelliResume => {
                                    self.intelli_worker.resume();
                                    self.set_status("Resumed Intelli Search indexing");
                                }
                                SettingsCommand::IntelliRebuild => {
                                    self.intelli_worker.rebuild();
                                    self.set_status("Rebuilding Intelli Search index in background");
                                }
                                SettingsCommand::IntelliClearIndex => {
                                    self.intelli_worker.clear_index();
                                    self.set_status("Cleared Intelli Search index");
                                }
                                SettingsCommand::IntelliLoadModels => {
                                    self.intelli_worker.load_models_now();
                                    self.set_status("Loading local OCR & semantic models...");
                                }
                                SettingsCommand::IntelliUnloadModels => {
                                    self.intelli_worker.unload_models_now();
                                    trim_process_memory();
                                    self.set_status("Unloaded local OCR & semantic models");
                                }
                                SettingsCommand::BrowseIntelliFolder => {
                                    self.spawn_folder_picker(&ctx, FolderPickerTarget::IntelliSearch);
                                }
                                SettingsCommand::BrowseSearchFolder => {
                                    self.spawn_folder_picker(&ctx, FolderPickerTarget::SearchIndex);
                                }
                                SettingsCommand::BrowseExcludeFolder => {
                                    self.spawn_folder_picker(&ctx, FolderPickerTarget::SearchExclusion);
                                }
                                SettingsCommand::UpdateAction(act) => {
                                    self.handle_update_action(&ctx, act);
                                }
                            }
                        }
                    }
                }
            });

        let background_busy = self.is_important_background_task_active();
        for act in render_update_modals(&ctx, &palette, &self.update_state, background_busy) {
            self.handle_update_action(&ctx, act);
        }

        // Confirmation overlay for destructive / elevated actions
        if let Some(pending) = &self.pending_confirm {
            let mut confirm_now = false;
            let mut cancel_now = false;
            let title = pending.result.title.clone();
            let action_label = pending.action.label.clone();
            let is_destructive = pending.action.is_destructive;

            egui::Window::new("Confirm Action")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(
                    egui::Frame::new()
                        .fill(palette.canvas)
                        .stroke(palette.hairline_stroke())
                        .corner_radius(palette.panel_radius)
                        .inner_margin(Margin::same(20)),
                )
                .show(&ctx, |ui| {
                    ui.label(
                        egui::RichText::new(format!("{action_label}?"))
                            .size(18.0)
                            .color(if is_destructive {
                                palette.danger
                            } else {
                                palette.ink
                            }),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!("Target: {title}"))
                            .size(12.5)
                            .color(palette.ink_muted),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("CANCEL").color(palette.capsule_alt_ink),
                                )
                                .fill(palette.capsule_alt_bg)
                                .stroke(palette.hairline_stroke())
                                .corner_radius(palette.capsule_radius),
                            )
                            .clicked()
                        {
                            cancel_now = true;
                        }
                        let btn_text = if is_destructive {
                            "CONFIRM DELETE"
                        } else {
                            "CONTINUE"
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(btn_text).color(palette.reverse),
                                )
                                .fill(if is_destructive {
                                    palette.danger
                                } else {
                                    palette.capsule_bg
                                })
                                .corner_radius(palette.capsule_radius),
                            )
                            .clicked()
                        {
                            confirm_now = true;
                        }
                    });
                });

            if cancel_now {
                self.pending_confirm = None;
            } else if confirm_now && let Some(pending) = self.pending_confirm.take() {
                self.run_confirmed_action(&ctx, &pending.result, &pending.action);
            }
        }
    }
}

impl LauncherApp {
    fn sync_background_wallpaper_texture(&mut self, ctx: &egui::Context) {
        let Some(target) = self.config.appearance.background_image_path.clone() else {
            self.background_wallpaper = None;
            return;
        };
        if self
            .background_wallpaper
            .as_ref()
            .is_some_and(|(cached, _)| cached == &target)
        {
            return;
        }
        self.background_wallpaper =
            load_background_wallpaper_texture(ctx, &target).map(|tex| (target, tex));
    }

    fn is_important_background_task_active(&self) -> bool {
        if self.ocr_busy_id.is_some() {
            return true;
        }
        if self.config.intelli.enabled {
            let stage = self.intelli_worker.stats_snapshot().stage;
            return matches!(
                stage,
                IntelliIndexingStage::Discovering
                    | IntelliIndexingStage::Extracting
                    | IntelliIndexingStage::ProcessingOcr
                    | IntelliIndexingStage::GeneratingEmbeddings
                    | IntelliIndexingStage::UpdatingIndex
            );
        }
        false
    }

    fn spawn_update_check(&mut self, manual: bool, delay: Duration) {
        if self.update_state.checking {
            return;
        }
        self.update_state.checking = true;
        let prefs = self.config.updates.clone();
        let cache_path = AppConfig::paths().update_cache_path();
        let tx = self.update_tx.clone();
        let now_unix = chrono::Utc::now().timestamp();

        self.runtime.spawn(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            let checker = UpdateChecker::new(env!("CARGO_PKG_VERSION"), GITHUB_OWNER, GITHUB_REPO);
            let checked_at = chrono::Utc::now().timestamp().max(now_unix);
            let res = checker
                .check_for_updates(&prefs, manual, Some(&cache_path))
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(UpdateEvent::CheckCompleted {
                manual,
                checked_at,
                res: Box::new(res),
            });
        });
    }

    fn start_update_download(&mut self, notif: &UpdateNotification) {
        if !cfg!(windows) {
            return;
        }
        let Some(asset) = notif.recommended_asset.clone() else {
            return;
        };
        if matches!(
            self.update_state.download_state,
            UpdateDownloadState::Downloading { .. }
        ) {
            return;
        }

        let version = notif.available_version.clone();
        let expected_sha = notif.expected_sha256.clone();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.update_download_cancel = Some(cancel_flag.clone());
        self.update_state.download_state = UpdateDownloadState::Downloading {
            version: version.clone(),
            downloaded_bytes: 0,
            total_bytes: (asset.size_bytes > 0).then_some(asset.size_bytes),
        };

        let tx = self.update_tx.clone();
        let dest_dir = default_update_download_dir();
        self.runtime.spawn(async move {
            let downloader = UpdateDownloader::new();
            let v_prog = version.clone();
            let tx_prog = tx.clone();
            let res = downloader
                .download_verified(
                    &asset,
                    expected_sha.as_deref(),
                    &dest_dir,
                    &cancel_flag,
                    move |progress| {
                        let _ = tx_prog.send(UpdateEvent::DownloadProgress {
                            version: v_prog.clone(),
                            progress,
                        });
                    },
                )
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(UpdateEvent::DownloadFinished { version, res });
        });
    }

    fn handle_update_action(&mut self, ctx: &egui::Context, action: UpdateUiAction) {
        match action {
            UpdateUiAction::CheckNow => {
                self.spawn_update_check(true, Duration::ZERO);
            }
            UpdateUiAction::DownloadAndPromptInstall => {
                if !cfg!(windows) {
                    if let Some(notif) = &self.update_state.active_notification {
                        let url = notif.release_page_url.clone();
                        self.open_external_url(ctx, url);
                    }
                    return;
                }
                if matches!(
                    self.update_state.download_state,
                    UpdateDownloadState::ReadyToInstall { .. }
                ) {
                    self.update_state.confirm_install_modal = true;
                    return;
                }
                if let Some(notif) = self.update_state.active_notification.clone() {
                    if notif.recommended_asset.is_some() {
                        self.start_update_download(&notif);
                    } else {
                        self.open_external_url(ctx, notif.release_page_url);
                    }
                }
            }
            UpdateUiAction::PromptLaunchDownloadedInstaller => {
                if matches!(
                    self.update_state.download_state,
                    UpdateDownloadState::ReadyToInstall { .. }
                ) {
                    self.update_state.show_available_modal = false;
                    self.update_state.confirm_install_modal = true;
                }
            }
            UpdateUiAction::CancelDownload => {
                if let Some(flag) = &self.update_download_cancel {
                    flag.store(true, Ordering::Relaxed);
                }
                self.update_download_cancel = None;
                self.update_state.download_state = UpdateDownloadState::Idle;
                self.set_status("Cancelled update download");
            }
            UpdateUiAction::ConfirmQuitAndLaunchInstaller => {
                if let UpdateDownloadState::ReadyToInstall {
                    installer_path,
                    sha256,
                    ..
                } = &self.update_state.download_state
                {
                    if let Err(err) =
                        verify_downloaded_installer(installer_path, None, Some(sha256), true)
                    {
                        self.update_state.confirm_install_modal = false;
                        self.update_state.download_state =
                            UpdateDownloadState::Failed(err.to_string());
                        self.set_status(format!("Installer validation failed: {err}"));
                        return;
                    }
                    let path = installer_path.clone();
                    let _ = self.config.save();
                    match execute_action(&ActionKind::OpenPath { path }) {
                        Ok(_) => {
                            self.update_state.confirm_install_modal = false;
                            self.file_watcher = None;
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        Err(err) => {
                            self.update_state.confirm_install_modal = false;
                            self.set_status(format!("Failed to launch installer: {err}"));
                        }
                    }
                }
            }
            UpdateUiAction::DismissInstallPrompt => {
                self.update_state.confirm_install_modal = false;
            }
            UpdateUiAction::DismissUpdateNotice => {
                self.update_state.show_available_modal = false;
            }
            UpdateUiAction::RemindLater => {
                self.update_state.show_available_modal = false;
                if let Some(notif) = self.update_state.active_notification.take() {
                    self.config.updates.dismissed_update_version = Some(notif.available_version);
                    let _ = self.config.save();
                }
            }
            UpdateUiAction::ViewReleaseNotes => {
                if self.update_state.latest_release.is_some() {
                    self.update_state.show_release_notes_modal = true;
                }
            }
            UpdateUiAction::CloseReleaseNotes => {
                self.update_state.show_release_notes_modal = false;
            }
            UpdateUiAction::OpenUrl(url) => {
                if validate_release_url(&url).is_ok() {
                    self.open_external_url(ctx, url);
                } else {
                    self.set_status("Blocked untrusted release URL");
                }
            }
            UpdateUiAction::ConfigChanged => {
                let _ = self.config.save();
            }
        }
    }
}

fn normalize_manual_image_path(raw: &str) -> PathBuf {
    let mut s = raw.trim();
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        s = s[1..s.len() - 1].trim();
    }
    if let Some(rest) = s.strip_prefix("file:///") {
        // On Windows `file:///C:/...` -> `C:/...`; on Unix keep leading `/`
        if rest.as_bytes().get(1) == Some(&b':') {
            return PathBuf::from(rest);
        }
        return PathBuf::from(format!("/{rest}"));
    }
    if let Some(rest) = s.strip_prefix("file://") {
        return PathBuf::from(rest);
    }
    if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\"))
        && let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(s)
}

fn load_background_wallpaper_texture(
    ctx: &egui::Context,
    path: &std::path::Path,
) -> Option<TextureHandle> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 40 * 1024 * 1024 {
        return None;
    }
    let img = image::open(path).ok()?;
    let max_dim = 1600u32;
    let resized = if img.width() > max_dim || img.height() > max_dim {
        img.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Some(ctx.load_texture(
        format!("aqiro_bg_wallpaper::{}", path.display()),
        color,
        TextureOptions::LINEAR,
    ))
}
