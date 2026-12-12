// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! The bindings' success paths also run natively.

use tmo_wasm::TmoDocument;

#[test]
fn opens_the_example_and_exposes_pages_text_and_info() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/report-ar.tmo"
    ))
    .unwrap();
    let Ok(doc) = TmoDocument::new(bytes) else {
        panic!("the example does not open")
    };
    assert_eq!(doc.page_count(), 2);
    let svg = doc.page_svg(0).ok().unwrap();
    assert!(svg.starts_with("<svg") && svg.contains("<use"));

    let lines: serde_json::Value = serde_json::from_str(&doc.text_layer(0).ok().unwrap()).unwrap();
    let lines = lines.as_array().unwrap();
    assert!(!lines.is_empty());
    assert!(lines
        .iter()
        .any(|l| l["text"].as_str().unwrap().contains("TMO")));

    let outline: serde_json::Value = serde_json::from_str(&doc.outline().ok().unwrap()).unwrap();
    assert!(outline.as_array().unwrap().len() >= 3);

    let info: serde_json::Value = serde_json::from_str(&doc.info()).unwrap();
    assert_eq!(info["verified"], true);
    assert_eq!(info["pages"], 2);
    assert!(info["rtl"].as_bool().unwrap());
    assert!(doc.plain_text().contains("صيغة"));

    let Ok(pdf) = doc.to_pdf("report-ar.tmo") else {
        panic!("PDF export failed")
    };
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn opens_a_signed_encrypted_file_with_its_password() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/report-ar.tmo"
    ))
    .unwrap();
    let key = tmo_sign::SecretKey::generate().unwrap();
    let params = tmo_sign::KdfParams {
        m_kib: 256,
        t: 1,
        p: 1,
    };
    let enc = tmo_sign::encrypt(&tmo_core::TmoFile::parse(bytes).unwrap(), "pw", params).unwrap();
    let signed = tmo_sign::sign(enc, &key, Some("محمد"), None).unwrap();
    assert!(tmo_wasm::is_encrypted(&signed));
    let Ok(doc) = TmoDocument::with_password(signed, "pw") else {
        panic!("the encrypted file does not open")
    };
    assert_eq!(doc.page_count(), 2);
    let info: serde_json::Value = serde_json::from_str(&doc.info()).unwrap();
    assert_eq!(info["encrypted"], true);
    assert_eq!(info["signatures"][0]["status"]["kind"], "valid");
    assert_eq!(info["signatures"][0]["signer"], "محمد");
}
