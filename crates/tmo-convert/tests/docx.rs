// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use std::io::Write;

use tmo_convert::{docx, markdown, DocOptions};
use tmo_core::model::{Align, Block, Content, Direction, Mark, SimpleMark, Span, VAlign};

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A minimal .docx: the document body plus optional extra parts, wired up
/// with relationships.
fn build(body: &str, extra: &[(&str, &str, String)]) -> Vec<u8> {
    build_with_media(body, extra, &[])
}

/// [`build`], plus binary media parts: (relationship id, target under
/// word/, bytes).
fn build_with_media(
    body: &str,
    extra: &[(&str, &str, String)],
    media: &[(&str, &str, &[u8])],
) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (_, target, bytes) in media {
        zip.start_file(format!("word/{target}"), opts).unwrap();
        zip.write_all(bytes).unwrap();
    }
    let mut put = |name: &str, text: &str| {
        zip.start_file(name, opts).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    };
    put(
        "_rels/.rels",
        &format!(
            r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#
        ),
    );
    let mut rels = String::new();
    for (i, (kind, target, text)) in extra.iter().enumerate() {
        if *kind == "core" {
            put(target, text);
            continue;
        }
        if *kind == "hyperlink" {
            rels.push_str(&format!(
                r#"<Relationship Id="{text}" Type="{REL}/hyperlink" Target="{target}" TargetMode="External"/>"#
            ));
            continue;
        }
        rels.push_str(&format!(
            r#"<Relationship Id="x{i}" Type="{REL}/{kind}" Target="{target}"/>"#
        ));
        put(&format!("word/{target}"), text);
    }
    for (id, target, _) in media {
        rels.push_str(&format!(
            r#"<Relationship Id="{id}" Type="{REL}/image" Target="{target}"/>"#
        ));
    }
    put(
        "word/_rels/document.xml.rels",
        &format!(
            r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
        ),
    );
    put(
        "word/document.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document {W}><w:body>{body}<w:sectPr/></w:body></w:document>"#
        ),
    );
    zip.finish().unwrap().into_inner()
}

fn p(runs: &str) -> String {
    format!("<w:p>{runs}</w:p>")
}

fn r(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn styled(style: &str, runs: &str) -> String {
    format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr>{runs}</w:p>"#)
}

fn styles() -> (&'static str, &'static str, String) {
    (
        "styles",
        "styles.xml",
        format!(
            r#"<w:styles {W}>
              <w:docDefaults><w:rPrDefault><w:rPr><w:lang w:val="en-US" w:bidi="ar-EG"/></w:rPr></w:rPrDefault></w:docDefaults>
              <w:style w:type="paragraph" w:styleId="1"><w:name w:val="heading 1"/></w:style>
              <w:style w:type="paragraph" w:styleId="Sub"><w:name w:val="My Subheading"/><w:basedOn w:val="Base2"/></w:style>
              <w:style w:type="paragraph" w:styleId="Base2"><w:name w:val="base two"/><w:pPr><w:outlineLvl w:val="1"/></w:pPr></w:style>
              <w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/></w:style>
              <w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/></w:style>
              <w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Source Code"/></w:style>
              <w:style w:type="paragraph" w:styleId="ListBullet"><w:name w:val="List Bullet"/><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style>
              <w:style w:type="paragraph" w:styleId="H2Num"><w:name w:val="heading 2"/><w:pPr><w:numPr><w:numId w:val="2"/></w:numPr></w:pPr></w:style>
              <w:style w:type="character" w:styleId="Strong"><w:name w:val="Strong"/><w:rPr><w:b/><w:bCs/></w:rPr></w:style>
            </w:styles>"#
        ),
    )
}

fn numbering() -> (&'static str, &'static str, String) {
    (
        "numbering",
        "numbering.xml",
        format!(
            r#"<w:numbering {W}>
              <w:abstractNum w:abstractNumId="10">
                <w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl>
                <w:lvl w:ilvl="1"><w:numFmt w:val="decimal"/></w:lvl>
              </w:abstractNum>
              <w:abstractNum w:abstractNumId="20"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum>
              <w:abstractNum w:abstractNumId="30"><w:lvl w:ilvl="0"><w:numFmt w:val="none"/></w:lvl></w:abstractNum>
              <w:num w:numId="1"><w:abstractNumId w:val="10"/></w:num>
              <w:num w:numId="2"><w:abstractNumId w:val="20"/></w:num>
              <w:num w:numId="3"><w:abstractNumId w:val="30"/></w:num>
            </w:numbering>"#
        ),
    )
}

fn numbered(num: u32, level: u32, runs: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr></w:pPr>{runs}</w:p>"#
    )
}

