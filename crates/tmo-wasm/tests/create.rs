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

fn conformance(name: &str) -> tmo_core::Document {
    let bytes = std::fs::read(format!(
        "{}/../../conformance/valid/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    tmo_core::Document::from_file(&tmo_core::TmoFile::parse(bytes).unwrap()).unwrap()
}

fn typesetter() -> tmo_wasm::Typesetter {
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fonts/NotoNaskhArabic-Regular.ttf"
    ))
    .unwrap();
    tmo_wasm::Typesetter::new(font, None).unwrap()
}

fn kept(doc: &tmo_core::Document) -> String {
    let mut anchors = std::collections::BTreeMap::new();
    doc.content.for_each_block(|b| {
        if let Some(t) = b.own_text() {
            anchors.insert(b.id().to_owned(), t);
        }
    });
    serde_json::json!({ "form": doc.form, "annotations": doc.annotations, "anchors": anchors })
        .to_string()
}

fn reopen(bytes: Vec<u8>) -> tmo_core::Document {
    tmo_core::Document::from_file(&tmo_core::TmoFile::parse(bytes).unwrap()).unwrap()
}

#[test]
fn a_tree_is_built_with_the_answers_notes_and_files_it_had() {
    // Answers stay with their fields.
    let doc = conformance("form-answers.tmo");
    let mut t = typesetter();
    t.keep(&kept(&doc)).unwrap();
    let tree = serde_json::to_string(&doc.content).unwrap();
    let built = reopen(t.build_tree(&tree, "[]", "a4", "auto", "", "").unwrap());
    assert_eq!(built.form, doc.form);
    assert!(built.layout.is_some());

    // Notes and attached files stay; a note on text that changed goes.
    let doc = conformance("attachments-and-annotations.tmo");
    assert!(!doc.annotations.is_empty() && !doc.attachments.is_empty());
    let mut t = typesetter();
    t.keep(&kept(&doc)).unwrap();
    for a in doc.attachments.values() {
        t.keep_attachment(
            &a.name,
            &a.mime,
            a.description.as_deref().unwrap_or(""),
            a.data.clone(),
        );
    }
    let tree = serde_json::to_string(&doc.content).unwrap();
    let built = reopen(t.build_tree(&tree, "[]", "a4", "auto", "", "").unwrap());
    assert_eq!(built.annotations, doc.annotations);
    assert_eq!(
        built
            .attachments
            .values()
            .map(|a| &a.data)
            .collect::<Vec<_>>(),
        doc.attachments
            .values()
            .map(|a| &a.data)
            .collect::<Vec<_>>()
    );
    let noted = &doc.annotations[0].block;
    let mut content: serde_json::Value = serde_json::from_str(&tree).unwrap();
    fn change(v: &mut serde_json::Value, id: &str) {
        match v {
            serde_json::Value::Object(o) => {
                if o.get("id").and_then(|i| i.as_str()) == Some(id) {
                    if let Some(serde_json::Value::Array(spans)) = o.get_mut("content") {
                        spans.push(serde_json::json!({ "text": " وزيادة" }));
                    }
                }
                o.values_mut().for_each(|v| change(v, id));
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(|v| change(v, id)),
            _ => {}
        }
    }
    // Words added after the noted ones: the notes stay where they are.
    change(&mut content, noted);
    let built = reopen(
        t.build_tree(&content.to_string(), "[]", "a4", "auto", "", "")
            .unwrap(),
    );
    assert_eq!(built.annotations, doc.annotations);
    // The noted words gone: the note and its answer go.
    fn retext(v: &mut serde_json::Value, id: &str, text: &str) {
        match v {
            serde_json::Value::Object(o) => {
                if o.get("id").and_then(|i| i.as_str()) == Some(id) {
                    o.insert("content".into(), serde_json::json!([{ "text": text }]));
                }
                o.values_mut().for_each(|v| retext(v, id, text));
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(|v| retext(v, id, text)),
            _ => {}
        }
    }
    retext(&mut content, noted, "كلام تاني خالص");
    let built = reopen(
        t.build_tree(&content.to_string(), "[]", "a4", "auto", "", "")
            .unwrap(),
    );
    assert!(built.annotations.iter().all(|a| &a.block != noted));
    assert_eq!(built.attachments.len(), doc.attachments.len());
}

#[test]
fn notes_follow_their_words() {
    use tmo_wasm::reanchor;
    // Words added before them move them along.
    assert_eq!(
        reanchor("مرحبا بالعالم", "قال: مرحبا بالعالم", [0, 5]),
        Some([5, 10])
    );
    // The nearest of several places is taken.
    assert_eq!(reanchor("أ ب أ ب أ", "س أ ب أ ب أ", [4, 5]), Some([6, 7]));
    assert_eq!(reanchor("أ ب أ ب أ", "أ ب أ ب أ س", [4, 5]), Some([4, 5]));
    // Changed on both sides: the nearest place.
    assert_eq!(reanchor("x أ y", "xx أ yy", [2, 3]), Some([3, 4]));
    // Gone, or a range that is not in the old text.
    assert_eq!(reanchor("مرحبا", "أهلا", [0, 5]), None);
    assert_eq!(reanchor("مرحبا", "مرحبا", [3, 9]), None);
    assert_eq!(reanchor("abc", "xxabc", [1, 3]), Some([3, 5]));
}

#[test]
fn tree_pictures_are_found_by_name_and_fonts_can_be_added() {
    let mut t = typesetter();
    let png = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/structure.png"
    ))
    .unwrap();
    assert!(t.set_image("شكل.png", png, 0));
    let tree = serde_json::json!({ "blocks": [
        { "type": "paragraph", "id": "p", "content": [{ "text": "نص", "marks": [{ "font": "Amiri" }] }] },
        { "type": "image", "id": "i", "image": 1, "alt": "شكل" },
        { "type": "image", "id": "j", "image": 2, "alt": "مفقود" }
    ]})
    .to_string();
    let amiri = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fonts/Amiri-Regular.ttf"
    ))
    .unwrap();
    assert_eq!(t.add_font(amiri.clone()).unwrap(), "Amiri");
    assert_eq!(t.add_font(amiri).unwrap(), "Amiri");
    assert_eq!(t.font_families(), ["Noto Naskh Arabic", "Amiri"]);
    let built = reopen(
        t.build_tree(
            &tree,
            r#"["شكل.png", "غير-موجود.png"]"#,
            "a4",
            "auto",
            "",
            "",
        )
        .unwrap(),
    );
    assert_eq!(built.images.len(), 1);
    let mut images = Vec::new();
    built.content.for_each_block(|b| {
        if let tmo_core::model::Block::Image { image, .. } = b {
            images.push(*image);
        }
    });
    assert_eq!(images, [1, 0], "the missing picture shows its alt text");
    // The text is set in Amiri: its font is embedded.
    let families: Vec<String> = built
        .fonts
        .values()
        .filter_map(|d| tmo_text::Font::from_bytes(d.clone(), 0).ok())
        .filter_map(|f| f.family().map(str::to_owned))
        .collect();
    assert!(families.iter().any(|f| f == "Amiri"), "{families:?}");
}

