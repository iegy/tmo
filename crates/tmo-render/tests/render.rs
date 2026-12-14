// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use tmo_core::model::*;
use tmo_core::Document;
use tmo_render::{document_to_html, outline, page_count, page_to_svg, text_layers, RenderError};

const FONT: &[u8] = include_bytes!("../../../fonts/NotoNaskhArabic-Regular.ttf");

fn fixed() -> Document {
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
                content: vec![Span::plain("مرحبا")],
            }],
        },
    );
    tmo_layout::typeset(&doc, &fonts, &tmo_layout::LayoutOptions::a4()).unwrap()
}

#[test]
fn renders_pages_from_embedded_fonts_only() {
    let doc = fixed();
    assert_eq!(page_count(&doc), 1);
    let svg = page_to_svg(&doc, 0).unwrap();
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains(" d=\"M"), "glyph outlines are drawn");
    assert!(
        svg.contains("<use href=\"#g1-"),
        "glyphs reuse their outlines"
    );
    assert!(svg.contains("width=\"595.28pt\""));
    let html = document_to_html(&doc).unwrap();
    assert!(html.contains("dir=\"rtl\""));
}

#[test]
fn errors() {
    let doc = fixed();
    assert!(matches!(
        page_to_svg(&doc, 5),
        Err(RenderError::NoSuchPage(6))
    ));
    let reflow = Document::new(Manifest::new("en", Direction::Ltr), Content::default());
    assert!(matches!(
        page_to_svg(&reflow, 0),
        Err(RenderError::NotFixed)
    ));
    let mut broken = fixed();
    broken.fonts.insert(1, b"garbage".to_vec());
    assert!(matches!(
        page_to_svg(&broken, 0),
        Err(RenderError::BadFont(1))
    ));
}

fn long_doc() -> Document {
    let fonts =
        tmo_text::FontStack::new(vec![tmo_text::Font::from_bytes(FONT.to_vec(), 0).unwrap()])
            .unwrap();
    let para =
        "هذا نص عربي طويل يتكرر عدة مرات حتى ينقسم على أكثر من سطر واحد في الصفحة. ".repeat(12);
    let doc = Document::new(
        Manifest::new("ar", Direction::Rtl),
        Content {
            page: None,
            blocks: vec![
                Block::Heading {
                    style: Default::default(),
                    id: "h".into(),
                    level: 1,
                    content: vec![Span::plain("عنوان")],
                },
                Block::Paragraph {
                    style: Default::default(),
                    id: "p".into(),
                    content: vec![Span::plain(para)],
                },
                Block::Code {
                    style: Default::default(),
                    id: "c".into(),
                    text: "fn main() {\n    println!(\"hi\");\n}".into(),
                    lang: None,
                },
            ],
        },
    );
    tmo_layout::typeset(&doc, &fonts, &tmo_layout::LayoutOptions::a4()).unwrap()
}

