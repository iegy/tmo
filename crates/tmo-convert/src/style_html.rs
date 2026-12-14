// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! The little HTML that Markdown files use to say what Markdown cannot:
//! alignment, colour, size, underline and highlight.
//!
//! People never write this by hand: the editor's buttons do. A block is
//! wrapped in `<div style="text-align:center">`, a run of text in
//! `<span style="color:#C62828">` (or `<u>`, `<mark>`). Everything else in
//! raw HTML is still dropped, and nothing here can run code: only a few tags
//! and a few CSS properties are read, and each value is checked.

use tmo_core::model::{Align, BlockStyle, Color, Direction, Mark, SimpleMark};

/// What one HTML tag means to the Markdown reader.
pub(crate) enum Tag {
    /// `<div ...>`: the blocks until its end are set this way.
    Div(BlockStyle),
    EndDiv,
    /// An inline tag that marks text: its name and the marks it adds.
    Open(String, Vec<Mark>),
    Close(String),
    /// `<br>`.
    Break,
}

/// The tags in a piece of raw HTML that mean something here.
pub(crate) fn tags(html: &str) -> Vec<Tag> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        if rest.starts_with("!--") {
            rest = rest.find("-->").map_or("", |e| &rest[e + 3..]);
            continue;
        }
        let Some(end) = tag_end(rest) else { break };
        let body = &rest[..end];
        rest = &rest[end + 1..];
        let (closing, body) = match body.strip_prefix('/') {
            Some(b) => (true, b),
            None => (false, body),
        };
        let body = body.trim_end_matches('/').trim();
        let name_end = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
        let name = body[..name_end].to_ascii_lowercase();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
            continue;
        }
        if closing {
            match name.as_str() {
                "div" => out.push(Tag::EndDiv),
                n if is_inline(n) => out.push(Tag::Close(canonical(n))),
                _ => {}
            }
            continue;
        }
        let attrs = attributes(&body[name_end..]);
        let attr = |key: &str| {
            attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        match name.as_str() {
            "br" => out.push(Tag::Break),
            "div" => {
                let mut style = BlockStyle::default();
                if let Some(a) = attr("align").and_then(align) {
                    style.align = Some(a);
                }
                if let Some(d) = attr("dir").and_then(direction) {
                    style.dir = Some(d);
                }
                if let Some(css) = attr("style") {
                    style = overlay(style, &block_style(css));
                }
                out.push(Tag::Div(style));
            }
            "span" => {
                let marks = attr("style").map(span_marks).unwrap_or_default();
                out.push(Tag::Open("span".into(), marks));
            }
            "mark" => {
                let mut marks = attr("style").map(span_marks).unwrap_or_default();
                if !marks.iter().any(|m| matches!(m, Mark::Highlight { .. })) {
                    marks.push(Mark::Highlight {
                        highlight: DEFAULT_HIGHLIGHT.into(),
                    });
                }
                out.push(Tag::Open("mark".into(), marks));
            }
            n if is_inline(n) => {
                let simple = match n {
                    "u" | "ins" => SimpleMark::Underline,
                    "s" | "strike" | "del" => SimpleMark::Strike,
                    "b" | "strong" => SimpleMark::Bold,
                    "i" | "em" => SimpleMark::Italic,
                    "sup" => SimpleMark::Sup,
                    _ => SimpleMark::Sub,
                };
                out.push(Tag::Open(canonical(n), vec![Mark::Simple(simple)]));
            }
            _ => {}
        }
    }
    out
}

/// Yellow, for `<mark>` without a colour of its own.
pub(crate) const DEFAULT_HIGHLIGHT: &str = "#FFF59D";

fn is_inline(name: &str) -> bool {
    matches!(
        name,
        "span"
            | "mark"
            | "u"
            | "ins"
            | "s"
            | "strike"
            | "del"
            | "b"
            | "strong"
            | "i"
            | "em"
            | "sup"
            | "sub"
    )
}

