// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use tmo_core::format::{HEADER_CRC_AT, HEADER_LEN, TRAILER_LEN};
use tmo_core::model::*;
use tmo_core::*;

fn sample_doc() -> Document {
    Document {
        manifest: Manifest::new("ar", Direction::Rtl),
        content: Content {
            blocks: vec![
                Block::Heading {
                    id: "b1".into(),
                    level: 1,
                    content: vec![Span::plain("تقرير الربع الأول")],
                    style: Default::default(),
                },
                Block::Paragraph {
                    id: "b2".into(),
                    content: vec![
                        Span::plain("الإيرادات زادت بنسبة "),
                        Span::with("12%", Mark::Simple(SimpleMark::Bold)),
                        Span::plain(" مقارنة بـ Q4."),
                    ],
                    style: Default::default(),
                },
            ],
            page: None,
        },
        meta: Some(Metadata {
            title: Some("تقرير".into()),
            ..Default::default()
        }),
        layout: None,
        fonts: Default::default(),
        images: Default::default(),
        attachments: Default::default(),
        annotations: Default::default(),
        form: Default::default(),
    }
}

#[test]
fn document_roundtrip_keeps_arabic_text_in_logical_order() {
    let doc = sample_doc();
    let file = TmoFile::parse(doc.to_bytes().unwrap()).unwrap();
    let back = Document::from_file(&file).unwrap();
    assert_eq!(back, doc);
    assert_eq!(
        back.content.plain_text(),
        "تقرير الربع الأول\nالإيرادات زادت بنسبة 12% مقارنة بـ Q4.\n"
    );
    file.verify_all().unwrap();
}

#[test]
fn output_is_deterministic() {
    let doc = sample_doc();
    assert_eq!(doc.to_bytes().unwrap(), doc.to_bytes().unwrap());
}

#[test]
fn compressed_and_stored_chunks_roundtrip() {
    let big = "نص طويل ".repeat(1000).into_bytes();
    let mut w = Writer::new();
    w.add_chunk(ChunkType::META, 0, &big, Encoding::Zstd)
        .unwrap();
    w.add_chunk(ChunkType::IMAG, 3, b"not really a png", Encoding::Stored)
        .unwrap();
    let bytes = w.finish().unwrap();
    assert!(
        bytes.len() < big.len() / 4,
        "zstd should shrink repetitive text"
    );

    let f = TmoFile::parse(bytes).unwrap();
    assert_eq!(f.read_chunk(ChunkType::META, 0).unwrap(), big);
    assert_eq!(
        f.read_chunk(ChunkType::IMAG, 3).unwrap(),
        b"not really a png"
    );
    assert!(matches!(
        f.read_chunk(ChunkType::IMAG, 4),
        Err(Error::MissingChunk { .. })
    ));
}

#[test]
fn every_flipped_byte_is_detected() {
    let bytes = sample_doc().to_bytes().unwrap();
    for i in 0..bytes.len() {
        let mut bad = bytes.clone();
        bad[i] ^= 0x01;
        let result = TmoFile::parse(bad).and_then(|f| f.verify_all().map(|_| f));
        assert!(result.is_err(), "corruption at byte {i} went unnoticed");
    }
}

#[test]
fn truncation_is_detected() {
    let bytes = sample_doc().to_bytes().unwrap();
    for len in [
        0,
        7,
        8,
        HEADER_LEN,
        bytes.len() - 1,
        bytes.len() - TRAILER_LEN,
    ] {
        assert!(TmoFile::parse(bytes[..len].to_vec()).is_err(), "len {len}");
    }
}

#[test]
fn rejects_wrong_magic_and_version() {
    let mut bytes = sample_doc().to_bytes().unwrap();
    bytes[1] = b'X';
    assert!(matches!(
        TmoFile::parse(bytes.clone()),
        Err(Error::BadMagic)
    ));
    bytes[1] = b'T';
    bytes[8] = 9;
    // A changed header without a matching CRC is corruption...
    assert!(matches!(
        TmoFile::parse(bytes.clone()),
        Err(Error::CrcMismatch(_))
    ));
    // ...with a valid CRC it is a future major version.
    let crc = crc32fast::hash(&bytes[..HEADER_CRC_AT]);
    bytes[HEADER_CRC_AT..HEADER_LEN].copy_from_slice(&crc.to_le_bytes());
    assert!(matches!(
        TmoFile::parse(bytes),
        Err(Error::UnsupportedVersion { major: 9, .. })
    ));
}

