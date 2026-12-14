// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Word documents (`.docx`, Office Open XML) to TMO.
//!
//! What comes across: headings (from the built-in heading and title styles
//! or an outline level), paragraphs, bold, italic, underline, strikethrough,
//! superscript, subscript, monospace runs as code, links, bulleted and
//! numbered lists with nesting, tables (merged cells become empty cells),
//! quotes, page breaks, text boxes, footnotes (shown at the foot of their
//! page) and endnotes (numbered and gathered at the end), the title, authors, subject, keywords and dates.
//! Images become placeholders with their alt text, like Markdown images.
//! Deleted tracked changes are left out and inserted ones are kept. The
//! direction and language come from the document.
//!
//! Untrusted input is fine: parts are size-limited, XML with a DTD is
//! refused, and nesting is bounded.

use std::collections::HashMap;
use std::fmt;
use std::io::{Cursor, Read};

use roxmltree::Node;
use tmo_core::model::{
    Align, Block, BlockStyle, Content, Direction, Mark, Metadata, SimpleMark, Span,
};

use crate::{Defaults, DocOptions};

/// The largest part read, after decompression.
const MAX_PART: u64 = 64 << 20;
/// How deep tables and text boxes may nest.
const MAX_DEPTH: u32 = 32;

/// Why a file could not be read as a Word document.
#[derive(Debug)]
pub enum DocxError {
    /// An old binary `.doc`, or a password-protected `.docx` (both are OLE
    /// compound files).
    Legacy,
    /// Not a ZIP package, or a damaged one.
    NotZip(String),
    /// A required part is missing.
    Missing(String),
    /// A part is larger than the limit.
    TooLarge(String),
    /// A part is not well-formed XML (or has a DTD).
    Xml(String, String),
}

impl fmt::Display for DocxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DocxError::Legacy => f.write_str(
                "this is an old .doc file or a password-protected Word file; \
                 open it in Word and save it as an unprotected .docx",
            ),
            DocxError::NotZip(e) => write!(f, "not a .docx file: {e}"),
            DocxError::Missing(p) => write!(f, "not a Word document: `{p}` is missing"),
            DocxError::TooLarge(p) => write!(f, "`{p}` is too large"),
            DocxError::Xml(p, e) => write!(f, "`{p}` is not valid XML: {e}"),
        }
    }
}

impl std::error::Error for DocxError {}

type Result<T> = std::result::Result<T, DocxError>;

/// Converts a Word document to a TMO content tree.
pub fn to_content(bytes: &[u8]) -> Result<Content> {
    Ok(read(bytes, false)?.0)
}

/// Converts a Word document to a reflow-only TMO document. Options left
/// empty are taken from the document: direction, language, title, authors.
/// Typeset it with `tmo_layout::typeset` for fixed pages.
pub fn to_document(bytes: &[u8], opts: &DocOptions) -> Result<tmo_core::Document> {
    let (content, defaults, images) = read(bytes, true)?;
    let mut doc = crate::document(content, opts, defaults);
    doc.images = images;
    Ok(doc)
}

/// True if the bytes look like a Word file: a ZIP package (as every
/// `.docx` is), or an OLE compound file (an old `.doc` or a
/// password-protected `.docx`, which [`to_content`] explains it cannot
/// read).
pub fn sniff(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(&OLE)
}

const OLE: [u8; 4] = [0xD0, 0xCF, 0x11, 0xE0];

// ---------------------------------------------------------------------------
// The package

struct Package<'b> {
    zip: zip::ZipArchive<Cursor<&'b [u8]>>,
}

impl<'b> Package<'b> {
    fn open(bytes: &'b [u8]) -> Result<Self> {
        if bytes.starts_with(&OLE) {
            return Err(DocxError::Legacy);
        }
        let zip = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| DocxError::NotZip(e.to_string()))?;
        Ok(Package { zip })
    }

    /// A part as text, or `None` if the package does not have it.
    fn part(&mut self, name: &str) -> Result<Option<String>> {
        let Some(raw) = self.part_bytes(name)? else {
            return Ok(None);
        };
        let text = match raw.strip_prefix(b"\xEF\xBB\xBF") {
            Some(rest) => String::from_utf8_lossy(rest).into_owned(),
            None => String::from_utf8_lossy(&raw).into_owned(),
        };
        Ok(Some(text))
    }

    /// A part's bytes, or `None` if the package does not have it.
    fn part_bytes(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        let name = name.trim_start_matches('/');
        let mut file = match self.zip.by_name(name) {
            Ok(f) => f,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(e) => return Err(DocxError::NotZip(e.to_string())),
        };
        let mut raw = Vec::new();
        (&mut file)
            .take(MAX_PART + 1)
            .read_to_end(&mut raw)
            .map_err(|e| DocxError::NotZip(format!("{name}: {e}")))?;
        if raw.len() as u64 > MAX_PART {
            return Err(DocxError::TooLarge(name.to_string()));
        }
        Ok(Some(raw))
    }
}

fn parse<'t>(name: &str, text: &'t str) -> Result<roxmltree::Document<'t>> {
    roxmltree::Document::parse(text).map_err(|e| DocxError::Xml(name.to_string(), e.to_string()))
}

/// A relationship target.
struct Rel {
    kind: String,
    target: String,
    external: bool,
}

/// Reads the relationships of `part` (`word/document.xml` →
/// `word/_rels/document.xml.rels`), with internal targets resolved to part
/// names.
fn rels(pkg: &mut Package, part: &str) -> Result<HashMap<String, Rel>> {
    let (dir, file) = match part.rfind('/') {
        Some(i) => (&part[..i], &part[i + 1..]),
        None => ("", part),
    };
    let name = if dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{dir}/_rels/{file}.rels")
    };
    let mut map = HashMap::new();
    let Some(text) = pkg.part(&name)? else {
        return Ok(map);
    };
    let xml = parse(&name, &text)?;
    for r in xml
        .root_element()
        .children()
        .filter(|n| is(n, "Relationship"))
    {
        let (Some(id), Some(target)) = (r.attribute("Id"), r.attribute("Target")) else {
            continue;
        };
        let external = r.attribute("TargetMode") == Some("External");
        let target = if external {
            target.to_string()
        } else {
            resolve(dir, target)
        };
        let kind = r.attribute("Type").unwrap_or("").to_string();
        map.insert(
            id.to_string(),
            Rel {
                kind,
                target,
                external,
            },
        );
    }
    Ok(map)
}

/// Resolves a relative part reference against a directory.
fn resolve(dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        dir.split('/').filter(|p| !p.is_empty()).collect()
    };
    for p in target.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn rel_of_kind<'r>(rels: &'r HashMap<String, Rel>, suffix: &str) -> Option<&'r Rel> {
    rels.values()
        .find(|r| r.kind.ends_with(suffix) && !r.external)
}

// ---------------------------------------------------------------------------
// XML helpers. Word's namespace differs between transitional and strict
// documents, so elements and attributes are matched by local name.

fn is(n: &Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| is(c, name))
}

fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

fn val<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    attr(n, "val")
}

/// A child's `w:val`, e.g. `w:pStyle w:val="Heading1"`.
fn child_val<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(n, name).and_then(val)
}

/// An on/off property: `<w:b/>` is on, `<w:b w:val="0"/>` is off.
fn toggle(n: Option<Node>) -> Option<bool> {
    n.map(|n| !matches!(val(n), Some("0" | "false" | "off" | "none")))
}

// ---------------------------------------------------------------------------
// Styles and numbering

#[derive(Clone, Copy, Debug, PartialEq)]
enum ParaKind {
    Normal,
    Heading(u8),
    Quote,
    Code,
}

