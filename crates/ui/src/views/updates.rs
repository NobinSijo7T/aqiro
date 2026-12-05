use crate::fonts::{broad_sans_family, mono_family, mono_medium_family, serif_family};
use crate::theme::ThemePalette;
use aqiro_core::{UpdateChannel, UpdateCheckInterval, UpdateConfig};
use aqiro_providers::files::format_bytes;
use aqiro_updater::{
    GITHUB_LATEST_RELEASE_URL, InstallKind, ReleaseMetadata, UpdateNotification, VersionComparator,
};
use chrono::{Local, TimeZone};
use egui::{Align, CornerRadius, FontId, Layout, Margin, RichText, Stroke, Vec2};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateDownloadState {
    #[default]
    Idle,
    Downloading {
        version: String,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    ReadyToInstall {
        version: String,
        installer_path: PathBuf,
        sha256: String,
    },
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct UpdateUiState {
    pub checking: bool,
    pub last_error: Option<String>,
    pub latest_release: Option<ReleaseMetadata>,
    pub active_notification: Option<UpdateNotification>,
    pub show_available_modal: bool,
    pub download_state: UpdateDownloadState,
    pub show_release_notes_modal: bool,
    pub confirm_install_modal: bool,
    pub install_kind: InstallKind,
    pub session_notified_version: Option<String>,
}

impl Default for UpdateUiState {
    fn default() -> Self {
        Self {
            checking: false,
            last_error: None,
            latest_release: None,
            active_notification: None,
            show_available_modal: false,
            download_state: UpdateDownloadState::Idle,
            show_release_notes_modal: false,
            confirm_install_modal: false,
            install_kind: InstallKind::Unknown,
            session_notified_version: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateUiAction {
    CheckNow,
    DownloadAndPromptInstall,
    PromptLaunchDownloadedInstaller,
    CancelDownload,
    ConfirmQuitAndLaunchInstaller,
    DismissInstallPrompt,
    DismissUpdateNotice,
    RemindLater,
    ViewReleaseNotes,
    CloseReleaseNotes,
    OpenUrl(String),
    ConfigChanged,
}

pub fn format_unix_timestamp(ts: Option<i64>) -> String {
    let Some(epoch) = ts else {
        return "Never".to_string();
    };
    match Local.timestamp_opt(epoch, 0).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        None => "Unknown".to_string(),
    }
}

pub fn render_update_notification_banner(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &UpdateUiState,
    is_windows: bool,
) -> Vec<UpdateUiAction> {
    let mut actions = Vec::new();
    let Some(notif) = &state.active_notification else {
        return actions;
    };

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        let box_w = (ui.available_width() - 24.0).max(240.0);
        egui::Frame::new()
            .fill(palette.parchment)
            .stroke(Stroke::new(1.0, palette.terracotta))
            .corner_radius(CornerRadius::ZERO)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width((box_w - 28.0).max(200.0));
                let title = if is_windows {
                    "An update is available."
                } else {
                    "A new AQIRO version is available."
                };
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(title)
                            .font(FontId::new(14.5, serif_family()))
                            .color(palette.ink),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("v{}", notif.available_version))
                                .font(FontId::new(11.0, mono_medium_family()))
                                .color(palette.terracotta),
                        );
                    });
                });

                ui.add_space(4.0);
                let lead = if is_windows {
                    format!(
                        "Your AQIRO installation is using version {}. Version {} is now available.",
                        notif.current_version, notif.available_version
                    )
                } else {
                    format!(
                        "Installed: v{}  |  Latest: v{}{}",
                        notif.current_version,
                        notif.available_version,
                        if notif.published_at.is_empty() {
                            String::new()
                        } else {
                            format!("  |  Published: {}", notif.published_at.chars().take(10).collect::<String>())
                        }
                    )
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(lead)
                            .font(FontId::new(11.5, mono_family()))
                            .color(palette.ink),
                    )
                    .wrap(),
                );

                ui.add_space(3.0);
                let mut detail_parts = vec![notif.release_notes_summary.clone()];
                if is_windows {
                    if let Some(sz) = notif.download_size_bytes
                        && sz > 0
                    {
                        detail_parts.push(format!("Installer size: {}", format_bytes(sz)));
                    }
                } else {
                    detail_parts.push(notif.guidance_message.clone());
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(detail_parts.join("\n"))
                            .font(FontId::new(11.0, mono_family()))
                            .color(palette.ink_muted),
                    )
                    .wrap(),
                );

                // Real download progress on Windows
                match &state.download_state {
                    UpdateDownloadState::Downloading {
                        downloaded_bytes,
                        total_bytes,
                        ..
                    } => {
                        ui.add_space(6.0);
                        let frac = total_bytes
                            .filter(|&t| t > 0)
                            .map(|t| (*downloaded_bytes as f32 / t as f32).clamp(0.0, 1.0))
                            .unwrap_or(0.0);
                        let label = if let Some(total) = total_bytes {
                            format!(
                                "Downloading installer: {} / {} ({:.0}%)",
                                format_bytes(*downloaded_bytes),
                                format_bytes(*total),
                                frac * 100.0
                            )
                        } else {
                            format!("Downloading installer: {}", format_bytes(*downloaded_bytes))
                        };
                        ui.add(egui::ProgressBar::new(frac).text(label));
                    }
                    UpdateDownloadState::ReadyToInstall { sha256, .. } => {
                        ui.add_space(4.0);
                        let short_sha: String = sha256.chars().take(12).collect();
                        ui.label(
                            RichText::new(format!(
                                "Installer downloaded & SHA-256 verified ({short_sha}...). Ready to launch."
                            ))
                            .font(FontId::new(11.0, mono_medium_family()))
                            .color(palette.terracotta),
                        );
                    }
                    UpdateDownloadState::Failed(err) => {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Update download failed: {err}"))
                                .font(FontId::new(11.0, mono_family()))
                                .color(palette.danger),
                        );
                    }
                    UpdateDownloadState::Idle => {}
                }

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    if is_windows {
                        match &state.download_state {
                            UpdateDownloadState::Downloading { .. } => {
                                if update_capsule(ui, palette, "CANCEL DOWNLOAD", false).clicked() {
                                    actions.push(UpdateUiAction::CancelDownload);
                                }
                            }
                            UpdateDownloadState::ReadyToInstall { .. } => {
                                if update_capsule(ui, palette, "INSTALL NOW", true).clicked() {
                                    actions.push(UpdateUiAction::PromptLaunchDownloadedInstaller);
                                }
                            }
                            _ => {
                                if notif.recommended_asset.is_some() {
                                    if update_capsule(ui, palette, "UPDATE NOW", true).clicked() {
                                        actions.push(UpdateUiAction::DownloadAndPromptInstall);
                                    }
                                } else if update_capsule(ui, palette, "OPEN RELEASE PAGE", true)
                                    .clicked()
                                {
                                    actions.push(UpdateUiAction::OpenUrl(
                                        notif.release_page_url.clone(),
                                    ));
                                }
                            }
                        }
                    } else {
                        if let Some(asset) = &notif.recommended_asset {
                            let label = match notif.install_kind {
                                InstallKind::Linux(aqiro_updater::LinuxPackageKind::Deb) => {
                                    "DOWNLOAD .DEB"
                                }
                                InstallKind::Linux(aqiro_updater::LinuxPackageKind::Rpm) => {
                                    "DOWNLOAD .RPM"
                                }
                                InstallKind::Linux(aqiro_updater::LinuxPackageKind::AppImage) => {
                                    "DOWNLOAD APPIMAGE"
                                }
                                _ => "OPEN RELEASE PAGE",
                            };
                            if update_capsule(ui, palette, label, true).clicked() {
                                actions.push(UpdateUiAction::OpenUrl(asset.download_url.clone()));
                            }
                        }
                        if update_capsule(
                            ui,
                            palette,
                            "OPEN RELEASE PAGE",
                            notif.recommended_asset.is_none(),
                        )
                        .clicked()
                        {
                            actions.push(UpdateUiAction::OpenUrl(notif.release_page_url.clone()));
                        }
                    }

                    if update_capsule(ui, palette, "VIEW RELEASE NOTES", false).clicked() {
                        actions.push(UpdateUiAction::ViewReleaseNotes);
                    }
                    if update_capsule(ui, palette, "REMIND ME LATER", false).clicked() {
                        actions.push(UpdateUiAction::RemindLater);
                    }
                });
            });
    });

    actions
}