/// Tags that mean the same thing close each other.
fn canonical(name: &str) -> String {
    match name {
        "ins" => "u",
        "strike" | "del" => "s",
        "strong" => "b",
        "em" => "i",
        n => n,
    }
    .to_string()
}

/// Where the tag that starts at the beginning of `s` ends: the first `>`
/// outside quotes.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return Some(i),
            _ => {}
        }
    }
    None
}

/// `name="value"` pairs, names in lower case.
fn attributes(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut chars = s.char_indices().peekable();
    while let Some(&(i, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let start = i;
        let mut end = s.len();
        while let Some(&(j, c)) = chars.peek() {
            if c == '=' || c.is_whitespace() {
                end = j;
                break;
            }
            chars.next();
        }
        let name = s[start..end].to_ascii_lowercase();
        while chars.peek().is_some_and(|&(_, c)| c.is_whitespace()) {
            chars.next();
        }
        let mut value = String::new();
        if chars.peek().is_some_and(|&(_, c)| c == '=') {
            chars.next();
            while chars.peek().is_some_and(|&(_, c)| c.is_whitespace()) {
                chars.next();
            }
            match chars.peek().copied() {
                Some((_, q @ ('"' | '\''))) => {
                    chars.next();
                    for (_, c) in chars.by_ref() {
                        if c == q {
                            break;
                        }
                        value.push(c);
                    }
                }
                _ => {
                    while let Some(&(_, c)) = chars.peek() {
                        if c.is_whitespace() {
                            break;
                        }
                        value.push(c);
                        chars.next();
                    }
                }
            }
        }
        if !name.is_empty() {
            out.push((name, value));
        }
    }
    out
}

/// `property: value` pairs of a `style` attribute, in lower case.
fn declarations(css: &str) -> Vec<(String, String)> {
    css.split(';')
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            Some((k.trim().to_ascii_lowercase(), v.trim().to_string()))
        })
        .collect()
}

fn align(v: &str) -> Option<Align> {
    Some(match v.trim().to_ascii_lowercase().as_str() {
        "center" | "middle" => Align::Center,
        "justify" => Align::Justify,
        "start" => Align::Start,
        "end" => Align::End,
        _ => return None,
    })
}

fn direction(v: &str) -> Option<Direction> {
    match v.trim().to_ascii_lowercase().as_str() {
        "rtl" => Some(Direction::Rtl),
        "ltr" => Some(Direction::Ltr),
        _ => None,
    }
}

/// Fills the settings of `base` that `over` gives.
pub(crate) fn overlay(mut base: BlockStyle, over: &BlockStyle) -> BlockStyle {
    macro_rules! take {
        ($($f:ident),*) => { $( if over.$f.is_some() { base.$f = over.$f.clone(); } )* };
    }
    take!(
        align,
        dir,
        line_height,
        space_before,
        space_after,
        indent_start,
        indent_end,
        first_line,
        color,
        background,
        size,
        font
    );
    base
}

/// The block settings a `style` attribute can give.
fn block_style(css: &str) -> BlockStyle {
    let mut s = BlockStyle::default();
    for (k, v) in declarations(css) {
        match k.as_str() {
            "text-align" => s.align = align(&v).or(s.align),
            "direction" => s.dir = direction(&v).or(s.dir),
            "color" => s.color = color(&v).or(s.color.take()),
            "background" | "background-color" => s.background = color(&v).or(s.background.take()),
            "font-size" => s.size = size(&v).or(s.size),
            "line-height" => s.line_height = line_height(&v).or(s.line_height),
            _ => {}
        }
    }
    s
}

