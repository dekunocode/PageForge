use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use gpui::RenderImage;
use image::{Frame, ImageBuffer, Rgba};
use smallvec::SmallVec;

#[derive(Debug, Clone)]
pub struct RawThumbnail {
    pub width: u32,
    pub height: u32,
    /// BGRA ピクセルデータ (1ピクセル 4バイト)
    pub bgra: Vec<u8>,
}

impl RawThumbnail {
    /// 指定された時計回り回転角 (0 / 90 / 180 / 270) をピクセルデータへ焼き込んだ RawThumbnail を返す。
    pub fn rotated(&self, rotation_deg: i32) -> Option<RawThumbnail> {
        let rot = normalize_rotation(rotation_deg);
        let w = self.width as usize;
        let h = self.height as usize;
        if w == 0 || h == 0 || self.bgra.len() < w * h * 4 {
            return None;
        }

        let (out_w, out_h, rotated_bytes) = match rot {
            0 => (self.width, self.height, self.bgra[..w * h * 4].to_vec()),
            90 => {
                let mut out = vec![0u8; w * h * 4];
                for y in 0..h {
                    for x in 0..w {
                        let src_idx = (y * w + x) * 4;
                        let dst_x = h - 1 - y;
                        let dst_y = x;
                        let dst_idx = (dst_y * h + dst_x) * 4;
                        out[dst_idx..dst_idx + 4].copy_from_slice(&self.bgra[src_idx..src_idx + 4]);
                    }
                }
                (self.height, self.width, out)
            }
            180 => {
                let mut out = vec![0u8; w * h * 4];
                for y in 0..h {
                    for x in 0..w {
                        let src_idx = (y * w + x) * 4;
                        let dst_x = w - 1 - x;
                        let dst_y = h - 1 - y;
                        let dst_idx = (dst_y * w + dst_x) * 4;
                        out[dst_idx..dst_idx + 4].copy_from_slice(&self.bgra[src_idx..src_idx + 4]);
                    }
                }
                (self.width, self.height, out)
            }
            270 => {
                let mut out = vec![0u8; w * h * 4];
                for y in 0..h {
                    for x in 0..w {
                        let src_idx = (y * w + x) * 4;
                        let dst_x = y;
                        let dst_y = w - 1 - x;
                        let dst_idx = (dst_y * h + dst_x) * 4;
                        out[dst_idx..dst_idx + 4].copy_from_slice(&self.bgra[src_idx..src_idx + 4]);
                    }
                }
                (self.height, self.width, out)
            }
            _ => unreachable!(),
        };

        Some(RawThumbnail {
            width: out_w,
            height: out_h,
            bgra: rotated_bytes,
        })
    }

    /// 指定された時計回り回転角 (0 / 90 / 180 / 270) に応じた GPUI 用 RenderImage を生成する。
    pub fn to_render_image(&self, rotation_deg: i32) -> Option<Arc<RenderImage>> {
        let rotated = self.rotated(rotation_deg)?;
        let buffer: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_raw(rotated.width, rotated.height, rotated.bgra)?;
        let frame = Frame::new(buffer);
        Some(Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1))))
    }
}

#[derive(Clone)]
pub struct EditablePage {
    pub id: u64,
    pub source_path: PathBuf,
    pub source_file_name: String,
    pub original_index: usize,
    pub source_password: Option<String>,
    pub raw_thumbnail: Arc<RawThumbnail>,
    pub rotated_images: HashMap<i32, Arc<RenderImage>>,
    pub rotation: i32,
    pub is_selected: bool,
}

impl EditablePage {
    pub fn new(
        id: u64,
        source_path: PathBuf,
        original_index: usize,
        source_password: Option<String>,
        raw_thumbnail: RawThumbnail,
    ) -> Self {
        let source_file_name = source_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown.pdf")
            .to_string();

        let raw_arc = Arc::new(raw_thumbnail);
        let mut rotated_images = HashMap::new();
        if let Some(img) = raw_arc.to_render_image(0) {
            rotated_images.insert(0, img);
        }

        Self {
            id,
            source_path,
            source_file_name,
            original_index,
            source_password,
            raw_thumbnail: raw_arc,
            rotated_images,
            rotation: 0,
            is_selected: false,
        }
    }

    pub fn original_page_number(&self) -> usize {
        self.original_index + 1
    }

    pub fn is_password_protected(&self) -> bool {
        self.source_password.is_some()
    }

