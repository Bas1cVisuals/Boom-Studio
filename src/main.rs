#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod platform;
mod ui;
mod updater;

use crate::config::{normalize_windows_path, AppConfig, ThemeMode, WallpaperItem, WallpaperKind};
use crate::platform::{
    enumerate_monitors, find_wallpaper_host, generate_thumbnail, init_platform, init_worker_thread,
    is_fullscreen_app_active, is_on_battery, is_startup_enabled, platform_capabilities,
    set_startup_enabled, set_static_wallpaper, shutdown_worker_thread, trim_memory, DesktopHost,
    MonitorInfo, PauseReason, PlatformEvent, TickOutcome, TrayHost, TrayStateSnapshot,
    VideoWallpaperPlayer,
};
use crate::ui::{AppEvent, SettingsPatch, UiStatePayload, UiWindow};
use crate::updater::install::{
    cleanup_stale_update_artifacts, detect_install_mode, prepare_and_launch_verified_update,
    run_update_helper_cli_if_requested, InstallActionOutcome, InstallMode,
};
use crate::updater::manifest::ManifestEval;
use crate::updater::verify::configured_production_source;
use crate::updater::{
    filename_from_url, now_epoch_secs, should_auto_check, spawn_update_check_worker,
    spawn_update_download_worker, ActiveOffer, StagedUpdate, UiUpdateInfo, UpdateCheckFailure,
    UpdateState,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};

const MAX_RECOVERY_ATTEMPTS: u32 = 3;
const RECOVERY_WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
struct VolumeDebounce {
    dirty: bool,
    last_saved_at: Option<Instant>,
}

impl VolumeDebounce {
    fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn mark_saved(&mut self, now: Instant) {
        self.dirty = false;
        self.last_saved_at = Some(now);
    }

    #[cfg(any(not(target_os = "windows"), test))]
    fn should_flush_immediately(&self, now: Instant, min_interval: Duration) -> bool {
        self.dirty
            && self
                .last_saved_at
                .map(|prev| now.duration_since(prev) >= min_interval)
                .unwrap_or(false)
    }
}

#[derive(Debug, Default)]
struct RecoveryTracker {
    attempts_in_window: u32,
    window_started_at: Option<Instant>,
    exhausted: bool,
}

impl RecoveryTracker {
    fn record_attempt(&mut self, now: Instant) -> bool {
        if let Some(started) = self.window_started_at {
            if now.duration_since(started) > RECOVERY_WINDOW {
                self.attempts_in_window = 0;
                self.window_started_at = Some(now);
                self.exhausted = false;
            }
        } else {
            self.window_started_at = Some(now);
        }

        if self.attempts_in_window >= MAX_RECOVERY_ATTEMPTS {
            self.exhausted = true;
            return false;
        }
        self.attempts_in_window += 1;
        true
    }