fn texts(blocks: &[Block]) -> Vec<String> {
    blocks
        .iter()
        .map(|b| b.own_text().unwrap_or_default())
        .collect()
}

fn marks_of(span: &Span) -> Vec<SimpleMark> {
    let mut m: Vec<SimpleMark> = span
        .marks
        .iter()
        .filter_map(|m| match m {
            Mark::Simple(s) => Some(*s),
            _ => None,
        })
        .collect();
    m.sort_by_key(|s| format!("{s:?}"));
    m
}

fn spans(block: &Block) -> &[Span] {
    match block {
        Block::Paragraph { content, .. } | Block::Heading { content, .. } => content,
        other => panic!("not a paragraph: {other:?}"),
    }
}

/// Content as JSON without block ids and styling (which Markdown cannot
/// hold), with each span's marks sorted.
fn shape(content: &Content) -> serde_json::Value {
    fn strip(v: &mut serde_json::Value) {
        // A table cell with settings becomes its list of blocks.
        if let serde_json::Value::Object(map) = v {
            if !map.contains_key("type") {
                if let Some(blocks) = map.remove("blocks") {
                    *v = blocks;
                }
            }
        }
        match v {
            serde_json::Value::Object(map) => {
                for key in ["id", "style", "page", "widths", "header_rows", "border"] {
                    map.remove(key);
                }
                if let Some(serde_json::Value::Array(marks)) = map.get_mut("marks") {
                    marks.retain(|m| {
                        !["color", "highlight", "size", "font"]
                            .iter()
                            .any(|k| m.get(k).is_some())
                    });
                    marks.sort_by_key(|m| m.to_string());
                    if marks.is_empty() {
                        map.remove("marks");
                    }
                }
                map.values_mut().for_each(strip);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(content).unwrap();
    strip(&mut v);
    v
}

#[test]
fn word_file_from_pandoc_matches_its_markdown_source() {
    let md: String = include_str!("../../../examples/report-ar.md")
        .lines()
        .filter(|l| !l.starts_with("!["))
        .map(|l| format!("{l}\n"))
        .collect();
    let bytes = include_bytes!("data/report-ar-pandoc.docx");
    assert!(docx::sniff(bytes));
    let from_word = docx::to_content(bytes).unwrap();
    let from_md = markdown::to_content(&md);
    assert_eq!(shape(&from_word), shape(&from_md));

    let doc = docx::to_document(bytes, &DocOptions::default()).unwrap();
    assert_eq!(doc.manifest.dir, Direction::Rtl);
    assert_eq!(doc.manifest.lang, "ar");
    assert_eq!(
        doc.meta.unwrap().title.as_deref(),
        Some("تقرير مشروع TMO"),
        "title falls back to the first heading"
    );
}

#[test]
fn headings_from_styles_outline_levels_and_title() {
    let body = [
        styled("Title", &r("العنوان")),
        styled("1", &r("مقدمة")),
        styled("Sub", &r("فرعي")),
        styled("H2Num", &r("عنوان مرقم")),
        r#"<w:p><w:pPr><w:outlineLvl w:val="2"/></w:pPr><w:r><w:t>مستوى ثالث</w:t></w:r></w:p>"#
            .into(),
        p(&r("فقرة")),
    ]
    .concat();
    let c = docx::to_content(&build(&body, &[styles(), numbering()])).unwrap();
    let levels: Vec<Option<u8>> = c
        .blocks
        .iter()
        .map(|b| match b {
            Block::Heading { level, .. } => Some(*level),
            _ => None,
        })
        .collect();
    assert_eq!(levels, [Some(1), Some(1), Some(2), Some(2), Some(3), None]);
}

#[test]
fn run_formatting_links_and_complex_script_bold() {
    let body = p(&[
        r#"<w:r><w:rPr><w:bCs/></w:rPr><w:t>عريض</w:t></w:r>"#,
        r#"<w:r><w:rPr><w:bCs/></w:rPr><w:t xml:space="preserve"> latin </w:t></w:r>"#,
        r#"<w:r><w:rPr><w:i/><w:u w:val="single"/></w:rPr><w:t>u</w:t></w:r>"#,
        r#"<w:r><w:rPr><w:strike/></w:rPr><w:t>s</w:t></w:r>"#,
        r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:t>2</w:t></w:r>"#,
        r#"<w:r><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/></w:rPr><w:t>code</w:t></w:r>"#,
        r#"<w:r><w:rPr><w:rStyle w:val="Strong"/></w:rPr><w:t>strong</w:t></w:r>"#,
        r#"<w:r><w:rPr><w:rStyle w:val="Strong"/><w:b w:val="0"/><w:bCs w:val="0"/></w:rPr><w:t>x</w:t></w:r>"#,
        r#"<w:hyperlink r:id="L1"><w:r><w:t>رابط</w:t></w:r></w:hyperlink>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> HYPERLINK "https://iegy.net" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>حقل</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>7</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
    ]
    .concat());
    let extra = [
        styles(),
        ("hyperlink", "https://example.com/a b", "L1".to_string()),
    ];
    let c = docx::to_content(&build(&body, &extra)).unwrap();
    let s = spans(&c.blocks[0]);
    let find = |t: &str| {
        s.iter()
            .find(|x| x.text == t)
            .unwrap_or_else(|| panic!("{t}: {s:?}"))
    };
    use SimpleMark::*;
    assert_eq!(marks_of(find("عريض")), [Bold], "bCs applies to Arabic");
    assert_eq!(marks_of(find(" latin ")), [], "but not to Latin text");
    assert_eq!(marks_of(find("u")), [Italic, Underline]);
    assert_eq!(marks_of(find("s")), [Strike]);
    assert_eq!(marks_of(find("2")), [Sup]);
    assert_eq!(marks_of(find("code")), [Code]);
    assert_eq!(marks_of(find("strong")), [Bold], "character style");
    assert_eq!(
        find("رابط").marks,
        [Mark::Link {
            link: "https://example.com/a b".into()
        }]
    );
    assert_eq!(
        find("حقل").marks,
        [Mark::Link {
            link: "https://iegy.net".into()
        }]
    );
    assert_eq!(
        marks_of(find("x")),
        [],
        "direct formatting turns the style's bold off"
    );
    assert!(
        c.plain_text().contains("حقل7"),
        "field results kept, codes dropped"
    );
    assert!(!c.plain_text().contains("PAGE"));
}

#[test]
fn nested_mixed_lists_and_style_numbering() {
    let body = [
        numbered(1, 0, &r("أ")),
        numbered(1, 1, &r("أ-1")),
        numbered(1, 1, &r("أ-2")),
        numbered(1, 0, &r("ب")),
        styled("ListBullet", &r("ج")),
        numbered(2, 0, &r("واحد")),
        numbered(3, 0, &r("بدون ترقيم ظاهر")),
        p(&r("بعد")),
    ]
    .concat();
    let c = docx::to_content(&build(&body, &[styles(), numbering()])).unwrap();
    let Block::List {
        ordered: false,
        items,
        ..
    } = &c.blocks[0]
    else {
        panic!("{:?}", c.blocks[0])
    };
    assert_eq!(items.len(), 3);
    assert_eq!(texts(&items[0][..1]), ["أ"]);
    let Block::List {
        ordered: true,
        items: inner,
        ..
    } = &items[0][1]
    else {
        panic!("{:?}", items[0])
    };
    assert_eq!(inner.len(), 2);
    assert_eq!(texts(&items[2]), ["ج"]);
    let Block::List {
        ordered: true,
        items,
        ..
    } = &c.blocks[1]
    else {
        panic!("{:?}", c.blocks[1])
    };
    assert_eq!(texts(&items[0]), ["واحد"]);
    assert_eq!(texts(&c.blocks[2..]), ["بدون ترقيم ظاهر", "بعد"]);
}

#[test]
fn tables_with_merged_cells_nested_tables_quotes_and_code() {
    let tc = |inner: &str| format!("<w:tc>{inner}</w:tc>");
    let nested = format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", tc(&p(&r("داخلي"))));
    let spanned = format!(
        r#"<w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr>{}</w:tc>"#,
        p(&r("مدمجة"))
    );
    let body = [
        format!(
            "<w:tbl><w:tr>{spanned}{}</w:tr><w:tr>{}{}{}</w:tr></w:tbl>",
            tc(&p(&r("ج"))),
            tc(&p(&r("1"))),
            tc(&nested),
            tc("<w:p/>"),
        ),
        styled("Quote", &r("اقتباس 1")),
        styled("Quote", &r("اقتباس 2")),
        styled("Code", &r("fn main() {")),
        styled("Code", &r("}")),
    ]
    .concat();
    let c = docx::to_content(&build(&body, &[styles()])).unwrap();
    let Block::Table { rows, .. } = &c.blocks[0] else {
        panic!()
    };
    assert_eq!(rows[0].len(), 2, "a cell spanning two columns");
    assert_eq!(rows[0][0].colspan, 2);
    assert_eq!(texts(&rows[0][1].blocks), ["ج"]);
    let Block::Table { rows: inner, .. } = &rows[1][1].blocks[0] else {
        panic!("{:?}", rows[1])
    };
    assert_eq!(texts(&inner[0][0].blocks), ["داخلي"]);
    assert!(rows[1][2].blocks.is_empty());
    let Block::Quote { blocks, .. } = &c.blocks[1] else {
        panic!()
    };
    assert_eq!(texts(blocks), ["اقتباس 1", "اقتباس 2"]);
    let Block::Code { text, .. } = &c.blocks[2] else {
        panic!()
    };
    assert_eq!(text, "fn main() {\n}");
    assert_eq!(c.blocks.len(), 3);
}

#[test]
fn breaks_images_text_boxes_notes_and_tracked_changes() {
    let footnotes = (
        "footnotes",
        "footnotes.xml",
        format!(
            r#"<w:footnotes {W}>
              <w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>
              <w:footnote w:id="1"><w:p><w:r><w:t>المصدر</w:t></w:r></w:p></w:footnote>
            </w:footnotes>"#
        ),
    );
    let body = [
        p(&format!(
            "{}<w:r><w:br/></w:r>{}<w:r><w:br w:type=\"page\"/></w:r>{}",
            r("سطر"),
            r("سطر ثان"),
            r("بعد الفاصل")
        )),
        p(r#"<w:r><w:drawing><wp:inline><wp:docPr id="1" name="Picture 1" descr="شعار المشروع"/><a:graphic><a:graphicData><a:blip r:embed="img"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#),
        p(r#"<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:anchor><wps:txbx><w:txbxContent><w:p><w:r><w:t>داخل مربع</w:t></w:r></w:p></w:txbxContent></wps:txbx></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent><w:p><w:r><w:t>داخل مربع</w:t></w:r></w:p></w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent></w:r>"#),
        p(&format!(
            "{}<w:r><w:footnoteReference w:id=\"1\"/></w:r><w:del><w:r><w:delText>محذوف</w:delText></w:r></w:del><w:ins><w:r><w:t> مضاف</w:t></w:r></w:ins>",
            r("نص")
        )),
        "<w:p/><w:p><w:r><w:t xml:space=\"preserve\">   </w:t></w:r></w:p>".into(),
    ]
    .concat();
    let c = docx::to_content(&build(&body, &[footnotes])).unwrap();
    let kinds: Vec<&str> = c
        .blocks
        .iter()
        .map(|b| match b {
            Block::Paragraph { .. } => "p",
            Block::PageBreak { .. } => "break",
            Block::Image { .. } => "image",
            Block::Footnote { .. } => "note",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["p", "break", "p", "image", "p", "p", "note"]);
    assert_eq!(c.blocks[0].own_text().unwrap(), "سطر\nسطر ثان");
    let Block::Image { alt, .. } = &c.blocks[3] else {
        panic!()
    };
    assert_eq!(alt, "شعار المشروع");
    assert_eq!(
        c.blocks[4].own_text().unwrap(),
        "داخل مربع",
        "text box read once"
    );
    let note_ref = spans(&c.blocks[5]);
    assert_eq!(c.blocks[5].own_text().unwrap(), "نص1 مضاف");
    assert_eq!(marks_of(&note_ref[1]), [SimpleMark::Sup]);
    assert!(note_ref[1]
        .marks
        .contains(&Mark::Note { note: "fn1".into() }));
    let Block::Footnote { id, blocks, .. } = &c.blocks[6] else {
        panic!()
    };
    assert_eq!(id, "fn1");
    assert_eq!(blocks[0].own_text().unwrap(), "المصدر");
    c.validate().unwrap();
}

#[test]
fn metadata_language_and_direction() {
    let core = (
        "core",
        "docProps/core.xml",
        r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/"><dc:title>دليل الاستخدام</dc:title><dc:creator>محمد حسين; فريق TMO</dc:creator><dc:subject>توثيق</dc:subject><cp:keywords>pdf، عربي, tmo</cp:keywords><dcterms:created>2026-01-02T03:04:05Z</dcterms:created></cp:coreProperties>"#.to_string(),
    );
    // RTL paragraphs without any Arabic letters still make an RTL document.
    let body = [
        r#"<w:p><w:pPr><w:bidi/></w:pPr><w:r><w:t>Hello</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:bidi/></w:pPr><w:r><w:t>World</w:t></w:r></w:p>"#,
    ]
    .concat();
    let doc = docx::to_document(&build(&body, &[core, styles()]), &DocOptions::default()).unwrap();
    assert_eq!(doc.manifest.dir, Direction::Rtl);
    assert_eq!(
        doc.manifest.lang, "ar-EG",
        "the document's complex-script language"
    );
    let meta = doc.meta.unwrap();
    assert_eq!(meta.title.as_deref(), Some("دليل الاستخدام"));
    assert_eq!(meta.authors, ["محمد حسين", "فريق TMO"]);
    assert_eq!(meta.subject.as_deref(), Some("توثيق"));
    assert_eq!(meta.keywords, ["pdf", "عربي", "tmo"]);
    assert_eq!(meta.created.as_deref(), Some("2026-01-02T03:04:05Z"));

    // Options win over the document.
    let opts = DocOptions {
        dir: Some(Direction::Ltr),
        title: Some("Override".into()),
        ..Default::default()
    };
    let doc = docx::to_document(&build(&p(&r("نص عربي")), &[styles()]), &opts).unwrap();
    assert_eq!(doc.manifest.dir, Direction::Ltr);
    assert_eq!(doc.manifest.lang, "en-US");
    assert_eq!(doc.meta.unwrap().title.as_deref(), Some("Override"));

    // Without bidi paragraphs, the letters decide.
    let doc = docx::to_document(
        &build(&p(&r("نص عربي طويل فيه some words")), &[]),
        &DocOptions::default(),
    )
    .unwrap();
    assert_eq!(doc.manifest.dir, Direction::Rtl);
    assert_eq!(doc.manifest.lang, "ar");
}

#[test]
fn bad_input_is_an_error_not_a_panic() {
    let legacy = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
    assert!(matches!(
        docx::to_content(&legacy),
        Err(docx::DocxError::Legacy)
    ));
    assert!(matches!(
        docx::to_content(b"hello"),
        Err(docx::DocxError::NotZip(_))
    ));

    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("hello.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    let not_word = zip.finish().unwrap().into_inner();
    let err = docx::to_content(&not_word).unwrap_err();
    assert!(matches!(err, docx::DocxError::Missing(_)), "{err}");

    // Entity expansion ("billion laughs") is refused outright.
    let evil = r#"<?xml version="1.0"?><!DOCTYPE d [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;">]><w:document xmlns:w="x"><w:body><w:p><w:r><w:t>&b;</w:t></w:r></w:p></w:body></w:document>"#;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file(
        "word/document.xml",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(evil.as_bytes()).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    assert!(matches!(
        docx::to_content(&bytes),
        Err(docx::DocxError::Xml(..))
    ));

    // Deep nesting stops at a limit instead of overflowing the stack.
    let deep =
        "<w:tbl><w:tr><w:tc>".repeat(500) + &p(&r("x")) + &"</w:tc></w:tr></w:tbl>".repeat(500);
    let c = docx::to_content(&build(&deep, &[])).unwrap();
    assert!(!c.plain_text().contains('x'));
}

#[test]
fn markdown_round_trip_of_imported_word() {
    let bytes = include_bytes!("data/report-ar-pandoc.docx");
    let c = docx::to_content(bytes).unwrap();
    let back = markdown::to_content(&markdown::from_content(&c));
    assert_eq!(shape(&back), shape(&c));
}

/// A 4×2 red PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x7f, 0xa8, 0x7d,
    0x63, 0x00, 0x00, 0x00, 0x12, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x38, 0x21, 0x27, 0xf7,
    0x1f, 0x19, 0x33, 0xa0, 0x0b, 0x00, 0x00, 0x0f, 0x35, 0x10, 0x19, 0x9b, 0xa8, 0x07, 0xf4, 0x00,
    0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn pictures_are_carried_over_with_their_width() {
    let pic = |id: &str, cx: u64, descr: &str| {
        p(&format!(
            r#"<w:r><w:drawing><wp:inline><wp:extent cx="{cx}" cy="1"/><wp:docPr id="1" name="p" descr="{descr}"/><a:graphic><a:graphicData><a:blip r:embed="{id}"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
        ))
    };
    let body = [
        pic("logo", 1_800_000, "شعار"),    // 5 cm
        pic("logo", 914_400, "مرة تانية"), // 1 inch: same picture again
        pic("bad", 914_400, "مش صورة"),
        pic("gone", 914_400, "مش موجودة"),
    ]
    .concat();
    let media: &[(&str, &str, &[u8])] = &[
        ("logo", "media/image1.png", PNG),
        ("bad", "media/image2.gif", b"GIF89a"),
    ];
    let bytes = build_with_media(&body, &[], media);

    let doc = docx::to_document(&bytes, &DocOptions::default()).unwrap();
    assert_eq!(doc.images.len(), 1, "the same picture is stored once");
    assert_eq!(doc.images[&1], PNG);
    let images: Vec<(u32, &str, Option<i32>)> = doc
        .content
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Image {
                image, alt, width, ..
            } => Some((*image, alt.as_str(), *width)),
            _ => None,
        })
        .collect();
    assert_eq!(
        images,
        [
            (1, "شعار", Some(14_173)),
            (1, "مرة تانية", Some(7_200)),
            // The size Word gave is kept, for when the picture is added.
            (0, "مش صورة", Some(7_200)),
            (0, "مش موجودة", Some(7_200)),
        ]
    );
    doc.validate().unwrap();
    let file = doc.to_bytes().unwrap();
    let back = tmo_core::Document::from_file(&tmo_core::TmoFile::parse(file).unwrap()).unwrap();
    assert_eq!(back.images, doc.images);

    // Content only: no pictures are read.
    let c = docx::to_content(&bytes).unwrap();
    assert!(c
        .blocks
        .iter()
        .all(|b| matches!(b, Block::Image { image: 0, .. })));

    // Writing it back to Markdown names the files.
    let (md, files) = markdown::from_document(&doc);
    assert!(md.contains("![شعار](<image-1.png>)"), "{md}");
    assert!(md.contains("![مش صورة]()"), "{md}");
    assert_eq!(files["image-1.png"].data, PNG);
    assert_eq!(files["image-1.png"].width, Some(14_173));
}

#[test]
fn colors_sizes_alignment_spacing_merges_and_page_setup() {
    let run = |props: &str, text: &str| {
        format!(r#"<w:r><w:rPr>{props}</w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>"#)
    };
    let para = format!(
        r#"<w:p><w:pPr><w:bidi/><w:jc w:val="center"/><w:spacing w:before="240" w:after="120" w:line="360" w:lineRule="auto"/><w:ind w:right="720" w:firstLine="360"/><w:shd w:val="clear" w:fill="E3F2FD"/></w:pPr>{}{}{}</w:p>"#,
        run(r#"<w:color w:val="C00000"/>"#, "أحمر "),
        run(
            r#"<w:highlight w:val="yellow"/><w:szCs w:val="32"/>"#,
            "مظلل"
        ),
        run(r#"<w:color w:val="auto"/>"#, " عادي"),
    );
    let tc =
        |props: &str, text: &str| format!("<w:tc><w:tcPr>{props}</w:tcPr>{}</w:tc>", p(&r(text)));
    let table = format!(
        r#"<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="8" w:color="1F4E79"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:trPr><w:tblHeader/></w:trPr>{}{}</w:tr><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>"#,
        tc("", "أ"),
        tc("", "ب"),
        tc(
            r#"<w:vMerge w:val="restart"/><w:vAlign w:val="center"/>"#,
            "طويلة"
        ),
        tc(r#"<w:shd w:val="clear" w:fill="FFE0B2"/>"#, "ج"),
        tc("<w:vMerge/>", ""),
        tc("", "د"),
    );
    let sect = r#"<w:sectPr><w:headerReference w:type="default" r:id="x1"/><w:footerReference w:type="default" r:id="x2"/><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1000" w:bottom="1200" w:left="800" w:right="1600"/><w:cols w:num="2" w:space="400"/><w:bidi/></w:sectPr>"#;
    let header = format!(r#"<w:hdr {W}>{}</w:hdr>"#, p(&r("رأس")));
    let footer = format!(
        r#"<w:ftr {W}><w:p><w:r><w:t xml:space="preserve">صفحة </w:t></w:r><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p></w:ftr>"#
    );
    let bytes = build(
        &format!("{para}{table}{sect}"),
        &[
            styles(),
            ("header", "header1.xml", header),
            ("footer", "footer1.xml", footer),
        ],
    );
    let c = docx::to_content(&bytes).unwrap();

    let Block::Paragraph { content, style, .. } = &c.blocks[0] else {
        panic!("{:?}", c.blocks[0])
    };
    assert_eq!(style.align, Some(Align::Center));
    assert_eq!(
        (style.space_before, style.space_after),
        (Some(1200), Some(600))
    );
    assert_eq!(style.line_height, Some(150));
    // In a bidi paragraph Word swaps left and right: "right" is the end.
    assert_eq!((style.indent_start, style.indent_end), (None, Some(3600)));
    assert_eq!(style.first_line, Some(1800));
    assert_eq!(style.background.as_deref(), Some("#E3F2FD"));
    assert!(content[0].marks.contains(&Mark::Color {
        color: "#C00000".into()
    }));
    assert!(content[1].marks.contains(&Mark::Highlight {
        highlight: "#FFFF00".into()
    }));
    assert!(content[1].marks.contains(&Mark::Size { size: 1600 }));
    assert!(content[2].marks.is_empty());

    let Block::Table {
        rows,
        widths,
        header_rows,
        border,
        ..
    } = &c.blocks[1]
    else {
        panic!("{:?}", c.blocks[1])
    };
    assert_eq!(widths.as_deref(), Some(&[2000, 4000][..]));
    assert_eq!(*header_rows, 1);
    let border = border.as_ref().unwrap();
    assert_eq!((border.width, border.color.as_str()), (100, "#1F4E79"));
    assert_eq!(rows[1][0].rowspan, 2);
    assert_eq!(rows[1][0].valign, Some(VAlign::Middle));
    assert_eq!(rows[1][1].background.as_deref(), Some("#FFE0B2"));
    assert_eq!(rows[2].len(), 1, "the merged cell is left out");

    let page = c.page.as_ref().unwrap();
    assert_eq!((page.width, page.height), (Some(84190), Some(59530)));
    let m = page.margins.unwrap();
    assert_eq!((m.top, m.bottom, m.start, m.end), (5000, 6000, 8000, 4000));
    assert_eq!((page.columns, page.column_gap), (Some(2), Some(2000)));
    assert_eq!(texts(&page.header), ["رأس"]);
    let Block::Paragraph { content, .. } = &page.footer[0] else {
        panic!()
    };
    assert_eq!(content[1].marks, [Mark::Simple(SimpleMark::Page)]);
    c.validate().unwrap();
}
