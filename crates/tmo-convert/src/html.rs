// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! HTML pages to TMO (feature `html`).
//!
//! The page is parsed the way browsers parse it (html5ever), then its
//! structure is carried over: headings, paragraphs, lists, tables, block
//! quotes, code, pictures, links, and bold, italic, underline, strikethrough,
//! superscript and subscript, from tags, `style` attributes and simple class
//! rules (`.c1 { font-weight: 700 }`, as Google Docs writes them).
//!
//! A page with one `<main>` (or else one `<article>`) gives that part only,
//! which leaves out a site's menus and footers. Scripts, styles, forms,
//! embedded frames and hidden elements are never read. Pictures come from
//! `data:` addresses in the page, or from a loader for any other address;
//! nothing is fetched from the network here.

use std::collections::HashMap;
use std::fmt;

use ego_tree::NodeRef;
use scraper::{Html, Node};
use tmo_core::model::{
    Align, Block, Cell, Content, Direction, Mark, Metadata, SimpleMark, Span, VAlign,
};

use crate::{Defaults, DocOptions, Image};

/// Why a page could not be converted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HtmlError {
    /// Larger than [`MAX_INPUT`].
    TooLarge,
    /// No text or pictures.
    Empty,
    /// More elements, or deeper nesting, than [`MAX_ELEMENTS`] and
    /// [`MAX_NESTING`] allow.
    TooComplex,
}

impl fmt::Display for HtmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HtmlError::TooLarge => write!(f, "the page is larger than {} MB", MAX_INPUT >> 20),
            HtmlError::Empty => write!(f, "the page has no text or pictures"),
            HtmlError::TooComplex => write!(
                f,
                "the page has more than {MAX_ELEMENTS} elements or nests them more than \
                 {MAX_NESTING} deep"
            ),
        }
    }
}

impl std::error::Error for HtmlError {}

type Result<T> = std::result::Result<T, HtmlError>;

/// The largest page read, in bytes.
pub const MAX_INPUT: usize = 64 << 20;

/// Elements nested deeper than this are read as plain text, so a hostile
/// page cannot exhaust the stack.
const MAX_DEPTH: usize = 200;

/// The most elements a page may have. With [`MAX_NESTING`], this bounds
/// the parser's work, which grows with elements times nesting depth.
pub const MAX_ELEMENTS: usize = 500_000;

/// The deepest nesting a page may have, counting elements whose end tag
/// may be left out (such as `<p>` and `<li>`) as not nesting.
pub const MAX_NESTING: usize = 512;

/// The widest cell span and table kept.
const MAX_SPAN: usize = 64;

/// True if the bytes look like an HTML page.
pub fn sniff(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(2048)];
    let text = decode(head).to_ascii_lowercase();
    let text = text.trim_start();
    text.starts_with('<')
        && ["<!doctype html", "<html", "<head", "<body"]
            .iter()
            .any(|t| text.contains(t))
}

/// The page's text: UTF-8 or UTF-16 by byte order mark, else UTF-8 when it
/// is valid, else the legacy encoding the page declares (Windows-1256,
/// ISO-8859-6 or Windows-1252), else the likelier of Windows-1256 and
/// Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8_lossy(rest).into_owned();
    }
    for (bom, le) in [(b"\xFF\xFE", true), (b"\xFE\xFF", false)] {
        if let Some(rest) = bytes.strip_prefix(bom) {
            let units = rest.chunks_exact(2).map(|c| {
                let pair = [c[0], c[1]];
                if le {
                    u16::from_le_bytes(pair)
                } else {
                    u16::from_be_bytes(pair)
                }
            });
            return char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect();
        }
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let declared = declared_charset(bytes);
    let legacy = match declared.as_deref() {
        Some("windows-1256" | "cp1256" | "x-cp1256") => Legacy::Windows1256,
        Some("iso-8859-6" | "iso_8859-6" | "arabic" | "asmo-708" | "ecma-114") => Legacy::Iso88596,
        Some("windows-1252" | "iso-8859-1" | "latin1" | "us-ascii" | "ascii" | "cp1252") => {
            Legacy::Windows1252
        }
        Some("utf-8" | "utf8") => return String::from_utf8_lossy(bytes).into_owned(),
        _ => {
            // Arabic letters fill most of Windows-1256's upper half; text in
            // Western European languages uses few bytes from it.
            let high = bytes.iter().filter(|&&b| b >= 0x80).count();
            let arabic = bytes
                .iter()
                .filter(|&&b| {
                    b >= 0x80
                        && ('\u{0600}'..='\u{06FF}').contains(&WINDOWS_1256[b as usize - 0x80])
                })
                .count();
            if arabic * 2 > high {
                Legacy::Windows1256
            } else {
                Legacy::Windows1252
            }
        }
    };
    bytes.iter().map(|&b| legacy.char(b)).collect()
}

#[derive(Clone, Copy)]
enum Legacy {
    Windows1256,
    Iso88596,
    Windows1252,
}

impl Legacy {
    fn char(self, b: u8) -> char {
        if b < 0x80 {
            return b as char;
        }
        match self {
            Legacy::Windows1256 => WINDOWS_1256[b as usize - 0x80],
            Legacy::Windows1252 => match b {
                0x80..=0x9F => WINDOWS_1252_C1[b as usize - 0x80],
                _ => b as char,
            },
            Legacy::Iso88596 => match b {
                0xA0 | 0xA4 | 0xAD => b as char,
                0xAC | 0xBB | 0xBF | 0xC1..=0xDA | 0xE0..=0xF2 => {
                    char::from_u32(0x560 + b as u32).unwrap_or(char::REPLACEMENT_CHARACTER)
                }
                _ => char::REPLACEMENT_CHARACTER,
            },
        }
    }
}

