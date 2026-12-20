// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! The import module's bindings (feature `import`), run natively.

#[test]
fn imports_a_word_file_for_the_editor() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tmo-convert/tests/data/report-ar-pandoc.docx"
    ))
    .unwrap();
    let Ok(import) = tmo_wasm::word_import(&bytes) else {
        panic!("import")
    };
    assert_eq!(import.dir, "rtl");
    assert_eq!(import.title, "تقرير مشروع TMO");
    // The title keeps the colour and size the file gave it.
    assert!(import
        .markdown
        .starts_with("<div style=\"color:#4F81BD;font-size:16pt\">\n\n# تقرير مشروع TMO\n\n</div>\n\nصيغة **TMO** هي"));
    assert!(import
        .markdown
        .contains("\n| الميزة | PDF | TMO |\n| --- | --- | --- |\n"));
    assert!(matches!(
        tmo_wasm::word_import(b"not a docx"),
        Err("notzip")
    ));
}

#[test]
fn imports_a_pdf_for_the_editor() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tmo-convert/tests/data/report-ar-libreoffice.pdf"
    ))
    .unwrap();
    let Ok(import) = tmo_wasm::pdf_import(&bytes) else {
        panic!("import")
    };
    assert_eq!(import.source, "pdf");
    assert_eq!(import.dir, "rtl");
    // The title keeps the colour the file gave it.
    assert!(import.markdown.starts_with("# <span style=\"color:#"));
    assert!(import
        .markdown
        .contains("تقرير مشروع TMO</span>\n\nصيغة **TMO** هي"));
    assert!(import.unreadable.is_empty());
    assert!(matches!(
        tmo_wasm::pdf_import(b"%PDF-1.7 broken"),
        Err("invalid")
    ));
    assert!(matches!(tmo_wasm::pdf_import(b"not a pdf"), Err("invalid")));
}

#[test]
fn imports_a_page_for_the_editor() {
    let page = "<html lang=ar><head><title>صفحة</title></head><body>\
        <h1>عنوان</h1><p>نص <b>عريض</b></p>\
        <img alt=شعار src=\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==\">\
        </body></html>";
    let Ok(import) = tmo_wasm::html_import(page.as_bytes()) else {
        panic!("import")
    };
    assert_eq!(import.source, "html");
    assert_eq!(import.dir, "rtl");
    assert_eq!(import.title, "صفحة");
    assert_eq!(import.images.len(), 1);
    assert!(import
        .markdown
        .starts_with("# عنوان\n\nنص **عريض**\n\n![شعار]("));
    assert!(matches!(
        tmo_wasm::html_import(b"<html><body></body></html>"),
        Err("empty")
    ));
}