#[test]
fn markdown_and_trees_convert_both_ways() {
    let md = "# عنوان\n\nفقرة **مهمة** ![شكل](a.png)\n";
    let (content, sources) = tmo_convert::markdown::to_tree(md);
    assert_eq!(sources, ["a.png"]);
    assert_eq!(
        tmo_convert::markdown::from_tree(&content, &sources),
        tmo_convert::markdown::from_tree(
            &tmo_convert::markdown::to_tree(&tmo_convert::markdown::from_tree(&content, &sources))
                .0,
            &sources
        )
    );
}

#[test]
fn a_locked_form_is_saved_locked_again() {
    let read = std::fs::read(format!(
        "{}/../../conformance/valid/form-fields.tmo",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let params = tmo_sign::KdfParams {
        m_kib: 256,
        t: 1,
        p: 1,
    };
    let locked = tmo_sign::encrypt(&tmo_core::TmoFile::parse(read).unwrap(), "سر", params).unwrap();
    let opened = tmo_wasm::Opened::open(locked.clone(), Some("سر")).unwrap();
    let answers = r#"{"nick":"محمد","city":"أسوان","agree":true}"#;
    let filled = opened.fill(answers).unwrap();

    // Still locked, as strongly, and only the password opens it.
    let file = tmo_core::TmoFile::parse(filled.clone()).unwrap();
    assert!(tmo_sign::is_encrypted(&file));
    assert_eq!(tmo_sign::kdf_params(&file).unwrap(), params);
    let needle = "محمد".as_bytes();
    assert!(!filled.windows(needle.len()).any(|w| w == needle));
    assert!(tmo_wasm::Opened::open(filled.clone(), None).is_err());
    let again = tmo_wasm::Opened::open(filled, Some("سر")).unwrap();
    let form = &again.document().form;
    assert_eq!(form["nick"], tmo_core::FormValue::Text("محمد".into()));
    assert_eq!(form["agree"], tmo_core::FormValue::Bool(true));

    // Opened with the answers, to export without the password again.
    let doc = opened.filled(answers).unwrap();
    assert_eq!(&doc.document().form, form);
    assert!(tmo_sign::is_encrypted(
        &tmo_core::TmoFile::parse(doc.bytes().to_vec()).unwrap()
    ));
    assert!(doc.to_pdf("form.tmo").unwrap().starts_with(b"%PDF-"));
    // The file opened is left as it was.
    assert_eq!(opened.bytes(), locked.as_slice());
}
