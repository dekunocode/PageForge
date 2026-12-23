use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lopdf::Document as LopdfDocument;
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::encryption::{EncryptionState, EncryptionVersion, Permissions};
use pdfium_render::prelude::*;
use rand::RngCore;

use crate::model::{ExtractedPageText, PageSpec, RawThumbnail, normalize_rotation};
use crate::pdf::error::WorkerError;
use crate::safe_io::{self, SafeIoError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressPhase {
    LoadingPages,
    BuildingPdf,
    EncryptingPdf,
    ExtractingText,
    ExtractingImages,
}

struct ProgressThrottle<'a> {
    cb: Option<&'a mut dyn FnMut(ProgressPhase, usize, usize)>,
    last_emit: Instant,
}

impl<'a> ProgressThrottle<'a> {
    fn new(cb: Option<&'a mut dyn FnMut(ProgressPhase, usize, usize)>) -> Self {
        Self {
            cb,
            last_emit: Instant::now() - Duration::from_secs(1),
        }
    }

    fn emit(&mut self, phase: ProgressPhase, current: usize, total: usize, force: bool) {
        let Some(cb) = self.cb.as_deref_mut() else {
            return;
        };
        let now = Instant::now();
        if force
            || current <= 1
            || (total > 0 && current >= total)
            || now.duration_since(self.last_emit) >= Duration::from_millis(75)
        {
            self.last_emit = now;
            cb(phase, current, total);
        }
    }
}

/// 既存ファイルと衝突しない出力パスを生成する（衝突時は `stem (2).ext`, `stem (3).ext` ...）。
pub fn unique_output_file_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    let mut suffix = 2usize;
    loop {
        let candidate = dir.join(format!("{stem} ({suffix}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
        suffix += 1;
    }
}

fn map_safe_io_pdf_error(err: SafeIoError) -> WorkerError {
    match err {
        SafeIoError::ParentDirUnavailable => WorkerError::SafeIoParentDir,
        SafeIoError::TempFileMissing => WorkerError::SafeIoTempMissing,
        SafeIoError::Io(e) => WorkerError::SavePdfFile {
            detail: e.to_string(),
        },
    }
}

fn map_safe_io_text_error(err: SafeIoError) -> WorkerError {
    match err {
        SafeIoError::ParentDirUnavailable => WorkerError::SafeIoParentDir,
        SafeIoError::TempFileMissing => WorkerError::SafeIoTempMissing,
        SafeIoError::Io(e) => WorkerError::SaveTextFile {
            detail: e.to_string(),
        },
    }
}

#[derive(Debug)]
pub enum ThumbnailLoadOutcome {
    Success(Vec<RawThumbnail>),
    PasswordRequired,
}

pub fn is_cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed)
}

fn check_cancelled(cancel: &AtomicBool) -> Result<(), WorkerError> {
    if is_cancelled(cancel) {
        Err(WorkerError::Cancelled)
    } else {
        Ok(())
    }
}