/// The marks a `style` attribute on a run of text can give.
fn span_marks(css: &str) -> Vec<Mark> {
    let mut marks = Vec::new();
    for (k, v) in declarations(css) {
        match k.as_str() {
            "color" => marks.extend(color(&v).map(|color| Mark::Color { color })),
            "background" | "background-color" => {
                marks.extend(color(&v).map(|highlight| Mark::Highlight { highlight }))
            }
            "font-size" => marks.extend(size(&v).map(|size| Mark::Size { size })),
            "text-decoration" | "text-decoration-line" if v.contains("underline") => {
                marks.push(Mark::Simple(SimpleMark::Underline))
            }
            _ => {}
        }
    }
    marks
}

/// A colour as TMO writes it: `#RRGGBB`, or `cmyk(c, m, y, k)`. Accepts
/// `#rgb`, `rgb(r, g, b)` (which is what a browser gives back) and a few
/// names; anything else is not a colour.
fn color(v: &str) -> Option<String> {
    let v = v.trim().to_ascii_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let mut out = String::from("#");
            for c in hex.chars() {
                out.push(c);
                out.push(c);
            }
            return Some(out.to_ascii_uppercase());
        }
        return Color::parse(&v).map(|_| v.to_ascii_uppercase());
    }
    if v.starts_with("cmyk(") {
        return Color::parse(&v).map(|_| v);
    }
    if let Some(args) = v
        .strip_prefix("rgb(")
        .or_else(|| v.strip_prefix("rgba("))
        .and_then(|a| a.strip_suffix(')'))
    {
        let parts: Vec<&str> = args
            .split([',', ' ', '/'])
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() < 3 {
            return None;
        }
        let mut ch = [0u8; 3];
        for (slot, p) in ch.iter_mut().zip(&parts) {
            *slot = p.parse::<f32>().ok()?.round().clamp(0.0, 255.0) as u8;
        }
        if let Some(a) = parts.get(3) {
            if a.parse::<f32>().ok()? <= 0.0 {
                return None;
            }
        }
        return Some(format!("#{:02X}{:02X}{:02X}", ch[0], ch[1], ch[2]));
    }
    Some(
        match v.as_str() {
            "black" => "#000000",
            "white" => "#FFFFFF",
            "red" => "#FF0000",
            "green" => "#008000",
            "blue" => "#0000FF",
            "yellow" => "#FFFF00",
            "orange" => "#FFA500",
            "purple" => "#800080",
            "gray" | "grey" => "#808080",
            _ => return None,
        }
        .to_string(),
    )
}

/// A font size in tu from `14pt` or `18px`, between 4 and 200 pt.
fn size(v: &str) -> Option<i32> {
    let v = v.trim().to_ascii_lowercase();
    let (num, per_unit) = match (v.strip_suffix("pt"), v.strip_suffix("px")) {
        (Some(n), _) => (n, 100.0),
        (_, Some(n)) => (n, 75.0),
        _ => return None,
    };
    let n: f32 = num.trim().parse().ok()?;
    let tu = (n * per_unit).round();
    (400.0..=20000.0).contains(&tu).then_some(tu as i32)
}

/// Line spacing in percent from `1.5`, `150%` or `1.5em`.
fn line_height(v: &str) -> Option<u32> {
    let v = v.trim().to_ascii_lowercase();
    let pct = if let Some(n) = v.strip_suffix('%') {
        n.trim().parse::<f32>().ok()?
    } else {
        v.strip_suffix("em")
            .unwrap_or(&v)
            .trim()
            .parse::<f32>()
            .ok()?
            * 100.0
    };
    (50.0..=500.0).contains(&pct).then_some(pct.round() as u32)
}

// ---------------------------------------------------------------------------
// Writing

