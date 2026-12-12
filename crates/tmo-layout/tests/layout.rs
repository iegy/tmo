// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use tmo_core::model::*;
use tmo_core::{Document, TmoFile};
use tmo_layout::{typeset, LayoutOptions};
use tmo_text::{Font, FontStack};

const FONT: &[u8] = include_bytes!("../../tmo-text/tests/fonts/NotoNaskhArabic-Regular.ttf");

fn fonts() -> FontStack {
    FontStack::new(vec![Font::from_bytes(FONT.to_vec(), 0).unwrap()]).unwrap()
}

fn para(id: &str, text: &str) -> Block {
    Block::Paragraph {
        id: id.into(),
        content: vec![Span::plain(text)],
    }
}

fn doc(dir: Direction, blocks: Vec<Block>) -> Document {
    let lang = if dir == Direction::Rtl { "ar" } else { "en" };
    Document::new(Manifest::new(lang, dir), Content { blocks })
}

fn glyph_items(doc: &Document) -> Vec<(usize, &GlyphItem)> {
    doc.layout
        .as_ref()
        .unwrap()
        .pages
        .iter()
        .enumerate()
        .flat_map(|(n, p)| {
            p.items.iter().filter_map(move |i| match i {
                Item::Glyphs(g) => Some((n, g)),
                _ => None,
            })
        })
        .collect()
}