pub fn load_thumbnails(
    pdfium: &Pdfium,
    path: &Path,
    password: Option<&str>,
    cancel: &AtomicBool,
    progress: Option<&mut dyn FnMut(ProgressPhase, usize, usize)>,
) -> Result<ThumbnailLoadOutcome, WorkerError> {
    check_cancelled(cancel)?;
    let bytes = fs::read(path).map_err(|e| WorkerError::ReadPdfPath {
        path: path.display().to_string(),
        detail: e.to_string(),
    })?;

    let doc = match pdfium.load_pdf_from_byte_vec(bytes, password) {
        Ok(doc) => doc,
        Err(PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError)) => {
            return Ok(ThumbnailLoadOutcome::PasswordRequired);
        }
        Err(err) => {
            return Err(WorkerError::OpenPdfPath {
                path: path.display().to_string(),
                detail: err.to_string(),
            });
        }
    };

    let render_config = PdfRenderConfig::new()
        .set_target_width(180)
        .set_maximum_height(320)
        .set_format(PdfBitmapFormat::BGRA)
        .set_reverse_byte_order(false)
        .clear_before_rendering(true)
        .set_clear_color(PdfColor::WHITE);

    let total_pages = doc.pages().len() as usize;
    let mut throttle = ProgressThrottle::new(progress);
    let mut thumbnails = Vec::with_capacity(total_pages);
    for (idx, page) in doc.pages().iter().enumerate() {
        check_cancelled(cancel)?;
        throttle.emit(ProgressPhase::LoadingPages, idx + 1, total_pages, false);
        let bitmap = page
            .render_with_config(&render_config)
            .map_err(|e| WorkerError::RenderThumbnail {
                detail: e.to_string(),
            })?;

        let width = bitmap.width() as usize;
        let height = bitmap.height() as usize;
        let raw = bitmap.as_raw_bytes();
        let bgra = normalize_bgra_stride(&raw, width, height);

        thumbnails.push(RawThumbnail {
            width: width as u32,
            height: height as u32,
            bgra,
        });
    }

    Ok(ThumbnailLoadOutcome::Success(thumbnails))
}

/// 既に読み込み済みの PDF バイト列から単一ページを高解像度 BGRA 画像としてレンダリングする。
pub fn render_page_preview_from_bytes(
    pdfium: &Pdfium,
    bytes: &[u8],
    spec: &PageSpec,
    max_dim_px: i32,
    cancel: &AtomicBool,
) -> Result<RawThumbnail, WorkerError> {
    check_cancelled(cancel)?;
    let doc = pdfium
        .load_pdf_from_byte_slice(bytes, spec.source_password.as_deref())
        .map_err(|e| WorkerError::OpenPdf {
            detail: e.to_string(),
        })?;

    let page = doc
        .pages()
        .get(spec.original_index as PdfPageIndex)
        .map_err(|e| WorkerError::GetPage {
            detail: e.to_string(),
        })?;

    check_cancelled(cancel)?;
    let w_pt = page.width().value.max(1.0);
    let h_pt = page.height().value.max(1.0);
    let base_config = if w_pt >= h_pt {
        PdfRenderConfig::new()
            .set_target_width(max_dim_px)
            .set_maximum_width(max_dim_px)
            .set_maximum_height(max_dim_px)
    } else {
        PdfRenderConfig::new()
            .set_target_height(max_dim_px)
            .set_maximum_width(max_dim_px)
            .set_maximum_height(max_dim_px)
    };
    let render_config = base_config
        .set_format(PdfBitmapFormat::BGRA)
        .set_reverse_byte_order(false)
        .clear_before_rendering(true)
        .set_clear_color(PdfColor::WHITE);

    let bitmap = page
        .render_with_config(&render_config)
        .map_err(|e| WorkerError::RenderPreview {
            detail: e.to_string(),
        })?;

    check_cancelled(cancel)?;
    let width = bitmap.width() as usize;
    let height = bitmap.height() as usize;
    let raw = bitmap.as_raw_bytes();
    let bgra = normalize_bgra_stride(&raw, width, height);

    Ok(RawThumbnail {
        width: width as u32,
        height: height as u32,
        bgra,
    })
}

/// 単一ページをプレビュー用の高解像度 BGRA 画像としてレンダリングする。
#[cfg(test)]
pub fn render_page_preview(
    pdfium: &Pdfium,
    spec: &PageSpec,
    max_dim_px: i32,
    cancel: &AtomicBool,
) -> Result<RawThumbnail, WorkerError> {
    check_cancelled(cancel)?;
    let bytes = fs::read(&spec.source_path).map_err(|e| WorkerError::ReadPdfPath {
        path: spec.source_path.display().to_string(),
        detail: e.to_string(),
    })?;
    render_page_preview_from_bytes(pdfium, &bytes, spec, max_dim_px, cancel)
}

