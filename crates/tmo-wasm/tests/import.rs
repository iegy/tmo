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
