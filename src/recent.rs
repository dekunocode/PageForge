use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::i18n::Language;
use crate::model::{RecentPdfItem, SourceFileItem};
use crate::safe_io;
use crate::ui::theme::ThemeMode;

const MAX_RECENT_ITEMS: usize = 10;
const SETTINGS_DIR_NAME: &str = "PageForge";
const LEGACY_SETTINGS_DIR_NAMES: &[&str] = &[
    "四代目PDF職人",
    "PdfSyokunin",
    "yondaime-pdf-syokunin",
];
pub const MIN_WINDOW_WIDTH: f32 = 820.0;
pub const MIN_WINDOW_HEIGHT: f32 = 540.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StoredWindowBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

fn default_auto_check_updates() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
struct AppSettings {
    #[serde(default)]
    recent_files: Vec<StoredRecentItem>,
    #[serde(default)]
    language: Option<Language>,
    #[serde(default)]
    window_bounds: Option<StoredWindowBounds>,
    #[serde(default)]
    page_zoom: Option<f32>,
    #[serde(default)]
    last_directory: Option<String>,
    #[serde(default)]
    theme: Option<ThemeMode>,
    #[serde(default = "default_auto_check_updates")]
    auto_check_updates: bool,
    #[serde(default)]
    last_update_check_epoch: u64,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            recent_files: Vec::new(),
            language: None,
            window_bounds: None,
            page_zoom: None,
            last_directory: None,
            theme: None,
            auto_check_updates: default_auto_check_updates(),
            last_update_check_epoch: 0,
        }
    }
}