#[derive(Default, Clone, Copy, Debug)]
struct RunFmt {
    bold: Option<bool>,
    bold_cs: Option<bool>,
    italic: Option<bool>,
    italic_cs: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    vert: Option<SimpleMark>,
    mono: Option<bool>,
    /// 0xRRGGBB.
    color: Option<u32>,
    highlight: Option<u32>,
    /// Half-points.
    size: Option<u16>,
    size_cs: Option<u16>,
}

/// A color attribute: six hex digits, or `auto` (none).
fn hex_color(v: Option<&str>) -> Option<u32> {
    let v = v?;
    if v.len() != 6 {
        return None;
    }
    u32::from_str_radix(v, 16).ok()
}

fn highlight_color(name: &str) -> Option<u32> {
    Some(match name {
        "yellow" => 0xFFFF00,
        "green" => 0x00FF00,
        "cyan" => 0x00FFFF,
        "magenta" => 0xFF00FF,
        "blue" => 0x0000FF,
        "red" => 0xFF0000,
        "darkBlue" => 0x000080,
        "darkCyan" => 0x008080,
        "darkGreen" => 0x008000,
        "darkMagenta" => 0x800080,
        "darkRed" => 0x800000,
        "darkYellow" => 0x808000,
        "darkGray" => 0x808080,
        "lightGray" => 0xC0C0C0,
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        _ => return None,
    })
}

fn css(c: u32) -> String {
    format!("#{c:06X}")
}

impl RunFmt {
    fn read(rpr: Node) -> RunFmt {
        let vert = child_val(rpr, "vertAlign").and_then(|v| match v {
            "superscript" => Some(SimpleMark::Sup),
            "subscript" => Some(SimpleMark::Sub),
            _ => None,
        });
        let mono = child(rpr, "rFonts").and_then(|f| {
            let face = attr(f, "ascii").or_else(|| attr(f, "hAnsi"))?;
            Some(is_monospace(face))
        });
        let strike = match (toggle(child(rpr, "strike")), toggle(child(rpr, "dstrike"))) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(false) || b.unwrap_or(false)),
        };
        RunFmt {
            bold: toggle(child(rpr, "b")),
            bold_cs: toggle(child(rpr, "bCs")),
            italic: toggle(child(rpr, "i")),
            italic_cs: toggle(child(rpr, "iCs")),
            underline: toggle(child(rpr, "u")),
            strike,
            vert,
            mono,
            color: child(rpr, "color").and_then(|c| hex_color(val(c))),
            highlight: child_val(rpr, "highlight")
                .and_then(highlight_color)
                .or_else(|| child(rpr, "shd").and_then(|s| hex_color(attr(s, "fill")))),
            size: child_val(rpr, "sz").and_then(|v| v.parse().ok()),
            size_cs: child_val(rpr, "szCs").and_then(|v| v.parse().ok()),
        }
    }

    /// Font size in half-points for `text`, if set.
    fn size_for(&self, text: &str) -> Option<u16> {
        if text.chars().any(is_rtl_char) {
            self.size_cs.or(self.size)
        } else {
            self.size
        }
    }

    /// `self` with every property `over` sets replaced.
    fn overlay(self, over: RunFmt) -> RunFmt {
        RunFmt {
            bold: over.bold.or(self.bold),
            bold_cs: over.bold_cs.or(self.bold_cs),
            italic: over.italic.or(self.italic),
            italic_cs: over.italic_cs.or(self.italic_cs),
            underline: over.underline.or(self.underline),
            strike: over.strike.or(self.strike),
            vert: over.vert.or(self.vert),
            mono: over.mono.or(self.mono),
            color: over.color.or(self.color),
            highlight: over.highlight.or(self.highlight),
            size: over.size.or(self.size),
            size_cs: over.size_cs.or(self.size_cs),
        }
    }

    /// The marks for `text`. Word keeps separate bold and italic switches
    /// for complex scripts (Arabic, Hebrew): those apply to RTL text.
    fn marks(&self, text: &str, para: &ParaLook) -> Vec<Mark> {
        let complex = text.chars().any(is_rtl_char);
        let pick = |plain: Option<bool>, cs: Option<bool>| {
            if complex {
                cs.or(plain).unwrap_or(false)
            } else {
                plain.unwrap_or(false)
            }
        };
        let mut marks = Vec::new();
        let mut add = |m| marks.push(Mark::Simple(m));
        if pick(self.bold, self.bold_cs) {
            add(SimpleMark::Bold);
        }
        if pick(self.italic, self.italic_cs) {
            add(SimpleMark::Italic);
        }
        if self.underline == Some(true) {
            add(SimpleMark::Underline);
        }
        if self.strike == Some(true) {
            add(SimpleMark::Strike);
        }
        if self.mono == Some(true) {
            add(SimpleMark::Code);
        }
        if let Some(v) = self.vert {
            add(v);
        }
        if let Some(c) = self.color.filter(|&c| Some(c) != para.color) {
            marks.push(Mark::Color { color: css(c) });
        }
        if let Some(h) = self.highlight {
            marks.push(Mark::Highlight { highlight: css(h) });
        }
        if let Some(size) = self
            .size_for(text)
            .filter(|&s| s != para.size_for(text) && s > 0)
        {
            marks.push(Mark::Size {
                size: i32::from(size) * 50,
            });
        }
        marks
    }
}

/// The color and size a paragraph is set in; runs that differ get marks.
#[derive(Clone, Copy, Debug, Default)]
struct ParaLook {
    color: Option<u32>,
    /// Half-points, for Latin and for complex scripts.
    size: u16,
    size_cs: u16,
}