/// The `charset` a page declares in its first 4 KB, lowercased.
fn declared_charset(bytes: &[u8]) -> Option<String> {
    let head: String = bytes[..bytes.len().min(4096)]
        .iter()
        .map(|&b| {
            if b < 0x80 {
                (b as char).to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    let at = head.find("charset=")? + "charset=".len();
    let value: String = head[at..]
        .trim_start_matches(['"', '\''])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
        .collect();
    (!value.is_empty()).then_some(value)
}

/// Converts a page to a TMO content tree. Pictures have no image (only
/// their alt text); [`to_document`] loads them.
pub fn to_content(html: &str) -> Result<Content> {
    Ok(read(html)?.content)
}

/// Converts a page to a reflow-only TMO document, with the pictures the
/// page carries as `data:` addresses. Options left empty are taken from the
/// page: direction, language, title, author.
pub fn to_document(bytes: &[u8], opts: &DocOptions) -> Result<tmo_core::Document> {
    to_document_with_images(bytes, opts, |_| None)
}

/// Like [`to_document`]; `load` gets every other picture's address (a
/// relative path is percent-decoded, without its query) and returns the
/// file, or `None` to show the alt text instead. Only PNG, JPEG and WebP
/// files within the size limits are kept. Each address is loaded once.
pub fn to_document_with_images(
    bytes: &[u8],
    opts: &DocOptions,
    mut load: impl FnMut(&str) -> Option<Image>,
) -> Result<tmo_core::Document> {
    if bytes.len() > MAX_INPUT {
        return Err(HtmlError::TooLarge);
    }
    let page = read(&decode(bytes))?;
    let mut content = page.content;
    if content.blocks.is_empty() {
        return Err(HtmlError::Empty);
    }
    let images = crate::attach_images(&mut content, page.images, |src| {
        let img = match data_url(src) {
            Some(data) => Some(Image::from(data)),
            None => load(src),
        };
        img.filter(|i| crate::usable_image(&i.data))
    });
    drop_blank_pictures(&mut content.blocks);
    let mut doc = crate::document(content, opts, page.defaults);
    doc.images = images;
    Ok(doc)
}

/// Removes pictures that could not be loaded and have no description.
fn drop_blank_pictures(blocks: &mut Vec<Block>) {
    blocks.retain(|b| !matches!(b, Block::Image { image: 0, alt, .. } if alt.trim().is_empty()));
    for b in blocks {
        match b {
            Block::List { items, .. } => items.iter_mut().for_each(drop_blank_pictures),
            Block::Table { rows, .. } => rows
                .iter_mut()
                .flatten()
                .for_each(|c| drop_blank_pictures(&mut c.blocks)),
            Block::Quote { blocks, .. } => drop_blank_pictures(blocks),
            _ => {}
        }
    }
}

/// What [`read`] finds in a page.
struct Page {
    content: Content,
    /// Picture block ids and their addresses.
    images: Vec<(String, String)>,
    defaults: Defaults,
}

fn read(html: &str) -> Result<Page> {
    if too_complex(html) {
        return Err(HtmlError::TooComplex);
    }
    let doc = Html::parse_document(html);
    let root = doc.tree.root();
    let mut classes = HashMap::new();
    let mut meta = Metadata::default();
    let (mut html_el, mut body, mut mains, mut articles) = (None, None, Vec::new(), Vec::new());
    let mut html_lang = None;
    let mut dir = None;
    for node in root.descendants() {
        let Some(el) = node.value().as_element() else {
            continue;
        };
        match el.name() {
            "html" if html_el.is_none() => {
                html_el = Some(node);
                html_lang = el.attr("lang").or(el.attr("xml:lang")).map(str::to_string);
                dir = dir.or(el.attr("dir").and_then(direction));
            }
            "body" if body.is_none() => {
                body = Some(node);
                dir = dir.or(el.attr("dir").and_then(direction));
            }
            "style" => parse_style_sheet(&text_of(node), &mut classes),
            "title" if meta.title.is_none() => {
                let t = collapse(&text_of(node));
                meta.title = (!t.trim().is_empty()).then(|| t.trim().to_string());
            }
            "meta" => {
                let name = el.attr("name").unwrap_or_default().to_ascii_lowercase();
                let value = el.attr("content").unwrap_or_default().trim();
                if value.is_empty() {
                    continue;
                }
                match name.as_str() {
                    "author" => meta.authors.push(value.to_string()),
                    "description" if meta.subject.is_none() => {
                        meta.subject = Some(value.to_string())
                    }
                    "keywords" if meta.keywords.is_empty() => {
                        meta.keywords = value
                            .split([',', '،'])
                            .map(|k| k.trim().to_string())
                            .filter(|k| !k.is_empty())
                            .collect()
                    }
                    _ => {}
                }
            }
            "main" if !hidden(el) => mains.push(node),
            "article" if !hidden(el) => articles.push(node),
            _ => {}
        }
    }
    let start = match (mains.as_slice(), articles.as_slice()) {
        ([main], _) => Some(*main),
        (_, [article]) => Some(*article),
        _ => body.or(html_el),
    };
    let mut conv = Conv {
        classes,
        ..Default::default()
    };
    let mut blocks = Vec::new();
    if let Some(start) = start {
        let inner = narrow(start);
        if inner != start {
            // The page title is often above the text, outside the part read.
            let heading =
                |n: &NodeRef<Node>| n.value().as_element().is_some_and(|e| e.name() == "h1");
            if !inner.descendants().any(|n| heading(&n)) {
                if let Some(h1) = start.descendants().find(heading) {
                    conv.node(h1, &mut blocks, 1);
                }
            }
        }
        conv.children(inner, &mut blocks, 0);
        conv.flush(&mut blocks);
    }
    let content = Content { page: None, blocks };
    // "Title - Site" in <title> when the page's heading says "Title".
    if let (Some(title), Some(Block::Heading { level: 1, .. })) =
        (&meta.title, content.blocks.first())
    {
        let heading = content.blocks[0].own_text().unwrap_or_default();
        let rest = title
            .strip_prefix(heading.trim())
            .unwrap_or_default()
            .trim_start();
        if !heading.trim().is_empty()
            && ["-", "|", "–", "—", ":", "·"]
                .iter()
                .any(|s| rest.starts_with(s))
        {
            meta.title = Some(heading.trim().to_string());
        }
    }
    let dir = dir.or_else(|| {
        let (ar, latin) = content.plain_text().chars().fold((0, 0), |(ar, la), c| {
            if ('\u{0590}'..='\u{08FF}').contains(&c) && c.is_alphabetic() {
                (ar + 1, la)
            } else if c.is_ascii_alphabetic() {
                (ar, la + 1)
            } else {
                (ar, la)
            }
        });
        (ar + latin > 0).then_some(if ar > latin {
            Direction::Rtl
        } else {
            Direction::Ltr
        })
    });
    Ok(Page {
        content,
        images: conv.images,
        defaults: Defaults {
            dir,
            lang_rtl: html_lang.clone(),
            lang_ltr: html_lang,
            meta,
        },
    })
}

/// The part of a web page that holds its text: the deepest element with
/// nearly all the text of the page's paragraphs. This leaves out menus,
/// language lists and footers that sites put next to the text. Short
/// pages, and pages whose text is spread out, are read whole.
fn narrow(start: NodeRef<Node>) -> NodeRef<Node> {
    let mut text: HashMap<ego_tree::NodeId, usize> = HashMap::new();
    for p in start.descendants() {
        if !p.value().as_element().is_some_and(|e| e.name() == "p") {
            continue;
        }
        let len = text_of(p).chars().filter(|c| !c.is_whitespace()).count();
        for a in p.ancestors() {
            *text.entry(a.id()).or_default() += len;
            if a.id() == start.id() {
                break;
            }
        }
    }
    let total = text.get(&start.id()).copied().unwrap_or(0);
    if total < 500 {
        return start;
    }
    let mut cur = start;
    while let Some(child) = cur.children().find(|c| {
        c.value().is_element() && text.get(&c.id()).copied().unwrap_or(0) * 100 >= total * 95
    }) {
        cur = child;
    }
    cur
}

/// A quick scan of the tags, before parsing: true if the page has more
/// than [`MAX_ELEMENTS`] elements or nests them more than [`MAX_NESTING`]
/// deep. Comments and the contents of scripts and styles are skipped.
fn too_complex(html: &str) -> bool {
    // Elements without content, or whose end tag may be left out.
    const FLAT: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source",
        "track", "wbr", "p", "li", "dt", "dd", "tr", "td", "th", "option", "optgroup", "colgroup",
        "thead", "tbody", "tfoot", "rt", "rp", "caption", "html", "head", "body", "image",
    ];
    let b = html.as_bytes();
    let (mut i, mut elements, mut depth) = (0, 0usize, 0usize);
    while let Some(at) = b[i..].iter().position(|&c| c == b'<') {
        i += at + 1;
        if b[i..].starts_with(b"!--") {
            i = match html[i..].find("-->") {
                Some(end) => i + end + 3,
                None => return false,
            };
            continue;
        }
        let closing = b.get(i) == Some(&b'/');
        let start = i + closing as usize;
        let len = b[start..]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        if len == 0 || !b[start].is_ascii_alphabetic() {
            continue;
        }
        let name = html[start..start + len].to_ascii_lowercase();
        i = start + len;
        if FLAT.contains(&name.as_str()) {
            continue;
        }
        if closing {
            depth = depth.saturating_sub(1);
            continue;
        }
        elements += 1;
        if matches!(
            name.as_str(),
            "script" | "style" | "textarea" | "title" | "xmp"
        ) {
            // Skip to the matching end tag.
            loop {
                let Some(at) = html[i..].find("</") else {
                    return false;
                };
                i += at + 2;
                if b[i..].len() >= len && b[i..i + len].eq_ignore_ascii_case(name.as_bytes()) {
                    break;
                }
            }
            continue;
        }
        depth += 1;
        if elements > MAX_ELEMENTS || depth > MAX_NESTING {
            return true;
        }
    }
    false
}

fn direction(value: &str) -> Option<Direction> {
    match value.trim().to_ascii_lowercase().as_str() {
        "rtl" => Some(Direction::Rtl),
        "ltr" => Some(Direction::Ltr),
        _ => None,
    }
}

/// All the text under a node.
fn text_of(node: NodeRef<Node>) -> String {
    node.descendants()
        .filter_map(|n| n.value().as_text().map(|t| &**t))
        .collect()
}

/// Runs of HTML white space become one space.
fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C') {
            space = true;
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    out
}

// ---------------------------------------------------------------------------
// Styles

/// What a `style` attribute or class rule says that matters here.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Style {
    marks: [bool; 7],
    hidden: bool,
    break_before: bool,
    break_after: bool,
    /// 0xRRGGBB.
    color: Option<u32>,
    background: Option<u32>,
    /// Font size in tu.
    size: Option<i32>,
    align: Option<TextAlign>,
    valign: Option<VAlign>,
}

