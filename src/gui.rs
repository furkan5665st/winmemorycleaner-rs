use std::collections::BTreeSet;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, ComboBox, CornerRadius, FontId, Frame, Id, Layout, Modal, OpenUrl,
    PointerButton, Rect, RichText, ScrollArea, Sense, Stroke, TextStyle, TextWrapMode, Ui, Vec2,
    ViewportBuilder, ViewportCommand, Visuals, WindowLevel,
};
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};

use crate::i18n_theme::{
    Localization, SUPPORTED_LANGUAGES, TRAY_PRESET_COLORS, ThemePalette, find_language,
    find_preset_color_name, load_theme,
};
use crate::memory_win32;
use crate::settings::Settings;
use crate::tray_hotkey::{TrayEvent, TrayHotkeyHandle};
use crate::types::{
    Constants, HOTKEY_KEY_OPTIONS, HOTKEY_MODIFIER_OPTIONS, HotkeyConfig, LogLevel, MemoryArea,
    MemoryInfo, MemoryStats, NotificationLevel, OptimizationReason, OsVersion, Priority, Rgba,
    ThemeKind, format_decimal_1, to_memory_unit,
};

static APP_ICON_PNG: &[u8] = include_bytes!("../assets/win-memory-cleaner.png");

struct MonitorSnapshot {
    memory: MemoryInfo,
    is_optimizing: bool,
    progress_step: u8,
    progress_total: u8,
    progress_key: String,
    last_interval_opt: Instant,
    last_low_mem_opt: Instant,
    auto_opt_interval_hours: i32,
    auto_opt_low_mem_pct: i32,
    areas: MemoryArea,
    exclusions: BTreeSet<String>,
    priority: Priority,
    show_notifications: bool,
    show_virtual_memory: bool,
    close_after_optimization: bool,
    close_to_tray: bool,
    tray_config: crate::types::TrayIconConfig,
    hotkey: HotkeyConfig,
    loc: Localization,
    pending_hide_after_opt: bool,
    pending_close_after_opt: bool,
}

struct SharedMonitorState {
    snapshot: Mutex<MonitorSnapshot>,
    stop_flag: AtomicBool,
    wake: Condvar,
}

impl SharedMonitorState {
    fn new(settings: &Settings, os: &OsVersion, loc: Localization, memory: MemoryInfo) -> Self {
        let now = Instant::now();
        Self {
            snapshot: Mutex::new(MonitorSnapshot {
                memory,
                is_optimizing: false,
                progress_step: 0,
                progress_total: 1,
                progress_key: String::new(),
                last_interval_opt: now,
                last_low_mem_opt: now,
                auto_opt_interval_hours: settings.auto_optimization_interval,
                auto_opt_low_mem_pct: settings.auto_optimization_memory_usage,
                areas: os.clamp_areas(settings.memory_areas),
                exclusions: settings.process_exclusion_list.clone(),
                priority: settings.run_on_priority,
                show_notifications: settings.show_optimization_notifications,
                show_virtual_memory: settings.show_virtual_memory,
                close_after_optimization: settings.close_after_optimization,
                close_to_tray: settings.close_to_the_notification_area,
                tray_config: settings.tray_icon,
                hotkey: settings.hotkey,
                loc,
                pending_hide_after_opt: false,
                pending_close_after_opt: false,
            }),
            stop_flag: AtomicBool::new(false),
            wake: Condvar::new(),
        }
    }
}

/// Launches the `eframe` desktop GUI and blocks until the application exits.
pub fn run_gui(settings: Settings, os: OsVersion) -> Result<(), String> {
    let icon_data = eframe::icon_data::from_png_bytes(APP_ICON_PNG)
        .map_err(|e| format!("Failed to decode embedded app icon: {e}"))?;
    let icon_for_app = icon_data.clone();

    let title = window_title(settings.compact_mode);
    let scale = font_scale(settings.font_size);
    let initial_size =
        target_window_size(settings.compact_mode, settings.show_virtual_memory, scale);

    let mut viewport = ViewportBuilder::default()
        .with_title(&title)
        .with_icon(Arc::new(icon_data))
        .with_decorations(false)
        .with_resizable(true)
        .with_min_inner_size(egui::vec2(380.0, 145.0))
        .with_inner_size(initial_size)
        .with_visible(!settings.start_minimized);

    if settings.always_on_top {
        viewport = viewport.with_always_on_top();
    }

    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        Constants::APP_TITLE,
        options,
        Box::new(move |cc| {
            let app = WinMemoryCleanerApp::new(cc, settings, os, icon_for_app)
                .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { e.into() })?;
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| format!("GUI error: {e}"))
}

struct WinMemoryCleanerApp {
    settings: Settings,
    loc: Localization,
    theme_kind: ThemeKind,
    theme: ThemePalette,
    os: OsVersion,
    exe_path: Option<PathBuf>,
    tray: TrayHotkeyHandle,
    tray_rx: mpsc::Receiver<TrayEvent>,
    shared: Arc<SharedMonitorState>,
    monitor_handle: Option<JoinHandle<()>>,
    icon_data: egui::IconData,
    icon_texture: Option<egui::TextureHandle>,
    running_processes: Vec<String>,
    selected_process: Option<String>,
    is_hotkey_valid: bool,
    hotkey_ok: Arc<AtomicBool>,
    power_resuming: Arc<AtomicBool>,
    window_visible: bool,
    force_exit: bool,
    show_reset_modal: bool,
    show_donate_modal: bool,
    last_applied_font_size: f64,
    last_applied_theme: Option<ThemeKind>,
    last_requested_size: Option<Vec2>,
    last_update_check: Option<Instant>,
    latest_release_tag: Arc<Mutex<Option<String>>>,
    update_check_in_flight: Arc<AtomicBool>,
    ctx: egui::Context,
}

