// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use base64::Engine;
use tmo_convert::{html, markdown, DocOptions};
use tmo_core::model::*;

fn md(content: &Content) -> String {
    markdown::from_content(content)
}

fn tiny_png() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tmo-pdf/tests/data/tiny.png"
    ))
    .unwrap()
}

#[test]
fn a_page_keeps_its_structure() {
    let png = base64::engine::general_purpose::STANDARD.encode(tiny_png());
    let page = format!(
        r#"<!DOCTYPE html>
<html lang="ar" dir="rtl">
<head>
  <meta charset="utf-8">
  <title>دليل الاستخدام</title>
  <meta name="author" content="محمد حسين">
  <style>.hl {{ font-weight: 700 }} .gone {{ display: none }}</style>
  <script>document.write("لا")</script>
</head>
<body>
  <nav><a href="/">الرئيسية</a></nav>
  <main>
    <h1>دليل   الاستخدام</h1>
    <p>نص <b>عريض</b> و<i>مائل</i> و<span class="hl">مهم</span>
       و<a href="https://iegy.net">رابط</a> و<a href="javascript:alert(1)">خطير</a>.</p>
    <p>سطر أول<br>سطر ثاني</p>
    <div class="gone">مخفي</div>
    <p hidden>مخفي كمان</p>
    <ul>
      <li>أول
        <ol><li>فرعي</li></ol>
      </li>
      <li>ثاني</li>
    </ul>
    <table>
      <thead><tr><th>الاسم</th><th>السعر</th></tr></thead>
      <tbody>
        <tr><td rowspan="2">كتاب</td><td>50</td></tr>
        <tr><td>60</td></tr>
        <tr><td colspan="2">الإجمالي</td></tr>
      </tbody>
    </table>
    <blockquote><p>اقتباس</p></blockquote>
    <pre><code class="language-rust">fn main() {{
    println!("hi");
}}</code></pre>
    <figure>
      <img src="data:image/png;base64,{png}" width="40">
      <figcaption>الشعار</figcaption>
    </figure>
    <p>قبل <img src="missing.png" alt="صورة ناقصة"> بعد</p>
    <p style="page-break-before: always">صفحة جديدة</p>
  </main>
  <footer>حقوق</footer>
</body>
</html>"#
    );
    let doc = html::to_document(page.as_bytes(), &DocOptions::default()).unwrap();
    doc.content.validate().unwrap();
    assert_eq!(doc.manifest.dir, Direction::Rtl);
    assert_eq!(doc.manifest.lang, "ar");
    let meta = doc.meta.clone().unwrap();
    assert_eq!(meta.title.as_deref(), Some("دليل الاستخدام"));
    assert_eq!(meta.authors, ["محمد حسين"]);

    let text = markdown::from_document(&doc).0;
    let expected = "# دليل الاستخدام

نص **عريض** و*مائل* و**مهم** و[رابط](<https://iegy.net>) وخطير.

سطر أول\\
سطر ثاني

- أول
  1. فرعي
- ثاني

| **الاسم** | **السعر** |
| --- | --- |
| كتاب | 50 |
|  | 60 |
| الإجمالي |  |

> اقتباس

```rust
fn main() {
    println!(\"hi\");
}
```

![الشعار](<image-1.png>)

الشعار

قبل

![صورة ناقصة]()

بعد
";
    assert!(text.starts_with(expected), "{text}");
    // Navigation, the footer, hidden parts and scripts are left out.
    for gone in ["الرئيسية", "مخفي", "حقوق", "لا"] {
        assert!(
            !doc.content
                .plain_text()
                .split('\n')
                .any(|l| l == gone || l.contains("مخفي")),
            "{gone}"
        );
    }
    assert!(!doc.content.plain_text().contains("حقوق"));
    assert!(matches!(
        doc.content.blocks[doc.content.blocks.len() - 2],
        Block::PageBreak { .. }
    ));

    // The data: picture is loaded with its width (40 px = 30 pt); the
    // missing one keeps its alt text.
    assert_eq!(doc.images.len(), 1);
    assert_eq!(doc.images[&1], tiny_png());
    let widths: Vec<_> = doc
        .content
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Image { image, width, .. } => Some((*image, *width)),
            _ => None,
        })
        .collect();
    assert_eq!(widths, [(1, Some(3000)), (0, None)]);
}