pub fn render_updates_settings_tab(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut UpdateConfig,
    state: &UpdateUiState,
    is_windows: bool,
) -> Vec<UpdateUiAction> {
    let mut actions = Vec::new();
    let current_ver = env!("CARGO_PKG_VERSION");

    ui.label(
        RichText::new("General → Updates")
            .font(FontId::new(24.0, serif_family()))
            .color(palette.ink),
    );
    ui.add_space(6.0);
    ui.label(
        RichText::new("Manage release checks, channels, and update behavior across restarts.")
            .font(FontId::new(11.5, mono_family()))
            .color(palette.ink_muted),
    );
    ui.add_space(12.0);

    // Status summary block
    egui::Frame::new()
        .fill(palette.parchment)
        .stroke(palette.hairline_stroke())
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - 24.0).clamp(260.0, 560.0));
            let latest_ver_text = match &state.latest_release {
                Some(rel) => {
                    let newer =
                        VersionComparator::is_newer(current_ver, &rel.version).unwrap_or(false);
                    if newer {
                        format!("{} (Update available)", rel.version)
                    } else {
                        format!("{} (Up to date)", rel.version)
                    }
                }
                None => "Not checked yet".to_string(),
            };
            for (k, v) in [
                ("CURRENT VERSION", current_ver.to_string()),
                ("LATEST VERSION", latest_ver_text),
                (
                    "LAST SUCCESSFUL CHECK",
                    format_unix_timestamp(config.last_successful_update_check),
                ),
                ("PACKAGE FORMAT", state.install_kind.label().to_string()),
            ] {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(k)
                            .font(FontId::new(10.5, broad_sans_family()))
                            .color(palette.ink_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(v)
                                .font(FontId::new(12.0, mono_medium_family()))
                                .color(palette.ink),
                        );
                    });
                });
                ui.add_space(3.0);
            }
        });

    ui.add_space(12.0);
    if ui
        .checkbox(
            &mut config.automatic_update_checks,
            "Check for updates automatically",
        )
        .changed()
    {
        actions.push(UpdateUiAction::ConfigChanged);
    }
    ui.label(
        RichText::new("   Check for new AQIRO releases in the background.")
            .font(FontId::new(11.0, mono_family()))
            .color(palette.ink_muted),
    );

    ui.add_space(8.0);
    if is_windows {
        if ui
            .checkbox(
                &mut config.automatic_downloads,
                "Automatically download updates",
            )
            .changed()
        {
            actions.push(UpdateUiAction::ConfigChanged);
        }
        ui.label(
            RichText::new(
                "   Download compatible Windows updates when available. Never installs silently.",
            )
            .font(FontId::new(11.0, mono_family()))
            .color(palette.ink_muted),
        );
    } else {
        egui::Frame::new()
            .fill(palette.parchment)
            .stroke(palette.hairline_stroke())
            .corner_radius(CornerRadius::ZERO)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 24.0).clamp(260.0, 560.0));
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Linux updates are installed manually using the package appropriate for your distribution.",
                        )
                        .font(FontId::new(11.5, mono_family()))
                        .color(palette.ink),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
                if update_capsule(ui, palette, "OPEN AQIRO RELEASES", false).clicked() {
                    actions.push(UpdateUiAction::OpenUrl(
                        GITHUB_LATEST_RELEASE_URL.to_string(),
                    ));
                }
            });
    }

    ui.add_space(12.0);
    match &state.download_state {
        UpdateDownloadState::Downloading {
            version,
            downloaded_bytes,
            total_bytes,
        } => {
            let fraction = total_bytes
                .filter(|total| *total > 0)
                .map(|total| (*downloaded_bytes as f32 / total as f32).clamp(0.0, 1.0))
                .unwrap_or(0.0);
            let label = total_bytes.map_or_else(
                || {
                    format!(
                        "Downloading AQIRO v{version}: {}",
                        format_bytes(*downloaded_bytes)
                    )
                },
                |total| {
                    format!(
                        "Downloading AQIRO v{version}: {} / {} ({:.0}%)",
                        format_bytes(*downloaded_bytes),
                        format_bytes(total),
                        fraction * 100.0
                    )
                },
            );
            ui.add(egui::ProgressBar::new(fraction).text(label));
            if update_capsule(ui, palette, "CANCEL DOWNLOAD", false).clicked() {
                actions.push(UpdateUiAction::CancelDownload);
            }
        }
        UpdateDownloadState::ReadyToInstall { version, .. } => {
            ui.add(
                egui::ProgressBar::new(1.0)
                    .text(format!("AQIRO v{version} downloaded and verified")),
            );
            if is_windows && update_capsule(ui, palette, "INSTALL UPDATE", true).clicked() {
                actions.push(UpdateUiAction::PromptLaunchDownloadedInstaller);
            }
        }
        UpdateDownloadState::Failed(err) => {
            ui.label(
                RichText::new(format!("Update download failed: {err}"))
                    .font(FontId::new(11.0, mono_family()))
                    .color(palette.danger),
            );
        }
        UpdateDownloadState::Idle => {}
    }

    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Release channel:")
                .font(FontId::new(12.0, mono_medium_family()))
                .color(palette.ink),
        );
        for ch in [UpdateChannel::Stable, UpdateChannel::Beta] {
            let active = config.update_channel == ch;
            if update_capsule(ui, palette, ch.display_name(), active).clicked() && !active {
                config.update_channel = ch;
                actions.push(UpdateUiAction::ConfigChanged);
            }
        }
        ui.add_space(14.0);
        ui.label(
            RichText::new("Check frequency:")
                .font(FontId::new(12.0, mono_medium_family()))
                .color(palette.ink),
        );
        for freq in [UpdateCheckInterval::Daily, UpdateCheckInterval::Weekly] {
            let active = config.update_check_interval == freq;
            if update_capsule(ui, palette, freq.display_name(), active).clicked() && !active {
                config.update_check_interval = freq;
                actions.push(UpdateUiAction::ConfigChanged);
            }
        }
    });

    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
        let check_lbl = if state.checking {
            "CHECKING FOR UPDATES..."
        } else {
            "CHECK FOR UPDATES NOW"
        };
        if ui
            .add_enabled(
                !state.checking,
                egui::Button::new(
                    RichText::new(check_lbl)
                        .font(FontId::new(10.5, mono_medium_family()))
                        .color(palette.capsule_ink),
                )
                .fill(palette.capsule_bg)
                .stroke(Stroke::NONE)
                .corner_radius(palette.capsule_radius)
                .min_size(Vec2::new(150.0, 28.0)),
            )
            .clicked()
        {
            actions.push(UpdateUiAction::CheckNow);
        }

        if state.latest_release.is_some()
            && update_capsule(ui, palette, "VIEW RELEASE NOTES", false).clicked()
        {
            actions.push(UpdateUiAction::ViewReleaseNotes);
        }

        if let Some(notif) = &state.active_notification {
            if is_windows {
                match &state.download_state {
                    UpdateDownloadState::ReadyToInstall { .. } => {
                        if update_capsule(ui, palette, "INSTALL UPDATE", true).clicked() {
                            actions.push(UpdateUiAction::PromptLaunchDownloadedInstaller);
                        }
                    }
                    UpdateDownloadState::Downloading { .. } => {}
                    _ if notif.recommended_asset.is_some()
                        && update_capsule(ui, palette, "UPDATE NOW", true).clicked() =>
                    {
                        actions.push(UpdateUiAction::DownloadAndPromptInstall);
                    }
                    _ => {}
                }
            } else if update_capsule(ui, palette, "OPEN RELEASE PAGE", false).clicked() {
                actions.push(UpdateUiAction::OpenUrl(notif.release_page_url.clone()));
            }
        }
    });

    if let Some(err) = &state.last_error {
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(format!("Last check issue: {err}"))
                    .font(FontId::new(11.0, mono_family()))
                    .color(palette.danger),
            )
            .wrap(),
        );
    }

    actions
}

