// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use tmo_core::model::*;
use tmo_core::Document;
use tmo_pdf::{to_pdf, PdfError, PdfOptions};

const FONT: &[u8] = include_bytes!("../../../fonts/NotoNaskhArabic-Regular.ttf");

fn fixed() -> Document {
    let fonts =
        tmo_text::FontStack::new(vec![tmo_text::Font::from_bytes(FONT.to_vec(), 0).unwrap()])
            .unwrap();
    let mut doc = Document::new(
        Manifest::new("ar", Direction::Rtl),
        Content {
            page: None,
            blocks: vec![
                Block::Heading {
                    style: Default::default(),
                    id: "h".into(),
                    level: 1,
                    content: vec![Span::plain("تقرير مشروع TMO")],
                },
                Block::Paragraph {
                    style: Default::default(),
                    id: "p".into(),
                    content: vec![Span::plain(
                        "نص عربي ثابت مع English وأرقام 2026، يتكرر حتى ينقسم. ".repeat(6),
                    )],
                },
                Block::List {
                    style: Default::default(),
                    id: "l".into(),
                    ordered: false,
                    items: vec![vec![Block::Paragraph {
                        style: Default::default(),
                        id: "li".into(),
                        content: vec![Span::plain("عنصر")],
                    }]],
                },
            ],
        },
    );
    doc.meta = Some(Metadata {
        title: Some("عنوان المستند".into()),
        authors: vec!["محمد حسين".into()],
        ..Default::default()
    });
    tmo_layout::typeset(&doc, &fonts, &tmo_layout::LayoutOptions::a4()).unwrap()
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn hex16(s: &str) -> String {
    s.encode_utf16().map(|u| format!("{u:04X}")).collect()
}

/// Every stream, inflated when compressed.
fn streams(pdf: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = find(&pdf[at..], b"stream\n") {
        let start = at + i + 7;
        let end = start + find(&pdf[start..], b"\nendstream").unwrap();
        let dict_start = pdf[..start].windows(2).rposition(|w| w == b"<<").unwrap();
        let raw = &pdf[start..end];
        if find(&pdf[dict_start..start], b"FlateDecode").is_some() {
            out.push(miniz_oxide::inflate::decompress_to_vec_zlib(raw).unwrap());
        } else {
            out.push(raw.to_vec());
        }
        at = end + 10;
    }
    out
}

#[test]
fn writes_a_well_formed_pdf() {
    let pdf = to_pdf(&fixed(), &PdfOptions::default()).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7\n"));
    assert!(pdf.ends_with(b"%%EOF\n"));

    // The cross-reference table points at every object.
    let sx = find(&pdf, b"startxref\n").unwrap() + 10;
    let xref: usize = std::str::from_utf8(&pdf[sx..])
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(pdf[xref..].starts_with(b"xref\n0 "));
    let table = std::str::from_utf8(&pdf[xref..]).unwrap();
    let mut lines = table.lines().skip(1);
    let count: usize = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    lines.next(); // object 0
    for n in 1..count {
        let off: usize = lines.next().unwrap()[..10].parse().unwrap();
        let head = format!("{n} 0 obj\n");
        assert!(pdf[off..].starts_with(head.as_bytes()), "object {n}");
    }
}

#[test]
fn is_tagged_with_metadata_fonts_and_bookmarks() {
    let pdf = to_pdf(&fixed(), &PdfOptions::default()).unwrap();
    let has = |s: &str| find(&pdf, s.as_bytes()).is_some();
    assert!(has("/MarkInfo << /Marked true >>"));
    assert!(has("/StructTreeRoot"));
    // Printed at actual size, on paper of the page's size.
    assert!(has("/PrintScaling /None"));
    assert!(has("/PickTrayByPDFSize true"));
    for role in [
        "/S /Document",
        "/S /H1",
        "/S /P",
        "/S /L",
        "/S /LI",
        "/S /LBody",
    ] {
        assert!(has(role), "{role}");
    }
    assert!(has(&format!("/Lang <FEFF{}>", hex16("ar"))));
    assert!(has(&format!("/Title <FEFF{}>", hex16("عنوان المستند"))));
    assert!(has(&format!("/Author <FEFF{}>", hex16("محمد حسين"))));
    assert!(has("/Subtype /CIDFontType2"));
    assert!(has("+NotoNaskhArabic"));
    assert!(has("/Type /Outlines"));
    assert!(has(&format!("/Title <FEFF{}>", hex16("تقرير مشروع TMO"))));
    assert!(has(&format!(
        "/Producer <FEFF{}>",
        hex16(tmo_pdf::PRODUCER)
    )));
    // Bullets are decoration.
    let contents: Vec<String> = streams(&pdf)
        .into_iter()
        .map(|s| String::from_utf8_lossy(&s).into_owned())
        .collect();
    assert!(contents.iter().any(|c| c.contains("/Artifact BMC")));
    assert!(contents.iter().any(|c| c.contains("/MCID 0")));
}

#[test]
fn to_unicode_covers_every_character_of_the_text() {
    let doc = fixed();
    let pdf = to_pdf(&doc, &PdfOptions::default()).unwrap();
    let cmap = streams(&pdf)
        .into_iter()
        .map(|s| String::from_utf8_lossy(&s).into_owned())
        .find(|s| s.contains("beginbfchar"))
        .unwrap();
    let mut mapped = String::new();
    for line in cmap
        .lines()
        .filter(|l| l.starts_with('<') && l.contains("> <"))
    {
        let dst = line.split("> <").nth(1).unwrap().trim_end_matches('>');
        let units: Vec<u16> = (0..dst.len())
            .step_by(4)
            .map(|i| u16::from_str_radix(&dst[i..i + 4], 16).unwrap())
            .collect();
        mapped.push_str(&String::from_utf16(&units).unwrap());
    }
    // Bullets are decoration, drawn but never part of the text.
    assert!(!mapped.contains('•'));
    for c in doc.content.plain_text().chars() {
        if !c.is_whitespace() && c != '•' {
            assert!(mapped.contains(c), "{c:?} has no ToUnicode entry");
        }
    }
}

#[test]
fn carries_the_original_tmo_and_optional_actual_text() {
    let doc = fixed();
    let original = doc.to_bytes().unwrap();
    let opts = PdfOptions {
        attach: Some(("تقرير.tmo", &original)),
        actual_text: true,
        fields: None,
    };
    let pdf = to_pdf(&doc, &opts).unwrap();
    assert!(find(&pdf, b"/EmbeddedFiles").is_some());
    assert!(find(&pdf, b"/AFRelationship /Source").is_some());
    assert!(find(&pdf, &original).is_some(), "attached byte for byte");
    let contents: String = streams(&pdf)
        .into_iter()
        .map(|s| String::from_utf8_lossy(&s).into_owned())
        .collect();
    assert!(contents.contains(&format!("/ActualText <FEFF{}>", hex16("تقرير مشروع TMO"))));

    let plain = to_pdf(&doc, &PdfOptions::default()).unwrap();
    assert!(find(&plain, b"/EmbeddedFiles").is_none());
}

#[test]
fn reflow_documents_are_refused() {
    let doc = Document::new(Manifest::new("en", Direction::Ltr), Content::default());
    assert!(matches!(
        to_pdf(&doc, &PdfOptions::default()),
        Err(PdfError::NotFixed)
    ));
}

#[test]
fn images_become_tagged_xobjects() {
    let png = include_bytes!("data/tiny.png").to_vec();
    let jpg = include_bytes!("data/tiny.jpg").to_vec();
    let webp = include_bytes!("data/tiny.webp").to_vec();
    // A PNG whose header is fine but whose pixels are not.
    let mut broken = png[..33].to_vec();
    broken.extend(b"\0\0\0\x04IDATjunk\0\0\0\0");
    let fonts =
        tmo_text::FontStack::new(vec![tmo_text::Font::from_bytes(FONT.to_vec(), 0).unwrap()])
            .unwrap();
    let blocks = (1..=4)
        .map(|n| Block::Image {
            place: Default::default(),
            caption: Vec::new(),
            style: Default::default(),
            id: format!("i{n}"),
            image: n,
            alt: format!("صورة {n}"),
            width: Some(3000),
        })
        .collect();
    let mut doc = Document::new(
        Manifest::new("ar", Direction::Rtl),
        Content { page: None, blocks },
    );
    doc.images = [(1, png), (2, jpg.clone()), (3, webp), (4, broken)].into();
    let fixed = tmo_layout::typeset(&doc, &fonts, &tmo_layout::LayoutOptions::a4()).unwrap();
    let pdf = to_pdf(&fixed, &PdfOptions::default()).unwrap();
    let text = String::from_utf8_lossy(&pdf);

    for n in 1..=4 {
        assert!(
            text.contains(&format!("/Im{n} ")),
            "image {n} in the resources"
        );
    }
    assert_eq!(
        text.matches("/Subtype /Image").count(),
        6,
        "4 images + 2 masks"
    );
    assert_eq!(text.matches("/SMask").count(), 2, "PNG and WebP keep alpha");
    assert!(text.contains("/DCTDecode"), "JPEG is embedded as is");
    assert!(find(&pdf, &jpg).is_some());
    assert!(text.contains("/Width 4 /Height 2"));
    assert!(text.contains("/Width 3 /Height 2"));
    assert!(
        text.contains("/Width 1 /Height 1"),
        "a broken image becomes a grey pixel"
    );

    // Each is drawn inside a /Figure with its description.
    let page = streams(&pdf)
        .into_iter()
        .find(|s| find(s, b"/Im1 Do").is_some())
        .unwrap();
    let page = String::from_utf8_lossy(&page);
    assert_eq!(page.matches("/Figure <<").count(), 4);
    assert!(text.contains("/S /Figure"));
    assert!(text.contains(&format!("/Alt <FEFF{}>", hex16("صورة 1"))));
}

#[test]
fn attached_files_and_annotations_are_kept() {
    let mut doc = fixed();
    doc.attachments.insert(
        1,
        tmo_core::Attachment::new("بيانات.csv", b"a,b\n1,2\n".to_vec()),
    );
    doc.annotations = vec![
        tmo_core::Annotation {
            id: "n1".into(),
            kind: tmo_core::AnnotationKind::Highlight,
            block: "p".into(),
            range: Some([0, 7]),
            text: "مهم".into(),
            author: Some("محمد".into()),
            ..Default::default()
        },
        tmo_core::Annotation {
            id: "n2".into(),
            block: "p".into(),
            text: "موافق".into(),
            reply_to: Some("n1".into()),
            ..Default::default()
        },
    ];
    let pdf = to_pdf(&doc, &PdfOptions::default()).unwrap();
    assert!(find(&pdf, b"/EmbeddedFiles").is_some());
    assert!(find(&pdf, b"/Subtype /text#2Fcsv").is_some());
    assert!(find(&pdf, b"a,b\n1,2\n").is_some());
    assert!(find(&pdf, b"/AFRelationship /Supplement").is_some());
    assert!(find(&pdf, b"/Subtype /Highlight").is_some());
    assert!(find(&pdf, b"/QuadPoints [").is_some());
    assert!(find(&pdf, b"/IRT ").is_some());
    assert!(find(&pdf, format!("/Contents <FEFF{}>", hex16("مهم")).as_bytes()).is_some());
    assert!(find(&pdf, b"/Annots [").is_some());
    // Nothing set to open or run.
    assert!(find(&pdf, b"/OpenAction").is_none());
    assert!(find(&pdf, b"/JavaScript").is_none());
    assert!(find(&pdf, b"/Launch").is_none());
}

#[test]
fn drawings_become_vector_paths_in_a_figure() {
    let fonts =
        tmo_text::FontStack::new(vec![tmo_text::Font::from_bytes(FONT.to_vec(), 0).unwrap()])
            .unwrap();
    let doc = Document::new(
        Manifest::new("ar", Direction::Rtl),
        Content {
            page: None,
            blocks: vec![Block::Drawing {
                id: "d".into(),
                width: 20_000,
                height: 10_000,
                shapes: vec![
                    Shape {
                        d: "M 0 0 L 20000 0 L 20000 10000 Z".into(),
                        fill: Some("#C62828".into()),
                        stroke: None,
                        stroke_width: None,
                        even_odd: false,
                    },
                    Shape {
                        d: "M 0 5000 Q 10000 0 20000 5000".into(),
                        fill: None,
                        stroke: Some("#0969DA".into()),
                        stroke_width: Some(300),
                        even_odd: false,
                    },
                ],
                alt: "مثلث ومنحنى".into(),
                caption: vec![],
                style: Default::default(),
            }],
        },
    );
    let fixed = tmo_layout::typeset(&doc, &fonts, &tmo_layout::LayoutOptions::a4()).unwrap();
    let pdf = to_pdf(&fixed, &PdfOptions::default()).unwrap();
    let all: Vec<u8> = streams(&pdf).concat();
    let text = String::from_utf8_lossy(&all);
    assert!(text.contains(" m\n") && text.contains(" l\n"), "lines");
    assert!(text.contains(" c\n"), "the curve became a cubic");
    assert!(text.contains("\nf\n") && text.contains("\nS\n"));
    assert!(text.contains("/Figure << /MCID"));
    assert!(find(&pdf, b"/Type /Pages").is_some());
}

#[test]
fn cmyk_colours_stay_cmyk_in_the_pdf() {
    let fonts =
        tmo_text::FontStack::new(vec![tmo_text::Font::from_bytes(FONT.to_vec(), 0).unwrap()])
            .unwrap();
    let doc = Document::new(
        Manifest::new("ar", Direction::Rtl),
        Content {
            page: None,
            blocks: vec![Block::Paragraph {
                style: Default::default(),
                id: "p".into(),
                content: vec![Span::with(
                    "طباعة",
                    Mark::Color {
                        color: "cmyk(0, 100, 100, 0)".into(),
                    },
                )],
            }],
        },
    );
    let fixed = tmo_layout::typeset(&doc, &fonts, &tmo_layout::LayoutOptions::a4()).unwrap();
    let pdf = to_pdf(&fixed, &PdfOptions::default()).unwrap();
    let text = String::from_utf8_lossy(&streams(&pdf).concat()).into_owned();
    assert!(text.contains("0 1 1 0 k\n"), "{text}");
}

#[test]
fn form_fields_become_acroform_widgets_with_their_answers() {
    let fonts =
        tmo_text::FontStack::new(vec![tmo_text::Font::from_bytes(FONT.to_vec(), 0).unwrap()])
            .unwrap();
    let field = |id: &str, name: &str, kind: FieldKind| Block::Field {
        id: id.into(),
        name: name.into(),
        field: kind,
        label: format!("سؤال {name}"),
        options: if kind == FieldKind::Choice {
            vec!["أ".into(), "ب".into()]
        } else {
            Vec::new()
        },
        required: name == "one",
        max_length: if kind == FieldKind::Text {
            Some(30)
        } else {
            None
        },
        width: None,
        style: Default::default(),
    };
    let mut doc = Document::new(
        Manifest::new("ar", Direction::Rtl),
        Content {
            page: None,
            blocks: vec![
                field("f1", "one", FieldKind::Text),
                field("f2", "two", FieldKind::Checkbox),
                field("f3", "three", FieldKind::Choice),
            ],
        },
    );
    doc.set_field("one", "محمد").unwrap();
    doc.set_field("two", "yes").unwrap();
    let fixed = tmo_layout::typeset(&doc, &fonts, &tmo_layout::LayoutOptions::a4()).unwrap();
    let pdf = to_pdf(&fixed, &PdfOptions::default()).unwrap();
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/AcroForm << /Fields ["));
    assert!(text.contains("/NeedAppearances true"));
    assert_eq!(text.matches("/Subtype /Widget").count(), 3);
    assert!(text.contains("/FT /Tx") && text.contains("/FT /Btn") && text.contains("/FT /Ch"));
    assert!(
        text.contains(&format!("/V <FEFF{}>", hex16("محمد"))),
        "the typed answer"
    );
    assert!(text.contains("/V /Yes /AS /Yes"), "the ticked box");
    assert!(text.contains("/MaxLen 30"));
    // Required: bit 2 of the flags; a combo box: bit 18.
    assert!(text.contains("/Ff 2 >>") && text.contains("/Ff 131072 >>"));
    // No script of any kind.
    assert!(!text.contains("/JavaScript") && !text.contains("/JS "));
}

#[test]
fn answers_are_drawn_into_their_fields_so_every_reader_shows_them() {
    let fonts =
        tmo_text::FontStack::new(vec![tmo_text::Font::from_bytes(FONT.to_vec(), 0).unwrap()])
            .unwrap();
    let field = |id: &str, name: &str, kind: FieldKind| Block::Field {
        id: id.into(),
        name: name.into(),
        field: kind,
        label: name.into(),
        options: if kind == FieldKind::Choice {
            vec!["القاهرة".into(), "أسوان".into()]
        } else {
            Vec::new()
        },
        required: false,
        max_length: None,
        width: None,
        style: Default::default(),
    };
    let mut doc = Document::new(
        Manifest::new("ar", Direction::Rtl),
        Content {
            page: None,
            blocks: vec![
                field("f1", "name", FieldKind::Text),
                field("f2", "city", FieldKind::Choice),
                field("f3", "long", FieldKind::Text),
                field("f4", "notes", FieldKind::Multiline),
                field("f5", "empty", FieldKind::Text),
            ],
        },
    );
    doc.set_field("name", "محمد").unwrap();
    doc.set_field("city", "أسوان").unwrap();
    doc.set_field("long", &"كلمة طويلة ".repeat(14)).unwrap();
    doc.set_field("notes", &"سطر بعد سطر من الملاحظات ".repeat(12))
        .unwrap();
    let fixed = tmo_layout::typeset(&doc, &fonts, &tmo_layout::LayoutOptions::a4()).unwrap();

    let answers = tmo_layout::shape_answers(&fixed, &fonts);
    let keys: Vec<&str> = answers.runs.keys().map(String::as_str).collect();
    assert_eq!(keys, ["f1", "f2", "f3", "f4"], "empty answers draw nothing");
    let boxes: std::collections::HashMap<&str, &FieldItem> = fixed.layout.as_ref().unwrap().pages
        [0]
    .items
    .iter()
    .filter_map(|i| match i {
        Item::Field(f) => Some((f.block.as_str(), f)),
        _ => None,
    })
    .collect();
    let width = |runs: &[GlyphItem]| {
        let left = runs.iter().map(|g| g.x).min().unwrap();
        let right = runs
            .iter()
            .map(|g| g.x + g.glyphs.last().map_or(0, |gl| gl.1) + g.size)
            .max()
            .unwrap();
        (left, right)
    };
    // Right-aligned in a right-to-left document, inside the box.
    let (l, r) = width(&answers.runs["f1"]);
    assert!(l > boxes["f1"].w / 2 && r <= boxes["f1"].w + answers.runs["f1"][0].size);
    // A long answer is made smaller; a multi-line one keeps several lines.
    let size = |id: &str| answers.runs[id][0].size;
    assert!(size("f3") < size("f1"));
    let lines: std::collections::BTreeSet<i32> = answers.runs["f4"].iter().map(|g| g.y).collect();
    assert!(lines.len() > 1);
    assert!(lines.iter().all(|&y| y < boxes["f4"].h));

    let looks = tmo_pdf::FieldLooks {
        fonts: answers.fonts,
        runs: answers.runs,
    };
    let opts = PdfOptions {
        fields: Some(&looks),
        ..Default::default()
    };
    let pdf = to_pdf(&fixed, &opts).unwrap();
    let text = String::from_utf8_lossy(&pdf);
    // Every text and choice field has its own look, so readers need no
    // fonts of their own.
    assert!(text.contains("/NeedAppearances false"));
    assert_eq!(text.matches("/AP << /N ").count(), 5);
    let looks: Vec<String> = streams(&pdf)
        .into_iter()
        .map(|s| String::from_utf8_lossy(&s).into_owned())
        .filter(|s| s.starts_with("/Tx BMC"))
        .collect();
    assert_eq!(looks.len(), 5);
    assert_eq!(looks.iter().filter(|s| s.contains(" Do")).count(), 4);
    assert!(looks.iter().any(|s| s == "/Tx BMC\nEMC"), "the empty field");
    assert!(text.contains(&format!("/V <FEFF{}>", hex16("أسوان"))));
    assert!(!text.contains("/JavaScript") && !text.contains("/JS "));
}