/// `text-align`: `left` and `right` are physical.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TextAlign {
    Left,
    Right,
    Center,
    Justify,
    Start,
    End,
}

impl TextAlign {
    fn parse(v: &str) -> Option<TextAlign> {
        Some(match v.trim().to_ascii_lowercase().as_str() {
            "left" => TextAlign::Left,
            "right" => TextAlign::Right,
            "center" | "middle" => TextAlign::Center,
            "justify" => TextAlign::Justify,
            "start" => TextAlign::Start,
            "end" => TextAlign::End,
            _ => return None,
        })
    }

    /// The alignment for a paragraph laid out right to left or not.
    fn logical(self, rtl: bool) -> Align {
        match self {
            TextAlign::Center => Align::Center,
            TextAlign::Justify => Align::Justify,
            TextAlign::Start => Align::Start,
            TextAlign::End => Align::End,
            TextAlign::Left if rtl => Align::End,
            TextAlign::Right if !rtl => Align::End,
            TextAlign::Left | TextAlign::Right => Align::Start,
        }
    }
}

/// A CSS color: `#rgb`, `#rrggbb`, `rgb(r, g, b)` or a basic name.
/// Transparent and unknown colors give `None`.
fn css_color(value: &str) -> Option<u32> {
    let v = value.trim().to_ascii_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        return match hex.len() {
            3 | 4 => {
                let n = u32::from_str_radix(&hex[..3], 16).ok()?;
                let (r, g, b) = ((n >> 8) & 15, (n >> 4) & 15, n & 15);
                Some(((r * 17) << 16) | ((g * 17) << 8) | (b * 17))
            }
            6 | 8 => u32::from_str_radix(&hex[..6], 16).ok(),
            _ => None,
        };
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
        if parts.len() == 4 && parts[3].trim().parse::<f64>().is_ok_and(|a| a == 0.0) {
            return None;
        }
        let mut rgb = 0u32;
        for p in parts.iter().take(3) {
            let c = match p.strip_suffix('%') {
                Some(pct) => pct.parse::<f64>().ok()? * 2.55,
                None => p.parse::<f64>().ok()?,
            };
            rgb = rgb << 8 | c.round().clamp(0.0, 255.0) as u32;
        }
        return (parts.len() >= 3).then_some(rgb);
    }
    Some(match v.as_str() {
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        "red" => 0xFF0000,
        "green" => 0x008000,
        "blue" => 0x0000FF,
        "yellow" => 0xFFFF00,
        "orange" => 0xFFA500,
        "purple" => 0x800080,
        "gray" | "grey" => 0x808080,
        "silver" => 0xC0C0C0,
        "maroon" => 0x800000,
        "navy" => 0x000080,
        "teal" => 0x008080,
        "olive" => 0x808000,
        "lime" => 0x00FF00,
        "aqua" | "cyan" => 0x00FFFF,
        "fuchsia" | "magenta" => 0xFF00FF,
        "brown" => 0xA52A2A,
        "pink" => 0xFFC0CB,
        "gold" => 0xFFD700,
        "darkred" => 0x8B0000,
        "darkgreen" => 0x006400,
        "darkblue" => 0x00008B,
        "lightgray" | "lightgrey" => 0xD3D3D3,
        "lightyellow" => 0xFFFFE0,
        "lightblue" => 0xADD8E6,
        _ => return None,
    })
}

/// A CSS font size in tu: px, pt, em, rem and percent (of 12 pt).
fn css_size(value: &str) -> Option<i32> {
    let v = value.trim().to_ascii_lowercase();
    let num = |suffix: &str| v.strip_suffix(suffix)?.trim().parse::<f64>().ok();
    let tu = if let Some(n) = num("px") {
        n * 75.0
    } else if let Some(n) = num("pt") {
        n * 100.0
    } else if let Some(n) = num("rem").or_else(|| num("em")) {
        n * 1200.0
    } else {
        num("%")? * 12.0
    };
    (100.0..=40_000.0)
        .contains(&tu)
        .then_some(tu.round() as i32)
}