impl WinMemoryCleanerApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        mut settings: Settings,
        os: OsVersion,
        icon_data: egui::IconData,
    ) -> Result<Self, String> {
        settings.memory_areas = os.clamp_areas(settings.memory_areas);
        let loc = Localization::load(&settings.language);
        let theme_kind = ThemeKind::Dark;
        let theme = load_theme(theme_kind);
        let initial_memory = memory_win32::get_memory_info().unwrap_or_default();

        let repaint_ctx = cc.egui_ctx.clone();
        let (tray, tray_rx) = TrayHotkeyHandle::spawn(move || repaint_ctx.request_repaint())?;

        tray.set_labels(&loc.optimize, &loc.exit, &loc.optimizing);
        push_tray_update(&tray, &initial_memory, &loc, &settings, false);

        if settings.hotkey.enabled && os.has_hotkey_manager {
            tray.set_hotkey(true, settings.hotkey.modifiers, settings.hotkey.vk);
        }

        let shared = Arc::new(SharedMonitorState::new(
            &settings,
            &os,
            loc.clone(),
            initial_memory,
        ));
        let monitor_handle = Some(spawn_monitor_thread(
            Arc::clone(&shared),
            tray.clone(),
            os,
            cc.egui_ctx.clone(),
        ));

        let exe_path = std::env::current_exe().ok();
        let running_processes = filter_processes(
            memory_win32::list_running_processes(),
            &settings.process_exclusion_list,
        );
        let selected_process = running_processes.first().cloned();

        let mut app = Self {
            window_visible: !settings.start_minimized,
            settings,
            loc,
            theme_kind,
            theme,
            os,
            exe_path,
            tray,
            tray_rx,
            shared,
            monitor_handle,
            icon_data,
            icon_texture: None,
            running_processes,
            selected_process,
            is_hotkey_valid: true,
            hotkey_ok: Arc::new(AtomicBool::new(true)),
            power_resuming: Arc::new(AtomicBool::new(false)),
            force_exit: false,
            show_reset_modal: false,
            show_donate_modal: false,
            last_applied_font_size: 0.0,
            last_applied_theme: None,
            last_requested_size: None,
            last_update_check: None,
            latest_release_tag: Arc::new(Mutex::new(None)),
            update_check_in_flight: Arc::new(AtomicBool::new(false)),
            ctx: cc.egui_ctx.clone(),
        };

        app.sync_visuals_and_font(&cc.egui_ctx);
        app.maybe_trigger_update_check();
        Ok(app)
    }

    fn sync_visuals_and_font(&mut self, ctx: &egui::Context) {
        if self.last_applied_theme != Some(self.theme_kind) {
            self.theme = load_theme(self.theme_kind);
            let visuals = build_visuals(self.theme_kind, &self.theme);
            let egui_theme = match self.theme_kind {
                ThemeKind::Dark => egui::Theme::Dark,
                ThemeKind::Light => egui::Theme::Light,
            };
            ctx.set_theme(egui_theme);
            ctx.set_visuals_of(egui_theme, visuals);
            self.last_applied_theme = Some(self.theme_kind);
        }

        if (self.last_applied_font_size - self.settings.font_size).abs() > 0.01 {
            let fs = self.settings.font_size as f32;
            ctx.all_styles_mut(|style| {
                style
                    .text_styles
                    .insert(TextStyle::Body, FontId::proportional(fs));
                style
                    .text_styles
                    .insert(TextStyle::Button, FontId::proportional(fs));
                style
                    .text_styles
                    .insert(TextStyle::Small, FontId::proportional((fs - 2.0).max(10.0)));
                style
                    .text_styles
                    .insert(TextStyle::Heading, FontId::proportional(fs + 2.0));
                style
                    .text_styles
                    .insert(TextStyle::Monospace, FontId::monospace(fs));
                style.spacing.item_spacing = Vec2::new(6.0, 5.0);
                style.spacing.button_padding = Vec2::new(8.0, 4.0);
            });
            self.last_applied_font_size = self.settings.font_size;
        }
    }

    fn sync_shared_settings(&self) {
        if let Ok(mut snap) = self.shared.snapshot.lock() {
            snap.auto_opt_interval_hours = self.settings.auto_optimization_interval;
            snap.auto_opt_low_mem_pct = self.settings.auto_optimization_memory_usage;
            snap.areas = self.os.clamp_areas(self.settings.memory_areas);
            snap.exclusions = self.settings.process_exclusion_list.clone();
            snap.priority = self.settings.run_on_priority;
            snap.show_notifications = self.settings.show_optimization_notifications;
            snap.show_virtual_memory = self.settings.show_virtual_memory;
            snap.close_after_optimization = self.settings.close_after_optimization;
            snap.close_to_tray = self.settings.close_to_the_notification_area;
            snap.tray_config = self.settings.tray_icon;
            snap.hotkey = self.settings.hotkey;
            snap.loc = self.loc.clone();
        }
    }

    fn save_and_sync(&self) {
        if let Err(e) = self.settings.save() {
            memory_win32::log_event(LogLevel::Error, &format!("Failed to save settings: {e}"));
        }
        self.sync_shared_settings();
    }

    fn refresh_tray(&self) {
        if let Ok(snap) = self.shared.snapshot.lock() {
            push_tray_update(
                &self.tray,
                &snap.memory,
                &self.loc,
                &self.settings,
                snap.is_optimizing,
            );
        }
    }

    fn refresh_processes(&mut self) {
        self.running_processes = filter_processes(
            memory_win32::list_running_processes(),
            &self.settings.process_exclusion_list,
        );
        let valid_selected = self
            .selected_process
            .as_ref()
            .is_some_and(|sel| self.running_processes.iter().any(|p| p == sel));
        if !valid_selected {
            self.selected_process = self.running_processes.first().cloned();
        }
    }

    fn trigger_optimize(&self, reason: OptimizationReason) {
        spawn_optimization_worker(
            Arc::clone(&self.shared),
            self.tray.clone(),
            self.os,
            reason,
            self.ctx.clone(),
        );
    }

    fn apply_language(&mut self, code: &str, ctx: &egui::Context) {
        if self.settings.language.eq_ignore_ascii_case(code) {
            return;
        }
        self.settings.language = code.to_string();
        self.loc = Localization::load(code);
        self.tray
            .set_labels(&self.loc.optimize, &self.loc.exit, &self.loc.optimizing);
        self.save_and_sync();
        self.refresh_tray();
        self.last_requested_size = None;
        ctx.request_repaint();
    }

    fn perform_reset(&mut self, ctx: &egui::Context) {
        self.settings.reset(true);
        self.settings.auto_update = false;
        self.settings.memory_areas = self.os.clamp_areas(self.settings.memory_areas);
        self.theme_kind = ThemeKind::Dark;
        self.last_applied_theme = None;
        self.last_applied_font_size = 0.0;
        self.last_requested_size = None;

        memory_win32::set_process_priority(self.settings.run_on_priority);
        if let Some(exe) = &self.exe_path {
            let _ = memory_win32::set_start_menu_shortcut(
                self.settings.create_start_menu_shortcut,
                Constants::APP_TITLE,
                exe,
            );
            let _ = memory_win32::set_run_on_startup(
                self.settings.run_on_startup,
                Constants::APP_TITLE,
                exe,
            );
        }

        if self.os.has_hotkey_manager {
            self.tray.set_hotkey(
                self.settings.hotkey.enabled,
                self.settings.hotkey.modifiers,
                self.settings.hotkey.vk,
            );
        }
        self.is_hotkey_valid = true;

        self.save_and_sync();
        self.refresh_processes();
        self.refresh_tray();
        self.sync_visuals_and_font(ctx);

        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::Title(window_title(
            self.settings.compact_mode,
        )));
    }

    fn maybe_trigger_update_check(&mut self) {
        if !self.settings.auto_update || !self.os.is_windows_vista_or_greater {
            return;
        }
        let due = self.last_update_check.is_none_or(|t| {
            t.elapsed() >= Duration::from_secs(Constants::AUTO_UPDATE_INTERVAL_HOURS * 3600)
        });
        if !due || self.update_check_in_flight.swap(true, Ordering::AcqRel) {
            return;
        }

        self.last_update_check = Some(Instant::now());
        let in_flight = Arc::clone(&self.update_check_in_flight);
        let latest_slot = Arc::clone(&self.latest_release_tag);
        let tray = self.tray.clone();
        let ctx = self.ctx.clone();

        thread::Builder::new()
            .name("wmc-update-check".into())
            .spawn(move || {
                // shortcut: notifies user of a newer GitHub release tag via WinHTTP instead of silently replacing the running exe; upgrade to a signed self-updater when binary releases are published.
                if let Some(tag) = fetch_latest_release_tag()
                    && is_newer_version(&tag, Constants::APP_VERSION)
                {
                    if let Ok(mut guard) = latest_slot.lock() {
                        *guard = Some(tag.clone());
                    }
                    let msg = format!(
                        "New version available: v{tag}\n{}/releases/latest",
                        Constants::REPO_URL
                    );
                    tray.show_balloon(Constants::APP_TITLE, msg, NotificationLevel::Information);
                    ctx.request_repaint();
                }
                in_flight.store(false, Ordering::Release);
            })
            .ok();
    }

    fn handle_tray_events(&mut self, ctx: &egui::Context) {
        while let Ok(evt) = self.tray_rx.try_recv() {
            match evt {
                TrayEvent::ToggleWindow => {
                    self.window_visible = !self.window_visible;
                    ctx.send_viewport_cmd(ViewportCommand::Visible(self.window_visible));
                    if self.window_visible {
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                    }
                }
                TrayEvent::TriggerOptimize => {
                    self.trigger_optimize(OptimizationReason::Manual);
                }
                TrayEvent::ExitApp => {
                    self.force_exit = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                TrayEvent::HotkeyRegisterResult(ok) => {
                    self.is_hotkey_valid = ok;
                    self.hotkey_ok.store(ok, Ordering::Release);
                    let resuming = self.power_resuming.load(Ordering::Acquire);
                    if !resuming && !ok && self.settings.hotkey.enabled {
                        let msg = self
                            .loc
                            .format_hotkey_in_use(&self.settings.hotkey.format_display());
                        memory_win32::log_event(LogLevel::Warning, &msg);
                        self.tray.show_balloon(
                            Constants::APP_TITLE,
                            msg,
                            NotificationLevel::Warning,
                        );
                    } else if ok {
                        self.save_and_sync();
                    }
                }
                TrayEvent::PowerResume => {
                    self.handle_power_resume();
                }
            }
        }
    }

    fn handle_power_resume(&self) {
        let has_hotkey = self.os.has_hotkey_manager;
        let tray = self.tray.clone();
        let shared = Arc::clone(&self.shared);
        let hotkey_ok = Arc::clone(&self.hotkey_ok);
        let resuming = Arc::clone(&self.power_resuming);
        let ctx = self.ctx.clone();

        resuming.store(true, Ordering::Release);
        thread::Builder::new()
            .name("wmc-power-resume".into())
            .spawn(move || {
                // Delay matches upstream App.xaml.cs so desktop/shell input settles after wake.
                thread::sleep(Duration::from_secs(5));
                if has_hotkey {
                    for attempt in 0..3 {
                        let hotkey = shared.snapshot.lock().map(|s| s.hotkey).unwrap_or_default();
                        if !hotkey.enabled {
                            break;
                        }
                        hotkey_ok.store(false, Ordering::Release);
                        tray.set_hotkey(true, hotkey.modifiers, hotkey.vk);
                        thread::sleep(Duration::from_millis(500));
                        if hotkey_ok.load(Ordering::Acquire) {
                            break;
                        }
                        if attempt < 2 {
                            thread::sleep(Duration::from_secs(5));
                        }
                    }
                }
                if let Ok(mem) = memory_win32::get_memory_info()
                    && let Ok(mut snap) = shared.snapshot.lock()
                {
                    snap.memory = mem;
                    let virt = snap
                        .show_virtual_memory
                        .then_some(snap.loc.virtual_memory.clone());
                    tray.update_tray(
                        mem.physical.used.percentage,
                        mem.virtual_mem.used.percentage,
                        &snap.loc.physical_memory,
                        virt,
                        snap.is_optimizing,
                        snap.tray_config,
                    );
                }
                resuming.store(false, Ordering::Release);
                ctx.request_repaint();
            })
            .ok();
    }

    fn render_header(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let icon_tex = self.icon_texture.get_or_insert_with(|| {
            ctx.load_texture(
                "wmc-app-icon",
                egui::ColorImage::from(&self.icon_data),
                egui::TextureOptions::LINEAR,
            )
        });
        let icon_id = icon_tex.id();
        let title_str = window_title(self.settings.compact_mode);
        let latest_tag = self.latest_release_tag.lock().ok().and_then(|g| g.clone());

        ui.horizontal(|ui| {
            let icon_resp =
                ui.add(egui::Image::new((icon_id, Vec2::splat(18.0))).sense(Sense::drag()));
            let title_resp =
                ui.add(egui::Label::new(RichText::new(&title_str).strong()).sense(Sense::drag()));
            if icon_resp.drag_started_by(PointerButton::Primary)
                || title_resp.drag_started_by(PointerButton::Primary)
            {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }

            if let Some(tag) = latest_tag {
                let url = format!("{}/releases/latest", Constants::REPO_URL);
                ui.hyperlink_to(
                    RichText::new(format!("v{tag} ↗"))
                        .small()
                        .color(to_color32(self.theme.accent)),
                    url,
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("✕").on_hover_text(&self.loc.close).clicked() {
                    if self.settings.close_to_the_notification_area {
                        self.window_visible = false;
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                    } else {
                        self.force_exit = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }

                if ui.button("—").on_hover_text(&self.loc.minimize).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }

                let compact_glyph = if self.settings.compact_mode {
                    "▾"
                } else {
                    "▴"
                };
                let compact_tip = if self.settings.compact_mode {
                    &self.loc.expand
                } else {
                    &self.loc.collapse
                };
                if ui
                    .button(compact_glyph)
                    .on_hover_text(compact_tip)
                    .clicked()
                {
                    self.settings.compact_mode = !self.settings.compact_mode;
                    self.save_and_sync();
                    self.last_requested_size = None;
                    ctx.send_viewport_cmd(ViewportCommand::Title(window_title(
                        self.settings.compact_mode,
                    )));
                }

                if !self.settings.compact_mode {
                    let theme_label = match self.theme_kind {
                        ThemeKind::Dark => "☀",
                        ThemeKind::Light => "🌙",
                    };
                    if ui
                        .button(theme_label)
                        .on_hover_text("Dark / Light")
                        .clicked()
                    {
                        self.theme_kind = self.theme_kind.toggle();
                    }

                    ui.menu_button("?", |ui| {
                        if ui.button(&self.loc.about).clicked() {
                            ctx.open_url(OpenUrl::new_tab(Constants::ABOUT_URL));
                            ui.close();
                        }
                        if ui.button(&self.loc.reset).clicked() {
                            self.show_reset_modal = true;
                            ui.close();
                        }
                        ui.separator();
                        let mode_text = match self.theme_kind {
                            ThemeKind::Dark => "Light theme",
                            ThemeKind::Light => "Dark theme",
                        };
                        if ui.button(mode_text).clicked() {
                            self.theme_kind = self.theme_kind.toggle();
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(&self.loc.donate).clicked() {
                            self.show_donate_modal = true;
                            ui.close();
                        }
                    })
                    .response
                    .on_hover_text(&self.loc.help);
                }

                let spacer = ui.available_size();
                if spacer.x > 0.0 {
                    let drag_resp = ui.allocate_response(spacer, Sense::drag());
                    if drag_resp.drag_started_by(PointerButton::Primary) {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                }
            });
        });
    }

    fn render_settings_group(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let loc_settings = self.loc.settings.clone();
        let theme = self.theme;
        group_box(ui, &theme, &loc_settings, |ui| {
            ui.horizontal(|ui| {
                ui.label("🌐");
                let current_label = find_language(&self.settings.language)
                    .map(|l| l.display_label)
                    .unwrap_or("English");
                let mut picked: Option<&'static str> = None;
                ComboBox::from_id_salt("wmc-lang-combo")
                    .selected_text(current_label)
                    .width(ui.available_width().max(160.0))
                    .truncate()
                    .show_ui(ui, |ui| {
                        for lang in SUPPORTED_LANGUAGES {
                            let selected = self.settings.language.eq_ignore_ascii_case(lang.code);
                            if ui.selectable_label(selected, lang.display_label).clicked() {
                                picked = Some(lang.code);
                            }
                        }
                    });
                if let Some(code) = picked {
                    self.apply_language(code, ctx);
                }
            });

            ui.horizontal(|ui| {
                ui.label(RichText::new("Aa").strong());
                let mut fs = self.settings.font_size.round() as i32;
                let resp = ui.add(egui::Slider::new(&mut fs, 12..=18).integer());
                if resp.changed() {
                    self.settings.font_size = f64::from(fs);
                    self.last_requested_size = None;
                }
                if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                    self.save_and_sync();
                }
            });

            // Sorted alphabetically by localized display name, matching MainViewModel.SettingItems.
            #[derive(Clone, Copy)]
            enum SettingId {
                AlwaysOnTop,
                AutoUpdate,
                CloseAfterOptimization,
                CloseToNotificationArea,
                CreateStartMenuShortcut,
                RunOnLowPriority,
                RunOnStartup,
                ShowOptimizationNotifications,
                ShowVirtualMemory,
                StartMinimized,
            }

            let mut entries = [
                (
                    SettingId::AlwaysOnTop,
                    self.loc.always_on_top.clone(),
                    self.settings.always_on_top,
                    true,
                ),
                (
                    SettingId::AutoUpdate,
                    self.loc.auto_update.clone(),
                    self.settings.auto_update,
                    self.os.is_windows_vista_or_greater,
                ),
                (
                    SettingId::CloseAfterOptimization,
                    self.loc.close_after_optimization.clone(),
                    self.settings.close_after_optimization,
                    true,
                ),
                (
                    SettingId::CloseToNotificationArea,
                    self.loc.close_to_the_notification_area.clone(),
                    self.settings.close_to_the_notification_area,
                    true,
                ),
                (
                    SettingId::CreateStartMenuShortcut,
                    self.loc.create_start_menu_shortcut.clone(),
                    self.settings.create_start_menu_shortcut,
                    true,
                ),
                (
                    SettingId::RunOnLowPriority,
                    self.loc.run_on_low_priority.clone(),
                    self.settings.run_on_priority == Priority::Low,
                    true,
                ),
                (
                    SettingId::RunOnStartup,
                    self.loc.run_on_startup.clone(),
                    self.settings.run_on_startup,
                    true,
                ),
                (
                    SettingId::ShowOptimizationNotifications,
                    self.loc.show_optimization_notifications.clone(),
                    self.settings.show_optimization_notifications,
                    true,
                ),
                (
                    SettingId::ShowVirtualMemory,
                    self.loc.show_virtual_memory.clone(),
                    self.settings.show_virtual_memory,
                    true,
                ),
                (
                    SettingId::StartMinimized,
                    self.loc.start_minimized.clone(),
                    self.settings.start_minimized,
                    true,
                ),
            ];
            entries.sort_by_key(|a| a.1.to_lowercase());

            for (id, label, mut checked, enabled) in entries {
                let changed = ui
                    .add_enabled(enabled, egui::Checkbox::new(&mut checked, label))
                    .changed();
                if !changed {
                    continue;
                }
                match id {
                    SettingId::AlwaysOnTop => {
                        self.settings.always_on_top = checked;
                        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if checked {
                            WindowLevel::AlwaysOnTop
                        } else {
                            WindowLevel::Normal
                        }));
                    }
                    SettingId::AutoUpdate => {
                        self.settings.auto_update = checked && self.os.is_windows_vista_or_greater;
                        if self.settings.auto_update {
                            self.last_update_check = None;
                            self.maybe_trigger_update_check();
                        }
                    }
                    SettingId::CloseAfterOptimization => {
                        self.settings.close_after_optimization = checked;
                    }
                    SettingId::CloseToNotificationArea => {
                        self.settings.close_to_the_notification_area = checked;
                    }
                    SettingId::CreateStartMenuShortcut => {
                        self.settings.create_start_menu_shortcut = checked;
                        if let Some(exe) = &self.exe_path {
                            let _ = memory_win32::set_start_menu_shortcut(
                                checked,
                                Constants::APP_TITLE,
                                exe,
                            );
                        }
                    }
                    SettingId::RunOnLowPriority => {
                        self.settings.run_on_priority = if checked {
                            Priority::Low
                        } else {
                            Priority::Normal
                        };
                        memory_win32::set_process_priority(self.settings.run_on_priority);
                    }
                    SettingId::RunOnStartup => {
                        self.settings.run_on_startup = checked;
                        if let Some(exe) = &self.exe_path
                            && let Err(e) =
                                memory_win32::set_run_on_startup(checked, Constants::APP_TITLE, exe)
                        {
                            memory_win32::log_event(LogLevel::Error, &e);
                        }
                    }
                    SettingId::ShowOptimizationNotifications => {
                        self.settings.show_optimization_notifications = checked;
                    }
                    SettingId::ShowVirtualMemory => {
                        self.settings.show_virtual_memory = checked;
                        self.last_requested_size = None;
                        self.save_and_sync();
                        self.refresh_tray();
                        continue;
                    }
                    SettingId::StartMinimized => {
                        self.settings.start_minimized = checked;
                    }
                }
                self.save_and_sync();
            }
        });
    }

    fn render_memory_areas_group(&mut self, ui: &mut Ui) {
        let header = self.loc.memory_areas.clone();
        let theme = self.theme;
        group_box(ui, &theme, &header, |ui| {
            let mut areas = [
                (
                    MemoryArea::COMBINED_PAGE_LIST,
                    self.loc.combined_page_list.clone(),
                    self.os.has_combined_page_list,
                ),
                (
                    MemoryArea::MODIFIED_FILE_CACHE,
                    self.loc.modified_file_cache.clone(),
                    self.os.has_modified_file_cache,
                ),
                (
                    MemoryArea::MODIFIED_PAGE_LIST,
                    self.loc.modified_page_list.clone(),
                    self.os.has_modified_page_list,
                ),
                (
                    MemoryArea::REGISTRY_CACHE,
                    self.loc.registry_cache.clone(),
                    self.os.has_registry_hive,
                ),
                (
                    MemoryArea::STANDBY_LIST,
                    self.loc.standby_list.clone(),
                    self.os.has_standby_list,
                ),
                (
                    MemoryArea::STANDBY_LIST_LOW_PRIORITY,
                    self.loc.standby_list_low_priority.clone(),
                    self.os.has_standby_list,
                ),
                (
                    MemoryArea::SYSTEM_FILE_CACHE,
                    self.loc.system_file_cache.clone(),
                    self.os.has_system_file_cache,
                ),
                (
                    MemoryArea::WORKING_SET,
                    self.loc.working_set.clone(),
                    self.os.has_working_set,
                ),
            ];
            areas.sort_by_key(|a| a.1.to_lowercase());

            for (area, label, enabled) in areas {
                let mut checked = enabled && self.settings.memory_areas.contains(area);
                if ui
                    .add_enabled(enabled, egui::Checkbox::new(&mut checked, label))
                    .changed()
                {
                    self.settings.memory_areas.toggle(area);
                    self.settings.memory_areas = self.os.clamp_areas(self.settings.memory_areas);
                    self.save_and_sync();
                }
            }
        });
    }

    fn render_hotkey_group(&mut self, ui: &mut Ui) {
        if !self.os.has_hotkey_manager {
            return;
        }
        let header = self.loc.optimization_hotkey.clone();
        let theme = self.theme;
        group_box(ui, &theme, &header, |ui| {
            ui.horizontal(|ui| {
                let mut enabled = self.settings.hotkey.enabled;
                let mut changed_hotkey = false;

                if ui.checkbox(&mut enabled, "").changed() {
                    self.settings.hotkey.enabled = enabled;
                    if !enabled {
                        self.is_hotkey_valid = true;
                    }
                    self.save_and_sync();
                    changed_hotkey = true;
                }

                ui.add_enabled_ui(self.settings.hotkey.enabled, |ui| {
                    let mod_label = HOTKEY_MODIFIER_OPTIONS
                        .iter()
                        .find(|(bits, _)| *bits == self.settings.hotkey.modifiers)
                        .map(|(_, label)| *label)
                        .unwrap_or("CTRL + SHIFT");

                    ComboBox::from_id_salt("wmc-hotkey-mods")
                        .selected_text(mod_label)
                        .width(115.0)
                        .show_ui(ui, |ui| {
                            for &(bits, label) in HOTKEY_MODIFIER_OPTIONS {
                                if ui
                                    .selectable_label(self.settings.hotkey.modifiers == bits, label)
                                    .clicked()
                                {
                                    self.settings.hotkey.modifiers = bits;
                                    changed_hotkey = true;
                                }
                            }
                        });

                    ui.label("+");

                    let key_label = HotkeyConfig::vk_name(self.settings.hotkey.vk);
                    ComboBox::from_id_salt("wmc-hotkey-key")
                        .selected_text(key_label)
                        .width(56.0)
                        .show_ui(ui, |ui| {
                            for &(vk, label) in HOTKEY_KEY_OPTIONS {
                                if ui
                                    .selectable_label(self.settings.hotkey.vk == vk, label)
                                    .clicked()
                                {
                                    self.settings.hotkey.vk = vk;
                                    changed_hotkey = true;
                                }
                            }
                        });
                });

                if self.settings.hotkey.enabled && !self.is_hotkey_valid {
                    ui.label(
                        RichText::new(&self.loc.invalid)
                            .color(to_color32(theme.memory_bar_indicator_background)),
                    );
                }

                if changed_hotkey {
                    self.sync_shared_settings();
                    self.tray.set_hotkey(
                        self.settings.hotkey.enabled,
                        self.settings.hotkey.modifiers,
                        self.settings.hotkey.vk,
                    );
                }
            });
        });
    }

    fn render_tray_group(&mut self, ui: &mut Ui) {
        let header = self.loc.tray_icon.clone();
        let theme = self.theme;
        group_box(ui, &theme, &header, |ui| {
            let mut tray_changed = false;

            if ui
                .checkbox(
                    &mut self.settings.tray_icon.optimize_on_middle_click,
                    &self.loc.optimize_on_middle_mouse_click,
                )
                .changed()
            {
                tray_changed = true;
            }
            if ui
                .checkbox(
                    &mut self.settings.tray_icon.show_memory_usage,
                    &self.loc.show_memory_usage,
                )
                .changed()
            {
                tray_changed = true;
            }
            ui.add_enabled_ui(self.settings.tray_icon.show_memory_usage, |ui| {
                if ui
                    .checkbox(
                        &mut self.settings.tray_icon.use_transparent_background,
                        &self.loc.use_transparent_background,
                    )
                    .changed()
                {
                    tray_changed = true;
                }
            });

            ui.add_space(2.0);

            ui.add_enabled_ui(self.settings.tray_icon.show_memory_usage, |ui| {
                ui.add_enabled_ui(!self.settings.tray_icon.use_transparent_background, |ui| {
                    if color_row(
                        ui,
                        "wmc-tray-bg",
                        &self.loc.background,
                        &mut self.settings.tray_icon.background_color,
                    ) {
                        tray_changed = true;
                    }
                });

                if color_row(
                    ui,
                    "wmc-tray-text",
                    &self.loc.text,
                    &mut self.settings.tray_icon.text_color,
                ) {
                    tray_changed = true;
                }

                if color_row(
                    ui,
                    "wmc-tray-opt",
                    &self.loc.optimizing,
                    &mut self.settings.tray_icon.optimizing_color,
                ) {
                    tray_changed = true;
                }

                if threshold_color_row(
                    ui,
                    "wmc-tray-warn",
                    &self.loc.warning_level,
                    &mut self.settings.tray_icon.warning_level,
                    &mut self.settings.tray_icon.warning_color,
                ) {
                    tray_changed = true;
                }

                if threshold_color_row(
                    ui,
                    "wmc-tray-danger",
                    &self.loc.danger_level,
                    &mut self.settings.tray_icon.danger_level,
                    &mut self.settings.tray_icon.danger_color,
                ) {
                    tray_changed = true;
                }
            });

            if tray_changed {
                self.save_and_sync();
                self.refresh_tray();
            }
        });
    }

    fn render_exclusion_group(&mut self, ui: &mut Ui) {
        let header = self.loc.process_exclusion_list.clone();
        let theme = self.theme;
        let list_h = 96.0 * font_scale(self.settings.font_size);

        group_box(ui, &theme, &header, |ui| {
            let mut to_remove: Option<String> = None;
            ScrollArea::vertical()
                .id_salt("wmc-exclusion-scroll")
                .max_height(list_h)
                .min_scrolled_height(list_h)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(list_h);
                    for proc_name in &self.settings.process_exclusion_list {
                        ui.horizontal(|ui| {
                            if ui.button("-").on_hover_text(&self.loc.remove).clicked() {
                                to_remove = Some(proc_name.clone());
                            }
                            ui.label(proc_name);
                        });
                    }
                });

            if let Some(proc_name) = to_remove {
                self.settings.remove_excluded_process(&proc_name);
                self.save_and_sync();
                self.refresh_processes();
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let add_btn_w = 30.0;
                let combo_w = (ui.available_width() - add_btn_w - 6.0).max(120.0);
                let selected_label = self.selected_process.as_deref().unwrap_or("");
                let combo_resp = ComboBox::from_id_salt("wmc-running-procs")
                    .selected_text(selected_label)
                    .width(combo_w)
                    .truncate()
                    .show_ui(ui, |ui| {
                        for proc_name in &self.running_processes {
                            let is_sel =
                                self.selected_process.as_deref() == Some(proc_name.as_str());
                            if ui.selectable_label(is_sel, proc_name).clicked() {
                                self.selected_process = Some(proc_name.clone());
                            }
                        }
                    });
                if combo_resp.response.clicked() {
                    self.refresh_processes();
                }

                let can_add = self.selected_process.is_some();
                if ui
                    .add_enabled(
                        can_add,
                        egui::Button::new("+").min_size(Vec2::new(26.0, 0.0)),
                    )
                    .on_hover_text(&self.loc.add)
                    .clicked()
                    && let Some(proc_name) = self.selected_process.take()
                {
                    self.settings.add_excluded_process(&proc_name);
                    self.save_and_sync();
                    self.refresh_processes();
                }
            });
        });
    }

    fn render_auto_opt_group(&mut self, ui: &mut Ui) {
        let header = self.loc.auto_optimization.clone();
        let theme = self.theme;
        group_box(ui, &theme, &header, |ui| {
            let interval_text = self
                .loc
                .format_every_hour(self.settings.auto_optimization_interval);
            ui.label(interval_text);
            let mut interval = self.settings.auto_optimization_interval;
            let interval_resp = ui.add(egui::Slider::new(&mut interval, 0..=168).integer());
            if interval_resp.changed() {
                self.settings.auto_optimization_interval = interval;
                if let Ok(mut snap) = self.shared.snapshot.lock() {
                    snap.last_interval_opt = Instant::now();
                }
            }
            if interval_resp.drag_stopped() || (interval_resp.changed() && !interval_resp.dragged())
            {
                self.save_and_sync();
            }

            ui.add_space(4.0);

            let below_text = self
                .loc
                .format_below_percent(self.settings.auto_optimization_memory_usage);
            ui.label(below_text);
            let mut threshold = self.settings.auto_optimization_memory_usage;
            let tip = self
                .loc
                .format_auto_opt_interval(Constants::AUTO_OPTIMIZATION_MEMORY_USAGE_INTERVAL_MINS);
            let threshold_resp = ui
                .add(egui::Slider::new(&mut threshold, 0..=100).integer())
                .on_hover_text(tip);
            if threshold_resp.changed() {
                self.settings.auto_optimization_memory_usage = threshold;
                if let Ok(mut snap) = self.shared.snapshot.lock() {
                    snap.last_low_mem_opt = Instant::now();
                }
            }
            if threshold_resp.drag_stopped()
                || (threshold_resp.changed() && !threshold_resp.dragged())
            {
                self.save_and_sync();
            }
        });
    }

    fn render_footer(&self, ui: &mut Ui) {
        let (memory, is_optimizing, step, total, step_key) = self
            .shared
            .snapshot
            .lock()
            .map(|s| {
                (
                    s.memory,
                    s.is_optimizing,
                    s.progress_step,
                    s.progress_total.max(1),
                    s.progress_key.clone(),
                )
            })
            .unwrap_or_default();

        render_memory_bar_group(
            ui,
            &self.theme,
            &self.loc,
            &self.loc.physical_memory,
            &memory.physical,
        );

        if self.settings.show_virtual_memory {
            ui.add_space(4.0);
            render_memory_bar_group(
                ui,
                &self.theme,
                &self.loc,
                &self.loc.virtual_memory,
                &memory.virtual_mem,
            );
        }

        ui.add_space(6.0);
        let full_w = ui.available_width();
        let btn_h = (28.0 * font_scale(self.settings.font_size)).round();
        if is_optimizing {
            let frac = (f32::from(step) / f32::from(total)).clamp(0.0, 1.0);
            let pct = ((u16::from(step) * 100) / u16::from(total)).min(100);
            let step_name = localized_step_name(&self.loc, &step_key);
            let text = format!("{step_name}   {step} / {total} ({pct}%)");
            ui.add(
                egui::ProgressBar::new(frac)
                    .desired_width(full_w)
                    .desired_height(btn_h)
                    .fill(to_color32(self.theme.accent))
                    .corner_radius(3.0)
                    .text(text),
            );
        } else {
            let can_optimize = !self.os.clamp_areas(self.settings.memory_areas).is_empty();
            let clicked = ui
                .add_enabled_ui(can_optimize, |ui| {
                    ui.add_sized([full_w, btn_h], egui::Button::new(&self.loc.optimize))
                        .clicked()
                })
                .inner;
            if clicked {
                self.trigger_optimize(OptimizationReason::Manual);
            }
        }
    }

    fn render_modals(&mut self, ctx: &egui::Context) {
        if self.show_reset_modal {
            let modal_frame = Frame::popup(&ctx.global_style())
                .fill(to_color32(self.theme.primary_background))
                .stroke(Stroke::new(1.0, to_color32(self.theme.primary_border)))
                .corner_radius(8.0)
                .inner_margin(16.0);

            let resp = Modal::new(Id::unique("wmc-reset-modal"))
                .frame(modal_frame)
                .show(ctx, |ui| {
                    ui.set_max_width(340.0);
                    ui.label(&self.loc.reset_confirmation);
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(&self.loc.yes).clicked() {
                            self.perform_reset(ctx);
                            self.show_reset_modal = false;
                        }
                        if ui.button(&self.loc.no).clicked() {
                            self.show_reset_modal = false;
                        }
                    });
                });
            if resp.should_close() {
                self.show_reset_modal = false;
            }
        }

        if self.show_donate_modal {
            let modal_frame = Frame::popup(&ctx.global_style())
                .fill(to_color32(self.theme.primary_background))
                .stroke(Stroke::new(1.0, to_color32(self.theme.primary_border)))
                .corner_radius(8.0)
                .inner_margin(16.0);

            let resp = Modal::new(Id::unique("wmc-donate-modal"))
                .frame(modal_frame)
                .show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&self.loc.donation_title).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("✕").on_hover_text(&self.loc.close).clicked() {
                                self.show_donate_modal = false;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    ui.label(&self.loc.donation_message);
                    ui.add_space(12.0);
                    ui.columns(2, |cols| {
                        let btn_size = Vec2::new(cols[0].available_width(), 38.0);
                        if cols[0]
                            .add(egui::Button::new("♥ GitHub Sponsor").min_size(btn_size))
                            .clicked()
                        {
                            ctx.open_url(OpenUrl::new_tab(Constants::DONATION_GITHUB_SPONSOR_URI));
                        }
                        if cols[1]
                            .add(egui::Button::new("☕ Ko-fi").min_size(btn_size))
                            .clicked()
                        {
                            ctx.open_url(OpenUrl::new_tab(Constants::DONATION_KOFI_URI));
                        }
                    });
                    ui.add_space(8.0);
                    ui.columns(2, |cols| {
                        let btn_size = Vec2::new(cols[0].available_width(), 38.0);
                        if cols[0]
                            .add(egui::Button::new("₿ Bitcoin (BTC)").min_size(btn_size))
                            .clicked()
                        {
                            ctx.open_url(OpenUrl::new_tab(Constants::DONATION_BTC_URI));
                        }
                        if cols[1]
                            .add(egui::Button::new("♦ Ethereum (ETH)").min_size(btn_size))
                            .clicked()
                        {
                            ctx.open_url(OpenUrl::new_tab(Constants::DONATION_ETH_URI));
                        }
                    });
                });
            if resp.should_close() {
                self.show_donate_modal = false;
            }
        }
    }
}