#[test]
fn text_layer_lines_join_back_into_the_block_text() {
    let doc = long_doc();
    let layers = text_layers(&doc).unwrap();
    assert_eq!(layers.len(), page_count(&doc));
    let lines: Vec<_> = layers.iter().flatten().collect();
    for id in ["h", "p", "c"] {
        let mut mine: Vec<_> = lines.iter().filter(|l| l.block == id).collect();
        mine.sort_by_key(|l| l.start);
        let joined: String = mine.iter().map(|l| l.text.as_str()).collect();
        let block = doc
            .content
            .blocks
            .iter()
            .find(|b| b.id() == id)
            .unwrap()
            .own_text()
            .unwrap();
        assert_eq!(joined, block, "block {id}");
    }
    let para: Vec<_> = lines.iter().filter(|l| l.block == "p").collect();
    assert!(para.len() > 3, "the paragraph wraps");
    assert!(para.iter().all(|l| l.rtl && l.width > 0 && l.height > 0));
    // Every drawn character has a box inside its line.
    for l in &lines {
        assert_eq!(l.boxes.len(), l.text.chars().count());
        for (c, b) in l.text.chars().zip(&l.boxes) {
            if c != '\n' && b != &[0, 0] {
                assert!(
                    b[0] >= l.x && b[1] <= l.x + l.width && b[0] <= b[1],
                    "{c} {b:?}"
                );
            }
        }
        assert!(l.boxes.iter().any(|b| b[1] > b[0]));
    }
    // In right-to-left text, later words sit further left.
    let first = para[0];
    let chars: Vec<char> = first.text.chars().collect();
    let pos = |i: usize| first.boxes[i][0];
    let second_word = chars.iter().position(|&c| c == ' ').unwrap() + 1;
    assert!(pos(second_word) < pos(0));
    let code: Vec<_> = lines.iter().filter(|l| l.block == "c").collect();
    assert_eq!(code.len(), 3);
    assert!(code.iter().all(|l| !l.rtl));
    // Lines of the paragraph go down the page.
    for w in para.windows(2) {
        assert!(w[1].top > w[0].top);
    }
}

#[test]
fn outline_lists_headings_with_their_page() {
    let doc = long_doc();
    let o = outline(&doc).unwrap();
    assert_eq!(o.len(), 1);
    assert_eq!(o[0].text, "عنوان");
    assert_eq!(o[0].page, 0);
    assert!(o[0].top > 0);
}

#[test]
fn images_are_drawn_with_their_description() {
    // A 4×2 PNG.
    let png = include_bytes!("../../tmo-pdf/tests/data/tiny.png").to_vec();
    let fonts =
        tmo_text::FontStack::new(vec![tmo_text::Font::from_bytes(FONT.to_vec(), 0).unwrap()])
            .unwrap();
    let mut doc = Document::new(
        Manifest::new("ar", Direction::Rtl),
        Content {
            page: None,
            blocks: vec![Block::Image {
                place: Default::default(),
                caption: Vec::new(),
                style: Default::default(),
                id: "i".into(),
                image: 1,
                alt: "شعار \"TMO\" <الرسمي>".into(),
                width: None,
            }],
        },
    );
    doc.images.insert(1, png.clone());
    let doc = tmo_layout::typeset(&doc, &fonts, &tmo_layout::LayoutOptions::a4()).unwrap();
    let svg = page_to_svg(&doc, 0).unwrap();
    let start = svg.find("<image ").expect("an <image> element");
    let tag = &svg[start..start + svg[start..].find("/>").unwrap()];
    assert!(
        tag.contains("width=\"3\" height=\"1.5\""),
        "4×2 px at 96 dpi is 3×1.5 pt: {tag}"
    );
    assert!(tag.contains("role=\"img\""));
    assert!(
        tag.contains("aria-label=\"شعار &quot;TMO&quot; &lt;الرسمي&gt;\""),
        "{tag}"
    );
    use base64_check::encode;
    assert!(tag.contains(&format!("href=\"data:image/png;base64,{}\"", encode(&png))));
    assert!(!tag.contains("rotate"));

    // A turned picture turns about its centre.
    let mut turned = doc.clone();
    turned.layout.as_mut().unwrap().pages[0]
        .items
        .iter_mut()
        .for_each(|i| {
            if let tmo_core::model::Item::Image(im) = i {
                im.rotate = 90;
            }
        });
    let svg = page_to_svg(&turned, 0).unwrap();
    assert!(svg.contains("transform=\"rotate(90 "), "{svg}");
}

/// A plain base64 encoder, to check the renderer's.
mod base64_check {
    pub fn encode(data: &[u8]) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in data.chunks(3) {
            let n = c
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
            for i in 0..4 {
                out.push(if i <= c.len() {
                    T[(n >> (18 - 6 * i) & 63) as usize] as char
                } else {
                    '='
                });
            }
        }
        out
    }
}