#[test]
fn unknown_critical_chunk_is_refused_but_ancillary_is_ignored() {
    let mut w = Writer::new();
    w.add_chunk("ZZZZ".parse().unwrap(), 0, b"?", Encoding::Stored)
        .unwrap();
    let bytes = w.finish().unwrap();
    assert!(matches!(
        TmoFile::parse(bytes.clone()),
        Err(Error::UnknownCritical(_))
    ));
    let lenient = ReadOptions {
        allow_unknown_critical: true,
        ..Default::default()
    };
    assert!(TmoFile::parse_with(bytes, lenient).is_ok());

    let mut w = Writer::new();
    w.add_chunk("zzzz".parse().unwrap(), 0, b"?", Encoding::Stored)
        .unwrap();
    assert!(TmoFile::parse(w.finish().unwrap()).is_ok());
}

#[test]
fn duplicate_chunks_are_rejected_by_writer() {
    let mut w = Writer::new();
    w.add_chunk(ChunkType::META, 0, b"a", Encoding::Stored)
        .unwrap();
    assert!(matches!(
        w.add_chunk(ChunkType::META, 0, b"b", Encoding::Stored),
        Err(Error::DuplicateChunk { .. })
    ));
}

#[test]
fn oversized_chunks_are_refused_before_allocation() {
    let mut w = Writer::new();
    w.add_chunk(ChunkType::META, 0, &[0u8; 5000], Encoding::Zstd)
        .unwrap();
    let opts = ReadOptions {
        max_chunk_len: 1000,
        ..Default::default()
    };
    assert!(matches!(
        TmoFile::parse_with(w.finish().unwrap(), opts),
        Err(Error::TooLarge { .. })
    ));
}

