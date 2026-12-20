// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! PDF import against real files: LibreOffice and Chrome output, and PDFs
//! exported from TMO.

use tmo_convert::{markdown, pdf, DocOptions};
use tmo_core::model::{Align, Block, BlockStyle, Content, Direction, Mark, SimpleMark, Span};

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
    // Headings by size, in the colour the PDF gave them; paragraphs joined
    // across lines and pages; bold words stay bold.
    assert!(md.starts_with("# <span style=\"color:#4F81BD\">تقرير مشروع TMO</span>\n\nصيغة **TMO** هي بديل مفتوح المصدر لملفات PDF، صُممت من البداية لتدعم اللغة العربية بشكل كامل. هذا المستند"));
    assert!(md.contains("\n## <span style=\"color:#4F81BD\">لماذا صيغة جديدة؟</span>\n"));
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

/// A styled document laid out, exported to PDF, and read back.
fn styled_round_trip() -> Vec<Block> {
    const FONT: &[u8] = include_bytes!("../../../fonts/NotoNaskhArabic-Regular.ttf");
    let fonts =
        tmo_text::FontStack::new(vec![tmo_text::Font::from_bytes(FONT.to_vec(), 0).unwrap()])
            .unwrap();
    let mark = |text: &str, marks: Vec<Mark>| Span {
        text: text.into(),
        marks,
    };
    let p = |id: &str, content: Vec<Span>, align: Option<Align>| Block::Paragraph {
        id: id.into(),
        content,
        style: BlockStyle {
            align,
            ..Default::default()
        },
    };
    let long = "هذا نص طويل يملأ السطر كله ثم يكمل على السطر التالي حتى نرى كيف تتوزع الكلمات بين الحافتين في فقرة مضبوطة الطرفين. ".repeat(3);
    let blocks = vec![
        p(
            "p1",
            vec![
                mark("نص عادي ثم ", vec![]),
                mark(
                    "كلمة حمراء",
                    vec![Mark::Color {
                        color: "#C62828".into(),
                    }],
                ),
                mark(" ثم ", vec![]),
                mark("كلمة عريضة", vec![Mark::Simple(SimpleMark::Bold)]),
                mark(" ثم ", vec![]),
                mark("كلمة مائلة", vec![Mark::Simple(SimpleMark::Italic)]),
                mark(" ثم ", vec![]),
                mark("كلمة كبيرة", vec![Mark::Size { size: 2000 }]),
                mark(" والنهاية.", vec![]),
            ],
            None,
        ),
        p("p2", vec![Span::plain("سطر في الوسط")], Some(Align::Center)),
        p("p3", vec![Span::plain(long.trim())], Some(Align::Justify)),
        p(
            "p4",
            vec![Span::plain("سطر عند الطرف الآخر")],
            Some(Align::End),
        ),
    ];
    let src = tmo_core::Document::new(
        tmo_core::model::Manifest::new("ar", Direction::Rtl),
        Content { page: None, blocks },
    );
    let fixed = tmo_layout::typeset(&src, &fonts, &tmo_layout::LayoutOptions::a4()).unwrap();
    let bytes = tmo_pdf::to_pdf(&fixed, &tmo_pdf::PdfOptions::default()).unwrap();
    pdf::import(&bytes, &DocOptions::default())
        .unwrap()
        .document
        .content
        .blocks
}

#[test]
fn colors_weights_sizes_and_alignment_come_back() {
    let blocks = styled_round_trip();
    let Block::Paragraph { content, .. } = &blocks[0] else {
        panic!("{blocks:?}");
    };
    let find = |text: &str| {
        content
            .iter()
            .find(|s| s.text.trim() == text)
            .unwrap_or_else(|| panic!("no span {text:?} in {content:?}"))
    };
    assert_eq!(
        find("كلمة حمراء").marks,
        vec![Mark::Color {
            color: "#C62828".into()
        }]
    );
    assert_eq!(
        find("كلمة عريضة").marks,
        vec![Mark::Simple(SimpleMark::Bold)]
    );
    assert_eq!(
        find("كلمة مائلة").marks,
        vec![Mark::Simple(SimpleMark::Italic)]
    );
    let big = find("كلمة كبيرة");
    assert!(
        matches!(big.marks[..], [Mark::Size { size }] if (1800..=2200).contains(&size)),
        "{big:?}"
    );
    let text: String = content.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(
        text,
        "نص عادي ثم كلمة حمراء ثم كلمة عريضة ثم كلمة مائلة ثم كلمة كبيرة والنهاية."
    );
    let align = |i: usize| match &blocks[i] {
        Block::Paragraph { style, .. } => style.align,
        b => panic!("{b:?}"),
    };
    assert_eq!(align(1), Some(Align::Center));
    assert_eq!(align(2), Some(Align::Justify));
    assert_eq!(align(3), Some(Align::End));
}

fn conformance(name: &str) -> (tmo_core::Document, Vec<u8>) {
    let bytes = std::fs::read(format!(
        "{}/../../conformance/valid/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let file = tmo_core::TmoFile::parse(bytes.clone()).unwrap();
    (tmo_core::Document::from_file(&file).unwrap(), bytes)
}

#[test]
fn answers_filled_into_a_tmo_pdf_are_read_back() {
    // A blank form exported to PDF, then filled in a PDF reader: the PDF's
    // fields hold the answers, the attached original does not.
    let (blank, blank_bytes) = conformance("form-fields.tmo");
    let (answered, _) = conformance("form-answers.tmo");
    let opts = tmo_pdf::PdfOptions {
        attach: Some(("form.tmo", &blank_bytes)),
        ..Default::default()
    };
    let filled_pdf = tmo_pdf::to_pdf(&answered, &opts).unwrap();
    assert_eq!(pdf::embedded_tmo(&filled_pdf), Some(blank_bytes.clone()));
    let answers = pdf::form_answers(&filled_pdf);
    assert_eq!(answers["nick"], "محمد");
    assert_eq!(answers["city"], "أسوان");
    assert_eq!(answers["agree"], "yes");

    let mut doc = blank.clone();
    let (changed, refused) = pdf::take_answers(&mut doc, &answers);
    assert_eq!(changed, ["city", "agree", "nick"]);
    assert!(refused.is_empty());
    assert_eq!(doc.form, answered.form);
    // Nothing new: nothing changes.
    assert_eq!(pdf::take_answers(&mut doc, &answers), (vec![], vec![]));

    // Answers cleared in the PDF are cleared in the document too.
    let blank_pdf = tmo_pdf::to_pdf(&blank, &Default::default()).unwrap();
    let empty = pdf::form_answers(&blank_pdf);
    assert_eq!(empty["agree"], "no");
    assert_eq!(empty["nick"], "");
    let (changed, _) = pdf::take_answers(&mut doc, &empty);
    assert_eq!(changed.len(), 3);
    assert!(!doc.form.contains_key("nick") && !doc.form.contains_key("city"));

    // An answer that does not fit its field is left out, and the rest kept.
    let mut odd = answers.clone();
    odd.insert("city".into(), "الجيزة".into());
    let mut doc = blank.clone();
    let (changed, refused) = pdf::take_answers(&mut doc, &odd);
    assert_eq!((changed.len(), refused), (2, vec!["city".to_string()]));
    assert!(!doc.form.contains_key("city"));
    doc.validate().unwrap();

    // Other PDFs have no answers to give.
    assert!(pdf::form_answers(b"%PDF-1.7\n%broken").is_empty());
    assert!(pdf::form_answers(&exported(true).0).is_empty());
}
