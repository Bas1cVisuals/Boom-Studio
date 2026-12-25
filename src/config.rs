use crate::updater::UpdateConfig;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CURRENT_SCHEMA_VERSION: u32 = 3;

fn default_legacy_schema_version() -> u32 {
    1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallpaperKind {
    Static,
    Video,
}

impl WallpaperKind {
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "bmp" => Some(Self::Static),
            "mp4" | "webm" | "mkv" | "mov" | "wmv" | "avi" | "m4v" => Some(Self::Video),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FitMode {
    #[default]
    Fill,
    Fit,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WallpaperItem {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub kind: WallpaperKind,
    pub thumb_path: Option<PathBuf>,
    pub added_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub fit_mode: FitMode,
    pub theme: ThemeMode,
    pub muted: bool,
    pub volume: f32,
    pub pause_on_fullscreen: bool,
    pub pause_on_battery: bool,
    pub eco_mode: bool,
    pub launch_on_startup: bool,
    pub start_minimized: bool,
    pub apply_to_all: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fit_mode: FitMode::Fill,
            theme: ThemeMode::Dark,
            muted: true,
            volume: 0.4,
            pause_on_fullscreen: true,
            pause_on_battery: true,
            eco_mode: false,
            launch_on_startup: false,
            start_minimized: true,
            apply_to_all: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(default = "default_legacy_schema_version")]
    pub schema_version: u32,
    pub wallpapers: Vec<WallpaperItem>,
    pub active_wallpaper_id: Option<String>,
    pub per_monitor: HashMap<String, String>,
    pub settings: Settings,
    pub updates: UpdateConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            wallpapers: Vec::new(),
            active_wallpaper_id: None,
            per_monitor: HashMap::new(),
            settings: Settings::default(),
            updates: UpdateConfig::default(),
        }
    }
}

pub fn normalize_windows_path(path: PathBuf) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{}", stripped))
    } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path
    }
}

/// Canonicalizes a path string for deduplication.
/// When `case_insensitive` is true (Windows), normalizes slashes and ASCII casing
/// and strips extended-length `\\?\` prefixes.
fn dedup_key_with_mode(path: &Path, case_insensitive: bool) -> String {
    let normalized = normalize_windows_path(path.to_path_buf());
    let s = normalized.to_string_lossy();
    if case_insensitive {
        s.replace('/', "\\").to_ascii_lowercase()
    } else {
        s.into_owned()
    }
}

pub fn path_dedup_key(path: &Path) -> String {
    dedup_key_with_mode(path, cfg!(target_os = "windows"))
}