fn hex(c: u32) -> String {
    format!("#{c:06X}")
}

const MARKS: [SimpleMark; 7] = [
    SimpleMark::Bold,
    SimpleMark::Italic,
    SimpleMark::Underline,
    SimpleMark::Strike,
    SimpleMark::Code,
    SimpleMark::Sup,
    SimpleMark::Sub,
];

impl Style {
    fn mark(&mut self, m: SimpleMark) {
        if let Some(i) = MARKS.iter().position(|&x| x == m) {
            self.marks[i] = true;
        }
    }

    fn merge(&mut self, other: &Style) {
        for (a, b) in self.marks.iter_mut().zip(other.marks) {
            *a |= b;
        }
        self.hidden |= other.hidden;
        self.break_before |= other.break_before;
        self.break_after |= other.break_after;
        self.color = other.color.or(self.color);
        self.background = other.background.or(self.background);
        self.size = other.size.or(self.size);
        self.align = other.align.or(self.align);
        self.valign = other.valign.or(self.valign);
    }

    fn parse(decls: &str) -> Style {
        let mut s = Style::default();
        for decl in decls.split(';') {
            let Some((prop, value)) = decl.split_once(':') else {
                continue;
            };
            let prop = prop.trim().to_ascii_lowercase();
            let value = value
                .trim()
                .trim_end_matches("!important")
                .trim()
                .to_ascii_lowercase();
            match prop.as_str() {
                "font-weight" => {
                    let heavy = value.parse::<u32>().map(|w| w >= 600);
                    if value == "bold" || value == "bolder" || heavy == Ok(true) {
                        s.mark(SimpleMark::Bold);
                    }
                }
                "font-style" if value.starts_with("italic") || value.starts_with("oblique") => {
                    s.mark(SimpleMark::Italic)
                }
                "text-decoration" | "text-decoration-line" => {
                    if value.contains("underline") {
                        s.mark(SimpleMark::Underline);
                    }
                    if value.contains("line-through") {
                        s.mark(SimpleMark::Strike);
                    }
                }
                "vertical-align" if value == "super" => s.mark(SimpleMark::Sup),
                "vertical-align" if value == "sub" => s.mark(SimpleMark::Sub),
                "vertical-align" => {
                    s.valign = match value.as_str() {
                        "middle" => Some(VAlign::Middle),
                        "bottom" => Some(VAlign::Bottom),
                        "top" => Some(VAlign::Top),
                        _ => None,
                    }
                }
                "color" => s.color = css_color(&value),
                "background-color" | "background" => {
                    s.background = value.split_whitespace().find_map(css_color)
                }
                "font-size" => s.size = css_size(&value),
                "text-align" => s.align = TextAlign::parse(&value),
                "font-family" => {
                    let mono = ["monospace", "courier", "consolas", "menlo", "monaco"];
                    if mono.iter().any(|m| value.contains(m)) {
                        s.mark(SimpleMark::Code);
                    }
                }
                "display" if value == "none" => s.hidden = true,
                "visibility" if value == "hidden" || value == "collapse" => s.hidden = true,
                "page-break-before" | "break-before" if value == "always" || value == "page" => {
                    s.break_before = true
                }
                "page-break-after" | "break-after" if value == "always" || value == "page" => {
                    s.break_after = true
                }
                _ => {}
            }
        }
        s
    }
}

/// Reads rules whose selectors are a single class, optionally after an
/// element name (`.c1`, `p.c1`); other rules are ignored. Rules inside
/// `@media` apply only to print.
fn parse_style_sheet(css: &str, classes: &mut HashMap<String, Style>) {
    let mut text = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        text.push_str(&rest[..at]);
        rest = rest[at + 2..].split_once("*/").map_or("", |(_, r)| r);
    }
    text.push_str(rest);
    // Whether the rules of each open at-rule block apply.
    let mut blocks: Vec<bool> = Vec::new();
    // The open style rule: its selectors, where its body starts, and how
    // many blocks are nested in it.
    let mut rule: Option<(&str, usize, usize)> = None;
    let mut start = 0;
    for (i, c) in text.char_indices() {
        match (c, &mut rule) {
            ('{', Some((_, _, nested))) => *nested += 1,
            ('}', Some((_, _, nested))) if *nested > 0 => *nested -= 1,
            ('}', Some((selectors, body, _))) => {
                if blocks.iter().all(|&a| a) {
                    apply_rule(selectors, &text[*body..i], classes);
                }
                rule = None;
                start = i + 1;
            }
            ('{', None) => {
                let prelude = text[start..i].trim();
                if prelude.starts_with('@') {
                    let p = prelude.to_ascii_lowercase();
                    let print =
                        p.starts_with("@media") && p.contains("print") && !p.contains("not print");
                    let plain = p.starts_with("@supports") || p.starts_with("@layer");
                    blocks.push(print || plain);
                } else {
                    rule = Some((prelude, i + 1, 0));
                }
                start = i + 1;
            }
            ('}', None) => {
                blocks.pop();
                start = i + 1;
            }
            _ => {}
        }
    }
}

fn apply_rule(selectors: &str, body: &str, classes: &mut HashMap<String, Style>) {
    let style = Style::parse(body);
    if style == Style::default() {
        return;
    }
    let simple = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    for sel in selectors.split(',') {
        if let Some((tag, class)) = sel.trim().split_once('.') {
            if !class.is_empty() && simple(tag) && simple(class) {
                classes.entry(class.to_string()).or_default().merge(&style);
            }
        }
    }
}

/// Classes that mark parts not meant to be read as the text: print and
/// screen reader conventions, and Wikipedia's edit links and navigation
/// boxes.
const SKIPPED_CLASSES: &[&str] = &[
    "noprint",
    "no-print",
    "sr-only",
    "visually-hidden",
    "screen-reader-text",
    "mw-editsection",
    "mw-jump-link",
    "navbox",
];

fn hidden(el: &scraper::node::Element) -> bool {
    el.attr("hidden").is_some()
        || el.classes().any(|c| SKIPPED_CLASSES.contains(&c))
        || el.attr("role").is_some_and(|r| {
            r.eq_ignore_ascii_case("navigation") || r.eq_ignore_ascii_case("search")
        })
        || el
            .attr("aria-hidden")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        || el.attr("style").is_some_and(|s| Style::parse(s).hidden)
}

// ---------------------------------------------------------------------------
// Conversion

/// Elements never read.
const SKIPPED: &[&str] = &[
    "head", "script", "style", "noscript", "template", "iframe", "frame", "frameset", "object",
    "embed", "svg", "canvas", "video", "audio", "map", "input", "button", "select", "textarea",
    "option", "datalist", "dialog", "nav", "link", "meta", "title", "base",
];

