use std::sync::OnceLock;

use gpui::{Font, FontFallbacks, FontFeatures, FontStyle, FontWeight};
use serde::{Deserialize, Serialize};

use crate::page_range::PageRangeError;
use crate::pdf::error::WorkerError;
#[cfg(not(feature = "offline"))]
use crate::updater::UpdateError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    #[serde(rename = "ja")]
    Ja,
    #[serde(rename = "en")]
    En,
    #[serde(
        rename = "zh-Hans",
        alias = "zh-hans",
        alias = "zh-cn",
        alias = "zh-CN",
        alias = "zh_cn"
    )]
    ZhHans,
    #[serde(
        rename = "zh-Hant",
        alias = "zh-hant",
        alias = "zh-tw",
        alias = "zh-TW",
        alias = "zh-hk",
        alias = "zh-HK",
        alias = "zh-mo",
        alias = "zh-MO",
        alias = "zh_tw"
    )]
    ZhHant,
    #[serde(rename = "th")]
    Th,
    #[serde(rename = "es")]
    Es,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocaleStrings {
    app_title: String,
    app_subtitle: String,
    workspace_open_prompt: String,
    workspace_multi_title: String,
    btn_new: String,
    btn_open: String,
    btn_add: String,
    btn_undo: String,
    btn_redo: String,
    btn_save: String,
    tip_new: String,
    tip_open: String,
    tip_add: String,
    tip_add_combine: String,
    tip_undo: String,
    tip_redo: String,
    tip_save_as: String,
    tip_language: String,
    tip_theme_to_light: String,
    tip_theme_to_dark: String,
    tip_shortcuts: String,
    tip_recent_menu: String,
    tip_collapse_sources: String,
    tip_expand_sources: String,
    btn_recent_add: String,
    btn_undo_toast: String,
    rel_just_now: String,
    rel_mins_ago: String,
    rel_hours_ago: String,
    rel_days_ago: String,
    shortcuts_modal_title: String,
    shortcuts_group_workspace: String,
    shortcuts_group_editing: String,
    shortcuts_group_preview: String,
    sc_open_preview: String,
    sc_nav_grid: String,
    sc_boundary: String,
    sc_preview_nav: String,
    sc_zoom: String,
    sc_shortcuts_help: String,
    home_heading: String,
    home_subheading: String,
    home_drop_title: String,
    home_drop_sub: String,
    home_select_files: String,
    recent_title: String,
    recent_clear: String,
    recent_empty: String,
    source_pdfs: String,
    page_count_one: String,
    page_count_other: String,
    tip_remove_source: String,
    tip_source_click: String,
    add_pdf_btn: String,
    select_all: String,
    clear_selection: String,
    btn_select_range: String,
    tip_select_all: String,
    tip_clear_selection: String,
    tip_select_range: String,
    range_popover_title: String,
    placeholder_page_range: String,
    btn_apply: String,
    btn_select_odd: String,
    btn_select_even: String,
    btn_invert_selection: String,
    zoom_hint: String,
    tip_zoom_out: String,
    tip_zoom_reset: String,
    tip_zoom_in: String,
    card_move_label: String,
    tip_card_drag: String,
    tip_card_check: String,
    tip_card_body: String,
    card_pos_label: String,
    card_orig_label: String,
    drag_preview_label: String,
    drag_preview_multi_one: String,
    drag_preview_multi_other: String,
    drop_overlay_open_title: String,
    drop_overlay_add_title: String,
    drop_overlay_sub: String,
    empty_workspace_title: String,
    empty_workspace_desc: String,
    btn_back_home: String,
    tip_select_pages_first: String,
    section_page_ops: String,
    btn_rotate_left: String,
    btn_rotate_right: String,
    btn_move_prev: String,
    btn_move_next: String,
    btn_duplicate_pages: String,
    btn_reverse_pages: String,
    btn_delete_pages: String,
    tip_rotate_left: String,
    tip_rotate_right: String,
    tip_move_prev: String,
    tip_move_next: String,
    tip_duplicate_pages: String,
    tip_reverse_pages: String,
    tip_delete_pages: String,
    section_export_extract: String,
    btn_export_selected: String,
    btn_extract_text: String,
    btn_extract_images: String,
    tip_export_selected: String,
    tip_extract_text: String,
    tip_extract_images: String,
    extract_scope_hint: String,
    encryption_header: String,
    encryption_checkbox: String,
    enc_badge_on: String,
    enc_status_enter: String,
    enc_status_confirm: String,
    enc_status_ready: String,
    tip_show_password: String,
    tip_hide_password: String,
    placeholder_output_password: String,
    placeholder_confirm_password: String,
    placeholder_prompt_password: String,
    protected_card_title: String,
    protected_card_desc: String,
    btn_save_decrypted: String,
    tip_save_decrypted: String,
    btn_save_as_full: String,
    tip_save_as_full: String,
    status_selection_with_selected: String,
    status_selected_one: String,
    status_selected_other: String,
    status_selection_idle: String,
    status_unsaved: String,
    status_drop_hint: String,
    password_modal_title: String,
    password_modal_prompt: String,
    password_modal_retry: String,
    btn_cancel: String,
    btn_cancel_all: String,
    btn_skip_file: String,
    btn_open_action: String,
    btn_close: String,
    btn_open_folder: String,
    text_modal_title: String,
    text_modal_stats: String,
    text_page_heading: String,
    btn_copy_clipboard: String,
    btn_save_text_file: String,
    preview_title: String,
    preview_loading_hd: String,
    preview_fit: String,
    preview_tip_fit: String,
    preview_tip_prev: String,
    preview_tip_next: String,
    preview_tip_close: String,
    preview_tip_select: String,
    preview_tip_delete: String,
    preview_shortcuts_hint: String,
    dlg_error_title: String,
    dlg_confirm_title: String,
    dlg_confirm_exit: String,
    dlg_confirm_discard: String,
    dlg_confirm_overwrite_source: String,
    dlg_select_pdfs_title: String,
    dlg_save_pdf_title: String,
    dlg_save_text_title: String,
    dlg_select_folder_title: String,
    filter_pdf_name: String,
    filter_text_name: String,
    warn_recent_missing: String,
    warn_select_rotate: String,
    warn_select_move: String,
    warn_select_delete: String,
    warn_select_export: String,
    warn_export_overwrite_source: String,
    warn_enter_password: String,
    warn_password_mismatch: String,
    busy_loading_pdfs: String,
    busy_loading_file: String,
    busy_saving_pdf: String,
    busy_saving_decrypted: String,
    busy_exporting_selected: String,
    busy_extracting_text: String,
    busy_extracting_images: String,
    busy_progress_pages: String,
    busy_step_encrypting: String,
    busy_cancelling: String,
    toast_loaded_files_one: String,
    toast_loaded_files_other: String,
    toast_loaded_with_skips_one: String,
    toast_loaded_with_skips_other: String,
    toast_skipped_duplicate_only: String,
    toast_skipped_non_pdf_only: String,
    toast_skipped_mixed: String,
    toast_saved_edited: String,
    toast_saved_decrypted: String,
    toast_exported_selected: String,
    toast_extracted_text: String,
    toast_copied_text: String,
    toast_duplicated_pages_one: String,
    toast_duplicated_pages_other: String,
    toast_reversed_pages: String,
    toast_extracted_images_one: String,
    toast_extracted_images_other: String,
    toast_cancelled: String,
    toast_removed_recent: String,
    toast_cleared_recent: String,
    toast_rotated_left: String,
    toast_rotated_right: String,
    toast_preview_rotated_left: String,
    toast_preview_rotated_right: String,
    toast_preview_deleted_page: String,
    toast_moved_pages: String,
    toast_deleted_pages: String,
    toast_removed_source: String,
    toast_reordered_pages: String,
    toast_undone: String,
    toast_redone: String,
    toast_language_changed: String,
    err_cancelled: String,
    err_read_pdf: String,
    err_read_pdf_path: String,
    err_open_pdf: String,
    err_open_pdf_path: String,
    err_render_thumbnail: String,
    err_get_page: String,
    err_render_preview: String,
    err_no_pages_to_save: String,
    err_read_source_pdf: String,
    err_open_source_pdf: String,
    err_create_output_pdf: String,
    err_source_pdf_missing: String,
    err_source_page_out_of_range: String,
    err_copy_page: String,
    err_get_copied_page: String,
    err_serialize_pdf: String,
    err_parse_pdf_for_encrypt: String,
    err_init_encryption: String,
    err_encrypt_aes256: String,
    err_write_encrypted_pdf: String,
    err_save_pdf_file: String,
    err_no_pages_to_extract: String,
    err_extract_text: String,
    err_no_text_found: String,
    err_save_text_file: String,
    err_create_output_folder: String,
    err_no_images_found: String,
    err_decode_embedded_image: String,
    err_save_image_file: String,
    err_pdfium_temp_dir: String,
    err_pdfium_temp_file: String,
    err_pdfium_extract_dll: String,
    err_pdfium_write_dll: String,
    err_pdfium_flush_dll: String,
    err_pdfium_place_dll: String,
    err_pdfium_init: String,
    err_safe_io_parent_dir: String,
    err_safe_io_temp_missing: String,
    err_range_invalid_count: String,
    err_range_empty: String,
    err_range_invalid_syntax: String,
    err_range_out_of_range: String,
    btn_toggle_split: String,
    tip_toggle_split: String,
    btn_export_split: String,
    busy_exporting_split: String,
    toast_exported_split: String,
    btn_search: String,
    tip_search: String,
    placeholder_search: String,
    search_indexing: String,
    search_matches_count: String,
    btn_select_matches: String,
    tip_command_palette: String,
    placeholder_command_palette: String,
    palette_empty: String,
    btn_check_updates: String,
    tip_check_updates: String,
    tip_update_available: String,
    update_badge_label: String,
    update_modal_title: String,
    update_modal_available_heading: String,
    update_modal_uptodate_heading: String,
    update_modal_checking: String,
    update_modal_current_version: String,
    update_modal_latest_version: String,
    update_modal_zip_note: String,
    update_modal_release_notes: String,
    update_modal_auto_check: String,
    btn_open_download_page: String,
    btn_update_later: String,
    btn_recheck_updates: String,
    cmd_toggle_auto_update_on: String,
    cmd_toggle_auto_update_off: String,
    toast_update_available: String,
    toast_update_uptodate: String,
    toast_auto_update_on: String,
    toast_auto_update_off: String,
    #[cfg_attr(feature = "offline", allow(dead_code))]
    err_update_rate_limited: String,
    #[cfg_attr(feature = "offline", allow(dead_code))]
    err_update_http_status: String,
    #[cfg_attr(feature = "offline", allow(dead_code))]
    err_update_network: String,
    #[cfg_attr(feature = "offline", allow(dead_code))]
    err_update_parse: String,
    err_update_open_browser: String,
    btn_try_sample: String,
    tip_try_sample: String,
    toast_sample_loaded: String,
    toast_sample_failed: String,
    onboarding_sc_open: String,
    onboarding_sc_palette: String,
    onboarding_sc_save: String,
    palette_hint_navigate: String,
    palette_hint_run: String,
    palette_hint_close: String,
    cmd_switch_language: String,
    tip_settings: String,
    settings_title: String,
    sendto_section_title: String,
    sendto_status_registered: String,
    sendto_status_not_registered: String,
    sendto_btn_register: String,
    sendto_btn_unregister: String,
    sendto_cmd_register: String,
    sendto_cmd_unregister: String,
    sendto_toast_registered: String,
    sendto_toast_unregistered: String,
    sendto_toast_failed: String,
    tip_toggle_split_on: String,
    tip_toggle_split_off: String,
    toast_split_added: String,
    toast_split_removed: String,
    drop_insert_at_banner: String,
    drop_append_end_banner: String,
    toast_inserted_files_at: String,
    badge_blank_page: String,
    badge_orientation_check: String,
    tip_badge_blank: String,
    tip_badge_orientation: String,
    analysis_bar_label: String,
    btn_delete_blank_pages: String,
    btn_fix_orientation_pages: String,
    toast_deleted_blank_pages: String,
    toast_fixed_orientation_pages: String,
}

