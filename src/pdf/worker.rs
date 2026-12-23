use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use async_channel::{Receiver, Sender};

use crate::model::{ExtractedPageText, PageSpec, RawThumbnail};
use crate::pdf::document::{self, ProgressPhase, ThumbnailLoadOutcome};
use crate::pdf::error::WorkerError;
use crate::pdf::runtime::init_pdfium;
use crate::recent::normalize_path_key;

pub const PREVIEW_CACHE_MAX_ENTRIES: usize = 8;
pub const PREVIEW_CACHE_MAX_BYTES: usize = 64 * 1024 * 1024;
const SOURCE_BYTES_CACHE_MAX_ENTRIES: usize = 4;
const SOURCE_BYTES_CACHE_MAX_BYTES: usize = 48 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PreviewCacheKey {
    pub path_key: String,
    pub original_index: usize,
    pub max_dim: i32,
}

impl PreviewCacheKey {
    pub fn from_spec(spec: &PageSpec, max_dim: i32) -> Self {
        Self {
            path_key: normalize_path_key(&spec.source_path),
            original_index: spec.original_index,
            max_dim,
        }
    }
}

/// プレビュー高解像度画像のメモリ上限付き LRU キャッシュ。
pub struct PreviewLruCache {
    max_entries: usize,
    max_bytes: usize,
    total_bytes: usize,
    entries: VecDeque<(PreviewCacheKey, RawThumbnail)>,
}

impl PreviewLruCache {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes,
            total_bytes: 0,
            entries: VecDeque::new(),
        }
    }

    pub fn contains(&self, key: &PreviewCacheKey) -> bool {
        self.entries.iter().any(|(k, _)| k == key)
    }

    pub fn get(&mut self, key: &PreviewCacheKey) -> Option<RawThumbnail> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(pos)?;
        let cloned = entry.1.clone();
        self.entries.push_back(entry);
        Some(cloned)
    }

    pub fn insert(&mut self, key: PreviewCacheKey, thumb: RawThumbnail) {
        let size = thumb.bgra.len();
        if size > self.max_bytes {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key)
            && let Some((_, old)) = self.entries.remove(pos)
        {
            self.total_bytes = self.total_bytes.saturating_sub(old.bgra.len());
        }
        while (self.entries.len() >= self.max_entries
            || self.total_bytes + size > self.max_bytes)
            && let Some((_, evicted)) = self.entries.pop_front()
        {
            self.total_bytes = self.total_bytes.saturating_sub(evicted.bgra.len());
        }
        self.total_bytes += size;
        self.entries.push_back((key, thumb));
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }
}

struct SourceBytesCache {
    max_entries: usize,
    max_bytes: usize,
    total_bytes: usize,
    entries: VecDeque<(String, Arc<Vec<u8>>)>,
}

impl SourceBytesCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes,
            total_bytes: 0,
            entries: VecDeque::new(),
        }
    }

    fn get_or_load(&mut self, path: &Path) -> Result<Arc<Vec<u8>>, WorkerError> {
        let key = normalize_path_key(path);
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key) {
            let entry = self.entries.remove(pos).unwrap();
            let bytes = Arc::clone(&entry.1);
            self.entries.push_back(entry);
            return Ok(bytes);
        }
        let raw = fs::read(path).map_err(|e| WorkerError::ReadPdfPath {
            path: path.display().to_string(),
            detail: e.to_string(),
        })?;
        let arc = Arc::new(raw);
        let size = arc.len();
        if size <= self.max_bytes {
            while (self.entries.len() >= self.max_entries
                || self.total_bytes + size > self.max_bytes)
                && let Some((_, evicted)) = self.entries.pop_front()
            {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.len());
            }
            self.total_bytes += size;
            self.entries.push_back((key, Arc::clone(&arc)));
        }
        Ok(arc)
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }
}

struct WorkerCaches {
    preview: PreviewLruCache,
    sources: SourceBytesCache,
}