impl eframe::App for WinMemoryCleanerApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_tray_events(ctx);

        let (pending_hide, pending_close) = self
            .shared
            .snapshot
            .lock()
            .map(|mut s| {
                (
                    std::mem::take(&mut s.pending_hide_after_opt),
                    std::mem::take(&mut s.pending_close_after_opt),
                )
            })
            .unwrap_or((false, false));

        if pending_close {
            self.force_exit = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if pending_hide {
            self.window_visible = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }

        if ctx.input(|i| i.viewport().close_requested())
            && !self.force_exit
            && self.settings.close_to_the_notification_area
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.window_visible = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }

        self.maybe_trigger_update_check();
    }

    fn clear_color(&self, _visuals: &Visuals) -> [f32; 4] {
        to_color32(self.theme.primary_background).to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.sync_visuals_and_font(&ctx);

        let is_optimizing = self
            .shared
            .snapshot
            .lock()
            .map(|s| s.is_optimizing)
            .unwrap_or(false);

        let bg = to_color32(self.theme.primary_background);
        let border_col = to_color32(self.theme.primary_border);
        let scale = font_scale(self.settings.font_size);

        let header_resp = egui::Panel::top("wmc-header")
            .show_separator_line(false)
            .frame(Frame::new().fill(bg).inner_margin(egui::Margin {
                left: 10,
                right: 10,
                top: 10,
                bottom: 4,
            }))
            .show(ui, |ui| {
                ui.add_enabled_ui(!is_optimizing, |ui| {
                    self.render_header(ui, &ctx);
                });
            });

        let footer_resp = egui::Panel::bottom("wmc-footer")
            .show_separator_line(false)
            .frame(Frame::new().fill(bg).inner_margin(egui::Margin {
                left: 10,
                right: 10,
                top: 4,
                bottom: 10,
            }))
            .show(ui, |ui| {
                self.render_footer(ui);
            });

        let mut body_height = 0.0_f32;
        let central_frame = if self.settings.compact_mode {
            Frame::new().fill(bg)
        } else {
            Frame::new().fill(bg).inner_margin(egui::Margin {
                left: 10,
                right: 10,
                top: 2,
                bottom: 2,
            })
        };
        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ui, |ui| {
                if !self.settings.compact_mode {
                    let scroll_out = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // shortcut: egui does not mirror full RTL widget layouts automatically like WPF FlowDirection; Arabic/Hebrew/Persian text shapes cleanly while keeping standard two-column layout.
                            let inner = ui.add_enabled_ui(!is_optimizing, |ui| {
                                ui.columns(2, |cols| {
                                    cols[0].vertical(|ui| {
                                        self.render_settings_group(ui, &ctx);
                                        ui.add_space(6.0);
                                        self.render_memory_areas_group(ui);
                                        if self.os.has_hotkey_manager {
                                            ui.add_space(6.0);
                                            self.render_hotkey_group(ui);
                                        }
                                    });
                                    cols[1].vertical(|ui| {
                                        self.render_tray_group(ui);
                                        ui.add_space(6.0);
                                        self.render_exclusion_group(ui);
                                        ui.add_space(6.0);
                                        self.render_auto_opt_group(ui);
                                    });
                                });
                            });
                            inner.response.rect.height()
                        });
                    body_height = scroll_out.inner;
                }
            });

        paint_window_border_and_grip(
            &ctx,
            border_col,
            to_color32(self.theme.secondary_disabled),
            !self.settings.compact_mode,
        );
        if !self.show_reset_modal && !self.show_donate_modal {
            handle_border_resize(&ctx);
        }

        self.render_modals(&ctx);

        if self.last_requested_size.is_none() {
            let min_size = if self.settings.compact_mode {
                Vec2::new((380.0 * scale).round(), (160.0 * scale).round())
            } else {
                Vec2::new((560.0 * scale).round(), (360.0 * scale).round())
            };
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(min_size));

            let header_h = header_resp.response.rect.height();
            let footer_h = footer_resp.response.rect.height();
            let raw_h = header_h
                + footer_h
                + if self.settings.compact_mode {
                    18.0
                } else {
                    body_height + 24.0
                };
            if raw_h > 0.0 {
                let max_h = ctx
                    .input(|i| i.viewport().monitor_size)
                    .map(|m| (m.y - 48.0).max(400.0))
                    .unwrap_or(920.0);
                let target_w = target_window_size(
                    self.settings.compact_mode,
                    self.settings.show_virtual_memory,
                    scale,
                )
                .x;
                let target_h = raw_h.ceil().clamp(min_size.y, max_h);
                let target = Vec2::new(target_w, target_h);
                if (ctx.content_rect().width() - target_w).abs() <= 20.0 {
                    self.last_requested_size = Some(target);
                }
                if let (Some(monitor), Some(outer)) = ctx.input(|i| {
                    let vp = i.viewport();
                    (vp.monitor_size, vp.outer_rect)
                }) {
                    let clamped_x = outer
                        .min
                        .x
                        .min((monitor.x - target_w - 12.0).max(0.0))
                        .max(0.0);
                    let clamped_y = outer
                        .min
                        .y
                        .min((monitor.y - target_h - 48.0).max(0.0))
                        .max(0.0);
                    if (clamped_x - outer.min.x).abs() > 2.0
                        || (clamped_y - outer.min.y).abs() > 2.0
                    {
                        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(
                            clamped_x, clamped_y,
                        )));
                    }
                }
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(target));
                ctx.request_repaint();
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shared.stop_flag.store(true, Ordering::Release);
        self.shared.wake.notify_all();
        if let Some(handle) = self.monitor_handle.take() {
            let _ = handle.join();
        }
        self.tray.shutdown();
    }
}

