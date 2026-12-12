// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! The create page's bindings (feature `create`), run natively.

use tmo_wasm::TmoDocument;

#[test]
fn builds_markdown_into_a_fixed_file() {
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fonts/NotoNaskhArabic-Regular.ttf"
    ))
    .unwrap();
    let Ok(b) = tmo_wasm::TmoBuilder::new(font, None) else {
        panic!("font")
    };
    let Ok(bytes) = b.build(
        "# عنوان\n\nفقرة فيها English و 2026.",
        "a4",
        "auto",
        "",
        "محمد",
    ) else {
        panic!("build")
    };
    let Ok(doc) = TmoDocument::new(bytes) else {
        panic!("the built file does not open")
    };
    assert_eq!(doc.page_count(), 1);
    let info: serde_json::Value = serde_json::from_str(&doc.info()).unwrap();
    assert_eq!(info["title"], "عنوان");
    assert_eq!(info["authors"][0], "محمد");
    assert!(info["rtl"].as_bool().unwrap());
}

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
