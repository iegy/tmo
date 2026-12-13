// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use tmo_text::*;

const FONT: &[u8] = include_bytes!("../../../fonts/NotoNaskhArabic-Regular.ttf");

fn fonts() -> FontStack {
    FontStack::new(vec![Font::from_bytes(FONT.to_vec(), 0).unwrap()]).unwrap()
}

fn one_line<'a>(fonts: &'a FontStack, text: &str, style: &ParagraphStyle) -> (Paragraph<'a>, Line) {
    let p = Paragraph::shape(fonts, text, style).unwrap();
    let mut lines = p.break_lines(i32::MAX);
    assert_eq!(lines.len(), 1);
    let line = lines.remove(0);
    (p, line)
}

/// Byte offsets of the glyph clusters, in visual order.
fn clusters(line: &Line) -> Vec<usize> {
    line.glyphs.iter().map(|g| g.cluster).collect()
}

#[test]
fn loads_font_metadata() {
    let f = Font::from_bytes(FONT.to_vec(), 0).unwrap();
    assert_eq!(f.family(), Some("Noto Naskh Arabic"));
    assert!(f.ascent(1200) > 0 && f.descent(1200) > 0);
    assert!(Font::from_bytes(b"not a font".to_vec(), 0).is_err());
    assert!(FontStack::new(vec![]).is_err());
}

#[test]
fn arabic_letters_take_contextual_forms() {
    let fonts = fonts();
    let style = ParagraphStyle::arabic(1200);
    // Seen alone, seen is in its isolated form; at the start of a word it
    // must take its initial (joining) form: a different glyph.
    let (_, alone) = one_line(&fonts, "س", &style);
    let (_, word) = one_line(&fonts, "سلم", &style);
    let isolated = alone.glyphs[0].id;
    let initial = word.glyphs.iter().find(|g| g.cluster == 0).unwrap().id;
    assert_ne!(isolated, initial, "seen must join to the next letter");
}

#[test]
fn rtl_text_is_drawn_right_to_left() {
    let fonts = fonts();
    let (p, line) = one_line(&fonts, "سلام", &ParagraphStyle::arabic(1200));
    assert!(p.is_rtl());
    // The first character (logically) is the rightmost glyph.
    let c = clusters(&line);
    assert!(c.windows(2).all(|w| w[0] >= w[1]), "clusters {c:?}");
    assert_eq!(*c.last().unwrap(), 0);
    assert!(line.glyphs.iter().all(|g| g.rtl));
}

#[test]
fn lam_alef_takes_its_special_joined_form() {
    let fonts = fonts();
    let style = ParagraphStyle::arabic(1200);
    let (_, lam) = one_line(&fonts, "ل", &style);
    let (_, alef) = one_line(&fonts, "ا", &style);
    let (p, pair) = one_line(&fonts, "لا", &style);
    let ids: Vec<u16> = pair.glyphs.iter().map(|g| g.id).collect();
    // Whether the font draws lam-alef as one ligature or two joined glyphs,
    // the isolated forms must not appear.
    assert!(!ids.contains(&lam.glyphs[0].id), "{ids:?}");
    assert!(!ids.contains(&alef.glyphs[0].id), "{ids:?}");
    // Every glyph maps back to one of the two characters.
    let runs = p.glyph_runs(&pair);
    assert!(runs[0].clusters.iter().all(|&(_, ch)| ch <= 1));
    assert!(runs[0].clusters.iter().any(|&(_, ch)| ch == 0));
}

