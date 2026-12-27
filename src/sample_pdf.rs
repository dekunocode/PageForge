use std::fs;
use std::path::{Path, PathBuf};

use lopdf::{Dictionary, Document, Object, Stream, dictionary};

/// Default location for the dynamically generated demo PDF (`%TEMP%\PageForge\sample-demo.pdf`).
pub fn default_sample_pdf_path() -> PathBuf {
    std::env::temp_dir()
        .join("PageForge")
        .join("sample-demo.pdf")
}

/// Generates (or refreshes) the 5-page PageForge interactive demo PDF in `%TEMP%\PageForge\sample-demo.pdf`.
pub fn ensure_sample_pdf() -> Result<PathBuf, String> {
    let path = default_sample_pdf_path();
    generate_sample_pdf_at(&path)
}

/// Builds a crisp 5-page demonstration PDF showcasing all PageForge v4.3.0 features:
/// - Page 1 (Portrait A4): Cover report with accent banner & summary blocks
/// - Page 2 (Portrait A4): Metrics overview with bar chart vector graphics
/// - Page 3 (Portrait A4): Intentional blank page (triggers Blank Page auto-detection)
/// - Page 4 (Landscape A4): Wide architecture chart (triggers Orientation Check auto-detection)
/// - Page 5 (Portrait A4): Summary & checklist page
pub fn generate_sample_pdf_at(path: &Path) -> Result<PathBuf, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Failed to create sample directory '{}': {e}",
                parent.display()
            )
        })?;
    }

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();

    let font_regular_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let font_bold_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica-Bold",
    });
    let resources_id = doc.add_object(dictionary! {
        "Font" => dictionary! {
            "F1" => font_regular_id,
            "F2" => font_bold_id,
        },
    });

    let page_specs: Vec<(i64, i64, String)> = vec![
        (595, 842, build_page1_cover()),
        (595, 842, build_page2_metrics()),
        (595, 842, String::new()), // Intentional blank page
        (842, 595, build_page4_landscape()),
        (595, 842, build_page5_summary()),
    ];

    let mut kids: Vec<Object> = Vec::with_capacity(page_specs.len());
    for (w, h, ops) in page_specs {
        let content_id = doc.add_object(Stream::new(dictionary! {}, ops.into_bytes()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), w.into(), h.into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
        kids.push(page_id.into());
    }

    let pages_dict = Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Pages".to_vec())),
        ("Kids", Object::Array(kids)),
        ("Count", Object::Integer(5)),
    ]);
    doc.objects.insert(pages_id, Object::Dictionary(pages_dict));

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc.compress();

    let mut bytes = Vec::new();
    doc.save_to(&mut bytes)
        .map_err(|e| format!("Failed to serialize sample PDF: {e}"))?;
    let tmp_path = path.with_extension(format!("tmp.{}.pdf", std::process::id()));
    fs::write(&tmp_path, &bytes)
        .map_err(|e| format!("Failed to write temp sample PDF '{}': {e}", tmp_path.display()))?;
    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        fs::write(path, &bytes).map_err(|write_err| {
            format!(
                "Failed to write sample PDF '{}' (rename: {rename_err}; write: {write_err})",
                path.display()
            )
        })?;
    }

    Ok(path.to_path_buf())
}

fn build_page1_cover() -> String {
    let mut s = String::new();
    // Accent top header banner
    s.push_str("0.08 0.36 0.62 rg 0 680 595 162 re f\n");
    s.push_str("0.28 0.71 0.96 rg 0 672 595 8 re f\n");
    // Banner title
    s.push_str("BT 1 1 1 rg /F2 28 Tf 48 765 Td (PageForge Demo Report) Tj ET\n");
    s.push_str("BT 0.85 0.93 1 rg /F1 13 Tf 48 730 Td (Interactive 5-Page Sample: Organize, Split, Inspect & Rotate) Tj ET\n");
    s.push_str("BT 0.75 0.88 0.98 rg /F1 11 Tf 48 706 Td (Generated offline by PageForge v4.3.0) Tj ET\n");

    // Overview card
    s.push_str("0.95 0.97 0.99 rg 48 450 499 180 re f\n");
    s.push_str("0.78 0.85 0.92 RG 1 w 48 450 499 180 re S\n");
    s.push_str("BT 0.10 0.16 0.24 rg /F2 16 Tf 72 594 Td (What to try with this sample PDF) Tj ET\n");
    s.push_str("BT 0.20 0.27 0.36 rg /F1 12 Tf 72 560 Td (1. Hover between thumbnails and click the scissors to split.) Tj ET\n");
    s.push_str("BT 0.20 0.27 0.36 rg /F1 12 Tf 72 536 Td (2. Page 3 is intentionally blank - remove it in one click.) Tj ET\n");
    s.push_str("BT 0.20 0.27 0.36 rg /F1 12 Tf 72 512 Td (3. Page 4 is landscape - fix its orientation from the badge.) Tj ET\n");
    s.push_str("BT 0.20 0.27 0.36 rg /F1 12 Tf 72 488 Td (4. Press Ctrl+K to search and run any command instantly.) Tj ET\n");

    // Three highlight tiles
    for (i, (title, sub, rgb)) in [
        ("Split", "Hover scissors line", "0.08 0.52 0.78"),
        ("Clean", "Auto blank detection", "0.09 0.56 0.42"),
        ("Insert", "Drop PDF into gaps", "0.85 0.47 0.04"),
    ]
    .iter()
    .enumerate()
    {
        let x = 48 + i * 172;
        s.push_str(&format!("{rgb} rg {x} 280 155 120 re f\n"));
        s.push_str(&format!(
            "BT 1 1 1 rg /F2 18 Tf {} 355 Td ({title}) Tj ET\n",
            x + 18
        ));
        s.push_str(&format!(
            "BT 0.92 0.96 1 rg /F1 11 Tf {} 325 Td ({sub}) Tj ET\n",
            x + 18
        ));
    }

    // Footer
    s.push_str("0.82 0.86 0.90 RG 0.8 w 48 76 m 547 76 l S\n");
    s.push_str("BT 0.42 0.48 0.55 rg /F1 10 Tf 48 54 Td (PageForge Sample Document  |  Page 1 of 5) Tj ET\n");
    s
}