#[test]
fn incremental_update_keeps_old_bytes_and_history() {
    let original = sample_doc().to_bytes().unwrap();

    let mut w = Writer::update(original.clone()).unwrap();
    w.add_chunk_auto(ChunkType::META, 0, br#"{"title":"v2"}"#)
        .unwrap();
    let updated = w.finish().unwrap();

    // Old bytes are untouched: signatures over revision 1 stay valid.
    assert_eq!(&updated[..original.len()], &original[..]);

    let f = TmoFile::parse(updated).unwrap();
    assert_eq!(f.latest().number, 2);
    assert_eq!(
        f.read_chunk(ChunkType::META, 0).unwrap(),
        br#"{"title":"v2"}"#
    );
    // Unchanged chunks are still there, at their old offsets.
    assert!(f.has(ChunkType::CONT, 0));
    let revs = f.revisions().unwrap();
    assert_eq!(
        revs.iter().map(|r| r.number).collect::<Vec<_>>(),
        vec![2, 1]
    );
    f.verify_all().unwrap();
    Document::from_file(&f).unwrap();
}

#[test]
fn update_can_remove_chunks() {
    let mut w = Writer::update(sample_doc().to_bytes().unwrap()).unwrap();
    assert!(w.remove_chunk(ChunkType::META, 0));
    let f = TmoFile::parse(w.finish().unwrap()).unwrap();
    assert!(!f.has(ChunkType::META, 0));
    assert!(Document::from_file(&f).unwrap().meta.is_none());
}

#[test]
fn document_validation() {
    let mut doc = sample_doc();
    doc.content.blocks.push(Block::Image {
        place: Default::default(),
        id: "b3".into(),
        image: 0,
        alt: "  ".into(),
        width: None,
        caption: Vec::new(),
        style: Default::default(),
    });
    assert!(doc.to_bytes().is_err(), "images need alt text");

    // Images: a known format within the limits, referenced ids must exist.
    let png = |w: u32, h: u32| {
        let mut d = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        d.extend(w.to_be_bytes());
        d.extend(h.to_be_bytes());
        d.extend([8, 6, 0, 0, 0]);
        d
    };
    let with_image = |image: u32, data: Option<Vec<u8>>| {
        let mut doc = sample_doc();
        doc.content.blocks.push(Block::Image {
            place: Default::default(),
            id: "img".into(),
            image,
            alt: "شعار".into(),
            width: Some(20000),
            caption: Vec::new(),
            style: Default::default(),
        });
        if let Some(d) = data {
            doc.images.insert(1, d);
        }
        doc
    };
    let ok = with_image(1, Some(png(64, 32)));
    let bytes = ok.to_bytes().unwrap();
    let f = TmoFile::parse(bytes).unwrap();
    let entry = f.entry(ChunkType::IMAG, 1).unwrap();
    assert_eq!(
        entry.encoding,
        tmo_core::Encoding::Stored,
        "images are not recompressed"
    );
    assert_eq!(Document::from_file(&f).unwrap(), ok);
    assert!(
        with_image(0, None).to_bytes().is_ok(),
        "0 means not available"
    );
    assert!(with_image(1, None).to_bytes().is_err(), "missing image");
    assert!(
        with_image(1, Some(b"GIF89a....".to_vec()))
            .to_bytes()
            .is_err(),
        "format"
    );
    assert!(
        with_image(1, Some(png(20000, 20000))).to_bytes().is_err(),
        "size limit"
    );

    let mut doc = sample_doc();
    doc.content.blocks.push(Block::PageBreak {
        id: "b1".into(),
        page: None,
    });
    assert!(doc.to_bytes().is_err(), "ids must be unique");

    // A container without CONT is not a document.
    let mut w = Writer::new();
    w.add_chunk_auto(
        ChunkType::MANI,
        0,
        &serde_json::to_vec(&Manifest::new("en", Direction::Ltr)).unwrap(),
    )
    .unwrap();
    let f = TmoFile::parse(w.finish().unwrap()).unwrap();
    assert!(Document::from_file(&f).is_err());
}

#[test]
fn content_json_matches_spec_example() {
    let json = r#"{
      "blocks": [
        { "id": "b1", "type": "heading", "level": 1,
          "content": [ { "text": "تقرير الربع الأول" } ] },
        { "id": "b2", "type": "paragraph",
          "content": [
            { "text": "الإيرادات زادت بنسبة " },
            { "text": "12%", "marks": ["bold"] },
            { "text": "موقعنا", "marks": [{ "link": "https://example.com" }] }
          ] },
        { "id": "b3", "type": "image", "image": 1, "alt": "رسم بياني للإيرادات" }
      ]
    }"#;
    let c: Content = serde_json::from_str(json).unwrap();
    c.validate().unwrap();
    assert_eq!(c.blocks.len(), 3);
    match &c.blocks[1] {
        Block::Paragraph { content, .. } => {
            assert_eq!(content[1].marks, vec![Mark::Simple(SimpleMark::Bold)]);
            assert_eq!(
                content[2].marks,
                vec![Mark::Link {
                    link: "https://example.com".into()
                }]
            );
        }
        other => panic!("unexpected block {other:?}"),
    }
}