#[test]
fn mixed_arabic_english_numbers_in_ltr_paragraph() {
    let fonts = fonts();
    let text = "abc سلام 123";
    let style = ParagraphStyle {
        base: BaseDirection::Ltr,
        ..ParagraphStyle::new(1200)
    };
    let (_, line) = one_line(&fonts, text, &style);
    let c = clusters(&line);
    let arabic_start = text.find('س').unwrap();
    let digits = text.find('1').unwrap();

    // "abc" comes first, left to right.
    assert_eq!(&c[..3], &[0, 1, 2]);

    // UAX #9 rule W2: numbers after Arabic letters become Arabic numbers, so
    // "سلام 123" is one right-to-left stretch: visually "123 مالس". The digits
    // keep their own left-to-right order, and sit left of the Arabic word.
    let pos = |b: usize| c.iter().position(|&x| x == b).unwrap();
    assert!(pos(digits) < pos(digits + 1) && pos(digits + 1) < pos(digits + 2));
    assert!(pos(digits + 2) < pos(arabic_start), "{c:?}");
    let arabic: Vec<usize> = c
        .iter()
        .copied()
        .filter(|&b| b >= arabic_start && b < digits - 1)
        .collect();
    assert!(arabic.windows(2).all(|w| w[0] > w[1]), "{arabic:?}");
    assert_eq!(
        *c.last().unwrap(),
        arabic_start,
        "first Arabic letter is rightmost"
    );
}

#[test]
fn english_inside_rtl_paragraph_keeps_its_order() {
    let fonts = fonts();
    let text = "مرحبا TMO";
    let (_, line) = one_line(&fonts, text, &ParagraphStyle::arabic(1200));
    let c = clusters(&line);
    let t = text.find('T').unwrap();
    // In an RTL paragraph the English word comes first visually (leftmost),
    // still reading left to right.
    assert_eq!(&c[..3], &[t, t + 1, t + 2]);
    assert_eq!(*c.last().unwrap(), 0, "first Arabic letter is rightmost");
}

#[test]
fn auto_direction_follows_first_strong_character() {
    let fonts = fonts();
    let p = Paragraph::shape(&fonts, "123 مرحبا", &ParagraphStyle::new(1200)).unwrap();
    assert!(p.is_rtl());
    let p = Paragraph::shape(&fonts, "Hello مرحبا", &ParagraphStyle::new(1200)).unwrap();
    assert!(!p.is_rtl());
}

#[test]
fn line_breaking_respects_width_and_words() {
    let fonts = fonts();
    let text = "هذا نص عربي طويل نستخدمه لاختبار تقسيم الأسطر في محرك النصوص الخاص بصيغة TMO الجديدة";
    let p = Paragraph::shape(&fonts, text, &ParagraphStyle::arabic(1200)).unwrap();
    let max = 12_000; // 120 pt
    let lines = p.break_lines(max);
    assert!(
        lines.len() > 2,
        "expected several lines, got {}",
        lines.len()
    );

    // Lines cover the text exactly, in order.
    assert_eq!(lines[0].range.start, 0);
    assert_eq!(lines.last().unwrap().range.end, text.len());
    for pair in lines.windows(2) {
        assert_eq!(pair[0].range.end, pair[1].range.start);
    }
    for line in &lines {
        assert!(line.width <= max, "line too wide: {}", line.width);
        // Never inside a word: a line ends at a space or at the end.
        let end = line.range.end;
        assert!(end == text.len() || text[..end].ends_with(' '));
        // Trailing spaces are not drawn.
        assert!(!text[line.content.clone()].ends_with(' '));
        assert_eq!(line.width, p.width(line.content.clone()));
        assert!(line.height() > 0);
    }
}

#[test]
fn hard_line_breaks_are_honoured() {
    let fonts = fonts();
    let p = Paragraph::shape(&fonts, "سطر أول\nسطر ثاني", &ParagraphStyle::arabic(1200)).unwrap();
    let lines = p.break_lines(i32::MAX);
    assert_eq!(lines.len(), 2);
    assert_eq!(&p.text()[lines[1].content.clone()], "سطر ثاني");
}

#[test]
fn overlong_word_gets_its_own_line() {
    let fonts = fonts();
    let p = Paragraph::shape(
        &fonts,
        "قصير كلمةطويلةجداجداجدا قصير",
        &ParagraphStyle::arabic(1200),
    )
    .unwrap();
    let lines = p.break_lines(3000);
    assert_eq!(lines.len(), 3);
    assert!(lines[1].width > 3000);
}