impl ParaLook {
    fn size_for(&self, text: &str) -> u16 {
        if text.chars().any(is_rtl_char) {
            self.size_cs
        } else {
            self.size
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Jc {
    Left,
    Right,
    Center,
    Both,
    Start,
    End,
}

/// Paragraph properties that become a block style. Lengths in twips.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ParaFmt {
    jc: Option<Jc>,
    before: Option<i32>,
    after: Option<i32>,
    /// Percent, for `auto` line spacing.
    line: Option<u32>,
    /// Logical start/end, or physical left/right (`.1` = physical).
    ind_start: Option<(i32, bool)>,
    ind_end: Option<(i32, bool)>,
    /// First-line indent; negative when hanging.
    first: Option<i32>,
    shd: Option<u32>,
    bidi: Option<bool>,
}

impl ParaFmt {
    fn read(ppr: Node) -> ParaFmt {
        let num = |n: Node, a: &str| attr(n, a).and_then(|v| v.parse::<i32>().ok());
        let spacing = child(ppr, "spacing");
        let ind = child(ppr, "ind");
        let line = spacing.and_then(|sp| {
            let rule = attr(sp, "lineRule").unwrap_or("auto");
            let line = num(sp, "line")?;
            (rule == "auto" && line > 0).then_some((line * 100 / 240) as u32)
        });
        let side = |logical: &str, physical: &str| {
            let ind = ind?;
            num(ind, logical)
                .map(|v| (v, false))
                .or_else(|| num(ind, physical).map(|v| (v, true)))
        };
        let first = ind.and_then(|i| {
            num(i, "hanging")
                .map(|h| -h)
                .or_else(|| num(i, "firstLine"))
        });
        ParaFmt {
            jc: child_val(ppr, "jc").and_then(|v| match v {
                "left" => Some(Jc::Left),
                "right" => Some(Jc::Right),
                "center" => Some(Jc::Center),
                "both" | "distribute" | "lowKashida" | "mediumKashida" | "highKashida" => {
                    Some(Jc::Both)
                }
                "start" => Some(Jc::Start),
                "end" => Some(Jc::End),
                _ => None,
            }),
            before: spacing.and_then(|sp| num(sp, "before")),
            after: spacing.and_then(|sp| num(sp, "after")),
            line,
            ind_start: side("start", "left"),
            ind_end: side("end", "right"),
            first,
            shd: child(ppr, "shd").and_then(|s| hex_color(attr(s, "fill"))),
            bidi: toggle(child(ppr, "bidi")),
        }
    }

    fn overlay(self, over: ParaFmt) -> ParaFmt {
        ParaFmt {
            jc: over.jc.or(self.jc),
            before: over.before.or(self.before),
            after: over.after.or(self.after),
            line: over.line.or(self.line),
            ind_start: over.ind_start.or(self.ind_start),
            ind_end: over.ind_end.or(self.ind_end),
            first: over.first.or(self.first),
            shd: over.shd.or(self.shd),
            bidi: over.bidi.or(self.bidi),
        }
    }

    /// The block style for a paragraph set with `self`, in what differs
    /// from `normal`. `rtl` is the direction the paragraph will be laid out
    /// in: physical left and right in Word are start or end depending on
    /// it.
    fn style(&self, normal: &ParaFmt, rtl: bool) -> BlockStyle {
        let bidi = self.bidi.unwrap_or(false);
        let differs = |a: Option<i32>, b: Option<i32>| (a != b).then(|| a.unwrap_or(0));
        // Word swaps left and right in bidi paragraphs; elsewhere they are
        // where they look.
        let physical_start = |left: bool| if bidi { left } else { left != rtl };
        let mut style = BlockStyle::default();
        if self.jc != normal.jc {
            style.align = self.jc.map(|jc| match jc {
                Jc::Start => Align::Start,
                Jc::End => Align::End,
                Jc::Center => Align::Center,
                Jc::Both => Align::Justify,
                Jc::Left if physical_start(true) => Align::Start,
                Jc::Right if physical_start(false) => Align::Start,
                Jc::Left | Jc::Right => Align::End,
            });
        }
        if bidi && !rtl {
            style.dir = Some(Direction::Rtl);
        }
        style.space_before = differs(self.before, normal.before).map(|v| v.max(0) * 5);
        style.space_after = differs(self.after, normal.after).map(|v| v.max(0) * 5);
        if self.line != normal.line {
            style.line_height = self.line.filter(|&l| l > 0);
        }
        let mut start = 0;
        let mut end = 0;
        for (side, logical_start) in [(self.ind_start, true), (self.ind_end, false)] {
            if let Some((v, physical)) = side {
                // A physical value: `ind_start` holds left, `ind_end` right.
                let is_start = if physical {
                    physical_start(logical_start)
                } else {
                    logical_start
                };
                if is_start {
                    start = v;
                } else {
                    end = v;
                }
            }
        }
        let (n_start, n_end) = (
            normal.ind_start.map_or(0, |v| v.0),
            normal.ind_end.map_or(0, |v| v.0),
        );
        if start != n_start {
            style.indent_start = Some(start.max(0) * 5);
        }
        if end != n_end {
            style.indent_end = Some(end.max(0) * 5);
        }
        if self.first != normal.first {
            style.first_line = self.first.map(|v| v * 5);
        }
        if self.shd != normal.shd {
            style.background = self.shd.map(css);
        }
        style
    }
}

fn is_monospace(face: &str) -> bool {
    let f = face.to_ascii_lowercase();
    [
        "courier",
        "consolas",
        "menlo",
        "monaco",
        "mono",
        "lucida console",
        "source code",
    ]
    .iter()
    .any(|m| f.contains(m))
}

fn look_of(run: &RunFmt) -> ParaLook {
    ParaLook {
        color: run.color,
        size: run.size.unwrap_or(0),
        size_cs: run.size_cs.or(run.size).unwrap_or(0),
    }
}

/// Direction of the first strong letter: `Some(true)` for Arabic or Hebrew.
fn first_strong_rtl(text: &str) -> Option<bool> {
    text.chars().find_map(|c| {
        if is_rtl_char(c) {
            Some(true)
        } else if c.is_alphabetic() {
            Some(false)
        } else {
            None
        }
    })
}

fn is_rtl_char(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}')
}

struct Style {
    name: String,
    based_on: Option<String>,
    outline: Option<u8>,
    num: Option<(String, Option<u8>)>,
    run: RunFmt,
    para: ParaFmt,
}

#[derive(Default)]
struct Styles {
    map: HashMap<String, Style>,
    lang: Option<String>,
    lang_bidi: Option<String>,
    /// Document defaults.
    run_default: RunFmt,
    para_default: ParaFmt,
    /// The default paragraph style.
    normal: Option<String>,
}

impl Styles {
    fn read(xml: Option<&roxmltree::Document>) -> Styles {
        let mut styles = Styles::default();
        let Some(xml) = xml else { return styles };
        let root = xml.root_element();
        let defaults = child(root, "docDefaults");
        if let Some(rpr) = defaults
            .and_then(|d| child(d, "rPrDefault"))
            .and_then(|d| child(d, "rPr"))
        {
            styles.run_default = RunFmt::read(rpr);
        }
        if let Some(ppr) = defaults
            .and_then(|d| child(d, "pPrDefault"))
            .and_then(|d| child(d, "pPr"))
        {
            styles.para_default = ParaFmt::read(ppr);
        }
        if let Some(lang) = child(root, "docDefaults")
            .and_then(|d| child(d, "rPrDefault"))
            .and_then(|d| child(d, "rPr"))
            .and_then(|r| child(r, "lang"))
        {
            styles.lang = val(lang).map(str::to_string);
            styles.lang_bidi = attr(lang, "bidi").map(str::to_string);
        }
        for s in root.children().filter(|n| is(n, "style")) {
            let Some(id) = attr(s, "styleId") else {
                continue;
            };
            let ppr = child(s, "pPr");
            if attr(s, "type") == Some("paragraph")
                && matches!(attr(s, "default"), Some("1" | "true" | "on"))
            {
                styles.normal = Some(id.to_string());
            }
            let num = ppr.and_then(|p| child(p, "numPr")).and_then(|n| {
                let id = child_val(n, "numId")?.to_string();
                Some((id, child_val(n, "ilvl").and_then(|l| l.parse().ok())))
            });
            styles.map.insert(
                id.to_string(),
                Style {
                    name: child_val(s, "name").unwrap_or("").to_ascii_lowercase(),
                    based_on: child_val(s, "basedOn").map(str::to_string),
                    outline: ppr
                        .and_then(|p| child_val(p, "outlineLvl"))
                        .and_then(|v| v.parse().ok()),
                    num,
                    run: child(s, "rPr").map(RunFmt::read).unwrap_or_default(),
                    para: ppr.map(ParaFmt::read).unwrap_or_default(),
                },
            );
        }
        styles
    }