/// Elements that start and end a block of their own.
const BLOCKS: &[&str] = &[
    "html",
    "body",
    "main",
    "article",
    "section",
    "div",
    "p",
    "header",
    "footer",
    "aside",
    "address",
    "center",
    "form",
    "fieldset",
    "legend",
    "details",
    "summary",
    "hgroup",
    "figcaption",
    "caption",
    "dd",
    "dt",
    "li",
    "tr",
    "td",
    "th",
    "thead",
    "tbody",
    "tfoot",
];

#[derive(Default)]
struct Conv {
    classes: HashMap<String, Style>,
    /// Inline text of the block being read.
    spans: Vec<Span>,
    /// Marks of the elements open around the current text.
    marks: Vec<Mark>,
    /// Inside `<pre>`: white space is kept.
    pre: usize,
    /// Inside a table cell: nested tables become their cells' text.
    in_cell: usize,
    /// The caption of the figure being read, for pictures without alt text.
    caption: Option<String>,
    images: Vec<(String, String)>,
    next_id: u32,
}

impl Conv {
    fn id(&mut self) -> String {
        self.next_id += 1;
        format!("b{}", self.next_id)
    }

    fn style(&self, el: &scraper::node::Element) -> Style {
        let mut s = Style::default();
        for class in el.classes() {
            if let Some(c) = self.classes.get(class) {
                s.merge(c);
            }
        }
        if let Some(a) = el.attr("align") {
            s.align = TextAlign::parse(a).or(s.align);
        }
        if let Some(c) = el.attr("bgcolor").and_then(css_color) {
            s.background = Some(c);
        }
        if el.name() == "font" {
            s.color = el.attr("color").and_then(css_color).or(s.color);
        }
        if let Some(v) = el.attr("valign") {
            s.valign = match v.trim().to_ascii_lowercase().as_str() {
                "middle" | "center" => Some(VAlign::Middle),
                "bottom" => Some(VAlign::Bottom),
                _ => s.valign,
            };
        }
        if let Some(inline) = el.attr("style") {
            s.merge(&Style::parse(inline));
        }
        s
    }

    /// Adds text to the current block, joining white space across spans.
    fn push_text(&mut self, text: &str) {
        let mut text = if self.pre > 0 {
            text.to_string()
        } else {
            collapse(text)
        };
        if self.pre == 0 {
            let after_space = self
                .spans
                .last()
                .and_then(|s| s.text.chars().last())
                .is_none_or(|c| c == ' ' || c == '\n');
            if after_space {
                text = text.trim_start_matches(' ').to_string();
            }
        }
        if text.is_empty() {
            return;
        }
        let marks = effective(&self.marks);
        match self.spans.last_mut() {
            Some(last) if last.marks == marks => last.text.push_str(&text),
            _ => self.spans.push(Span { text, marks }),
        }
    }

    fn line_break(&mut self) {
        if let Some(last) = self.spans.last_mut() {
            let trimmed = last.text.trim_end_matches(' ').len();
            last.text.truncate(trimmed);
        }
        let marks = effective(&self.marks);
        match self.spans.last_mut() {
            Some(last) if last.marks == marks => last.text.push('\n'),
            _ => self.spans.push(Span {
                text: "\n".into(),
                marks,
            }),
        }
    }

    /// Ends the current paragraph.
    fn flush(&mut self, out: &mut Vec<Block>) {
        let spans = tidy(std::mem::take(&mut self.spans));
        if !spans.is_empty() {
            let id = self.id();
            out.push(Block::Paragraph {
                style: Default::default(),
                id,
                content: spans,
            });
        }
    }

    /// The blocks of an element's content, read with an inline buffer of
    /// their own.
    fn container(&mut self, node: NodeRef<Node>, depth: usize) -> Vec<Block> {
        let saved = std::mem::take(&mut self.spans);
        let mut out = Vec::new();
        self.children(node, &mut out, depth);
        self.flush(&mut out);
        self.spans = saved;
        out
    }

    fn children(&mut self, node: NodeRef<Node>, out: &mut Vec<Block>, depth: usize) {
        for child in node.children() {
            self.node(child, out, depth + 1);
        }
    }

    fn node(&mut self, node: NodeRef<Node>, out: &mut Vec<Block>, depth: usize) {
        let el = match node.value() {
            Node::Text(t) => return self.push_text(t),
            Node::Element(el) => el,
            _ => return,
        };
        let name = el.name();
        if name == "svg" && !hidden(el) {
            let label = el.attr("aria-label").map(str::to_string);
            if let Some(svg) = scraper::ElementRef::wrap(node).map(|e| e.html()) {
                let id = self.id();
                self.flush(out);
                if let Some(b) = crate::drawing_block(&svg, id, label) {
                    out.push(b);
                }
            }
            return;
        }
        if SKIPPED.contains(&name) || hidden(el) {
            return;
        }
        let style = self.style(el);
        if style.hidden {
            return;
        }
        if depth > MAX_DEPTH {
            return self.push_text(&text_of(node));
        }
        if style.break_before {
            self.flush(out);
            let id = self.id();
            out.push(Block::PageBreak { page: None, id });
        }
        let pushed = self.open_marks(name, el, &style);
        self.element(node, name, el, out, depth);
        self.marks.truncate(self.marks.len() - pushed);
        if style.break_after {
            self.flush(out);
            let id = self.id();
            out.push(Block::PageBreak { page: None, id });
        }
    }

    /// Pushes the marks an element adds; returns how many.
    fn open_marks(&mut self, name: &str, el: &scraper::node::Element, style: &Style) -> usize {
        let mut add: Vec<Mark> = Vec::new();
        let tag = match name {
            "b" | "strong" | "dt" | "th" => Some(SimpleMark::Bold),
            "i" | "em" | "cite" | "dfn" | "var" => Some(SimpleMark::Italic),
            "u" | "ins" => Some(SimpleMark::Underline),
            "s" | "strike" | "del" => Some(SimpleMark::Strike),
            "code" | "kbd" | "samp" | "tt" if self.pre == 0 => Some(SimpleMark::Code),
            "sup" => Some(SimpleMark::Sup),
            "sub" => Some(SimpleMark::Sub),
            _ => None,
        };
        let mut style = *style;
        if let Some(m) = tag {
            style.mark(m);
        }
        if self.pre > 0 {
            style.marks[4] = false;
        }
        for (on, m) in style.marks.iter().zip(MARKS) {
            let mark = Mark::Simple(m);
            if *on && !self.marks.contains(&mark) {
                add.push(mark);
            }
        }
        if name == "a" {
            if let Some(link) = el.attr("href").and_then(link_target) {
                add.push(Mark::Link { link });
            }
        }
        if let Some(c) = style.color {
            add.push(Mark::Color { color: hex(c) });
        }
        if let Some(size) = style.size {
            add.push(Mark::Size { size });
        }
        // Behind a block it is the block's background.
        if let Some(c) = style
            .background
            .filter(|_| !BLOCKS.contains(&name) && !name.starts_with('h'))
        {
            if c != 0xFFFFFF {
                add.push(Mark::Highlight { highlight: hex(c) });
            }
        }
        let n = add.len();
        self.marks.extend(add);
        n
    }

