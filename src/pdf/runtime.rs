use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::OnceLock;

use flate2::read::ZlibDecoder;
use pdfium_render::prelude::*;
use sha2::{Digest, Sha256};

static PDFIUM_DLL_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pdfium.dll.zlib"));
static EXTRACTED_DLL_PATH: OnceLock<Result<PathBuf, String>> = OnceLock::new();

/// EXE に内包した圧縮済み pdfium.dll を %TEMP%\PdfSyokunin4\<hash>\pdfium.dll へ展開する。
pub fn ensure_pdfium_dll() -> Result<PathBuf, String> {
    EXTRACTED_DLL_PATH
        .get_or_init(|| extract_dll_inner())
        .clone()
}

fn extract_dll_inner() -> Result<PathBuf, String> {
    let mut hasher = Sha256::new();
    hasher.update(PDFIUM_DLL_ZLIB);
    let digest = hasher.finalize();
    let hash_prefix: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();

    let dir = std::env::temp_dir()
        .join("PdfSyokunin4")
        .join(hash_prefix);
    fs::create_dir_all(&dir).map_err(|e| format!("一時フォルダーの作成に失敗しました: {e}"))?;

    let dll_path = dir.join("pdfium.dll");
    let marker_path = dir.join("pdfium.ready");

    if dll_path.exists() && marker_path.exists() {
        return Ok(dll_path);
    }

    let tmp_path = dir.join(format!("pdfium.{}.tmp", std::process::id()));
    {
        let mut decoder = ZlibDecoder::new(BufReader::new(PDFIUM_DLL_ZLIB));
        let mut out =
            File::create(&tmp_path).map_err(|e| format!("PDFium 一時ファイル作成失敗: {e}"))?;
        let mut buf = [0u8; 65536];
        loop {
            let n = decoder
                .read(&mut buf)
                .map_err(|e| format!("PDFium DLL の展開に失敗しました: {e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])
                .map_err(|e| format!("PDFium DLL の書き込みに失敗しました: {e}"))?;
        }
        out.flush()
            .map_err(|e| format!("PDFium DLL のフラッシュに失敗しました: {e}"))?;
    }

    if !dll_path.exists() {
        if let Err(err) = fs::rename(&tmp_path, &dll_path) {
            if !dll_path.exists() {
                let _ = fs::remove_file(&tmp_path);
                return Err(format!("PDFium DLL の配置に失敗しました: {err}"));
            }
            let _ = fs::remove_file(&tmp_path);
        }
    } else {
        let _ = fs::remove_file(&tmp_path);
    }

    let _ = fs::write(&marker_path, b"ok");
    Ok(dll_path)
}

/// PDFium ライブラリを初期化してインスタンスを返す。
pub fn init_pdfium() -> Result<Pdfium, String> {
    let dll_path = ensure_pdfium_dll()?;
    match Pdfium::bind_to_library(&dll_path) {
        Ok(bindings) => Ok(Pdfium::new(bindings)),
        Err(PdfiumError::PdfiumLibraryBindingsAlreadyInitialized) => Ok(Pdfium::default()),
        Err(err) => Err(format!("PDFium の初期化に失敗しました: {err}")),
    }
}