fn build_page2_metrics() -> String {
    let mut s = String::new();
    // Header bar
    s.push_str("0.11 0.16 0.23 rg 0 760 595 82 re f\n");
    s.push_str("BT 1 1 1 rg /F2 22 Tf 48 794 Td (Section 1: Workflow Metrics) Tj ET\n");

    // Chart area
    s.push_str("0.96 0.97 0.99 rg 48 410 499 300 re f\n");
    s.push_str("0.80 0.85 0.90 RG 1 w 48 410 499 300 re S\n");
    s.push_str("BT 0.12 0.18 0.26 rg /F2 14 Tf 68 676 Td (Processing Throughput by Operation) Tj ET\n");

    // Horizontal guide lines
    for y in [460, 515, 570, 625] {
        s.push_str(&format!("0.86 0.89 0.93 RG 0.6 w 82 {y} m 520 {y} l S\n"));
    }
    // Bars
    for (i, (h, label, rgb)) in [
        (145, "Merge", "0.08 0.52 0.78"),
        (195, "Split", "0.20 0.66 0.52"),
        (120, "Rotate", "0.90 0.58 0.16"),
        (170, "Inspect", "0.49 0.36 0.88"),
    ]
    .iter()
    .enumerate()
    {
        let x = 104 + i * 102;
        s.push_str(&format!("{rgb} rg {x} 460 56 {h} re f\n"));
        s.push_str(&format!(
            "BT 0.20 0.27 0.36 rg /F2 11 Tf {} 438 Td ({label}) Tj ET\n",
            x + 8
        ));
    }

    // Notes block
    s.push_str("BT 0.12 0.18 0.26 rg /F2 14 Tf 48 360 Td (Key Observations) Tj ET\n");
    s.push_str("BT 0.22 0.28 0.36 rg /F1 12 Tf 48 332 Td (- All PDF rendering and encryption run 100% locally offline.) Tj ET\n");
    s.push_str("BT 0.22 0.28 0.36 rg /F1 12 Tf 48 308 Td (- Split exports keep original vector sharpness and text layers.) Tj ET\n");
    s.push_str("BT 0.22 0.28 0.36 rg /F1 12 Tf 48 284 Td (- Background page inspection flags blank and sideways pages.) Tj ET\n");

    // Footer
    s.push_str("0.82 0.86 0.90 RG 0.8 w 48 76 m 547 76 l S\n");
    s.push_str("BT 0.42 0.48 0.55 rg /F1 10 Tf 48 54 Td (PageForge Sample Document  |  Page 2 of 5) Tj ET\n");
    s
}

fn build_page4_landscape() -> String {
    let mut s = String::new();
    // Wide landscape banner (842 x 595)
    s.push_str("0.72 0.34 0.05 rg 0 510 842 85 re f\n");
    s.push_str("BT 1 1 1 rg /F2 22 Tf 48 544 Td (Section 2: Wide Landscape Diagram - Orientation Check) Tj ET\n");

    // Wide pipeline boxes across landscape page
    for (i, (title, detail, rgb)) in [
        ("1. Drop PDF", "Drag into any gap", "0.08 0.52 0.78"),
        ("2. Inspect", "Blank & Orientation", "0.85 0.47 0.04"),
        ("3. Split", "Click scissors line", "0.09 0.56 0.42"),
        ("4. Export", "Save or AES-256", "0.49 0.36 0.88"),
    ]
    .iter()
    .enumerate()
    {
        let x = 52 + i * 190;
        s.push_str(&format!("{rgb} rg {x} 260 162 160 re f\n"));
        s.push_str(&format!(
            "BT 1 1 1 rg /F2 16 Tf {} 362 Td ({title}) Tj ET\n",
            x + 18
        ));
        s.push_str(&format!(
            "BT 0.95 0.97 1 rg /F1 11 Tf {} 325 Td ({detail}) Tj ET\n",
            x + 18
        ));
        if i < 3 {
            let ax = x + 166;
            s.push_str(&format!("0.35 0.42 0.50 RG 3 w {ax} 340 m {} 340 l S\n", ax + 20));
        }
    }

    s.push_str("0.96 0.97 0.99 rg 52 120 738 96 re f\n");
    s.push_str("0.80 0.85 0.90 RG 1 w 52 120 738 96 re S\n");
    s.push_str("BT 0.14 0.20 0.28 rg /F2 14 Tf 74 182 Td (Why is this page flagged?) Tj ET\n");
    s.push_str("BT 0.24 0.30 0.38 rg /F1 12 Tf 74 152 Td (This page is 842x595 landscape while the other pages are 595x842 portrait. Click its badge to rotate 90 degrees.) Tj ET\n");

    s.push_str("0.82 0.86 0.90 RG 0.8 w 48 64 m 794 64 l S\n");
    s.push_str("BT 0.42 0.48 0.55 rg /F1 10 Tf 48 44 Td (PageForge Sample Document  |  Page 4 of 5 (Landscape)) Tj ET\n");
    s
}