    /// The style and the styles it is based on, nearest first.
    fn chain<'s>(&'s self, id: &str) -> Vec<&'s Style> {
        let mut out = Vec::new();
        let mut next = Some(id.to_string());
        while let Some(id) = next.take() {
            let Some(s) = self.map.get(&id) else { break };
            out.push(s);
            if out.len() >= 16 {
                break;
            }
            next = s.based_on.clone();
        }
        out
    }

    fn para_kind(&self, id: &str) -> ParaKind {
        for s in self.chain(id) {
            let name = s.name.as_str();
            if name == "title" {
                return ParaKind::Heading(1);
            }
            if let Some(n) = name.strip_prefix("heading ") {
                if let Ok(n) = n.trim().parse::<u8>() {
                    return ParaKind::Heading(n.clamp(1, 6));
                }
            }
            if let Some(level) = s.outline.filter(|l| *l < 9) {
                return ParaKind::Heading((level + 1).min(6));
            }
            if name.contains("quote") || name == "block text" {
                return ParaKind::Quote;
            }
            if name.contains("code") || name == "html preformatted" {
                return ParaKind::Code;
            }
        }
        ParaKind::Normal
    }

    fn numbering(&self, id: &str) -> Option<(String, Option<u8>)> {
        self.chain(id).iter().find_map(|s| s.num.clone())
    }

    /// A paragraph style's paragraph properties over the defaults.
    fn para(&self, id: Option<&str>) -> ParaFmt {
        let id = id.or(self.normal.as_deref()).unwrap_or("");
        self.chain(id)
            .iter()
            .rev()
            .fold(self.para_default, |acc, s| acc.overlay(s.para))
    }

    /// The color and size of a paragraph style's text over the defaults.
    fn para_run(&self, id: Option<&str>) -> RunFmt {
        let id = id.or(self.normal.as_deref()).unwrap_or("");
        let run = self.run(id);
        let base = self.run_default;
        RunFmt {
            color: run.color.or(base.color),
            size: run.size.or(base.size),
            size_cs: run.size_cs.or(base.size_cs),
            ..RunFmt::default()
        }
    }

    /// A character style's run formatting, base styles first.
    fn run(&self, id: &str) -> RunFmt {
        self.chain(id)
            .iter()
            .rev()
            .fold(RunFmt::default(), |acc, s| acc.overlay(s.run))
    }
}

#[derive(Default)]
struct Numbering {
    /// numId → abstractNumId.
    nums: HashMap<String, String>,
    /// (abstractNumId, level) → ordered?
    levels: HashMap<(String, u8), bool>,
    /// Levels whose format is "none": not shown as a list.
    hidden: Vec<(String, u8)>,
}

impl Numbering {
    fn read(xml: Option<&roxmltree::Document>) -> Numbering {
        let mut n = Numbering::default();
        let Some(xml) = xml else { return n };
        for e in xml.root_element().children() {
            if is(&e, "abstractNum") {
                let Some(abs) = attr(e, "abstractNumId") else {
                    continue;
                };
                for lvl in e.children().filter(|c| is(c, "lvl")) {
                    let Some(l) = attr(lvl, "ilvl").and_then(|l| l.parse().ok()) else {
                        continue;
                    };
                    let fmt = child_val(lvl, "numFmt").unwrap_or("decimal");
                    if fmt == "none" {
                        n.hidden.push((abs.to_string(), l));
                    }
                    n.levels.insert((abs.to_string(), l), fmt != "bullet");
                }
            } else if is(&e, "num") {
                if let (Some(id), Some(abs)) = (attr(e, "numId"), child_val(e, "abstractNumId")) {
                    n.nums.insert(id.to_string(), abs.to_string());
                }
            }
        }
        n
    }

    /// Whether the list is ordered, or `None` if this is not a visible list.
    fn ordered(&self, num_id: &str, level: u8) -> Option<bool> {
        if num_id == "0" {
            return None;
        }
        let abs = self.nums.get(num_id)?.clone();
        if self.hidden.contains(&(abs.clone(), level)) {
            return None;
        }
        Some(*self.levels.get(&(abs, level)).unwrap_or(&false))
    }
}

// ---------------------------------------------------------------------------
// Conversion

#[allow(clippy::large_enum_variant)]
enum Item {
    Block(Block),
    ListItem {
        level: u8,
        ordered: bool,
        blocks: Vec<Block>,
    },
}

/// Inline output of a paragraph: text, and blocks found inside it (page
/// breaks, images, text boxes) that split it.
#[allow(clippy::large_enum_variant)]
enum Piece {
    Spans(Vec<Span>),
    Block(Block),
}

struct Field {
    instr: String,
    in_result: bool,
    /// A mark pushed for the field's result (a link, a page number).
    link: bool,
}

/// The mark for a field's result: a link, or a page number or count.
fn field_mark(instr: &str) -> Option<Mark> {
    if let Some(link) = hyperlink_target(instr) {
        return Some(Mark::Link { link });
    }
    match instr
        .split_whitespace()
        .next()?
        .to_ascii_uppercase()
        .as_str()
    {
        "PAGE" => Some(Mark::Simple(SimpleMark::Page)),
        "NUMPAGES" | "SECTIONPAGES" => Some(Mark::Simple(SimpleMark::Pages)),
        _ => None,
    }
}

struct Conv<'a, 'i> {
    styles: Styles,
    numbering: Numbering,
    rels: HashMap<String, Rel>,
    notes_src: HashMap<String, Node<'a, 'i>>,
    endnotes_src: HashMap<String, Node<'a, 'i>>,
    /// Notes by number: whether it is a footnote, and its blocks.
    notes: Vec<(u32, bool, Vec<Block>)>,
    next_id: u32,
    depth: u32,
    pieces: Vec<Piece>,
    marks: Vec<Mark>,
    fields: Vec<Field>,
    bidi: (u32, u32),
    /// Image blocks and the package parts holding their pictures.
    media: Vec<(String, String)>,
    /// The paragraph being read: its style's text formatting, and the
    /// color and size its block is set in.
    para_run: RunFmt,
    para_look: ParaLook,
    /// What the default paragraph style looks like.
    normal_para: ParaFmt,
    normal_look: ParaLook,
}

type Images = std::collections::BTreeMap<u32, Vec<u8>>;