impl WorkerCaches {
    fn new() -> Self {
        Self {
            preview: PreviewLruCache::new(PREVIEW_CACHE_MAX_ENTRIES, PREVIEW_CACHE_MAX_BYTES),
            sources: SourceBytesCache::new(
                SOURCE_BYTES_CACHE_MAX_ENTRIES,
                SOURCE_BYTES_CACHE_MAX_BYTES,
            ),
        }
    }

    fn clear_all(&mut self) {
        self.preview.clear();
        self.sources.clear();
    }
}

#[derive(Debug, Clone)]
pub enum PasswordResponse {
    Entered(String),
    Skip,
    CancelAll,
}

#[derive(Debug)]
pub enum WorkerCommand {
    LoadThumbnails {
        job_id: u64,
        paths: Vec<PathBuf>,
        replace: bool,
        insert_at: Option<usize>,
        cancel: Arc<AtomicBool>,
        password_rx: Receiver<PasswordResponse>,
    },
    SavePages {
        job_id: u64,
        pages: Vec<PageSpec>,
        output_path: PathBuf,
        output_password: Option<String>,
        is_decrypted_save: bool,
        is_export_selected: bool,
        overwrote_source: bool,
        cancel: Arc<AtomicBool>,
    },
    SaveSplitPdfs {
        job_id: u64,
        groups: Vec<(PathBuf, Vec<PageSpec>)>,
        cancel: Arc<AtomicBool>,
    },
    ExtractTextPreview {
        job_id: u64,
        pages: Vec<PageSpec>,
        cancel: Arc<AtomicBool>,
    },
    IndexSearchText {
        index_id: u64,
        pages: Vec<PageSpec>,
        cancel: Arc<AtomicBool>,
    },
    SaveTextContent {
        job_id: u64,
        text: String,
        output_path: PathBuf,
        cancel: Arc<AtomicBool>,
    },
    ExtractImages {
        job_id: u64,
        pages: Vec<PageSpec>,
        output_dir: PathBuf,
        cancel: Arc<AtomicBool>,
    },
    RenderPreview {
        preview_id: u64,
        page_id: u64,
        spec: PageSpec,
        max_dim: i32,
        cancel: Arc<AtomicBool>,
    },
    PrefetchPreview {
        spec: PageSpec,
        max_dim: i32,
        cancel: Arc<AtomicBool>,
    },
    ClearPreviewCache,
}

#[derive(Debug)]
pub struct LoadedFileResult {
    pub path: PathBuf,
    pub password: Option<String>,
    pub thumbnails: Vec<RawThumbnail>,
}

#[derive(Debug)]
pub enum WorkerEvent {
    BusyLoadingFile {
        job_id: u64,
        file_name: String,
    },
    Progress {
        job_id: u64,
        phase: ProgressPhase,
        current: usize,
        total: usize,
    },
    RequestPassword {
        job_id: u64,
        file_name: String,
        is_retry: bool,
        can_skip: bool,
    },
    LoadedFiles {
        job_id: u64,
        replace: bool,
        insert_at: Option<usize>,
        files: Vec<LoadedFileResult>,
        skipped_password_count: usize,
    },
    SavedPdf {
        job_id: u64,
        output_path: PathBuf,
        is_decrypted_save: bool,
        is_export_selected: bool,
        overwrote_source: bool,
        saved_password: Option<String>,
    },
    SavedSplitPdfs {
        job_id: u64,
        output_dir: PathBuf,
        saved_count: usize,
    },
    ExtractedTextPreview {
        job_id: u64,
        pages: Vec<ExtractedPageText>,
    },
    SavedTextFile {
        job_id: u64,
        output_path: PathBuf,
    },
    ExtractedImages {
        job_id: u64,
        count: usize,
        output_dir: PathBuf,
    },
    Cancelled {
        job_id: u64,
    },
    Error {
        job_id: u64,
        error: WorkerError,
    },
    RenderedPreview {
        preview_id: u64,
        page_id: u64,
        thumbnail: RawThumbnail,
    },
    PreviewError {
        preview_id: u64,
        error: WorkerError,
    },
    IndexedSearchText {
        index_id: u64,
        entries: Vec<((PathBuf, usize), String)>,
    },
    SearchIndexError {
        index_id: u64,
        error: WorkerError,
    },
}

