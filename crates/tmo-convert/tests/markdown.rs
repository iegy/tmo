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

/// Markdown → content → Markdown → content gives the same blocks.
fn round_trips(md: &str) {
    let first = to_content(md);
    let written = tmo_convert::markdown::from_content(&first);
    let second = to_content(&written);
    let ids = |c: &Content| {
        let mut v = serde_json::to_value(c).unwrap();
        strip_ids(&mut v);
        v
    };
    assert_eq!(ids(&second), ids(&first), "written as:\n{written}");
}

fn strip_ids(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(map) => {
            map.remove("id");
            map.values_mut().for_each(strip_ids);
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(strip_ids),
        _ => {}
    }
}

#[test]
fn writing_markdown_round_trips() {
    round_trips(include_str!("../../../examples/report-ar.md"));
    round_trips(
        "# عنوان فيه * و _ و [أقواس]\n\n\
         نص **عريض *ومائل* معًا** ثم ~~مشطوب~~ و `كود فيه ` + \"`\" + ` علامة` و \
         [رابط **عريض**](https://iegy.net/a b) و &amp; و &copy; و 1 < 2 | 3.\n\n\
         # ليس عنوانًا\\\n- ولا قائمة\\\n1. ولا هذه\n\n\
         1. أولًا\n2. ثانيًا\n   - فرعي\n   - فرعي 2\n\n     فقرة ثانية في البند\n\n\
         > اقتباس\n>\n> - فيه قائمة\n\n\
         | أ | ب |\n|---|---|\n| خانة \\| فيها خط | **عريضة** |\n\n\
         ````md\n```\nكود فيه سياج\n```\n````\n\n![وصف [الصورة]](x.png)\n",
    );
}

#[test]
fn images_are_loaded_once_and_round_trip() {
    use tmo_convert::{markdown, DocOptions, Image};
    let png = include_bytes!("../../tmo-pdf/tests/data/tiny.png").to_vec();
    let md = "![شعار](logo.png)\n\n![مرة تانية](logo.png)\n\n![عريض](<wide.png>)\n\n![مش موجودة](gone.png)\n\n![مش صورة](notes.txt)\n";
    let mut asked = Vec::new();
    let doc = markdown::to_document_with_images(md, &DocOptions::default(), |url| {
        asked.push(url.to_string());
        match url {
            "logo.png" => Some(png.clone().into()),
            "wide.png" => Some(Image {
                data: png.clone(),
                width: Some(20_000),
            }),
            "notes.txt" => Some(b"hello".to_vec().into()),
            _ => None,
        }
    });
    assert_eq!(asked, ["logo.png", "wide.png", "gone.png", "notes.txt"]);
    assert_eq!(doc.images.len(), 2);
    let images: Vec<(u32, Option<i32>)> = doc
        .content
        .blocks
        .iter()
        .map(|b| match b {
            Block::Image { image, width, .. } => (*image, *width),
            _ => panic!("{b:?}"),
        })
        .collect();
    assert_eq!(
        images,
        [
            (1, None),
            (1, None),
            (2, Some(20_000)),
            (0, None),
            (0, None)
        ]
    );
    doc.validate().unwrap();

    // And back: one file per image, with its width.
    let (out, files) = markdown::from_document(&doc);
    assert_eq!(files.len(), 2);
    assert_eq!(files["image-2.png"].width, Some(20_000));
    let again = markdown::to_document_with_images(&out, &DocOptions::default(), |url| {
        files.get(url).cloned()
    });
    assert_eq!(again.content, doc.content);
    assert_eq!(again.images, doc.images);
}

#[test]
fn footnotes_become_footnote_blocks_and_come_back() {
    let md = "نص[^a] وآخر[^b] ومفقود[^x].\n\n[^b]: الثانية.\n\n[^a]: الأولى\n    بسطرين.\n";
    let c = to_content(md);
    c.validate().unwrap();
    let Block::Paragraph { content, .. } = &c.blocks[0] else {
        panic!("{:?}", c.blocks[0]);
    };
    let refs: Vec<(&str, Option<&str>)> = content
        .iter()
        .map(|s| {
            let note = s.marks.iter().find_map(|m| match m {
                Mark::Note { note } => Some(note.as_str()),
                _ => None,
            });
            (s.text.as_str(), note)
        })
        .collect();
    assert!(refs.contains(&("1", Some("fn1"))));
    assert!(refs.contains(&("2", Some("fn2"))));
    assert!(refs.iter().any(|(t, n)| t.contains("[^x]") && n.is_none()));
    // In the order they are referred to, at the top level.
    let ids: Vec<&str> = c
        .blocks
        .iter()
        .filter(|b| matches!(b, Block::Footnote { .. }))
        .map(Block::id)
        .collect();
    assert_eq!(ids, ["fn1", "fn2"]);

    let back = tmo_convert::markdown::from_content(&c);
    assert!(back.contains("[^fn1]"), "{back}");
    assert!(back.contains("[^fn1]: الأولى"), "{back}");
    let again = to_content(&back);
    assert_eq!(again.plain_text(), c.plain_text());
}

#[test]
fn svg_code_blocks_become_drawings() {
    let md = "```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\" aria-label=\"مستطيل\"><rect width=\"40\" height=\"20\" fill=\"#C62828\"/></svg>\n```\n\n```svg\nnot svg\n```\n";
    let c = to_content(md);
    c.validate().unwrap();
    let Block::Drawing {
        width,
        height,
        shapes,
        alt,
        ..
    } = &c.blocks[0]
    else {
        panic!("{:?}", c.blocks[0]);
    };
    assert_eq!((*width, *height, alt.as_str()), (3000, 1500, "مستطيل"));
    assert_eq!(shapes[0].fill.as_deref(), Some("#C62828"));
    // Something that is not SVG stays code.
    assert!(matches!(c.blocks[1], Block::Code { .. }));
}

