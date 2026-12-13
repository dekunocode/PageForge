use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::i18n::Language;
use crate::model::RecentPdfItem;
use crate::safe_io;

const MAX_RECENT_ITEMS: usize = 5;

#[derive(Debug, Default, Serialize, Deserialize)]
struct AppSettings {
    #[serde(default)]
    recent_files: Vec<StoredRecentItem>,
    #[serde(default)]
    language: Option<Language>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredRecentItem {
    full_path: String,
    last_opened_utc: DateTime<Utc>,
}

pub struct RecentFilesStore {
    settings_path: PathBuf,
}

impl RecentFilesStore {
    pub fn default_location() -> Self {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            settings_path: base.join("四代目PDF職人").join("settings.json"),
        }
    }

    #[allow(dead_code)]
    pub fn with_path(settings_path: PathBuf) -> Self {
        Self { settings_path }
    }

    fn load_settings(&self) -> AppSettings {
        let Ok(content) = fs::read_to_string(&self.settings_path) else {
            return AppSettings::default();
        };
        serde_json::from_str::<AppSettings>(&content).unwrap_or_default()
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

    pub fn load(&self) -> Vec<RecentPdfItem> {
        let settings = self.load_settings();

        let mut items: Vec<StoredRecentItem> = settings
            .recent_files
            .into_iter()
            .filter(|item| Path::new(&item.full_path).exists())
            .collect();
        items.sort_by(|a, b| b.last_opened_utc.cmp(&a.last_opened_utc));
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

        merged.sort_by(|a, b| b.last_opened_utc.cmp(&a.last_opened_utc));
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

        if settings.recent_files.is_empty() && settings.language.is_none() {
            let _ = fs::remove_file(&self.settings_path);
        } else {
            self.save(&settings);
        }
    }

    pub fn clear(&self) {
        let mut settings = self.load_settings();
        if settings.language.is_none() {
            let _ = fs::remove_file(&self.settings_path);
        } else {
            settings.recent_files.clear();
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
}
