// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! PDF import against real files: LibreOffice and Chrome output, and PDFs
//! exported from TMO.

use tmo_convert::{markdown, pdf, DocOptions};
use tmo_core::model::{Block, Direction};

fn data(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn import_markdown(bytes: &[u8]) -> (tmo_core::Document, String) {
    let imported = pdf::import(bytes, &DocOptions::default()).unwrap();
    assert!(imported.unreadable_pages.is_empty());
    let (md, _) = markdown::from_document(&imported.document);
    (imported.document, md)
}

#[test]
fn libreoffice_report_keeps_its_structure() {
    let (doc, md) = import_markdown(&data("report-ar-libreoffice.pdf"));
    assert_eq!(doc.manifest.dir, Direction::Rtl);
    assert_eq!(doc.manifest.lang, "ar");
    let title = doc.meta.as_ref().and_then(|m| m.title.as_deref());
    assert_eq!(title, Some("تقرير مشروع TMO"));
    // Headings by size; paragraphs joined across lines and pages.
    assert!(md.starts_with("# تقرير مشروع TMO\n\nصيغة TMO هي بديل مفتوح المصدر لملفات PDF، صُممت من البداية لتدعم اللغة العربية بشكل كامل. هذا المستند"));
    assert!(md.contains("\n## لماذا صيغة جديدة؟\n"));
    // Bullets and numbers become lists.
    assert!(md.contains("\n- لا يوجد أي كود قابل للتنفيذ داخل الملف.\n"));
    assert!(md.contains("\n1. المرحلة الأولى: مواصفات الصيغة والمكتبة الأساسية.\n2. "));
    // The table, in the order the PDF shows its columns.
    assert!(md.contains("| مضمون | غير مضمون | نسخ النص العربي |\n"));
    // Mixed text in logical order, English paragraphs intact.
    assert!(md.contains("كتابة English داخل الجملة العربية، والأرقام مثل 2026 و 3.14 تظهر"));
    assert!(md.contains("\nThe TMO format keeps the real text of every paragraph, so copying, searching and screen readers work for Arabic, English and any other script.\n"));
    // A paragraph that runs over a page break stays one paragraph.
    assert!(md.contains("يعمل بشكل جيد عبر الصفحات، وأن المحرك"));
}

#[test]
fn chrome_page_keeps_marks_numbers_pictures_and_tables() {
    let (doc, md) = import_markdown(&data("chrome-ar.pdf"));
    assert!(md.starts_with("# دليل المستخدم\n\nهذا مستند تجريبي طُبع من المتصفح إلى PDF"));
    assert!(md.contains("وفيه كلمات English وأرقام مثل 2026 و 12% في وسط الجمل."));
    assert!(md.contains(
        "\n1. افتح الملف من القائمة.\n2. اختر «تصدير» ثم PDF.\n3. احفظ الملف (في أي مكان).\n"
    ));
    assert!(md.contains("| كتاب | 50 جنيه |\n"));
    assert!(md.contains("with an Arabic word مرحبا inside it"));
    let mut pictures = 0;
    doc.content.for_each_block(|b| {
        if let Block::Image { image, .. } = b {
            assert_ne!(*image, 0);
            pictures += 1;
        }
    });
    assert_eq!(pictures, 1);
    assert_eq!(doc.images.len(), 1);
}

/// A PDF exported from TMO: the original file when attached, else the
/// content rebuilt from the pages.
fn exported(attach: bool) -> (Vec<u8>, Vec<u8>) {
    let tmo = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/report-ar.tmo"
    ))
    .unwrap();
    let file = tmo_core::TmoFile::parse(tmo.clone()).unwrap();
    let doc = tmo_core::Document::from_file(&file).unwrap();
    let opts = tmo_pdf::PdfOptions {
        attach: attach.then_some(("report-ar.tmo", tmo.as_slice())),
        ..Default::default()
    };
    (tmo_pdf::to_pdf(&doc, &opts).unwrap(), tmo)
}

#[test]
fn tmo_pdfs_give_back_their_original() {
    let (pdf_bytes, tmo) = exported(true);
    assert!(pdf::sniff(&pdf_bytes));
    assert_eq!(pdf::embedded_tmo(&pdf_bytes), Some(tmo));
}

#[test]
fn tmo_pdfs_without_the_original_are_rebuilt() {
    let (pdf_bytes, _) = exported(false);
    assert_eq!(pdf::embedded_tmo(&pdf_bytes), None);
    let (_, md) = import_markdown(&pdf_bytes);
    assert!(
        md.starts_with("# تقرير مشروع TMO\n\nصيغة TMO هي بديل مفتوح المصدر لملفات PDF، صُممت"),
        "{md}"
    );
    // The table is drawn right to left, so its first column is on the right.
    assert!(
        md.contains("| نسخ النص العربي | غير مضمون | مضمون |\n"),
        "{md}"
    );
}

#[test]
fn garbage_is_refused() {
    assert!(!pdf::sniff(b"not a pdf"));
    assert!(pdf::import(b"not a pdf", &DocOptions::default()).is_err());
    assert!(pdf::import(b"%PDF-1.7\n%broken", &DocOptions::default()).is_err());
    assert!(pdf::embedded_tmo(b"%PDF-1.7\n%broken").is_none());
}

#[test]
fn damaged_copies_fail_cleanly() {
    // Cut the file at several points: every result is a document or an
    // error, never a panic.
    let bytes = data("report-ar-libreoffice.pdf");
    for cut in [100, bytes.len() / 3, bytes.len() / 2, bytes.len() - 200] {
        let _ = pdf::import(&bytes[..cut], &DocOptions::default());
    }
}