#[test]
fn glyph_runs_use_character_indices_not_bytes() {
    let fonts = fonts();
    let text = "ab سلام";
    let style = ParagraphStyle {
        base: BaseDirection::Ltr,
        ..ParagraphStyle::new(1200)
    };
    let (p, line) = one_line(&fonts, text, &style);
    let runs = p.glyph_runs(&line);
    assert_eq!(runs.len(), 1, "one font, one run");
    let chars: Vec<usize> = runs[0].clusters.iter().map(|&(_, c)| c).collect();
    // 'س' is char 3 but byte 3 too; 'م' is char 6 but byte 9.
    assert!(chars.contains(&6), "{chars:?}");
    assert!(chars.iter().all(|&c| c < text.chars().count()));
    // Glyph offsets are relative to the run and increase left to right.
    assert_eq!(runs[0].glyphs[0].1, 0);
}

#[test]
fn missing_characters_are_reported() {
    let fonts = fonts();
    let p = Paragraph::shape(&fonts, "مرحبا 中文", &ParagraphStyle::arabic(1200)).unwrap();
    assert_eq!(p.missing_chars(), &['中', '文']);
}

#[test]
fn shaping_is_deterministic_and_scales_with_size() {
    let fonts = fonts();
    let text = "النص العربي مع English و 2026";
    let a = Paragraph::shape(&fonts, text, &ParagraphStyle::arabic(1200)).unwrap();
    let b = Paragraph::shape(&fonts, text, &ParagraphStyle::arabic(1200)).unwrap();
    assert_eq!(a.break_lines(20_000), b.break_lines(20_000));

    let big = Paragraph::shape(&fonts, text, &ParagraphStyle::arabic(2400)).unwrap();
    let w1 = a.width(0..text.len());
    let w2 = big.width(0..text.len());
    // Twice the size, twice the width (give or take per-glyph rounding).
    assert!(
        (w2 - 2 * w1).abs() <= text.chars().count() as i32,
        "{w1} vs {w2}"
    );
}

#[test]
fn empty_paragraph_still_has_a_line() {
    let fonts = fonts();
    let p = Paragraph::shape(&fonts, "", &ParagraphStyle::arabic(1200)).unwrap();
    let lines = p.break_lines(10_000);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].glyphs.is_empty());
    assert!(lines[0].height() > 0);
    assert!(Paragraph::shape(&fonts, "x", &ParagraphStyle::new(0)).is_err());
}

#[test]
#[allow(clippy::single_range_in_vec_init)] // a list of one isolate
fn isolates_keep_inline_code_in_its_own_order() {
    let fonts = fonts();
    let text = "ملف .tmo هنا";
    let dot = text.find('.').unwrap();
    let t = dot + 1;
    let order = |isolates: Vec<std::ops::Range<usize>>| {
        let style = ParagraphStyle {
            isolates,
            ..ParagraphStyle::arabic(1200)
        };
        let (_, line) = one_line(&fonts, text, &style);
        let c = clusters(&line);
        let pos = |b: usize| c.iter().position(|&x| x == b).unwrap();
        pos(dot) < pos(t)
    };
    // Plain UAX #9: the dot between Arabic and Latin takes the paragraph's
    // direction and is drawn right of "tmo", so the page reads "tmo.".
    assert!(!order(Vec::new()));
    // As an isolate the code reads ".tmo".
    assert!(order(vec![dot..dot + 4]));
    // Ranges that are empty, out of bounds or inside a character are ignored.
    assert!(!order(vec![2..2, 1..3, 0..1000]));

    // The paragraph's own direction comes from outside its isolates.
    let text = ".tmo ملف";
    let style = ParagraphStyle {
        base: BaseDirection::Auto,
        isolates: vec![0..4],
        ..ParagraphStyle::new(1200)
    };
    let (_, line) = one_line(&fonts, text, &style);
    let c = clusters(&line);
    // Right to left: the code comes first, at the right, read left to right.
    assert!(c.ends_with(&[0, 1, 2, 3]), "{c:?}");
}