fn spawn_monitor_thread(
    shared: Arc<SharedMonitorState>,
    tray: TrayHotkeyHandle,
    os: OsVersion,
    ctx: egui::Context,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("wmc-monitor".into())
        .spawn(move || {
            let mut auto_opt_check_at = Instant::now();
            loop {
                if shared.stop_flag.load(Ordering::Acquire) {
                    break;
                }

                if let Ok(mem) = memory_win32::get_memory_info() {
                    let mut trigger_reason: Option<OptimizationReason> = None;

                    if let Ok(mut snap) = shared.snapshot.lock() {
                        snap.memory = mem;
                        let virt = snap
                            .show_virtual_memory
                            .then_some(snap.loc.virtual_memory.clone());
                        tray.update_tray(
                            mem.physical.used.percentage,
                            mem.virtual_mem.used.percentage,
                            &snap.loc.physical_memory,
                            virt,
                            snap.is_optimizing,
                            snap.tray_config,
                        );

                        if auto_opt_check_at.elapsed() >= Duration::from_secs(60)
                            && !snap.is_optimizing
                            && !snap.areas.is_empty()
                        {
                            auto_opt_check_at = Instant::now();
                            if snap.auto_opt_interval_hours > 0
                                && snap.last_interval_opt.elapsed()
                                    >= Duration::from_secs(
                                        snap.auto_opt_interval_hours as u64 * 3600,
                                    )
                            {
                                snap.last_interval_opt = Instant::now();
                                trigger_reason = Some(OptimizationReason::Schedule);
                            } else if snap.auto_opt_low_mem_pct > 0
                                && i32::from(mem.physical.free.percentage)
                                    < snap.auto_opt_low_mem_pct
                                && snap.last_low_mem_opt.elapsed()
                                    >= Duration::from_secs(
                                        u64::from(
                                            Constants::AUTO_OPTIMIZATION_MEMORY_USAGE_INTERVAL_MINS,
                                        ) * 60,
                                    )
                            {
                                snap.last_low_mem_opt = Instant::now();
                                trigger_reason = Some(OptimizationReason::LowMemory);
                            }
                        }
                    }

                    if let Some(reason) = trigger_reason {
                        spawn_optimization_worker(
                            Arc::clone(&shared),
                            tray.clone(),
                            os,
                            reason,
                            ctx.clone(),
                        );
                    }
                    ctx.request_repaint();
                }

                let Ok(guard) = shared.snapshot.lock() else {
                    break;
                };
                if shared.stop_flag.load(Ordering::Acquire) {
                    break;
                }
                let _ = shared.wake.wait_timeout(guard, Duration::from_secs(5));
            }
        })
        .expect("failed to spawn monitor thread")
}