/// The content, what the document says about itself, and (with
/// `with_images`) the pictures, numbered from 1. Without them, image blocks
/// keep image 0 and show their alt text.
fn read(bytes: &[u8], with_images: bool) -> Result<(Content, Defaults, Images)> {
    let mut pkg = Package::open(bytes)?;
    let root_rels = rels(&mut pkg, "")?;
    let main = rel_of_kind(&root_rels, "/officeDocument")
        .map(|r| r.target.clone())
        .unwrap_or_else(|| "word/document.xml".to_string());
    let Some(doc_text) = pkg.part(&main)? else {
        return Err(DocxError::Missing(main));
    };
    let doc_rels = rels(&mut pkg, &main)?;

    let mut texts: HashMap<&str, Option<String>> = HashMap::new();
    for (key, kind) in [
        ("styles", "/styles"),
        ("numbering", "/numbering"),
        ("footnotes", "/footnotes"),
        ("endnotes", "/endnotes"),
    ] {
        let text = match rel_of_kind(&doc_rels, kind) {
            Some(r) => pkg.part(&r.target.clone())?,
            None => None,
        };
        texts.insert(key, text);
    }
    let core_name = rel_of_kind(&root_rels, "/core-properties")
        .map(|r| r.target.clone())
        .unwrap_or_else(|| "docProps/core.xml".to_string());
    let core_text = pkg.part(&core_name)?;

    let styles_xml = parse_opt("styles", &texts["styles"])?;
    let numbering_xml = parse_opt("numbering", &texts["numbering"])?;
    let footnotes_xml = parse_opt("footnotes", &texts["footnotes"])?;
    let endnotes_xml = parse_opt("endnotes", &texts["endnotes"])?;
    let doc = parse(&main, &doc_text)?;
    let styles = Styles::read(styles_xml.as_ref());
    // The page setup of the last section, with its header and footer.
    let sect = child(doc.root_element(), "body").and_then(|b| child(b, "sectPr"));
    let mut part_texts: Vec<(String, String)> = Vec::new();
    for kind in ["headerReference", "footerReference"] {
        let reference = sect.and_then(|sp| {
            let refs: Vec<Node> = sp.children().filter(|c| is(c, kind)).collect();
            refs.iter()
                .find(|r| attr(**r, "type") == Some("default"))
                .or(refs.first())
                .copied()
        });
        let target = reference
            .and_then(|r| attr(r, "id"))
            .and_then(|id| doc_rels.get(id))
            .map(|r| r.target.clone());
        if let Some(target) = target {
            if let Some(text) = pkg.part(&target)? {
                part_texts.push((target, text));
            }
        }
    }
    let mut parts = Vec::new();
    let mut part_rels = Vec::new();
    for (target, text) in &part_texts {
        part_rels.push(rels(&mut pkg, target)?);
        parts.push(parse(target, text)?);
    }
    let mut conv = Conv {
        numbering: Numbering::read(numbering_xml.as_ref()),
        rels: doc_rels,
        notes_src: notes_map(&footnotes_xml, "footnote"),
        endnotes_src: notes_map(&endnotes_xml, "endnote"),
        notes: Vec::new(),
        next_id: 0,
        depth: 0,
        pieces: Vec::new(),
        marks: Vec::new(),
        fields: Vec::new(),
        bidi: (0, 0),
        media: Vec::new(),
        para_run: RunFmt::default(),
        para_look: ParaLook::default(),
        normal_para: styles.para(None),
        normal_look: look_of(&styles.para_run(None)),
        styles,
    };
    let body = child(doc.root_element(), "body")
        .ok_or_else(|| DocxError::Missing(format!("{main}: w:body")))?;
    let mut blocks = conv.blocks(body);
    let mut header_footer: Vec<Vec<Block>> = Vec::new();
    for (part, rels) in parts.iter().zip(&mut part_rels) {
        std::mem::swap(&mut conv.rels, rels);
        header_footer.push(conv.blocks(part.root_element()));
        std::mem::swap(&mut conv.rels, rels);
    }
    // Notes may reference further notes; their numbers are already final.
    // Footnotes become footnote blocks, shown at the foot of their page;
    // endnotes are gathered at the end.
    for (n, foot, note) in std::mem::take(&mut conv.notes) {
        if foot {
            blocks.push(Block::Footnote {
                id: format!("fn{n}"),
                blocks: note,
                style: Default::default(),
            });
            continue;
        }
        let mut note = note;
        let marker = Span::with(n.to_string(), Mark::Simple(SimpleMark::Sup));
        match note.first_mut() {
            Some(Block::Paragraph { content, .. }) => {
                content.insert(0, Span::plain(" "));
                content.insert(0, marker);
            }
            _ => {
                let id = conv.id();
                note.insert(
                    0,
                    Block::Paragraph {
                        style: Default::default(),
                        id,
                        content: vec![marker],
                    },
                );
            }
        }
        blocks.extend(note);
    }
    let mut content = Content { page: None, blocks };
    let mut images = Images::new();
    if with_images {
        let media = std::mem::take(&mut conv.media);
        images = crate::attach_images(&mut content, media, |part| {
            pkg.part_bytes(part)
                .ok()
                .flatten()
                .filter(|d| crate::usable_image(d))
                .map(crate::Image::from)
        });
    }

    let (rtl, ltr) = conv.bidi;
    let dir = if rtl > ltr {
        Some(Direction::Rtl)
    } else {
        let (ar, latin) = letter_counts(&content);
        Some(if ar > latin {
            Direction::Rtl
        } else {
            Direction::Ltr
        })
    };
    if let Some(sect) = sect {
        let mut setup = page_setup(sect, dir == Some(Direction::Rtl));
        let mut hf = header_footer.into_iter();
        for (target, _) in &part_texts {
            let blocks = hf.next().unwrap_or_default();
            if target.contains("footer") {
                setup.footer = blocks;
            } else {
                setup.header = blocks;
            }
        }
        if setup != tmo_core::model::PageSetup::default() {
            content.page = Some(setup);
        }
    }
    let (meta, language) = match &core_text {
        Some(t) => core_properties(&parse(&core_name, t)?),
        None => (Metadata::default(), None),
    };
    let defaults = Defaults {
        dir,
        lang_rtl: language.clone().or_else(|| conv.styles.lang_bidi.clone()),
        lang_ltr: language.or_else(|| conv.styles.lang.clone()),
        meta,
    };
    Ok((content, defaults, images))
}

/// Page size, margins and columns of a section. Lengths in twips (5 tu).
fn page_setup(sect: Node, rtl: bool) -> tmo_core::model::PageSetup {
    use tmo_core::model::{Margins, PageSetup};
    let num = |n: Node, a: &str| attr(n, a).and_then(|v| v.parse::<i32>().ok());
    let size = child(sect, "pgSz");
    let width = size.and_then(|s| num(s, "w")).filter(|&w| w > 0);
    let height = size.and_then(|s| num(s, "h")).filter(|&h| h > 0);
    let margins = child(sect, "pgMar").map(|m| {
        let get = |a: &str| num(m, a).unwrap_or(1440).max(0) * 5;
        let (left, right) = (get("left"), get("right"));
        let bidi = toggle(child(sect, "bidi")).unwrap_or(rtl);
        let (start, end) = if bidi { (right, left) } else { (left, right) };
        Margins {
            top: get("top"),
            bottom: get("bottom"),
            start,
            end,
        }
    });
    let cols = child(sect, "cols");
    let columns = cols
        .and_then(|c| num(c, "num"))
        .filter(|&n| n > 1)
        .map(|n| n.min(16) as u32);
    PageSetup {
        width: width.map(|w| w * 5),
        height: height.map(|h| h * 5),
        margins,
        columns,
        column_gap: columns.and(cols.and_then(|c| num(c, "space")).map(|s| s.max(0) * 5)),
        first_number: child(sect, "pgNumType")
            .and_then(|p| num(p, "start"))
            .filter(|&n| n > 0)
            .map(|n| n as u32),
        ..PageSetup::default()
    }
}

fn parse_opt<'t>(name: &str, text: &'t Option<String>) -> Result<Option<roxmltree::Document<'t>>> {
    text.as_deref().map(|t| parse(name, t)).transpose()
}

/// Notes by id, without the separator pseudo-notes.
fn notes_map<'a, 'i>(
    xml: &'a Option<roxmltree::Document<'i>>,
    tag: &str,
) -> HashMap<String, Node<'a, 'i>> {
    let mut m = HashMap::new();
    if let Some(x) = xml {
        for n in x.root_element().children().filter(|n| is(n, tag)) {
            let special = matches!(attr(n, "type"), Some(t) if t != "normal");
            if let (Some(id), false) = (attr(n, "id"), special) {
                m.insert(id.to_string(), n);
            }
        }
    }
    m
}

fn letter_counts(content: &Content) -> (usize, usize) {
    content.plain_text().chars().fold((0, 0), |(ar, la), c| {
        if is_rtl_char(c) && c.is_alphabetic() {
            (ar + 1, la)
        } else if c.is_ascii_alphabetic() {
            (ar, la + 1)
        } else {
            (ar, la)
        }
    })
}

/// The metadata and language from `docProps/core.xml`.
fn core_properties(xml: &roxmltree::Document) -> (Metadata, Option<String>) {
    let mut meta = Metadata::default();
    let text = |name: &str| {
        xml.root_element()
            .children()
            .find(|n| is(n, name))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    };
    let split = |t: String, seps: &[char]| -> Vec<String> {
        t.split(seps)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    };
    meta.title = text("title");
    meta.authors = text("creator")
        .map(|t| split(t, &[';']))
        .unwrap_or_default();
    meta.subject = text("subject");
    meta.keywords = text("keywords")
        .map(|t| split(t, &[',', ';', '،']))
        .unwrap_or_default();
    meta.created = text("created");
    meta.modified = text("modified");
    (meta, text("language"))
}

impl<'a, 'i> Conv<'a, 'i> {
    fn id(&mut self) -> String {
        self.next_id += 1;
        format!("d{}", self.next_id)
    }