#[test]
fn produces_a_valid_fixed_document_that_round_trips() {
    let src = doc(
        Direction::Rtl,
        vec![
            Block::Heading {
                id: "h".into(),
                level: 1,
                content: vec![Span::plain("عنوان المستند")],
            },
            para("p", "فقرة عربية قصيرة مع English و 2026."),
        ],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    assert_eq!(fixed.manifest.profile, Profile::Fixed);
    assert_eq!(fixed.manifest.page_count, Some(1));
    assert_eq!(fixed.content, src.content, "content is kept as is");

    let bytes = fixed.to_bytes().unwrap();
    let file = TmoFile::parse(bytes.clone()).unwrap();
    file.verify_all().unwrap();
    assert_eq!(Document::from_file(&file).unwrap(), fixed);

    // Same input, same bytes.
    let again = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    assert_eq!(again.to_bytes().unwrap(), bytes);
}

#[test]
fn embeds_a_small_font_subset_with_remapped_glyphs() {
    let src = doc(Direction::Rtl, vec![para("p", "سلام")]);
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    assert_eq!(fixed.fonts.len(), 1);
    let subset = &fixed.fonts[&1];
    assert!(
        subset.len() < FONT.len() / 10,
        "subset is {} bytes",
        subset.len()
    );

    let count = glyph_count(subset);
    for (_, g) in glyph_items(&fixed) {
        assert_eq!(g.font, 1);
        for &(id, _, _) in &g.glyphs {
            assert!(id < count, "glyph {id} not in subset of {count} glyphs");
        }
    }

    let mut opts = LayoutOptions::a4();
    opts.subset_fonts = false;
    let full = typeset(&src, &fonts(), &opts).unwrap();
    assert_eq!(full.fonts[&1].len(), FONT.len());
}

/// Number of glyphs in a font, read from its `maxp` table.
fn glyph_count(data: &[u8]) -> u16 {
    let num_tables = u16::from_be_bytes([data[4], data[5]]) as usize;
    for i in 0..num_tables {
        let rec = &data[12 + i * 16..12 + (i + 1) * 16];
        if &rec[0..4] == b"maxp" {
            let off = u32::from_be_bytes(rec[8..12].try_into().unwrap()) as usize;
            return u16::from_be_bytes([data[off + 4], data[off + 5]]);
        }
    }
    panic!("no maxp table");
}

#[test]
fn every_text_block_is_laid_out_with_valid_clusters() {
    let src = doc(
        Direction::Rtl,
        vec![
            para("a", "الفقرة الأولى"),
            Block::List {
                id: "l".into(),
                ordered: false,
                items: vec![vec![para("i1", "بند أول")], vec![para("i2", "بند ثان")]],
            },
            Block::Code {
                id: "c".into(),
                text: "let x = 1;\nprint(x)".into(),
                lang: None,
            },
        ],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    let items = glyph_items(&fixed);
    for id in ["a", "i1", "i2", "c"] {
        assert!(
            items.iter().any(|(_, g)| g.block.as_deref() == Some(id)),
            "block {id} was not laid out"
        );
    }
    // Bullets and page numbers are decoration, not text.
    let decorations = items.iter().filter(|(_, g)| g.block.is_none()).count();
    assert_eq!(decorations, 3, "two bullets and one page number");
    // `validate` checks every cluster against the block's text.
    fixed.validate().unwrap();
}

#[test]
fn arabic_is_right_aligned_and_english_left_aligned() {
    let opts = LayoutOptions::a4();
    let src = doc(Direction::Rtl, vec![para("ar", "سلام"), para("en", "Hello")]);
    let fixed = typeset(&src, &fonts(), &opts).unwrap();
    let items = glyph_items(&fixed);
    let x_of = |id: &str| {
        items
            .iter()
            .find(|(_, g)| g.block.as_deref() == Some(id))
            .unwrap()
            .1
            .x
    };
    assert_eq!(x_of("en"), opts.margin, "English starts at the left margin");
    assert!(
        x_of("ar") > opts.page_width / 2,
        "a short Arabic line sits at the right edge"
    );
}

#[test]
fn long_documents_flow_onto_more_pages_in_order() {
    let opts = LayoutOptions::a4();
    let text = "هذا سطر طويل من النص العربي نستخدمه لملء الصفحات واختبار الانتقال بينها بشكل صحيح ";
    let blocks: Vec<Block> = (0..60)
        .map(|i| para(&format!("p{i}"), &text.repeat(3)))
        .collect();
    let fixed = typeset(&doc(Direction::Rtl, blocks), &fonts(), &opts).unwrap();
    let pages = fixed.layout.as_ref().unwrap().pages.len();
    assert!(pages > 3, "got {pages} pages");
    assert_eq!(fixed.manifest.page_count, Some(pages as u32));

    let mut last = (0usize, 0usize, i32::MIN);
    for (page, g) in glyph_items(&fixed) {
        let Some(block) = &g.block else { continue };
        let n: usize = block[1..].parse().unwrap();
        // Text stays inside the margins.
        assert!(
            g.y <= opts.page_height - opts.margin,
            "baseline below margin"
        );
        assert!(g.y >= opts.margin);
        // Blocks appear in document order, top to bottom on each page.
        assert!((page, n) >= (last.0, last.1), "block p{n} out of order");
        if page == last.0 && n == last.1 {
            assert!(g.y >= last.2);
        }
        last = (page, n, g.y);
    }
}

#[test]
fn page_break_starts_a_new_page() {
    let src = doc(
        Direction::Ltr,
        vec![
            para("a", "one"),
            Block::PageBreak { id: "br".into() },
            para("b", "two"),
        ],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    let items = glyph_items(&fixed);
    let page_of = |id: &str| {
        items
            .iter()
            .find(|(_, g)| g.block.as_deref() == Some(id))
            .unwrap()
            .0
    };
    assert_eq!(page_of("a"), 0);
    assert_eq!(page_of("b"), 1);
}

#[test]
fn rtl_tables_put_the_first_column_on_the_right() {
    let cell = |id: &str, t: &str| vec![para(id, t)];
    let src = doc(
        Direction::Rtl,
        vec![Block::Table {
            id: "t".into(),
            rows: vec![vec![cell("c1", "أول"), cell("c2", "ثان")]],
        }],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    let items = glyph_items(&fixed);
    let x_of = |id: &str| {
        items
            .iter()
            .find(|(_, g)| g.block.as_deref() == Some(id))
            .unwrap()
            .1
            .x
    };
    assert!(x_of("c1") > x_of("c2"));
}

#[test]
fn letter_paper_and_empty_documents() {
    let fixed = typeset(
        &doc(Direction::Ltr, vec![]),
        &fonts(),
        &LayoutOptions::letter(),
    )
    .unwrap();
    let pages = &fixed.layout.as_ref().unwrap().pages;
    assert_eq!(pages.len(), 1);
    assert_eq!((pages[0].width, pages[0].height), LayoutOptions::LETTER);
}