    pub fn current_image(&mut self) -> Option<Arc<RenderImage>> {
        let rot = normalize_rotation(self.rotation);
        if let Some(existing) = self.rotated_images.get(&rot) {
            return Some(Arc::clone(existing));
        }
        let img = self.raw_thumbnail.to_render_image(rot)?;
        self.rotated_images.insert(rot, Arc::clone(&img));
        Some(img)
    }

    pub fn to_spec(&self) -> PageSpec {
        PageSpec {
            source_path: self.source_path.clone(),
            original_index: self.original_index,
            rotation: normalize_rotation(self.rotation),
            source_password: self.source_password.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PageSpec {
    pub source_path: PathBuf,
    pub original_index: usize,
    pub rotation: i32,
    pub source_password: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SourceFileItem {
    pub full_path: PathBuf,
    pub file_name: String,
    pub page_count: usize,
    pub color_index: usize,
    pub is_password_protected: bool,
}

#[derive(Debug, Clone)]
pub struct ExtractedPageText {
    pub display_page_number: usize,
    pub original_page_number: usize,
    pub source_file_name: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct RecentPdfItem {
    pub full_path: PathBuf,
    #[allow(dead_code)]
    pub last_opened_utc: DateTime<Utc>,
}

impl RecentPdfItem {
    pub fn file_name(&self) -> String {
        self.full_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string()
    }

    pub fn directory_name(&self) -> String {
        self.full_path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

pub const MAX_UNDO_HISTORY: usize = 50;

/// Undo スナップショット用の軽量ページ状態（RenderImage キャッシュを持たず RawThumbnail の Arc のみ共有する）。
#[derive(Clone)]
pub struct PageState {
    pub id: u64,
    pub source_path: PathBuf,
    pub source_file_name: String,
    pub original_index: usize,
    pub source_password: Option<String>,
    pub raw_thumbnail: Arc<RawThumbnail>,
    pub rotation: i32,
    pub is_selected: bool,
}

impl PageState {
    pub fn from_page(page: &EditablePage) -> Self {
        Self {
            id: page.id,
            source_path: page.source_path.clone(),
            source_file_name: page.source_file_name.clone(),
            original_index: page.original_index,
            source_password: page.source_password.clone(),
            raw_thumbnail: Arc::clone(&page.raw_thumbnail),
            rotation: page.rotation,
            is_selected: page.is_selected,
        }
    }

    pub fn into_page(self) -> EditablePage {
        EditablePage {
            id: self.id,
            source_path: self.source_path,
            source_file_name: self.source_file_name,
            original_index: self.original_index,
            source_password: self.source_password,
            raw_thumbnail: self.raw_thumbnail,
            rotated_images: HashMap::new(),
            rotation: self.rotation,
            is_selected: self.is_selected,
        }
    }
}

#[derive(Clone)]
pub struct WorkspaceSnapshot {
    pub revision: u64,
    pub pages: Vec<PageState>,
    pub action_label: Option<String>,
}

/// Undo 履歴を上限付きで管理し、保存基準リビジョンとの一致で未保存フラグを精密判定する。
#[derive(Default)]
pub struct RevisionHistory {
    pub undo_stack: Vec<WorkspaceSnapshot>,
    pub redo_stack: Vec<WorkspaceSnapshot>,
    pub current_revision: u64,
    pub next_revision: u64,
    pub saved_revision: Option<u64>,
}

impl RevisionHistory {
    pub fn reset_clean(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.current_revision = 0;
        self.next_revision = 0;
        self.saved_revision = Some(0);
    }

    pub fn mark_saved(&mut self) {
        self.saved_revision = Some(self.current_revision);
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_revision != Some(self.current_revision)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    #[cfg(test)]
    pub fn push_before_edit(&mut self, pages: &[EditablePage]) {
        self.push_before_edit_labeled(pages, None);
    }

    pub fn push_before_edit_labeled(
        &mut self,
        pages: &[EditablePage],
        action_label: impl Into<Option<String>>,
    ) {
        let snap = WorkspaceSnapshot {
            revision: self.current_revision,
            pages: pages.iter().map(PageState::from_page).collect(),
            action_label: action_label.into(),
        };
        self.push_captured_snapshot(snap);
    }

    pub fn push_captured_snapshot(&mut self, snap: WorkspaceSnapshot) {
        self.undo_stack.push(snap);
        if self.undo_stack.len() > MAX_UNDO_HISTORY {
            let overflow = self.undo_stack.len() - MAX_UNDO_HISTORY;
            self.undo_stack.drain(0..overflow);
        }
        self.redo_stack.clear();
        self.next_revision += 1;
        self.current_revision = self.next_revision;
    }


    pub fn capture_labeled(
        &self,
        pages: &[EditablePage],
        action_label: impl Into<Option<String>>,
    ) -> WorkspaceSnapshot {
        WorkspaceSnapshot {
            revision: self.current_revision,
            pages: pages.iter().map(PageState::from_page).collect(),
            action_label: action_label.into(),
        }
    }

    pub fn next_undo_label(&self) -> Option<&str> {
        self.undo_stack
            .last()
            .and_then(|snap| snap.action_label.as_deref())
    }

    pub fn next_redo_label(&self) -> Option<&str> {
        self.redo_stack
            .last()
            .and_then(|snap| snap.action_label.as_deref())
    }

    pub fn undo(&mut self, current_pages: &[EditablePage]) -> Option<Vec<EditablePage>> {
        let prev = self.undo_stack.pop()?;
        let cur = self.capture_labeled(current_pages, prev.action_label.clone());
        self.redo_stack.push(cur);
        self.current_revision = prev.revision;
        Some(prev.pages.into_iter().map(PageState::into_page).collect())
    }

    pub fn redo(&mut self, current_pages: &[EditablePage]) -> Option<Vec<EditablePage>> {
        let next = self.redo_stack.pop()?;
        let cur = self.capture_labeled(current_pages, next.action_label.clone());
        self.undo_stack.push(cur);
        if self.undo_stack.len() > MAX_UNDO_HISTORY {
            let overflow = self.undo_stack.len() - MAX_UNDO_HISTORY;
            self.undo_stack.drain(0..overflow);
        }
        self.current_revision = next.revision;
        Some(next.pages.into_iter().map(PageState::into_page).collect())
    }
}

/// 選択中のページを直後に複製し、新しく複製されたページを選択状態にする。複製件数を返す。
pub fn duplicate_selected_pages(pages: &mut Vec<EditablePage>, next_page_id: &mut u64) -> usize {
    let mut duplicated = 0usize;
    let mut out = Vec::with_capacity(pages.len() * 2);
    for mut page in pages.drain(..) {
        if page.is_selected {
            let mut copy = page.clone();
            copy.id = *next_page_id;
            *next_page_id += 1;
            copy.is_selected = true;
            page.is_selected = false;
            out.push(page);
            out.push(copy);
            duplicated += 1;
        } else {
            out.push(page);
        }
    }
    *pages = out;
    duplicated
}

/// ページ順を反転する。2ページ以上選択されている場合は選択ページのスロット内のみ反転、
/// それ以外はワークスペース全ページを反転する。順序が変わった場合のみ true を返す。
pub fn reverse_pages_order(pages: &mut [EditablePage]) -> bool {
    let selected_indices: Vec<usize> = pages
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.is_selected.then_some(i))
        .collect();

    if selected_indices.len() >= 2 {
        let count = selected_indices.len();
        for i in 0..(count / 2) {
            pages.swap(selected_indices[i], selected_indices[count - 1 - i]);
        }
        true
    } else if pages.len() >= 2 {
        pages.reverse();
        true
    } else {
        false
    }
}

/// プレビュー画像をアスペクト比維持のまま指定ビューポートへ収める Fit 表示サイズを算出する。
pub fn compute_fit_display_size(
    img_w: f32,
    img_h: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> (f32, f32) {
    let iw = img_w.max(1.0);
    let ih = img_h.max(1.0);
    let vw = viewport_w.max(120.0);
    let vh = viewport_h.max(120.0);
    let ratio = (vw / iw).min(vh / ih);
    ((iw * ratio).max(80.0), (ih * ratio).max(80.0))
}

/// プレビューの Fit 表示サイズに対する相対倍率 `scale` での描画サイズを算出する。
pub fn compute_scaled_preview_size(
    img_w: f32,
    img_h: f32,
    viewport_w: f32,
    viewport_h: f32,
    scale: f32,
) -> (f32, f32) {
    let (fit_w, fit_h) = compute_fit_display_size(img_w, img_h, viewport_w, viewport_h);
    let clamped_scale = scale.clamp(0.5, 3.0);
    ((fit_w * clamped_scale).max(80.0), (fit_h * clamped_scale).max(80.0))
}

/// キャンバスの内側幅とカード幅・余白から 1 行あたりのグリッド列数を算出する。
pub fn compute_grid_columns(
    canvas_inner_width: f32,
    card_width: f32,
    gap: f32,
    horizontal_padding: f32,
) -> usize {
    let cw = card_width.max(1.0);
    let avail = (canvas_inner_width - horizontal_padding * 2.0).max(cw);
    (((avail + gap) / (cw + gap)).floor() as isize).max(1) as usize
}

/// グリッド上の上下キー移動先ページインデックスを算出する（`row_delta`: -1=上 / +1=下）。
pub fn move_grid_index_vertical(
    current: Option<usize>,
    len: usize,
    cols: usize,
    row_delta: isize,
) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let step = cols.max(1) as isize * row_delta;
    match current {
        Some(cur) => {
            let clamped_cur = cur.min(len - 1) as isize;
            Some((clamped_cur + step).clamp(0, (len - 1) as isize) as usize)
        }
        None => Some(if row_delta >= 0 { 0 } else { len - 1 }),
    }
}

pub fn normalize_rotation(angle: i32) -> i32 {
    angle.rem_euclid(360)
}

/// 元 PDF へ上書き保存した後に、各ページの参照先・回転角・original_index・パスワードを保存結果へ再同期する。
/// これにより再保存時の二重回転や Undo による範囲外参照を根本防止する。
pub fn resync_pages_after_overwrite(
    pages: &mut [EditablePage],
    output_path: &Path,
    saved_password: Option<String>,
) {
    let output_file_name = output_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("output.pdf")
        .to_string();

    for (new_idx, page) in pages.iter_mut().enumerate() {
        let rot = normalize_rotation(page.rotation);
        if rot != 0
            && let Some(baked) = page.raw_thumbnail.rotated(rot)
        {
            page.raw_thumbnail = Arc::new(baked);
        }
        page.rotated_images.clear();
        if let Some(img) = page.raw_thumbnail.to_render_image(0) {
            page.rotated_images.insert(0, img);
        }
        page.rotation = 0;
        page.source_path = output_path.to_path_buf();
        page.source_file_name = output_file_name.clone();
        page.original_index = new_idx;
        page.source_password = saved_password.clone();
    }
}

/// 指定したインデックス群（複数選択または単一）を相対順序を保ったまま `target_slot`（0..=len）へ移動する。
/// 順序が変化した場合のみ `true` を返す。
pub fn reorder_items_by_indices<T>(
    items: &mut Vec<T>,
    moving_indices: &[usize],
    target_slot: usize,
) -> bool {
    let len = items.len();
    if len <= 1 {
        return false;
    }

    let moving_set: BTreeSet<usize> = moving_indices
        .iter()
        .copied()
        .filter(|&i| i < len)
        .collect();
    if moving_set.is_empty() || moving_set.len() == len {
        return false;
    }

    let clamped_slot = target_slot.min(len);
    let removed_before = moving_set.iter().filter(|&&i| i < clamped_slot).count();
    let insert_at = clamped_slot - removed_before;

    let mut order_check = Vec::with_capacity(len);
    let mut rem_idx = Vec::with_capacity(len - moving_set.len());
    let mut mov_idx = Vec::with_capacity(moving_set.len());
    for i in 0..len {
        if moving_set.contains(&i) {
            mov_idx.push(i);
        } else {
            rem_idx.push(i);
        }
    }
    order_check.extend_from_slice(&rem_idx[..insert_at]);
    order_check.extend_from_slice(&mov_idx);
    order_check.extend_from_slice(&rem_idx[insert_at..]);

    if order_check.iter().enumerate().all(|(pos, &orig)| pos == orig) {
        return false;
    }

    let mut moving = Vec::with_capacity(moving_set.len());
    let mut remaining = Vec::with_capacity(len - moving_set.len());
    for (idx, item) in items.drain(..).enumerate() {
        if moving_set.contains(&idx) {
            moving.push(item);
        } else {
            remaining.push(item);
        }
    }

    let tail = remaining.split_off(insert_at);
    items.extend(remaining);
    items.extend(moving);
    items.extend(tail);
    true
}

/// 単一ページ削除後に選択アンカー位置を整合させる。
pub fn adjust_anchor_after_remove(anchor: Option<usize>, removed_index: usize) -> Option<usize> {
    anchor.and_then(|last| {
        if last == removed_index {
            None
        } else if last > removed_index {
            Some(last - 1)
        } else {
            Some(last)
        }
    })
}

/// コンテキストメニュー等のポップアップ左上がビューポート内に収まるようクランプする。
pub fn clamp_menu_origin(
    pos_x: f32,
    pos_y: f32,
    menu_w: f32,
    menu_h: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> (f32, f32) {
    let margin = 8.0;
    let max_x = (viewport_w - menu_w - margin).max(margin);
    let max_y = (viewport_h - menu_h - margin).max(margin);
    (pos_x.clamp(margin, max_x), pos_y.clamp(margin, max_y))
}

/// 指定スロット（未指定または範囲外なら末尾）へページ列を挿入する。
pub fn insert_pages_at<T>(pages: &mut Vec<T>, slot: Option<usize>, incoming: Vec<T>) {
    if incoming.is_empty() {
        return;
    }
    let idx = slot.unwrap_or(pages.len()).min(pages.len());
    pages.splice(idx..idx, incoming);
}

/// `split_after_ids` で指定されたページ直後の境界でページ列を連続チャンクへ分割する。
pub fn partition_pages_by_split_ids(
    pages: &[EditablePage],
    split_after_ids: &HashSet<u64>,
) -> Vec<Vec<PageSpec>> {
    if pages.is_empty() {
        return Vec::new();
    }
    let mut groups = Vec::new();
    let mut current = Vec::new();
    let last_idx = pages.len() - 1;
    for (idx, page) in pages.iter().enumerate() {
        current.push(page.to_spec());
        if idx < last_idx && split_after_ids.contains(&page.id) {
            groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

/// 分割書き出し用の連番ファイルパスを生成する（例: `doc_part01.pdf`）。
pub fn build_split_output_path(
    dir: &Path,
    base_stem: &str,
    part_index: usize,
    total_parts: usize,
) -> PathBuf {
    let width = total_parts.max(10).to_string().len();
    let sanitized: String = base_stem
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    let trimmed = sanitized.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let stem = if trimmed.is_empty() {
        "document"
    } else {
        trimmed
    };
    dir.join(format!("{stem}_part{:0width$}.pdf", part_index + 1, width = width))
}

/// 小文字化済みページテキストキャッシュからクエリに一致するページインデックスを返す。
pub fn find_matching_page_indices(
    pages: &[EditablePage],
    normalized_text_cache: &HashMap<(PathBuf, usize), String>,
    query: &str,
) -> Vec<usize> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    pages
        .iter()
        .enumerate()
        .filter_map(|(idx, page)| {
            let key = (page.source_path.clone(), page.original_index);
            normalized_text_cache
                .get(&key)
                .is_some_and(|text| text.contains(&needle))
                .then_some(idx)
        })
        .collect()
}

/// コマンドパレット候補を空白区切りAND・大文字小文字無視で絞り込み、一致するインデックス一覧を返す。
pub fn filter_command_indices(entries: &[(&str, &str)], query: &str) -> Vec<usize> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    if tokens.is_empty() {
        return (0..entries.len()).collect();
    }
    entries
        .iter()
        .enumerate()
        .filter_map(|(idx, (label, keywords))| {
            let label_lc = label.to_lowercase();
            let kw_lc = keywords.to_lowercase();
            tokens
                .iter()
                .all(|tok| label_lc.contains(tok) || kw_lc.contains(tok))
                .then_some(idx)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_thumb(w: u32, h: u32) -> RawThumbnail {
        RawThumbnail {
            width: w,
            height: h,
            bgra: vec![255u8; (w * h * 4) as usize],
        }
    }

    fn dummy_page(id: u64, rotation: i32, is_selected: bool) -> EditablePage {
        let mut page = EditablePage::new(id, PathBuf::from("a.pdf"), 0, None, dummy_thumb(2, 2));
        page.rotation = rotation;
        page.is_selected = is_selected;
        page
    }

    #[test]
    fn reorder_items_handles_multi_select_forward_backward_and_noop() {
        // 非連続複数選択を末尾へ移動
        let mut items = vec!["A", "B", "C", "D", "E"];
        assert!(reorder_items_by_indices(&mut items, &[1, 3], 5));
        assert_eq!(items, vec!["A", "C", "E", "B", "D"]);

        // 非連続複数選択を先頭へ移動
        let mut items = vec!["A", "B", "C", "D", "E"];
        assert!(reorder_items_by_indices(&mut items, &[2, 4], 0));
        assert_eq!(items, vec!["C", "E", "A", "B", "D"]);

        // 中間スロットへ移動
        let mut items = vec!["A", "B", "C", "D", "E"];
        assert!(reorder_items_by_indices(&mut items, &[1, 3], 2));
        assert_eq!(items, vec!["A", "B", "D", "C", "E"]);

        // 連続選択を元の位置周辺へドロップした場合は no-op (false)
        let mut items = vec!["A", "B", "C", "D"];
        assert!(!reorder_items_by_indices(&mut items, &[1, 2], 1));
        assert!(!reorder_items_by_indices(&mut items, &[1, 2], 2));
        assert!(!reorder_items_by_indices(&mut items, &[1, 2], 3));
        assert_eq!(items, vec!["A", "B", "C", "D"]);

        // 単一ドラッグ
        let mut items = vec!["A", "B", "C"];
        assert!(reorder_items_by_indices(&mut items, &[0], 3));
        assert_eq!(items, vec!["B", "C", "A"]);
    }

    #[test]
    fn resync_after_overwrite_bakes_rotation_and_reindexes_sources() {
        let mut p1 = EditablePage::new(1, PathBuf::from("C:\\docs\\a.pdf"), 2, None, dummy_thumb(2, 4));
        p1.rotation = 90;
        let mut p2 = EditablePage::new(
            2,
            PathBuf::from("C:\\docs\\b.pdf"),
            0,
            Some("oldpw".into()),
            dummy_thumb(3, 5),
        );
        p2.rotation = 180;

        let mut pages = vec![p1, p2];
        let out = PathBuf::from("C:\\docs\\a.pdf");
        resync_pages_after_overwrite(&mut pages, &out, Some("newpw".into()));

        assert_eq!(pages[0].rotation, 0);
        assert_eq!(pages[0].original_index, 0);
        assert_eq!(pages[0].source_path, out);
        assert_eq!(pages[0].source_file_name, "a.pdf");
        assert_eq!(pages[0].source_password.as_deref(), Some("newpw"));
        // 2x4 が 90 度焼き込みされて 4x2 になる
        assert_eq!(pages[0].raw_thumbnail.width, 4);
        assert_eq!(pages[0].raw_thumbnail.height, 2);

        assert_eq!(pages[1].rotation, 0);
        assert_eq!(pages[1].original_index, 1);
        assert_eq!(pages[1].source_path, out);
        assert_eq!(pages[1].source_password.as_deref(), Some("newpw"));
        assert_eq!(pages[1].raw_thumbnail.width, 3);
        assert_eq!(pages[1].raw_thumbnail.height, 5);
    }

    #[test]
    fn revision_history_tracks_dirty_state_and_enforces_limit() {
        let mut history = RevisionHistory::default();
        history.reset_clean();
        assert!(!history.is_dirty());

        let mut pages = vec![EditablePage::new(
            1,
            PathBuf::from("a.pdf"),
            0,
            None,
            dummy_thumb(2, 2),
        )];

        // 編集1 -> dirty
        history.push_before_edit(&pages);
        pages[0].rotation = 90;
        assert!(history.is_dirty());

        // Undo で初期状態へ戻る -> clean
        pages = history.undo(&pages).unwrap();
        assert_eq!(pages[0].rotation, 0);
        assert!(!history.is_dirty());

        // Redo -> dirty -> Save -> clean
        pages = history.redo(&pages).unwrap();
        assert!(history.is_dirty());
        history.mark_saved();
        assert!(!history.is_dirty());

        // 保存後にさらに編集 -> dirty -> Undo で保存状態へ戻る -> clean
        history.push_before_edit(&pages);
        pages[0].rotation = 180;
        assert!(history.is_dirty());
        pages = history.undo(&pages).unwrap();
        assert_eq!(pages[0].rotation, 90);
        assert!(!history.is_dirty());

        // 保存状態よりさらに前へ戻すと dirty
        pages = history.undo(&pages).unwrap();
        assert_eq!(pages[0].rotation, 0);
        assert!(history.is_dirty());

        // 上限 50 ステップの検証
        for _ in 0..(MAX_UNDO_HISTORY + 15) {
            history.push_before_edit(&pages);
        }
        assert_eq!(history.undo_stack.len(), MAX_UNDO_HISTORY);
    }

    #[test]
    fn duplicate_and_reverse_pages_work_correctly() {
        let mut pages = vec![
            EditablePage::new(1, PathBuf::from("a.pdf"), 0, None, dummy_thumb(2, 2)),
            EditablePage::new(2, PathBuf::from("a.pdf"), 1, None, dummy_thumb(2, 2)),
            EditablePage::new(3, PathBuf::from("a.pdf"), 2, None, dummy_thumb(2, 2)),
        ];
        pages[0].is_selected = true;
        pages[2].is_selected = true;

        let mut next_id = 10;
        let dup_count = duplicate_selected_pages(&mut pages, &mut next_id);
        assert_eq!(dup_count, 2);
        let ids: Vec<u64> = pages.iter().map(|p| p.id).collect();
        assert_eq!(ids, vec![1, 10, 2, 3, 11]);
        // 複製されたページが選択状態
        assert!(pages[1].is_selected && pages[4].is_selected);
        assert!(!pages[0].is_selected && !pages[3].is_selected);

        // 2ページ選択中なので選択スロットのみ反転（10 と 11 が入れ替わる）
        assert!(reverse_pages_order(&mut pages));
        let ids_after_sel_rev: Vec<u64> = pages.iter().map(|p| p.id).collect();
        assert_eq!(ids_after_sel_rev, vec![1, 11, 2, 3, 10]);

        // 選択解除時は全ページ反転
        for p in &mut pages {
            p.is_selected = false;
        }
        assert!(reverse_pages_order(&mut pages));
        let ids_after_all_rev: Vec<u64> = pages.iter().map(|p| p.id).collect();
        assert_eq!(ids_after_all_rev, vec![10, 3, 2, 11, 1]);
    }

    #[test]
    fn preview_fit_relative_scale_grows_above_fit_on_large_screens() {
        // 大画面 (1800x1000) の縦長 A4 (595x842) で 120% が Fit より確実に大きいこと
        let (fit_w, fit_h) = compute_fit_display_size(595.0, 842.0, 1800.0, 1000.0);
        assert!((fit_h - 1000.0).abs() < 1.0);
        let (s100_w, s100_h) = compute_scaled_preview_size(595.0, 842.0, 1800.0, 1000.0, 1.0);
        assert!((s100_w - fit_w).abs() < 0.5);
        assert!((s100_h - fit_h).abs() < 0.5);

        let (s120_w, s120_h) = compute_scaled_preview_size(595.0, 842.0, 1800.0, 1000.0, 1.2);
        assert!(s120_w > fit_w * 1.19);
        assert!(s120_h > fit_h * 1.19);
    }

    #[test]
    fn grid_columns_and_vertical_navigation_behave_correctly() {
        // キャンバス幅 600px, card_w=122, gap=12, pad=12 -> avail=576 -> (576+12)/(122+12)=4.38 -> 4列
        assert_eq!(compute_grid_columns(600.0, 122.0, 12.0, 12.0), 4);
        // 狭幅 340px -> avail=316 -> (316+12)/134=2.44 -> 2列
        assert_eq!(compute_grid_columns(340.0, 122.0, 12.0, 12.0), 2);
        // 極小幅でも最低1列
        assert_eq!(compute_grid_columns(80.0, 122.0, 12.0, 12.0), 1);

        // 上下移動 (len=10, cols=4)
        assert_eq!(move_grid_index_vertical(None, 10, 4, 1), Some(0));
        assert_eq!(move_grid_index_vertical(None, 10, 4, -1), Some(9));
        assert_eq!(move_grid_index_vertical(Some(1), 10, 4, 1), Some(5));
        assert_eq!(move_grid_index_vertical(Some(5), 10, 4, 1), Some(9));
        assert_eq!(move_grid_index_vertical(Some(7), 10, 4, 1), Some(9)); // clamp
        assert_eq!(move_grid_index_vertical(Some(6), 10, 4, -1), Some(2));
        assert_eq!(move_grid_index_vertical(Some(2), 10, 4, -1), Some(0)); // clamp
        assert_eq!(move_grid_index_vertical(Some(0), 0, 4, 1), None);
    }

    #[test]
    fn adjust_anchor_after_remove_updates_index_correctly() {
        assert_eq!(adjust_anchor_after_remove(None, 0), None);
        assert_eq!(adjust_anchor_after_remove(Some(2), 2), None);
        assert_eq!(adjust_anchor_after_remove(Some(2), 0), Some(1));
        assert_eq!(adjust_anchor_after_remove(Some(2), 3), Some(2));
    }

    #[test]
    fn revision_history_preserves_undo_and_redo_action_labels() {
        let mut history = RevisionHistory::default();
        history.reset_clean();
        let mut pages = vec![dummy_page(1, 0, false)];

        assert_eq!(history.next_undo_label(), None);
        assert_eq!(history.next_redo_label(), None);

        history.push_before_edit_labeled(&pages, Some("Rotate right".to_string()));
        pages[0].rotation = 90;
        assert_eq!(history.next_undo_label(), Some("Rotate right"));
        assert_eq!(history.next_redo_label(), None);

        pages = history.undo(&pages).expect("undo should restore page");
        assert_eq!(pages[0].rotation, 0);
        assert_eq!(history.next_undo_label(), None);
        assert_eq!(history.next_redo_label(), Some("Rotate right"));

        pages = history.redo(&pages).expect("redo should reapply page");
        assert_eq!(pages[0].rotation, 90);
        assert_eq!(history.next_undo_label(), Some("Rotate right"));
        assert_eq!(history.next_redo_label(), None);
    }

    #[test]
    fn clamp_menu_origin_keeps_popup_inside_viewport() {
        assert_eq!(clamp_menu_origin(120.0, 150.0, 200.0, 260.0, 1280.0, 800.0), (120.0, 150.0));
        assert_eq!(clamp_menu_origin(1250.0, 760.0, 200.0, 260.0, 1280.0, 800.0), (1072.0, 532.0));
        assert_eq!(clamp_menu_origin(-10.0, 2.0, 200.0, 260.0, 1280.0, 800.0), (8.0, 8.0));
        assert_eq!(clamp_menu_origin(100.0, 100.0, 300.0, 400.0, 200.0, 200.0), (8.0, 8.0));
    }

    #[test]
    fn insert_pages_at_handles_middle_end_and_out_of_bounds() {
        let mut items = vec![1, 2, 3];
        insert_pages_at(&mut items, Some(1), vec![10, 11]);
        assert_eq!(items, vec![1, 10, 11, 2, 3]);

        insert_pages_at(&mut items, None, vec![99]);
        assert_eq!(items, vec![1, 10, 11, 2, 3, 99]);

        insert_pages_at(&mut items, Some(999), vec![100]);
        assert_eq!(items, vec![1, 10, 11, 2, 3, 99, 100]);
    }

    #[test]
    fn partition_pages_by_split_ids_splits_contiguously_and_ignores_trailing() {
        let pages = vec![
            dummy_page(10, 0, false),
            dummy_page(20, 0, false),
            dummy_page(30, 0, false),
            dummy_page(40, 0, false),
        ];
        let splits = HashSet::from([10u64, 30u64, 40u64, 999u64]);
        let groups = partition_pages_by_split_ids(&pages, &splits);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].len(), 1);
        assert_eq!(groups[1].len(), 2);
        assert_eq!(groups[2].len(), 1);
    }

    #[test]
    fn build_split_output_path_pads_digits_cleanly() {
        let dir = Path::new("C:\\out");
        assert_eq!(
            build_split_output_path(dir, "report", 0, 3),
            dir.join("report_part01.pdf")
        );
        assert_eq!(
            build_split_output_path(dir, "", 9, 120),
            dir.join("document_part010.pdf")
        );
        assert_eq!(
            build_split_output_path(dir, "../a:b*", 0, 2),
            dir.join("_a_b__part01.pdf")
        );
    }

    #[test]
    fn find_matching_page_indices_matches_case_insensitively_and_ignores_blank_query() {
        let pages = vec![
            EditablePage::new(1, PathBuf::from("a.pdf"), 0, None, dummy_thumb(2, 2)),
            EditablePage::new(2, PathBuf::from("a.pdf"), 1, None, dummy_thumb(2, 2)),
            EditablePage::new(3, PathBuf::from("a.pdf"), 2, None, dummy_thumb(2, 2)),
        ];
        let mut cache = HashMap::new();
        cache.insert((PathBuf::from("a.pdf"), 0), "Invoice Total: 1000".to_lowercase());
        cache.insert((PathBuf::from("a.pdf"), 1), "請求書 合計金額".to_lowercase());
        cache.insert((PathBuf::from("a.pdf"), 2), "Appendix INVOICE".to_lowercase());

        assert!(find_matching_page_indices(&pages, &cache, "   ").is_empty());
        assert_eq!(find_matching_page_indices(&pages, &cache, "INVOICE"), vec![0, 2]);
        assert_eq!(find_matching_page_indices(&pages, &cache, "請求書"), vec![1]);
        assert!(find_matching_page_indices(&pages, &cache, "missing").is_empty());
    }

    #[test]
    fn filter_command_indices_supports_multi_token_and_case_insensitive_search() {
        let entries = [
            ("保存", "save ctrl+s"),
            ("右回転", "rotate right r"),
            ("左回転", "rotate left l"),
            ("分割書き出し (2)", "split export"),
        ];
        assert_eq!(filter_command_indices(&entries, ""), vec![0, 1, 2, 3]);
        assert_eq!(filter_command_indices(&entries, "  ROTATE  right "), vec![1]);
        assert_eq!(filter_command_indices(&entries, "回転"), vec![1, 2]);
        assert_eq!(filter_command_indices(&entries, "ctrl+s"), vec![0]);
        assert!(filter_command_indices(&entries, "rotate split").is_empty());
    }
}