pub fn paths_equivalent(a: &Path, b: &Path) -> bool {
    path_dedup_key(a) == path_dedup_key(b)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadReport {
    pub migrated_from_version: Option<u32>,
    pub backup_path: Option<PathBuf>,
    pub load_warning: Option<String>,
}

impl AppConfig {
    pub fn data_dir() -> PathBuf {
        #[cfg(target_os = "windows")]
        {
            if let Some(local) = std::env::var_os("LOCALAPPDATA") {
                return PathBuf::from(local).join("Aurapaper");
            }
            if let Some(home) = std::env::var_os("USERPROFILE") {
                return PathBuf::from(home).join(".aurapaper");
            }
            PathBuf::from(".aurapaper")
        }
        #[cfg(not(target_os = "windows"))]
        {
            if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
                return PathBuf::from(xdg).join("aurapaper");
            }
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home).join(".local/share/aurapaper");
            }
            PathBuf::from(".aurapaper")
        }
    }

    pub fn thumbs_dir() -> PathBuf {
        Self::data_dir().join("thumbs")
    }

    pub fn config_path() -> PathBuf {
        Self::data_dir().join("config.json")
    }

    pub fn load() -> (Self, LoadReport) {
        Self::load_from_path(&Self::config_path())
    }

    pub fn load_from_path(path: &Path) -> (Self, LoadReport) {
        let mut report = LoadReport {
            migrated_from_version: None,
            backup_path: None,
            load_warning: None,
        };

        if !path.exists() {
            return (Self::default(), report);
        }

        let raw = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                report.load_warning =
                    Some(format!("Failed to read config {}: {e}", path.display()));
                return (Self::default(), report);
            }
        };

        let mut cfg = match serde_json::from_str::<Self>(&raw) {
            Ok(c) => c,
            Err(e) => {
                let bak = path.with_extension("json.corrupt.bak");
                let _ = fs::copy(path, &bak);
                report.backup_path = Some(bak.clone());
                report.load_warning = Some(format!(
                    "Config {} was invalid ({e}); backed up to {}",
                    path.display(),
                    bak.display()
                ));
                return (Self::default(), report);
            }
        };

        if let Some(from_ver) = cfg.migrate() {
            report.migrated_from_version = Some(from_ver);
        }
        (cfg, report)
    }

    /// Migrates older schema versions (e.g., v0.1.0 unversioned config) to `CURRENT_SCHEMA_VERSION`.
    /// Preserves existing settings, library items, and active/per-monitor wallpaper assignments.
    pub fn migrate(&mut self) -> Option<u32> {
        self.settings.volume = self.settings.volume.clamp(0.0, 1.0);
        if self.schema_version >= CURRENT_SCHEMA_VERSION {
            for w in &mut self.wallpapers {
                w.path = normalize_windows_path(w.path.clone());
            }
            return None;
        }

        let original_version = self.schema_version;

        // Normalize all paths and deduplicate any legacy case/UNC duplicates while remapping IDs.
        let mut seen_keys: HashMap<String, String> = HashMap::new();
        let mut id_remap: HashMap<String, String> = HashMap::new();
        let mut deduped = Vec::with_capacity(self.wallpapers.len());

        for mut w in std::mem::take(&mut self.wallpapers) {
            w.path = normalize_windows_path(w.path);
            let key = path_dedup_key(&w.path);
            if let Some(canonical_id) = seen_keys.get(&key) {
                id_remap.insert(w.id.clone(), canonical_id.clone());
            } else {
                seen_keys.insert(key, w.id.clone());
                deduped.push(w);
            }
        }
        self.wallpapers = deduped;

        if let Some(active) = &self.active_wallpaper_id {
            if let Some(mapped) = id_remap.get(active) {
                self.active_wallpaper_id = Some(mapped.clone());
            }
        }
        for val in self.per_monitor.values_mut() {
            if let Some(mapped) = id_remap.get(val) {
                *val = mapped.clone();
            }
        }

        self.schema_version = CURRENT_SCHEMA_VERSION;
        Some(original_version)
    }

    pub fn save(&self) -> Result<()> {
        Self::save_to_path(self, &Self::config_path())
    }

    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .context("Config path has no parent directory")?;
        fs::create_dir_all(dir).with_context(|| format!("create dir {}", dir.display()))?;
        if path == Self::config_path() {
            let thumbs = Self::thumbs_dir();
            fs::create_dir_all(&thumbs)
                .with_context(|| format!("create dir {}", thumbs.display()))?;
        }

        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(self)?;
        fs::write(&tmp, json).with_context(|| format!("write {}", tmp.display()))?;
        fs::rename(&tmp, path)
            .with_context(|| format!("replace {} with {}", path.display(), tmp.display()))?;
        Ok(())
    }

    pub fn add_wallpaper(
        &mut self,
        path: PathBuf,
        thumb_path: Option<PathBuf>,
    ) -> Option<WallpaperItem> {
        let kind = WallpaperKind::from_path(&path)?;
        let canonical = normalize_windows_path(fs::canonicalize(&path).unwrap_or(path));

        if let Some(existing) = self
            .wallpapers
            .iter_mut()
            .find(|w| paths_equivalent(&w.path, &canonical))
        {
            if existing.thumb_path.is_none() && thumb_path.is_some() {
                existing.thumb_path = thumb_path;
            }
            return Some(existing.clone());
        }

        let name = canonical
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Wallpaper")
            .to_string();

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let existing_ids: HashSet<&str> = self.wallpapers.iter().map(|w| w.id.as_str()).collect();
        let mut id = make_id(&canonical, now);
        let mut suffix = 1u32;
        while existing_ids.contains(id.as_str()) {
            id = format!("{}_{}", make_id(&canonical, now), suffix);
            suffix += 1;
        }

        let item = WallpaperItem {
            id,
            name,
            path: canonical,
            kind,
            thumb_path,
            added_at: now,
        };
        self.wallpapers.insert(0, item.clone());
        Some(item)
    }

    pub fn remove_wallpaper(&mut self, id: &str) -> bool {
        let before = self.wallpapers.len();
        if let Some(item) = self.wallpapers.iter().find(|w| w.id == id) {
            if let Some(thumb) = &item.thumb_path {
                let _ = fs::remove_file(thumb);
            }
        }
        self.wallpapers.retain(|w| w.id != id);
        if self.active_wallpaper_id.as_deref() == Some(id) {
            self.active_wallpaper_id = None;
        }
        self.per_monitor.retain(|_, v| v != id);
        self.wallpapers.len() != before
    }

    pub fn validate_import_path(path: &Path) -> std::result::Result<(), String> {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
        if path.is_dir() {
            return Err(format!(
                "\"{name}\" is a folder. Choose or drop individual image or video files."
            ));
        }
        if !path.is_file() {
            return Err(format!("\"{name}\" could not be found or opened."));
        }
        if WallpaperKind::from_path(path).is_none() {
            return Err(format!(
                "\"{name}\" is not a supported format (MP4, WebM, MKV, MOV, WMV, AVI, M4V, PNG, JPG, WebP, BMP)."
            ));
        }
        Ok(())
    }

    pub fn relocate_wallpaper(
        &mut self,
        id: &str,
        new_path: PathBuf,
    ) -> std::result::Result<(PathBuf, WallpaperKind), String> {
        Self::validate_import_path(&new_path)?;
        let kind = WallpaperKind::from_path(&new_path)
            .ok_or_else(|| "Unsupported wallpaper file type.".to_string())?;
        let canonical = normalize_windows_path(fs::canonicalize(&new_path).unwrap_or(new_path));

        if self
            .wallpapers
            .iter()
            .any(|w| w.id != id && paths_equivalent(&w.path, &canonical))
        {
            return Err("That file is already in your library.".to_string());
        }

        let item = self
            .wallpapers
            .iter_mut()
            .find(|w| w.id == id)
            .ok_or_else(|| "Wallpaper entry no longer exists.".to_string())?;

        if let Some(old_thumb) = item.thumb_path.take() {
            let _ = fs::remove_file(old_thumb);
        }
        if let Some(stem) = canonical.file_stem().and_then(|s| s.to_str()) {
            item.name = stem.to_string();
        }
        item.path = canonical.clone();
        item.kind = kind;

        Ok((canonical, kind))
    }

    pub fn find_wallpaper(&self, id: &str) -> Option<&WallpaperItem> {
        self.wallpapers.iter().find(|w| w.id == id)
    }

    pub fn is_item_missing(item: &WallpaperItem) -> bool {
        !item.path.exists()
    }

    pub fn wallpaper_for_monitor(&self, monitor_id: &str) -> Option<&WallpaperItem> {
        if self.settings.apply_to_all {
            self.active_wallpaper_id
                .as_deref()
                .and_then(|id| self.find_wallpaper(id))
        } else {
            self.per_monitor
                .get(monitor_id)
                .or(self.active_wallpaper_id.as_ref())
                .and_then(|id| self.find_wallpaper(id))
        }
    }
}