pub struct PdfWorker {
    cmd_tx: Sender<WorkerCommand>,
    pub event_rx: Receiver<WorkerEvent>,
}

impl PdfWorker {
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = async_channel::unbounded::<WorkerCommand>();
        let (event_tx, event_rx) = async_channel::unbounded::<WorkerEvent>();

        thread::Builder::new()
            .name("pdf-worker".into())
            .spawn(move || {
                let mut pdfium_opt = None;
                let mut caches = WorkerCaches::new();

                while let Ok(cmd) = cmd_rx.recv_blocking() {
                    if matches!(cmd, WorkerCommand::ClearPreviewCache) {
                        caches.clear_all();
                        continue;
                    }

                    // プリフェッチは後続の対話コマンドが溜まっている場合はスキップして応答性を優先する
                    if matches!(cmd, WorkerCommand::PrefetchPreview { .. }) && !cmd_rx.is_empty() {
                        continue;
                    }

                    if pdfium_opt.is_none() {
                        match init_pdfium() {
                            Ok(p) => pdfium_opt = Some(p),
                            Err(error) => {
                                match cmd {
                                    WorkerCommand::RenderPreview { preview_id, .. } => {
                                        let _ = event_tx.send_blocking(WorkerEvent::PreviewError {
                                            preview_id,
                                            error,
                                        });
                                    }
                                    WorkerCommand::IndexSearchText { index_id, .. } => {
                                        let _ = event_tx.send_blocking(
                                            WorkerEvent::SearchIndexError { index_id, error },
                                        );
                                    }
                                    WorkerCommand::PrefetchPreview { .. }
                                    | WorkerCommand::ClearPreviewCache => {}
                                    _ => {
                                        let job_id = command_job_id(&cmd);
                                        let _ = event_tx.send_blocking(WorkerEvent::Error {
                                            job_id,
                                            error,
                                        });
                                    }
                                }
                                continue;
                            }
                        }
                    }

                    let pdfium = pdfium_opt.as_ref().unwrap();
                    handle_command(pdfium, cmd, &event_tx, &mut caches);
                }
            })
            .expect("failed to spawn pdf-worker");

        Self { cmd_tx, event_rx }
    }

    pub fn send(&self, cmd: WorkerCommand) {
        let _ = self.cmd_tx.send_blocking(cmd);
    }
}

fn command_job_id(cmd: &WorkerCommand) -> u64 {
    match cmd {
        WorkerCommand::LoadThumbnails { job_id, .. }
        | WorkerCommand::SavePages { job_id, .. }
        | WorkerCommand::SaveSplitPdfs { job_id, .. }
        | WorkerCommand::ExtractTextPreview { job_id, .. }
        | WorkerCommand::SaveTextContent { job_id, .. }
        | WorkerCommand::ExtractImages { job_id, .. } => *job_id,
        WorkerCommand::RenderPreview { preview_id, .. } => *preview_id,
        WorkerCommand::IndexSearchText { index_id, .. } => *index_id,
        WorkerCommand::PrefetchPreview { .. } | WorkerCommand::ClearPreviewCache => 0,
    }
}

