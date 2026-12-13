// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use tmo_core::model::*;
use tmo_core::{Document, TmoFile};
use tmo_layout::{typeset, LayoutOptions};
use tmo_text::{Font, FontStack};

const FONT: &[u8] = include_bytes!("../../../fonts/NotoNaskhArabic-Regular.ttf");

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

/// The start of a PNG file: enough for its size to be read.
fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    data.extend(width.to_be_bytes());
    data.extend(height.to_be_bytes());
    data.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    data
}

fn image(id: &str, image: u32, width: Option<i32>) -> Block {
    Block::Image {
        id: id.into(),
        image,
        alt: "وصف".into(),
        width,
    }
}

#[test]
fn images_keep_their_shape_fit_the_page_and_are_centred() {
    let mut src = doc(
        Direction::Rtl,
        vec![
            image("natural", 1, None),
            image("wide", 1, Some(1_000_000)),
            image("tall", 2, None),
            image("missing", 0, None),
        ],
    );
    src.images.insert(1, png_header(400, 200));
    src.images.insert(2, png_header(100, 10_000));
    let opts = LayoutOptions::a4();
    let fixed = typeset(&src, &fonts(), &opts).unwrap();
    fixed.validate().unwrap();
    assert_eq!(fixed.images, src.images, "images are carried over");

    let area_w = opts.page_width - 2 * opts.margin;
    let content_h = opts.page_height - 2 * opts.margin;
    let pages = &fixed.layout.as_ref().unwrap().pages;
    let items: Vec<(usize, &ImageItem)> = pages
        .iter()
        .enumerate()
        .flat_map(|(n, p)| {
            p.items.iter().filter_map(move |i| match i {
                Item::Image(im) => Some((n, im)),
                _ => None,
            })
        })
        .collect();
    assert_eq!(items.len(), 3, "the missing image becomes a placeholder");

    // 400 px at 96 dpi = 30000 tu, centred.
    let (_, natural) = items[0];
    assert_eq!((natural.w, natural.h), (30_000, 15_000));
    assert_eq!(natural.x, opts.margin + (area_w - 30_000) / 2);
    assert_eq!(natural.block.as_deref(), Some("natural"));

    // Wider than the page: shrunk to the text width.
    let (_, wide) = items[1];
    assert_eq!((wide.x, wide.w, wide.h), (opts.margin, area_w, area_w / 2));

    // Taller than a page: shrunk to one page, on a page of its own.
    let (page, tall) = items[2];
    assert_eq!(page, 1);
    assert_eq!((tall.y, tall.h), (opts.margin, content_h));
    assert_eq!(tall.w, content_h / 100);

    // The placeholder is a shaded box with the description in it.
    let last = &pages[pages.len() - 1].items;
    assert!(last
        .iter()
        .any(|i| matches!(i, Item::Rect(r) if r.w == area_w)));
    assert!(glyph_items(&fixed)
        .iter()
        .any(|(n, g)| *n == pages.len() - 1 && g.block.is_none()));
}

#[test]
fn named_papers_and_landscape() {
    use tmo_layout::LayoutOptions;
    let a4 = LayoutOptions::paper("A4").unwrap();
    assert_eq!((a4.page_width, a4.page_height), LayoutOptions::A4);
    let wide = LayoutOptions::paper("a4-landscape").unwrap();
    assert_eq!(
        (wide.page_width, wide.page_height),
        (LayoutOptions::A4.1, LayoutOptions::A4.0)
    );
    let a5 = LayoutOptions::paper("a5").unwrap();
    assert_eq!(
        (a5.page_width, a5.page_height, a5.margin),
        (41953, 59528, 4252)
    );
    for name in LayoutOptions::PAPERS {
        let p = LayoutOptions::paper(name).unwrap();
        assert!(p.page_width < p.page_height, "{name} is portrait");
        assert!(LayoutOptions::paper(&format!("{name}-landscape")).is_some());
    }
    assert!(LayoutOptions::paper("a6").is_none());
    assert!(LayoutOptions::paper("landscape").is_none());
}