fn normalize_bgra_stride(raw: &[u8], width: usize, height: usize) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let row_bytes = width * 4;
    let stride = raw.len() / height;
    if stride == row_bytes {
        return raw[..row_bytes * height].to_vec();
    }
    let mut out = Vec::with_capacity(row_bytes * height);
    for y in 0..height {
        let start = y * stride;
        let end = start + row_bytes;
        if end <= raw.len() {
            out.extend_from_slice(&raw[start..end]);
        }
    }
    out
}

fn rotation_to_degrees(rot: PdfPageRenderRotation) -> i32 {
    match rot {
        PdfPageRenderRotation::None => 0,
        PdfPageRenderRotation::Degrees90 => 90,
        PdfPageRenderRotation::Degrees180 => 180,
        PdfPageRenderRotation::Degrees270 => 270,
    }
}

fn degrees_to_rotation(deg: i32) -> PdfPageRenderRotation {
    match normalize_rotation(deg) {
        90 => PdfPageRenderRotation::Degrees90,
        180 => PdfPageRenderRotation::Degrees180,
        270 => PdfPageRenderRotation::Degrees270,
        _ => PdfPageRenderRotation::None,
    }
}

fn build_pdf_bytes_from_specs(
    pdfium: &Pdfium,
    pages: &[PageSpec],
    cancel: &AtomicBool,
    throttle: &mut ProgressThrottle<'_>,
) -> Result<Vec<u8>, WorkerError> {
    if pages.is_empty() {
        return Err(WorkerError::NoPagesToSave);
    }

    let mut source_docs: HashMap<String, PdfDocument<'_>> = HashMap::new();
    for spec in pages {
        check_cancelled(cancel)?;
        let key = spec.source_path.to_string_lossy().to_lowercase();
        if let std::collections::hash_map::Entry::Vacant(entry) = source_docs.entry(key) {
            let bytes = fs::read(&spec.source_path).map_err(|e| WorkerError::ReadSourcePdf {
                path: spec.source_path.display().to_string(),
                detail: e.to_string(),
            })?;
            let doc = pdfium
                .load_pdf_from_byte_vec(bytes, spec.source_password.as_deref())
                .map_err(|e| WorkerError::OpenSourcePdf {
                    detail: e.to_string(),
                })?;
            entry.insert(doc);
        }
    }

    let mut dest = pdfium
        .create_new_pdf()
        .map_err(|e| WorkerError::CreateOutputPdf {
            detail: e.to_string(),
        })?;

    let total = pages.len();
    for (dest_idx, spec) in pages.iter().enumerate() {
        check_cancelled(cancel)?;
        throttle.emit(ProgressPhase::BuildingPdf, dest_idx + 1, total, false);
        let key = spec.source_path.to_string_lossy().to_lowercase();
        let src = source_docs
            .get(&key)
            .ok_or(WorkerError::SourcePdfMissing)?;

        let src_count = src.pages().len() as usize;
        if spec.original_index >= src_count {
            return Err(WorkerError::SourcePageOutOfRange);
        }

        let src_index = spec.original_index as PdfPageIndex;
        let dst_index = dest_idx as PdfPageIndex;

        dest.pages_mut()
            .copy_page_from_document(src, src_index, dst_index)
            .map_err(|e| WorkerError::CopyPage {
                detail: e.to_string(),
            })?;

        let add_rot = normalize_rotation(spec.rotation);
        if add_rot != 0 {
            let mut page = dest
                .pages()
                .get(dst_index)
                .map_err(|e| WorkerError::GetCopiedPage {
                    detail: e.to_string(),
                })?;
            let current_deg = page.rotation().map(rotation_to_degrees).unwrap_or(0);
            page.set_rotation(degrees_to_rotation(current_deg + add_rot));
        }
    }

    check_cancelled(cancel)?;
    dest.save_to_bytes()
        .map_err(|e| WorkerError::SerializePdf {
            detail: e.to_string(),
        })
}