pub fn render_update_modals(
    ctx: &egui::Context,
    palette: &ThemePalette,
    state: &UpdateUiState,
    ocr_or_indexing_busy: bool,
) -> Vec<UpdateUiAction> {
    let mut actions = Vec::new();

    if state.show_available_modal
        && !state.confirm_install_modal
        && let Some(notif) = &state.active_notification
    {
        egui::Area::new(egui::Id::unique("aqiro_update_available_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(palette.canvas)
                    .stroke(Stroke::new(1.5, palette.terracotta))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(20))
                    .show(ui, |ui| {
                        ui.set_width(500.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "AQIRO v{} is available",
                                    notif.available_version
                                ))
                                .font(FontId::new(21.0, serif_family()))
                                .color(palette.ink),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if update_capsule(ui, palette, "CLOSE", false).clicked() {
                                    actions.push(UpdateUiAction::DismissUpdateNotice);
                                }
                            });
                        });
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "You’re using v{}. {}",
                                notif.current_version, notif.release_notes_summary
                            ))
                            .font(FontId::new(11.5, mono_family()))
                            .color(palette.ink_muted),
                        );

                        match &state.download_state {
                            UpdateDownloadState::Downloading {
                                version,
                                downloaded_bytes,
                                total_bytes,
                            } => {
                                let fraction = total_bytes
                                    .filter(|total| *total > 0)
                                    .map(|total| {
                                        (*downloaded_bytes as f32 / total as f32).clamp(0.0, 1.0)
                                    })
                                    .unwrap_or(0.0);
                                let label = total_bytes.map_or_else(
                                    || {
                                        format!(
                                            "Downloading v{version}: {}",
                                            format_bytes(*downloaded_bytes)
                                        )
                                    },
                                    |total| {
                                        format!(
                                            "Downloading v{version}: {} / {} ({:.0}%)",
                                            format_bytes(*downloaded_bytes),
                                            format_bytes(total),
                                            fraction * 100.0
                                        )
                                    },
                                );
                                ui.add_space(10.0);
                                ui.add(egui::ProgressBar::new(fraction).text(label));
                            }
                            UpdateDownloadState::ReadyToInstall { version, .. } => {
                                ui.add_space(8.0);
                                ui.label(format!("AQIRO v{version} is downloaded and verified."));
                            }
                            UpdateDownloadState::Failed(err) => {
                                ui.add_space(8.0);
                                ui.label(RichText::new(err).color(palette.danger));
                            }
                            UpdateDownloadState::Idle => {}
                        }

                        ui.add_space(14.0);
                        ui.horizontal_wrapped(|ui| {
                            match &state.download_state {
                                UpdateDownloadState::Downloading { .. } => {
                                    if update_capsule(ui, palette, "CANCEL DOWNLOAD", false)
                                        .clicked()
                                    {
                                        actions.push(UpdateUiAction::CancelDownload);
                                    }
                                }
                                UpdateDownloadState::ReadyToInstall { .. } => {
                                    if update_capsule(ui, palette, "INSTALL NOW", true).clicked() {
                                        actions
                                            .push(UpdateUiAction::PromptLaunchDownloadedInstaller);
                                    }
                                }
                                _ if cfg!(windows) && notif.recommended_asset.is_some() => {
                                    if update_capsule(ui, palette, "UPDATE NOW", true).clicked() {
                                        actions.push(UpdateUiAction::DownloadAndPromptInstall);
                                    }
                                }
                                _ => {
                                    if update_capsule(ui, palette, "OPEN RELEASE PAGE", true)
                                        .clicked()
                                    {
                                        actions.push(UpdateUiAction::OpenUrl(
                                            notif.release_page_url.clone(),
                                        ));
                                    }
                                }
                            }
                            if update_capsule(ui, palette, "REMIND ME LATER", false).clicked() {
                                actions.push(UpdateUiAction::RemindLater);
                            }
                        });
                    });
            });
    }

    if state.show_release_notes_modal
        && let Some(rel) = &state.latest_release
    {
        egui::Area::new(egui::Id::unique("aqiro_release_notes_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(palette.canvas)
                    .stroke(Stroke::new(1.5, palette.terracotta))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(520.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("AQIRO v{} Release Notes", rel.version))
                                    .font(FontId::new(20.0, serif_family()))
                                    .color(palette.ink),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if update_capsule(ui, palette, "CLOSE", false).clicked() {
                                    actions.push(UpdateUiAction::CloseReleaseNotes);
                                }
                            });
                        });
                        if !rel.published_at.is_empty() {
                            ui.label(
                                RichText::new(format!("Published: {}", rel.published_at))
                                    .font(FontId::new(11.0, mono_family()))
                                    .color(palette.ink_muted),
                            );
                        }
                        ui.add_space(8.0);
                        egui::ScrollArea::vertical()
                            .id_salt("release_notes_scroll")
                            .max_height(260.0)
                            .show(ui, |ui| {
                                let body = if rel.release_notes.trim().is_empty() {
                                    "No detailed release notes provided."
                                } else {
                                    rel.release_notes.trim()
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(body)
                                            .font(FontId::new(11.5, mono_family()))
                                            .color(palette.ink),
                                    )
                                    .wrap(),
                                );
                            });
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if update_capsule(ui, palette, "OPEN ON GITHUB RELEASES", true)
                                .clicked()
                            {
                                actions.push(UpdateUiAction::OpenUrl(rel.html_url.clone()));
                            }
                        });
                    });
            });
    }

    if state.confirm_install_modal
        && let UpdateDownloadState::ReadyToInstall {
            version,
            installer_path,
            sha256,
        } = &state.download_state
    {
        egui::Area::new(egui::Id::unique("aqiro_install_update_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(palette.canvas)
                    .stroke(Stroke::new(1.5, palette.terracotta))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(20))
                    .show(ui, |ui| {
                        ui.set_width(480.0);
                        ui.label(
                            RichText::new(format!("Install AQIRO v{version}"))
                                .font(FontId::new(20.0, serif_family()))
                                .color(palette.ink),
                        );
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "Ready to launch the downloaded Windows installer:\n{}\n\n\
                                     SHA-256 checksum verified ({}). Standard Windows UAC will prompt to upgrade Program Files\\AQIRO while preserving your %LOCALAPPDATA%\\AQIRO\\ settings and indexes.",
                                    installer_path.display(),
                                    sha256.chars().take(16).collect::<String>()
                                ))
                                .font(FontId::new(11.5, mono_family()))
                                .color(palette.ink_muted),
                            )
                            .wrap(),
                        );

                        if ocr_or_indexing_busy {
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "Warning: Background OCR extraction or Intelli indexing is currently active. \
                                         Closing AQIRO now will interrupt that task safely; it will resume on next launch.",
                                    )
                                    .font(FontId::new(11.5, mono_medium_family()))
                                    .color(palette.danger),
                                )
                                .wrap(),
                            );
                        }

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if update_capsule(
                                ui,
                                palette,
                                "CLOSE AQIRO & LAUNCH INSTALLER",
                                true,
                            )
                            .clicked()
                            {
                                actions.push(UpdateUiAction::ConfirmQuitAndLaunchInstaller);
                            }
                            ui.add_space(8.0);
                            if update_capsule(ui, palette, "LATER", false).clicked() {
                                actions.push(UpdateUiAction::DismissInstallPrompt);
                            }
                        });
                    });
            });
    }

    actions
}

fn update_capsule(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    label: &str,
    primary: bool,
) -> egui::Response {
    let (fill, fg, stroke) = if primary {
        (palette.capsule_bg, palette.capsule_ink, Stroke::NONE)
    } else {
        (
            palette.capsule_alt_bg,
            palette.capsule_alt_ink,
            palette.hairline_stroke(),
        )
    };
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(FontId::new(10.5, mono_medium_family()))
                .color(fg),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(palette.capsule_radius)
        .min_size(Vec2::new(72.0, 26.0)),
    )
}