fn spawn_optimization_worker(
    shared: Arc<SharedMonitorState>,
    tray: TrayHotkeyHandle,
    os: OsVersion,
    reason: OptimizationReason,
    ctx: egui::Context,
) {
    let (areas, exclusions, priority, loc_snap, tray_cfg, mem_before) = {
        let Ok(mut snap) = shared.snapshot.lock() else {
            return;
        };
        if snap.is_optimizing || snap.areas.is_empty() {
            return;
        }
        let total_steps = snap.areas.count_areas().saturating_add(1);
        snap.is_optimizing = true;
        snap.progress_step = 0;
        snap.progress_total = total_steps;
        snap.progress_key = String::new();
        let virt = snap
            .show_virtual_memory
            .then_some(snap.loc.virtual_memory.clone());
        tray.update_tray(
            snap.memory.physical.used.percentage,
            snap.memory.virtual_mem.used.percentage,
            &snap.loc.physical_memory,
            virt,
            true,
            snap.tray_config,
        );
        (
            snap.areas,
            snap.exclusions.clone(),
            snap.priority,
            snap.loc.clone(),
            snap.tray_config,
            snap.memory,
        )
    };
    ctx.request_repaint();

    let _ = thread::Builder::new()
        .name("wmc-optimize".into())
        .spawn(move || {
            memory_win32::set_process_priority(priority);
            let result = memory_win32::optimize(reason, areas, &exclusions, &os, |step, key| {
                if let Ok(mut snap) = shared.snapshot.lock() {
                    snap.progress_step = step;
                    snap.progress_key = key.to_string();
                }
                ctx.request_repaint();
            });

            let mem_after = memory_win32::get_memory_info().unwrap_or(mem_before);
            let (show_notif, show_virt, close_after, close_to_tray, loc_now) =
                if let Ok(mut snap) = shared.snapshot.lock() {
                    snap.memory = mem_after;
                    snap.is_optimizing = false;
                    snap.progress_step = 0;
                    snap.progress_key.clear();
                    (
                        snap.show_notifications,
                        snap.show_virtual_memory,
                        snap.close_after_optimization,
                        snap.close_to_tray,
                        snap.loc.clone(),
                    )
                } else {
                    (false, false, false, false, loc_snap)
                };

            let virt = show_virt.then_some(loc_now.virtual_memory.clone());
            tray.update_tray(
                mem_after.physical.used.percentage,
                mem_after.virtual_mem.used.percentage,
                &loc_now.physical_memory,
                virt,
                false,
                tray_cfg,
            );

            if show_notif {
                let (phys_val, phys_unit) = to_memory_unit(result.physical_freed_bytes);
                let reason_lbl = loc_now.reason_label(reason);
                let mut msg = format!(
                    "{}\n\n{}: {}\n{}: {} {}",
                    loc_now.memory_optimized.to_uppercase(),
                    loc_now.reason,
                    reason_lbl,
                    loc_now.physical_memory,
                    format_decimal_1(phys_val),
                    phys_unit
                );
                if show_virt {
                    let (virt_val, virt_unit) = to_memory_unit(result.virtual_freed_bytes);
                    msg.push_str(&format!(
                        "\n{}: {} {}",
                        loc_now.virtual_memory,
                        format_decimal_1(virt_val),
                        virt_unit
                    ));
                }
                tray.show_balloon(Constants::APP_TITLE, msg, NotificationLevel::Information);
            }

            if close_after {
                if !close_to_tray {
                    // Brief pause so notification can display before process exit, matching MainWindow.xaml.cs.
                    thread::sleep(Duration::from_millis(1000));
                }
                if let Ok(mut snap) = shared.snapshot.lock() {
                    if close_to_tray {
                        snap.pending_hide_after_opt = true;
                    } else {
                        snap.pending_close_after_opt = true;
                    }
                }
            }
            ctx.request_repaint();
        });
}

