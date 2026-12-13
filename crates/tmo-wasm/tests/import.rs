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
    assert!(import
        .markdown
        .starts_with("# تقرير مشروع TMO\n\nصيغة **TMO** هي"));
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
    assert!(import
        .markdown
        .starts_with("# تقرير مشروع TMO\n\nصيغة TMO هي"));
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