impl AppSettings {
    fn is_empty(&self) -> bool {
        self.recent_files.is_empty()
            && self.language.is_none()
            && self.window_bounds.is_none()
            && self.page_zoom.is_none()
            && self.last_directory.is_none()
            && self.theme.is_none()
            && self.auto_check_updates
            && self.last_update_check_epoch == 0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredRecentItem {
    full_path: String,
    last_opened_utc: DateTime<Utc>,
}

pub struct RecentFilesStore {
    settings_path: PathBuf,
    legacy_paths: Vec<PathBuf>,
}

impl RecentFilesStore {
    pub fn default_location() -> Self {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        Self::from_base_dir(&base)
    }

    fn from_base_dir(base: &Path) -> Self {
        Self {
            settings_path: base.join(SETTINGS_DIR_NAME).join("settings.json"),
            legacy_paths: LEGACY_SETTINGS_DIR_NAMES
                .iter()
                .map(|name| base.join(name).join("settings.json"))
                .collect(),
        }
    }

    #[allow(dead_code)]
    pub fn with_path(settings_path: PathBuf) -> Self {
        Self {
            settings_path,
            legacy_paths: Vec::new(),
        }
    }

    fn has_legacy_file(&self) -> bool {
        self.legacy_paths.iter().any(|p| p.is_file())
    }

    fn load_settings(&self) -> AppSettings {
        match fs::read_to_string(&self.settings_path) {
            Ok(content) => {
                return serde_json::from_str::<AppSettings>(&content).unwrap_or_default();
            }
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                return AppSettings::default();
            }
            Err(_) => {}
        }
        for legacy_path in &self.legacy_paths {
            let Ok(content) = fs::read_to_string(legacy_path) else {
                continue;
            };
            if let Ok(settings) = serde_json::from_str::<AppSettings>(&content) {
                self.save(&settings);
                return settings;
            }
        }
        AppSettings::default()
    }

    pub fn load_language(&self) -> Language {
        self.load_settings()
            .language
            .unwrap_or_else(Language::detect_system_default)
    }

    pub fn save_language(&self, lang: Language) {
        let mut settings = self.load_settings();
        settings.language = Some(lang);
        self.save(&settings);
    }

    pub fn load_window_bounds(&self) -> Option<StoredWindowBounds> {
        self.load_settings().window_bounds
    }

    pub fn save_window_bounds(&self, bounds: StoredWindowBounds) {
        if !bounds.x.is_finite()
            || !bounds.y.is_finite()
            || !bounds.width.is_finite()
            || !bounds.height.is_finite()
            || bounds.width < MIN_WINDOW_WIDTH
            || bounds.height < MIN_WINDOW_HEIGHT
        {
            return;
        }
        let mut settings = self.load_settings();
        settings.window_bounds = Some(bounds);
        self.save(&settings);
    }

    pub fn load_page_zoom(&self) -> f32 {
        self.load_settings()
            .page_zoom
            .filter(|z| z.is_finite())
            .map(|z| z.clamp(0.6, 2.0))
            .unwrap_or(1.0)
    }

    pub fn save_page_zoom(&self, zoom: f32) {
        if !zoom.is_finite() {
            return;
        }
        let mut settings = self.load_settings();
        settings.page_zoom = Some(zoom.clamp(0.6, 2.0));
        self.save(&settings);
    }

    pub fn load_last_directory(&self) -> Option<PathBuf> {
        let dir = self.load_settings().last_directory?;
        let path = PathBuf::from(dir);
        path.is_dir().then_some(path)
    }

    pub fn save_last_directory(&self, path: &Path) {
        let dir = if path.is_dir() {
            path.to_path_buf()
        } else if let Some(parent) = path.parent() {
            parent.to_path_buf()
        } else {
            return;
        };
        if !dir.is_dir() {
            return;
        }
        let normalized = strip_verbatim_prefix(&fs::canonicalize(&dir).unwrap_or(dir));
        let mut settings = self.load_settings();
        settings.last_directory = Some(normalized.to_string_lossy().into_owned());
        self.save(&settings);
    }

    pub fn load_theme_mode(&self) -> ThemeMode {
        self.load_settings().theme.unwrap_or_default()
    }

    pub fn save_theme_mode(&self, mode: ThemeMode) {
        let mut settings = self.load_settings();
        settings.theme = Some(mode);
        self.save(&settings);
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn load_auto_check_updates(&self) -> bool {
        self.load_settings().auto_check_updates
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn save_auto_check_updates(&self, enabled: bool) {
        let mut settings = self.load_settings();
        settings.auto_check_updates = enabled;
        self.save(&settings);
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn load_last_update_check_epoch(&self) -> u64 {
        self.load_settings().last_update_check_epoch
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn save_last_update_check_epoch(&self, epoch: u64) {
        let mut settings = self.load_settings();
        settings.last_update_check_epoch = epoch;
        self.save(&settings);
    }

    pub fn load(&self) -> Vec<RecentPdfItem> {
        let settings = self.load_settings();

        let mut items: Vec<StoredRecentItem> = settings
            .recent_files
            .into_iter()
            .filter(|item| Path::new(&item.full_path).exists())
            .collect();
        items.sort_by_key(|a| std::cmp::Reverse(a.last_opened_utc));
        items.truncate(MAX_RECENT_ITEMS);

        items
            .into_iter()
            .map(|item| RecentPdfItem {
                full_path: PathBuf::from(item.full_path),
                last_opened_utc: item.last_opened_utc,
            })
            .collect()
    }

    pub fn add(&self, paths: &[PathBuf]) {
        let now = Utc::now();
        let mut seen = HashSet::new();
        let mut additions = Vec::new();

        for p in paths {
            if !p.exists() {
                continue;
            }
            let full = fs::canonicalize(p).unwrap_or_else(|_| p.clone());
            let normalized = strip_verbatim_prefix(&full);
            let key = normalized.to_string_lossy().to_lowercase();
            if seen.insert(key) {
                additions.push(normalized);
            }
        }

        if additions.is_empty() {
            return;
        }

        let addition_keys: HashSet<String> = additions
            .iter()
            .map(|p| p.to_string_lossy().to_lowercase())
            .collect();

        let mut settings = self.load_settings();
        let existing = settings
            .recent_files
            .into_iter()
            .filter(|item| Path::new(&item.full_path).exists())
            .filter(|item| !addition_keys.contains(&item.full_path.to_lowercase()));

        let mut merged: Vec<StoredRecentItem> = additions
            .into_iter()
            .enumerate()
            .map(|(idx, path)| StoredRecentItem {
                full_path: path.to_string_lossy().into_owned(),
                last_opened_utc: now - Duration::microseconds(idx as i64),
            })
            .collect();

        for item in existing {
            merged.push(item);
        }

        merged.sort_by_key(|a| std::cmp::Reverse(a.last_opened_utc));
        merged.truncate(MAX_RECENT_ITEMS);

        settings.recent_files = merged;
        self.save(&settings);
    }

    pub fn remove(&self, path: &Path) {
        let target_key = strip_verbatim_prefix(path).to_string_lossy().to_lowercase();
        let mut settings = self.load_settings();
        settings.recent_files = settings
            .recent_files
            .into_iter()
            .filter(|item| Path::new(&item.full_path).exists())
            .filter(|item| item.full_path.to_lowercase() != target_key)
            .collect();

        if settings.is_empty() && !self.has_legacy_file() {
            let _ = fs::remove_file(&self.settings_path);
        } else {
            self.save(&settings);
        }
    }

    pub fn clear(&self) {
        let mut settings = self.load_settings();
        settings.recent_files.clear();
        if settings.is_empty() && !self.has_legacy_file() {
            let _ = fs::remove_file(&self.settings_path);
        } else {
            self.save(&settings);
        }
    }

    fn save(&self, settings: &AppSettings) {
        if let Ok(json) = serde_json::to_string_pretty(settings) {
            let _ = safe_io::write_bytes_atomic(&self.settings_path, json.as_bytes());
        }
    }
}

pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{stripped}"))
    } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}

/// パス比較用の正規化キーを生成する（Windows の大文字小文字、区切り文字、`\\?\` 接頭辞を吸収）。
pub fn normalize_path_key(path: &Path) -> String {
    let resolved = if path.exists() {
        fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else if path.is_relative() {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };

    let stripped = strip_verbatim_prefix(&resolved);
    let mut s = stripped.to_string_lossy().replace('/', "\\");

    // UNC 先頭の \\ を保持しつつ、重複した区切り文字を畳む
    let is_unc = s.starts_with(r"\\");
    let body = if is_unc { &s[2..] } else { &s[..] };
    let mut collapsed = String::with_capacity(s.len());
    if is_unc {
        collapsed.push_str(r"\\");
    }
    let mut prev_sep = false;
    for ch in body.chars() {
        if ch == '\\' {
            if !prev_sep {
                collapsed.push(ch);
            }
            prev_sep = true;
        } else {
            collapsed.push(ch);
            prev_sep = false;
        }
    }
    s = collapsed;

    // ドライブルート（例: C:\）以外の末尾セパレータを除去
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s.to_lowercase()
}

pub fn is_path_in_sources(output_path: &Path, sources: &[SourceFileItem]) -> bool {
    let target = normalize_path_key(output_path);
    sources
        .iter()
        .any(|src| normalize_path_key(&src.full_path) == target)
}

/// 保存済みウィンドウ矩形を接続中ディスプレイ一覧 `(x, y, width, height)` に対して安全にクランプする。
/// いずれのディスプレイとも十分に重ならない場合や不正値の場合は `None` を返し、中央配置フォールバックさせる。
pub fn resolve_window_bounds(
    stored: Option<StoredWindowBounds>,
    displays: &[(f32, f32, f32, f32)],
) -> Option<StoredWindowBounds> {
    let s = stored?;
    if !s.x.is_finite()
        || !s.y.is_finite()
        || !s.width.is_finite()
        || !s.height.is_finite()
        || s.width < MIN_WINDOW_WIDTH
        || s.height < MIN_WINDOW_HEIGHT
        || displays.is_empty()
    {
        return None;
    }

    // 最も重なり面積が大きいディスプレイを選ぶ
    let mut best_display: Option<(f32, f32, f32, f32)> = None;
    let mut best_area = 0.0f32;
    for &(dx, dy, dw, dh) in displays {
        if dw <= 0.0 || dh <= 0.0 {
            continue;
        }
        let ix1 = s.x.max(dx);
        let iy1 = s.y.max(dy);
        let ix2 = (s.x + s.width).min(dx + dw);
        let iy2 = (s.y + s.height).min(dy + dh);
        let ow = (ix2 - ix1).max(0.0);
        let oh = (iy2 - iy1).max(0.0);
        let area = ow * oh;
        if ow >= 120.0 && oh >= 80.0 && area > best_area {
            best_area = area;
            best_display = Some((dx, dy, dw, dh));
        }
    }

    let (dx, dy, dw, dh) = best_display?;
    let max_w = dw.max(MIN_WINDOW_WIDTH);
    let max_h = dh.max(MIN_WINDOW_HEIGHT);
    let width = s.width.clamp(MIN_WINDOW_WIDTH, max_w);
    let height = s.height.clamp(MIN_WINDOW_HEIGHT, max_h);
    let max_x = (dx + dw - width).max(dx);
    let max_y = (dy + dh - height).max(dy);
    let mut x = s.x.clamp(dx, max_x);
    let mut y = s.y.clamp(dy, max_y);

    // gpui-windows-dev 注意点: 原点 (0, 0) は既定大型ウィンドウへフォールバックする場合があるため回避
    if !s.maximized && x.abs() < 1.0 && y.abs() < 1.0 {
        x = (dx + 24.0).min(max_x);
        y = (dy + 24.0).min(max_y);
    }

    Some(StoredWindowBounds {
        x,
        y,
        width,
        height,
        maximized: s.maximized,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_files_add_remove_clear_and_keep_language() {
        let temp_dir =
            std::env::temp_dir().join(format!("pdf_syokunin_recent_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        let f1 = temp_dir.join("a.pdf");
        let f2 = temp_dir.join("b.pdf");
        fs::write(&f1, b"%PDF-1.4").unwrap();
        fs::write(&f2, b"%PDF-1.4").unwrap();

        let store = RecentFilesStore::with_path(temp_dir.join("settings.json"));
        assert!(store.load().is_empty());
        assert_eq!(store.load_language(), Language::detect_system_default());

        store.save_language(Language::En);
        assert_eq!(store.load_language(), Language::En);

        for &lang in Language::ALL {
            store.save_language(lang);
            assert_eq!(store.load_language(), lang);
        }

        // 旧 settings.json（"ja" / "en"）との後方互換確認
        fs::write(
            temp_dir.join("settings.json"),
            r#"{"recent_files":[],"language":"ja"}"#,
        )
        .unwrap();
        assert_eq!(store.load_language(), Language::Ja);

        fs::write(
            temp_dir.join("settings.json"),
            r#"{"recent_files":[],"language":"en"}"#,
        )
        .unwrap();
        assert_eq!(store.load_language(), Language::En);

        store.add(&[f1.clone(), f2.clone()]);
        let items = store.load();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].file_name(), "a.pdf");
        assert_eq!(items[1].file_name(), "b.pdf");
        assert_eq!(store.load_language(), Language::En);

        store.remove(&items[0].full_path);
        let items = store.load();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].file_name(), "b.pdf");

        store.clear();
        assert!(store.load().is_empty());
        assert_eq!(store.load_language(), Language::En);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn path_normalization_matches_case_separators_and_verbatim() {
        let a = normalize_path_key(Path::new(r"\\?\C:\Fixtures\Sample.PDF"));
        let b = normalize_path_key(Path::new("c:/fixtures/sample.pdf"));
        let c = normalize_path_key(Path::new(r"C:\Fixtures\\Sample.pdf"));
        assert_eq!(a, b);
        assert_eq!(b, c);

        let sources = vec![SourceFileItem {
            full_path: PathBuf::from(r"C:\Fixtures\Sample.PDF"),
            file_name: "Sample.PDF".into(),
            page_count: 2,
            color_index: 0,
            is_password_protected: false,
        }];
        assert!(is_path_in_sources(Path::new("c:/fixtures/sample.pdf"), &sources));
        assert!(is_path_in_sources(
            Path::new(r"\\?\C:\Fixtures\sample.pdf"),
            &sources
        ));
        assert!(!is_path_in_sources(
            Path::new(r"C:\Fixtures\sample_edited.pdf"),
            &sources
        ));
    }

    #[test]
    fn settings_backward_compat_and_new_fields_roundtrip() {
        let temp_dir = std::env::temp_dir().join(format!(
            "pdf_syokunin_settings_compat_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        let settings_file = temp_dir.join("settings.json");
        // 旧形式（recent_files と language のみ）の読込確認
        fs::write(&settings_file, r#"{"recent_files":[],"language":"en"}"#).unwrap();
        let store = RecentFilesStore::with_path(settings_file);
        assert_eq!(store.load_language(), Language::En);
        assert_eq!(store.load_window_bounds(), None);
        assert_eq!(store.load_page_zoom(), 1.0);
        assert_eq!(store.load_last_directory(), None);
        assert_eq!(store.load_theme_mode(), ThemeMode::Dark);
        assert!(store.load_auto_check_updates());
        assert_eq!(store.load_last_update_check_epoch(), 0);

        // 新規フィールド保存＆往復確認
        let wb = StoredWindowBounds {
            x: 120.0,
            y: 80.0,
            width: 1120.0,
            height: 700.0,
            maximized: false,
        };
        store.save_window_bounds(wb);
        store.save_page_zoom(1.3);
        store.save_last_directory(&temp_dir);
        store.save_theme_mode(ThemeMode::Light);
        store.save_auto_check_updates(false);
        store.save_last_update_check_epoch(1_735_000_000);

        assert_eq!(store.load_window_bounds(), Some(wb));
        assert!((store.load_page_zoom() - 1.3).abs() < 0.001);
        assert!(store.load_last_directory().is_some());
        assert_eq!(store.load_theme_mode(), ThemeMode::Light);
        assert!(!store.load_auto_check_updates());
        assert_eq!(store.load_last_update_check_epoch(), 1_735_000_000);
        assert_eq!(store.load_language(), Language::En);

        // 履歴 10 件拡張確認
        let mut dummy_files = Vec::new();
        for i in 0..12 {
            let f = temp_dir.join(format!("doc_{i:02}.pdf"));
            fs::write(&f, b"%PDF-1.4").unwrap();
            dummy_files.push(f);
        }
        store.add(&dummy_files);
        assert_eq!(store.load().len(), 10);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn resolve_window_bounds_clamps_and_avoids_origin_zero() {
        let displays = [(0.0, 0.0, 1920.0, 1080.0), (1920.0, 0.0, 1920.0, 1080.0)];

        // (0, 0) は GPUI フォールバック回避のためシフト
        let origin_zero = StoredWindowBounds {
            x: 0.0,
            y: 0.0,
            width: 1080.0,
            height: 680.0,
            maximized: false,
        };
        let resolved = resolve_window_bounds(Some(origin_zero), &displays).unwrap();
        assert!(resolved.x >= 24.0 && resolved.y >= 24.0);

        // 画面外（切断済みモニタ等）は None -> 中央フォールバック
        let offscreen = StoredWindowBounds {
            x: 5000.0,
            y: 2000.0,
            width: 1080.0,
            height: 680.0,
            maximized: false,
        };
        assert_eq!(resolve_window_bounds(Some(offscreen), &displays), None);

        // 最小サイズ未満は無効扱い
        let too_small = StoredWindowBounds {
            x: 100.0,
            y: 100.0,
            width: 400.0,
            height: 300.0,
            maximized: false,
        };
        assert_eq!(resolve_window_bounds(Some(too_small), &displays), None);

        // サブモニタ上の正常矩形は維持
        let on_second = StoredWindowBounds {
            x: 2100.0,
            y: 100.0,
            width: 1200.0,
            height: 760.0,
            maximized: true,
        };
        assert_eq!(
            resolve_window_bounds(Some(on_second), &displays),
            Some(on_second)
        );
    }

    #[test]
    fn legacy_settings_migrate_safely_without_clobbering_new_file() {
        let base = std::env::temp_dir().join(format!(
            "pageforge_migration_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);

        // 1. Legacy "四代目PDF職人" migrates into PageForge/settings.json
        let legacy_ja_dir = base.join("四代目PDF職人");
        fs::create_dir_all(&legacy_ja_dir).unwrap();
        let sample_pdf = base.join("sample.pdf");
        fs::write(&sample_pdf, b"%PDF-1.4").unwrap();
        let legacy_json = serde_json::json!({
            "recent_files": [{
                "full_path": sample_pdf.to_string_lossy(),
                "last_opened_utc": "2026-01-01T00:00:00Z"
            }],
            "language": "ja",
            "theme": "light",
            "page_zoom": 1.25
        });
        fs::write(
            legacy_ja_dir.join("settings.json"),
            serde_json::to_string_pretty(&legacy_json).unwrap(),
        )
        .unwrap();

        let store = RecentFilesStore::from_base_dir(&base);
        let new_path = base.join("PageForge").join("settings.json");
        assert!(!new_path.exists());

        assert_eq!(store.load_language(), Language::Ja);
        assert_eq!(store.load_theme_mode(), ThemeMode::Light);
        assert!((store.load_page_zoom() - 1.25).abs() < 0.001);
        assert_eq!(store.load().len(), 1);
        assert!(new_path.exists(), "migrated settings must be persisted to PageForge");
        assert!(
            legacy_ja_dir.join("settings.json").exists(),
            "legacy settings file must stay intact as backup"
        );

        // 2. Clearing recent files does not re-import legacy entries when only recent_files existed
        let base2 = base.join("clear_tombstone");
        let legacy_pdf_dir = base2.join("PdfSyokunin");
        fs::create_dir_all(&legacy_pdf_dir).unwrap();
        let only_recent = serde_json::json!({
            "recent_files": [{
                "full_path": sample_pdf.to_string_lossy(),
                "last_opened_utc": "2026-01-01T00:00:00Z"
            }]
        });
        fs::write(
            legacy_pdf_dir.join("settings.json"),
            serde_json::to_string_pretty(&only_recent).unwrap(),
        )
        .unwrap();
        let store2 = RecentFilesStore::from_base_dir(&base2);
        assert_eq!(store2.load().len(), 1);
        store2.clear();
        assert!(
            store2.load().is_empty(),
            "clearing recent files must not re-import legacy recent files"
        );

        // 3. Corrupt primary legacy falls through to yondaime-pdf-syokunin, and new file takes precedence
        let base3 = base.join("fallback_order");
        fs::create_dir_all(base3.join("四代目PDF職人")).unwrap();
        fs::write(base3.join("四代目PDF職人").join("settings.json"), "{corrupt").unwrap();
        fs::create_dir_all(base3.join("yondaime-pdf-syokunin")).unwrap();
        fs::write(
            base3.join("yondaime-pdf-syokunin").join("settings.json"),
            r#"{"language":"es","theme":"light"}"#,
        )
        .unwrap();
        let store3 = RecentFilesStore::from_base_dir(&base3);
        assert_eq!(store3.load_language(), Language::Es);
        assert_eq!(store3.load_theme_mode(), ThemeMode::Light);

        // Updating new PageForge settings is never overwritten by legacy files
        store3.save_language(Language::Th);
        assert_eq!(store3.load_language(), Language::Th);

        let _ = fs::remove_dir_all(&base);
    }
}