fn push_tray_update(
    tray: &TrayHotkeyHandle,
    mem: &MemoryInfo,
    loc: &Localization,
    settings: &Settings,
    is_optimizing: bool,
) {
    let virt = settings
        .show_virtual_memory
        .then_some(loc.virtual_memory.clone());
    tray.update_tray(
        mem.physical.used.percentage,
        mem.virtual_mem.used.percentage,
        &loc.physical_memory,
        virt,
        is_optimizing,
        settings.tray_icon,
    );
}

fn window_title(compact_mode: bool) -> String {
    if compact_mode {
        Constants::APP_TITLE.to_string()
    } else {
        format!("{} {}", Constants::APP_TITLE, Constants::APP_VERSION)
    }
}

fn font_scale(font_size: f64) -> f32 {
    (font_size as f32 / 14.0).clamp(0.86, 1.32)
}

fn target_window_size(compact_mode: bool, show_virtual_memory: bool, scale: f32) -> Vec2 {
    if compact_mode {
        let h = if show_virtual_memory { 258.0 } else { 180.0 };
        Vec2::new((420.0 * scale).round(), (h * scale).round())
    } else {
        let h = if show_virtual_memory { 950.0 } else { 870.0 };
        Vec2::new((760.0 * scale).round(), (h * scale).round())
    }
}

