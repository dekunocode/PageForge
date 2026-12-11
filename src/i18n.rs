use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Ja,
    En,
}

impl Language {
    pub const ALL: &'static [Language] = &[Language::Ja, Language::En];

    pub fn code(self) -> &'static str {
        match self {
            Self::Ja => "JA",
            Self::En => "EN",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Self::Ja => "日本語",
            Self::En => "English",
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            Self::Ja => 0,
            Self::En => 1,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::En,
            _ => Self::Ja,
        }
    }

    pub fn app_title(self) -> &'static str {
        match self {
            Self::Ja => "四代目PDF職人",
            Self::En => "PDF Shokunin 4th",
        }
    }

    pub fn app_subtitle(self) -> &'static str {
        match self {
            Self::Ja => "PDFワークスペース",
            Self::En => "PDF Workspace",
        }
    }

    pub fn workspace_open_prompt(self) -> &'static str {
        match self {
            Self::Ja => "PDFを開いてください",
            Self::En => "Open a PDF file",
        }
    }

    pub fn workspace_multi_title(self, count: usize) -> String {
        match self {
            Self::Ja => format!("{count}個のPDFを編集中"),
            Self::En => format!("Editing {count} PDFs"),
        }
    }

    pub fn btn_new(self) -> &'static str {
        match self {
            Self::Ja => "新規",
            Self::En => "New",
        }
    }

    pub fn btn_open(self) -> &'static str {
        match self {
            Self::Ja => "開く",
            Self::En => "Open",
        }
    }

    pub fn btn_add(self) -> &'static str {
        match self {
            Self::Ja => "追加",
            Self::En => "Add",
        }
    }

    pub fn btn_undo(self) -> &'static str {
        match self {
            Self::Ja => "戻す",
            Self::En => "Undo",
        }
    }

    pub fn btn_redo(self) -> &'static str {
        match self {
            Self::Ja => "やり直す",
            Self::En => "Redo",
        }
    }

    pub fn btn_save(self) -> &'static str {
        match self {
            Self::Ja => "保存",
            Self::En => "Save",
        }
    }

    pub fn tip_new(self) -> &'static str {
        match self {
            Self::Ja => "新しいワークスペース",
            Self::En => "New workspace",
        }
    }

    pub fn tip_open(self) -> &'static str {
        match self {
            Self::Ja => "PDFを開く",
            Self::En => "Open PDF files",
        }
    }

    pub fn tip_add(self) -> &'static str {
        match self {
            Self::Ja => "PDFを追加",
            Self::En => "Add PDF files",
        }
    }

    pub fn tip_add_combine(self) -> &'static str {
        match self {
            Self::Ja => "別のPDFを追加して結合",
            Self::En => "Add another PDF to merge",
        }
    }

    pub fn tip_undo(self) -> &'static str {
        match self {
            Self::Ja => "元に戻す",
            Self::En => "Undo",
        }
    }

    pub fn tip_redo(self) -> &'static str {
        match self {
            Self::Ja => "やり直す",
            Self::En => "Redo",
        }
    }

    pub fn tip_save_as(self) -> &'static str {
        match self {
            Self::Ja => "名前を付けて保存",
            Self::En => "Save As",
        }
    }

    pub fn tip_language(self) -> &'static str {
        match self {
            Self::Ja => "表示言語を切り替え",
            Self::En => "Switch language",
        }
    }

    pub fn home_heading(self) -> &'static str {
        match self {
            Self::Ja => "PDFを開いて編集を始めましょう",
            Self::En => "Open a PDF to get started",
        }
    }

    pub fn home_subheading(self) -> &'static str {
        match self {
            Self::Ja => "結合・並び替え・回転・抽出・暗号化をひとつの画面で",
            Self::En => "Merge, reorder, rotate, extract, and encrypt in one workspace",
        }
    }

    pub fn home_drop_title(self) -> &'static str {
        match self {
            Self::Ja => "PDFをここへドロップ",
            Self::En => "Drop PDF files here",
        }
    }

    pub fn home_drop_sub(self) -> &'static str {
        match self {
            Self::Ja => "複数ファイルも一度に開けます",
            Self::En => "You can open multiple files at once",
        }
    }

    pub fn home_select_files(self) -> &'static str {
        match self {
            Self::Ja => "ファイルを選択",
            Self::En => "Choose Files",
        }
    }

    pub fn recent_title(self) -> &'static str {
        match self {
            Self::Ja => "最近使ったファイル",
            Self::En => "Recent Files",
        }
    }

    pub fn recent_clear(self) -> &'static str {
        match self {
            Self::Ja => "履歴を消去",
            Self::En => "Clear History",
        }
    }

    pub fn recent_empty(self) -> &'static str {
        match self {
            Self::Ja => "履歴はまだありません",
            Self::En => "No recent files yet",
        }
    }

    pub fn source_pdfs(self) -> &'static str {
        match self {
            Self::Ja => "元のPDF",
            Self::En => "Source PDFs",
        }
    }

    pub fn page_count_label(self, count: usize) -> String {
        match self {
            Self::Ja => format!("{count}ページ"),
            Self::En => {
                if count == 1 {
                    "1 page".to_string()
                } else {
                    format!("{count} pages")
                }
            }
        }
    }

    pub fn tip_remove_source(self) -> &'static str {
        match self {
            Self::Ja => "編集対象から外す",
            Self::En => "Remove from workspace",
        }
    }

    pub fn add_pdf_btn(self) -> &'static str {
        match self {
            Self::Ja => "＋ PDFを追加",
            Self::En => "+ Add PDF",
        }
    }

    pub fn select_all(self) -> &'static str {
        match self {
            Self::Ja => "全選択",
            Self::En => "Select All",
        }
    }

    pub fn clear_selection(self) -> &'static str {
        match self {
            Self::Ja => "選択解除",
            Self::En => "Deselect",
        }
    }

    pub fn tip_select_all(self) -> &'static str {
        match self {
            Self::Ja => "すべてのページを選択",
            Self::En => "Select all pages",
        }
    }

    pub fn tip_clear_selection(self) -> &'static str {
        match self {
            Self::Ja => "ページ選択を解除",
            Self::En => "Clear selection",
        }
    }

    pub fn zoom_hint(self) -> &'static str {
        match self {
            Self::Ja => "Ctrl＋ホイールで拡大縮小",
            Self::En => "Ctrl + Wheel to zoom",
        }
    }

    pub fn tip_zoom_out(self) -> &'static str {
        match self {
            Self::Ja => "縮小",
            Self::En => "Zoom out",
        }
    }

    pub fn tip_zoom_reset(self) -> &'static str {
        match self {
            Self::Ja => "100%に戻す",
            Self::En => "Reset zoom to 100%",
        }
    }

    pub fn tip_zoom_in(self) -> &'static str {
        match self {
            Self::Ja => "拡大",
            Self::En => "Zoom in",
        }
    }

    pub fn card_move_label(self) -> &'static str {
        match self {
            Self::Ja => "移動",
            Self::En => "Move",
        }
    }

    pub fn tip_card_drag(self) -> &'static str {
        match self {
            Self::Ja => "ドラッグまたは Alt+← / Alt+→ で移動",
            Self::En => "Drag or press Alt+Left / Alt+Right to move",
        }
    }

    pub fn tip_card_check(self) -> &'static str {
        match self {
            Self::Ja => "一括操作の対象にする",
            Self::En => "Toggle page selection",
        }
    }

    pub fn tip_card_body(self, full_path: &str) -> String {
        match self {
            Self::Ja => format!("{full_path}（ダブルクリックで拡大表示）"),
            Self::En => format!("{full_path} (Double-click to preview)"),
        }
    }

    pub fn card_pos_label(self, n: usize) -> String {
        match self {
            Self::Ja => format!("配置 {n}"),
            Self::En => format!("Pos {n}"),
        }
    }

    pub fn card_orig_label(self, n: usize) -> String {
        match self {
            Self::Ja => format!("元 {n}"),
            Self::En => format!("Src {n}"),
        }
    }

    pub fn drag_preview_label(self, n: usize) -> String {
        match self {
            Self::Ja => format!("ページ {n}"),
            Self::En => format!("Page {n}"),
        }
    }

    pub fn section_page_ops(self) -> &'static str {
        match self {
            Self::Ja => "ページ操作",
            Self::En => "Page Actions",
        }
    }

    pub fn btn_rotate_left(self) -> &'static str {
        match self {
            Self::Ja => "↺ 左回転",
            Self::En => "↺ Rotate L",
        }
    }

    pub fn btn_rotate_right(self) -> &'static str {
        match self {
            Self::Ja => "↻ 右回転",
            Self::En => "↻ Rotate R",
        }
    }

    pub fn btn_move_prev(self) -> &'static str {
        match self {
            Self::Ja => "← 前へ",
            Self::En => "← Move Prev",
        }
    }

    pub fn btn_move_next(self) -> &'static str {
        match self {
            Self::Ja => "次へ →",
            Self::En => "Move Next →",
        }
    }

    pub fn btn_delete_pages(self) -> &'static str {
        match self {
            Self::Ja => "選択ページを削除",
            Self::En => "Delete Selected",
        }
    }

    pub fn tip_rotate_left(self) -> &'static str {
        match self {
            Self::Ja => "選択ページを左へ90°回転",
            Self::En => "Rotate selected pages 90° left",
        }
    }

    pub fn tip_rotate_right(self) -> &'static str {
        match self {
            Self::Ja => "選択ページを右へ90°回転",
            Self::En => "Rotate selected pages 90° right",
        }
    }

    pub fn tip_move_prev(self) -> &'static str {
        match self {
            Self::Ja => "選択ページを1つ前へ移動",
            Self::En => "Move selected pages backward",
        }
    }

    pub fn tip_move_next(self) -> &'static str {
        match self {
            Self::Ja => "選択ページを1つ次へ移動",
            Self::En => "Move selected pages forward",
        }
    }

    pub fn tip_delete_pages(self) -> &'static str {
        match self {
            Self::Ja => "選択ページを編集対象から削除",
            Self::En => "Remove selected pages",
        }
    }

    pub fn section_export_extract(self) -> &'static str {
        match self {
            Self::Ja => "書き出し・抽出",
            Self::En => "Export & Extract",
        }
    }

    pub fn btn_export_selected(self) -> &'static str {
        match self {
            Self::Ja => "選択ページをPDFへ",
            Self::En => "Export Selected PDF",
        }
    }

    pub fn btn_extract_text(self) -> &'static str {
        match self {
            Self::Ja => "テキストを抽出",
            Self::En => "Extract Text",
        }
    }

    pub fn btn_extract_images(self) -> &'static str {
        match self {
            Self::Ja => "埋め込み画像を抽出",
            Self::En => "Extract Images",
        }
    }

    pub fn tip_export_selected(self) -> &'static str {
        match self {
            Self::Ja => "選択中のページだけを別PDFとして保存",
            Self::En => "Save only selected pages as a PDF",
        }
    }

    pub fn tip_extract_text(self) -> &'static str {
        match self {
            Self::Ja => "対象ページからテキストを抽出して保存",
            Self::En => "Extract text from target pages",
        }
    }

    pub fn tip_extract_images(self) -> &'static str {
        match self {
            Self::Ja => "対象ページ内の埋め込み画像をPNG出力",
            Self::En => "Export embedded images as PNG files",
        }
    }

    pub fn extract_scope_hint(self) -> &'static str {
        match self {
            Self::Ja => "未選択時は全ページが抽出対象です",
            Self::En => "Applies to all pages when none are selected",
        }
    }

    pub fn encryption_header(self) -> &'static str {
        match self {
            Self::Ja => "保存時の暗号化",
            Self::En => "Output Encryption",
        }
    }

    pub fn encryption_checkbox(self) -> &'static str {
        match self {
            Self::Ja => "AES-256でパスワード保護",
            Self::En => "Protect with AES-256 password",
        }
    }

    pub fn placeholder_output_password(self) -> &'static str {
        match self {
            Self::Ja => "保存用パスワード",
            Self::En => "Password",
        }
    }

    pub fn placeholder_confirm_password(self) -> &'static str {
        match self {
            Self::Ja => "確認用パスワード",
            Self::En => "Confirm password",
        }
    }

    pub fn placeholder_prompt_password(self) -> &'static str {
        match self {
            Self::Ja => "PDFのパスワードを入力",
            Self::En => "Enter PDF password",
        }
    }

    pub fn protected_card_title(self) -> &'static str {
        match self {
            Self::Ja => "暗号化されたPDF",
            Self::En => "Encrypted PDF",
        }
    }

    pub fn protected_card_desc(self) -> &'static str {
        match self {
            Self::Ja => "現在の編集内容をパスワードなしで保存します",
            Self::En => "Save current edits without password protection",
        }
    }

    pub fn btn_save_decrypted(self) -> &'static str {
        match self {
            Self::Ja => "暗号化を解除して保存",
            Self::En => "Save Decrypted",
        }
    }

    pub fn tip_save_decrypted(self) -> &'static str {
        match self {
            Self::Ja => "パスワードを解除したPDFを保存",
            Self::En => "Save an unencrypted copy of the PDF",
        }
    }

    pub fn btn_save_as_full(self) -> &'static str {
        match self {
            Self::Ja => "名前を付けて保存",
            Self::En => "Save PDF As",
        }
    }

    pub fn tip_save_as_full(self) -> &'static str {
        match self {
            Self::Ja => "編集したPDFを名前を付けて保存",
            Self::En => "Save edited PDF to a new file",
        }
    }

    pub fn status_selection_text(self, total: usize, selected: usize) -> String {
        match self {
            Self::Ja => {
                if selected > 0 {
                    format!("{total}ページ｜{selected}ページ選択中")
                } else {
                    format!("{total}ページ｜ページを選択して操作")
                }
            }
            Self::En => {
                if selected > 0 {
                    format!("{total} pages | {selected} selected")
                } else {
                    format!("{total} pages | Select pages to edit")
                }
            }
        }
    }

    pub fn status_unsaved(self) -> &'static str {
        match self {
            Self::Ja => "未保存の変更あり",
            Self::En => "Unsaved changes",
        }
    }

    pub fn status_drop_hint(self) -> &'static str {
        match self {
            Self::Ja => "PDFを画面内のどこへでもドロップできます",
            Self::En => "Drop PDF files anywhere in the window",
        }
    }

    pub fn password_modal_title(self) -> &'static str {
        match self {
            Self::Ja => "パスワードで保護されたPDF",
            Self::En => "Password-Protected PDF",
        }
    }

    pub fn password_modal_prompt(self, file_name: &str) -> String {
        match self {
            Self::Ja => format!("「{file_name}」を開くパスワードを入力してください。"),
            Self::En => format!("Enter the password to open \"{file_name}\"."),
        }
    }

    pub fn password_modal_retry(self) -> &'static str {
        match self {
            Self::Ja => "パスワードが正しくありません。もう一度入力してください。",
            Self::En => "Incorrect password. Please try again.",
        }
    }

    pub fn btn_cancel(self) -> &'static str {
        match self {
            Self::Ja => "キャンセル",
            Self::En => "Cancel",
        }
    }

    pub fn btn_open_action(self) -> &'static str {
        match self {
            Self::Ja => "開く",
            Self::En => "Open",
        }
    }

    pub fn btn_close(self) -> &'static str {
        match self {
            Self::Ja => "閉じる",
            Self::En => "Close",
        }
    }

    // プレビューモーダル
    pub fn preview_title(self, pos: usize, total: usize, orig: usize) -> String {
        match self {
            Self::Ja => format!("配置 {pos} / {total} ページ（元 {orig}）"),
            Self::En => format!("Page {pos} / {total} (Src {orig})"),
        }
    }

    pub fn preview_loading_hd(self) -> &'static str {
        match self {
            Self::Ja => "高解像度読込中…",
            Self::En => "Loading HD…",
        }
    }

    pub fn preview_fit(self) -> &'static str {
        match self {
            Self::Ja => "フィット",
            Self::En => "Fit",
        }
    }

    pub fn preview_tip_fit(self) -> &'static str {
        match self {
            Self::Ja => "画面に合わせて表示",
            Self::En => "Fit to view",
        }
    }

    pub fn preview_tip_prev(self) -> &'static str {
        match self {
            Self::Ja => "前のページ",
            Self::En => "Previous page",
        }
    }

    pub fn preview_tip_next(self) -> &'static str {
        match self {
            Self::Ja => "次のページ",
            Self::En => "Next page",
        }
    }

    pub fn preview_tip_close(self) -> &'static str {
        match self {
            Self::Ja => "プレビューを閉じる",
            Self::En => "Close preview",
        }
    }

    pub fn preview_shortcuts_hint(self) -> &'static str {
        match self {
            Self::Ja => "←/→: ページ送り  L/R: 回転  Ctrl+ホイール: 拡大  Esc: 閉じる",
            Self::En => "Left/Right: Page  L/R: Rotate  Ctrl+Wheel: Zoom  Esc: Close",
        }
    }

    // ダイアログ・ファイル選択
    pub fn dlg_error_title(self) -> &'static str {
        match self {
            Self::Ja => "エラー",
            Self::En => "Error",
        }
    }

    pub fn dlg_confirm_title(self) -> &'static str {
        match self {
            Self::Ja => "確認",
            Self::En => "Confirm",
        }
    }

    pub fn dlg_confirm_exit(self) -> &'static str {
        match self {
            Self::Ja => "保存していない編集内容があります。終了しますか？",
            Self::En => "You have unsaved changes. Exit anyway?",
        }
    }

    pub fn dlg_confirm_discard(self) -> &'static str {
        match self {
            Self::Ja => "保存していない編集内容を破棄しますか？",
            Self::En => "Discard unsaved changes?",
        }
    }

    pub fn dlg_select_pdfs_title(self) -> &'static str {
        match self {
            Self::Ja => "PDFファイルを選択",
            Self::En => "Select PDF Files",
        }
    }

    pub fn dlg_save_pdf_title(self) -> &'static str {
        match self {
            Self::Ja => "保存先を選択",
            Self::En => "Save PDF As",
        }
    }

    pub fn dlg_save_text_title(self) -> &'static str {
        match self {
            Self::Ja => "抽出テキストを保存",
            Self::En => "Save Extracted Text",
        }
    }

    pub fn dlg_select_folder_title(self) -> &'static str {
        match self {
            Self::Ja => "保存先フォルダーを選択",
            Self::En => "Select Output Folder",
        }
    }

    pub fn filter_pdf_name(self) -> &'static str {
        match self {
            Self::Ja => "PDFファイル",
            Self::En => "PDF Files",
        }
    }

    pub fn filter_text_name(self) -> &'static str {
        match self {
            Self::Ja => "テキストファイル",
            Self::En => "Text Files",
        }
    }

    // 警告・通知メッセージ
    pub fn warn_recent_missing(self) -> &'static str {
        match self {
            Self::Ja => "ファイルが見つからないため、履歴から取り除きました。",
            Self::En => "File not found. Removed from recent history.",
        }
    }

    pub fn warn_select_rotate(self) -> &'static str {
        match self {
            Self::Ja => "回転するページを選択してください。",
            Self::En => "Select pages to rotate.",
        }
    }

    pub fn warn_select_move(self) -> &'static str {
        match self {
            Self::Ja => "移動するページを選択してください。",
            Self::En => "Select pages to move.",
        }
    }

    pub fn warn_select_delete(self) -> &'static str {
        match self {
            Self::Ja => "削除するページを選択してください。",
            Self::En => "Select pages to delete.",
        }
    }

    pub fn warn_select_export(self) -> &'static str {
        match self {
            Self::Ja => "書き出すページを選択してください。",
            Self::En => "Select pages to export.",
        }
    }

    pub fn warn_enter_password(self) -> &'static str {
        match self {
            Self::Ja => "保存用パスワードを入力してください。",
            Self::En => "Enter a password to protect the output PDF.",
        }
    }

    pub fn warn_password_mismatch(self) -> &'static str {
        match self {
            Self::Ja => "確認用パスワードが一致しません。",
            Self::En => "Passwords do not match.",
        }
    }

    pub fn busy_loading_pdfs(self) -> &'static str {
        match self {
            Self::Ja => "PDFを読み込んでいます…",
            Self::En => "Loading PDF files…",
        }
    }

    pub fn busy_loading_file(self, file_name: &str) -> String {
        match self {
            Self::Ja => format!("{file_name}を読み込んでいます…"),
            Self::En => format!("Loading {file_name}…"),
        }
    }

    pub fn busy_saving_pdf(self) -> &'static str {
        match self {
            Self::Ja => "PDFを保存しています…",
            Self::En => "Saving PDF…",
        }
    }

    pub fn busy_saving_decrypted(self) -> &'static str {
        match self {
            Self::Ja => "暗号化を解除して保存しています…",
            Self::En => "Saving decrypted PDF…",
        }
    }

    pub fn busy_exporting_selected(self) -> &'static str {
        match self {
            Self::Ja => "選択ページを書き出しています…",
            Self::En => "Exporting selected pages…",
        }
    }

    pub fn busy_extracting_text(self) -> &'static str {
        match self {
            Self::Ja => "テキストを抽出しています…",
            Self::En => "Extracting text…",
        }
    }

    pub fn busy_extracting_images(self) -> &'static str {
        match self {
            Self::Ja => "画像を抽出しています…",
            Self::En => "Extracting images…",
        }
    }

    pub fn toast_loaded_files(self, count: usize) -> String {
        match self {
            Self::Ja => format!("{count}個のPDFを読み込みました。"),
            Self::En => {
                if count == 1 {
                    "Loaded 1 PDF file.".to_string()
                } else {
                    format!("Loaded {count} PDF files.")
                }
            }
        }
    }

    pub fn toast_saved_edited(self) -> &'static str {
        match self {
            Self::Ja => "編集したPDFを保存しました。",
            Self::En => "Saved edited PDF.",
        }
    }

    pub fn toast_saved_decrypted(self) -> &'static str {
        match self {
            Self::Ja => "暗号化を解除したPDFを保存しました。",
            Self::En => "Saved decrypted PDF.",
        }
    }

    pub fn toast_exported_selected(self) -> &'static str {
        match self {
            Self::Ja => "選択ページをPDFへ書き出しました。",
            Self::En => "Exported selected pages to PDF.",
        }
    }

    pub fn toast_extracted_text(self) -> &'static str {
        match self {
            Self::Ja => "テキストを保存しました。",
            Self::En => "Saved extracted text.",
        }
    }

    pub fn toast_extracted_images(self, count: usize) -> String {
        match self {
            Self::Ja => format!("埋め込み画像を保存しました（{count}件）。"),
            Self::En => format!("Saved {count} embedded image(s)."),
        }
    }

    pub fn toast_cancelled(self) -> &'static str {
        match self {
            Self::Ja => "処理をキャンセルしました。",
            Self::En => "Operation cancelled.",
        }
    }

    pub fn toast_removed_recent(self, name: &str) -> String {
        match self {
            Self::Ja => format!("{name}を履歴から削除しました。"),
            Self::En => format!("Removed {name} from recent files."),
        }
    }

    pub fn toast_cleared_recent(self) -> &'static str {
        match self {
            Self::Ja => "最近使ったファイルを消去しました。",
            Self::En => "Cleared recent files.",
        }
    }

    pub fn toast_rotated_left(self) -> &'static str {
        match self {
            Self::Ja => "選択ページを左へ回転しました。",
            Self::En => "Rotated selected pages left.",
        }
    }

    pub fn toast_rotated_right(self) -> &'static str {
        match self {
            Self::Ja => "選択ページを右へ回転しました。",
            Self::En => "Rotated selected pages right.",
        }
    }

    pub fn toast_moved_pages(self) -> &'static str {
        match self {
            Self::Ja => "選択ページを移動しました。",
            Self::En => "Moved selected pages.",
        }
    }

    pub fn toast_deleted_pages(self) -> &'static str {
        match self {
            Self::Ja => "選択したページを編集対象から削除しました。",
            Self::En => "Deleted selected pages.",
        }
    }

    pub fn toast_removed_source(self, name: &str) -> String {
        match self {
            Self::Ja => format!("{name}を編集対象から外しました。"),
            Self::En => format!("Removed {name} from workspace."),
        }
    }

    pub fn toast_reordered_pages(self) -> &'static str {
        match self {
            Self::Ja => "ページを並び替えました。",
            Self::En => "Reordered pages.",
        }
    }

    pub fn toast_undone(self) -> &'static str {
        match self {
            Self::Ja => "編集操作を元に戻しました。",
            Self::En => "Undid last edit.",
        }
    }

    pub fn toast_redone(self) -> &'static str {
        match self {
            Self::Ja => "編集操作をやり直しました。",
            Self::En => "Redid edit.",
        }
    }

    pub fn toast_language_changed(self) -> String {
        match self {
            Self::Ja => "表示言語を日本語に切り替えました。".to_string(),
            Self::En => "Switched language to English.".to_string(),
        }
    }

    pub fn translate_worker_error(self, raw: &str) -> String {
        match self {
            Self::Ja => raw.to_string(),
            Self::En => match raw {
                "テキストが見つかりませんでした。画像PDFにはOCRが必要です。" => {
                    "No text found. Scanned image PDFs require OCR.".to_string()
                }
                "埋め込み画像が見つかりませんでした。" => {
                    "No embedded images found.".to_string()
                }
                "処理をキャンセルしました。" => "Operation cancelled.".to_string(),
                _ => raw.to_string(),
            },
        }
    }
}
