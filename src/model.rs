use std::collections::HashMap;
use std::path::PathBuf;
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
    /// 指定された時計回り回転角 (0 / 90 / 180 / 270) に応じた GPUI 用 RenderImage を生成する。
    pub fn to_render_image(&self, rotation_deg: i32) -> Option<Arc<RenderImage>> {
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

        let buffer: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_raw(out_w, out_h, rotated_bytes)?;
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

#[derive(Clone)]
pub struct PageState {
    pub page: EditablePage,
    pub rotation: i32,
    pub is_selected: bool,
}

#[derive(Clone)]
pub struct WorkspaceSnapshot {
    pub pages: Vec<PageState>,
}

pub fn normalize_rotation(angle: i32) -> i32 {
    ((angle % 360) + 360) % 360
}