fn make_id(path: &Path, ts: u64) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in path_dedup_key(path).as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("wp_{:016x}_{}", hash, ts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config_path(tag: &str) -> PathBuf {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!("aurapaper_test_{tag}_{now}_{}", std::process::id()))
            .join("config.json")
    }

    #[test]
    fn detects_supported_extensions() {
        assert_eq!(
            WallpaperKind::from_path(Path::new("forest.PNG")),
            Some(WallpaperKind::Static)
        );
        assert_eq!(
            WallpaperKind::from_path(Path::new("loop.mp4")),
            Some(WallpaperKind::Video)
        );
        assert_eq!(
            WallpaperKind::from_path(Path::new("clip.WebM")),
            Some(WallpaperKind::Video)
        );
        assert_eq!(WallpaperKind::from_path(Path::new("notes.txt")), None);
    }

    #[test]
    fn normalizes_extended_windows_paths() {
        assert_eq!(
            normalize_windows_path(PathBuf::from(r"\\?\C:\Users\Test\bg.mp4")),
            PathBuf::from(r"C:\Users\Test\bg.mp4")
        );
        assert_eq!(
            normalize_windows_path(PathBuf::from(r"\\?\UNC\server\share\bg.png")),
            PathBuf::from(r"\\server\share\bg.png")
        );
        assert_eq!(
            normalize_windows_path(PathBuf::from(r"C:\Users\Test\bg.mp4")),
            PathBuf::from(r"C:\Users\Test\bg.mp4")
        );
    }

    #[test]
    fn deduplicates_case_and_unc_variants() {
        assert_eq!(
            dedup_key_with_mode(Path::new(r"\\?\C:\Wallpapers\Aura.MP4"), true),
            dedup_key_with_mode(Path::new(r"c:/wallpapers/aura.mp4"), true)
        );

        #[cfg(target_os = "windows")]
        {
            let mut cfg = AppConfig::default();
            let first = cfg
                .add_wallpaper(PathBuf::from(r"\\?\C:\FakeDir\Aura.MP4"), None)
                .unwrap();
            let second = cfg
                .add_wallpaper(PathBuf::from(r"c:/fakedir/aura.mp4"), None)
                .unwrap();
            assert_eq!(first.id, second.id);
            assert_eq!(cfg.wallpapers.len(), 1);
            assert_eq!(first.path, PathBuf::from(r"C:\FakeDir\Aura.MP4"));
        }
    }

    #[test]
    fn add_deduplicates_and_remove_cleans_active() {
        let mut cfg = AppConfig::default();
        let a = cfg
            .add_wallpaper(PathBuf::from("C:/nonexistent/alpha.mp4"), None)
            .unwrap();
        let b = cfg
            .add_wallpaper(PathBuf::from("C:/nonexistent/alpha.mp4"), None)
            .unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(cfg.wallpapers.len(), 1);

        cfg.active_wallpaper_id = Some(a.id.clone());
        cfg.per_monitor.insert("DISPLAY1".into(), a.id.clone());
        assert!(cfg.remove_wallpaper(&a.id));
        assert!(cfg.wallpapers.is_empty());
        assert!(cfg.active_wallpaper_id.is_none());
        assert!(cfg.per_monitor.is_empty());
    }

    #[test]
    fn per_monitor_assignment_and_fallback() {
        let mut cfg = AppConfig::default();
        let a = cfg
            .add_wallpaper(PathBuf::from("C:/nonexistent/a.png"), None)
            .unwrap();
        let b = cfg
            .add_wallpaper(PathBuf::from("C:/nonexistent/b.mp4"), None)
            .unwrap();

        cfg.active_wallpaper_id = Some(a.id.clone());
        cfg.per_monitor.insert("DISPLAY2".into(), b.id.clone());

        assert_eq!(cfg.wallpaper_for_monitor("DISPLAY2").unwrap().id, a.id);

        cfg.settings.apply_to_all = false;
        assert_eq!(cfg.wallpaper_for_monitor("DISPLAY2").unwrap().id, b.id);
        assert_eq!(cfg.wallpaper_for_monitor("DISPLAY1").unwrap().id, a.id);
    }

    #[test]
    fn migrates_v010_config_and_preserves_assignments() {
        let cfg_path = temp_config_path("v010_mig");
        let dir = cfg_path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();

        // v0.1.0 JSON has no schema_version, no eco_mode, and may contain \\?\ paths
        let v010_json = r#"{
          "wallpapers": [
            {
              "id": "wp_old_1",
              "name": "Cyber",
              "path": "\\\\?\\C:\\Media\\Cyber.mp4",
              "kind": "video",
              "thumb_path": null,
              "added_at": 1700000000
            },
            {
              "id": "wp_old_dup",
              "name": "Cyber",
              "path": "C:\\Media\\Cyber.mp4",
              "kind": "video",
              "thumb_path": null,
              "added_at": 1700000001
            }
          ],
          "active_wallpaper_id": "wp_old_dup",
          "per_monitor": {
            "DISPLAY1": "wp_old_dup"
          },
          "settings": {
            "fit_mode": "fit",
            "theme": "light",
            "muted": false,
            "volume": 1.8,
            "pause_on_fullscreen": true,
            "pause_on_battery": false,
            "launch_on_startup": true,
            "start_minimized": false,
            "apply_to_all": false
          }
        }"#;
        fs::write(&cfg_path, v010_json).unwrap();

        let (cfg, report) = AppConfig::load_from_path(&cfg_path);
        assert_eq!(report.migrated_from_version, Some(1));
        assert!(report.load_warning.is_none());
        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(cfg.wallpapers.len(), 1);
        assert_eq!(cfg.wallpapers[0].id, "wp_old_1");
        assert_eq!(cfg.wallpapers[0].path, PathBuf::from(r"C:\Media\Cyber.mp4"));
        assert_eq!(cfg.active_wallpaper_id.as_deref(), Some("wp_old_1"));
        assert_eq!(
            cfg.per_monitor.get("DISPLAY1").map(String::as_str),
            Some("wp_old_1")
        );
        assert_eq!(cfg.settings.fit_mode, FitMode::Fit);
        assert_eq!(cfg.settings.theme, ThemeMode::Light);
        assert!(!cfg.settings.muted);
        assert!((cfg.settings.volume - 1.0).abs() < f32::EPSILON);
        assert!(!cfg.settings.eco_mode);
        assert!(!cfg.settings.apply_to_all);
        assert_eq!(
            cfg.updates.auto_check,
            crate::updater::UpdateFrequency::Daily
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn migrates_v2_config_to_v3_with_update_defaults() {
        let cfg_path = temp_config_path("v2_mig");
        let dir = cfg_path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();

        let v2_json = r#"{
          "schema_version": 2,
          "wallpapers": [],
          "active_wallpaper_id": null,
          "per_monitor": {},
          "settings": { "fit_mode": "stretch", "theme": "light" }
        }"#;
        fs::write(&cfg_path, v2_json).unwrap();

        let (cfg, report) = AppConfig::load_from_path(&cfg_path);
        assert_eq!(report.migrated_from_version, Some(2));
        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(cfg.settings.fit_mode, FitMode::Stretch);
        assert_eq!(cfg.settings.theme, ThemeMode::Light);
        assert_eq!(
            cfg.updates.auto_check,
            crate::updater::UpdateFrequency::Daily
        );
        assert_eq!(
            cfg.updates.channel,
            crate::updater::manifest::UpdateChannel::Stable
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_config_creates_backup_and_surfaces_warning() {
        let cfg_path = temp_config_path("corrupt");
        let dir = cfg_path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();
        fs::write(&cfg_path, "{ not valid json").unwrap();

        let (cfg, report) = AppConfig::load_from_path(&cfg_path);
        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
        assert!(report.load_warning.is_some());
        assert!(report.backup_path.as_ref().is_some_and(|p| p.exists()));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn save_to_invalid_target_returns_explicit_error() {
        let cfg = AppConfig::default();
        let bad_path = PathBuf::from("");
        assert!(cfg.save_to_path(&bad_path).is_err());

        // Attempting to write config.json where config.json is a directory must fail explicitly
        let dir_as_file = temp_config_path("dir_conflict");
        fs::create_dir_all(&dir_as_file).unwrap();
        assert!(cfg.save_to_path(&dir_as_file).is_err());
        let _ = fs::remove_dir_all(dir_as_file.parent().unwrap());
    }

    #[test]
    fn detects_missing_vs_existing_source_file() {
        let cfg_path = temp_config_path("missing");
        let dir = cfg_path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();

        let existing_file = dir.join("ok.png");
        fs::write(&existing_file, b"png").unwrap();

        let mut cfg = AppConfig::default();
        let ok_item = cfg.add_wallpaper(existing_file.clone(), None).unwrap();
        let missing_item = cfg.add_wallpaper(dir.join("deleted.mp4"), None).unwrap();

        assert!(!AppConfig::is_item_missing(&ok_item));
        assert!(AppConfig::is_item_missing(&missing_item));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn relocate_wallpaper_updates_path_preserves_assignments_and_blocks_duplicates() {
        let cfg_path = temp_config_path("relocate");
        let dir = cfg_path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();

        let existing = dir.join("other.png");
        fs::write(&existing, b"png").unwrap();
        let moved_target = dir.join("moved_bg.mp4");
        fs::write(&moved_target, b"mp4").unwrap();
        let unsupported = dir.join("notes.txt");
        fs::write(&unsupported, b"txt").unwrap();

        let mut cfg = AppConfig::default();
        cfg.add_wallpaper(existing.clone(), None).unwrap();
        let old_missing = cfg.add_wallpaper(dir.join("missing.mp4"), None).unwrap();
        cfg.active_wallpaper_id = Some(old_missing.id.clone());

        assert!(cfg
            .relocate_wallpaper(&old_missing.id, unsupported)
            .is_err());
        assert!(cfg.relocate_wallpaper(&old_missing.id, existing).is_err());

        let (new_path, new_kind) = cfg
            .relocate_wallpaper(&old_missing.id, moved_target)
            .expect("relocate should succeed");
        assert_eq!(new_kind, WallpaperKind::Video);
        let updated = cfg.find_wallpaper(&old_missing.id).unwrap();
        assert_eq!(updated.path, new_path);
        assert_eq!(updated.name, "moved_bg");
        assert!(!AppConfig::is_item_missing(updated));
        assert_eq!(
            cfg.active_wallpaper_id.as_deref(),
            Some(old_missing.id.as_str())
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn validate_import_path_rejects_directories_missing_and_unsupported() {
        let cfg_path = temp_config_path("import_check");
        let dir = cfg_path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();

        let txt = dir.join("readme.txt");
        fs::write(&txt, b"hello").unwrap();
        let png = dir.join("wall.png");
        fs::write(&png, b"png").unwrap();

        assert!(AppConfig::validate_import_path(dir).is_err());
        assert!(AppConfig::validate_import_path(&dir.join("nope.mp4")).is_err());
        assert!(AppConfig::validate_import_path(&txt).is_err());
        assert!(AppConfig::validate_import_path(&png).is_ok());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_wallpaper_persists_across_restart_and_recovers_on_reappearance() {
        let cfg_path = temp_config_path("missing_persist");
        let dir = cfg_path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();

        let drive_file = dir.join("external_drive_clip.mp4");
        let mut cfg = AppConfig::default();
        let item = cfg.add_wallpaper(drive_file.clone(), None).unwrap();
        cfg.active_wallpaper_id = Some(item.id.clone());
        cfg.save_to_path(&cfg_path).unwrap();

        // Reload simulates app restart while external drive is still disconnected
        let (reloaded, report) = AppConfig::load_from_path(&cfg_path);
        assert!(report.load_warning.is_none());
        assert_eq!(reloaded.wallpapers.len(), 1);
        assert_eq!(
            reloaded.active_wallpaper_id.as_deref(),
            Some(item.id.as_str())
        );
        assert!(AppConfig::is_item_missing(&reloaded.wallpapers[0]));

        // Simulate drive reconnection: source file reappears without losing config entry
        fs::write(&drive_file, b"mp4").unwrap();
        assert!(!AppConfig::is_item_missing(&reloaded.wallpapers[0]));

        let _ = fs::remove_dir_all(dir);
    }
}