    /// Converts a container of block-level elements (body, cell, note, text
    /// box).
    fn blocks(&mut self, parent: Node<'a, 'i>) -> Vec<Block> {
        let mut items = Vec::new();
        if self.depth >= MAX_DEPTH {
            return Vec::new();
        }
        self.depth += 1;
        self.collect(parent, &mut items);
        self.depth -= 1;
        self.group(items)
    }

    fn collect(&mut self, parent: Node<'a, 'i>, items: &mut Vec<Item>) {
        for n in parent.children().filter(Node::is_element) {
            match n.tag_name().name() {
                "p" => self.paragraph(n, items),
                "tbl" => {
                    let table = self.table(n);
                    items.push(Item::Block(table));
                }
                "sdt" => {
                    if let Some(c) = child(n, "sdtContent") {
                        self.collect(c, items);
                    }
                }
                "customXml" | "ins" | "moveTo" | "smartTag" => self.collect(n, items),
                "AlternateContent" => {
                    if let Some(c) = choice(n) {
                        self.collect(c, items);
                    }
                }
                _ => {}
            }
        }
    }

    fn paragraph(&mut self, p: Node<'a, 'i>, items: &mut Vec<Item>) {
        let ppr = child(p, "pPr");
        let style = ppr.and_then(|p| child_val(p, "pStyle"));
        let mut kind = style.map_or(ParaKind::Normal, |s| self.styles.para_kind(s));
        if let Some(level) = ppr
            .and_then(|p| child_val(p, "outlineLvl"))
            .and_then(|v| v.parse::<u8>().ok())
        {
            kind = if level < 9 {
                ParaKind::Heading((level + 1).min(6))
            } else {
                ParaKind::Normal
            };
        }
        let direct_num = ppr.and_then(|p| child(p, "numPr")).map(|n| {
            (
                child_val(n, "numId").unwrap_or("0").to_string(),
                child_val(n, "ilvl").and_then(|l| l.parse().ok()),
            )
        });
        let num = direct_num.or_else(|| style.and_then(|s| self.styles.numbering(s)));
        // Numbered headings stay headings.
        let list = num
            .filter(|_| !matches!(kind, ParaKind::Heading(_)))
            .and_then(|(id, level)| {
                let level = level.unwrap_or(0).min(8);
                self.numbering.ordered(&id, level).map(|o| (level, o))
            });
        let bidi = toggle(ppr.and_then(|p| child(p, "bidi"))).unwrap_or(false);
        let para_fmt = self
            .styles
            .para(style)
            .overlay(ppr.map(ParaFmt::read).unwrap_or_default());
        // The paragraph mark's own formatting does not reach the text.
        let para_run = self.styles.para_run(style);
        let saved_look = (self.para_run, self.para_look);
        self.para_run = para_run;
        self.para_look = look_of(&para_run);

        // Inline content, split by blocks found inside the paragraph.
        let saved = std::mem::take(&mut self.pieces);
        self.marks.clear();
        self.fields.clear();
        self.inline(p);
        let pieces = std::mem::replace(&mut self.pieces, saved);
        let look = self.para_look;
        (self.para_run, self.para_look) = saved_look;

        let mut out: Vec<Block> = Vec::new();
        let mut first_text = true;
        for piece in pieces {
            match piece {
                Piece::Block(b) => out.push(b),
                Piece::Spans(spans) => {
                    let spans = tidy(spans);
                    if spans.is_empty() {
                        continue;
                    }
                    let id = self.id();
                    let text: String = spans.iter().map(|s| s.text.as_str()).collect();
                    let rtl = first_strong_rtl(&text).unwrap_or(bidi);
                    let mut block_style = para_fmt.style(&self.normal_para, rtl);
                    if look.color != self.normal_look.color {
                        block_style.color = look.color.map(css);
                    }
                    let size = look.size_for(&text);
                    if size != self.normal_look.size_for(&text) && size > 0 {
                        block_style.size = Some(i32::from(size) * 50);
                    }
                    let block = match (first_text, kind) {
                        (true, ParaKind::Heading(level)) => Block::Heading {
                            style: block_style,
                            id,
                            level,
                            content: spans,
                        },
                        (_, ParaKind::Code) => Block::Code {
                            style: Default::default(),
                            id,
                            text,
                            lang: None,
                        },
                        _ => Block::Paragraph {
                            style: block_style,
                            id,
                            content: spans,
                        },
                    };
                    first_text = false;
                    out.push(block);
                }
            }
        }
        if out
            .iter()
            .any(|b| matches!(b, Block::Heading { .. } | Block::Paragraph { .. }))
        {
            if bidi {
                self.bidi.0 += 1;
            } else {
                self.bidi.1 += 1;
            }
        }
        if out.is_empty() {
            return;
        }
        if let Some((level, ordered)) = list {
            items.push(Item::ListItem {
                level,
                ordered,
                blocks: out,
            });
            return;
        }
        match kind {
            ParaKind::Quote => {
                // Neighbouring quote paragraphs share one quote.
                if let Some(Item::Block(Block::Quote { blocks, .. })) = items.last_mut() {
                    blocks.extend(out);
                } else {
                    let id = self.id();
                    items.push(Item::Block(Block::Quote {
                        style: Default::default(),
                        id,
                        blocks: out,
                    }));
                }
            }
            ParaKind::Code => {
                for b in out {
                    // Neighbouring code paragraphs form one code block.
                    if let (
                        Block::Code { text, .. },
                        Some(Item::Block(Block::Code { text: prev, .. })),
                    ) = (&b, items.last_mut())
                    {
                        prev.push('\n');
                        prev.push_str(text);
                        continue;
                    }
                    items.push(Item::Block(b));
                }
            }
            _ => items.extend(out.into_iter().map(Item::Block)),
        }
    }

    fn push_text(&mut self, text: &str, fmt: &RunFmt) {
        if text.is_empty() || self.fields.last().is_some_and(|f| !f.in_result) {
            return;
        }
        let mut marks = self.marks.clone();
        marks.extend(fmt.marks(text, &self.para_look));
        if let Some(Piece::Spans(spans)) = self.pieces.last_mut() {
            match spans.last_mut() {
                Some(last) if last.marks == marks => last.text.push_str(text),
                _ => spans.push(Span {
                    text: text.to_string(),
                    marks,
                }),
            }
            return;
        }
        self.pieces.push(Piece::Spans(vec![Span {
            text: text.to_string(),
            marks,
        }]));
    }

    fn push_block(&mut self, block: Block) {
        self.pieces.push(Piece::Block(block));
    }

    /// Paragraph-level inline containers.
    fn inline(&mut self, parent: Node<'a, 'i>) {
        for n in parent.children().filter(Node::is_element) {
            match n.tag_name().name() {
                "r" => self.run(n),
                "hyperlink" => {
                    let link = attr(n, "id")
                        .and_then(|id| self.rels.get(id))
                        .filter(|r| r.external)
                        .map(|r| r.target.clone());
                    match link {
                        Some(link) => {
                            self.marks.push(Mark::Link { link });
                            self.inline(n);
                            self.marks.pop();
                        }
                        None => self.inline(n),
                    }
                }
                "fldSimple" => {
                    if let Some(mark) = attr(n, "instr").and_then(field_mark) {
                        self.marks.push(mark);
                        self.inline(n);
                        self.marks.pop();
                    } else {
                        self.inline(n);
                    }
                }
                "ins" | "moveTo" | "smartTag" | "customXml" | "bdo" | "dir" => self.inline(n),
                "sdt" => {
                    if let Some(c) = child(n, "sdtContent") {
                        self.inline(c);
                    }
                }
                "AlternateContent" => {
                    if let Some(c) = choice(n) {
                        self.inline(c);
                    }
                }
                "oMathPara" | "oMath" => {
                    let text: String = n
                        .descendants()
                        .filter(|d| is(d, "t"))
                        .filter_map(|d| d.text())
                        .collect();
                    self.push_text(&text, &RunFmt::default());
                }
                _ => {}
            }
        }
    }

