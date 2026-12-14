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
        style: Default::default(),
        id: id.into(),
        content: vec![Span::plain(text)],
    }
}

fn doc(dir: Direction, blocks: Vec<Block>) -> Document {
    let lang = if dir == Direction::Rtl { "ar" } else { "en" };
    Document::new(Manifest::new(lang, dir), Content { page: None, blocks })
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
                style: Default::default(),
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
                style: Default::default(),
                id: "l".into(),
                ordered: false,
                items: vec![vec![para("i1", "بند أول")], vec![para("i2", "بند ثان")]],
            },
            Block::Code {
                style: Default::default(),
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
            Block::PageBreak {
                page: None,
                id: "br".into(),
            },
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
    let cell = |id: &str, t: &str| Cell::new(vec![para(id, t)]);
    let src = doc(
        Direction::Rtl,
        vec![Block::Table {
            border: None,
            header_rows: 0,
            style: Default::default(),
            widths: None,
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
        place: Default::default(),
        caption: Vec::new(),
        style: Default::default(),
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

fn styled(id: &str, spans: Vec<Span>, style: BlockStyle) -> Block {
    Block::Paragraph {
        id: id.into(),
        content: spans,
        style,
    }
}

fn span(text: &str, marks: Vec<Mark>) -> Span {
    Span {
        text: text.into(),
        marks,
    }
}

fn rects(doc: &Document, page: usize) -> Vec<&RectItem> {
    doc.layout.as_ref().unwrap().pages[page]
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Rect(r) => Some(r),
            _ => None,
        })
        .collect()
}

#[test]
fn spans_keep_their_color_size_and_weight_and_words_still_join() {
    let src = doc(
        Direction::Rtl,
        vec![styled(
            "p",
            vec![
                span("كلمة ", vec![]),
                span(
                    "حمراء",
                    vec![Mark::Color {
                        color: "#C62828".into(),
                    }],
                ),
                span(" و", vec![]),
                span("كبيرة", vec![Mark::Size { size: 2400 }]),
                span(" و", vec![]),
                span(
                    "عريضة",
                    vec![
                        Mark::Simple(SimpleMark::Bold),
                        Mark::Simple(SimpleMark::Italic),
                    ],
                ),
                span(
                    " وتحتها خط",
                    vec![
                        Mark::Simple(SimpleMark::Underline),
                        Mark::Highlight {
                            highlight: "#FFF59D".into(),
                        },
                    ],
                ),
            ],
            BlockStyle::default(),
        )],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    fixed.validate().unwrap();
    let items = glyph_items(&fixed);
    assert!(items.iter().any(|(_, g)| g.color == "#C62828"));
    assert!(items.iter().any(|(_, g)| g.size == 2400));
    let bold = items.iter().find(|(_, g)| g.bold > 0).unwrap().1;
    assert_eq!(bold.slant, 200);
    // Highlight behind the text, underline in the text color.
    let rs = rects(&fixed, 0);
    assert!(rs.iter().any(|r| r.fill == "#FFF59D"));
    assert!(rs.iter().any(|r| r.fill == LayoutOptions::a4().text_color));
    // The big word sets the line: the second line would start lower.
    let size12 = items.iter().find(|(_, g)| g.size == 1200).unwrap().1;
    assert_eq!(
        size12.y,
        items.iter().find(|(_, g)| g.size == 2400).unwrap().1.y
    );
}

#[test]
fn alignment_and_indents_move_lines() {
    let long = "سطر طويل من الكلمات العربية ".repeat(12);
    let make = |align| {
        styled(
            "p",
            vec![Span::plain(&long)],
            BlockStyle {
                align: Some(align),
                ..Default::default()
            },
        )
    };
    let opts = LayoutOptions::a4();
    let right = opts.page_width - opts.margin;
    let edges = |align| {
        let fixed = typeset(&doc(Direction::Rtl, vec![make(align)]), &fonts(), &opts).unwrap();
        let mut items = glyph_items(&fixed);
        items.retain(|(_, g)| g.block.is_some());
        // The last line is short, so it shows the alignment.
        let last_y = items.last().unwrap().1.y;
        let line: Vec<_> = items.iter().filter(|(_, g)| g.y == last_y).collect();
        let lo = line.iter().map(|(_, g)| g.x).min().unwrap();
        let hi = line
            .iter()
            .map(|(_, g)| g.x + g.glyphs.last().unwrap().1)
            .max()
            .unwrap();
        (lo, hi, items.last().unwrap().1.x)
    };
    let (start_lo, start_hi, _) = edges(Align::Start);
    let (end_lo, _, _) = edges(Align::End);
    let (centre_lo, _, _) = edges(Align::Center);
    let (just_lo, just_hi, _) = edges(Align::Justify);
    assert!(
        right - start_hi < 1200,
        "Arabic starts on the right: {start_hi} {right}"
    );
    assert!(end_lo - opts.margin < 200, "end is the left side");
    assert!(centre_lo > end_lo && centre_lo < start_lo);
    // The last line of a justified paragraph is set like the start.
    assert_eq!((just_lo, just_hi), (start_lo, start_hi));

    let indented = styled(
        "p",
        vec![Span::plain(&long)],
        BlockStyle {
            indent_start: Some(3000),
            first_line: Some(2000),
            ..Default::default()
        },
    );
    let fixed = typeset(&doc(Direction::Rtl, vec![indented]), &fonts(), &opts).unwrap();
    let items = glyph_items(&fixed);
    let right_edge = |y: i32| {
        items
            .iter()
            .filter(|(_, g)| g.y == y)
            .map(|(_, g)| g.x + g.glyphs.iter().map(|gl| gl.1).max().unwrap())
            .max()
            .unwrap()
    };
    let first = right_edge(items[0].1.y);
    let second = right_edge(items.iter().find(|(_, g)| g.y > items[0].1.y).unwrap().1.y);
    assert!(first < right - 5000 && first > right - 6400, "{first}");
    assert!(second < right - 3000 && second > right - 4400, "{second}");
}

#[test]
fn backgrounds_spacing_and_line_height() {
    let shaded = styled(
        "a",
        vec![Span::plain("فقرة مظللة")],
        BlockStyle {
            background: Some("#E3F2FD".into()),
            space_after: Some(4000),
            line_height: Some(200),
            ..Default::default()
        },
    );
    let fixed = typeset(
        &doc(Direction::Rtl, vec![shaded, para("b", "بعدها")]),
        &fonts(),
        &LayoutOptions::a4(),
    )
    .unwrap();
    let shade = rects(&fixed, 0)
        .into_iter()
        .find(|r| r.fill == "#E3F2FD")
        .unwrap()
        .clone();
    let items = glyph_items(&fixed);
    let a = items
        .iter()
        .find(|(_, g)| g.block.as_deref() == Some("a"))
        .unwrap()
        .1;
    let b = items
        .iter()
        .find(|(_, g)| g.block.as_deref() == Some("b"))
        .unwrap()
        .1;
    assert!(
        shade.y < a.y && a.y < shade.y + shade.h,
        "the shade is behind the text"
    );
    assert!(b.y - (shade.y + shade.h) > 4000, "space after");
    // The shade comes before the text in painting order.
    let page = &fixed.layout.as_ref().unwrap().pages[0].items;
    let shade_at = page
        .iter()
        .position(|i| matches!(i, Item::Rect(r) if r.fill == "#E3F2FD"))
        .unwrap();
    let text_at = page
        .iter()
        .position(|i| matches!(i, Item::Glyphs(g) if g.block.as_deref() == Some("a")))
        .unwrap();
    assert!(shade_at < text_at);
}

fn page_setup() -> PageSetup {
    PageSetup {
        margins: Some(Margins {
            top: 8000,
            bottom: 8000,
            start: 3000,
            end: 9000,
        }),
        columns: Some(2),
        column_gap: Some(2000),
        header: vec![para("hd", "رأس الصفحة")],
        footer: vec![Block::Paragraph {
            id: "ft".into(),
            content: vec![
                Span::plain("صفحة "),
                span("0", vec![Mark::Simple(SimpleMark::Page)]),
                Span::plain(" من "),
                span("0", vec![Mark::Simple(SimpleMark::Pages)]),
            ],
            style: BlockStyle {
                align: Some(Align::Center),
                ..Default::default()
            },
        }],
        ..Default::default()
    }
}

#[test]
fn page_setup_margins_columns_header_and_footer() {
    let blocks = (0..60)
        .map(|i| {
            para(
                &format!("p{i}"),
                "فقرة تملأ العمود ثم تنتقل إلى العمود التالي",
            )
        })
        .collect();
    let mut src = doc(Direction::Rtl, blocks);
    src.content.page = Some(page_setup());
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    fixed.validate().unwrap();
    let pages = &fixed.layout.as_ref().unwrap().pages;
    assert!(pages.len() >= 2);
    let w = pages[0].width;
    let items = glyph_items(&fixed);
    let body: Vec<_> = items
        .iter()
        .filter(|(n, g)| *n == 0 && g.block.is_some())
        .collect();
    // Start margin on the right (3000), end margin on the left (9000).
    assert!(body.iter().all(|(_, g)| g.x >= 9000 && g.x < w - 3000));
    // Two columns: the first on the right.
    let first = body[0].1;
    let col_w = (w - 12000 - 2000) / 2;
    assert!(first.x > 9000 + col_w);
    assert!(body.iter().any(|(_, g)| g.x < 9000 + col_w));
    // Header and footer on each page are decoration; the footer shows the
    // page number and the number of pages.
    let decor: Vec<_> = items
        .iter()
        .filter(|(n, g)| *n == 1 && g.block.is_none())
        .collect();
    assert!(
        decor.iter().any(|(_, g)| g.y < 8000),
        "header in the top margin"
    );
    assert!(
        decor.iter().any(|(_, g)| g.y > pages[1].height - 8000),
        "footer"
    );
    let footer_glyphs: usize = decor
        .iter()
        .filter(|(_, g)| g.y > pages[1].height - 8000)
        .map(|(_, g)| g.glyphs.len())
        .sum();
    let header_glyphs_p0: usize = items
        .iter()
        .filter(|(n, g)| *n == 0 && g.block.is_none() && g.y > pages[0].height - 8000)
        .map(|(_, g)| g.glyphs.len())
        .sum();
    assert_eq!(
        footer_glyphs, header_glyphs_p0,
        "same digits count on each page"
    );
}

#[test]
fn page_break_with_a_new_setup_and_first_number() {
    let src = doc(
        Direction::Ltr,
        vec![
            para("a", "Portrait"),
            Block::PageBreak {
                id: "br".into(),
                page: Some(PageSetup {
                    width: Some(LayoutOptions::A4.1),
                    height: Some(LayoutOptions::A4.0),
                    first_number: Some(10),
                    ..Default::default()
                }),
            },
            para("b", "Landscape"),
        ],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    let pages = &fixed.layout.as_ref().unwrap().pages;
    assert_eq!(pages.len(), 2);
    assert_eq!((pages[0].width, pages[0].height), LayoutOptions::A4);
    assert_eq!(
        (pages[1].width, pages[1].height),
        (LayoutOptions::A4.1, LayoutOptions::A4.0)
    );
    // Page number "10": two glyphs.
    let number: usize = glyph_items(&fixed)
        .iter()
        .filter(|(n, g)| *n == 1 && g.block.is_none())
        .map(|(_, g)| g.glyphs.len())
        .sum();
    assert_eq!(number, 2);
}

#[test]
fn tables_with_spans_widths_colors_and_repeated_headers() {
    let c = |id: &str, t: &str| Cell::new(vec![para(id, t)]);
    let mut wide = c("w", "خلية تمتد على عمودين");
    wide.colspan = 2;
    wide.background = Some("#FFE0B2".into());
    let mut tall = c("t", "عمود");
    tall.rowspan = 2;
    tall.valign = Some(VAlign::Middle);
    let mut rows = vec![
        vec![c("h1", "الأول"), c("h2", "الثاني"), c("h3", "الثالث")],
        vec![wide, c("x", "س")],
        vec![tall, c("y1", "ص"), c("y2", "ع")],
        vec![c("z1", "١"), c("z2", "٢")],
    ];
    for i in 0..80 {
        rows.push(vec![
            c(&format!("r{i}a"), "أ"),
            c(&format!("r{i}b"), "ب"),
            c(&format!("r{i}c"), "ج"),
        ]);
    }
    let src = doc(
        Direction::Rtl,
        vec![Block::Table {
            id: "tbl".into(),
            rows,
            widths: Some(vec![1, 1, 2]),
            header_rows: 1,
            border: Some(Border {
                width: 30,
                color: "#000000".into(),
            }),
            style: Default::default(),
        }],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    fixed.validate().unwrap();
    let pages = &fixed.layout.as_ref().unwrap().pages;
    assert!(pages.len() >= 2);
    let items = glyph_items(&fixed);
    let x = |id: &str| {
        items
            .iter()
            .find(|(_, g)| g.block.as_deref() == Some(id))
            .unwrap()
            .1
    };
    // RTL: first column on the right; the third column is twice as wide.
    assert!(x("h1").x > x("h2").x && x("h2").x > x("h3").x);
    let span = rects(&fixed, 0)
        .into_iter()
        .find(|r| r.fill == "#FFE0B2")
        .unwrap()
        .clone();
    let opts = LayoutOptions::a4();
    let area = opts.page_width - 2 * opts.margin;
    assert!((span.w - area / 2).abs() < 10, "two of four quarters");
    assert!(span.x > opts.margin + area / 3, "on the right");
    // The tall cell's text is centred over its two rows.
    let tall = x("t");
    assert!(tall.y > x("y1").y && tall.y < x("z1").y);
    // The header row is repeated on the next page.
    assert_eq!(
        items
            .iter()
            .filter(|(n, g)| *n == 1 && g.block.as_deref() == Some("h1"))
            .count(),
        1
    );
    assert!(rects(&fixed, 1).iter().any(|r| r.fill == "#000000"));
}

#[test]
fn image_captions_and_alignment() {
    let mut src = doc(
        Direction::Rtl,
        vec![Block::Image {
            place: Default::default(),
            id: "img".into(),
            image: 1,
            alt: "صورة".into(),
            width: Some(10000),
            caption: vec![Span::plain("شكل ١: الوصف")],
            style: BlockStyle {
                align: Some(Align::Start),
                ..Default::default()
            },
        }],
    );
    src.images.insert(1, png_header(400, 200));
    let opts = LayoutOptions::a4();
    let fixed = typeset(&src, &fonts(), &opts).unwrap();
    fixed.validate().unwrap();
    let page = &fixed.layout.as_ref().unwrap().pages[0];
    let img = page
        .items
        .iter()
        .find_map(|i| match i {
            Item::Image(im) => Some(im),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        img.x + img.w,
        opts.page_width - opts.margin,
        "start = right"
    );
    let caption = glyph_items(&fixed);
    assert!(caption
        .iter()
        .any(|(_, g)| g.y > img.y + img.h && g.block.is_none()));
}

/// Writes a sample with every setting to `$TMO_STYLED_SAMPLE`, to look at.
#[test]
fn styled_sample() {
    let Ok(out) = std::env::var("TMO_STYLED_SAMPLE") else {
        return;
    };
    let mut wide = Cell::new(vec![para("w", "خلية تمتد على عمودين")]);
    wide.colspan = 2;
    wide.background = Some("#FFE0B2".into());
    let c = |id: &str, t: &str| Cell::new(vec![para(id, t)]);
    let mut src = doc(
        Direction::Rtl,
        vec![
            Block::Heading {
                id: "h".into(),
                level: 1,
                content: vec![Span::plain("عنوان باللون الأزرق في الوسط")],
                style: BlockStyle {
                    align: Some(Align::Center),
                    color: Some("#1565C0".into()),
                    ..Default::default()
                },
            },
            styled(
                "p1",
                vec![
                    span("نص عادي ثم ", vec![]),
                    span(
                        "كلمة حمراء",
                        vec![Mark::Color {
                            color: "#C62828".into(),
                        }],
                    ),
                    span(" ثم ", vec![]),
                    span("كبيرة", vec![Mark::Size { size: 2000 }]),
                    span(" ثم ", vec![]),
                    span("عريضة", vec![Mark::Simple(SimpleMark::Bold)]),
                    span(" و", vec![]),
                    span("مائلة", vec![Mark::Simple(SimpleMark::Italic)]),
                    span(" و", vec![]),
                    span("تحتها خط", vec![Mark::Simple(SimpleMark::Underline)]),
                    span(" و", vec![]),
                    span("مشطوبة", vec![Mark::Simple(SimpleMark::Strike)]),
                    span(" و", vec![]),
                    span(
                        "مظللة",
                        vec![Mark::Highlight {
                            highlight: "#FFF59D".into(),
                        }],
                    ),
                    span(" وأس", vec![]),
                    span("٢", vec![Mark::Simple(SimpleMark::Sup)]),
                    span(" ودليل", vec![]),
                    span("٣", vec![Mark::Simple(SimpleMark::Sub)]),
                    span(". ", vec![]),
                    span(
                        &"فقرة مضبوطة من الجانبين بمسافة أولى للسطر الأول. ".repeat(5),
                        vec![],
                    ),
                ],
                BlockStyle {
                    align: Some(Align::Justify),
                    first_line: Some(2400),
                    line_height: Some(150),
                    ..Default::default()
                },
            ),
            styled(
                "p2",
                vec![Span::plain("فقرة بخلفية ملونة وهوامش من الجانبين.")],
                BlockStyle {
                    background: Some("#E3F2FD".into()),
                    indent_start: Some(2000),
                    indent_end: Some(2000),
                    ..Default::default()
                },
            ),
            Block::Table {
                id: "t".into(),
                rows: vec![
                    vec![c("h1", "الأول"), c("h2", "الثاني"), c("h3", "الثالث")],
                    vec![wide, c("x", "س")],
                ],
                widths: Some(vec![1, 1, 2]),
                header_rows: 1,
                border: None,
                style: Default::default(),
            },
        ],
    );
    src.content.page = Some(page_setup());
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    std::fs::write(out, fixed.to_bytes().unwrap()).unwrap();
}

fn heading(id: &str, level: u8, text: &str) -> Block {
    Block::Heading {
        id: id.into(),
        level,
        content: vec![Span::plain(text)],
        style: Default::default(),
    }
}

fn links(doc: &Document) -> Vec<(usize, &LinkItem)> {
    doc.layout
        .as_ref()
        .unwrap()
        .pages
        .iter()
        .enumerate()
        .flat_map(|(n, p)| {
            p.items.iter().filter_map(move |i| match i {
                Item::Link(l) => Some((n, l)),
                _ => None,
            })
        })
        .collect()
}

#[test]
fn a_table_of_contents_lists_headings_with_their_pages_and_links() {
    let src = doc(
        Direction::Ltr,
        vec![
            Block::Toc {
                id: "toc".into(),
                levels: 2,
                style: Default::default(),
            },
            heading("h1", 1, "First"),
            para("p1", "one"),
            Block::PageBreak {
                page: None,
                id: "br".into(),
            },
            heading("h2", 2, "Second"),
            heading("h3", 3, "Too deep"),
            Block::Paragraph {
                style: Default::default(),
                id: "p2".into(),
                content: vec![Span {
                    text: "back".into(),
                    marks: vec![Mark::Link { link: "#h1".into() }],
                }],
            },
        ],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    fixed.validate().unwrap();
    let links = links(&fixed);
    let hrefs: Vec<(usize, &str)> = links.iter().map(|(n, l)| (*n, l.href.as_str())).collect();
    // Two entries (level 3 is left out) on page 1, and the link in the text.
    assert_eq!(hrefs, vec![(0, "#h1"), (0, "#h2"), (1, "#h1")]);
    assert!(links.iter().all(|(_, l)| l.w > 0 && l.h > 0));
    // The entries are decoration: glyphs that belong to no block.
    assert!(glyph_items(&fixed)
        .iter()
        .any(|(n, g)| *n == 0 && g.block.is_none()));
}

#[test]
fn footnotes_sit_at_the_foot_of_the_page_that_refers_to_them() {
    let note_ref = |n: &str, id: &str| Span {
        text: n.into(),
        marks: vec![Mark::Note { note: id.into() }],
    };
    let mut blocks = vec![Block::Paragraph {
        style: Default::default(),
        id: "p1".into(),
        content: vec![Span::plain("Text"), note_ref("1", "n1"), Span::plain(".")],
    }];
    // Enough text to fill the first page, then a second reference.
    for i in 0..60 {
        blocks.push(para(&format!("f{i}"), "filler line of text"));
    }
    blocks.push(Block::Paragraph {
        style: Default::default(),
        id: "p2".into(),
        content: vec![Span::plain("More"), note_ref("2", "n2")],
    });
    for (id, inner, text) in [("n1", "n1p", "First note."), ("n2", "n2p", "Second note.")] {
        blocks.push(Block::Footnote {
            id: id.into(),
            blocks: vec![para(inner, text)],
            style: Default::default(),
        });
    }
    let fixed = typeset(&doc(Direction::Ltr, blocks), &fonts(), &LayoutOptions::a4()).unwrap();
    fixed.validate().unwrap();
    let items = glyph_items(&fixed);
    let at = |id: &str| {
        items
            .iter()
            .find(|(_, g)| g.block.as_deref() == Some(id))
            .map(|(n, g)| (*n, g.y))
            .unwrap()
    };
    let (p1, n1, p2, n2) = (at("p1"), at("n1p"), at("p2"), at("n2p"));
    assert_eq!(n1.0, p1.0, "note 1 on the page of its reference");
    assert_eq!(n2.0, p2.0, "note 2 on the page of its reference");
    assert!(p2.0 > p1.0);
    // Below all the body text of its page.
    let last_body = items
        .iter()
        .filter(|(n, g)| *n == n1.0 && g.block.as_deref().is_some_and(|b| b.starts_with('f')))
        .map(|(_, g)| g.y)
        .max()
        .unwrap();
    assert!(n1.1 > last_body);
    // The reference links to the note.
    let pages = &fixed.layout.as_ref().unwrap().pages;
    assert!(pages[p1.0]
        .items
        .iter()
        .any(|i| matches!(i, Item::Link(l) if l.href == "#n1p")));
}

#[test]
fn drawings_are_scaled_to_fit_and_become_path_items() {
    let shape = |d: &str| Shape {
        d: d.into(),
        fill: Some("#C62828".into()),
        stroke: Some("#000000".into()),
        stroke_width: Some(200),
        even_odd: false,
    };
    let src = doc(
        Direction::Ltr,
        vec![Block::Drawing {
            id: "d1".into(),
            // Twice as wide as the text area: it is scaled to half.
            width: 120_000,
            height: 60_000,
            shapes: vec![shape("M 0 0 L 120000 0 L 120000 60000 Z")],
            alt: "مثلث".into(),
            caption: vec![Span::plain("شكل")],
            style: Default::default(),
        }],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    fixed.validate().unwrap();
    let page = &fixed.layout.as_ref().unwrap().pages[0];
    let paths: Vec<&PathItem> = page
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Path(p) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(paths.len(), 1);
    let p = paths[0];
    assert_eq!(p.block.as_deref(), Some("d1"));
    let parsed = tmo_core::path::Path::parse(&p.shape.d).unwrap();
    let (_, _, max_x, _) = parsed.bounds().unwrap();
    assert!(max_x < 120_000 && max_x > 10_000, "scaled: {max_x}");
    assert!(p.shape.stroke_width.unwrap() < 200);
}

#[test]
fn equations_are_centred_and_left_to_right_in_an_rtl_document() {
    let src = doc(
        Direction::Rtl,
        vec![
            para("p", "معادلة"),
            Block::Math {
                id: "m".into(),
                text: "x² + y² = z²".into(),
                alt: Some("x تربيع زائد y تربيع يساوي z تربيع".into()),
                style: Default::default(),
            },
        ],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    fixed.validate().unwrap();
    let items = glyph_items(&fixed);
    let runs: Vec<&&GlyphItem> = items
        .iter()
        .map(|(_, g)| g)
        .filter(|g| g.block.as_deref() == Some("m"))
        .collect();
    assert!(!runs.is_empty());
    let page = &fixed.layout.as_ref().unwrap().pages[0];
    let left = runs.iter().map(|g| g.x).min().unwrap();
    let right = runs
        .iter()
        .map(|g| g.x + g.glyphs.iter().map(|x| x.1).max().unwrap_or(0))
        .max()
        .unwrap();
    // Centred on the page (margins are symmetric in the default setup).
    let middle = (left + right) / 2;
    assert!(
        (middle - page.width / 2).abs() < page.width / 20,
        "{middle}"
    );
}

#[test]
fn form_fields_get_a_labelled_box_the_reader_can_fill() {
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
        required: false,
        max_length: None,
        width: if kind == FieldKind::Checkbox {
            None
        } else {
            Some(20_000)
        },
        style: Default::default(),
    };
    let src = doc(
        Direction::Rtl,
        vec![
            para("p", "املأ البيانات"),
            field("f1", "one", FieldKind::Text),
            field("f2", "two", FieldKind::Multiline),
            field("f3", "three", FieldKind::Checkbox),
            field("f4", "four", FieldKind::Choice),
        ],
    );
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    fixed.validate().unwrap();
    let page = &fixed.layout.as_ref().unwrap().pages[0];
    let boxes: Vec<&FieldItem> = page
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Field(f) => Some(f),
            _ => None,
        })
        .collect();
    assert_eq!(boxes.len(), 4);
    // Each box sits below its label, in order, and a multiline box is taller.
    assert!(boxes.windows(2).all(|w| w[0].y + w[0].h < w[1].y));
    assert!(boxes[1].h > boxes[0].h);
    assert_eq!(boxes[0].w, 20_000);
    assert_eq!(boxes[2].w, boxes[2].h, "a checkbox is square");
    // In a right-to-left document the boxes start at the right edge.
    let (margin_right, text_w) = (page.width - boxes[0].x - boxes[0].w, boxes[0].w);
    assert!(margin_right < page.width / 4 && text_w > 0);
    // The label is real text in the field's block, so it can be found.
    assert!(glyph_items(&fixed)
        .iter()
        .any(|(_, g)| g.block.as_deref() == Some("f1")));
    assert!(fixed.content.plain_text().contains("سؤال one"));
}

fn placed(id: &str, place: ImagePlace) -> Block {
    match image(id, 1, Some(20000)) {
        Block::Image {
            id,
            image,
            alt,
            width,
            caption,
            style,
            ..
        } => Block::Image {
            id,
            image,
            alt,
            width,
            caption,
            place,
            style,
        },
        _ => unreachable!(),
    }
}

#[test]
fn turned_pictures_take_their_turned_room() {
    let mut src = doc(
        Direction::Rtl,
        vec![placed(
            "turned",
            ImagePlace {
                rotate: 90,
                ..Default::default()
            },
        )],
    );
    src.images.insert(1, png_header(400, 200));
    let fixed = typeset(&src, &fonts(), &LayoutOptions::a4()).unwrap();
    fixed.validate().unwrap();
    let img = fixed.layout.as_ref().unwrap().pages[0]
        .items
        .iter()
        .find_map(|i| match i {
            Item::Image(im) => Some(im.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!((img.w, img.h, img.rotate), (20000, 10000, 90));
    // The box is centred in the 10000 × 20000 room the turned picture takes.
    assert_eq!(img.y, LayoutOptions::a4().margin + 5000);
}

#[test]
fn pictures_in_front_and_behind_take_no_room_and_are_drawn_last_and_first() {
    let text = || Block::Paragraph {
        id: "p".into(),
        content: vec![Span::plain("نص فوق الصورة وتحتها")],
        style: Default::default(),
    };
    let mut src = doc(
        Direction::Rtl,
        vec![
            placed(
                "front",
                ImagePlace {
                    wrap: Wrap::Front,
                    position: Some([1000, 2000]),
                    ..Default::default()
                },
            ),
            placed(
                "behind",
                ImagePlace {
                    wrap: Wrap::Behind,
                    ..Default::default()
                },
            ),
            text(),
        ],
    );
    src.images.insert(1, png_header(400, 200));
    let opts = LayoutOptions::a4();
    let fixed = typeset(&src, &fonts(), &opts).unwrap();
    fixed.validate().unwrap();
    let items = &fixed.layout.as_ref().unwrap().pages[0].items;
    let block = |i: &Item| match i {
        Item::Image(im) => im.block.clone(),
        _ => None,
    };
    assert_eq!(block(&items[0]).as_deref(), Some("behind"));
    assert_eq!(block(items.last().unwrap()).as_deref(), Some("front"));
    // Placed from the top-left corner of the body.
    match items.last().unwrap() {
        Item::Image(im) => assert_eq!((im.x, im.y), (opts.margin + 1000, opts.margin + 2000)),
        _ => unreachable!(),
    }
    // The text starts at the top, as if the pictures were not there.
    let first_text = |d: &Document| {
        d.layout.as_ref().unwrap().pages[0]
            .items
            .iter()
            .find_map(|i| match i {
                Item::Glyphs(g) => Some(g.y),
                _ => None,
            })
            .unwrap()
    };
    let alone = typeset(&doc(Direction::Rtl, vec![text()]), &fonts(), &opts).unwrap();
    assert_eq!(first_text(&fixed), first_text(&alone));
}
