use std::collections::HashMap;
use std::sync::Arc;

use crate::model::{RawThumbnail, normalize_rotation};

/// Threshold in per-mille (995 = 99.5% near-white pixels) above which a page is flagged as blank.
pub const BLANK_WHITE_THRESHOLD_PER_MILLE: u16 = 995;

/// Minimum RGB channel value (0..=255) treated as near-white paper background.
pub const WHITE_CHANNEL_MIN: u8 = 245;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PageInspection {
    pub is_blank: bool,
    pub white_ratio_per_mille: u16,
    pub orientation_mismatch: bool,
}

#[derive(Debug, Clone)]
pub struct PageAnalysisInput {
    pub page_id: u64,
    pub thumbnail: Arc<RawThumbnail>,
    pub rotation: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PageOrientation {
    Portrait,
    Landscape,
    Square,
}

/// Computes the effective `(width, height)` of a page thumbnail after applying clockwise `rotation`.
pub fn effective_dimensions(thumb: &RawThumbnail, rotation: i32) -> (u32, u32) {
    match normalize_rotation(rotation) {
        90 | 270 => (thumb.height, thumb.width),
        _ => (thumb.width, thumb.height),
    }
}

fn classify_orientation(width: u32, height: u32) -> PageOrientation {
    if width == 0 || height == 0 {
        return PageOrientation::Square;
    }
    let w = u64::from(width);
    let h = u64::from(height);
    if h * 100 > w * 108 {
        PageOrientation::Portrait
    } else if w * 100 > h * 108 {
        PageOrientation::Landscape
    } else {
        PageOrientation::Square
    }
}

/// Computes the near-white pixel ratio in per-mille (`0..=1000`) from a BGRA thumbnail.
/// Ignores a 2% outer margin on images >= 20px to avoid scan edge hairlines.
pub fn compute_white_ratio_per_mille(thumb: &RawThumbnail) -> u16 {
    let w = thumb.width as usize;
    let h = thumb.height as usize;
    let Some(required_len) = w.checked_mul(h).and_then(|n| n.checked_mul(4)) else {
        return 0;
    };
    if w == 0 || h == 0 || thumb.bgra.len() < required_len {
        return 0;
    }

    let margin_x = if w >= 20 { (w / 50).max(1) } else { 0 };
    let margin_y = if h >= 20 { (h / 50).max(1) } else { 0 };
    let x_start = margin_x;
    let x_end = w.saturating_sub(margin_x).max(x_start + 1).min(w);
    let y_start = margin_y;
    let y_end = h.saturating_sub(margin_y).max(y_start + 1).min(h);

    let mut total: u64 = 0;
    let mut white: u64 = 0;

    for y in y_start..y_end {
        let row_offset = y * w * 4;
        for x in x_start..x_end {
            let idx = row_offset + x * 4;
            let b = thumb.bgra[idx];
            let g = thumb.bgra[idx + 1];
            let r = thumb.bgra[idx + 2];
            total += 1;
            if b >= WHITE_CHANNEL_MIN && g >= WHITE_CHANNEL_MIN && r >= WHITE_CHANNEL_MIN {
                white += 1;
            }
        }
    }

    if total == 0 {
        return 0;
    }
    ((white * 1000) / total).min(1000) as u16
}

/// Runs lightweight blank-page and orientation-mismatch inspection across a list of pages.
pub fn inspect_pages(inputs: &[PageAnalysisInput]) -> HashMap<u64, PageInspection> {
    let mut portrait_count = 0usize;
    let mut landscape_count = 0usize;
    let mut orientations = Vec::with_capacity(inputs.len());

    for item in inputs {
        let (eff_w, eff_h) = effective_dimensions(&item.thumbnail, item.rotation);
        let ori = classify_orientation(eff_w, eff_h);
        match ori {
            PageOrientation::Portrait => portrait_count += 1,
            PageOrientation::Landscape => landscape_count += 1,
            PageOrientation::Square => {}
        }
        orientations.push(ori);
    }

    let mismatch_target = if portrait_count > landscape_count && landscape_count > 0 {
        Some(PageOrientation::Landscape)
    } else if landscape_count > portrait_count && portrait_count > 0 {
        Some(PageOrientation::Portrait)
    } else {
        None
    };

    let mut out = HashMap::with_capacity(inputs.len());
    for (item, ori) in inputs.iter().zip(orientations) {
        let white_ratio_per_mille = compute_white_ratio_per_mille(&item.thumbnail);
        let is_blank = white_ratio_per_mille >= BLANK_WHITE_THRESHOLD_PER_MILLE;
        let orientation_mismatch = mismatch_target == Some(ori);
        out.insert(
            item.page_id,
            PageInspection {
                is_blank,
                white_ratio_per_mille,
                orientation_mismatch,
            },
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_thumb(w: u32, h: u32, bgr: [u8; 3]) -> Arc<RawThumbnail> {
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            bgra.extend_from_slice(&[bgr[0], bgr[1], bgr[2], 255]);
        }
        Arc::new(RawThumbnail {
            width: w,
            height: h,
            bgra,
        })
    }

    fn thumb_with_ink_block(w: u32, h: u32) -> Arc<RawThumbnail> {
        let mut thumb = (*solid_thumb(w, h, [255, 255, 255])).clone();
        // Paint a dark 20%x20% content block in the center
        for y in (h / 3)..(h / 2) {
            for x in (w / 4)..(w * 3 / 4) {
                let idx = ((y * w + x) * 4) as usize;
                thumb.bgra[idx] = 40;
                thumb.bgra[idx + 1] = 40;
                thumb.bgra[idx + 2] = 40;
            }
        }
        Arc::new(thumb)
    }

    #[test]
    fn blank_detection_identifies_white_pages_and_ignores_thin_scan_edges() {
        let pure_white = solid_thumb(100, 140, [255, 255, 255]);
        assert_eq!(compute_white_ratio_per_mille(&pure_white), 1000);

        // Dark 1px border on all 4 edges should still be treated as blank
        let mut with_border = (*pure_white).clone();
        for x in 0..100 {
            let top = (x * 4) as usize;
            let bot = ((139 * 100 + x) * 4) as usize;
            with_border.bgra[top..top + 3].copy_from_slice(&[20, 20, 20]);
            with_border.bgra[bot..bot + 3].copy_from_slice(&[20, 20, 20]);
        }
        assert!(compute_white_ratio_per_mille(&with_border) >= BLANK_WHITE_THRESHOLD_PER_MILLE);

        // Page with visible content block is not blank
        let content_page = thumb_with_ink_block(100, 140);
        assert!(compute_white_ratio_per_mille(&content_page) < BLANK_WHITE_THRESHOLD_PER_MILLE);
    }

    #[test]
    fn inspect_pages_detects_blank_and_orientation_mismatch_and_clears_after_rotation() {
        let portrait_content = thumb_with_ink_block(120, 170);
        let portrait_blank = solid_thumb(120, 170, [255, 255, 255]);
        let landscape_content = thumb_with_ink_block(170, 120);

        let inputs = vec![
            PageAnalysisInput {
                page_id: 1,
                thumbnail: Arc::clone(&portrait_content),
                rotation: 0,
            },
            PageAnalysisInput {
                page_id: 2,
                thumbnail: Arc::clone(&portrait_blank),
                rotation: 0,
            },
            PageAnalysisInput {
                page_id: 3,
                thumbnail: Arc::clone(&landscape_content),
                rotation: 0,
            },
            PageAnalysisInput {
                page_id: 4,
                thumbnail: Arc::clone(&portrait_content),
                rotation: 0,
            },
        ];

        let report = inspect_pages(&inputs);
        assert!(!report[&1].is_blank && !report[&1].orientation_mismatch);
        assert!(report[&2].is_blank && !report[&2].orientation_mismatch);
        assert!(!report[&3].is_blank && report[&3].orientation_mismatch);
        assert!(!report[&4].is_blank && !report[&4].orientation_mismatch);

        // Rotating the landscape page by 90° resolves the orientation mismatch
        let mut fixed_inputs = inputs;
        fixed_inputs[2].rotation = 90;
        let fixed_report = inspect_pages(&fixed_inputs);
        assert!(!fixed_report[&3].orientation_mismatch);
    }

    #[test]
    fn orientation_tie_and_square_pages_do_not_false_positive() {
        let p = thumb_with_ink_block(100, 150);
        let l = thumb_with_ink_block(150, 100);
        let s = thumb_with_ink_block(120, 120);

        let tie = inspect_pages(&[
            PageAnalysisInput {
                page_id: 1,
                thumbnail: Arc::clone(&p),
                rotation: 0,
            },
            PageAnalysisInput {
                page_id: 2,
                thumbnail: Arc::clone(&l),
                rotation: 0,
            },
            PageAnalysisInput {
                page_id: 3,
                thumbnail: Arc::clone(&s),
                rotation: 0,
            },
        ]);
        assert!(!tie[&1].orientation_mismatch);
        assert!(!tie[&2].orientation_mismatch);
        assert!(!tie[&3].orientation_mismatch);
    }
}