#[test]
fn opens_a_tmo_file_for_editing() {
    let read = |name: &str| {
        std::fs::read(format!(
            "{}/../../examples/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    };
    let Ok(plain) = tmo_wasm::tmo_import(&read("report-ar.tmo"), None) else {
        panic!("import")
    };
    assert_eq!(plain.source, "tmo-file");
    assert_eq!(plain.dir, "rtl");
    assert_eq!((plain.signatures, plain.encrypted), (0, false));
    assert_eq!(plain.page, [59528, 84189]);
    assert!(plain.markdown.starts_with("# "));
    // Opened for editing and written again, the content is the same.
    let original =
        tmo_core::Document::from_file(&tmo_core::TmoFile::parse(read("report-ar.tmo")).unwrap())
            .unwrap();
    // Pictures are numbered afresh when the editor writes the file again.
    let renumbered = |blocks: &[tmo_core::model::Block]| {
        let text = format!("{blocks:?}");
        let mut out = String::new();
        let mut rest = text.as_str();
        while let Some(at) = rest.find("image: ") {
            out.push_str(&rest[..at + 7]);
            rest = rest[at + 7..].trim_start_matches(|c: char| c.is_ascii_digit());
            out.push('#');
        }
        out + rest
    };
    assert_eq!(
        renumbered(&tmo_convert::markdown::to_content(&plain.markdown).blocks),
        renumbered(&original.content.blocks)
    );
    assert_eq!(plain.images.len(), 1);

    let Ok(signed) = tmo_wasm::tmo_import(&read("report-ar-signed.tmo"), None) else {
        panic!("import")
    };
    assert!(signed.signatures > 0);
    assert_eq!(signed.markdown, plain.markdown);

    let locked = read("report-ar-locked.tmo");
    assert!(matches!(
        tmo_wasm::tmo_import(&locked, None),
        Err("encrypted")
    ));
    assert!(matches!(
        tmo_wasm::tmo_import(&locked, Some("wrong")),
        Err("password")
    ));
    let Ok(unlocked) = tmo_wasm::tmo_import(&locked, Some("tmo-2026")) else {
        panic!("import")
    };
    assert!(unlocked.encrypted);
    assert_eq!(unlocked.markdown, plain.markdown);

    let mut damaged = read("report-ar.tmo");
    let at = damaged.len() / 2;
    damaged[at] ^= 0xff;
    assert!(tmo_wasm::tmo_import(&damaged, None).is_err());
    assert!(matches!(
        tmo_wasm::tmo_import(b"not a tmo file", None),
        Err("invalid")
    ));
}

#[test]
fn opening_for_editing_names_what_editing_drops() {
    let read = |name: &str| {
        std::fs::read(format!(
            "{}/../../conformance/valid/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    };
    let Ok(form) = tmo_wasm::tmo_import(&read("form-answers.tmo"), None) else {
        panic!("import")
    };
    assert!(form.lost.contains(&"answers"), "{:?}", form.lost);
    let Ok(att) = tmo_wasm::tmo_import(&read("attachments-and-annotations.tmo"), None) else {
        panic!("import")
    };
    assert!(att.lost.contains(&"attachments") && att.lost.contains(&"notes"));
    let Ok(plain) = tmo_wasm::tmo_import(&read("reflow-minimal.tmo"), None) else {
        panic!("import")
    };
    assert!(plain.lost.is_empty(), "{:?}", plain.lost);
}

#[test]
fn a_tmo_pdf_brings_back_the_answers_filled_into_it() {
    let read = |name: &str| {
        let bytes = std::fs::read(format!(
            "{}/../../conformance/valid/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let doc = tmo_core::Document::from_file(&tmo_core::TmoFile::parse(bytes.clone()).unwrap())
            .unwrap();
        (doc, bytes)
    };
    // Exported blank, then filled in a PDF reader.
    let (_, blank) = read("form-fields.tmo");
    let (answered, _) = read("form-answers.tmo");
    let opts = tmo_pdf::PdfOptions {
        attach: Some(("form.tmo", &blank)),
        ..Default::default()
    };
    let pdf = tmo_pdf::to_pdf(&answered, &opts).unwrap();
    let Ok(import) = tmo_wasm::pdf_import(&pdf) else {
        panic!("import")
    };
    assert_eq!(import.source, "tmo");
    assert_eq!(import.answers, 3);
    let kept: serde_json::Value = serde_json::from_str(&import.kept).unwrap();
    assert_eq!(kept["form"]["nick"], "محمد");
    assert_eq!(kept["form"]["agree"], true);
}

#[test]
fn an_exported_pdf_carries_only_the_latest_revision() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/report-ar.tmo"
    ))
    .unwrap();
    let doc =
        tmo_core::Document::from_file(&tmo_core::TmoFile::parse(bytes.clone()).unwrap()).unwrap();
    let mut more = doc.clone();
    more.attachments.insert(
        1,
        tmo_core::Attachment::new("secret.txt", b"salaries 7731".to_vec()),
    );
    let removed = doc.write_extras(more.write_extras(bytes).unwrap()).unwrap();
    let opened = tmo_wasm::Opened::open(removed.clone(), None).unwrap();
    let pdf = opened.to_pdf("report.tmo").unwrap();
    let inside = tmo_convert::pdf::embedded_tmo(&pdf).unwrap();
    let file = tmo_core::TmoFile::parse(inside).unwrap();
    assert_eq!(file.revisions().unwrap().len(), 1);
    let needle = b"salaries 7731";
    assert!(!file.bytes().windows(needle.len()).any(|w| w == needle));
    assert!(removed.windows(needle.len()).any(|w| w == needle));
}