#[test]
fn markdown_rendered_to_html_comes_back_the_same() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/report-ar.md"
    ))
    .unwrap();
    let options =
        pulldown_cmark::Options::ENABLE_TABLES | pulldown_cmark::Options::ENABLE_STRIKETHROUGH;
    let mut page = String::from("<!doctype html><html><body>");
    pulldown_cmark::html::push_html(&mut page, pulldown_cmark::Parser::new_ext(&source, options));
    page.push_str("</body></html>");
    let from_html = html::to_content(&page).unwrap();
    let from_md = markdown::to_content(&source);
    // Table headers come out bold from HTML (<th>); otherwise the same.
    let strip = |s: String| s.replace("**", "");
    assert_eq!(strip(md(&from_html)), strip(md(&from_md)));
}

#[test]
fn google_docs_classes_and_links() {
    let page = r#"<html><head><style type="text/css">
        ol.lst-kix_a-0{list-style-type:none}.c3{font-weight:700;text-decoration:none}
        .c5{font-style:italic}.c7{color:#1155cc;text-decoration:underline}
        </style></head><body class="c9 doc-content">
        <p class="c2"><span class="c3">Bold</span><span> and </span><span class="c5">italic</span>
        <span class="c7"><a href="https://www.google.com/url?q=https://iegy.net/&amp;sa=D&amp;ust=1">site</a></span></p>
        </body></html>"#;
    let c = html::to_content(page).unwrap();
    let Block::Paragraph { content, .. } = &c.blocks[0] else {
        panic!("{c:?}")
    };
    let spans: Vec<_> = content
        .iter()
        .map(|s| (s.text.as_str(), s.marks.clone()))
        .collect();
    let simple = |m| Mark::Simple(m);
    assert_eq!(
        spans,
        [
            ("Bold", vec![simple(SimpleMark::Bold)]),
            (" and ", vec![]),
            ("italic", vec![simple(SimpleMark::Italic)]),
            (" ", vec![]),
            (
                "site",
                vec![
                    simple(SimpleMark::Underline),
                    Mark::Color {
                        color: "#1155CC".into(),
                    },
                    Mark::Link {
                        link: "https://iegy.net/".into()
                    }
                ]
            ),
        ]
    );
}

#[test]
fn pictures_come_from_the_loader_once() {
    let page = br#"<p><img src="pics/a%20b.png?v=1" alt="a"><img src="pics/a%20b.png" alt="again"><img src="https://x.org/c.png" alt="c"></p>"#;
    let mut asked = Vec::new();
    let doc = html::to_document_with_images(page, &DocOptions::default(), |src| {
        asked.push(src.to_string());
        (src == "pics/a b.png").then(|| tiny_png().into())
    })
    .unwrap();
    assert_eq!(asked, ["pics/a b.png", "https://x.org/c.png"]);
    assert_eq!(doc.images.len(), 1);
}

#[test]
fn legacy_arabic_pages_are_read() {
    let mut page = b"<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-1256\"></head><body><h1>".to_vec();
    page.extend([0xE3, 0xD1, 0xCD, 0xC8, 0xC7]);
    page.extend(b"</h1></body></html>");
    assert!(html::sniff(&page));
    let doc = html::to_document(&page, &DocOptions::default()).unwrap();
    assert_eq!(md(&doc.content), "# مرحبا\n");
    assert_eq!(doc.manifest.dir, Direction::Rtl);
}

#[test]
fn hostile_pages_fail_cleanly() {
    assert!(!html::sniff(b"# Markdown"));
    assert!(!html::sniff(b"%PDF-1.7"));
    assert_eq!(
        html::to_document(
            b"<html><body><script>x</script></body></html>",
            &DocOptions::default()
        )
        .unwrap_err(),
        html::HtmlError::Empty
    );
    // Deep nesting is read without exhausting the stack; nesting that
    // would make the parser slow is refused.
    let deep = |n| "<div><b>".repeat(n) + "عميق" + &"</b></div>".repeat(n);
    let c = html::to_content(&deep(250)).unwrap();
    assert_eq!(c.plain_text().trim(), "عميق");
    assert_eq!(
        html::to_content(&deep(50_000)).unwrap_err(),
        html::HtmlError::TooComplex
    );
    let many = "<span>x</span>".repeat(600_000);
    assert_eq!(
        html::to_document(many.as_bytes(), &DocOptions::default()).unwrap_err(),
        html::HtmlError::TooComplex
    );
    // Broken markup is repaired the way browsers repair it.
    let c = html::to_content("<p>أ<p>ب<li>ج<table><td>د</table>").unwrap();
    assert_eq!(c.plain_text(), "أ\nب\nج\nد\n");
}

#[test]
fn colors_sizes_alignment_and_merged_cells() {
    let html = r##"<html><body>
<p style="text-align: center; background-color: #E3F2FD">وسط <span style="color: rgb(200, 0, 0)">أحمر</span>
<font color="blue">أزرق</font> <span style="font-size: 18pt; background: yellow">كبير</span></p>
<p align="left">نص على اليسار</p>
<table><thead><tr><th>أ</th><th>ب</th></tr></thead>
<tr><td rowspan="2" valign="middle" bgcolor="#FFE0B2">طويلة</td><td>ج</td></tr>
<tr><td>د</td></tr>
<tr><td colspan="2">عريضة</td></tr></table>
</body></html>"##;
    let c = html::to_content(html).unwrap();
    let Block::Paragraph { content, style, .. } = &c.blocks[0] else {
        panic!("{:?}", c.blocks[0])
    };
    assert_eq!(style.align, Some(Align::Center));
    assert_eq!(style.background.as_deref(), Some("#E3F2FD"));
    let marks = |t: &str| &content.iter().find(|s| s.text.contains(t)).unwrap().marks;
    assert_eq!(
        marks("أحمر"),
        &[Mark::Color {
            color: "#C80000".into()
        }]
    );
    assert_eq!(
        marks("أزرق"),
        &[Mark::Color {
            color: "#0000FF".into()
        }]
    );
    assert!(marks("كبير").contains(&Mark::Size { size: 1800 }));
    assert!(marks("كبير").contains(&Mark::Highlight {
        highlight: "#FFFF00".into()
    }));
    // In an Arabic paragraph, left is the end side.
    let Block::Paragraph { style, .. } = &c.blocks[1] else {
        panic!()
    };
    assert_eq!(style.align, Some(Align::End));
    let Block::Table {
        rows, header_rows, ..
    } = &c.blocks[2]
    else {
        panic!("{:?}", c.blocks[2])
    };
    assert_eq!(*header_rows, 1);
    assert_eq!(rows[1][0].rowspan, 2);
    assert_eq!(rows[1][0].valign, Some(VAlign::Middle));
    assert_eq!(rows[1][0].background.as_deref(), Some("#FFE0B2"));
    assert_eq!(rows[2].len(), 1);
    assert_eq!(rows[3][0].colspan, 2);
    c.validate().unwrap();
}

#[test]
fn inline_svg_becomes_a_drawing() {
    let html = r#"<body><p>قبل</p><svg viewBox="0 0 10 10" width="20" height="20"><title>دائرة</title><circle cx="5" cy="5" r="4" fill="green"/></svg><p>بعد</p></body>"#;
    let c = tmo_convert::html::to_content(html).unwrap();
    c.validate().unwrap();
    let kinds: Vec<&str> = c
        .blocks
        .iter()
        .map(|b| match b {
            tmo_core::model::Block::Drawing { .. } => "drawing",
            _ => "p",
        })
        .collect();
    assert_eq!(kinds, ["p", "drawing", "p"]);
    let tmo_core::model::Block::Drawing { alt, shapes, .. } = &c.blocks[1] else {
        unreachable!()
    };
    assert_eq!(alt, "دائرة");
    assert_eq!(shapes[0].fill.as_deref(), Some("#008000"));
}