fn encrypt_pdf_bytes_aes256(pdf_bytes: &[u8], password: &str) -> Result<Vec<u8>, WorkerError> {
    let mut doc = LopdfDocument::load_mem(pdf_bytes).map_err(|e| {
        WorkerError::ParsePdfForEncrypt {
            detail: e.to_string(),
        }
    })?;

    // PDFium が保存した文書に ID 等がない場合に備え、暗号化前に確実に ID を持たせる
    if !doc.trailer.has(b"ID") {
        let mut id_bytes = [0u8; 16];
        rand::rng().fill_bytes(&mut id_bytes);
        let id_obj = lopdf::Object::String(id_bytes.to_vec(), lopdf::StringFormat::Hexadecimal);
        doc.trailer
            .set(b"ID", lopdf::Object::Array(vec![id_obj.clone(), id_obj]));
    }

    let mut file_encryption_key = [0u8; 32];
    rand::rng().fill_bytes(&mut file_encryption_key);

    let crypt_filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let version = EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), crypt_filter)]),
        file_encryption_key: &file_encryption_key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: password,
        user_password: password,
        permissions: Permissions::all(),
    };

    let state = EncryptionState::try_from(version).map_err(|e| WorkerError::InitEncryption {
        detail: e.to_string(),
    })?;
    doc.encrypt(&state)
        .map_err(|e| WorkerError::EncryptAes256 {
            detail: e.to_string(),
        })?;

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| WorkerError::WriteEncryptedPdf {
            detail: e.to_string(),
        })?;
    Ok(out)
}

pub fn save_pages(
    pdfium: &Pdfium,
    pages: &[PageSpec],
    output_path: &Path,
    output_password: Option<&str>,
    cancel: &AtomicBool,
    progress: Option<&mut dyn FnMut(ProgressPhase, usize, usize)>,
) -> Result<(), WorkerError> {
    let mut throttle = ProgressThrottle::new(progress);
    let raw_bytes = build_pdf_bytes_from_specs(pdfium, pages, cancel, &mut throttle)?;
    check_cancelled(cancel)?;

    let final_bytes = match output_password {
        Some(pwd) if !pwd.is_empty() => {
            throttle.emit(ProgressPhase::EncryptingPdf, 0, 0, true);
            encrypt_pdf_bytes_aes256(&raw_bytes, pwd)?
        }
        _ => raw_bytes,
    };

    check_cancelled(cancel)?;
    safe_io::write_bytes_atomic(output_path, &final_bytes).map_err(map_safe_io_pdf_error)
}

pub fn save_text_with_bom(output_path: &Path, text: &str) -> Result<(), WorkerError> {
    let mut with_bom = Vec::with_capacity(3 + text.len());
    with_bom.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    with_bom.extend_from_slice(text.as_bytes());
    safe_io::write_bytes_atomic(output_path, &with_bom).map_err(map_safe_io_text_error)
}