fn handle_border_resize(ctx: &egui::Context) {
    let rect = ctx.content_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };

    const EDGE: f32 = 6.0;
    const CORNER: f32 = 12.0;

    let near_left = pos.x <= rect.left() + EDGE;
    let near_right = pos.x >= rect.right() - EDGE;
    let near_top = pos.y <= rect.top() + EDGE;
    let near_bottom = pos.y >= rect.bottom() - EDGE;

    let corner_left = pos.x <= rect.left() + CORNER;
    let corner_right = pos.x >= rect.right() - CORNER;
    let corner_top = pos.y <= rect.top() + CORNER;
    let corner_bottom = pos.y >= rect.bottom() - CORNER;

    let hit = if corner_left && corner_top && (near_left || near_top) {
        Some((
            egui::ResizeDirection::NorthWest,
            egui::CursorIcon::ResizeNwSe,
        ))
    } else if corner_right && corner_top && (near_right || near_top) {
        Some((
            egui::ResizeDirection::NorthEast,
            egui::CursorIcon::ResizeNeSw,
        ))
    } else if corner_left && corner_bottom && (near_left || near_bottom) {
        Some((
            egui::ResizeDirection::SouthWest,
            egui::CursorIcon::ResizeNeSw,
        ))
    } else if corner_right && corner_bottom && (near_right || near_bottom) {
        Some((
            egui::ResizeDirection::SouthEast,
            egui::CursorIcon::ResizeNwSe,
        ))
    } else if near_left {
        Some((
            egui::ResizeDirection::West,
            egui::CursorIcon::ResizeHorizontal,
        ))
    } else if near_right {
        Some((
            egui::ResizeDirection::East,
            egui::CursorIcon::ResizeHorizontal,
        ))
    } else if near_top {
        Some((
            egui::ResizeDirection::North,
            egui::CursorIcon::ResizeVertical,
        ))
    } else if near_bottom {
        Some((
            egui::ResizeDirection::South,
            egui::CursorIcon::ResizeVertical,
        ))
    } else {
        None
    };

    if let Some((dir, icon)) = hit {
        ctx.set_cursor_icon(icon);
        if ctx.input(|i| i.pointer.button_pressed(PointerButton::Primary)) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

fn paint_window_border_and_grip(
    ctx: &egui::Context,
    border: Color32,
    grip: Color32,
    show_grip: bool,
) {
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        Id::unique("wmc-window-border"),
    ));
    painter.rect_stroke(
        rect.shrink(0.5),
        0.0,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    if show_grip {
        let br = rect.right_bottom();
        for offset in [4.0_f32, 8.0, 12.0] {
            painter.line_segment(
                [
                    egui::pos2(br.x - offset, br.y - 2.0),
                    egui::pos2(br.x - 2.0, br.y - offset),
                ],
                Stroke::new(1.0, grip),
            );
        }
    }
}

fn filter_processes(processes: Vec<String>, exclusions: &BTreeSet<String>) -> Vec<String> {
    processes
        .into_iter()
        .filter(|name| {
            let norm = crate::settings::normalize_process_name(name);
            !norm.is_empty()
                && !name.eq_ignore_ascii_case(Constants::APP_NAME)
                && !exclusions
                    .iter()
                    .any(|e| crate::settings::normalize_process_name(e) == norm)
        })
        .collect()
}

fn localized_step_name<'a>(loc: &'a Localization, step_key: &str) -> &'a str {
    match step_key {
        "WorkingSet" => &loc.working_set,
        "SystemFileCache" => &loc.system_file_cache,
        "ModifiedPageList" => &loc.modified_page_list,
        "StandbyList" => &loc.standby_list,
        "StandbyListLowPriority" => &loc.standby_list_low_priority,
        "CombinedPageList" => &loc.combined_page_list,
        "RegistryCache" => &loc.registry_cache,
        "ModifiedFileCache" => &loc.modified_file_cache,
        "GarbageCollector" => &loc.garbage_collector,
        _ => &loc.optimize,
    }
}

fn to_color32(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

fn build_visuals(kind: ThemeKind, theme: &ThemePalette) -> Visuals {
    let mut v = match kind {
        ThemeKind::Dark => Visuals::dark(),
        ThemeKind::Light => Visuals::light(),
    };

    let bg = to_color32(theme.primary_background);
    let bg2 = to_color32(theme.secondary_background);
    let border1 = to_color32(theme.primary_border);
    let border2 = to_color32(theme.secondary_border);
    let fg = to_color32(theme.secondary_foreground);
    let accent = to_color32(theme.accent);

    v.panel_fill = bg;
    v.window_fill = bg;
    v.extreme_bg_color = bg2;
    v.faint_bg_color = bg2;
    v.weak_text_color = Some(to_color32(theme.secondary_disabled));
    v.window_stroke = Stroke::new(1.0, border1);
    v.selection.bg_fill = accent;
    v.selection.stroke = Stroke::new(1.0, fg);

    v.widgets.noninteractive.bg_fill = bg;
    v.widgets.noninteractive.weak_bg_fill = bg2;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border2);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, fg);

    let inactive_border = match kind {
        ThemeKind::Dark => border2,
        ThemeKind::Light => Color32::from_gray(155),
    };

    v.widgets.inactive.bg_fill = bg2;
    v.widgets.inactive.weak_bg_fill = bg2;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, inactive_border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, fg);

    v.widgets.hovered.bg_fill = bg2;
    v.widgets.hovered.weak_bg_fill = bg2;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, accent);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, fg);

    v.widgets.active.bg_fill = accent;
    v.widgets.active.weak_bg_fill = accent;
    v.widgets.active.bg_stroke = Stroke::new(1.0, accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0, fg);

    v.widgets.open.bg_fill = bg2;
    v.widgets.open.weak_bg_fill = bg2;
    v.widgets.open.bg_stroke = Stroke::new(1.0, accent);
    v.widgets.open.fg_stroke = Stroke::new(1.0, fg);

    v
}