    fn element(
        &mut self,
        node: NodeRef<Node>,
        name: &str,
        el: &scraper::node::Element,
        out: &mut Vec<Block>,
        depth: usize,
    ) {
        match name {
            "br" => self.line_break(),
            "wbr" => {}
            "hr" => self.flush(out),
            "img" => self.image(el, out),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush(out);
                let level = name.as_bytes()[1] - b'0';
                let blocks = self.container(node, depth);
                let mut spans = Vec::new();
                let mut rest = Vec::new();
                for b in blocks {
                    match b {
                        Block::Paragraph { content, .. } if rest.is_empty() => {
                            if !spans.is_empty() {
                                spans.push(Span::plain(" "));
                            }
                            spans.extend(content);
                        }
                        other => rest.push(other),
                    }
                }
                // Headings are bold already.
                let bold = Mark::Simple(SimpleMark::Bold);
                spans
                    .iter_mut()
                    .for_each(|s| s.marks.retain(|m| *m != bold));
                let content = tidy(spans);
                if !content.is_empty() {
                    let id = self.id();
                    let mut heading = Block::Heading {
                        style: Default::default(),
                        id,
                        level,
                        content,
                    };
                    set_block_style(&mut heading, &self.style(el));
                    out.push(heading);
                }
                out.extend(rest);
            }
            "ul" | "ol" | "menu" | "dir" => {
                self.flush(out);
                let items = self.list_items(node, depth);
                if !items.is_empty() {
                    let id = self.id();
                    out.push(Block::List {
                        style: Default::default(),
                        id,
                        ordered: name == "ol",
                        items,
                    });
                }
            }
            "table" => {
                self.flush(out);
                self.table(node, out, depth);
            }
            "blockquote" => {
                self.flush(out);
                let blocks = self.container(node, depth);
                if !blocks.is_empty() {
                    let id = self.id();
                    out.push(Block::Quote {
                        style: Default::default(),
                        id,
                        blocks,
                    });
                }
            }
            "pre" | "listing" | "xmp" | "plaintext" => {
                self.flush(out);
                let text = self.pre_text(node);
                let text = text
                    .strip_prefix('\n')
                    .unwrap_or(&text)
                    .trim_end()
                    .to_string();
                if !text.trim().is_empty() {
                    let lang = code_language(el).or_else(|| {
                        node.children()
                            .filter_map(|c| c.value().as_element())
                            .find(|c| c.name() == "code")
                            .and_then(code_language)
                    });
                    let id = self.id();
                    out.push(Block::Code {
                        style: Default::default(),
                        id,
                        text,
                        lang,
                    });
                }
            }
            "figure" => {
                self.flush(out);
                let caption = node
                    .children()
                    .find(|c| {
                        c.value()
                            .as_element()
                            .is_some_and(|e| e.name() == "figcaption")
                    })
                    .map(|c| collapse(&text_of(c)).trim().to_string())
                    .filter(|c| !c.is_empty());
                let saved = std::mem::replace(&mut self.caption, caption);
                let blocks = self.container(node, depth);
                self.caption = saved;
                out.extend(blocks);
            }
            "q" => {
                self.push_text("\u{201C}");
                self.children(node, out, depth);
                self.push_text("\u{201D}");
            }
            _ if BLOCKS.contains(&name) => {
                self.flush(out);
                let mut blocks = self.container(node, depth);
                let style = self.style(el);
                for b in &mut blocks {
                    set_block_style(b, &style);
                }
                out.extend(blocks);
            }
            _ => self.children(node, out, depth),
        }
    }

    fn image(&mut self, el: &scraper::node::Element, out: &mut Vec<Block>) {
        // Pages that load pictures lazily keep the address in data-src.
        let src = match (el.attr("src"), el.attr("data-src")) {
            (Some(s), Some(lazy)) if s.trim().is_empty() || is_placeholder(s) => lazy,
            (Some(s), _) => s,
            (None, Some(lazy)) => lazy,
            (None, None) => "",
        }
        .trim();
        let mut alt = collapse(el.attr("alt").unwrap_or_default())
            .trim()
            .to_string();
        if alt.is_empty() {
            alt = self
                .caption
                .clone()
                .or_else(|| el.attr("title").map(|t| collapse(t).trim().to_string()))
                .unwrap_or_default();
        }
        if src.is_empty() && alt.is_empty() {
            return;
        }
        // Icons and spacers.
        let tiny = |a: &str| el.attr(a).and_then(css_pixels).is_some_and(|px| px <= 16.0);
        if tiny("width") || tiny("height") {
            return;
        }
        self.flush(out);
        let width = el
            .attr("width")
            .and_then(css_pixels)
            .or_else(|| {
                el.attr("style").and_then(|s| {
                    s.split(';').find_map(|d| {
                        let (p, v) = d.split_once(':')?;
                        (p.trim().eq_ignore_ascii_case("width")).then(|| css_pixels(v))?
                    })
                })
            })
            // 1 px is 3/4 pt, so 75 tu.
            .map(|px| (px * 75.0).round() as i32)
            .filter(|w| *w > 0);
        let id = self.id();
        if !src.is_empty() {
            self.images.push((id.clone(), local_address(src)));
        }
        out.push(Block::Image {
            place: Default::default(),
            caption: Vec::new(),
            style: Default::default(),
            id,
            image: 0,
            alt,
            width,
        });
    }

    fn list_items(&mut self, node: NodeRef<Node>, depth: usize) -> Vec<Vec<Block>> {
        let mut items: Vec<Vec<Block>> = Vec::new();
        let mut stray = Vec::new();
        for child in node.children() {
            let is_item = child
                .value()
                .as_element()
                .is_some_and(|e| e.name() == "li" && !hidden(e));
            if is_item {
                if !stray.is_empty() {
                    items.push(std::mem::take(&mut stray));
                }
                let blocks = self.container(child, depth + 1);
                if !blocks.is_empty() {
                    items.push(blocks);
                }
            } else {
                // Content outside <li> (such as a nested list written
                // directly in the list) joins the previous item.
                let saved = std::mem::take(&mut self.spans);
                let mut blocks = Vec::new();
                self.node(child, &mut blocks, depth + 1);
                self.flush(&mut blocks);
                self.spans = saved;
                match items.last_mut() {
                    Some(last) if stray.is_empty() => last.extend(blocks),
                    _ => stray.extend(blocks),
                }
            }
        }
        if !stray.is_empty() {
            items.push(stray);
        }
        items
    }

    fn table(&mut self, node: NodeRef<Node>, out: &mut Vec<Block>, depth: usize) {
        let mut head = Vec::new();
        let mut body = Vec::new();
        let mut foot = Vec::new();
        let mut caption = None;
        for child in node.children() {
            let Some(e) = child.value().as_element() else {
                continue;
            };
            if hidden(e) {
                continue;
            }
            match e.name() {
                "caption" => caption = Some(child),
                "thead" => head.extend(rows_of(child)),
                "tfoot" => foot.extend(rows_of(child)),
                "tbody" => body.extend(rows_of(child)),
                "tr" => body.push(child),
                _ => {}
            }
        }
        if let Some(c) = caption {
            let blocks = self.container(c, depth);
            out.extend(blocks);
        }
        self.in_cell += 1;
        let header_rows = head.len();
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        for tr in head.into_iter().chain(body).chain(foot) {
            let row_style = tr
                .value()
                .as_element()
                .map(|e| self.style(e))
                .unwrap_or_default();
            let mut row: Vec<Cell> = Vec::new();
            let mut width = 0;
            for cell in tr.children() {
                let Some(e) = cell.value().as_element() else {
                    continue;
                };
                if !matches!(e.name(), "td" | "th") || hidden(e) {
                    continue;
                }
                let span = |a: &str| {
                    e.attr(a)
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(1)
                        .clamp(1, MAX_SPAN)
                };
                let (cols, down) = (span("colspan"), span("rowspan"));
                let saved = std::mem::take(&mut self.marks);
                if e.name() == "th" {
                    self.marks.push(Mark::Simple(SimpleMark::Bold));
                }
                let mut blocks = self.container(cell, depth + 2);
                self.marks = saved;
                let mut style = row_style;
                style.merge(&self.style(e));
                for b in &mut blocks {
                    set_block_style(
                        b,
                        &Style {
                            background: None,
                            ..style
                        },
                    );
                }
                let mut c = Cell::new(blocks);
                c.colspan = cols as u32;
                c.rowspan = down as u32;
                c.background = style.background.filter(|&b| b != 0xFFFFFF).map(hex);
                c.valign = style.valign;
                row.push(c);
                width += cols;
                if width >= MAX_SPAN {
                    break;
                }
            }
            if !row.is_empty() {
                rows.push(row);
            }
        }
        self.in_cell -= 1;
        let header_rows = rows.len().min(header_rows);
        let empty = |r: &Vec<Cell>| r.iter().all(|c| c.blocks.is_empty());
        let header_rows = header_rows - rows[..header_rows].iter().filter(|r| empty(r)).count();
        rows.retain(|r| !empty(r));
        if rows.is_empty() {
            return;
        }
        let cells = |rows: Vec<Vec<Cell>>| rows.into_iter().flatten().flat_map(|c| c.blocks);
        if self.in_cell > 0 {
            // A table inside a table cell: its cells, one after another.
            out.extend(cells(rows));
            return;
        }
        // A table of one column reads better as its paragraphs.
        if rows.iter().all(|r| r.len() == 1 && r[0].colspan == 1) {
            out.extend(cells(rows));
            return;
        }
        let id = self.id();
        out.push(Block::Table {
            border: None,
            header_rows: header_rows as u32,
            style: Default::default(),
            widths: None,
            id,
            rows,
        });
    }

    /// The text of a `<pre>`, with `<br>` as line breaks.
    fn pre_text(&self, node: NodeRef<Node>) -> String {
        let mut text = String::new();
        for n in node.descendants() {
            match n.value() {
                Node::Text(t) => {
                    let inside_skipped = n.ancestors().any(|a| {
                        a.value()
                            .as_element()
                            .is_some_and(|e| SKIPPED.contains(&e.name()))
                    });
                    if !inside_skipped {
                        text.push_str(t);
                    }
                }
                Node::Element(e) if e.name() == "br" => text.push('\n'),
                _ => {}
            }
        }
        text
    }
}