const RAW_JA: &str = include_str!("../locales/ja.json");
const RAW_EN: &str = include_str!("../locales/en.json");
const RAW_ZH_HANS: &str = include_str!("../locales/zh-Hans.json");
const RAW_ZH_HANT: &str = include_str!("../locales/zh-Hant.json");
const RAW_TH: &str = include_str!("../locales/th.json");
const RAW_ES: &str = include_str!("../locales/es.json");

struct LocaleCatalog {
    ja: LocaleStrings,
    en: LocaleStrings,
    zh_hans: LocaleStrings,
    zh_hant: LocaleStrings,
    th: LocaleStrings,
    es: LocaleStrings,
}

static CATALOG: OnceLock<LocaleCatalog> = OnceLock::new();

fn catalog() -> &'static LocaleCatalog {
    CATALOG.get_or_init(|| LocaleCatalog {
        ja: serde_json::from_str(RAW_JA).expect("invalid locales/ja.json"),
        en: serde_json::from_str(RAW_EN).expect("invalid locales/en.json"),
        zh_hans: serde_json::from_str(RAW_ZH_HANS).expect("invalid locales/zh-Hans.json"),
        zh_hant: serde_json::from_str(RAW_ZH_HANT).expect("invalid locales/zh-Hant.json"),
        th: serde_json::from_str(RAW_TH).expect("invalid locales/th.json"),
        es: serde_json::from_str(RAW_ES).expect("invalid locales/es.json"),
    })
}

