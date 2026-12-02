use crate::assets::BrandAssets;
use crate::fonts::install_editorial_fonts;
use crate::onboarding::{
    OnboardingCommand, OnboardingState, OnboardingStep, render_onboarding_view,
};
use crate::theme::ThemePalette;
use crate::views::launcher::{LauncherUiCommand, LauncherViewState, render_launcher_view};
use crate::views::settings::{
    SettingsCommand, SettingsTab, SettingsViewState, render_settings_view,
};
use aqiro_core::{
    ActionKind, AppConfig, CategoryFilter, IconHint, ResultAction, SearchResult, UsageStore,
};
use aqiro_indexer::{FileIndex, LiveFileWatcher};
use aqiro_platform::{
    HotkeyHandle, HotkeyStatus, IpcCommand, IpcListener, StartupRegistrationState,
    apply_native_window_effects, execute_action, install_desktop_shortcut_binding,
    parse_hotkey_string, prefers_reduced_motion, query_launch_at_login, register_global_hotkey,
    set_launch_at_login,
};
use aqiro_providers::AppProvider;
use aqiro_search::{SearchEngine, SearchResponse};
use eframe::egui;
use egui::{
    Color32, ColorImage, Key, Margin, Shadow, TextureHandle, TextureOptions, Vec2, ViewportCommand,
};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use raw_window_handle::HasWindowHandle;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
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

type IconLoadResult = (String, Option<(Vec<u8>, u32, u32)>);

struct PendingConfirmation {
    result: SearchResult,
    action: ResultAction,
}

pub struct LauncherApp {
    config: AppConfig,
    usage_store: UsageStore,
    file_index: FileIndex,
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
    request_focus_input: bool,
    pending_confirm: Option<PendingConfirmation>,
    status_banner: Option<(String, Instant)>,
    debounce_deadline: Option<Instant>,
    last_theme_dark: Option<bool>,
    effects_applied: bool,
    preview_cache_path: Option<String>,
    preview_cache_text: Option<String>,
    new_dir_input: String,
    new_excl_input: String,

    brand_assets: BrandAssets,
    app_icons: HashMap<String, TextureHandle>,
    icon_requested: HashSet<String>,
    icon_req_tx: Sender<(String, PathBuf)>,
    icon_res_rx: Receiver<IconLoadResult>,
    onboarding_state: OnboardingState,
    startup_status_msg: Option<String>,
    reduced_motion_os: bool,
}

impl LauncherApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config: AppConfig,
        usage_store: UsageStore,
        file_index: FileIndex,
        app_provider: Arc<AppProvider>,
        search_engine: SearchEngine,
        runtime: Arc<Runtime>,
        launch: LauncherLaunchArgs,
        tray_icon: Option<TrayIcon>,
        tray_ids: Option<(MenuId, MenuId, MenuId)>,
    ) -> Self {
        let (search_tx, search_rx) = tokio_mpsc::unbounded_channel();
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
            LiveFileWatcher::start(file_index.clone(), config.search.clone())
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

        install_editorial_fonts(&cc.egui_ctx);
        let palette = ThemePalette::from_config(&config, &cc.egui_ctx);
        palette.apply_to_ctx(&cc.egui_ctx);

        let app = Self {
            config,
            usage_store,
            file_index,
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
            request_focus_input: launch.start_visible && initial_screen == ActiveScreen::Launcher,
            pending_confirm: None,
            status_banner: None,
            debounce_deadline: None,
            last_theme_dark: Some(palette.is_dark),
            effects_applied: false,
            preview_cache_path: None,
            preview_cache_text: None,
            new_dir_input: String::new(),
            new_excl_input: String::new(),
            brand_assets: BrandAssets::default(),
            app_icons: HashMap::new(),
            icon_requested: HashSet::new(),
            icon_req_tx,
            icon_res_rx,
            onboarding_state,
            startup_status_msg,
            reduced_motion_os,
        };

        if launch.start_visible && app.screen == ActiveScreen::Launcher {
            app.dispatch_search();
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
            HotkeyStatus::Failed(_) => "Hotkey unavailable".to_string(),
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
            if self.screen == ActiveScreen::Launcher {
                self.request_focus_input = true;
                self.dispatch_search();
            }
        } else {
            self.pending_confirm = None;
            self.show_actions_drawer = false;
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

    fn apply_hotkey_setting(&mut self, spec: &str) -> (bool, String) {
        let trimmed = spec.trim();
        if let Err(err) = parse_hotkey_string(trimmed) {
            return (false, format!("Invalid shortcut: {err}"));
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
            if let Some(w) = &self.file_watcher {
                w.reconfigure(&self.config.search.indexed_directories);
            } else {
                self.file_watcher =
                    LiveFileWatcher::start(self.file_index.clone(), self.config.search.clone());
            }
        }

        self.brand_assets.release_onboarding_bg();
        self.screen = ActiveScreen::Launcher;
        self.effects_applied = false;
        self.request_focus_input = true;
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(
            self.config.layout.window_width,
            self.config.layout.window_height,
        )));
        self.dispatch_search();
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
}