/// Keeps only the innermost color, highlight, size and font of nested
/// elements: the last of each in `marks`.
fn effective(marks: &[Mark]) -> Vec<Mark> {
    let kind = |m: &Mark| match m {
        Mark::Color { .. } => 1,
        Mark::Highlight { .. } => 2,
        Mark::Size { .. } => 3,
        Mark::Font { .. } => 4,
        _ => 0,
    };
    let mut out: Vec<Mark> = Vec::with_capacity(marks.len());
    for m in marks {
        let k = kind(m);
        if k > 0 {
            out.retain(|o| kind(o) != k);
        }
        out.push(m.clone());
    }
    out
}

/// What an element's style says about the paragraphs and headings it
/// made: alignment and background. Inner elements' settings win.
fn set_block_style(block: &mut Block, style: &Style) {
    let rtl = block
        .own_text()
        .and_then(|t| {
            t.chars().find_map(|c| {
                if matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}') {
                    Some(true)
                } else if c.is_alphabetic() {
                    Some(false)
                } else {
                    None
                }
            })
        })
        .unwrap_or(false);
    if let Block::Paragraph { style: s, .. } | Block::Heading { style: s, .. } = block {
        if s.align.is_none() {
            s.align = style.align.map(|a| a.logical(rtl));
        }
        if s.background.is_none() {
            s.background = style.background.filter(|&c| c != 0xFFFFFF).map(hex);
        }
    }
}

fn rows_of(node: NodeRef<Node>) -> Vec<NodeRef<Node>> {
    node.children()
        .filter(|c| {
            c.value()
                .as_element()
                .is_some_and(|e| e.name() == "tr" && !hidden(e))
        })
        .collect()
}

/// `language-rust` or `lang-rust` in an element's classes.
fn code_language(el: &scraper::node::Element) -> Option<String> {
    el.classes().find_map(|c| {
        c.strip_prefix("language-")
            .or_else(|| c.strip_prefix("lang-"))
            .filter(|l| !l.is_empty())
            .map(str::to_string)
    })
}

/// A CSS length in px (`300`, `300px`); other units are ignored.
fn css_pixels(value: &str) -> Option<f64> {
    let v = value.trim();
    let v = v.strip_suffix("px").unwrap_or(v).trim();
    v.parse::<f64>()
        .ok()
        .filter(|p| p.is_finite() && *p > 0.0 && *p < 100_000.0)
}

/// A tiny placeholder shown until a lazily loaded picture arrives.
fn is_placeholder(src: &str) -> bool {
    src.starts_with("data:image/gif") || src.starts_with("data:image/svg")
}

/// Links kept: web, mail and phone addresses. Google Docs wraps links in a
/// redirect, which is undone.
fn link_target(href: &str) -> Option<String> {
    let href = href.trim();
    if let Some(rest) = href
        .strip_prefix("https://www.google.com/url?q=")
        .or_else(|| href.strip_prefix("http://www.google.com/url?q="))
    {
        let target = percent_decode(rest.split('&').next().unwrap_or_default());
        return link_target(&target);
    }
    let lower = href.to_ascii_lowercase();
    ["http://", "https://", "mailto:", "tel:"]
        .iter()
        .any(|p| lower.starts_with(p))
        .then(|| href.to_string())
}