#[test]
fn attachments_and_annotations_round_trip() {
    let mut doc = sample_doc();
    let mut a = Attachment::new("جدول.csv", b"a,b\n1,2\n".to_vec());
    a.description = Some("الأرقام الأصلية".into());
    assert_eq!(a.mime, "text/csv");
    doc.attachments.insert(1, a);
    doc.annotations = vec![
        Annotation {
            id: "n1".into(),
            kind: AnnotationKind::Highlight,
            block: "b2".into(),
            range: Some([18, 21]),
            text: "رقم مهم".into(),
            author: Some("محمد".into()),
            color: Some("#FFF176".into()),
            ..Default::default()
        },
        Annotation {
            id: "n2".into(),
            block: "b2".into(),
            text: "موافق".into(),
            reply_to: Some("n1".into()),
            ..Default::default()
        },
    ];
    let bytes = doc.to_bytes().unwrap();
    let file = TmoFile::parse(bytes).unwrap();
    assert!(file.has(ChunkType::ATCH, 0) && file.has(ChunkType::FILE, 1));
    assert!(!ChunkType::FILE.is_critical() && !ChunkType::ANNO.is_critical());
    let back = Document::from_file(&file).unwrap();
    assert_eq!(back, doc);

    let bad = |f: &dyn Fn(&mut Document)| {
        let mut d = doc.clone();
        f(&mut d);
        d.validate().is_err()
    };
    assert!(bad(
        &|d| d.attachments.get_mut(&1).unwrap().name = "../x.sh".into()
    ));
    assert!(bad(
        &|d| d.attachments.get_mut(&1).unwrap().name = "a\u{202E}fdp.exe".into()
    ));
    assert!(bad(
        &|d| d.attachments.get_mut(&1).unwrap().mime = "nonsense".into()
    ));
    assert!(bad(&|d| {
        let a = d.attachments[&1].clone();
        d.attachments.insert(0, a);
    }));
    assert!(bad(&|d| d.annotations[0].block = "nope".into()));
    assert!(bad(&|d| d.annotations[0].range = Some([5, 500])));
    assert!(bad(&|d| d.annotations[0].range = Some([5, 5])));
    assert!(bad(&|d| d.annotations[1].reply_to = Some("n9".into())));
    assert!(bad(&|d| d.annotations[1].id = "n1".into()));
    assert!(bad(&|d| d.annotations[0].color = Some("yellow".into())));
}

#[test]
fn extras_are_added_as_a_new_revision() {
    let doc = sample_doc();
    let first = doc.to_bytes().unwrap();
    let mut more = doc.clone();
    more.attachments
        .insert(1, Attachment::new("a.txt", b"hello".to_vec()));
    let second = more.write_extras(first.clone()).unwrap();
    assert!(second.starts_with(&first));
    let file = TmoFile::parse(second.clone()).unwrap();
    assert_eq!(file.revisions().unwrap().len(), 2);
    let back = Document::from_file(&file).unwrap();
    assert_eq!(back.attachments[&1].data, b"hello");
    // A note only: the attached file is not written again.
    more.annotations.push(Annotation {
        id: "n".into(),
        block: "b1".into(),
        text: "ملاحظة".into(),
        ..Default::default()
    });
    let third = more.write_extras(second.clone()).unwrap();
    let offset = |b: &[u8]| {
        TmoFile::parse(b.to_vec())
            .unwrap()
            .entry(ChunkType::FILE, 1)
            .unwrap()
            .offset
    };
    assert_eq!(offset(&second), offset(&third));
    let back = Document::from_file(&TmoFile::parse(third.clone()).unwrap()).unwrap();
    assert_eq!(back, more);
    // Taking everything away again.
    let fourth = doc.write_extras(third).unwrap();
    let back = Document::from_file(&TmoFile::parse(fourth).unwrap()).unwrap();
    assert!(back.attachments.is_empty() && back.annotations.is_empty());
}

#[test]
fn colours_are_srgb_or_cmyk() {
    use tmo_core::model::{is_valid_color, Color};
    assert_eq!(
        Color::parse("#C62828"),
        Some(Color::Rgb(0xC6, 0x28, 0x28, 255))
    );
    assert_eq!(
        Color::parse("#C6282880"),
        Some(Color::Rgb(0xC6, 0x28, 0x28, 0x80))
    );
    assert_eq!(
        Color::parse("cmyk(0, 100,100 ,0)"),
        Some(Color::Cmyk(0, 100, 100, 0))
    );
    assert_eq!(Color::Cmyk(0, 100, 100, 0).to_hex(), "#FF0000");
    assert_eq!(Color::Cmyk(0, 0, 0, 100).to_hex(), "#000000");
    for bad in [
        "",
        "red",
        "#FFF",
        "cmyk(0,0,0)",
        "cmyk(0,0,0,0,0)",
        "cmyk(101,0,0,0)",
        "cmyk(-1,0,0,0)",
        "cmyk(1.5,0,0,0)",
        "cmyk(,0,0,0)",
        "CMYK(0,0,0,0)",
        "cmyk(0,0,0,0",
    ] {
        assert!(!is_valid_color(bad), "{bad}");
    }
}