#[test]
fn display_math_becomes_a_math_block_and_back() {
    let c = to_content("قبل\n\n$$\nx² + y² = z²\n$$\n\nبعد $a+b$ ثمن 5$ و 6$.\n");
    c.validate().unwrap();
    let Block::Math { text, .. } = &c.blocks[1] else {
        panic!("{:?}", c.blocks[1]);
    };
    assert_eq!(text, "x² + y² = z²");
    let back = tmo_convert::markdown::from_content(&c);
    assert!(back.contains("$$\nx² + y² = z²\n$$"), "{back}");
    let again = to_content(&back);
    assert_eq!(again.plain_text(), c.plain_text());
}

#[test]
fn form_blocks_become_fields_and_back() {
    let md = "# طلب\n\n```form\n{\"name\":\"city\",\"kind\":\"choice\",\"label\":\"المدينة\",\"options\":[\"القاهرة\",\"أسوان\"],\"required\":true}\n```\n\n```form\n{\"name\":\"agree\",\"kind\":\"checkbox\",\"label\":\"أوافق\"}\n```\n\n```form\nnot a field\n```\n";
    let c = to_content(md);
    c.validate().unwrap();
    let Block::Field {
        name,
        field,
        options,
        required,
        ..
    } = &c.blocks[1]
    else {
        panic!("{:?}", c.blocks[1]);
    };
    assert_eq!(
        (name.as_str(), *field, options.len(), *required),
        ("city", FieldKind::Choice, 2, true)
    );
    assert!(matches!(
        c.blocks[2],
        Block::Field {
            field: FieldKind::Checkbox,
            ..
        }
    ));
    // Something that is not a field stays code.
    assert!(matches!(c.blocks[3], Block::Code { .. }));
    // A field with no options is no field.
    let bad = to_content("```form\n{\"name\":\"x\",\"kind\":\"choice\",\"label\":\"س\"}\n```\n");
    assert!(matches!(bad.blocks[0], Block::Code { .. }));
    let back = tmo_convert::markdown::from_content(&c);
    assert!(back.contains("```form\n{"), "{back}");
    let again = to_content(&back);
    assert_eq!(again.plain_text(), c.plain_text());
    assert!(matches!(&again.blocks[1], Block::Field { name, .. } if name == "city"));
}

#[test]
fn alignment_colour_size_and_underline_survive_markdown() {
    let md = "<div style=\"text-align:center;color:#C62828;font-size:20pt;line-height:1.5\">\n\n# عنوان\n\n</div>\n\nنص <span style=\"color:#1565C0;background-color:#FFF59D;font-size:14pt\">ملوّن</span> و<u>مسطّر</u> وعادي.\n\n<div align=\"center\">\n\nوسط\n\nوسط ثانية\n\n</div>\n\nبعد\n";
    let c = to_content(md);
    c.validate().unwrap();
    let Block::Heading { style, .. } = &c.blocks[0] else {
        panic!("{:?}", c.blocks[0]);
    };
    assert_eq!(style.align, Some(Align::Center));
    assert_eq!(style.color.as_deref(), Some("#C62828"));
    assert_eq!(style.size, Some(2000));
    assert_eq!(style.line_height, Some(150));
    let Block::Paragraph { content, .. } = &c.blocks[1] else {
        panic!("{:?}", c.blocks[1]);
    };
    let marks = |text: &str| {
        content
            .iter()
            .find(|s| s.text == text)
            .unwrap_or_else(|| panic!("{content:?}"))
            .marks
            .clone()
    };
    assert!(marks("ملوّن").contains(&Mark::Color {
        color: "#1565C0".into()
    }));
    assert!(marks("ملوّن").contains(&Mark::Size { size: 1400 }));
    assert!(marks("ملوّن").contains(&Mark::Highlight {
        highlight: "#FFF59D".into()
    }));
    assert!(marks("مسطّر").contains(&Mark::Simple(SimpleMark::Underline)));
    assert!(marks(" وعادي.").is_empty());
    // Both paragraphs in the second div are centred, the one after is not.
    for i in [2, 3] {
        let Block::Paragraph { style, .. } = &c.blocks[i] else {
            panic!("{:?}", c.blocks[i]);
        };
        assert_eq!(style.align, Some(Align::Center));
    }
    let Block::Paragraph { style, .. } = &c.blocks[4] else {
        panic!("{:?}", c.blocks[4]);
    };
    assert!(style.is_empty());
    // And back: reading what was written gives the same formatting.
    let back = tmo_convert::markdown::from_content(&c);
    let again = to_content(&back);
    assert_eq!(again.blocks, c.blocks, "{back}");
}

#[test]
fn raw_html_that_is_not_formatting_is_still_dropped() {
    let c = to_content(
        "قبل <script>alert(1)</script> بعد <span style=\"position:fixed;color:expression(x)\">نص</span>\n\n<iframe src=\"x\"></iframe>\n",
    );
    c.validate().unwrap();
    assert_eq!(c.blocks.len(), 1);
    let Block::Paragraph { content, .. } = &c.blocks[0] else {
        panic!("{:?}", c.blocks[0]);
    };
    assert!(content.iter().all(|s| s.marks.is_empty()), "{content:?}");
}