fn build_page5_summary() -> String {
    let mut s = String::new();
    // Header
    s.push_str("0.09 0.48 0.36 rg 0 760 595 82 re f\n");
    s.push_str("BT 1 1 1 rg /F2 22 Tf 48 794 Td (Section 3: Summary & Checklist) Tj ET\n");

    // Checklist rows
    for (i, item) in [
        "Remove detected blank pages in one click (Undo supported)",
        "Rotate mismatched landscape pages from the orientation badge",
        "Hover between thumbnails and toggle scissors split lines",
        "Drag another PDF directly into a thumbnail gap to insert",
        "Open Command Palette with Ctrl+K for fast keyboard control",
    ]
    .iter()
    .enumerate()
    {
        let y = 660 - i * 82;
        s.push_str(&format!("0.95 0.98 0.97 rg 48 {y} 499 62 re f\n"));
        s.push_str(&format!("0.75 0.88 0.83 RG 1 w 48 {y} 499 62 re S\n"));
        s.push_str(&format!("0.09 0.56 0.42 rg 66 {} 22 22 re f\n", y + 20));
        s.push_str(&format!(
            "BT 1 1 1 rg /F2 12 Tf 72 {} Td (OK) Tj ET\n",
            y + 27
        ));
        s.push_str(&format!(
            "BT 0.12 0.20 0.26 rg /F1 12 Tf 104 {} Td ({item}) Tj ET\n",
            y + 26
        ));
    }

    s.push_str("0.82 0.86 0.90 RG 0.8 w 48 76 m 547 76 l S\n");
    s.push_str("BT 0.42 0.48 0.55 rg /F1 10 Tf 48 54 Td (PageForge Sample Document  |  Page 5 of 5) Tj ET\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use crate::page_analysis::{PageAnalysisInput, inspect_pages};
    use crate::pdf::document::{ThumbnailLoadOutcome, load_thumbnails};
    use crate::pdf::runtime::init_pdfium;

    #[test]
    fn generates_valid_five_page_demo_pdf_with_blank_and_landscape_pages() {
        let dir = std::env::temp_dir().join(format!(
            "pageforge_sample_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let path = dir.join("sample-demo.pdf");
        let generated = generate_sample_pdf_at(&path).unwrap();
        assert_eq!(generated, path);
        assert!(generated.is_file());

        // Verify PDF structure with lopdf
        let doc = Document::load(&generated).unwrap();
        assert_eq!(doc.get_pages().len(), 5);

        // Render with PDFium and verify page analysis detects page 3 (blank) & page 4 (landscape)
        let pdfium = init_pdfium().expect("pdfium should initialize in tests");
        let cancel = AtomicBool::new(false);
        let outcome = load_thumbnails(&pdfium, &generated, None, &cancel, None).unwrap();
        let thumbs = match outcome {
            ThumbnailLoadOutcome::Success(t) => t,
            ThumbnailLoadOutcome::PasswordRequired => panic!("sample PDF must not require password"),
        };
        assert_eq!(thumbs.len(), 5);
        assert!(thumbs[0].height > thumbs[0].width);
        assert!(thumbs[3].width > thumbs[3].height);

        let inputs: Vec<PageAnalysisInput> = thumbs
            .into_iter()
            .enumerate()
            .map(|(idx, thumb)| PageAnalysisInput {
                page_id: (idx + 1) as u64,
                thumbnail: Arc::new(thumb),
                rotation: 0,
            })
            .collect();
        let report = inspect_pages(&inputs);

        assert!(!report[&1].is_blank && !report[&1].orientation_mismatch);
        assert!(!report[&2].is_blank && !report[&2].orientation_mismatch);
        assert!(report[&3].is_blank, "page 3 should be detected as blank");
        assert!(!report[&3].orientation_mismatch);
        assert!(!report[&4].is_blank);
        assert!(
            report[&4].orientation_mismatch,
            "page 4 should be detected as orientation mismatch"
        );
        assert!(!report[&5].is_blank && !report[&5].orientation_mismatch);

        let _ = fs::remove_dir_all(&dir);
    }
}