impl eframe::App for LauncherApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Color32::TRANSPARENT.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll_background_events(ctx);

        // Wake up periodically for hotkey/tray/IPC events even while window is hidden
        ctx.request_repaint_after(Duration::from_millis(100));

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

        let palette = ThemePalette::from_config(&self.config, ctx);
        if self.last_theme_dark != Some(palette.is_dark) || !self.effects_applied {
            palette.apply_to_ctx(ctx);
            self.last_theme_dark = Some(palette.is_dark);
            if let Ok(wh) = frame.window_handle() {
                apply_native_window_effects(wh.as_raw(), &self.config.appearance, palette.is_dark);
                self.effects_applied = true;
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let palette = ThemePalette::from_config(&self.config, &ctx);

        // Escape handling
        let esc_pressed = ctx.input(|i| i.key_pressed(Key::Escape));
        if esc_pressed {
            if self.pending_confirm.is_some() {
                self.pending_confirm = None;
            } else if self.screen == ActiveScreen::Onboarding {
                if self.onboarding_state.capturing_shortcut {
                    self.onboarding_state.capturing_shortcut = false;
                } else if self.onboarding_state.explore_open {
                    self.onboarding_state.explore_open = false;
                } else if self.quit_on_escape {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else {
                    self.set_visible(&ctx, false);
                }
            } else if self.screen == ActiveScreen::Settings {
                self.screen = ActiveScreen::Launcher;
                self.request_focus_input = true;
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
            Vec2::new(
                self.config.layout.window_width,
                self.config.layout.window_height,
            )
        };
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(target_size));
        if self.screen != ActiveScreen::Onboarding
            && let Some(outer) = ctx.input(|i| i.viewport().outer_rect)
        {
            self.config.layout.remembered_x = Some(outer.min.x);
            self.config.layout.remembered_y = Some(outer.min.y);
        }

        let open_anim = if self.config.appearance.show_animations {
            ctx.animate_bool_responsive(egui::Id::unique("launcher_open_anim"), self.is_visible)
        } else if self.is_visible {
            1.0
        } else {
            0.0
        };

        let frame_bg = palette.canvas.gamma_multiply(open_anim.max(0.05));
        let shadow = Shadow::NONE;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(frame_bg)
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
                        );
                        for cmd in cmds {
                            match cmd {
                                OnboardingCommand::StepChanged(step) => {
                                    self.config.onboarding.last_completed_step = step.index();
                                    let _ = self.config.save();
                                }
                                OnboardingCommand::SetStartupEnabled(enabled) => {
                                    let feedback = self.apply_startup_registration(enabled);
                                    self.onboarding_state.startup_feedback = Some(feedback);
                                }
                                OnboardingCommand::ApplyHotkey(spec) => {
                                    let feedback = self.apply_hotkey_setting(&spec);
                                    self.onboarding_state.shortcut_feedback = Some(feedback);
                                }
                                OnboardingCommand::RestoreDefaultHotkey => {
                                    let feedback = self.apply_hotkey_setting("Alt+Space");
                                    self.onboarding_state.shortcut_feedback = Some(feedback);
                                }
                                OnboardingCommand::ThemeChanged => {
                                    self.effects_applied = false;
                                    let _ = self.config.save();
                                }
                                OnboardingCommand::SaveProgress => {
                                    let _ = self.config.save();
                                }
                                OnboardingCommand::CompleteOnboarding => {
                                    self.finish_onboarding(&ctx);
                                }
                            }
                        }
                    }
                    ActiveScreen::Launcher => {
                        let stats = self.file_index.stats();
                        let hotkey_badge = self.hotkey_summary();
                        let banner = self.status_banner.as_ref().map(|(s, _)| s.as_str());
                        let mut view_state = LauncherViewState {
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
                            preview_cache_path: &mut self.preview_cache_path,
                            preview_cache_text: &mut self.preview_cache_text,
                            app_icons: &self.app_icons,
                        };

                        let cmds = render_launcher_view(ui, &palette, &mut view_state);
                        for cmd in cmds {
                            match cmd {
                                LauncherUiCommand::QueryChanged => {
                                    let delay = self.config.behavior.search_debounce_ms;
                                    if delay == 0 {
                                        self.dispatch_search();
                                    } else {
                                        self.debounce_deadline =
                                            Some(Instant::now() + Duration::from_millis(delay));
                                    }
                                }
                                LauncherUiCommand::CategorySelected(cat) => {
                                    self.active_tab = cat;
                                    self.selected_index = 0;
                                    self.dispatch_search();
                                }
                                LauncherUiCommand::TriggerAction { result, action } => {
                                    self.execute_or_confirm(&ctx, *result, *action);
                                }
                                LauncherUiCommand::OpenSettings => {
                                    self.screen = ActiveScreen::Settings;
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
                                    self.dispatch_search();
                                }
                                LauncherUiCommand::CloseRequested => {
                                    if self.quit_on_escape {
                                        ctx.send_viewport_cmd(ViewportCommand::Close);
                                    } else {
                                        self.set_visible(&ctx, false);
                                    }
                                }
                            }
                        }
                    }
                    ActiveScreen::Settings => {
                        let stats = self.file_index.stats();
                        let detail = self.hotkey_detail();
                        let mut settings_state = SettingsViewState {
                            config: &mut self.config,
                            tab: &mut self.settings_tab,
                            new_dir_input: &mut self.new_dir_input,
                            new_excl_input: &mut self.new_excl_input,
                            index_stats: &stats,
                            apps_count: self.app_provider.count(),
                            hotkey_status: &detail,
                            startup_status: self.startup_status_msg.as_deref(),
                        };
                        let cmds = render_settings_view(ui, &palette, &mut settings_state);
                        for cmd in cmds {
                            match cmd {
                                SettingsCommand::Close => {
                                    self.screen = ActiveScreen::Launcher;
                                    self.request_focus_input = true;
                                }
                                SettingsCommand::SaveConfig => {
                                    if let Err(err) = self.config.save() {
                                        self.set_status(format!("Failed to save config: {err}"));
                                    } else {
                                        self.effects_applied = false;
                                        self.set_status("Settings saved");
                                    }
                                }
                                SettingsCommand::ResetDefaults => {
                                    self.config = AppConfig::default();
                                    let _ = self.config.save();
                                    self.effects_applied = false;
                                    self.set_status("Restored default settings");
                                }
                                SettingsCommand::RebuildIndex => {
                                    self.app_provider.spawn_refresh();
                                    self.file_index.spawn_rebuild(self.config.search.clone());
                                    if let Some(w) = &self.file_watcher {
                                        w.reconfigure(&self.config.search.indexed_directories);
                                    } else {
                                        self.file_watcher = LiveFileWatcher::start(
                                            self.file_index.clone(),
                                            self.config.search.clone(),
                                        );
                                    }
                                }
                                SettingsCommand::ReapplyHotkey => {
                                    let spec = self.config.hotkeys.toggle_launcher.clone();
                                    let (ok, msg) = self.apply_hotkey_setting(&spec);
                                    if !ok {
                                        self.set_status(msg);
                                    }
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
                            }
                        }
                    }
                }
            });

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