impl Language {
    pub const ALL: &'static [Language] = &[
        Language::Ja,
        Language::En,
        Language::ZhHans,
        Language::ZhHant,
        Language::Th,
        Language::Es,
    ];

    fn strings(self) -> &'static LocaleStrings {
        let c = catalog();
        match self {
            Self::Ja => &c.ja,
            Self::En => &c.en,
            Self::ZhHans => &c.zh_hans,
            Self::ZhHant => &c.zh_hant,
            Self::Th => &c.th,
            Self::Es => &c.es,
        }
    }

    pub fn detect_system_default() -> Self {
        let tags = crate::win32::detect_system_ui_languages();
        Self::from_locale_tags(&tags)
    }

    pub fn from_locale_tags<S: AsRef<str>>(tags: &[S]) -> Self {
        let Some(first) = tags.first() else {
            return Self::En;
        };
        Self::from_locale_tag(first.as_ref())
    }

    pub fn from_locale_tag(tag: &str) -> Self {
        let normalized = tag.trim().to_ascii_lowercase().replace('_', "-");
        if normalized.is_empty() {
            return Self::En;
        }
        let subtags: Vec<&str> = normalized.split('-').filter(|s| !s.is_empty()).collect();
        let Some(&primary) = subtags.first() else {
            return Self::En;
        };

        match primary {
            "ja" => Self::Ja,
            "th" => Self::Th,
            "es" => Self::Es,
            "zh" => {
                if subtags
                    .iter()
                    .skip(1)
                    .any(|&sub| matches!(sub, "hant" | "tw" | "hk" | "mo"))
                {
                    Self::ZhHant
                } else {
                    Self::ZhHans
                }
            }
            _ => Self::En,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Ja => "JA",
            Self::En => "EN",
            Self::ZhHans => "简中",
            Self::ZhHant => "繁中",
            Self::Th => "TH",
            Self::Es => "ES",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Self::Ja => "日本語",
            Self::En => "English",
            Self::ZhHans => "简体中文",
            Self::ZhHant => "繁體中文",
            Self::Th => "ไทย",
            Self::Es => "Español",
        }
    }

    /// 言語ごとの GPUI フォント指定。
    /// 日本語 Windows 上の DirectWrite 既定ロケールフォールバックによる中国語グリフ混入や、
    /// タイ語フォント不統一を防ぐため、主フォントを Segoe UI に保ちつつ明示的 FontFallbacks を設定する。
    pub fn ui_font(self) -> Font {
        let fallbacks = match self {
            Self::Ja => Some(FontFallbacks::from_fonts(vec![
                "Yu Gothic UI".to_string(),
                "Meiryo".to_string(),
            ])),
            Self::ZhHans => Some(FontFallbacks::from_fonts(vec![
                "Microsoft YaHei UI".to_string(),
                "Microsoft YaHei".to_string(),
            ])),
            Self::ZhHant => Some(FontFallbacks::from_fonts(vec![
                "Microsoft JhengHei UI".to_string(),
                "Microsoft JhengHei".to_string(),
            ])),
            Self::Th => Some(FontFallbacks::from_fonts(vec![
                "Leelawadee UI".to_string(),
                "Tahoma".to_string(),
            ])),
            Self::En | Self::Es => None,
        };

        Font {
            family: "Segoe UI".into(),
            features: FontFeatures::default(),
            fallbacks,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            Self::Ja => 0,
            Self::En => 1,
            Self::ZhHans => 2,
            Self::ZhHant => 3,
            Self::Th => 4,
            Self::Es => 5,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Ja,
            1 => Self::En,
            2 => Self::ZhHans,
            3 => Self::ZhHant,
            4 => Self::Th,
            5 => Self::Es,
            _ => Self::En,
        }
    }

    pub fn app_title(self) -> &'static str {
        &self.strings().app_title
    }

    pub fn app_subtitle(self) -> &'static str {
        &self.strings().app_subtitle
    }

    pub fn workspace_open_prompt(self) -> &'static str {
        &self.strings().workspace_open_prompt
    }

    pub fn workspace_multi_title(self, count: usize) -> String {
        self.strings()
            .workspace_multi_title
            .replace("{count}", &count.to_string())
    }

    pub fn btn_new(self) -> &'static str {
        &self.strings().btn_new
    }

    pub fn btn_open(self) -> &'static str {
        &self.strings().btn_open
    }

    pub fn btn_add(self) -> &'static str {
        &self.strings().btn_add
    }

    pub fn btn_undo(self) -> &'static str {
        &self.strings().btn_undo
    }

    pub fn btn_redo(self) -> &'static str {
        &self.strings().btn_redo
    }

    pub fn btn_save(self) -> &'static str {
        &self.strings().btn_save
    }

    pub fn tip_new(self) -> &'static str {
        &self.strings().tip_new
    }

    pub fn tip_open(self) -> &'static str {
        &self.strings().tip_open
    }

    pub fn tip_add(self) -> &'static str {
        &self.strings().tip_add
    }

    pub fn tip_add_combine(self) -> &'static str {
        &self.strings().tip_add_combine
    }

    pub fn tip_undo(self) -> &'static str {
        &self.strings().tip_undo
    }

    pub fn tip_redo(self) -> &'static str {
        &self.strings().tip_redo
    }

    pub fn tip_save_as(self) -> &'static str {
        &self.strings().tip_save_as
    }

    pub fn tip_language(self) -> &'static str {
        &self.strings().tip_language
    }

    pub fn tip_theme_to_light(self) -> &'static str {
        &self.strings().tip_theme_to_light
    }

    pub fn tip_theme_to_dark(self) -> &'static str {
        &self.strings().tip_theme_to_dark
    }

    pub fn tip_shortcuts(self) -> &'static str {
        &self.strings().tip_shortcuts
    }

    pub fn tip_recent_menu(self) -> &'static str {
        &self.strings().tip_recent_menu
    }

    pub fn tip_collapse_sources(self) -> &'static str {
        &self.strings().tip_collapse_sources
    }

    pub fn tip_expand_sources(self) -> &'static str {
        &self.strings().tip_expand_sources
    }

    pub fn btn_recent_add(self) -> &'static str {
        &self.strings().btn_recent_add
    }

    pub fn btn_undo_toast(self) -> &'static str {
        &self.strings().btn_undo_toast
    }

    pub fn format_relative_time(self, timestamp: chrono::DateTime<chrono::Utc>) -> String {
        let now = chrono::Utc::now();
        let secs = now.signed_duration_since(timestamp).num_seconds().max(0);
        if secs < 60 {
            self.strings().rel_just_now.clone()
        } else if secs < 3600 {
            self.strings()
                .rel_mins_ago
                .replace("{n}", &(secs / 60).to_string())
        } else if secs < 86_400 {
            self.strings()
                .rel_hours_ago
                .replace("{n}", &(secs / 3600).to_string())
        } else if secs < 86_400 * 14 {
            self.strings()
                .rel_days_ago
                .replace("{n}", &(secs / 86_400).to_string())
        } else {
            timestamp.format("%Y/%m/%d").to_string()
        }
    }

    pub fn shortcuts_modal_title(self) -> &'static str {
        &self.strings().shortcuts_modal_title
    }

    pub fn shortcuts_group_workspace(self) -> &'static str {
        &self.strings().shortcuts_group_workspace
    }

    pub fn shortcuts_group_editing(self) -> &'static str {
        &self.strings().shortcuts_group_editing
    }

    pub fn shortcuts_group_preview(self) -> &'static str {
        &self.strings().shortcuts_group_preview
    }

    pub fn sc_open_preview(self) -> &'static str {
        &self.strings().sc_open_preview
    }

    pub fn sc_nav_grid(self) -> &'static str {
        &self.strings().sc_nav_grid
    }

    pub fn sc_boundary(self) -> &'static str {
        &self.strings().sc_boundary
    }

    pub fn sc_preview_nav(self) -> &'static str {
        &self.strings().sc_preview_nav
    }

    pub fn sc_zoom(self) -> &'static str {
        &self.strings().sc_zoom
    }

    pub fn sc_shortcuts_help(self) -> &'static str {
        &self.strings().sc_shortcuts_help
    }

    pub fn home_heading(self) -> &'static str {
        &self.strings().home_heading
    }

    pub fn home_subheading(self) -> &'static str {
        &self.strings().home_subheading
    }

    pub fn home_drop_title(self) -> &'static str {
        &self.strings().home_drop_title
    }

    pub fn home_drop_sub(self) -> &'static str {
        &self.strings().home_drop_sub
    }

    pub fn home_select_files(self) -> &'static str {
        &self.strings().home_select_files
    }

    pub fn recent_title(self) -> &'static str {
        &self.strings().recent_title
    }

    pub fn recent_clear(self) -> &'static str {
        &self.strings().recent_clear
    }

    pub fn recent_empty(self) -> &'static str {
        &self.strings().recent_empty
    }

    pub fn source_pdfs(self) -> &'static str {
        &self.strings().source_pdfs
    }

    pub fn page_count_label(self, count: usize) -> String {
        let template = if count == 1 {
            &self.strings().page_count_one
        } else {
            &self.strings().page_count_other
        };
        template.replace("{count}", &count.to_string())
    }

    pub fn tip_remove_source(self) -> &'static str {
        &self.strings().tip_remove_source
    }

    pub fn tip_source_click(self) -> &'static str {
        &self.strings().tip_source_click
    }

    pub fn add_pdf_btn(self) -> &'static str {
        &self.strings().add_pdf_btn
    }

    pub fn select_all(self) -> &'static str {
        &self.strings().select_all
    }

    pub fn clear_selection(self) -> &'static str {
        &self.strings().clear_selection
    }

    pub fn btn_select_range(self) -> &'static str {
        &self.strings().btn_select_range
    }

    pub fn tip_select_all(self) -> &'static str {
        &self.strings().tip_select_all
    }

    pub fn tip_clear_selection(self) -> &'static str {
        &self.strings().tip_clear_selection
    }

    pub fn tip_select_range(self) -> &'static str {
        &self.strings().tip_select_range
    }

    pub fn range_popover_title(self) -> &'static str {
        &self.strings().range_popover_title
    }

    pub fn placeholder_page_range(self) -> &'static str {
        &self.strings().placeholder_page_range
    }

    pub fn btn_apply(self) -> &'static str {
        &self.strings().btn_apply
    }

    pub fn btn_select_odd(self) -> &'static str {
        &self.strings().btn_select_odd
    }

    pub fn btn_select_even(self) -> &'static str {
        &self.strings().btn_select_even
    }

    pub fn btn_invert_selection(self) -> &'static str {
        &self.strings().btn_invert_selection
    }

    pub fn zoom_hint(self) -> &'static str {
        &self.strings().zoom_hint
    }

    pub fn tip_zoom_out(self) -> &'static str {
        &self.strings().tip_zoom_out
    }

    pub fn tip_zoom_reset(self) -> &'static str {
        &self.strings().tip_zoom_reset
    }

    pub fn tip_zoom_in(self) -> &'static str {
        &self.strings().tip_zoom_in
    }

    #[allow(dead_code)]
    pub fn card_move_label(self) -> &'static str {
        &self.strings().card_move_label
    }

    #[allow(dead_code)]
    pub fn tip_card_drag(self) -> &'static str {
        &self.strings().tip_card_drag
    }

    pub fn tip_card_check(self) -> &'static str {
        &self.strings().tip_card_check
    }

    pub fn tip_card_body(self, full_path: &str) -> String {
        self.strings()
            .tip_card_body
            .replace("{full_path}", full_path)
    }

    pub fn card_pos_label(self, n: usize) -> String {
        self.strings()
            .card_pos_label
            .replace("{n}", &n.to_string())
    }

    pub fn card_orig_label(self, n: usize) -> String {
        self.strings()
            .card_orig_label
            .replace("{n}", &n.to_string())
    }

    pub fn drag_preview_label(self, n: usize) -> String {
        self.strings()
            .drag_preview_label
            .replace("{n}", &n.to_string())
    }

    pub fn drag_preview_multi_label(self, count: usize) -> String {
        let template = if count == 1 {
            &self.strings().drag_preview_multi_one
        } else {
            &self.strings().drag_preview_multi_other
        };
        template.replace("{count}", &count.to_string())
    }

    pub fn drop_overlay_open_title(self) -> &'static str {
        &self.strings().drop_overlay_open_title
    }

    pub fn drop_overlay_add_title(self) -> &'static str {
        &self.strings().drop_overlay_add_title
    }

    pub fn drop_overlay_sub(self) -> &'static str {
        &self.strings().drop_overlay_sub
    }

    pub fn empty_workspace_title(self) -> &'static str {
        &self.strings().empty_workspace_title
    }

    pub fn empty_workspace_desc(self) -> &'static str {
        &self.strings().empty_workspace_desc
    }

    pub fn btn_back_home(self) -> &'static str {
        &self.strings().btn_back_home
    }

    pub fn tip_select_pages_first(self) -> &'static str {
        &self.strings().tip_select_pages_first
    }

    pub fn section_page_ops(self) -> &'static str {
        &self.strings().section_page_ops
    }

    pub fn btn_rotate_left(self) -> &'static str {
        &self.strings().btn_rotate_left
    }

    pub fn btn_rotate_right(self) -> &'static str {
        &self.strings().btn_rotate_right
    }

    pub fn btn_move_prev(self) -> &'static str {
        &self.strings().btn_move_prev
    }

    pub fn btn_move_next(self) -> &'static str {
        &self.strings().btn_move_next
    }

    pub fn btn_duplicate_pages(self) -> &'static str {
        &self.strings().btn_duplicate_pages
    }

    pub fn btn_reverse_pages(self) -> &'static str {
        &self.strings().btn_reverse_pages
    }

    pub fn btn_delete_pages(self) -> &'static str {
        &self.strings().btn_delete_pages
    }

    pub fn tip_rotate_left(self) -> &'static str {
        &self.strings().tip_rotate_left
    }

    pub fn tip_rotate_right(self) -> &'static str {
        &self.strings().tip_rotate_right
    }

    pub fn tip_move_prev(self) -> &'static str {
        &self.strings().tip_move_prev
    }

    pub fn tip_move_next(self) -> &'static str {
        &self.strings().tip_move_next
    }

    pub fn tip_duplicate_pages(self) -> &'static str {
        &self.strings().tip_duplicate_pages
    }

    pub fn tip_reverse_pages(self) -> &'static str {
        &self.strings().tip_reverse_pages
    }

    pub fn tip_delete_pages(self) -> &'static str {
        &self.strings().tip_delete_pages
    }

    pub fn section_export_extract(self) -> &'static str {
        &self.strings().section_export_extract
    }

    pub fn btn_export_selected(self) -> &'static str {
        &self.strings().btn_export_selected
    }

    pub fn btn_toggle_split(self) -> &'static str {
        &self.strings().btn_toggle_split
    }

    pub fn tip_toggle_split(self) -> &'static str {
        &self.strings().tip_toggle_split
    }

    pub fn btn_export_split(self, count: usize) -> String {
        self.strings()
            .btn_export_split
            .replace("{count}", &count.to_string())
    }

    pub fn busy_exporting_split(self) -> &'static str {
        &self.strings().busy_exporting_split
    }

    pub fn toast_exported_split(self, count: usize) -> String {
        self.strings()
            .toast_exported_split
            .replace("{count}", &count.to_string())
    }

    pub fn btn_search(self) -> &'static str {
        &self.strings().btn_search
    }

    pub fn tip_search(self) -> &'static str {
        &self.strings().tip_search
    }

    pub fn placeholder_search(self) -> &'static str {
        &self.strings().placeholder_search
    }

    pub fn search_indexing(self) -> &'static str {
        &self.strings().search_indexing
    }

    pub fn search_matches_count(self, count: usize) -> String {
        self.strings()
            .search_matches_count
            .replace("{count}", &count.to_string())
    }

    pub fn btn_select_matches(self) -> &'static str {
        &self.strings().btn_select_matches
    }

    pub fn tip_command_palette(self) -> &'static str {
        &self.strings().tip_command_palette
    }

    pub fn placeholder_command_palette(self) -> &'static str {
        &self.strings().placeholder_command_palette
    }

    pub fn palette_empty(self) -> &'static str {
        &self.strings().palette_empty
    }

    pub fn btn_extract_text(self) -> &'static str {
        &self.strings().btn_extract_text
    }

    pub fn btn_extract_images(self) -> &'static str {
        &self.strings().btn_extract_images
    }

    pub fn tip_export_selected(self) -> &'static str {
        &self.strings().tip_export_selected
    }

    pub fn tip_extract_text(self) -> &'static str {
        &self.strings().tip_extract_text
    }

    pub fn tip_extract_images(self) -> &'static str {
        &self.strings().tip_extract_images
    }

    pub fn extract_scope_hint(self) -> &'static str {
        &self.strings().extract_scope_hint
    }

    pub fn encryption_header(self) -> &'static str {
        &self.strings().encryption_header
    }

    pub fn encryption_checkbox(self) -> &'static str {
        &self.strings().encryption_checkbox
    }

    pub fn enc_badge_on(self) -> &'static str {
        &self.strings().enc_badge_on
    }

    pub fn enc_status_enter(self) -> &'static str {
        &self.strings().enc_status_enter
    }

    pub fn enc_status_confirm(self) -> &'static str {
        &self.strings().enc_status_confirm
    }

    pub fn enc_status_ready(self) -> &'static str {
        &self.strings().enc_status_ready
    }

    pub fn tip_show_password(self) -> &'static str {
        &self.strings().tip_show_password
    }

    pub fn tip_hide_password(self) -> &'static str {
        &self.strings().tip_hide_password
    }

    pub fn placeholder_output_password(self) -> &'static str {
        &self.strings().placeholder_output_password
    }

    pub fn placeholder_confirm_password(self) -> &'static str {
        &self.strings().placeholder_confirm_password
    }

    pub fn placeholder_prompt_password(self) -> &'static str {
        &self.strings().placeholder_prompt_password
    }

    pub fn protected_card_title(self) -> &'static str {
        &self.strings().protected_card_title
    }

    pub fn protected_card_desc(self) -> &'static str {
        &self.strings().protected_card_desc
    }

    pub fn btn_save_decrypted(self) -> &'static str {
        &self.strings().btn_save_decrypted
    }

    pub fn tip_save_decrypted(self) -> &'static str {
        &self.strings().tip_save_decrypted
    }

    pub fn btn_save_as_full(self) -> &'static str {
        &self.strings().btn_save_as_full
    }

    pub fn tip_save_as_full(self) -> &'static str {
        &self.strings().tip_save_as_full
    }

    pub fn status_selected_label(self, selected: usize) -> String {
        let sel_tpl = if selected == 1 {
            &self.strings().status_selected_one
        } else {
            &self.strings().status_selected_other
        };
        sel_tpl.replace("{count}", &selected.to_string())
    }

    pub fn status_selection_text(self, total: usize, selected: usize) -> String {
        let pages = self.page_count_label(total);
        if selected > 0 {
            let selected_text = self.status_selected_label(selected);
            self.strings()
                .status_selection_with_selected
                .replace("{pages}", &pages)
                .replace("{selected}", &selected_text)
        } else {
            self.strings()
                .status_selection_idle
                .replace("{pages}", &pages)
        }
    }

    pub fn status_unsaved(self) -> &'static str {
        &self.strings().status_unsaved
    }

    pub fn status_drop_hint(self) -> &'static str {
        &self.strings().status_drop_hint
    }

    pub fn password_modal_title(self) -> &'static str {
        &self.strings().password_modal_title
    }

    pub fn password_modal_prompt(self, file_name: &str) -> String {
        self.strings()
            .password_modal_prompt
            .replace("{file_name}", file_name)
    }

    pub fn password_modal_retry(self) -> &'static str {
        &self.strings().password_modal_retry
    }

    pub fn btn_cancel(self) -> &'static str {
        &self.strings().btn_cancel
    }

    pub fn btn_cancel_all(self) -> &'static str {
        &self.strings().btn_cancel_all
    }

    pub fn btn_skip_file(self) -> &'static str {
        &self.strings().btn_skip_file
    }

    pub fn btn_open_action(self) -> &'static str {
        &self.strings().btn_open_action
    }

    pub fn btn_close(self) -> &'static str {
        &self.strings().btn_close
    }

    pub fn btn_open_folder(self) -> &'static str {
        &self.strings().btn_open_folder
    }

    pub fn text_modal_title(self) -> &'static str {
        &self.strings().text_modal_title
    }

    pub fn text_modal_stats(self, pages: usize, chars: usize) -> String {
        let pages_str = self.page_count_label(pages);
        self.strings()
            .text_modal_stats
            .replace("{pages}", &pages_str)
            .replace("{chars}", &chars.to_string())
    }

    pub fn text_page_heading(self, pos: usize, orig: usize, file: &str) -> String {
        self.strings()
            .text_page_heading
            .replace("{pos}", &pos.to_string())
            .replace("{orig}", &orig.to_string())
            .replace("{file}", file)
    }

    pub fn btn_copy_clipboard(self) -> &'static str {
        &self.strings().btn_copy_clipboard
    }

    pub fn btn_save_text_file(self) -> &'static str {
        &self.strings().btn_save_text_file
    }

    pub fn preview_title(self, pos: usize, total: usize, orig: usize) -> String {
        self.strings()
            .preview_title
            .replace("{pos}", &pos.to_string())
            .replace("{total}", &total.to_string())
            .replace("{orig}", &orig.to_string())
    }

    pub fn preview_loading_hd(self) -> &'static str {
        &self.strings().preview_loading_hd
    }

    pub fn preview_fit(self) -> &'static str {
        &self.strings().preview_fit
    }

    pub fn preview_tip_fit(self) -> &'static str {
        &self.strings().preview_tip_fit
    }

    pub fn preview_tip_prev(self) -> &'static str {
        &self.strings().preview_tip_prev
    }

    pub fn preview_tip_next(self) -> &'static str {
        &self.strings().preview_tip_next
    }

    pub fn preview_tip_close(self) -> &'static str {
        &self.strings().preview_tip_close
    }

    pub fn preview_tip_select(self) -> &'static str {
        &self.strings().preview_tip_select
    }

    pub fn preview_tip_delete(self) -> &'static str {
        &self.strings().preview_tip_delete
    }

    pub fn preview_shortcuts_hint(self) -> &'static str {
        &self.strings().preview_shortcuts_hint
    }

    pub fn dlg_error_title(self) -> &'static str {
        &self.strings().dlg_error_title
    }

    pub fn dlg_confirm_title(self) -> &'static str {
        &self.strings().dlg_confirm_title
    }

    pub fn dlg_confirm_exit(self) -> &'static str {
        &self.strings().dlg_confirm_exit
    }

    pub fn dlg_confirm_discard(self) -> &'static str {
        &self.strings().dlg_confirm_discard
    }

    pub fn dlg_confirm_overwrite_source(self) -> &'static str {
        &self.strings().dlg_confirm_overwrite_source
    }

    pub fn dlg_select_pdfs_title(self) -> &'static str {
        &self.strings().dlg_select_pdfs_title
    }

    pub fn dlg_save_pdf_title(self) -> &'static str {
        &self.strings().dlg_save_pdf_title
    }

    pub fn dlg_save_text_title(self) -> &'static str {
        &self.strings().dlg_save_text_title
    }

    pub fn dlg_select_folder_title(self) -> &'static str {
        &self.strings().dlg_select_folder_title
    }

    pub fn filter_pdf_name(self) -> &'static str {
        &self.strings().filter_pdf_name
    }

    pub fn filter_text_name(self) -> &'static str {
        &self.strings().filter_text_name
    }

    pub fn warn_recent_missing(self) -> &'static str {
        &self.strings().warn_recent_missing
    }

    pub fn warn_select_rotate(self) -> &'static str {
        &self.strings().warn_select_rotate
    }

    pub fn warn_select_move(self) -> &'static str {
        &self.strings().warn_select_move
    }

    pub fn warn_select_delete(self) -> &'static str {
        &self.strings().warn_select_delete
    }

    pub fn warn_select_export(self) -> &'static str {
        &self.strings().warn_select_export
    }

    pub fn warn_export_overwrite_source(self) -> &'static str {
        &self.strings().warn_export_overwrite_source
    }

    pub fn warn_enter_password(self) -> &'static str {
        &self.strings().warn_enter_password
    }

    pub fn warn_password_mismatch(self) -> &'static str {
        &self.strings().warn_password_mismatch
    }

    pub fn busy_loading_pdfs(self) -> &'static str {
        &self.strings().busy_loading_pdfs
    }

    pub fn busy_loading_file(self, file_name: &str) -> String {
        self.strings()
            .busy_loading_file
            .replace("{file_name}", file_name)
    }

    pub fn busy_saving_pdf(self) -> &'static str {
        &self.strings().busy_saving_pdf
    }

    pub fn busy_saving_decrypted(self) -> &'static str {
        &self.strings().busy_saving_decrypted
    }

    pub fn busy_exporting_selected(self) -> &'static str {
        &self.strings().busy_exporting_selected
    }

    pub fn busy_extracting_text(self) -> &'static str {
        &self.strings().busy_extracting_text
    }

    pub fn busy_extracting_images(self) -> &'static str {
        &self.strings().busy_extracting_images
    }

    pub fn busy_progress_pages(self, current: usize, total: usize) -> String {
        self.strings()
            .busy_progress_pages
            .replace("{current}", &current.to_string())
            .replace("{total}", &total.to_string())
    }

    pub fn busy_step_encrypting(self) -> &'static str {
        &self.strings().busy_step_encrypting
    }

    pub fn busy_cancelling(self) -> &'static str {
        &self.strings().busy_cancelling
    }

    pub fn toast_loaded_files(self, count: usize) -> String {
        let template = if count == 1 {
            &self.strings().toast_loaded_files_one
        } else {
            &self.strings().toast_loaded_files_other
        };
        template.replace("{count}", &count.to_string())
    }

    pub fn toast_loaded_with_skips(self, count: usize, skipped: usize) -> String {
        let template = if count == 1 {
            &self.strings().toast_loaded_with_skips_one
        } else {
            &self.strings().toast_loaded_with_skips_other
        };
        template
            .replace("{count}", &count.to_string())
            .replace("{skipped}", &skipped.to_string())
    }

    pub fn toast_skipped_duplicate_only(self) -> &'static str {
        &self.strings().toast_skipped_duplicate_only
    }

    pub fn toast_skipped_non_pdf_only(self) -> &'static str {
        &self.strings().toast_skipped_non_pdf_only
    }

    pub fn toast_skipped_mixed(self, non_pdf: usize, dup: usize) -> String {
        self.strings()
            .toast_skipped_mixed
            .replace("{non_pdf}", &non_pdf.to_string())
            .replace("{dup}", &dup.to_string())
    }

    pub fn toast_saved_edited(self) -> &'static str {
        &self.strings().toast_saved_edited
    }

    pub fn toast_saved_decrypted(self) -> &'static str {
        &self.strings().toast_saved_decrypted
    }

    pub fn toast_exported_selected(self) -> &'static str {
        &self.strings().toast_exported_selected
    }

    pub fn toast_extracted_text(self) -> &'static str {
        &self.strings().toast_extracted_text
    }

    pub fn toast_copied_text(self) -> &'static str {
        &self.strings().toast_copied_text
    }

    pub fn toast_duplicated_pages(self, count: usize) -> String {
        let template = if count == 1 {
            &self.strings().toast_duplicated_pages_one
        } else {
            &self.strings().toast_duplicated_pages_other
        };
        template.replace("{count}", &count.to_string())
    }

    pub fn toast_reversed_pages(self) -> &'static str {
        &self.strings().toast_reversed_pages
    }

    pub fn toast_extracted_images(self, count: usize) -> String {
        let template = if count == 1 {
            &self.strings().toast_extracted_images_one
        } else {
            &self.strings().toast_extracted_images_other
        };
        template.replace("{count}", &count.to_string())
    }

    pub fn toast_cancelled(self) -> &'static str {
        &self.strings().toast_cancelled
    }

    pub fn toast_removed_recent(self, name: &str) -> String {
        self.strings()
            .toast_removed_recent
            .replace("{name}", name)
    }

    pub fn toast_cleared_recent(self) -> &'static str {
        &self.strings().toast_cleared_recent
    }

    pub fn toast_rotated_left(self) -> &'static str {
        &self.strings().toast_rotated_left
    }

    pub fn toast_rotated_right(self) -> &'static str {
        &self.strings().toast_rotated_right
    }

    pub fn toast_preview_rotated_left(self) -> &'static str {
        &self.strings().toast_preview_rotated_left
    }

    pub fn toast_preview_rotated_right(self) -> &'static str {
        &self.strings().toast_preview_rotated_right
    }

    pub fn toast_preview_deleted_page(self) -> &'static str {
        &self.strings().toast_preview_deleted_page
    }

    pub fn toast_moved_pages(self) -> &'static str {
        &self.strings().toast_moved_pages
    }

    pub fn toast_deleted_pages(self) -> &'static str {
        &self.strings().toast_deleted_pages
    }

    pub fn toast_removed_source(self, name: &str) -> String {
        self.strings()
            .toast_removed_source
            .replace("{name}", name)
    }

    pub fn toast_reordered_pages(self) -> &'static str {
        &self.strings().toast_reordered_pages
    }

    pub fn toast_undone(self) -> &'static str {
        &self.strings().toast_undone
    }

    pub fn toast_redone(self) -> &'static str {
        &self.strings().toast_redone
    }

    pub fn toast_language_changed(self) -> String {
        self.strings().toast_language_changed.clone()
    }

    pub fn format_worker_error(self, error: &WorkerError) -> String {
        let s = self.strings();
        match error {
            WorkerError::Cancelled => s.err_cancelled.clone(),
            WorkerError::ReadPdf { detail } => s.err_read_pdf.replace("{detail}", detail),
            WorkerError::ReadPdfPath { path, detail } => s
                .err_read_pdf_path
                .replace("{path}", path)
                .replace("{detail}", detail),
            WorkerError::OpenPdf { detail } => s.err_open_pdf.replace("{detail}", detail),
            WorkerError::OpenPdfPath { path, detail } => s
                .err_open_pdf_path
                .replace("{path}", path)
                .replace("{detail}", detail),
            WorkerError::RenderThumbnail { detail } => {
                s.err_render_thumbnail.replace("{detail}", detail)
            }
            WorkerError::GetPage { detail } => s.err_get_page.replace("{detail}", detail),
            WorkerError::RenderPreview { detail } => {
                s.err_render_preview.replace("{detail}", detail)
            }
            WorkerError::NoPagesToSave => s.err_no_pages_to_save.clone(),
            WorkerError::ReadSourcePdf { path, detail } => s
                .err_read_source_pdf
                .replace("{path}", path)
                .replace("{detail}", detail),
            WorkerError::OpenSourcePdf { detail } => {
                s.err_open_source_pdf.replace("{detail}", detail)
            }
            WorkerError::CreateOutputPdf { detail } => {
                s.err_create_output_pdf.replace("{detail}", detail)
            }
            WorkerError::SourcePdfMissing => s.err_source_pdf_missing.clone(),
            WorkerError::SourcePageOutOfRange => s.err_source_page_out_of_range.clone(),
            WorkerError::CopyPage { detail } => s.err_copy_page.replace("{detail}", detail),
            WorkerError::GetCopiedPage { detail } => {
                s.err_get_copied_page.replace("{detail}", detail)
            }
            WorkerError::SerializePdf { detail } => {
                s.err_serialize_pdf.replace("{detail}", detail)
            }
            WorkerError::ParsePdfForEncrypt { detail } => {
                s.err_parse_pdf_for_encrypt.replace("{detail}", detail)
            }
            WorkerError::InitEncryption { detail } => {
                s.err_init_encryption.replace("{detail}", detail)
            }
            WorkerError::EncryptAes256 { detail } => {
                s.err_encrypt_aes256.replace("{detail}", detail)
            }
            WorkerError::WriteEncryptedPdf { detail } => {
                s.err_write_encrypted_pdf.replace("{detail}", detail)
            }
            WorkerError::SavePdfFile { detail } => s.err_save_pdf_file.replace("{detail}", detail),
            WorkerError::NoPagesToExtract => s.err_no_pages_to_extract.clone(),
            WorkerError::ExtractText { detail } => s.err_extract_text.replace("{detail}", detail),
            WorkerError::NoTextFound => s.err_no_text_found.clone(),
            WorkerError::SaveTextFile { detail } => {
                s.err_save_text_file.replace("{detail}", detail)
            }
            WorkerError::CreateOutputFolder { detail } => {
                s.err_create_output_folder.replace("{detail}", detail)
            }
            WorkerError::NoImagesFound => s.err_no_images_found.clone(),
            WorkerError::DecodeEmbeddedImage { detail } => {
                s.err_decode_embedded_image.replace("{detail}", detail)
            }
            WorkerError::SaveImageFile { path, detail } => s
                .err_save_image_file
                .replace("{path}", path)
                .replace("{detail}", detail),
            WorkerError::PdfiumTempDir { detail } => {
                s.err_pdfium_temp_dir.replace("{detail}", detail)
            }
            WorkerError::PdfiumTempFile { detail } => {
                s.err_pdfium_temp_file.replace("{detail}", detail)
            }
            WorkerError::PdfiumExtractDll { detail } => {
                s.err_pdfium_extract_dll.replace("{detail}", detail)
            }
            WorkerError::PdfiumWriteDll { detail } => {
                s.err_pdfium_write_dll.replace("{detail}", detail)
            }
            WorkerError::PdfiumFlushDll { detail } => {
                s.err_pdfium_flush_dll.replace("{detail}", detail)
            }
            WorkerError::PdfiumPlaceDll { detail } => {
                s.err_pdfium_place_dll.replace("{detail}", detail)
            }
            WorkerError::PdfiumInit { detail } => s.err_pdfium_init.replace("{detail}", detail),
            WorkerError::SafeIoParentDir => s.err_safe_io_parent_dir.clone(),
            WorkerError::SafeIoTempMissing => s.err_safe_io_temp_missing.clone(),
        }
    }

    pub fn format_page_range_error(self, error: &PageRangeError) -> String {
        let s = self.strings();
        match error {
            PageRangeError::InvalidPageCount => s.err_range_invalid_count.clone(),
            PageRangeError::Empty => s.err_range_empty.clone(),
            PageRangeError::InvalidSyntax(part) => {
                s.err_range_invalid_syntax.replace("{part}", part)
            }
            PageRangeError::OutOfRange { page_count } => s
                .err_range_out_of_range
                .replace("{page_count}", &page_count.to_string()),
        }
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn btn_check_updates(self) -> &'static str {
        &self.strings().btn_check_updates
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn tip_check_updates(self) -> &'static str {
        &self.strings().tip_check_updates
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn tip_update_available(self, version: &str) -> String {
        self.strings()
            .tip_update_available
            .replace("{version}", version)
    }

    #[allow(dead_code)]
    pub fn update_badge_label(self, version: &str) -> String {
        self.strings()
            .update_badge_label
            .replace("{version}", version)
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn update_modal_title(self) -> &'static str {
        &self.strings().update_modal_title
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn update_modal_available_heading(self) -> &'static str {
        &self.strings().update_modal_available_heading
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn update_modal_uptodate_heading(self) -> &'static str {
        &self.strings().update_modal_uptodate_heading
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn update_modal_checking(self) -> &'static str {
        &self.strings().update_modal_checking
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn update_modal_current_version(self, version: &str) -> String {
        self.strings()
            .update_modal_current_version
            .replace("{version}", version)
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn update_modal_latest_version(self, version: &str) -> String {
        self.strings()
            .update_modal_latest_version
            .replace("{version}", version)
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn update_modal_zip_note(self) -> &'static str {
        &self.strings().update_modal_zip_note
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn update_modal_release_notes(self) -> &'static str {
        &self.strings().update_modal_release_notes
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn update_modal_auto_check(self) -> &'static str {
        &self.strings().update_modal_auto_check
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn btn_open_download_page(self) -> &'static str {
        &self.strings().btn_open_download_page
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn btn_update_later(self) -> &'static str {
        &self.strings().btn_update_later
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn btn_recheck_updates(self) -> &'static str {
        &self.strings().btn_recheck_updates
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn cmd_toggle_auto_update_on(self) -> &'static str {
        &self.strings().cmd_toggle_auto_update_on
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn cmd_toggle_auto_update_off(self) -> &'static str {
        &self.strings().cmd_toggle_auto_update_off
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn toast_update_available(self, version: &str) -> String {
        self.strings()
            .toast_update_available
            .replace("{version}", version)
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn toast_update_uptodate(self, version: &str) -> String {
        self.strings()
            .toast_update_uptodate
            .replace("{version}", version)
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn toast_auto_update_on(self) -> &'static str {
        &self.strings().toast_auto_update_on
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn toast_auto_update_off(self) -> &'static str {
        &self.strings().toast_auto_update_off
    }

    #[cfg_attr(feature = "offline", allow(dead_code))]
    pub fn err_update_open_browser(self, detail: &str) -> String {
        self.strings()
            .err_update_open_browser
            .replace("{detail}", detail)
    }

    #[cfg(not(feature = "offline"))]
    pub fn format_update_error(self, error: &UpdateError) -> String {
        let s = self.strings();
        match error {
            UpdateError::RateLimited => s.err_update_rate_limited.clone(),
            UpdateError::HttpStatus(code) => {
                s.err_update_http_status.replace("{code}", &code.to_string())
            }
            UpdateError::Network(detail) => s.err_update_network.replace("{detail}", detail),
            UpdateError::Parse(detail) => s.err_update_parse.replace("{detail}", detail),
        }
    }

    pub fn btn_try_sample(self) -> &'static str {
        &self.strings().btn_try_sample
    }

    pub fn tip_try_sample(self) -> &'static str {
        &self.strings().tip_try_sample
    }

    pub fn toast_sample_loaded(self) -> &'static str {
        &self.strings().toast_sample_loaded
    }

    pub fn toast_sample_failed(self, detail: &str) -> String {
        self.strings().toast_sample_failed.replace("{detail}", detail)
    }

    pub fn onboarding_sc_open(self) -> &'static str {
        &self.strings().onboarding_sc_open
    }

    pub fn onboarding_sc_palette(self) -> &'static str {
        &self.strings().onboarding_sc_palette
    }

    pub fn onboarding_sc_save(self) -> &'static str {
        &self.strings().onboarding_sc_save
    }

    pub fn palette_hint_navigate(self) -> &'static str {
        &self.strings().palette_hint_navigate
    }

    pub fn palette_hint_run(self) -> &'static str {
        &self.strings().palette_hint_run
    }

    pub fn palette_hint_close(self) -> &'static str {
        &self.strings().palette_hint_close
    }

    pub fn cmd_switch_language(self, lang: Language) -> String {
        self.strings()
            .cmd_switch_language
            .replace("{lang}", lang.native_name())
    }

    pub fn tip_settings(self) -> &'static str {
        &self.strings().tip_settings
    }

    pub fn settings_title(self) -> &'static str {
        &self.strings().settings_title
    }

    pub fn sendto_section_title(self) -> &'static str {
        &self.strings().sendto_section_title
    }

    pub fn sendto_status_registered(self) -> &'static str {
        &self.strings().sendto_status_registered
    }

    pub fn sendto_status_not_registered(self) -> &'static str {
        &self.strings().sendto_status_not_registered
    }

    pub fn sendto_btn_register(self) -> &'static str {
        &self.strings().sendto_btn_register
    }

    pub fn sendto_btn_unregister(self) -> &'static str {
        &self.strings().sendto_btn_unregister
    }

    pub fn sendto_cmd_register(self) -> &'static str {
        &self.strings().sendto_cmd_register
    }

    pub fn sendto_cmd_unregister(self) -> &'static str {
        &self.strings().sendto_cmd_unregister
    }

    pub fn sendto_toast_registered(self) -> &'static str {
        &self.strings().sendto_toast_registered
    }

    pub fn sendto_toast_unregistered(self) -> &'static str {
        &self.strings().sendto_toast_unregistered
    }

    pub fn sendto_toast_failed(self, detail: &str) -> String {
        self.strings().sendto_toast_failed.replace("{detail}", detail)
    }

    pub fn tip_toggle_split_on(self) -> &'static str {
        &self.strings().tip_toggle_split_on
    }

    pub fn tip_toggle_split_off(self) -> &'static str {
        &self.strings().tip_toggle_split_off
    }

    pub fn toast_split_added(self, page: usize) -> String {
        self.strings()
            .toast_split_added
            .replace("{page}", &page.to_string())
    }

    pub fn toast_split_removed(self, page: usize) -> String {
        self.strings()
            .toast_split_removed
            .replace("{page}", &page.to_string())
    }

    pub fn drop_insert_at_banner(self, pos: usize) -> String {
        self.strings()
            .drop_insert_at_banner
            .replace("{pos}", &pos.to_string())
    }

    pub fn drop_append_end_banner(self) -> &'static str {
        &self.strings().drop_append_end_banner
    }

    pub fn toast_inserted_files_at(self, count: usize, pos: usize) -> String {
        self.strings()
            .toast_inserted_files_at
            .replace("{count}", &count.to_string())
            .replace("{pos}", &pos.to_string())
    }

    pub fn badge_blank_page(self) -> &'static str {
        &self.strings().badge_blank_page
    }

    pub fn badge_orientation_check(self) -> &'static str {
        &self.strings().badge_orientation_check
    }

    pub fn tip_badge_blank(self, white_ratio_per_mille: u16) -> String {
        let pct = format!("{:.1}", f32::from(white_ratio_per_mille) / 10.0);
        self.strings().tip_badge_blank.replace("{percent}", &pct)
    }

    pub fn tip_badge_orientation(self) -> &'static str {
        &self.strings().tip_badge_orientation
    }

    pub fn analysis_bar_label(self) -> &'static str {
        &self.strings().analysis_bar_label
    }

    pub fn btn_delete_blank_pages(self, count: usize) -> String {
        self.strings()
            .btn_delete_blank_pages
            .replace("{count}", &count.to_string())
    }

    pub fn btn_fix_orientation_pages(self, count: usize) -> String {
        self.strings()
            .btn_fix_orientation_pages
            .replace("{count}", &count.to_string())
    }

    pub fn toast_deleted_blank_pages(self, count: usize) -> String {
        self.strings()
            .toast_deleted_blank_pages
            .replace("{count}", &count.to_string())
    }

    pub fn toast_fixed_orientation_pages(self, count: usize) -> String {
        self.strings()
            .toast_fixed_orientation_pages
            .replace("{count}", &count.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use unicode_segmentation::UnicodeSegmentation;

    use super::*;

    fn raw_locale_files() -> [(Language, &'static str, &'static str); 6] {
        [
            (Language::Ja, "ja.json", RAW_JA),
            (Language::En, "en.json", RAW_EN),
            (Language::ZhHans, "zh-Hans.json", RAW_ZH_HANS),
            (Language::ZhHant, "zh-Hant.json", RAW_ZH_HANT),
            (Language::Th, "th.json", RAW_TH),
            (Language::Es, "es.json", RAW_ES),
        ]
    }

    fn extract_placeholders(template: &str) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        let mut rest = template;
        while let Some(start) = rest.find('{') {
            let after_start = &rest[start + 1..];
            if let Some(end) = after_start.find('}') {
                set.insert(after_start[..end].to_string());
                rest = &after_start[end + 1..];
            } else {
                break;
            }
        }
        set
    }

    fn contains_kana(s: &str) -> bool {
        s.chars()
            .any(|c| ('\u{3040}'..='\u{309F}').contains(&c) || ('\u{30A0}'..='\u{30FF}').contains(&c))
    }

    #[test]
    fn all_locale_jsons_deserialize_and_match_keys_and_placeholders() {
        let base: BTreeMap<String, String> =
            serde_json::from_str(RAW_JA).expect("ja.json must parse as map");
        let base_keys: BTreeSet<&String> = base.keys().collect();

        for (lang, name, raw) in raw_locale_files() {
            // 型付き struct での厳密デシリアライズ確認
            let _typed: LocaleStrings = serde_json::from_str(raw)
                .unwrap_or_else(|e| panic!("{name} failed typed deserialization: {e}"));

            let map: BTreeMap<String, String> = serde_json::from_str(raw)
                .unwrap_or_else(|e| panic!("{name} failed map deserialization: {e}"));
            let keys: BTreeSet<&String> = map.keys().collect();
            assert_eq!(
                keys, base_keys,
                "key set mismatch in {name} compared to ja.json"
            );

            for (key, value) in &map {
                assert!(
                    !value.trim().is_empty(),
                    "empty translation value for {name}::{key}"
                );
                let expected_ph = extract_placeholders(&base[key]);
                let actual_ph = extract_placeholders(value);
                assert_eq!(
                    actual_ph, expected_ph,
                    "placeholder mismatch for {name}::{key} (value={value:?})"
                );
                if lang != Language::Ja {
                    assert!(
                        !contains_kana(value),
                        "unexpected Japanese kana in {name}::{key}: {value:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn language_serde_u8_and_os_locale_detection() {
        let mut seen_u8 = BTreeSet::new();
        for &lang in Language::ALL {
            let code = lang.to_u8();
            assert!(seen_u8.insert(code), "duplicate u8 code {code}");
            assert_eq!(Language::from_u8(code), lang);

            let json = serde_json::to_string(&lang).unwrap();
            let decoded: Language = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, lang);
        }

        // 既存 settings.json およびエイリアス互換
        assert_eq!(serde_json::from_str::<Language>("\"ja\"").unwrap(), Language::Ja);
        assert_eq!(serde_json::from_str::<Language>("\"en\"").unwrap(), Language::En);
        assert_eq!(
            serde_json::from_str::<Language>("\"zh-hans\"").unwrap(),
            Language::ZhHans
        );
        assert_eq!(
            serde_json::from_str::<Language>("\"zh-hant\"").unwrap(),
            Language::ZhHant
        );
        assert_eq!(
            serde_json::from_str::<Language>("\"zh-CN\"").unwrap(),
            Language::ZhHans
        );
        assert_eq!(
            serde_json::from_str::<Language>("\"zh-TW\"").unwrap(),
            Language::ZhHant
        );

        // Windows 表示言語自動判定
        assert_eq!(Language::from_locale_tag("ja-JP"), Language::Ja);
        assert_eq!(Language::from_locale_tag("ja"), Language::Ja);
        assert_eq!(Language::from_locale_tag("zh-TW"), Language::ZhHant);
        assert_eq!(Language::from_locale_tag("zh-HK"), Language::ZhHant);
        assert_eq!(Language::from_locale_tag("zh-MO"), Language::ZhHant);
        assert_eq!(Language::from_locale_tag("zh-Hant"), Language::ZhHant);
        assert_eq!(Language::from_locale_tag("zh-Hant-TW"), Language::ZhHant);
        assert_eq!(Language::from_locale_tag("zh_HK"), Language::ZhHant);
        assert_eq!(Language::from_locale_tag("zh-CN"), Language::ZhHans);
        assert_eq!(Language::from_locale_tag("zh-SG"), Language::ZhHans);
        assert_eq!(Language::from_locale_tag("zh-Hans-CN"), Language::ZhHans);
        assert_eq!(Language::from_locale_tag("zh"), Language::ZhHans);
        assert_eq!(Language::from_locale_tag("th-TH"), Language::Th);
        assert_eq!(Language::from_locale_tag("th"), Language::Th);
        assert_eq!(Language::from_locale_tag("es-ES"), Language::Es);
        assert_eq!(Language::from_locale_tag("es-MX"), Language::Es);
        assert_eq!(Language::from_locale_tag("es-419"), Language::Es);
        assert_eq!(Language::from_locale_tag("en-US"), Language::En);
        assert_eq!(Language::from_locale_tag("fr-FR"), Language::En);
        assert_eq!(Language::from_locale_tag(""), Language::En);
        assert_eq!(Language::from_locale_tags::<&str>(&[]), Language::En);
        assert_eq!(
            Language::from_locale_tags(&["th-TH", "en-US"]),
            Language::Th
        );
    }

    #[test]
    fn all_worker_errors_render_cleanly_in_all_languages() {
        let sample_errors = vec![
            WorkerError::Cancelled,
            WorkerError::ReadPdf { detail: "io".into() },
            WorkerError::ReadPdfPath { path: "a.pdf".into(), detail: "io".into() },
            WorkerError::OpenPdf { detail: "bad".into() },
            WorkerError::OpenPdfPath { path: "a.pdf".into(), detail: "bad".into() },
            WorkerError::RenderThumbnail { detail: "err".into() },
            WorkerError::GetPage { detail: "err".into() },
            WorkerError::RenderPreview { detail: "err".into() },
            WorkerError::NoPagesToSave,
            WorkerError::ReadSourcePdf { path: "s.pdf".into(), detail: "io".into() },
            WorkerError::OpenSourcePdf { detail: "bad".into() },
            WorkerError::CreateOutputPdf { detail: "err".into() },
            WorkerError::SourcePdfMissing,
            WorkerError::SourcePageOutOfRange,
            WorkerError::CopyPage { detail: "err".into() },
            WorkerError::GetCopiedPage { detail: "err".into() },
            WorkerError::SerializePdf { detail: "err".into() },
            WorkerError::ParsePdfForEncrypt { detail: "err".into() },
            WorkerError::InitEncryption { detail: "err".into() },
            WorkerError::EncryptAes256 { detail: "err".into() },
            WorkerError::WriteEncryptedPdf { detail: "err".into() },
            WorkerError::SavePdfFile { detail: "err".into() },
            WorkerError::NoPagesToExtract,
            WorkerError::ExtractText { detail: "err".into() },
            WorkerError::NoTextFound,
            WorkerError::SaveTextFile { detail: "err".into() },
            WorkerError::CreateOutputFolder { detail: "err".into() },
            WorkerError::NoImagesFound,
            WorkerError::DecodeEmbeddedImage { detail: "err".into() },
            WorkerError::SaveImageFile { path: "p1-1.png".into(), detail: "err".into() },
            WorkerError::PdfiumTempDir { detail: "err".into() },
            WorkerError::PdfiumTempFile { detail: "err".into() },
            WorkerError::PdfiumExtractDll { detail: "err".into() },
            WorkerError::PdfiumWriteDll { detail: "err".into() },
            WorkerError::PdfiumFlushDll { detail: "err".into() },
            WorkerError::PdfiumPlaceDll { detail: "err".into() },
            WorkerError::PdfiumInit { detail: "err".into() },
            WorkerError::SafeIoParentDir,
            WorkerError::SafeIoTempMissing,
        ];

        for &lang in Language::ALL {
            for err in &sample_errors {
                let rendered = lang.format_worker_error(err);
                assert!(
                    !rendered.trim().is_empty(),
                    "empty worker error for {lang:?} / {err:?}"
                );
                assert!(
                    !rendered.contains('{') && !rendered.contains('}'),
                    "unreplaced placeholder in {lang:?} / {err:?}: {rendered}"
                );
                if matches!(lang, Language::En | Language::Es | Language::Th) {
                    assert!(
                        !contains_kana(&rendered),
                        "kana leaked in {lang:?} / {err:?}: {rendered}"
                    );
                }
            }
        }
    }

    #[test]
    fn pluralization_is_grammatically_correct_in_english_and_spanish() {
        assert_eq!(Language::En.page_count_label(1), "1 page");
        assert_eq!(Language::En.page_count_label(3), "3 pages");
        assert_eq!(
            Language::En.status_selection_text(1, 0),
            "1 page | Select pages to edit"
        );
        assert_eq!(
            Language::En.status_selection_text(5, 1),
            "5 pages | 1 selected"
        );
        assert_eq!(
            Language::En.toast_extracted_images(1),
            "Saved 1 embedded image."
        );
        assert_eq!(
            Language::En.toast_extracted_images(2),
            "Saved 2 embedded images."
        );
        assert_eq!(Language::En.drag_preview_multi_label(1), "Move 1 page");
        assert_eq!(Language::En.drag_preview_multi_label(3), "Move 3 pages");
        assert_eq!(
            Language::En.toast_loaded_with_skips(1, 2),
            "Loaded 1 PDF file (skipped 2)."
        );
        assert_eq!(
            Language::En.toast_loaded_with_skips(2, 1),
            "Loaded 2 PDF files (skipped 1)."
        );

        assert_eq!(Language::Es.page_count_label(1), "1 página");
        assert_eq!(Language::Es.page_count_label(3), "3 páginas");
        assert_eq!(
            Language::Es.status_selection_text(1, 1),
            "1 página | 1 seleccionada"
        );
        assert_eq!(
            Language::Es.status_selection_text(4, 2),
            "4 páginas | 2 seleccionadas"
        );
        assert_eq!(
            Language::Es.toast_loaded_files(1),
            "Se cargó 1 archivo PDF."
        );
        assert_eq!(
            Language::Es.toast_loaded_files(2),
            "Se cargaron 2 archivos PDF."
        );
        assert_eq!(
            Language::Es.toast_extracted_images(1),
            "Se guardó 1 imagen incrustada."
        );
        assert_eq!(
            Language::Es.toast_extracted_images(3),
            "Se guardaron 3 imágenes incrustadas."
        );
        assert_eq!(Language::Es.drag_preview_multi_label(1), "Mover 1 página");
        assert_eq!(Language::Es.drag_preview_multi_label(3), "Mover 3 páginas");
        assert_eq!(
            Language::Es.toast_loaded_with_skips(1, 2),
            "Se cargó 1 archivo PDF (omitidos: 2)."
        );
        assert_eq!(
            Language::Es.toast_loaded_with_skips(2, 1),
            "Se cargaron 2 archivos PDF (omitidos: 1)."
        );
        assert_eq!(
            Language::En.toast_duplicated_pages(1),
            "Duplicated 1 page."
        );
        assert_eq!(
            Language::En.toast_duplicated_pages(3),
            "Duplicated 3 pages."
        );
        assert_eq!(
            Language::Es.toast_duplicated_pages(1),
            "Se duplicó 1 página."
        );
        assert_eq!(
            Language::Es.toast_duplicated_pages(3),
            "Se duplicaron 3 páginas."
        );
    }

    #[test]
    fn all_page_range_errors_render_cleanly_in_all_languages() {
        let errors = [
            PageRangeError::InvalidPageCount,
            PageRangeError::Empty,
            PageRangeError::InvalidSyntax("1-2-3".into()),
            PageRangeError::OutOfRange { page_count: 10 },
        ];
        for &lang in Language::ALL {
            for err in &errors {
                let rendered = lang.format_page_range_error(err);
                assert!(
                    !rendered.trim().is_empty(),
                    "empty page range error for {lang:?} / {err:?}"
                );
                assert!(
                    !rendered.contains('{') && !rendered.contains('}'),
                    "unreplaced placeholder in {lang:?} / {err:?}: {rendered}"
                );
                if matches!(lang, Language::En | Language::Es | Language::Th) {
                    assert!(
                        !contains_kana(&rendered),
                        "kana leaked in {lang:?} / {err:?}: {rendered}"
                    );
                }
            }
        }
    }

    #[cfg(not(feature = "offline"))]
    #[test]
    fn all_update_errors_render_cleanly_in_all_languages() {
        let errors = [
            UpdateError::RateLimited,
            UpdateError::HttpStatus(502),
            UpdateError::Network("timeout".into()),
            UpdateError::Parse("invalid json".into()),
        ];
        for &lang in Language::ALL {
            for err in &errors {
                let rendered = lang.format_update_error(err);
                assert!(
                    !rendered.trim().is_empty(),
                    "empty update error for {lang:?} / {err:?}"
                );
                assert!(
                    !rendered.contains('{') && !rendered.contains('}'),
                    "unreplaced placeholder in {lang:?} / {err:?}: {rendered}"
                );
                if matches!(lang, Language::En | Language::Es | Language::Th) {
                    assert!(
                        !contains_kana(&rendered),
                        "kana leaked in {lang:?} / {err:?}: {rendered}"
                    );
                }
            }
        }
    }

    #[test]
    fn narrow_ui_labels_stay_within_length_budgets() {
        let budgets: &[(&str, usize)] = &[
            ("btn_new", 10),
            ("btn_open", 10),
            ("btn_add", 10),
            ("btn_undo", 12),
            ("btn_redo", 12),
            ("btn_save", 12),
            ("btn_rotate_left", 14),
            ("btn_rotate_right", 14),
            ("btn_move_prev", 14),
            ("btn_move_next", 14),
            ("select_all", 16),
            ("clear_selection", 16),
            ("card_move_label", 8),
            ("preview_fit", 10),
            ("btn_cancel", 12),
            ("btn_close", 12),
            ("btn_back_home", 18),
            ("btn_select_range", 10),
            ("btn_apply", 10),
            ("btn_select_odd", 12),
            ("btn_select_even", 12),
            ("btn_invert_selection", 12),
            ("btn_duplicate_pages", 12),
            ("btn_reverse_pages", 12),
            ("btn_skip_file", 12),
            ("btn_cancel_all", 14),
            ("btn_open_folder", 14),
            ("enc_badge_on", 6),
            ("btn_recent_add", 10),
            ("btn_undo_toast", 18),
        ];

        for (_, name, raw) in raw_locale_files() {
            let map: BTreeMap<String, String> = serde_json::from_str(raw).unwrap();
            for &(key, max_graphemes) in budgets {
                let val = &map[key];
                let count = val.graphemes(true).count();
                assert!(
                    count <= max_graphemes,
                    "narrow UI label {name}::{key} too long ({count} > {max_graphemes}): {val:?}"
                );
            }
        }

        for &lang in Language::ALL {
            assert!(
                lang.code().graphemes(true).count() <= 4,
                "lang code too long: {}",
                lang.code()
            );
        }
    }
}