fn trim_number(n: f64) -> String {
    let s = format!("{n:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A colour that is safe to put in a `style` attribute.
fn safe_color(c: &str) -> Option<&str> {
    Color::parse(c).map(|_| c)
}

/// The `style` value for a block, or nothing when it has no settings that
/// Markdown can carry.
pub(crate) fn block_css(s: &BlockStyle) -> String {
    let mut parts = Vec::new();
    if let Some(a) = s.align {
        parts.push(format!(
            "text-align:{}",
            match a {
                Align::Start => "start",
                Align::End => "end",
                Align::Center => "center",
                Align::Justify => "justify",
            }
        ));
    }
    if let Some(d) = s.dir {
        parts.push(format!(
            "direction:{}",
            if d == Direction::Rtl { "rtl" } else { "ltr" }
        ));
    }
    if let Some(c) = s.color.as_deref().and_then(safe_color) {
        parts.push(format!("color:{c}"));
    }
    if let Some(c) = s.background.as_deref().and_then(safe_color) {
        parts.push(format!("background-color:{c}"));
    }
    if let Some(n) = s.size {
        parts.push(format!("font-size:{}pt", trim_number(n as f64 / 100.0)));
    }
    if let Some(n) = s.line_height {
        parts.push(format!("line-height:{}", trim_number(n as f64 / 100.0)));
    }
    parts.join(";")
}

/// What a run of text carries that Markdown has no delimiter for.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub color: Option<String>,
    pub highlight: Option<String>,
    pub size: Option<i32>,
    pub underline: bool,
}

impl Look {
    pub fn of(marks: &[Mark]) -> Look {
        let mut look = Look::default();
        for m in marks {
            match m {
                Mark::Color { color } => look.color = safe_color(color).map(str::to_string),
                Mark::Highlight { highlight } => {
                    look.highlight = safe_color(highlight).map(str::to_string)
                }
                Mark::Size { size } if (400..=20000).contains(size) => look.size = Some(*size),
                Mark::Simple(SimpleMark::Underline) => look.underline = true,
                _ => {}
            }
        }
        look
    }

    pub fn is_plain(&self) -> bool {
        *self == Look::default()
    }

    /// The opening and closing tags.
    pub fn tags(&self) -> (String, String) {
        let mut css = Vec::new();
        if let Some(c) = &self.color {
            css.push(format!("color:{c}"));
        }
        if let Some(c) = &self.highlight {
            css.push(format!("background-color:{c}"));
        }
        if let Some(n) = self.size {
            css.push(format!("font-size:{}pt", trim_number(n as f64 / 100.0)));
        }
        let (mut open, mut close) = (String::new(), String::new());
        if !css.is_empty() {
            open.push_str(&format!("<span style=\"{}\">", css.join(";")));
            close.insert_str(0, "</span>");
        }
        if self.underline {
            open.push_str("<u>");
            close.insert_str(0, "</u>");
        }
        (open, close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_and_sizes_are_checked() {
        assert_eq!(color("#c62828").as_deref(), Some("#C62828"));
        assert_eq!(color("#f00").as_deref(), Some("#FF0000"));
        assert_eq!(color("rgb(198, 40, 40)").as_deref(), Some("#C62828"));
        assert_eq!(
            color("cmyk(0, 100, 100, 0)").as_deref(),
            Some("cmyk(0, 100, 100, 0)")
        );
        assert_eq!(color("expression(alert(1))"), None);
        assert_eq!(color("url(x)"), None);
        assert_eq!(size("14pt"), Some(1400));
        assert_eq!(size("16px"), Some(1200));
        assert_eq!(size("1pt"), None);
        assert_eq!(size("9999pt"), None);
        assert_eq!(line_height("1.5"), Some(150));
        assert_eq!(line_height("200%"), Some(200));
    }

    #[test]
    fn only_known_tags_mean_anything() {
        let t = tags("<script>alert(1)</script><span style=\"color:red;position:fixed\">");
        assert_eq!(t.len(), 1);
        match &t[0] {
            Tag::Open(n, m) => {
                assert_eq!(n, "span");
                assert_eq!(m.len(), 1);
            }
            _ => panic!("expected a span"),
        }
        assert!(matches!(tags("<div align=\"center\">")[0], Tag::Div(_)));
        assert!(matches!(tags("</div>")[0], Tag::EndDiv));
    }
}