    fn reset(&mut self) {
        self.attempts_in_window = 0;
        self.window_started_at = None;
        self.exhausted = false;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TimerSchedule {
    frame_active: bool,
    frame_interval_ms: u32,
    watcher_active: bool,
}

fn compute_timer_schedule(
    paused: bool,
    playable_live_count: usize,
    pause_on_fullscreen: bool,
    pause_on_battery: bool,
    eco_mode: bool,
) -> TimerSchedule {
    let has_playable = playable_live_count > 0;
    TimerSchedule {
        frame_active: !paused && has_playable,
        frame_interval_ms: if eco_mode { 33 } else { 16 },
        watcher_active: has_playable && (pause_on_fullscreen || pause_on_battery),
    }
}

#[derive(Debug, Clone)]
struct PlayerSnapshot {
    bounds: (i32, i32, i32, i32),
    path: PathBuf,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct ReconcilePlan {
    remove_ids: Vec<String>,
    keep_ids: Vec<String>,
    create_targets: Vec<(String, PathBuf)>,
    static_targets: Vec<(Option<String>, PathBuf)>,
}

fn compute_reconcile_plan(
    existing: &HashMap<String, PlayerSnapshot>,
    desired: &[(MonitorInfo, Option<WallpaperItem>)],
    apply_to_all: bool,
    force_recreate_all: bool,
) -> ReconcilePlan {
    let mut plan = ReconcilePlan::default();
    let mut seen_desired_videos: HashSet<String> = HashSet::new();
    let mut applied_global_static = false;

    for (mon, item_opt) in desired {
        if let Some(item) = item_opt {
            if AppConfig::is_item_missing(item) {
                continue;
            }
            match item.kind {
                WallpaperKind::Static => {
                    if apply_to_all {
                        if !applied_global_static {
                            plan.static_targets.push((None, item.path.clone()));
                            applied_global_static = true;
                        }
                    } else {
                        plan.static_targets
                            .push((Some(mon.id.clone()), item.path.clone()));
                    }
                }
                WallpaperKind::Video => {
                    seen_desired_videos.insert(mon.id.clone());
                    let bounds = (mon.left, mon.top, mon.width, mon.height);
                    let target_path = normalize_windows_path(item.path.clone());
                    let unchanged = !force_recreate_all
                        && existing.get(&mon.id).is_some_and(|snap| {
                            snap.bounds == bounds
                                && normalize_windows_path(snap.path.clone()) == target_path
                        });

                    if unchanged {
                        plan.keep_ids.push(mon.id.clone());
                    } else {
                        if existing.contains_key(&mon.id) {
                            plan.remove_ids.push(mon.id.clone());
                        }
                        plan.create_targets.push((mon.id.clone(), target_path));
                    }
                }
            }
        }
    }

    for existing_id in existing.keys() {
        if !seen_desired_videos.contains(existing_id) && !plan.remove_ids.contains(existing_id) {
            plan.remove_ids.push(existing_id.clone());
        }
    }

    plan
}

fn is_volume_only_patch(patch: &SettingsPatch) -> bool {
    patch.volume.is_some()
        && patch.fit_mode.is_none()
        && patch.theme.is_none()
        && patch.muted.is_none()
        && patch.pause_on_fullscreen.is_none()
        && patch.pause_on_battery.is_none()
        && patch.eco_mode.is_none()
        && patch.launch_on_startup.is_none()
        && patch.start_minimized.is_none()
        && patch.apply_to_all.is_none()
}

fn should_start_minimized(
    start_minimized_arg: bool,
    start_minimized_setting: bool,
    has_configured_wallpaper: bool,
    supports_tray: bool,
) -> bool {
    supports_tray && has_configured_wallpaper && (start_minimized_arg || start_minimized_setting)
}

struct EngineState {
    config: AppConfig,
    monitors: Vec<MonitorInfo>,
    host: Option<DesktopHost>,
    players: HashMap<String, VideoWallpaperPlayer>,
    logged_first_frame: HashSet<String>,
    manual_paused: bool,
    fullscreen_paused: bool,
    battery_paused: bool,
    session_locked: bool,
    system_suspended: bool,
    last_resume_at: Option<Instant>,
    last_error: Option<String>,
    volume_debounce: VolumeDebounce,
    recovery_tracker: RecoveryTracker,
    file_dialog_open: bool,
    install_mode: InstallMode,
    update_state: UpdateState,
    active_offer: Option<ActiveOffer>,
    staged_update: Option<StagedUpdate>,
    update_cancel: Arc<AtomicBool>,
}

fn log_line(msg: &str) {
    let dir = AppConfig::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("aurapaper.log");
    // Cap log file at ~128 KB to avoid unbounded growth
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 128 * 1024 {
            let _ = std::fs::remove_file(&path);
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(f, "{}", msg);
    }
}

fn format_media_error_message(code: u32) -> &'static str {
    match code {
        1 => "Video playback was aborted while loading.",
        2 => "Could not read the video stream from disk.",
        3 => "Could not decode this video. Try re-encoding as MP4 (H.264).",
        4 => "Unsupported or corrupted video format. Try MP4, WebM, MKV, or MOV.",
        _ => "Live video playback encountered an error. Check aurapaper.log for details.",
    }
}

fn summarize_skipped_imports(skipped: &[(String, String)]) -> String {
    if skipped.len() == 1 {
        return skipped[0].1.clone();
    }
    format!(
        "Skipped {} unsupported or unreadable files (including \"{}\"). Supported: MP4, WebM, MKV, MOV, WMV, AVI, M4V, PNG, JPG, WebP, BMP.",
        skipped.len(),
        skipped[0].0
    )
}

impl EngineState {
    fn new() -> Self {
        let (mut config, report) = AppConfig::load();
        config.settings.launch_on_startup = is_startup_enabled();
        let mut initial_error = None;

        if let Some(warn) = report.load_warning {
            log_line(&warn);
            initial_error = Some(warn);
        }

        if let Some(prev_ver) = report.migrated_from_version {
            log_line(&format!(
                "Migrated config schema from v{} to v{}",
                prev_ver, config.schema_version
            ));
            if let Err(e) = config.save() {
                let msg = format!("Failed to save migrated config: {e:#}");
                log_line(&msg);
                initial_error = Some(msg);
            }
        }

        let monitors = enumerate_monitors();
        let host = find_wallpaper_host();
        let install_mode = detect_install_mode();
        let update_state = match configured_production_source() {
            Ok(_) => UpdateState::Idle,
            Err(reason) => UpdateState::NotConfigured { reason },
        };
        Self {
            config,
            monitors,
            host,
            players: HashMap::new(),
            logged_first_frame: HashSet::new(),
            manual_paused: false,
            fullscreen_paused: false,
            battery_paused: false,
            session_locked: false,
            system_suspended: false,
            last_resume_at: None,
            last_error: initial_error,
            volume_debounce: VolumeDebounce::default(),
            recovery_tracker: RecoveryTracker::default(),
            file_dialog_open: false,
            install_mode,
            update_state,
            active_offer: None,
            staged_update: None,
            update_cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    fn persist_config(&mut self) {
        match self.config.save() {
            Ok(()) => {
                self.volume_debounce.mark_saved(Instant::now());
                if self
                    .last_error
                    .as_deref()
                    .is_some_and(|e| e.starts_with("Could not save "))
                {
                    self.last_error = None;
                }
            }
            Err(e) => {
                log_line(&format!("Failed to save config: {e:#}"));
                self.last_error = Some(
                    "Could not save your settings or library. Check disk space and folder permissions."
                        .to_string(),
                );
            }
        }
    }

    fn flush_pending_volume(&mut self, tray: &TrayHost) {
        if self.volume_debounce.dirty {
            tray.set_volume_save_timer(false);
            self.persist_config();
        }
    }

    fn effective_pause_reason(&self) -> PauseReason {
        if self.system_suspended {
            PauseReason::Suspended
        } else if self.session_locked {
            PauseReason::SessionLocked
        } else if self.manual_paused {
            PauseReason::Manual
        } else if self.config.settings.pause_on_fullscreen && self.fullscreen_paused {
            PauseReason::Fullscreen
        } else if self.config.settings.pause_on_battery && self.battery_paused {
            PauseReason::Battery
        } else {
            PauseReason::None
        }
    }

    fn has_live(&self) -> bool {
        !self.players.is_empty()
    }

    fn playable_live_count(&self) -> usize {
        self.players.values().filter(|p| !p.is_errored()).count()
    }

    fn reconcile_wallpapers(&mut self, tray: &TrayHost, force_recreate_all: bool) {
        let prev_host = self.host;
        self.monitors = enumerate_monitors();
        self.host = find_wallpaper_host();
        let host_changed = prev_host != self.host;
        self.last_error = None;

        let desired: Vec<(MonitorInfo, Option<WallpaperItem>)> = self
            .monitors
            .iter()
            .map(|mon| {
                let item = self.config.wallpaper_for_monitor(&mon.id).cloned();
                if let Some(ref it) = item {
                    if AppConfig::is_item_missing(it) {
                        log_line(&format!("Source file missing: {}", it.path.display()));
                        self.last_error = Some(format!(
                            "Source file missing for \"{}\". Reconnect the drive or click Locate.",
                            it.name
                        ));
                    }
                }
                (mon.clone(), item)
            })
            .collect();

        let existing_meta: HashMap<String, PlayerSnapshot> = self
            .players
            .iter()
            .map(|(k, p)| {
                (
                    k.clone(),
                    PlayerSnapshot {
                        bounds: p.monitor_bounds(),
                        path: p.source_path().to_path_buf(),
                    },
                )
            })
            .collect();

        let plan = compute_reconcile_plan(
            &existing_meta,
            &desired,
            self.config.settings.apply_to_all,
            force_recreate_all || host_changed,
        );

        // Release removed/replaced GPU players BEFORE creating replacements.
        for id in &plan.remove_ids {
            self.players.remove(id);
            self.logged_first_frame.remove(id);
        }

        // Update unchanged video players in place (zero flicker on unaffected monitors).
        let paused = self.effective_pause_reason() != PauseReason::None;
        for id in &plan.keep_ids {
            if let Some(p) = self.players.get_mut(id) {
                p.set_fit_mode(self.config.settings.fit_mode);
                p.set_audio(self.config.settings.muted, self.config.settings.volume);
                p.set_paused(paused);
            }
        }

        // Apply static targets.
        let mon_lookup: HashMap<String, &MonitorInfo> =
            self.monitors.iter().map(|m| (m.id.clone(), m)).collect();
        for (mon_id_opt, path) in &plan.static_targets {
            let target = mon_id_opt
                .as_deref()
                .and_then(|id| mon_lookup.get(id).copied());
            if let Err(e) = set_static_wallpaper(path, self.config.settings.fit_mode, target) {
                log_line(&format!("Static wallpaper error: {e:#}"));
                #[cfg(target_os = "windows")]
                let msg =
                    "Could not apply the selected image wallpaper. Verify the image file is intact."
                        .to_string();
                #[cfg(not(target_os = "windows"))]
                let msg = format!("{e}");
                self.last_error = Some(msg);
            }
        }

        // Create video players only for new/changed monitors; isolate per-monitor failures.
        for (mon_id, path) in &plan.create_targets {
            if let Some(mon) = mon_lookup.get(mon_id) {
                if let Some(host) = self.host {
                    #[cfg(target_os = "windows")]
                    let player_res = {
                        let existing = self.players.values().find(|p| p.matches_source(path));
                        VideoWallpaperPlayer::new_or_share(
                            host,
                            mon,
                            path,
                            self.config.settings.fit_mode,
                            self.config.settings.muted,
                            self.config.settings.volume,
                            existing,
                        )
                    };
                    #[cfg(not(target_os = "windows"))]
                    let player_res = VideoWallpaperPlayer::new(
                        host,
                        mon,
                        path,
                        self.config.settings.fit_mode,
                        self.config.settings.muted,
                        self.config.settings.volume,
                    );
                    match player_res {
                        Ok(mut player) => {
                            #[cfg(target_os = "windows")]
                            log_line(&format!(
                                "video started on {} ({}x{}, raised={}, mode={}, shared={}): {}",
                                mon.id,
                                mon.width,
                                mon.height,
                                host.is_raised_desktop,
                                player.render_mode(),
                                player.is_shared(),
                                path.display()
                            ));
                            player.set_paused(paused);
                            self.logged_first_frame.remove(mon_id);
                            self.players.insert(mon_id.clone(), player);
                        }
                        Err(e) => {
                            log_line(&format!("Video player init failed on {}: {e:#}", mon_id));
                            #[cfg(target_os = "windows")]
                            let msg = "Could not start live video playback on a display. Check codec support or aurapaper.log.".to_string();
                            #[cfg(not(target_os = "windows"))]
                            let msg = format!("{e}");
                            self.last_error = Some(msg);
                        }
                    }
                } else {
                    log_line("Desktop host unavailable during reconcile");
                    self.last_error = Some(
                        "Desktop background layer is unavailable right now. Re-apply once the desktop finishes loading."
                            .to_string(),
                    );
                }
            }
        }

        self.sync_playback_timer(tray);
    }

    fn apply_all_configured(&mut self, tray: &TrayHost) {
        self.reconcile_wallpapers(tray, false);
    }

    fn sync_playback_timer(&mut self, tray: &TrayHost) {
        let reason = self.effective_pause_reason();
        let paused = reason != PauseReason::None;
        for player in self.players.values_mut() {
            player.set_paused(paused);
        }

        let sched = compute_timer_schedule(
            paused,
            self.playable_live_count(),
            self.config.settings.pause_on_fullscreen,
            self.config.settings.pause_on_battery,
            self.config.settings.eco_mode,
        );
        tray.set_frame_timer(sched.frame_active, sched.frame_interval_ms);
        tray.set_watcher_timer(sched.watcher_active);

        let tip = if !self.has_live() {
            "Bloom Live Wallpaper Studio — Static / Idle"
        } else if paused {
            "Bloom Live Wallpaper Studio — Live Paused"
        } else {
            "Bloom Live Wallpaper Studio — Live Playing"
        };
        tray.update_tooltip(tip);
    }

    fn handle_device_lost(&mut self, hr: i32, tray: &TrayHost) {
        let now = Instant::now();
        log_line(&format!(
            "DXGI device lost (0x{:08X}); attempting recovery",
            hr
        ));

        // Release all old GPU/COM/HWND objects before attempting recreation.
        self.players.clear();
        self.logged_first_frame.clear();

        if self.recovery_tracker.record_attempt(now) {
            self.reconcile_wallpapers(tray, true);
            if self.has_live() && self.last_error.is_none() {
                log_line("GPU device-loss recovery succeeded");
            }
        } else {
            self.sync_playback_timer(tray);
            log_line(&format!(
                "GPU device reset recovery paused after {} attempts (0x{:08X})",
                MAX_RECOVERY_ATTEMPTS, hr
            ));
            self.last_error = Some(
                "Graphics driver reset repeatedly and live playback paused. Re-apply a wallpaper to retry."
                    .to_string(),
            );
        }
    }

    fn apply_settings_patch(&mut self, patch: SettingsPatch, tray: &TrayHost) {
        let volume_only = is_volume_only_patch(&patch);
        let mut reapply_static_fit = false;
        let mut reapply_monitors = false;

        if let Some(fit) = patch.fit_mode {
            self.config.settings.fit_mode = fit;
            for p in self.players.values_mut() {
                p.set_fit_mode(fit);
            }
            reapply_static_fit = true;
        }
        if let Some(theme) = patch.theme {
            self.config.settings.theme = theme;
        }
        if let Some(muted) = patch.muted {
            self.config.settings.muted = muted;
        }
        if let Some(vol) = patch.volume {
            self.config.settings.volume = vol.clamp(0.0, 1.0);
        }
        for p in self.players.values() {
            p.set_audio(self.config.settings.muted, self.config.settings.volume);
        }

        if let Some(pf) = patch.pause_on_fullscreen {
            self.config.settings.pause_on_fullscreen = pf;
            if !pf {
                self.fullscreen_paused = false;
            }
        }
        if let Some(pb) = patch.pause_on_battery {
            self.config.settings.pause_on_battery = pb;
            if !pb {
                self.battery_paused = false;
            }
        }
        if let Some(eco) = patch.eco_mode {
            self.config.settings.eco_mode = eco;
        }
        if let Some(sm) = patch.start_minimized {
            self.config.settings.start_minimized = sm;
        }
        if let Some(all) = patch.apply_to_all {
            if self.config.settings.apply_to_all != all {
                self.config.settings.apply_to_all = all;
                reapply_monitors = true;
            }
        }
        if let Some(startup_flag) = patch.launch_on_startup {
            match set_startup_enabled(startup_flag) {
                Ok(()) => self.config.settings.launch_on_startup = startup_flag,
                Err(e) => {
                    let msg = format!("Startup setting failed: {e:#}");
                    log_line(&msg);
                    self.last_error = Some(msg);
                }
            }
        }

        if volume_only {
            self.volume_debounce.mark_dirty();
            #[cfg(target_os = "windows")]
            {
                tray.set_volume_save_timer(true);
            }
            #[cfg(not(target_os = "windows"))]
            {
                if self
                    .volume_debounce
                    .should_flush_immediately(Instant::now(), Duration::from_millis(350))
                {
                    self.persist_config();
                }
            }
            return;
        }

        tray.set_volume_save_timer(false);
        self.persist_config();

        if reapply_monitors || (reapply_static_fit && self.players.is_empty()) {
            self.apply_all_configured(tray);
        } else {
            self.sync_playback_timer(tray);
        }
    }

    fn add_files(
        &mut self,
        paths: Vec<PathBuf>,
        tray: &TrayHost,
    ) -> Vec<(String, PathBuf, WallpaperKind)> {
        let mut to_thumb = Vec::new();
        let mut first_added_id: Option<String> = None;
        let mut skipped: Vec<(String, String)> = Vec::new();

        for path in paths {
            let display_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
                .to_string();
            if let Err(reason) = AppConfig::validate_import_path(&path) {
                log_line(&format!("Skipped import {}: {}", path.display(), reason));
                skipped.push((display_name, reason));
                continue;
            }
            if let Some(item) = self.config.add_wallpaper(path, None) {
                if first_added_id.is_none() {
                    first_added_id = Some(item.id.clone());
                }
                to_thumb.push((item.id, item.path, item.kind));
            }
        }

        if !skipped.is_empty() {
            self.last_error = Some(summarize_skipped_imports(&skipped));
        }

        if self.config.active_wallpaper_id.is_none() {
            if let Some(id) = first_added_id {
                self.config.active_wallpaper_id = Some(id);
                self.apply_all_configured(tray);
                if !skipped.is_empty() && self.last_error.is_none() {
                    self.last_error = Some(summarize_skipped_imports(&skipped));
                }
            }
        }
        self.persist_config();
        to_thumb
    }

    fn missing_thumbs_for_present_files(&self) -> Vec<(String, PathBuf, WallpaperKind)> {
        self.config
            .wallpapers
            .iter()
            .filter(|w| !AppConfig::is_item_missing(w))
            .filter(|w| w.thumb_path.as_ref().map(|p| !p.exists()).unwrap_or(true))
            .map(|w| (w.id.clone(), w.path.clone(), w.kind))
            .collect()
    }

    fn ui_payload(&self) -> UiStatePayload {
        UiStatePayload::build(
            &self.config,
            &self.monitors,
            self.effective_pause_reason(),
            self.has_live(),
            self.last_error.clone(),
            UiUpdateInfo {
                install_mode: self.install_mode,
                install_mode_label: self.install_mode.label(),
                config: self.config.updates.clone(),
                state: self.update_state.clone(),
            },
        )
    }
}

fn spawn_thumb_worker(
    items: Vec<(String, PathBuf, WallpaperKind)>,
    proxy: EventLoopProxy<AppEvent>,
) {
    if items.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        init_worker_thread();
        for (id, path, kind) in items {
            if let Some(thumb) = generate_thumbnail(&path, kind) {
                let _ = proxy.send_event(AppEvent::ThumbReady(id, thumb));
            } else if path.exists() {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("wallpaper")
                    .to_string();
                let _ = proxy.send_event(AppEvent::ThumbFailed(id, name));
            }
        }
        shutdown_worker_thread();
        trim_memory();
    });
}

fn spawn_relocate_picker_worker(id: String, proxy: EventLoopProxy<AppEvent>) {
    std::thread::spawn(move || {
        init_worker_thread();
        let file = rfd::FileDialog::new()
            .set_title("Locate Moved or Replacement Wallpaper")
            .add_filter(
                "Wallpapers & Videos",
                &[
                    "mp4", "webm", "mkv", "mov", "wmv", "avi", "m4v", "png", "jpg", "jpeg", "webp",
                    "bmp",
                ],
            )
            .pick_file();
        shutdown_worker_thread();
        let _ = proxy.send_event(AppEvent::FileRelocated { id, path: file });
    });
}

fn spawn_file_picker_worker(proxy: EventLoopProxy<AppEvent>) {
    std::thread::spawn(move || {
        init_worker_thread();
        let files = rfd::FileDialog::new()
            .set_title("Choose Wallpapers or Live Videos")
            .add_filter(
                "Wallpapers & Videos",
                &[
                    "mp4", "webm", "mkv", "mov", "wmv", "avi", "m4v", "png", "jpg", "jpeg", "webp",
                    "bmp",
                ],
            )
            .pick_files();
        shutdown_worker_thread();
        let _ = proxy.send_event(AppEvent::FilesPicked(files));
    });
}

fn main() {
    if let Some(exit_code) = run_update_helper_cli_if_requested() {
        std::process::exit(exit_code);
    }

    let _platform_runtime = match init_platform() {
        Some(rt) => rt,
        None => return,
    };
    cleanup_stale_update_artifacts();

    let start_minimized_arg = std::env::args().any(|a| a == "--minimized");

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let state = Rc::new(RefCell::new(EngineState::new()));

    let tray_proxy = proxy.clone();
    let tray_state = state.clone();
    let tray = TrayHost::new(
        move |action| {
            let ev = match action {
                PlatformEvent::OpenUi => AppEvent::OpenUi,
                PlatformEvent::TogglePause => AppEvent::TogglePause,
                PlatformEvent::ToggleMute => AppEvent::ToggleMute,
                PlatformEvent::ToggleStartup => AppEvent::ToggleStartup,
                PlatformEvent::Quit => AppEvent::Quit,
                PlatformEvent::FrameTick => AppEvent::FrameTick,
                PlatformEvent::WatcherTick => AppEvent::WatcherTick,
                PlatformEvent::SessionLocked(locked) => AppEvent::SessionLocked(locked),
                PlatformEvent::PowerSuspend => AppEvent::PowerSuspend,
                PlatformEvent::PowerResume => AppEvent::PowerResume,
                PlatformEvent::TaskbarCreated => AppEvent::TaskbarCreated,
                PlatformEvent::DisplayChanged => AppEvent::DisplayChanged,
                PlatformEvent::VolumeSaveTick => AppEvent::VolumeSaveTick,
            };
            let _ = tray_proxy.send_event(ev);
        },
        move || {
            if let Ok(st) = tray_state.try_borrow() {
                TrayStateSnapshot {
                    paused: st.effective_pause_reason() != PauseReason::None,
                    muted: st.config.settings.muted,
                    startup: st.config.settings.launch_on_startup,
                    has_live: st.has_live(),
                }
            } else {
                TrayStateSnapshot {
                    paused: false,
                    muted: true,
                    startup: false,
                    has_live: false,
                }
            }
        },
    )
    .expect("Failed to initialize system tray");

    let caps = platform_capabilities();
    let mut initial_open = true;
    let mut missing_thumbs = Vec::new();
    {
        let mut st = state.borrow_mut();
        let has_configured =
            st.config.active_wallpaper_id.is_some() || !st.config.per_monitor.is_empty();
        if should_start_minimized(
            start_minimized_arg,
            st.config.settings.start_minimized,
            has_configured,
            caps.supports_tray,
        ) {
            initial_open = false;
        }
        st.apply_all_configured(&tray);
        for w in &st.config.wallpapers {
            if w.thumb_path.as_ref().map(|p| !p.exists()).unwrap_or(true) && w.path.exists() {
                missing_thumbs.push((w.id.clone(), w.path.clone(), w.kind));
            }
        }
    }
    spawn_thumb_worker(missing_thumbs, proxy.clone());

    {
        let st = state.borrow();
        if configured_production_source().is_ok()
            && should_auto_check(
                st.config.updates.auto_check,
                st.config.updates.last_checked_at,
                now_epoch_secs(),
            )
        {
            let _ = proxy.send_event(AppEvent::CheckUpdates { manual: false });
        }
    }

    let mut ui_window: Option<UiWindow> = None;
    if initial_open {
        let _ = proxy.send_event(AppEvent::OpenUi);
    }

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                // Hide immediately for 0ms perceived close latency before tearing down WebView2.
                if let Some(ui) = &ui_window {
                    ui.hide();
                }
                state.borrow_mut().flush_pending_volume(&tray);
                ui_window = None;
                trim_memory();
                #[cfg(not(target_os = "windows"))]
                {
                    state.borrow_mut().players.clear();
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Focused(false),
                ..
            } => {
                if let Some(ui) = &ui_window {
                    ui.set_drag_overlay(false);
                }
            }
            Event::UserEvent(ev) => match ev {
                AppEvent::OpenUi => {
                    if let Some(ui) = &ui_window {
                        ui.focus();
                    } else {
                        let dark = state.borrow().config.settings.theme == ThemeMode::Dark;
                        if let Ok(ui) = UiWindow::create(target, proxy.clone(), dark) {
                            // Window starts hidden and is revealed inside UiReady once painted.
                            ui_window = Some(ui);
                        }
                    }
                }
                AppEvent::UiReady => {
                    if let Some(ui) = &ui_window {
                        let st = state.borrow();
                        ui.push_state(&st.ui_payload());
                        ui.focus();
                    }
                }
                AppEvent::ThumbReady(id, thumb) => {
                    let mut st = state.borrow_mut();
                    if let Some(w) = st.config.wallpapers.iter_mut().find(|w| w.id == id) {
                        w.thumb_path = Some(thumb);
                        st.persist_config();
                        if let Some(ui) = &ui_window {
                            ui.push_state(&st.ui_payload());
                        }
                    }
                }
                AppEvent::ThumbFailed(id, file_name) => {
                    log_line(&format!(
                        "Thumbnail generation failed for {} ({})",
                        id, file_name
                    ));
                    let mut st = state.borrow_mut();
                    if st.last_error.is_none() {
                        st.last_error = Some(format!(
                            "Could not generate preview thumbnail for \"{}\". It may use an unsupported codec.",
                            file_name
                        ));
                    }
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::RelocateFile(id) => {
                    let mut st = state.borrow_mut();
                    if !st.file_dialog_open {
                        st.file_dialog_open = true;
                        spawn_relocate_picker_worker(id, proxy.clone());
                    }
                }
                AppEvent::FileRelocated { id, path } => {
                    let mut thumb_item = None;
                    {
                        let mut st = state.borrow_mut();
                        st.file_dialog_open = false;
                        if let Some(new_path) = path {
                            match st.config.relocate_wallpaper(&id, new_path) {
                                Ok((resolved, kind)) => {
                                    st.last_error = None;
                                    thumb_item = Some((id.clone(), resolved, kind));
                                    let is_assigned = st.config.active_wallpaper_id.as_deref()
                                        == Some(&id)
                                        || st.config.per_monitor.values().any(|v| v == &id);
                                    if is_assigned {
                                        st.recovery_tracker.reset();
                                        st.reconcile_wallpapers(&tray, false);
                                    }
                                    st.persist_config();
                                }
                                Err(msg) => {
                                    log_line(&format!("Locate file rejected for {}: {}", id, msg));
                                    st.last_error = Some(msg);
                                }
                            }
                        }
                        if let Some(ui) = &ui_window {
                            ui.push_state(&st.ui_payload());
                        }
                    }
                    if let Some(item) = thumb_item {
                        spawn_thumb_worker(vec![item], proxy.clone());
                    }
                }
                AppEvent::RescanMissing => {
                    let to_thumb = {
                        let mut st = state.borrow_mut();
                        st.reconcile_wallpapers(&tray, false);
                        let res = st.missing_thumbs_for_present_files();
                        if let Some(ui) = &ui_window {
                            ui.push_state(&st.ui_payload());
                        }
                        res
                    };
                    spawn_thumb_worker(to_thumb, proxy.clone());
                }
                AppEvent::DismissError => {
                    let mut st = state.borrow_mut();
                    st.last_error = None;
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::DragOverlay(active) => {
                    if let Some(ui) = &ui_window {
                        ui.set_drag_overlay(active);
                    }
                }
                AppEvent::FrameTick => {
                    if let Ok(mut st) = state.try_borrow_mut() {
                        let had_err = st.last_error.is_some();
                        let mut device_lost_hr: Option<i32> = None;
                        let mut new_media_err: Option<(String, u32)> = None;

                        {
                            let EngineState {
                                players,
                                logged_first_frame,
                                ..
                            } = &mut *st;
                            for (mon_id, player) in players.iter_mut() {
                                match player.tick_frame() {
                                    TickOutcome::DeviceLost(hr) => {
                                        device_lost_hr = Some(hr);
                                        break;
                                    }
                                    TickOutcome::MediaError(code) => {
                                        if new_media_err.is_none() {
                                            new_media_err = Some((mon_id.clone(), code));
                                        }
                                    }
                                    TickOutcome::Presented => {
                                        if !logged_first_frame.contains(mon_id) {
                                            logged_first_frame.insert(mon_id.clone());
                                            log_line(&format!(
                                                "first video frame presented on {}",
                                                mon_id
                                            ));
                                        }
                                    }
                                    TickOutcome::Idle | TickOutcome::Skipped => {}
                                }
                            }
                        }

                        if let Some(hr) = device_lost_hr {
                            st.handle_device_lost(hr, &tray);
                            if let Some(ui) = &ui_window {
                                ui.push_state(&st.ui_payload());
                            }
                        } else if let Some((mon_id, code)) = new_media_err {
                            if !had_err {
                                log_line(&format!(
                                    "MediaEngine playback error on {} (code 0x{:08X})",
                                    mon_id, code
                                ));
                                st.last_error =
                                    Some(format_media_error_message(code).to_string());
                            }
                            st.sync_playback_timer(&tray);
                            if let Some(ui) = &ui_window {
                                ui.push_state(&st.ui_payload());
                            }
                        }
                    }
                }
                AppEvent::WatcherTick => {
                    let mut changed = false;
                    if let Ok(mut st) = state.try_borrow_mut() {
                        if st.has_live() {
                            let fs = if st.config.settings.pause_on_fullscreen {
                                is_fullscreen_app_active()
                            } else {
                                false
                            };
                            let bat = if st.config.settings.pause_on_battery {
                                is_on_battery()
                            } else {
                                false
                            };
                            if st.fullscreen_paused != fs || st.battery_paused != bat {
                                st.fullscreen_paused = fs;
                                st.battery_paused = bat;
                                st.sync_playback_timer(&tray);
                                changed = true;
                            }
                        }
                        if changed {
                            if let Some(ui) = &ui_window {
                                ui.push_state(&st.ui_payload());
                            }
                        }
                    }
                }
                AppEvent::VolumeSaveTick => {
                    let mut st = state.borrow_mut();
                    if st.volume_debounce.dirty {
                        st.persist_config();
                        if st.last_error.is_some() {
                            if let Some(ui) = &ui_window {
                                ui.push_state(&st.ui_payload());
                            }
                        }
                    }
                }
                AppEvent::SessionLocked(locked) => {
                    let mut st = state.borrow_mut();
                    st.session_locked = locked;
                    st.sync_playback_timer(&tray);
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::PowerSuspend => {
                    let mut st = state.borrow_mut();
                    if !st.system_suspended {
                        st.system_suspended = true;
                        log_line("Power suspend: pausing live wallpaper timers and players");
                        st.sync_playback_timer(&tray);
                        if let Some(ui) = &ui_window {
                            ui.push_state(&st.ui_payload());
                        }
                    }
                }
                AppEvent::PowerResume => {
                    let mut st = state.borrow_mut();
                    let now = Instant::now();
                    let duplicate_resume = !st.system_suspended
                        && st
                            .last_resume_at
                            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(2));
                    if duplicate_resume {
                        return;
                    }
                    st.system_suspended = false;
                    st.last_resume_at = Some(now);
                    st.recovery_tracker.reset();
                    log_line("Power resume: restoring display host and wallpaper playback");
                    st.reconcile_wallpapers(&tray, true);
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::TaskbarCreated => {
                    let mut st = state.borrow_mut();
                    st.recovery_tracker.reset();
                    st.reconcile_wallpapers(&tray, true);
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::DisplayChanged => {
                    let mut st = state.borrow_mut();
                    st.recovery_tracker.reset();
                    st.apply_all_configured(&tray);
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::TogglePause => {
                    let mut st = state.borrow_mut();
                    st.manual_paused = !st.manual_paused;
                    st.sync_playback_timer(&tray);
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::ToggleMute => {
                    let mut st = state.borrow_mut();
                    let next = !st.config.settings.muted;
                    st.apply_settings_patch(
                        SettingsPatch {
                            fit_mode: None,
                            theme: None,
                            muted: Some(next),
                            volume: None,
                            pause_on_fullscreen: None,
                            pause_on_battery: None,
                            eco_mode: None,
                            launch_on_startup: None,
                            start_minimized: None,
                            apply_to_all: None,
                        },
                        &tray,
                    );
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::ToggleStartup => {
                    let mut st = state.borrow_mut();
                    let next = !st.config.settings.launch_on_startup;
                    st.apply_settings_patch(
                        SettingsPatch {
                            fit_mode: None,
                            theme: None,
                            muted: None,
                            volume: None,
                            pause_on_fullscreen: None,
                            pause_on_battery: None,
                            eco_mode: None,
                            launch_on_startup: Some(next),
                            start_minimized: None,
                            apply_to_all: None,
                        },
                        &tray,
                    );
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::PickFiles => {
                    let mut st = state.borrow_mut();
                    if !st.file_dialog_open {
                        st.file_dialog_open = true;
                        spawn_file_picker_worker(proxy.clone());
                    }
                }
                AppEvent::FilesPicked(files) => {
                    let to_thumb = {
                        let mut st = state.borrow_mut();
                        st.file_dialog_open = false;
                        if let Some(paths) = files {
                            let res = st.add_files(paths, &tray);
                            if let Some(ui) = &ui_window {
                                ui.push_state(&st.ui_payload());
                            }
                            res
                        } else {
                            Vec::new()
                        }
                    };
                    spawn_thumb_worker(to_thumb, proxy.clone());
                }
                AppEvent::AddFiles(paths) => {
                    let to_thumb = {
                        let mut st = state.borrow_mut();
                        let res = st.add_files(paths, &tray);
                        if let Some(ui) = &ui_window {
                            ui.push_state(&st.ui_payload());
                        }
                        res
                    };
                    spawn_thumb_worker(to_thumb, proxy.clone());
                }
                AppEvent::ApplyWallpaper { id, monitor_id } => {
                    let mut st = state.borrow_mut();
                    let caps = platform_capabilities();
                    let is_video = st
                        .config
                        .find_wallpaper(&id)
                        .is_some_and(|w| w.kind == WallpaperKind::Video);
                    if is_video && !caps.supports_live {
                        st.last_error = Some(format!(
                            "Live video wallpapers are not supported on {}. Static image wallpapers work normally.",
                            caps.os_label
                        ));
                        if let Some(ui) = &ui_window {
                            ui.push_state(&st.ui_payload());
                        }
                    } else {
                        st.manual_paused = false;
                        st.recovery_tracker.reset();
                        if st.config.settings.apply_to_all
                            || !caps.supports_per_monitor
                            || monitor_id.is_none()
                        {
                            st.config.active_wallpaper_id = Some(id);
                        } else if let Some(mid) = monitor_id {
                            st.config.per_monitor.insert(mid, id);
                        }
                        st.apply_all_configured(&tray);
                        st.persist_config();
                        trim_memory();
                        if let Some(ui) = &ui_window {
                            ui.push_state(&st.ui_payload());
                        }
                    }
                }
                AppEvent::RemoveWallpaper(id) => {
                    let mut st = state.borrow_mut();
                    let was_active = st.config.active_wallpaper_id.as_deref() == Some(&id)
                        || st.config.per_monitor.values().any(|v| v == &id);
                    st.config.remove_wallpaper(&id);
                    if was_active {
                        st.apply_all_configured(&tray);
                        trim_memory();
                    }
                    st.persist_config();
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::StopLive => {
                    let mut st = state.borrow_mut();
                    st.players.clear();
                    st.config.active_wallpaper_id = None;
                    st.config.per_monitor.clear();
                    st.sync_playback_timer(&tray);
                    st.persist_config();
                    trim_memory();
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::UpdateSettings(patch) => {
                    let mut st = state.borrow_mut();
                    let vol_only = is_volume_only_patch(&patch);
                    st.apply_settings_patch(patch, &tray);
                    if !vol_only {
                        if let Some(ui) = &ui_window {
                            ui.set_theme(st.config.settings.theme == ThemeMode::Dark);
                            ui.push_state(&st.ui_payload());
                        }
                    }
                }
                AppEvent::CheckUpdates { manual } => {
                    let mut st = state.borrow_mut();
                    if matches!(
                        st.update_state,
                        UpdateState::Checking
                            | UpdateState::Downloading { .. }
                            | UpdateState::Verifying { .. }
                    ) {
                        return;
                    }
                    st.update_state = UpdateState::Checking;
                    let channel = st.config.updates.channel;
                    if manual {
                        if let Some(ui) = &ui_window {
                            ui.push_state(&st.ui_payload());
                        }
                    }
                    spawn_update_check_worker(channel, manual, proxy.clone());
                }
                AppEvent::UpdateCheckCompleted { manual, result } => {
                    let mut st = state.borrow_mut();
                    let now = now_epoch_secs();
                    match result {
                        Ok(ManifestEval::UpToDate) => {
                            st.config.updates.last_checked_at = now;
                            st.active_offer = None;
                            st.staged_update = None;
                            st.update_state = UpdateState::UpToDate { checked_at: now };
                            st.persist_config();
                        }
                        Ok(ManifestEval::UpdateAvailable(rel)) => {
                            st.config.updates.last_checked_at = now;
                            let version_str = rel.version.to_string();
                            let asset_name = filename_from_url(&rel.asset.url, &rel.asset_key);
                            let skipped = st
                                .config
                                .updates
                                .skipped_version
                                .as_deref()
                                .is_some_and(|v| v == version_str);
                            st.active_offer = Some(ActiveOffer {
                                release: rel.clone(),
                                asset_name: asset_name.clone(),
                            });
                            st.staged_update = None;
                            if skipped && !manual {
                                st.update_state = UpdateState::UpToDate { checked_at: now };
                            } else {
                                st.update_state = UpdateState::Available {
                                    version: version_str,
                                    published_at: rel.published_at,
                                    release_notes: rel.release_notes,
                                    asset_key: rel.asset_key,
                                    asset_name,
                                    asset_size: rel.asset.size,
                                };
                            }
                            st.persist_config();
                        }
                        Err(UpdateCheckFailure::NotConfigured(reason)) => {
                            st.update_state = UpdateState::NotConfigured { reason };
                        }
                        Err(UpdateCheckFailure::Failed(err)) => {
                            log_line(&format!("Update check failed: {err}"));
                            if manual {
                                st.update_state = UpdateState::Error { message: err };
                            } else {
                                st.update_state = match configured_production_source() {
                                    Ok(_) => UpdateState::Idle,
                                    Err(reason) => UpdateState::NotConfigured { reason },
                                };
                            }
                        }
                    }
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::DownloadUpdate => {
                    let mut st = state.borrow_mut();
                    let Some(offer) = st.active_offer.clone() else {
                        return;
                    };
                    if matches!(
                        st.update_state,
                        UpdateState::Downloading { .. } | UpdateState::Verifying { .. }
                    ) {
                        return;
                    }
                    st.update_cancel.store(false, Ordering::SeqCst);
                    st.update_state = UpdateState::Downloading {
                        version: offer.release.version.to_string(),
                        received_bytes: 0,
                        total_bytes: offer.release.asset.size,
                    };
                    let cancel_flag = st.update_cancel.clone();
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                    spawn_update_download_worker(offer, cancel_flag, proxy.clone());
                }
                AppEvent::CancelUpdate => {
                    let mut st = state.borrow_mut();
                    st.update_cancel.store(true, Ordering::SeqCst);
                    st.update_state = UpdateState::Cancelled;
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::UpdateDownloadProgress {
                    version,
                    received_bytes,
                    total_bytes,
                } => {
                    let mut st = state.borrow_mut();
                    if st.update_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    st.update_state = if received_bytes >= total_bytes && total_bytes > 0 {
                        UpdateState::Verifying { version }
                    } else {
                        UpdateState::Downloading {
                            version,
                            received_bytes,
                            total_bytes,
                        }
                    };
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::UpdateDownloadCompleted {
                    version,
                    staged_path,
                    expected_sha256,
                    expected_size,
                    cancelled,
                    error,
                } => {
                    let mut st = state.borrow_mut();
                    if cancelled || st.update_cancel.load(Ordering::Relaxed) {
                        st.staged_update = None;
                        st.update_state = UpdateState::Cancelled;
                    } else if let Some(err) = error {
                        log_line(&format!("Update download/verify failed: {err}"));
                        st.staged_update = None;
                        st.update_state = UpdateState::Error { message: err };
                    } else if let Some(path) = staged_path {
                        let can_auto = st.install_mode.can_auto_install()
                            && !path
                                .extension()
                                .and_then(|s| s.to_str())
                                .is_some_and(|e| {
                                    e.eq_ignore_ascii_case("gz")
                                        || e.eq_ignore_ascii_case("deb")
                                        || e.eq_ignore_ascii_case("dmg")
                                });
                        let action_hint = if can_auto {
                            "Verified signature and SHA-256 checksum. Ready to install and restart."
                                .to_string()
                        } else {
                            "Verified signature and SHA-256 checksum. Click Open Verified Download to install manually."
                                .to_string()
                        };
                        st.update_state = UpdateState::ReadyToInstall {
                            version: version.clone(),
                            staged_path: path.to_string_lossy().into_owned(),
                            can_auto_install: can_auto,
                            action_hint,
                        };
                        st.staged_update = Some(StagedUpdate {
                            version,
                            staged_path: path,
                            expected_sha256,
                            expected_size,
                        });
                    }
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::InstallUpdate => {
                    let outcome = {
                        let mut st = state.borrow_mut();
                        let Some(staged) = st.staged_update.clone() else {
                            return;
                        };
                        match prepare_and_launch_verified_update(
                            st.install_mode,
                            &staged.staged_path,
                            &staged.expected_sha256,
                            staged.expected_size,
                        ) {
                            Ok(InstallActionOutcome::ExitForRestart) => {
                                st.flush_pending_volume(&tray);
                                Some(true)
                            }
                            Ok(InstallActionOutcome::ManualActionOpened(msg)) => {
                                st.update_state = UpdateState::ReadyToInstall {
                                    version: staged.version,
                                    staged_path: staged.staged_path.to_string_lossy().into_owned(),
                                    can_auto_install: false,
                                    action_hint: msg,
                                };
                                None
                            }
                            Err(err) => {
                                log_line(&format!("Update install handoff failed: {err}"));
                                st.update_state = UpdateState::Error { message: err };
                                None
                            }
                        }
                    };
                    if outcome == Some(true) {
                        ui_window = None;
                        state.borrow_mut().players.clear();
                        *control_flow = ControlFlow::Exit;
                    } else if let Some(ui) = &ui_window {
                        ui.push_state(&state.borrow().ui_payload());
                    }
                }
                AppEvent::SkipUpdateVersion => {
                    let mut st = state.borrow_mut();
                    if let Some(offer) = &st.active_offer {
                        st.config.updates.skipped_version = Some(offer.release.version.to_string());
                        st.persist_config();
                    }
                    st.update_state = UpdateState::UpToDate {
                        checked_at: st.config.updates.last_checked_at,
                    };
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::SetUpdateFrequency(frequency) => {
                    let mut st = state.borrow_mut();
                    st.config.updates.auto_check = frequency;
                    st.persist_config();
                    if let Some(ui) = &ui_window {
                        ui.push_state(&st.ui_payload());
                    }
                }
                AppEvent::Quit => {
                    state.borrow_mut().flush_pending_volume(&tray);
                    ui_window = None;
                    state.borrow_mut().players.clear();
                    *control_flow = ControlFlow::Exit;
                }
            },
            Event::LoopDestroyed => {
                state.borrow_mut().flush_pending_volume(&tray);
                state.borrow_mut().players.clear();
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_mon(id: &str, left: i32, width: i32, height: i32) -> MonitorInfo {
        MonitorInfo {
            id: id.to_string(),
            left,
            top: 0,
            width,
            height,
            is_primary: left == 0,
        }
    }

    fn mk_item(id: &str, path: &str, kind: WallpaperKind) -> WallpaperItem {
        WallpaperItem {
            id: id.to_string(),
            name: id.to_string(),
            path: PathBuf::from(path),
            kind,
            thumb_path: None,
            added_at: 0,
        }
    }

    #[test]
    fn volume_debounce_only_flushes_after_interval_or_explicit_save() {
        let mut deb = VolumeDebounce::default();
        let t0 = Instant::now();
        assert!(!deb.should_flush_immediately(t0, Duration::from_millis(350)));

        deb.mark_dirty();
        assert!(!deb.should_flush_immediately(t0, Duration::from_millis(350)));

        deb.mark_saved(t0);
        assert!(!deb.dirty);

        deb.mark_dirty();
        assert!(!deb
            .should_flush_immediately(t0 + Duration::from_millis(100), Duration::from_millis(350)));
        assert!(deb
            .should_flush_immediately(t0 + Duration::from_millis(400), Duration::from_millis(350)));
    }

    #[test]
    fn volume_only_patch_detection() {
        let vol_only = SettingsPatch {
            fit_mode: None,
            theme: None,
            muted: None,
            volume: Some(0.75),
            pause_on_fullscreen: None,
            pause_on_battery: None,
            eco_mode: None,
            launch_on_startup: None,
            start_minimized: None,
            apply_to_all: None,
        };
        assert!(is_volume_only_patch(&vol_only));

        let mixed = SettingsPatch {
            muted: Some(false),
            ..vol_only
        };
        assert!(!is_volume_only_patch(&mixed));
    }

    #[test]
    fn recovery_tracker_caps_loops_and_resets_after_window() {
        let mut rt = RecoveryTracker::default();
        let t0 = Instant::now();
        assert!(rt.record_attempt(t0));
        assert!(rt.record_attempt(t0 + Duration::from_secs(1)));
        assert!(rt.record_attempt(t0 + Duration::from_secs(2)));
        assert!(!rt.record_attempt(t0 + Duration::from_secs(3)));
        assert!(rt.exhausted);

        // Resets automatically after RECOVERY_WINDOW
        assert!(rt.record_attempt(t0 + RECOVERY_WINDOW + Duration::from_secs(5)));
        assert!(!rt.exhausted);

        rt.reset();
        assert_eq!(rt.attempts_in_window, 0);
    }

    #[test]
    fn timer_schedule_disables_unneeded_timers() {
        let idle = compute_timer_schedule(false, 0, true, true, false);
        assert!(!idle.frame_active);
        assert!(!idle.watcher_active);

        let paused = compute_timer_schedule(true, 2, true, true, false);
        assert!(!paused.frame_active);
        assert!(paused.watcher_active);

        let no_watchers = compute_timer_schedule(false, 1, false, false, true);
        assert!(no_watchers.frame_active);
        assert_eq!(no_watchers.frame_interval_ms, 33);
        assert!(!no_watchers.watcher_active);
    }

    #[test]
    fn reconcile_preserves_unaffected_monitors_and_cleans_disconnected() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aurapaper_reconcile_{now}"));
        std::fs::create_dir_all(&dir).unwrap();
        let vid_a = dir.join("a.mp4");
        let vid_b = dir.join("b.mp4");
        std::fs::write(&vid_a, b"a").unwrap();
        std::fs::write(&vid_b, b"b").unwrap();

        let mut existing = HashMap::new();
        existing.insert(
            "DISP1".into(),
            PlayerSnapshot {
                bounds: (0, 0, 1920, 1080),
                path: vid_a.clone(),
            },
        );
        existing.insert(
            "DISP2".into(),
            PlayerSnapshot {
                bounds: (1920, 0, 1920, 1080),
                path: vid_a.clone(),
            },
        );
        existing.insert(
            "DISP_GONE".into(),
            PlayerSnapshot {
                bounds: (3840, 0, 1920, 1080),
                path: vid_a.clone(),
            },
        );

        let desired = vec![
            (
                mk_mon("DISP1", 0, 1920, 1080),
                Some(mk_item("a", &vid_a.to_string_lossy(), WallpaperKind::Video)),
            ),
            (
                mk_mon("DISP2", 1920, 1920, 1080),
                Some(mk_item("b", &vid_b.to_string_lossy(), WallpaperKind::Video)),
            ),
            (
                mk_mon("DISP3", 3840, 2560, 1440),
                Some(mk_item("b", &vid_b.to_string_lossy(), WallpaperKind::Video)),
            ),
        ];

        let plan = compute_reconcile_plan(&existing, &desired, false, false);
        assert_eq!(plan.keep_ids, vec!["DISP1".to_string()]);
        assert!(plan.remove_ids.contains(&"DISP2".to_string()));
        assert!(plan.remove_ids.contains(&"DISP_GONE".to_string()));
        assert_eq!(plan.create_targets.len(), 2);

        // When force_recreate_all is true (e.g. sleep/wake or device reset), even DISP1 is recreated
        let forced = compute_reconcile_plan(&existing, &desired, false, true);
        assert!(forced.keep_ids.is_empty());
        assert!(forced.remove_ids.contains(&"DISP1".to_string()));
        assert_eq!(forced.create_targets.len(), 3);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pause_reason_priority_handles_sleep_lock_manual_fullscreen_battery() {
        let mut st = EngineState::new();
        st.config.settings.pause_on_fullscreen = true;
        st.config.settings.pause_on_battery = true;

        assert_eq!(st.effective_pause_reason(), PauseReason::None);

        st.battery_paused = true;
        assert_eq!(st.effective_pause_reason(), PauseReason::Battery);

        st.fullscreen_paused = true;
        assert_eq!(st.effective_pause_reason(), PauseReason::Fullscreen);

        st.manual_paused = true;
        assert_eq!(st.effective_pause_reason(), PauseReason::Manual);

        st.session_locked = true;
        assert_eq!(st.effective_pause_reason(), PauseReason::SessionLocked);

        st.system_suspended = true;
        assert_eq!(st.effective_pause_reason(), PauseReason::Suspended);

        st.system_suspended = false;
        assert_eq!(st.effective_pause_reason(), PauseReason::SessionLocked);
    }

    #[test]
    fn user_friendly_error_formatters_cover_media_and_import_cases() {
        assert!(format_media_error_message(1).contains("aborted"));
        assert!(format_media_error_message(2).contains("read"));
        assert!(format_media_error_message(3).contains("decode"));
        assert!(format_media_error_message(4).contains("Unsupported"));
        assert!(format_media_error_message(99).contains("aurapaper.log"));

        let one = summarize_skipped_imports(&[("note.txt".into(), "Skipped note".into())]);
        assert_eq!(one, "Skipped note");
        let many = summarize_skipped_imports(&[
            ("a.txt".into(), "A".into()),
            ("b.doc".into(), "B".into()),
        ]);
        assert!(many.contains("Skipped 2 unsupported"));
    }

    #[test]
    fn start_minimized_requires_tray_and_active_wallpaper() {
        assert!(!should_start_minimized(false, true, true, false));
        assert!(!should_start_minimized(true, true, true, false));
        assert!(!should_start_minimized(true, true, false, true));
        assert!(should_start_minimized(false, true, true, true));
        assert!(should_start_minimized(true, false, true, true));
        assert!(!should_start_minimized(false, false, true, true));
    }
}