pub fn extract_text_pages(
    pdfium: &Pdfium,
    pages: &[PageSpec],
    cancel: &AtomicBool,
    progress: Option<&mut dyn FnMut(ProgressPhase, usize, usize)>,
) -> Result<Vec<ExtractedPageText>, WorkerError> {
    if pages.is_empty() {
        return Err(WorkerError::NoPagesToExtract);
    }

    let mut throttle = ProgressThrottle::new(progress);
    let mut source_docs: HashMap<String, PdfDocument<'_>> = HashMap::new();
    let mut extracted = Vec::with_capacity(pages.len());
    let mut has_any_text = false;
    let total = pages.len();

    for (display_idx, spec) in pages.iter().enumerate() {
        check_cancelled(cancel)?;
        throttle.emit(ProgressPhase::ExtractingText, display_idx + 1, total, false);
        let key = spec.source_path.to_string_lossy().to_lowercase();
        if !source_docs.contains_key(&key) {
            let bytes = fs::read(&spec.source_path).map_err(|e| WorkerError::ReadPdf {
                detail: e.to_string(),
            })?;
            let doc = pdfium
                .load_pdf_from_byte_vec(bytes, spec.source_password.as_deref())
                .map_err(|e| WorkerError::OpenPdf {
                    detail: e.to_string(),
                })?;
            source_docs.insert(key.clone(), doc);
        }

        let doc = source_docs.get(&key).unwrap();
        let page = doc
            .pages()
            .get(spec.original_index as PdfPageIndex)
            .map_err(|e| WorkerError::GetPage {
                detail: e.to_string(),
            })?;
        let text_page = page.text().map_err(|e| WorkerError::ExtractText {
            detail: e.to_string(),
        })?;
        let mut text = text_page.inside_rect(PdfRect::new_from_values(
            -1_000_000.0,
            -1_000_000.0,
            1_000_000.0,
            1_000_000.0,
        ));
        if text.is_empty() && !text_page.is_empty() {
            text = text_page
                .chars()
                .iter()
                .filter_map(|c| c.unicode_char().filter(|&ch| ch != '\0'))
                .collect();
        }

        if !text.trim().is_empty() {
            has_any_text = true;
        }
        let source_file_name = spec
            .source_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown.pdf")
            .to_string();
        extracted.push(ExtractedPageText {
            display_page_number: display_idx + 1,
            original_page_number: spec.original_index + 1,
            source_file_name,
            text,
        });
    }

    if !has_any_text {
        return Err(WorkerError::NoTextFound);
    }

    Ok(extracted)
}

#[cfg(test)]
pub fn extract_text(
    pdfium: &Pdfium,
    pages: &[PageSpec],
    output_path: &Path,
    cancel: &AtomicBool,
) -> Result<(), WorkerError> {
    let extracted = extract_text_pages(pdfium, pages, cancel, None)?;
    check_cancelled(cancel)?;
    let mut result = String::new();
    for item in extracted {
        if !result.is_empty() {
            result.push_str("\r\n\r\n");
        }
        result.push_str(&item.text);
    }
    save_text_with_bom(output_path, &result)
}

pub fn extract_images(
    pdfium: &Pdfium,
    pages: &[PageSpec],
    output_dir: &Path,
    cancel: &AtomicBool,
    progress: Option<&mut dyn FnMut(ProgressPhase, usize, usize)>,
) -> Result<usize, WorkerError> {
    if pages.is_empty() {
        return Err(WorkerError::NoPagesToExtract);
    }

    fs::create_dir_all(output_dir).map_err(|e| WorkerError::CreateOutputFolder {
        detail: e.to_string(),
    })?;

    let mut throttle = ProgressThrottle::new(progress);
    let mut source_docs: HashMap<String, PdfDocument<'_>> = HashMap::new();
    let mut total_count = 0usize;
    let total_pages = pages.len();

    for (display_idx, spec) in pages.iter().enumerate() {
        check_cancelled(cancel)?;
        throttle.emit(
            ProgressPhase::ExtractingImages,
            display_idx + 1,
            total_pages,
            false,
        );
        let key = spec.source_path.to_string_lossy().to_lowercase();
        if !source_docs.contains_key(&key) {
            let bytes = fs::read(&spec.source_path).map_err(|e| WorkerError::ReadPdf {
                detail: e.to_string(),
            })?;
            let doc = pdfium
                .load_pdf_from_byte_vec(bytes, spec.source_password.as_deref())
                .map_err(|e| WorkerError::OpenPdf {
                    detail: e.to_string(),
                })?;
            source_docs.insert(key.clone(), doc);
        }

        let doc = source_docs.get(&key).unwrap();
        let page = doc
            .pages()
            .get(spec.original_index as PdfPageIndex)
            .map_err(|e| WorkerError::GetPage {
                detail: e.to_string(),
            })?;

        let page_no = display_idx + 1;
        let mut image_no = 0usize;

        for obj in page.objects().iter() {
            extract_images_from_object(
                obj,
                doc,
                output_dir,
                page_no,
                &mut image_no,
                &mut total_count,
                cancel,
            )?;
        }
    }

    if total_count == 0 {
        return Err(WorkerError::NoImagesFound);
    }

    Ok(total_count)
}