fn handle_command(
    pdfium: &pdfium_render::prelude::Pdfium,
    cmd: WorkerCommand,
    event_tx: &Sender<WorkerEvent>,
    caches: &mut WorkerCaches,
) {
    match cmd {
        WorkerCommand::LoadThumbnails {
            job_id,
            paths,
            replace,
            insert_at,
            cancel,
            password_rx,
        } => {
            let mut results = Vec::new();
            let mut skipped_password_count = 0usize;
            let total_files = paths.len();

            for path in paths {
                if cancel.load(Ordering::Relaxed) {
                    let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                    return;
                }

                let file_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("PDF")
                    .to_string();
                let _ = event_tx.send_blocking(WorkerEvent::BusyLoadingFile {
                    job_id,
                    file_name: file_name.clone(),
                });

                let mut password: Option<String> = None;
                let mut is_retry = false;

                loop {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                        return;
                    }

                    let mut on_progress = |phase: ProgressPhase, current: usize, total: usize| {
                        let _ = event_tx.send_blocking(WorkerEvent::Progress {
                            job_id,
                            phase,
                            current,
                            total,
                        });
                    };

                    match document::load_thumbnails(
                        pdfium,
                        &path,
                        password.as_deref(),
                        &cancel,
                        Some(&mut on_progress),
                    ) {
                        Ok(ThumbnailLoadOutcome::Success(thumbnails)) => {
                            results.push(LoadedFileResult {
                                path,
                                password,
                                thumbnails,
                            });
                            break;
                        }
                        Ok(ThumbnailLoadOutcome::PasswordRequired) => {
                            let _ = event_tx.send_blocking(WorkerEvent::RequestPassword {
                                job_id,
                                file_name: file_name.clone(),
                                is_retry,
                                can_skip: total_files > 1,
                            });
                            match password_rx.recv_blocking() {
                                Ok(PasswordResponse::Entered(entered)) => {
                                    password = Some(entered);
                                    is_retry = true;
                                }
                                Ok(PasswordResponse::Skip) => {
                                    skipped_password_count += 1;
                                    break;
                                }
                                Ok(PasswordResponse::CancelAll) | Err(_) => {
                                    let _ = event_tx
                                        .send_blocking(WorkerEvent::Cancelled { job_id });
                                    return;
                                }
                            }
                        }
                        Err(error) => {
                            if cancel.load(Ordering::Relaxed)
                                || matches!(error, WorkerError::Cancelled)
                            {
                                let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                            } else {
                                let _ = event_tx.send_blocking(WorkerEvent::Error {
                                    job_id,
                                    error,
                                });
                            }
                            return;
                        }
                    }
                }
            }

            if results.is_empty() && skipped_password_count > 0 {
                let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                return;
            }

            let _ = event_tx.send_blocking(WorkerEvent::LoadedFiles {
                job_id,
                replace,
                insert_at,
                files: results,
                skipped_password_count,
            });
        }
        WorkerCommand::SavePages {
            job_id,
            pages,
            output_path,
            output_password,
            is_decrypted_save,
            is_export_selected,
            overwrote_source,
            cancel,
        } => {
            let mut on_progress = |phase: ProgressPhase, current: usize, total: usize| {
                let _ = event_tx.send_blocking(WorkerEvent::Progress {
                    job_id,
                    phase,
                    current,
                    total,
                });
            };
            match document::save_pages(
                pdfium,
                &pages,
                &output_path,
                output_password.as_deref(),
                &cancel,
                Some(&mut on_progress),
            ) {
                Ok(()) => {
                    let saved_password = output_password.filter(|p| !p.is_empty());
                    let _ = event_tx.send_blocking(WorkerEvent::SavedPdf {
                        job_id,
                        output_path,
                        is_decrypted_save,
                        is_export_selected,
                        overwrote_source,
                        saved_password,
                    });
                }
                Err(error) => {
                    if cancel.load(Ordering::Relaxed) || matches!(error, WorkerError::Cancelled) {
                        let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                    } else {
                        let _ = event_tx.send_blocking(WorkerEvent::Error { job_id, error });
                    }
                }
            }
        }
        WorkerCommand::SaveSplitPdfs {
            job_id,
            groups,
            cancel,
        } => {
            let total_groups = groups.len();
            let output_dir = groups
                .first()
                .and_then(|(p, _)| p.parent())
                .map(Path::to_path_buf)
                .unwrap_or_default();
            let mut saved_count = 0usize;
            for (idx, (output_path, pages)) in groups.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                    return;
                }
                let _ = event_tx.send_blocking(WorkerEvent::Progress {
                    job_id,
                    phase: ProgressPhase::BuildingPdf,
                    current: idx + 1,
                    total: total_groups,
                });
                match document::save_pages(
                    pdfium,
                    &pages,
                    &output_path,
                    None,
                    &cancel,
                    None,
                ) {
                    Ok(()) => {
                        saved_count += 1;
                    }
                    Err(error) => {
                        if cancel.load(Ordering::Relaxed)
                            || matches!(error, WorkerError::Cancelled)
                        {
                            let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                        } else {
                            let _ = event_tx.send_blocking(WorkerEvent::Error { job_id, error });
                        }
                        return;
                    }
                }
            }
            let _ = event_tx.send_blocking(WorkerEvent::SavedSplitPdfs {
                job_id,
                output_dir,
                saved_count,
            });
        }
        WorkerCommand::ExtractTextPreview {
            job_id,
            pages,
            cancel,
        } => {
            let mut on_progress = |phase: ProgressPhase, current: usize, total: usize| {
                let _ = event_tx.send_blocking(WorkerEvent::Progress {
                    job_id,
                    phase,
                    current,
                    total,
                });
            };
            match document::extract_text_pages(pdfium, &pages, &cancel, Some(&mut on_progress)) {
                Ok(extracted) => {
                    let _ = event_tx.send_blocking(WorkerEvent::ExtractedTextPreview {
                        job_id,
                        pages: extracted,
                    });
                }
                Err(error) => {
                    if cancel.load(Ordering::Relaxed) || matches!(error, WorkerError::Cancelled) {
                        let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                    } else {
                        let _ = event_tx.send_blocking(WorkerEvent::Error { job_id, error });
                    }
                }
            }
        }
        WorkerCommand::IndexSearchText {
            index_id,
            pages,
            cancel,
        } => {
            if pages.is_empty() || cancel.load(Ordering::Relaxed) {
                return;
            }
            match document::extract_text_pages(pdfium, &pages, &cancel, None) {
                Ok(extracted) => {
                    let entries = pages
                        .into_iter()
                        .zip(extracted)
                        .map(|(spec, item)| {
                            ((spec.source_path, spec.original_index), item.text)
                        })
                        .collect();
                    let _ = event_tx.send_blocking(WorkerEvent::IndexedSearchText {
                        index_id,
                        entries,
                    });
                }
                Err(WorkerError::NoTextFound) => {
                    let entries = pages
                        .into_iter()
                        .map(|spec| ((spec.source_path, spec.original_index), String::new()))
                        .collect();
                    let _ = event_tx.send_blocking(WorkerEvent::IndexedSearchText {
                        index_id,
                        entries,
                    });
                }
                Err(error) => {
                    if !cancel.load(Ordering::Relaxed) && !matches!(error, WorkerError::Cancelled) {
                        let _ = event_tx.send_blocking(WorkerEvent::SearchIndexError {
                            index_id,
                            error,
                        });
                    }
                }
            }
        }
        WorkerCommand::SaveTextContent {
            job_id,
            text,
            output_path,
            cancel,
        } => {
            if cancel.load(Ordering::Relaxed) {
                let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                return;
            }
            match document::save_text_with_bom(&output_path, &text) {
                Ok(()) => {
                    let _ = event_tx.send_blocking(WorkerEvent::SavedTextFile {
                        job_id,
                        output_path,
                    });
                }
                Err(error) => {
                    let _ = event_tx.send_blocking(WorkerEvent::Error { job_id, error });
                }
            }
        }
        WorkerCommand::ExtractImages {
            job_id,
            pages,
            output_dir,
            cancel,
        } => {
            let mut on_progress = |phase: ProgressPhase, current: usize, total: usize| {
                let _ = event_tx.send_blocking(WorkerEvent::Progress {
                    job_id,
                    phase,
                    current,
                    total,
                });
            };
            match document::extract_images(
                pdfium,
                &pages,
                &output_dir,
                &cancel,
                Some(&mut on_progress),
            ) {
                Ok(count) => {
                    let _ = event_tx.send_blocking(WorkerEvent::ExtractedImages {
                        job_id,
                        count,
                        output_dir,
                    });
                }
                Err(error) => {
                    if cancel.load(Ordering::Relaxed) || matches!(error, WorkerError::Cancelled) {
                        let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                    } else {
                        let _ = event_tx.send_blocking(WorkerEvent::Error { job_id, error });
                    }
                }
            }
        }
        WorkerCommand::RenderPreview {
            preview_id,
            page_id,
            spec,
            max_dim,
            cancel,
        } => {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let cache_key = PreviewCacheKey::from_spec(&spec, max_dim);
            if let Some(cached) = caches.preview.get(&cache_key) {
                let _ = event_tx.send_blocking(WorkerEvent::RenderedPreview {
                    preview_id,
                    page_id,
                    thumbnail: cached,
                });
                return;
            }

            let rendered = caches.sources.get_or_load(&spec.source_path).and_then(|bytes| {
                document::render_page_preview_from_bytes(pdfium, &bytes, &spec, max_dim, &cancel)
            });

            match rendered {
                Ok(thumbnail) => {
                    caches.preview.insert(cache_key, thumbnail.clone());
                    let _ = event_tx.send_blocking(WorkerEvent::RenderedPreview {
                        preview_id,
                        page_id,
                        thumbnail,
                    });
                }
                Err(error) => {
                    if !cancel.load(Ordering::Relaxed) && !matches!(error, WorkerError::Cancelled) {
                        let _ = event_tx.send_blocking(WorkerEvent::PreviewError {
                            preview_id,
                            error,
                        });
                    }
                }
            }
        }
        WorkerCommand::PrefetchPreview {
            spec,
            max_dim,
            cancel,
        } => {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let cache_key = PreviewCacheKey::from_spec(&spec, max_dim);
            if caches.preview.contains(&cache_key) {
                return;
            }
            if let Ok(bytes) = caches.sources.get_or_load(&spec.source_path)
                && let Ok(thumbnail) =
                    document::render_page_preview_from_bytes(pdfium, &bytes, &spec, max_dim, &cancel)
            {
                caches.preview.insert(cache_key, thumbnail);
            }
        }
        WorkerCommand::ClearPreviewCache => {
            caches.clear_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_thumb(bytes_len: usize, fill: u8) -> RawThumbnail {
        RawThumbnail {
            width: 1,
            height: (bytes_len / 4).max(1) as u32,
            bgra: vec![fill; bytes_len],
        }
    }

    fn key(path: &str, idx: usize) -> PreviewCacheKey {
        PreviewCacheKey {
            path_key: path.to_string(),
            original_index: idx,
            max_dim: 1800,
        }
    }

    #[test]
    fn preview_lru_cache_evicts_by_count_and_bytes_and_clears() {
        // 最大 3 件・最大 24 バイト（1 件 8 バイト）
        let mut cache = PreviewLruCache::new(3, 24);
        cache.insert(key("a.pdf", 0), fake_thumb(8, 1));
        cache.insert(key("a.pdf", 1), fake_thumb(8, 2));
        cache.insert(key("a.pdf", 2), fake_thumb(8, 3));
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.total_bytes(), 24);

        // page 0 を参照して MRU へ昇格 -> 次に落ちるのは page 1
        assert_eq!(cache.get(&key("a.pdf", 0)).unwrap().bgra[0], 1);
        cache.insert(key("a.pdf", 3), fake_thumb(8, 4));
        assert_eq!(cache.len(), 3);
        assert!(cache.contains(&key("a.pdf", 0)));
        assert!(!cache.contains(&key("a.pdf", 1)));
        assert!(cache.contains(&key("a.pdf", 2)));
        assert!(cache.contains(&key("a.pdf", 3)));

        // バイト上限によるエビクション（16 バイト投入 -> 既存 2 件が落ちて 1 件＋新規 1 件＝24 バイト以内）
        cache.insert(key("b.pdf", 0), fake_thumb(16, 9));
        assert!(cache.total_bytes() <= 24);
        assert!(cache.contains(&key("b.pdf", 0)));
        assert!(cache.contains(&key("a.pdf", 3)));
        assert!(!cache.contains(&key("a.pdf", 0)));

        // 単体で上限超過の画像はキャッシュしない
        cache.insert(key("huge.pdf", 0), fake_thumb(32, 7));
        assert!(!cache.contains(&key("huge.pdf", 0)));

        // ワークスペース切替時の全クリア
        cache.clear();
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.total_bytes(), 0);
    }
}