    fn run(&mut self, r: Node<'a, 'i>) {
        let rpr = child(r, "rPr");
        let style_fmt = rpr
            .and_then(|p| child_val(p, "rStyle"))
            .map(|s| self.styles.run(s))
            .unwrap_or_default();
        let fmt = self
            .para_run
            .overlay(style_fmt)
            .overlay(rpr.map(RunFmt::read).unwrap_or_default());
        self.run_children(r, &fmt);
    }

    fn run_children(&mut self, r: Node<'a, 'i>, fmt: &RunFmt) {
        for n in r.children().filter(Node::is_element) {
            match n.tag_name().name() {
                "t" => {
                    if let Some(t) = n.text() {
                        self.push_text(t, fmt);
                    }
                }
                "tab" | "ptab" => self.push_text(" ", fmt),
                "br" => match attr(n, "type") {
                    Some("page") => {
                        let id = self.id();
                        self.push_block(Block::PageBreak { page: None, id });
                    }
                    Some("column") => self.push_text(" ", fmt),
                    _ => self.push_text("\n", fmt),
                },
                "cr" => self.push_text("\n", fmt),
                "noBreakHyphen" => self.push_text("\u{2011}", fmt),
                "drawing" | "pict" | "object" => self.drawing(n),
                "AlternateContent" => {
                    if let Some(c) = choice(n) {
                        self.run_children(c, fmt);
                    }
                }
                "footnoteReference" | "endnoteReference" => {
                    let foot = n.tag_name().name() == "footnoteReference";
                    if let Some(id) = attr(n, "id") {
                        self.note(id, foot, fmt);
                    }
                }
                "fldChar" => match attr(n, "fldCharType") {
                    Some("begin") => self.fields.push(Field {
                        instr: String::new(),
                        in_result: false,
                        link: false,
                    }),
                    Some("separate") => {
                        let mark = self.fields.last().and_then(|f| field_mark(&f.instr));
                        if let Some(f) = self.fields.last_mut() {
                            f.in_result = true;
                            if let Some(mark) = mark {
                                f.link = true;
                                self.marks.push(mark);
                            }
                        }
                    }
                    Some("end") => {
                        if let Some(f) = self.fields.pop() {
                            if f.link {
                                self.marks.pop();
                            }
                        }
                    }
                    _ => {}
                },
                "instrText" => {
                    if let (Some(f), Some(t)) = (self.fields.last_mut(), n.text()) {
                        f.instr.push_str(t);
                    }
                }
                "ruby" => {
                    if let Some(base) = child(n, "rubyBase") {
                        self.inline(base);
                    }
                }
                _ => {}
            }
        }
    }

    /// An image, or the text of a text box drawn as a shape.
    fn drawing(&mut self, n: Node<'a, 'i>) {
        let boxes: Vec<Node> = n.descendants().filter(|d| is(d, "txbxContent")).collect();
        if !boxes.is_empty() {
            for b in boxes {
                // A text box nested in a text box is reached through its
                // parent's blocks.
                if b.ancestors()
                    .skip(1)
                    .take_while(|a| *a != n)
                    .any(|a| is(&a, "txbxContent"))
                {
                    continue;
                }
                let saved = std::mem::take(&mut self.pieces);
                let marks = std::mem::take(&mut self.marks);
                let fields = std::mem::take(&mut self.fields);
                let inner = self.blocks(b);
                self.pieces = saved;
                self.marks = marks;
                self.fields = fields;
                for block in inner {
                    self.push_block(block);
                }
            }
            return;
        }
        let picture = n
            .descendants()
            .any(|d| is(&d, "blip") || is(&d, "imagedata") || is(&d, "chart"));
        if !picture {
            return;
        }
        let alt = n
            .descendants()
            .filter(|d| is(d, "docPr") || is(d, "shape"))
            .find_map(|d| {
                ["descr", "title", "alt"]
                    .iter()
                    .find_map(|a| attr(d, a).filter(|t| !t.trim().is_empty()))
            })
            .unwrap_or("image")
            .trim()
            .to_string();
        // The picture: DrawingML `a:blip r:embed`, or VML `v:imagedata r:id`.
        let part = n
            .descendants()
            .find_map(|d| match d.tag_name().name() {
                "blip" => attr(d, "embed"),
                "imagedata" => attr(d, "id"),
                _ => None,
            })
            .and_then(|rid| self.rels.get(rid))
            .filter(|r| !r.external)
            .map(|r| r.target.clone());
        // Its size on the page, in EMU (914400 per inch; 127 per tu).
        let width = n
            .descendants()
            .find(|d| is(d, "extent"))
            .and_then(|e| attr(e, "cx"))
            .and_then(|cx| cx.parse::<i64>().ok())
            .map(|cx| (cx / 127).clamp(0, i64::from(i32::MAX)) as i32)
            .filter(|w| *w > 0);
        let id = self.id();
        if let Some(part) = part {
            self.media.push((id.clone(), part));
        }
        let place = float_place(n);
        self.push_block(Block::Image {
            place,
            caption: Vec::new(),
            style: Default::default(),
            id,
            image: 0,
            alt,
            width,
        });
    }

    fn note(&mut self, id: &str, foot: bool, fmt: &RunFmt) {
        let src = if foot {
            &self.notes_src
        } else {
            &self.endnotes_src
        };
        let Some(node) = src.get(id).copied() else {
            return;
        };
        let number = self.notes.len() as u32 + 1;
        // Reserve the number before converting: notes can hold notes.
        self.notes.push((number, foot, Vec::new()));
        let saved = std::mem::take(&mut self.pieces);
        let marks = std::mem::take(&mut self.marks);
        let fields = std::mem::take(&mut self.fields);
        let blocks = self.blocks(node);
        self.pieces = saved;
        self.marks = marks;
        self.fields = fields;
        if let Some(slot) = self.notes.iter_mut().find(|(n, ..)| *n == number) {
            slot.2 = blocks;
        }
        let sup = RunFmt {
            vert: Some(SimpleMark::Sup),
            ..*fmt
        };
        if foot {
            self.marks.push(Mark::Note {
                note: format!("fn{number}"),
            });
        }
        self.push_text(&number.to_string(), &sup);
        if foot {
            self.marks.pop();
        }
    }