fn group_box(ui: &mut Ui, theme: &ThemePalette, title: &str, add_contents: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(to_color32(theme.primary_background))
        .stroke(Stroke::new(1.0, to_color32(theme.secondary_border)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong());
            ui.add_space(4.0);
            add_contents(ui);
        });
}

fn render_memory_bar_group(
    ui: &mut Ui,
    theme: &ThemePalette,
    loc: &Localization,
    title: &str,
    stats: &MemoryStats,
) {
    let header = format!(
        "{title} ({} {})",
        format_decimal_1(stats.total.value),
        stats.total.unit
    );
    let used_color = to_color32(theme.memory_bar_indicator_background);
    let free_color = to_color32(theme.memory_bar_track_background);

    group_box(ui, theme, &header, |ui| {
        let bar_w = ui.available_width();
        let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 6.0), Sense::hover());
        ui.painter().rect_filled(bar_rect, 3.0, free_color);
        let fill_w = (bar_rect.width() * (f32::from(stats.used.percentage) / 100.0))
            .clamp(0.0, bar_rect.width());
        if fill_w > 0.0 {
            let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
            ui.painter().rect_filled(fill_rect, 3.0, used_color);
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            paint_swatch(ui, used_color, 12.0);
            ui.label(format!(
                "{} | {} {} ({}%)",
                loc.used,
                format_decimal_1(stats.used.value),
                stats.used.unit,
                stats.used.percentage
            ));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(format!(
                    "{} | {} {} ({}%)",
                    loc.free,
                    format_decimal_1(stats.free.value),
                    stats.free.unit,
                    stats.free.percentage
                ));
                paint_swatch(ui, free_color, 12.0);
            });
        });
    });
}

fn paint_swatch(ui: &mut Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, color);
    ui.painter().rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(128, 128, 128, 96)),
        egui::StrokeKind::Inside,
    );
}

fn color_display_label(color: Rgba) -> String {
    match find_preset_color_name(color) {
        Some(name) => format!("{name} ({})", color.to_hex(false)),
        None => color.to_hex(true),
    }
}

fn color_combo(ui: &mut Ui, id_salt: &str, color: &mut Rgba, width: f32) -> bool {
    let mut changed = false;
    paint_swatch(ui, to_color32(*color), 14.0);
    let label = find_preset_color_name(*color)
        .map(str::to_string)
        .unwrap_or_else(|| color.to_hex(false));

    ComboBox::from_id_salt(id_salt)
        .selected_text(label)
        .width(width)
        .wrap_mode(TextWrapMode::Truncate)
        .show_ui(ui, |ui| {
            for preset in TRAY_PRESET_COLORS {
                let is_sel = preset.color == *color;
                let clicked = ui
                    .horizontal(|ui| {
                        paint_swatch(ui, to_color32(preset.color), 12.0);
                        ui.selectable_label(is_sel, color_display_label(preset.color))
                            .clicked()
                    })
                    .inner;
                if clicked {
                    *color = preset.color;
                    changed = true;
                }
            }
        });
    changed
}

fn color_row(ui: &mut Ui, id_salt: &str, label: &str, color: &mut Rgba) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            color_combo(ui, id_salt, color, 130.0)
        })
        .inner
    })
    .inner
}

fn threshold_color_row(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    level: &mut u8,
    color: &mut Rgba,
) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let color_changed = color_combo(ui, id_salt, color, 105.0);
            let mut level_changed = false;
            ComboBox::from_id_salt(format!("{id_salt}-lvl"))
                .selected_text(format!("{:02}", *level))
                .width(46.0)
                .show_ui(ui, |ui| {
                    for pct in 1_u8..=99 {
                        if ui
                            .selectable_label(*level == pct, format!("{pct:02}"))
                            .clicked()
                        {
                            *level = pct;
                            level_changed = true;
                        }
                    }
                });
            color_changed || level_changed
        })
        .inner
    })
    .inner
}

struct OwnedHttp(*mut c_void);

impl Drop for OwnedHttp {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn fetch_latest_release_tag() -> Option<String> {
    let agent = to_wide(&format!(
        "{}/{}",
        Constants::APP_NAME,
        Constants::APP_VERSION
    ));
    let host = to_wide("api.github.com");
    let path = to_wide("/repos/furkan5665st/winmemorycleaner-rs/releases/latest");
    let verb = to_wide("GET");

    let session = OwnedHttp(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        )
    });
    if session.0.is_null() {
        return None;
    }
    unsafe {
        WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 5000);
    }

    let conn = OwnedHttp(unsafe { WinHttpConnect(session.0, host.as_ptr(), 443, 0) });
    if conn.0.is_null() {
        return None;
    }

    let req = OwnedHttp(unsafe {
        WinHttpOpenRequest(
            conn.0,
            verb.as_ptr(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if req.0.is_null() {
        return None;
    }

    let sent = unsafe { WinHttpSendRequest(req.0, ptr::null(), 0, ptr::null(), 0, 0, 0) };
    if sent == 0 || unsafe { WinHttpReceiveResponse(req.0, ptr::null_mut()) } == 0 {
        return None;
    }

    let mut status: u32 = 0;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status as *mut u32 as *mut c_void,
            &mut status_len,
            ptr::null_mut(),
        )
    };
    if ok == 0 || status != 200 {
        return None;
    }

    let mut body = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        if unsafe {
            WinHttpReadData(
                req.0,
                chunk.as_mut_ptr() as *mut c_void,
                chunk.len() as u32,
                &mut read,
            )
        } == 0
            || read == 0
        {
            break;
        }
        body.extend_from_slice(&chunk[..read as usize]);
        if body.len() >= 65_536 {
            break;
        }
    }

    let text = std::str::from_utf8(&body).ok()?;
    parse_latest_release_tag(text)
}

pub(crate) fn parse_latest_release_tag(json_str: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(json_str).ok()?;
    let tag = val.get("tag_name")?.as_str()?.trim();
    let cleaned = tag.strip_prefix(['v', 'V']).unwrap_or(tag).trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

pub(crate) fn parse_semver_tuple(ver: &str) -> Option<(u64, u64, u64)> {
    let cleaned = ver.trim().strip_prefix(['v', 'V']).unwrap_or(ver.trim());
    let core = cleaned.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub(crate) fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver_tuple(latest), parse_semver_tuple(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_tag_and_semver_comparison() {
        let json = r#"{"tag_name":"v3.1.0","name":"Release 3.1.0"}"#;
        assert_eq!(parse_latest_release_tag(json).as_deref(), Some("3.1.0"));
        assert_eq!(parse_latest_release_tag(r#"{"tag_name":""}"#), None);

        assert!(is_newer_version("v3.1.0", "3.0.8"));
        assert!(is_newer_version("3.0.9", "3.0.8"));
        assert!(!is_newer_version("3.0.8", "3.0.8"));
        assert!(!is_newer_version("3.0.7", "3.0.8"));
        assert!(!is_newer_version("invalid", "3.0.8"));
    }

    #[test]
    fn step_localization_and_process_filtering() {
        let loc = Localization::load_embedded("en");
        assert_eq!(localized_step_name(&loc, "WorkingSet"), &loc.working_set);
        assert_eq!(
            localized_step_name(&loc, "StandbyListLowPriority"),
            &loc.standby_list_low_priority
        );
        assert_eq!(
            localized_step_name(&loc, "GarbageCollector"),
            &loc.garbage_collector
        );
        assert_eq!(localized_step_name(&loc, "Unknown"), &loc.optimize);

        let mut excl = BTreeSet::new();
        excl.insert("chrome".to_string());
        excl.insert("myapp".to_string());
        let filtered = filter_processes(
            vec![
                "chrome".to_string(),
                "my app".to_string(),
                "notepad".to_string(),
                "WinMemoryCleaner".to_string(),
            ],
            &excl,
        );
        assert_eq!(filtered, vec!["notepad"]);
    }
}
