// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use tmo_convert::markdown::to_content;
use tmo_core::model::*;

#[test]
fn headings_paragraphs_and_marks() {
    let c = to_content(
        "# عنوان\n\n## Sub\n\nنص **عريض** و *مائل* و `code` و [رابط](https://iegy.net).",
    );
    c.validate().unwrap();
    assert!(matches!(&c.blocks[0], Block::Heading { level: 1, .. }));
    assert!(matches!(&c.blocks[1], Block::Heading { level: 2, .. }));
    let Block::Paragraph { content, .. } = &c.blocks[2] else {
        panic!()
    };
    let marks: Vec<_> = content
        .iter()
        .map(|s| (s.text.as_str(), s.marks.clone()))
        .collect();
    assert!(marks.contains(&("عريض", vec![Mark::Simple(SimpleMark::Bold)])));
    assert!(marks.contains(&("مائل", vec![Mark::Simple(SimpleMark::Italic)])));
    assert!(marks.contains(&("code", vec![Mark::Simple(SimpleMark::Code)])));
    assert!(marks.contains(&(
        "رابط",
        vec![Mark::Link {
            link: "https://iegy.net".into()
        }]
    )));
}

#[test]
fn lists_tight_and_nested() {
    let c = to_content("- واحد\n- اثنان\n  1. فرعي\n  2. فرعي ثان\n- ثلاثة\n");
    c.validate().unwrap();
    let Block::List {
        ordered: false,
        items,
        ..
    } = &c.blocks[0]
    else {
        panic!("{:?}", c.blocks)
    };
    assert_eq!(items.len(), 3);
    assert!(matches!(&items[0][0], Block::Paragraph { .. }));
    assert!(
        matches!(&items[1][1], Block::List { ordered: true, .. }),
        "{:?}",
        items[1]
    );
    assert_eq!(
        c.plain_text(),
        "• واحد\n• اثنان\n1. فرعي\n2. فرعي ثان\n• ثلاثة\n"
    );
}

#[test]
fn tables_quotes_code_and_images() {
    let md = "| أ | ب |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n\n> اقتباس\n\n```rust\nfn main() {}\n```\n\n![وصف الصورة](x.png)\n";
    let c = to_content(md);
    c.validate().unwrap();
    let Block::Table { rows, .. } = &c.blocks[0] else {
        panic!("{:?}", c.blocks)
    };
    assert_eq!(rows.len(), 3, "header row plus two rows");
    assert!(rows.iter().all(|r| r.len() == 2));
    assert!(matches!(&c.blocks[1], Block::Quote { blocks, .. } if blocks.len() == 1));
    assert!(
        matches!(&c.blocks[2], Block::Code { text, lang: Some(l), .. }
        if text == "fn main() {}" && l == "rust")
    );
    assert!(matches!(&c.blocks[3], Block::Image { alt, .. } if alt == "وصف الصورة"));
}

#[test]
fn image_inside_a_paragraph_splits_it() {
    let c = to_content("قبل ![صورة](a.png) بعد");
    c.validate().unwrap();
    assert_eq!(c.blocks.len(), 3, "{:?}", c.blocks);
    assert!(matches!(&c.blocks[1], Block::Image { .. }));
}

#[test]
fn empty_input() {
    assert!(to_content("").blocks.is_empty());
}
