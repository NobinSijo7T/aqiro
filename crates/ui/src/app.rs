use crate::fonts::install_editorial_fonts;
use crate::theme::ThemePalette;
use crate::views::launcher::{LauncherUiCommand, LauncherViewState, render_launcher_view};
use crate::views::settings::{
    SettingsCommand, SettingsTab, SettingsViewState, render_settings_view,
};
use aqiro_core::{ActionKind, AppConfig, CategoryFilter, ResultAction, SearchResult, UsageStore};
use aqiro_indexer::{FileIndex, LiveFileWatcher};
use aqiro_platform::{
    HotkeyHandle, HotkeyStatus, IpcCommand, IpcListener, apply_native_window_effects,
    execute_action, install_desktop_shortcut_binding, register_global_hotkey,
};
use aqiro_providers::AppProvider;
use aqiro_search::{SearchEngine, SearchResponse};
use eframe::egui;
use egui::{Color32, Key, Margin, Shadow, Vec2, ViewportCommand};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use raw_window_handle::HasWindowHandle;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;
use tokio::sync::mpsc as tokio_mpsc;
use tray_icon::TrayIcon;
use tray_icon::menu::{MenuEvent, MenuId};

pub struct LauncherLaunchArgs {
    pub start_visible: bool,
    pub start_in_settings: bool,
    pub quit_on_escape: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveScreen {
    Launcher,
    Settings,
}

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
        let ipc_listener = IpcListener::start(ipc_tx);
        let hotkey_handle = register_global_hotkey(&config.hotkeys.toggle_launcher);
        let file_watcher = LiveFileWatcher::start(file_index.clone(), config.search.clone());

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
            screen: if launch.start_in_settings {
                ActiveScreen::Settings
            } else {
                ActiveScreen::Launcher
            },
            settings_tab: SettingsTab::Appearance,
            is_visible: launch.start_visible,
            quit_on_escape: launch.quit_on_escape,
            query: String::new(),
            active_tab: CategoryFilter::All,
            results: Vec::new(),
            selected_index: 0,
            last_elapsed_ms: 0.0,
            show_actions_drawer: false,
            request_focus_input: launch.start_visible,
            pending_confirm: None,
            status_banner: None,
            debounce_deadline: None,
            last_theme_dark: Some(palette.is_dark),
            effects_applied: false,
            preview_cache_path: None,
            preview_cache_text: None,
            new_dir_input: String::new(),
            new_excl_input: String::new(),
        };

        if launch.start_visible {
            app.dispatch_search();
        } else {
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
            self.request_focus_input = true;
            self.dispatch_search();
        } else {
            self.pending_confirm = None;
            self.show_actions_drawer = false;
        }
    }

    fn toggle_visible(&mut self, ctx: &egui::Context) {
        let next = !self.is_visible;
        self.set_visible(ctx, next);
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_banner = Some((msg.into(), Instant::now() + Duration::from_secs(3)));
    }

    fn poll_background_events(&mut self, ctx: &egui::Context) {
        while let Ok(resp) = self.search_rx.try_recv() {
            if resp.generation == self.search_engine.current_generation() {
                self.results = resp.results;
                self.last_elapsed_ms = resp.elapsed_ms;
                if self.selected_index >= self.results.len() {
                    self.selected_index = 0;
                }
            }
        }

        while let Ok(cmd) = self.ipc_rx.try_recv() {
            match cmd {
                IpcCommand::Toggle => self.toggle_visible(ctx),
                IpcCommand::Show => self.set_visible(ctx, true),
                IpcCommand::OpenSettings => {
                    self.screen = ActiveScreen::Settings;
                    self.set_visible(ctx, true);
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
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(
            self.config.layout.window_width,
            self.config.layout.window_height,
        )));
        if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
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
                                    self.hotkey_handle = register_global_hotkey(
                                        &self.config.hotkeys.toggle_launcher,
                                    );
                                    let _ = self.config.save();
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