fn extract_images_from_object(
    obj: PdfPageObject<'_>,
    doc: &PdfDocument<'_>,
    output_dir: &Path,
    page_no: usize,
    image_no: &mut usize,
    total_count: &mut usize,
    cancel: &AtomicBool,
) -> Result<(), WorkerError> {
    check_cancelled(cancel)?;
    match obj {
        PdfPageObject::Image(img_obj) => {
            *image_no += 1;
            *total_count += 1;
            let dyn_img = img_obj
                .get_processed_image(doc)
                .or_else(|_| img_obj.get_raw_image())
                .map_err(|e| WorkerError::DecodeEmbeddedImage {
                    detail: e.to_string(),
                })?;
            let stem = format!("p{page_no}-{}", *image_no);
            let out_file = unique_output_file_path(output_dir, &stem, "png");
            dyn_img.save(&out_file).map_err(|e| WorkerError::SaveImageFile {
                path: out_file.display().to_string(),
                detail: e.to_string(),
            })?;
        }
        PdfPageObject::XObjectForm(form) => {
            for child in form.iter() {
                extract_images_from_object(
                    child,
                    doc,
                    output_dir,
                    page_no,
                    image_no,
                    total_count,
                    cancel,
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::runtime::init_pdfium;
    use image::{ImageBuffer, Rgba};
    use lopdf::content::{Content, Operation};
    use lopdf::{Object, Stream, dictionary};
    use std::sync::Mutex;

    static TEST_MUTEX: Mutex<()> = Mutex::new(());

    fn create_sample_pdf_with_text_and_image(path: &Path, text: &str, with_image: bool) {
        let mut doc = LopdfDocument::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });

        let mut xobjects = lopdf::Dictionary::new();
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 18.into()]),
            Operation::new("Td", vec![72.into(), 720.into()]),
            Operation::new("Tj", vec![Object::string_literal(text)]),
            Operation::new("ET", vec![]),
        ];

        if with_image {
            // 2x2 RGB raw image
            let img_stream = Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Image",
                    "Width" => 2,
                    "Height" => 2,
                    "ColorSpace" => "DeviceRGB",
                    "BitsPerComponent" => 8,
                },
                vec![
                    255, 0, 0, 0, 255, 0, // row 1
                    0, 0, 255, 255, 255, 0, // row 2
                ],
            );
            let img_id = doc.add_object(img_stream);
            xobjects.set("Im1", img_id);
            ops.push(Operation::new("q", vec![]));
            ops.push(Operation::new(
                "cm",
                vec![100.into(), 0.into(), 0.into(), 100.into(), 72.into(), 500.into()],
            ));
            ops.push(Operation::new("Do", vec!["Im1".into()]));
            ops.push(Operation::new("Q", vec![]));
        }

        let content = Content { operations: ops };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));

        let resources = if with_image {
            dictionary! {
                "Font" => dictionary! { "F1" => font_id },
                "XObject" => xobjects,
            }
        } else {
            dictionary! {
                "Font" => dictionary! { "F1" => font_id },
            }
        };

        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources,
        });

        let pages = dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.compress();
        doc.save(path).unwrap();
    }

    #[test]
    fn full_pdf_pipeline_roundtrip() {
        let _lock = TEST_MUTEX.lock().unwrap();
        let pdfium = init_pdfium().expect("pdfium init failed");
        let cancel = AtomicBool::new(false);

        let dir = std::env::temp_dir().join(format!("pdf_syokunin4_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let p1 = dir.join("doc1.pdf");
        let p2 = dir.join("doc2.pdf");
        create_sample_pdf_with_text_and_image(&p1, "Hello Page One", true);
        create_sample_pdf_with_text_and_image(&p2, "Hello Page Two", false);

        // 1. サムネイル生成確認
        match load_thumbnails(&pdfium, &p1, None, &cancel, None).unwrap() {
            ThumbnailLoadOutcome::Success(thumbs) => {
                assert_eq!(thumbs.len(), 1);
                assert!(thumbs[0].width > 0 && thumbs[0].height > 0);
                assert_eq!(
                    thumbs[0].bgra.len(),
                    (thumbs[0].width * thumbs[0].height * 4) as usize
                );
                // 回転後の RenderImage が作れること
                let raw_img = RawThumbnail {
                    width: thumbs[0].width,
                    height: thumbs[0].height,
                    bgra: thumbs[0].bgra.clone(),
                };
                assert!(raw_img.to_render_image(90).is_some());
            }
            _ => panic!("expected success"),
        }

        // 2. 結合 + 並べ替え + 回転 + AES-256暗号化保存
        let encrypted_out = dir.join("merged_enc.pdf");
        let specs = vec![
            PageSpec {
                source_path: p2.clone(),
                original_index: 0,
                rotation: 90,
                source_password: None,
            },
            PageSpec {
                source_path: p1.clone(),
                original_index: 0,
                rotation: 0,
                source_password: None,
            },
        ];
        save_pages(
            &pdfium,
            &specs,
            &encrypted_out,
            Some("secret123"),
            &cancel,
            None,
        )
        .unwrap();

        // 3. パスワード無しで開くと PasswordRequired
        match load_thumbnails(&pdfium, &encrypted_out, None, &cancel, None).unwrap() {
            ThumbnailLoadOutcome::PasswordRequired => {}
            _ => panic!("expected PasswordRequired"),
        }

        // 誤パスワードでも PasswordRequired
        match load_thumbnails(&pdfium, &encrypted_out, Some("wrong"), &cancel, None).unwrap() {
            ThumbnailLoadOutcome::PasswordRequired => {}
            _ => panic!("expected wrong PasswordRequired"),
        }

        // 正しいパスワードで開けて2ページあり、1ページ目が90度回転していること
        match load_thumbnails(&pdfium, &encrypted_out, Some("secret123"), &cancel, None).unwrap() {
            ThumbnailLoadOutcome::Success(thumbs) => {
                assert_eq!(thumbs.len(), 2);
                assert!(thumbs[0].width > thumbs[0].height); // 90度回転で横長
                assert!(thumbs[1].height > thumbs[1].width);
            }
            _ => panic!("expected decrypted load"),
        }

        // 4. 暗号化解除保存
        let decrypted_out = dir.join("decrypted.pdf");
        let dec_specs = vec![
            PageSpec {
                source_path: encrypted_out.clone(),
                original_index: 0,
                rotation: 0,
                source_password: Some("secret123".to_string()),
            },
            PageSpec {
                source_path: encrypted_out.clone(),
                original_index: 1,
                rotation: 0,
                source_password: Some("secret123".to_string()),
            },
        ];
        save_pages(&pdfium, &dec_specs, &decrypted_out, None, &cancel, None).unwrap();
        match load_thumbnails(&pdfium, &decrypted_out, None, &cancel, None).unwrap() {
            ThumbnailLoadOutcome::Success(thumbs) => assert_eq!(thumbs.len(), 2),
            _ => panic!("expected open without password"),
        }

        // 5. テキスト抽出 (UTF-8 BOM)
        let text_out = dir.join("extracted.txt");
        extract_text(&pdfium, &dec_specs, &text_out, &cancel).unwrap();
        let text_bytes = fs::read(&text_out).unwrap();
        assert!(text_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        let text_str = std::str::from_utf8(&text_bytes[3..]).unwrap();
        assert!(text_str.contains("Hello Page Two"));
        assert!(text_str.contains("Hello Page One"));

        // 6. 画像抽出 & 同名上書き回避
        let img_dir = dir.join("images");
        let img_count = extract_images(&pdfium, &dec_specs, &img_dir, &cancel, None).unwrap();
        assert_eq!(img_count, 1);
        assert!(img_dir.join("p2-1.png").exists());

        // 同フォルダへ再抽出しても既存ファイルを上書きせず (2) 連番になること
        fs::write(img_dir.join("p2-1.png"), b"ORIGINAL_MARKER").unwrap();
        let img_count2 = extract_images(&pdfium, &dec_specs, &img_dir, &cancel, None).unwrap();
        assert_eq!(img_count2, 1);
        assert_eq!(fs::read(img_dir.join("p2-1.png")).unwrap(), b"ORIGINAL_MARKER");
        assert!(img_dir.join("p2-1 (2).png").exists());

        // PNGとして正しく読めることも確認
        let _: ImageBuffer<Rgba<u8>, _> = image::open(img_dir.join("p2-1 (2).png"))
            .unwrap()
            .to_rgba8();

        // 7. 高解像度プレビュー描画確認 (長辺 1200px 相当 & 回転変換)
        let hd = render_page_preview(&pdfium, &dec_specs[0], 1200, &cancel).unwrap();
        let long_side = hd.width.max(hd.height);
        assert!((1150..=1200).contains(&long_side), "long_side={long_side}");
        assert_eq!(hd.bgra.len(), (hd.width * hd.height * 4) as usize);
        assert!(hd.to_render_image(90).is_some());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn overwrite_source_and_resync_prevents_double_rotation() {
        use crate::model::{EditablePage, resync_pages_after_overwrite};

        let _lock = TEST_MUTEX.lock().unwrap();
        let pdfium = init_pdfium().expect("pdfium init failed");
        let cancel = AtomicBool::new(false);

        let dir = std::env::temp_dir().join(format!(
            "pdf_syokunin4_overwrite_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let p1 = dir.join("doc1.pdf");
        create_sample_pdf_with_text_and_image(&p1, "Rotate Once Only", false);

        // 初期サムネイル読込（縦長: 595x842）
        let thumbs = match load_thumbnails(&pdfium, &p1, None, &cancel, None).unwrap() {
            ThumbnailLoadOutcome::Success(t) => t,
            _ => panic!("expected success"),
        };
        assert!(thumbs[0].height > thumbs[0].width);

        // 90度回転して同一ソースへ上書き保存
        let mut pages = vec![EditablePage::new(1, p1.clone(), 0, None, thumbs[0].clone())];
        pages[0].rotation = 90;
        let specs1: Vec<PageSpec> = pages.iter().map(EditablePage::to_spec).collect();
        save_pages(&pdfium, &specs1, &p1, None, &cancel, None).unwrap();

        // 上書き後に再同期
        resync_pages_after_overwrite(&mut pages, &p1, None);
        assert_eq!(pages[0].rotation, 0);
        assert_eq!(pages[0].original_index, 0);
        assert!(pages[0].raw_thumbnail.width > pages[0].raw_thumbnail.height);

        // 再保存しても二重回転（180度＝縦長）にならず横長のまま維持されること
        let specs2: Vec<PageSpec> = pages.iter().map(EditablePage::to_spec).collect();
        save_pages(&pdfium, &specs2, &p1, None, &cancel, None).unwrap();

        let reloaded = match load_thumbnails(&pdfium, &p1, None, &cancel, None).unwrap() {
            ThumbnailLoadOutcome::Success(t) => t,
            _ => panic!("expected reloaded success"),
        };
        assert_eq!(reloaded.len(), 1);
        assert!(
            reloaded[0].width > reloaded[0].height,
            "expected landscape (90 deg), got {}x{}",
            reloaded[0].width,
            reloaded[0].height
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
