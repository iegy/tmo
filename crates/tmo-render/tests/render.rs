use tmo_core::model::*;
use tmo_core::Document;
use tmo_render::{document_to_html, page_count, page_to_svg, RenderError};

const FONT: &[u8] = include_bytes!("../../tmo-text/tests/fonts/NotoNaskhArabic-Regular.ttf");

fn fixed() -> Document {
    let fonts =
        tmo_text::FontStack::new(vec![tmo_text::Font::from_bytes(FONT.to_vec(), 0).unwrap()])
            .unwrap();
    let doc = Document::new(
        Manifest::new("ar", Direction::Rtl),
        Content {
            blocks: vec![Block::Paragraph {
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
    assert!(svg.contains("<path d=\"M"), "glyph outlines are drawn");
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