    fn table(&mut self, tbl: Node<'a, 'i>) -> Block {
        use tmo_core::model::{Border, Cell, VAlign};
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut row_nodes = Vec::new();
        for c in tbl.children().filter(Node::is_element) {
            match c.tag_name().name() {
                "tr" => row_nodes.push(c),
                "sdt" | "customXml" => {
                    row_nodes.extend(c.descendants().filter(|d| {
                        is(d, "tr") && d.ancestors().find(|a| is(a, "tbl")) == Some(tbl)
                    }))
                }
                _ => {}
            }
        }
        // Grid column → (row, cell) of a cell merged downward from there.
        let mut open: HashMap<usize, (usize, usize)> = HashMap::new();
        let mut header_rows = 0;
        let mut in_header = true;
        for tr in row_nodes {
            let trpr = child(tr, "trPr");
            let mut col = trpr
                .and_then(|p| child_val(p, "gridBefore"))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0)
                .min(64);
            let r = rows.len();
            let mut cells = Vec::new();
            for tc in tr
                .descendants()
                .filter(|d| is(d, "tc") && d.ancestors().find(|a| is(a, "tr")) == Some(tr))
            {
                let tcpr = child(tc, "tcPr");
                let span = tcpr
                    .and_then(|p| child_val(p, "gridSpan"))
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, 64);
                let merge = tcpr.and_then(|p| child(p, "vMerge"));
                let restart = merge.is_some_and(|m| val(m) == Some("restart"));
                if merge.is_some() && !restart {
                    // Continues the cell above.
                    if let Some(&(row, i)) = open.get(&col) {
                        let above: &mut Cell = &mut rows[row][i];
                        above.rowspan += 1;
                        col += span;
                        continue;
                    }
                }
                let saved = std::mem::take(&mut self.pieces);
                let content = self.blocks(tc);
                self.pieces = saved;
                let mut cell = Cell::new(content);
                cell.colspan = span as u32;
                cell.background = tcpr
                    .and_then(|p| child(p, "shd"))
                    .and_then(|s| hex_color(attr(s, "fill")))
                    .map(css);
                cell.valign = tcpr
                    .and_then(|p| child_val(p, "vAlign"))
                    .and_then(|v| match v {
                        "center" => Some(VAlign::Middle),
                        "bottom" => Some(VAlign::Bottom),
                        _ => None,
                    });
                if restart {
                    open.insert(col, (r, cells.len()));
                } else {
                    open.remove(&col);
                }
                cells.push(cell);
                col += span;
            }
            let header = trpr.is_some_and(|p| toggle(child(p, "tblHeader")) == Some(true));
            if !cells.is_empty() {
                if in_header && header {
                    header_rows += 1;
                } else {
                    in_header = false;
                }
                rows.push(cells);
            }
        }
        let widths: Option<Vec<u32>> = child(tbl, "tblGrid").and_then(|g| {
            let w: Vec<u32> = g
                .children()
                .filter(|c| is(c, "gridCol"))
                .map(|c| {
                    attr(c, "w")
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(0)
                })
                .collect();
            (!w.is_empty() && w.iter().all(|&w| w > 0)).then_some(w)
        });
        let border = child(tbl, "tblPr")
            .and_then(|p| child(p, "tblBorders"))
            .and_then(|b| {
                let lines: Vec<Node> = b.children().filter(Node::is_element).collect();
                if lines.is_empty() {
                    return None;
                }
                let none = |n: &Node| matches!(val(*n), Some("nil" | "none"));
                if lines.iter().all(none) {
                    return Some(Border {
                        width: 0,
                        color: "#000000".into(),
                    });
                }
                let line = lines.iter().find(|n| !none(n))?;
                // Eighths of a point.
                let sz = attr(*line, "sz")
                    .and_then(|v| v.parse::<i32>().ok())
                    .unwrap_or(4);
                Some(Border {
                    width: (sz * 25 / 2).clamp(10, 600),
                    color: hex_color(attr(*line, "color")).map_or_else(|| "#000000".into(), css),
                })
            });
        let id = self.id();
        Block::Table {
            border,
            header_rows,
            style: Default::default(),
            widths,
            id,
            rows,
        }
    }

    /// Folds list items into nested lists.
    fn group(&mut self, items: Vec<Item>) -> Vec<Block> {
        let mut out = Vec::new();
        let mut run: Vec<(u8, bool, Vec<Block>)> = Vec::new();
        for item in items {
            match item {
                Item::ListItem {
                    level,
                    ordered,
                    blocks,
                } => run.push((level, ordered, blocks)),
                Item::Block(b) => {
                    if !run.is_empty() {
                        let lists = self.lists(std::mem::take(&mut run));
                        out.extend(lists);
                    }
                    out.push(b);
                }
            }
        }
        if !run.is_empty() {
            let lists = self.lists(run);
            out.extend(lists);
        }
        out
    }

    fn lists(&mut self, items: Vec<(u8, bool, Vec<Block>)>) -> Vec<Block> {
        let top = items.iter().map(|i| i.0).min().unwrap_or(0);
        let mut out = Vec::new();
        let mut current: Vec<Vec<Block>> = Vec::new();
        let mut ordered: Option<bool> = None;
        let mut iter = items.into_iter().peekable();
        while let Some((level, ord, blocks)) = iter.next() {
            if level == top {
                if ordered.is_some_and(|o| o != ord) {
                    let id = self.id();
                    out.push(Block::List {
                        style: Default::default(),
                        id,
                        ordered: ordered.unwrap_or(false),
                        items: std::mem::take(&mut current),
                    });
                }
                ordered = Some(ord);
                current.push(blocks);
            } else {
                let mut deeper = vec![(level, ord, blocks)];
                while let Some(next) = iter.next_if(|i| i.0 > top) {
                    deeper.push(next);
                }
                let nested = self.lists(deeper);
                match current.last_mut() {
                    Some(last) => last.extend(nested),
                    None => {
                        ordered.get_or_insert(ord);
                        current.push(nested);
                    }
                }
            }
        }
        if !current.is_empty() {
            let id = self.id();
            out.push(Block::List {
                style: Default::default(),
                id,
                ordered: ordered.unwrap_or(false),
                items: current,
            });
        }
        out
    }
}

/// The first branch of `mc:AlternateContent` (the richer one).
fn choice<'a, 'i>(n: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    child(n, "Choice").or_else(|| child(n, "Fallback"))
}

/// How a DrawingML picture sits with the text: its turn (`a:xfrm rot`, in
/// 60000ths of a degree) and, for a floating picture (`wp:anchor`) with no
/// text wrapped around it, in front of or behind the text, at its offset
/// from the margins when Word gives one.
fn float_place(n: Node) -> tmo_core::model::ImagePlace {
    use tmo_core::model::{ImagePlace, Wrap};
    let mut place = ImagePlace::default();
    if let Some(rot) = n
        .descendants()
        .find(|d| is(d, "xfrm"))
        .and_then(|x| attr(x, "rot"))
        .and_then(|r| r.parse::<i64>().ok())
    {
        place.rotate = ((rot / 60000).rem_euclid(360)) as i32;
    }
    let Some(anchor) = n.descendants().find(|d| is(d, "anchor")) else {
        return place;
    };
    let behind = matches!(attr(anchor, "behindDoc"), Some("1" | "true"));
    let no_wrap = anchor.children().any(|c| is(&c, "wrapNone"));
    if !behind && !no_wrap {
        return place;
    }
    place.wrap = if behind { Wrap::Behind } else { Wrap::Front };
    let offset = |tag: &str| {
        let p = anchor.children().find(|c| is(c, tag))?;
        if attr(p, "relativeFrom") != Some("margin") {
            return None;
        }
        let off = p.children().find(|c| is(c, "posOffset"))?.text()?;
        off.trim()
            .parse::<i64>()
            .ok()
            .map(|e| (e / 127).clamp(-1_000_000, 1_000_000) as i32)
    };
    if let (Some(x), Some(y)) = (offset("positionH"), offset("positionV")) {
        place.position = Some([x, y]);
    }
    place
}

/// The URL of a `HYPERLINK "..."` field instruction (not `\l` anchors).
fn hyperlink_target(instr: &str) -> Option<String> {
    let rest = instr.trim().strip_prefix("HYPERLINK")?.trim();
    if rest.starts_with("\\l") {
        return None;
    }
    let url = match rest.strip_prefix('"') {
        Some(r) => r.split('"').next()?,
        None => rest.split_whitespace().next()?,
    };
    (!url.is_empty()).then(|| url.to_string())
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
    if let Some(first) = out.first_mut() {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = out.last_mut() {
        last.text = last.text.trim_end().to_string();
    }
    out.retain(|s| !s.text.is_empty());
    out
}