/// A relative address becomes a path: percent-decoded, without query or
/// fragment. Others are given as they are.
fn local_address(src: &str) -> String {
    if src.starts_with("data:") || src.contains("://") {
        return src.to_string();
    }
    let path = src.split(['?', '#']).next().unwrap_or_default();
    percent_decode(path)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The bytes of a `data:` address.
fn data_url(src: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let rest = src.strip_prefix("data:")?;
    let (head, payload) = rest.split_once(',')?;
    if head.to_ascii_lowercase().ends_with(";base64") {
        let clean: String = payload
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        base64::engine::general_purpose::STANDARD
            .decode(clean.trim_end_matches('='))
            .or_else(|_| {
                base64::engine::general_purpose::STANDARD_NO_PAD.decode(clean.trim_end_matches('='))
            })
            .ok()
    } else {
        Some(percent_decode(payload).into_bytes())
    }
}

/// Merges neighbouring spans with the same marks and trims the paragraph.
fn tidy(spans: Vec<Span>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for s in spans {
        match out.last_mut() {
            Some(last) if last.marks == s.marks => last.text.push_str(&s.text),
            _ => out.push(s),
        }
    }
    if out.iter().all(|s| s.text.trim().is_empty()) {
        return Vec::new();
    }
    while out.first().is_some_and(|s| s.text.trim().is_empty()) {
        out.remove(0);
    }
    while out.last().is_some_and(|s| s.text.trim().is_empty()) {
        out.pop();
    }
    if let Some(first) = out.first_mut() {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = out.last_mut() {
        last.text = last.text.trim_end().to_string();
    }
    out
}

const WINDOWS_1256: [char; 128] = [
    '\u{20AC}', '\u{067E}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0679}', '\u{2039}', '\u{0152}', '\u{0686}', '\u{0698}', '\u{0688}',
    '\u{06AF}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{06A9}', '\u{2122}', '\u{0691}', '\u{203A}', '\u{0153}', '\u{200C}', '\u{200D}', '\u{06BA}',
    '\u{00A0}', '\u{060C}', '\u{00A2}', '\u{00A3}', '\u{00A4}', '\u{00A5}', '\u{00A6}', '\u{00A7}',
    '\u{00A8}', '\u{00A9}', '\u{06BE}', '\u{00AB}', '\u{00AC}', '\u{00AD}', '\u{00AE}', '\u{00AF}',
    '\u{00B0}', '\u{00B1}', '\u{00B2}', '\u{00B3}', '\u{00B4}', '\u{00B5}', '\u{00B6}', '\u{00B7}',
    '\u{00B8}', '\u{00B9}', '\u{061B}', '\u{00BB}', '\u{00BC}', '\u{00BD}', '\u{00BE}', '\u{061F}',
    '\u{06C1}', '\u{0621}', '\u{0622}', '\u{0623}', '\u{0624}', '\u{0625}', '\u{0626}', '\u{0627}',
    '\u{0628}', '\u{0629}', '\u{062A}', '\u{062B}', '\u{062C}', '\u{062D}', '\u{062E}', '\u{062F}',
    '\u{0630}', '\u{0631}', '\u{0632}', '\u{0633}', '\u{0634}', '\u{0635}', '\u{0636}', '\u{00D7}',
    '\u{0637}', '\u{0638}', '\u{0639}', '\u{063A}', '\u{0640}', '\u{0641}', '\u{0642}', '\u{0643}',
    '\u{00E0}', '\u{0644}', '\u{00E2}', '\u{0645}', '\u{0646}', '\u{0647}', '\u{0648}', '\u{00E7}',
    '\u{00E8}', '\u{00E9}', '\u{00EA}', '\u{00EB}', '\u{0649}', '\u{064A}', '\u{00EE}', '\u{00EF}',
    '\u{064B}', '\u{064C}', '\u{064D}', '\u{064E}', '\u{00F4}', '\u{064F}', '\u{0650}', '\u{00F7}',
    '\u{0651}', '\u{00F9}', '\u{0652}', '\u{00FB}', '\u{00FC}', '\u{200E}', '\u{200F}', '\u{06D2}',
];

/// Windows-1252 bytes 0x80-0x9F; the rest of its upper half is Latin-1.
/// Unassigned bytes map to the C1 controls, as browsers do.
const WINDOWS_1252_C1: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_encodings() {
        // "مرحبا" in Windows-1256, declared and not.
        let bytes = [0xE3, 0xD1, 0xCD, 0xC8, 0xC7];
        assert_eq!(decode(&bytes), "مرحبا");
        let mut declared = b"<meta charset=windows-1256><p>".to_vec();
        declared.extend(bytes);
        assert!(decode(&declared).ends_with("<p>مرحبا"));
        // ISO-8859-6.
        let mut iso =
            b"<meta http-equiv=content-type content='text/html; charset=ISO-8859-6'>".to_vec();
        iso.extend([0xE5, 0xD1, 0xCD, 0xC8, 0xC7]);
        assert!(decode(&iso).ends_with("مرحبا"));
        // Windows-1252 text.
        assert_eq!(decode(b"caf\xE9 \x93x\x94"), "café \u{201C}x\u{201D}");
        // UTF-16 with a byte order mark.
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("<p>سلام".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode(&utf16), "<p>سلام");
    }

    #[test]
    fn class_rules_and_inline_styles() {
        let mut classes = HashMap::new();
        parse_style_sheet(
            "/* x */ .c1{font-weight:700} p.c2{font-style:italic;color:red} .c3 .c4{font-weight:bold} @media print{.c5{display:none}}",
            &mut classes,
        );
        assert!(classes["c1"].marks[0]);
        assert!(classes["c2"].marks[1]);
        assert!(!classes.contains_key("c4"));
        assert!(classes["c5"].hidden);
        let s = Style::parse("text-decoration: underline line-through; vertical-align: super");
        assert_eq!(s.marks, [false, false, true, true, false, true, false]);
    }

    #[test]
    fn addresses() {
        assert_eq!(local_address("my%20pic.png?v=2"), "my pic.png");
        assert_eq!(local_address("https://x.org/a.png"), "https://x.org/a.png");
        assert_eq!(
            link_target("https://www.google.com/url?q=https://iegy.net/a%3Fb&sa=D"),
            Some("https://iegy.net/a?b".to_string())
        );
        assert_eq!(link_target("javascript:alert(1)"), None);
        assert_eq!(link_target("#top"), None);
        assert_eq!(data_url("data:text/plain,a%20b"), Some(b"a b".to_vec()));
        assert_eq!(data_url("data:image/png;base64,AAEC"), Some(vec![0, 1, 2]));
        assert_eq!(percent_decode("100%"), "100%");
    }
}