fn field(id: &str, name: &str, kind: FieldKind) -> Block {
    Block::Field {
        id: id.into(),
        name: name.into(),
        field: kind,
        label: format!("سؤال {name}"),
        options: if kind == FieldKind::Choice {
            vec!["نعم".into(), "لا".into()]
        } else {
            Vec::new()
        },
        required: false,
        max_length: if kind == FieldKind::Text {
            Some(5)
        } else {
            None
        },
        width: None,
        style: Default::default(),
    }
}

fn form_doc() -> Document {
    let mut doc = sample_doc();
    doc.content.blocks.extend([
        field("f1", "name", FieldKind::Text),
        field("f2", "agree", FieldKind::Checkbox),
        field("f3", "answer", FieldKind::Choice),
        field("f4", "notes", FieldKind::Multiline),
    ]);
    doc
}

#[test]
fn form_answers_are_a_new_revision_and_must_fit_their_fields() {
    let doc = form_doc();
    let first = doc.to_bytes().unwrap();

    let mut filled = doc.clone();
    filled.set_field("name", "محمد").unwrap();
    filled.set_field("agree", "yes").unwrap();
    filled.set_field("answer", "نعم").unwrap();
    filled.set_field("notes", "سطر\nثان").unwrap();
    let second = filled.write_extras(first.clone()).unwrap();
    assert!(second.starts_with(&first), "earlier bytes are not touched");
    let back = Document::from_file(&TmoFile::parse(second.clone()).unwrap()).unwrap();
    assert_eq!(back.form["agree"], FormValue::Bool(true));
    assert_eq!(back.form["notes"], FormValue::Text("سطر\nثان".into()));
    assert_eq!(back, filled);

    // Clearing a field takes it out; nothing left, no chunk left.
    let mut cleared = back.clone();
    for n in ["name", "agree", "answer", "notes"] {
        cleared.set_field(n, "").unwrap();
    }
    let third = cleared.write_extras(second).unwrap();
    let back = Document::from_file(&TmoFile::parse(third).unwrap()).unwrap();
    assert!(back.form.is_empty());

    // What does not fit is refused, whatever way it got there.
    let mut d = doc.clone();
    assert!(d.set_field("nope", "x").is_err(), "no such field");
    assert!(d.set_field("name", "ستة أحرف").is_err(), "over max_length");
    assert!(
        d.set_field("name", "a\nb").is_err(),
        "line break in one line"
    );
    assert!(d.set_field("agree", "maybe").is_err(), "not yes or no");
    assert!(d.set_field("answer", "ربما").is_err(), "not an option");
    d.form.insert("agree".into(), FormValue::Text("yes".into()));
    assert!(d.to_bytes().is_err(), "text in a checkbox");
    let mut d = doc.clone();
    d.form.insert("ghost".into(), FormValue::Bool(true));
    assert!(d.to_bytes().is_err(), "value for a missing field");
}

#[test]
fn fields_need_unique_names_and_sensible_settings() {
    let mut doc = form_doc();
    doc.content
        .blocks
        .push(field("f5", "name", FieldKind::Text));
    assert!(doc.to_bytes().is_err(), "two fields with one name");

    let mut doc = form_doc();
    if let Block::Field { options, .. } = &mut doc.content.blocks[4] {
        options.clear();
    }
    assert!(doc.to_bytes().is_err(), "a choice with no options");

    let mut doc = form_doc();
    if let Block::Field { options, .. } = &mut doc.content.blocks[2] {
        options.push("x".into());
    }
    assert!(doc.to_bytes().is_err(), "options on a checkbox");

    let mut doc = form_doc();
    if let Block::Field { name, .. } = &mut doc.content.blocks[2] {
        name.clear();
    }
    assert!(doc.to_bytes().is_err(), "a field with no name");
}
