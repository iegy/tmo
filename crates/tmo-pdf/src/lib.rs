// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! # tmo-pdf
//!
//! Exports a fixed TMO document to PDF without changing how it looks: every
//! glyph is placed exactly where the `LAYT` chunk puts it, with the fonts
//! embedded in the `.tmo` file.
//!
//! PDF usually loses the text of Arabic documents: readers rebuild it from
//! glyphs in visual order, so copied text comes out reversed or broken. This
//! exporter keeps the real text:
//!
//! - every line is a marked-content sequence whose `/ActualText` is the
//!   line's logical text from `CONT`, so copy and search give the right
//!   characters in the right order;
//! - the PDF is tagged: headings, paragraphs, lists, tables, quotes and code
//!   form a structure tree, and decoration (bullets, page numbers, shading)
//!   is marked as artifacts;
//! - headings become bookmarks, the document language and reading
//!   direction are set, and the original `.tmo` can travel inside the PDF
//!   as an attachment, so nothing is lost on the way.
//!
//! The PDF writer is written here from scratch; only DEFLATE comes from a
//! library.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use tmo_core::model::{Block, FieldKind, GlyphItem, Item};
use tmo_core::Document;
use tmo_core::FormValue;
use tmo_render::{OutlineEntry, RenderError, TextLine};
use ttf_parser::{name_id, Face, GlyphId};

#[derive(Debug, thiserror::Error)]
pub enum PdfError {
    #[error("the document has no fixed layout (profile \"reflow\")")]
    NotFixed,
    #[error("embedded font {0} cannot be parsed")]
    BadFont(u32),
    #[error(transparent)]
    Render(#[from] RenderError),
}

type Result<T> = std::result::Result<T, PdfError>;

/// Export options.
#[derive(Clone, Debug, Default)]
pub struct PdfOptions<'a> {
    /// Attach the original `.tmo` file (name, bytes) to the PDF.
    pub attach: Option<(&'a str, &'a [u8])>,
    /// Also give each line an `/ActualText` with its logical text.
    pub actual_text: bool,
    /// The form's answers, already shaped, to draw inside their fields.
    /// Without them readers draw the answers themselves, with fonts of
    /// their own: many have no Arabic and show the fields empty.
    pub fields: Option<&'a FieldLooks<'a>>,
}

/// Shaped answers of a form, made by the layout engine (which has the
/// shaper): for each `field` block id, glyph runs placed in its box (x and
/// the baseline y in tu from the box's top left), in fonts given by their
/// index in `fonts`. The glyphs are drawn as outlines, so the fonts need
/// not cover anything else and are never embedded.
#[derive(Clone, Debug, Default)]
pub struct FieldLooks<'a> {
    pub fonts: Vec<&'a [u8]>,
    pub runs: BTreeMap<String, Vec<GlyphItem>>,
}

/// Name and version written into the PDF's `/Producer`.
pub const PRODUCER: &str = concat!(
    "tmo-pdf ",
    env!("CARGO_PKG_VERSION"),
    " (TMO by Mohammed Hussein, https://iegy.net)"
);

// ---------------------------------------------------------------------------
// Low-level PDF writing
// ---------------------------------------------------------------------------

struct Writer {
    buf: Vec<u8>,
    offsets: Vec<Option<usize>>,
}

impl Writer {
    fn new() -> Self {
        let mut buf = Vec::with_capacity(256 * 1024);
        buf.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");
        Writer {
            buf,
            offsets: Vec::new(),
        }
    }

    /// Reserves an object number.
    fn alloc(&mut self) -> u32 {
        self.offsets.push(None);
        self.offsets.len() as u32
    }

    fn obj(&mut self, id: u32, body: &str) {
        self.offsets[id as usize - 1] = Some(self.buf.len());
        let _ = write!(Wr(&mut self.buf), "{id} 0 obj\n{body}\nendobj\n");
    }

    /// Writes a stream; `dict` is the inside of the dictionary without
    /// `/Length` and `/Filter`.
    fn stream(&mut self, id: u32, dict: &str, data: &[u8], compress: bool) {
        let packed;
        let (data, filter) = if compress {
            packed = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
            (packed.as_slice(), " /Filter /FlateDecode")
        } else {
            (data, "")
        };
        self.offsets[id as usize - 1] = Some(self.buf.len());
        let _ = write!(
            Wr(&mut self.buf),
            "{id} 0 obj\n<< {dict} /Length {}{filter} >>\nstream\n",
            data.len()
        );
        self.buf.extend_from_slice(data);
        self.buf.extend_from_slice(b"\nendstream\nendobj\n");
    }

    fn finish(mut self, root: u32, info: u32) -> Vec<u8> {
        let xref = self.buf.len();
        let n = self.offsets.len() + 1;
        let mut x = format!("xref\n0 {n}\n0000000000 65535 f \n");
        for off in &self.offsets {
            // Every reserved object is written; a gap would be a bug.
            let off = off.expect("all reserved PDF objects are written");
            let _ = writeln!(x, "{off:010} 00000 n ");
        }
        let id = fingerprint(&self.buf);
        let _ = write!(
            x,
            "trailer\n<< /Size {n} /Root {root} 0 R /Info {info} 0 R /ID [<{id}> <{id}>] >>\nstartxref\n{xref}\n%%EOF\n"
        );
        self.buf.extend_from_slice(x.as_bytes());
        self.buf
    }
}

/// `fmt::Write` over a byte buffer.
struct Wr<'a>(&'a mut Vec<u8>);

impl std::fmt::Write for Wr<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
}

/// 128-bit FNV-1a, as hex: a stable file identifier.
fn fingerprint(data: &[u8]) -> String {
    let mut h: u128 = 0x6c62272e07bb014262b821756295c58d;
    for &b in data {
        h ^= b as u128;
        h = h.wrapping_mul(0x0000000001000000000000000000013B);
    }
    format!("{h:032X}")
}

/// A PDF text string: UTF-16BE with a byte-order mark, as hex.
fn text(s: &str) -> String {
    let mut out = String::with_capacity(6 + s.len() * 4);
    out.push_str("<FEFF");
    for u in s.encode_utf16() {
        let _ = write!(out, "{u:04X}");
    }
    out.push('>');
    out
}

/// A number with at most three decimals.
fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.into()
    }
}

fn pt(tu: i32) -> f64 {
    tu as f64 / 100.0
}

/// A colour → (r, g, b, alpha), each 0..1.
fn rgba(c: &str) -> (f64, f64, f64, f64) {
    let (r, g, b, a) = tmo_core::model::Color::parse(c)
        .unwrap_or(tmo_core::model::Color::Rgb(0, 0, 0, 255))
        .to_rgba();
    let f = |v: u8| f64::from(v) / 255.0;
    (f(r), f(g), f(b), f(a))
}

/// `c m y k` (0..1) for a CMYK colour, which PDF keeps as DeviceCMYK.
fn cmyk(c: &str) -> Option<[f64; 4]> {
    match tmo_core::model::Color::parse(c)? {
        tmo_core::model::Color::Cmyk(c, m, y, k) => {
            Some([c, m, y, k].map(|v| f64::from(v) / 100.0))
        }
        _ => None,
    }
}

/// The operator that sets the fill (`upper` = false) or stroke colour.
fn set_color(out: &mut String, c: &str, upper: bool) {
    if let Some([c, m, y, k]) = cmyk(c) {
        let op = if upper { "K" } else { "k" };
        let _ = writeln!(out, "{} {} {} {} {op}", num(c), num(m), num(y), num(k));
    } else {
        let (r, g, b, _) = rgba(c);
        let op = if upper { "RG" } else { "rg" };
        let _ = writeln!(out, "{} {} {} {op}", num(r), num(g), num(b));
    }
}

/// Letters and digits only, for PDF names.
fn safe_name(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

// ---------------------------------------------------------------------------
// Structure tree
// ---------------------------------------------------------------------------

enum Kid {
    Elem(usize),
    Mcr { page: usize, mcid: u32 },
}

struct Elem {
    role: String,
    parent: Option<usize>,
    kids: Vec<Kid>,
    alt: Option<String>,
    obj: u32,
}

struct Tree {
    elems: Vec<Elem>,
    /// Block id → element that receives the block's marked content.
    by_block: HashMap<String, usize>,
}

impl Tree {
    fn add(&mut self, role: &str, parent: Option<usize>, w: &mut Writer) -> usize {
        let i = self.elems.len();
        self.elems.push(Elem {
            role: role.into(),
            parent,
            kids: Vec::new(),
            alt: None,
            obj: w.alloc(),
        });
        if let Some(p) = parent {
            self.elems[p].kids.push(Kid::Elem(i));
        }
        i
    }

    fn blocks(&mut self, blocks: &[Block], parent: usize, w: &mut Writer) {
        for b in blocks {
            self.block(b, parent, w);
        }
    }

    fn block(&mut self, b: &Block, parent: usize, w: &mut Writer) {
        match b {
            Block::Heading { id, level, .. } => {
                let e = self.add(&format!("H{}", level.clamp(&1, &6)), Some(parent), w);
                self.by_block.insert(id.clone(), e);
            }
            Block::Paragraph { id, .. } => {
                let e = self.add("P", Some(parent), w);
                self.by_block.insert(id.clone(), e);
            }
            Block::Math { id, .. } => {
                let e = self.add("Formula", Some(parent), w);
                self.by_block.insert(id.clone(), e);
            }
            // The label is text; the box is a widget annotation.
            Block::Field { id, .. } => {
                let e = self.add("P", Some(parent), w);
                self.by_block.insert(id.clone(), e);
            }
            Block::Code { id, .. } => {
                let e = self.add("Code", Some(parent), w);
                self.by_block.insert(id.clone(), e);
            }
            Block::List { items, .. } => {
                let l = self.add("L", Some(parent), w);
                for item in items {
                    let li = self.add("LI", Some(l), w);
                    let body = self.add("LBody", Some(li), w);
                    self.blocks(item, body, w);
                }
            }
            Block::Table { rows, .. } => {
                let t = self.add("Table", Some(parent), w);
                for row in rows {
                    let tr = self.add("TR", Some(t), w);
                    for cell in row {
                        let td = self.add("TD", Some(tr), w);
                        self.blocks(&cell.blocks, td, w);
                    }
                }
            }
            Block::Quote { blocks, .. } => {
                let q = self.add("BlockQuote", Some(parent), w);
                self.blocks(blocks, q, w);
            }
            Block::Footnote { blocks, .. } => {
                let n = self.add("Note", Some(parent), w);
                self.blocks(blocks, n, w);
            }
            Block::Image { id, alt, .. } | Block::Drawing { id, alt, .. } => {
                let f = self.add("Figure", Some(parent), w);
                self.elems[f].alt = Some(alt.clone());
                self.by_block.insert(id.clone(), f);
            }
            Block::Toc { .. } | Block::PageBreak { .. } => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

struct FontObjs {
    type0: u32,
    cid: u32,
    descriptor: u32,
    file: u32,
    to_unicode: u32,
    cid_to_gid: u32,
}

/// Six capital letters derived from the font data, for the subset tag.
fn subset_tag(data: &[u8]) -> String {
    let h = fingerprint(data);
    h.bytes()
        .take(6)
        .map(|b| (b'A' + (b % 26)) as char)
        .collect()
}

fn write_font(
    w: &mut Writer,
    objs: &FontObjs,
    id: u32,
    data: &[u8],
    face: &Face<'_>,
    codes: &Codes,
) {
    let upem = face.units_per_em() as f64;
    let s = |v: f64| (v * 1000.0 / upem).round();
    let ps_name = face
        .names()
        .into_iter()
        .find(|n| n.name_id == name_id::POST_SCRIPT_NAME)
        .and_then(|n| n.to_string())
        .map(|n| safe_name(&n))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| format!("TMOFont{id}"));
    let base = format!("{}+{}", subset_tag(data), ps_name);

    let mut widths = String::from("[0 [");
    let mut cid_to_gid = Vec::with_capacity(codes.entries.len() * 2);
    for (gid, _) in &codes.entries {
        let adv = face.glyph_hor_advance(GlyphId(*gid)).unwrap_or(0) as f64;
        let _ = write!(widths, "{} ", s(adv));
        cid_to_gid.extend_from_slice(&gid.to_be_bytes());
    }
    widths.push_str("]]");

    w.obj(
        objs.type0,
        &format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{base} /Encoding /Identity-H \
             /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>",
            objs.cid, objs.to_unicode
        ),
    );
    w.obj(
        objs.cid,
        &format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{base} \
             /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
             /FontDescriptor {} 0 R /DW 0 /W {widths} /CIDToGIDMap {} 0 R >>",
            objs.descriptor, objs.cid_to_gid
        ),
    );
    w.stream(objs.cid_to_gid, "", &cid_to_gid, true);
    let bbox = face.global_bounding_box();
    let ascent = s(face.ascender() as f64);
    let descent = s(face.descender() as f64);
    let cap = s(face.capital_height().unwrap_or(face.ascender()) as f64);
    w.obj(
        objs.descriptor,
        &format!(
            "<< /Type /FontDescriptor /FontName /{base} /Flags 4 \
             /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {ascent} /Descent {descent} \
             /CapHeight {cap} /StemV 80 /FontFile2 {} 0 R >>",
            s(bbox.x_min as f64),
            s(bbox.y_min as f64),
            s(bbox.x_max as f64),
            s(bbox.y_max as f64),
            objs.file
        ),
    );
    w.stream(objs.file, &format!("/Length1 {}", data.len()), data, true);
    w.stream(objs.to_unicode, "", to_unicode_cmap(codes).as_bytes(), true);
}

fn to_unicode_cmap(codes: &Codes) -> String {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(usize, &String)> = codes
        .entries
        .iter()
        .enumerate()
        .filter_map(|(c, (_, t))| t.as_ref().map(|t| (c, t)))
        .collect();
    for chunk in entries.chunks(100) {
        let _ = writeln!(out, "{} beginbfchar", chunk.len());
        for (code, s) in chunk {
            let _ = write!(out, "<{code:04X}> <");
            for u in s.encode_utf16() {
                let _ = write!(out, "{u:04X}");
            }
            out.push_str(">\n");
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    out
}

/// Character codes of one font. A font can draw different characters with
/// the same glyph (in Arabic, ب ت ث ن ي share one body and the dots are
/// separate glyphs), so a code is given to each *(glyph, text)* pair: the
/// glyph that carries a cluster gets a code whose `ToUnicode` entry is the
/// cluster's text, the other glyphs of the cluster get codes without text.
/// Text extraction then gets every character right, even from readers that
/// ignore `/ActualText`.
#[derive(Default)]
struct Codes {
    by_key: HashMap<(u16, Option<String>), u16>,
    /// Code → (glyph, text); code 0 is `.notdef`.
    entries: Vec<(u16, Option<String>)>,
}

impl Codes {
    fn code(&mut self, gid: u16, text: Option<String>) -> u16 {
        if self.entries.is_empty() {
            self.entries.push((0, None));
        }
        let key = (gid, text);
        if let Some(&c) = self.by_key.get(&key) {
            return c;
        }
        // Out of codes (over 65k distinct pairs): fall back to the glyph id.
        if self.entries.len() >= u16::MAX as usize {
            return key.0;
        }
        let c = self.entries.len() as u16;
        self.entries.push(key.clone());
        self.by_key.insert(key, c);
        c
    }
}

/// Text of each glyph of a run: the cluster's text goes to the glyph with
/// the largest advance in the cluster (its base), the rest get none.
fn run_texts(
    g: &GlyphItem,
    chars: &[char],
    starts: &BTreeSet<u32>,
    face: &Face<'_>,
) -> Vec<Option<String>> {
    let mut out = vec![None; g.glyphs.len()];
    let listed: HashMap<u32, u32> = g.clusters.iter().copied().collect();
    // Cluster start → glyph indices, following unlisted glyphs.
    let mut members: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    let mut current = None;
    for i in 0..g.glyphs.len() {
        current = listed.get(&(i as u32)).copied().or(current);
        if let Some(c) = current {
            members.entry(c).or_default().push(i);
        }
    }
    for (c, idx) in members {
        let end = starts
            .range(c + 1..)
            .next()
            .copied()
            .unwrap_or(chars.len() as u32)
            .min(chars.len() as u32);
        let text: String = chars
            .get(c as usize..end as usize)
            .unwrap_or(&[])
            .iter()
            .filter(|c| **c != '\n')
            .collect();
        // A break at the end of a line leaves its space without a glyph;
        // keep it out of the last letter's text.
        let text = match text.trim_end() {
            "" => text,
            t => t.to_owned(),
        };
        if text.is_empty() {
            continue;
        }
        let text = extraction_order(text);
        let base = idx
            .iter()
            .copied()
            .max_by_key(|&i| face.glyph_hor_advance(GlyphId(g.glyphs[i].0)).unwrap_or(0))
            .unwrap_or(idx[0]);
        out[base] = Some(text);
    }
    out
}

/// The text of a right-to-left cluster, reversed. Readers that ignore
/// `/ActualText` (poppler, PDFium) rebuild an Arabic line from its glyphs
/// in visual order and reverse it character by character, including the
/// characters of one glyph's text; storing them reversed gives the logical
/// order back. Without it a vowel mark comes out before its letter
/// (`ُص` for `صُ`), and a ligature's letters swap.
fn extraction_order(text: String) -> String {
    use unicode_bidi::BidiClass::{AL, R};
    let rtl = text
        .chars()
        .any(|c| matches!(unicode_bidi::bidi_class(c), R | AL));
    if rtl && text.chars().nth(1).is_some() {
        text.chars().rev().collect()
    } else {
        text
    }
}

/// Block text and cluster starts, shared by all pages.
struct Texts<'a> {
    chars: HashMap<&'a str, Vec<char>>,
    starts: HashMap<&'a str, BTreeSet<u32>>,
}

fn texts(doc: &Document) -> Texts<'_> {
    let mut chars = HashMap::new();
    doc.content.for_each_block(|b| {
        if let Some(t) = b.own_text() {
            chars.insert(b.id(), t.chars().collect());
        }
    });
    let mut starts: HashMap<&str, BTreeSet<u32>> = HashMap::new();
    for page in doc.layout.iter().flat_map(|l| &l.pages) {
        for item in &page.items {
            if let Item::Glyphs(g) = item {
                if let Some(b) = g.block.as_deref() {
                    starts
                        .entry(b)
                        .or_default()
                        .extend(g.clusters.iter().map(|&(_, c)| c));
                }
            }
        }
    }
    Texts { chars, starts }
}

// ---------------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------------

struct PageOut {
    content: String,
    xobjects: BTreeSet<(u32, u16)>,
    /// Element index for each MCID on the page.
    parents: Vec<usize>,
    alphas: BTreeSet<u8>,
    fonts: BTreeSet<u32>,
    images: BTreeSet<u32>,
}

fn alpha_key(a: f64) -> u8 {
    (a * 255.0).round() as u8
}

/// Paints a `path` item: its outline, then fill and stroke.
fn path_object(out: &mut String, p: &tmo_core::model::PathItem, height: i32, page: &mut PageOut) {
    use tmo_core::path::{Path, Seg};
    let Ok(path) = Path::parse(&p.shape.d) else {
        return;
    };
    let shape = &p.shape;
    if let Some(f) = &shape.fill {
        fill(out, f, page);
    }
    if let Some(s) = &shape.stroke {
        let (_, _, _, a) = rgba(s);
        set_color(out, s, true);
        if a < 1.0 && shape.fill.is_none() {
            let k = alpha_key(a);
            page.alphas.insert(k);
            let _ = writeln!(out, "/GA{k} gs");
        }
        let _ = writeln!(out, "{} w 1 J 1 j", num(pt(shape.line_width())));
    }
    let x = |v: i32| num(pt(p.x + v));
    let y = |v: i32| num(pt(height - p.y - v));
    for seg in path.cubic().segs {
        let _ = match seg {
            Seg::Move(a, b) => writeln!(out, "{} {} m", x(a), y(b)),
            Seg::Line(a, b) => writeln!(out, "{} {} l", x(a), y(b)),
            Seg::Cubic(a, b, c, d, e, f) => writeln!(
                out,
                "{} {} {} {} {} {} c",
                x(a),
                y(b),
                x(c),
                y(d),
                x(e),
                y(f)
            ),
            Seg::Quad(..) => Ok(()),
            Seg::Close => writeln!(out, "h"),
        };
    }
    let op = match (shape.fill.is_some(), shape.stroke.is_some(), shape.even_odd) {
        (true, true, false) => "B",
        (true, true, true) => "B*",
        (true, false, false) => "f",
        (true, false, true) => "f*",
        (false, true, _) => "S",
        (false, false, _) => "n",
    };
    out.push_str(op);
    out.push('\n');
}

fn fill(out: &mut String, color: &str, page: &mut PageOut) {
    let (_, _, _, a) = rgba(color);
    set_color(out, color, false);
    // The same color for strokes, used by synthetic bold.
    set_color(out, color, true);
    if a < 1.0 {
        let k = alpha_key(a);
        page.alphas.insert(k);
        let _ = writeln!(out, "/GA{k} gs");
    }
}

struct Ctx<'a, 'f> {
    faces: &'a BTreeMap<u32, Face<'f>>,
    texts: &'a Texts<'a>,
    codes: &'a mut BTreeMap<u32, Codes>,
    /// Glyphs drawn as shapes: (font, glyph) → form XObject number.
    shapes: &'a mut BTreeMap<(u32, u16), u32>,
    w: &'a mut Writer,
    actual_text: bool,
}

/// Draws glyph runs that share a baseline as one text object, left to
/// right, the way PDF readers expect a line: each run starts with one
/// `Tm`, and inside a run the pen follows the font's advances with small
/// `TJ` corrections (and `Ts` for marks raised or lowered), so readers see
/// continuous text and can find words and lines.
fn text_object(
    out: &mut String,
    runs: &[&GlyphItem],
    height: i32,
    page: &mut PageOut,
    cx: &mut Ctx,
) {
    let mut runs = runs.to_vec();
    runs.sort_by_key(|g| g.x + g.glyphs.first().map_or(0, |&(_, gx, _)| gx));
    out.push_str("q\nBT\n");
    let mut color = String::new();
    let mut bold = 0;
    // Shapes to draw after the text object: (color, drawing operators).
    let mut after: Vec<(String, String)> = Vec::new();
    for g in runs {
        let mut shapes = String::new();
        let Some(face) = cx.faces.get(&g.font) else {
            continue;
        };
        let labels = match g.block.as_deref() {
            Some(b) => match (cx.texts.chars.get(b), cx.texts.starts.get(b)) {
                (Some(chars), Some(starts)) => run_texts(g, chars, starts, face),
                _ => vec![None; g.glyphs.len()],
            },
            None => vec![None; g.glyphs.len()],
        };
        let codes = cx.codes.entry(g.font).or_default();
        page.fonts.insert(g.font);
        if color != g.color {
            let (_, _, _, a) = rgba(&g.color);
            fill(out, &g.color, page);
            if a >= 1.0 && rgba(&color).3 < 1.0 && !color.is_empty() {
                page.alphas.insert(255);
                out.push_str("/GA255 gs\n");
            }
            color = g.color.clone();
        }
        let size = pt(g.size);
        let upem = face.units_per_em() as f64;
        let x0 = pt(g.x + g.glyphs.first().map_or(0, |&(_, gx, _)| gx));
        // Synthetic bold: fill and stroke the outlines.
        if g.bold != bold {
            match g.bold {
                0 => out.push_str("0 Tr\n"),
                w => {
                    let _ = writeln!(out, "{} w 1 j 2 Tr", num(pt(w)));
                }
            }
            bold = g.bold;
        }
        let slant = f64::from(g.slant) / 1000.0;
        let _ = writeln!(
            out,
            "/F{} {} Tf\n0 Ts\n1 0 {} 1 {} {} Tm",
            g.font,
            num(size),
            num6(slant),
            num(x0),
            num(pt(height - g.y))
        );
        let mut pen = x0;
        let mut rise = 0;
        let mut tj = String::from("[");
        for (&(gid, gx, gy), label) in g.glyphs.iter().zip(labels) {
            // Glyphs without text of their own (Arabic dots and marks,
            // bullets, page numbers) are drawn as shapes after the text,
            // so they never show up in copied text.
            let Some(label) = label else {
                let k = size / upem;
                if !cx.shapes.contains_key(&(g.font, gid)) {
                    let id = cx.w.alloc();
                    cx.shapes.insert((g.font, gid), id);
                }
                page.xobjects.insert((g.font, gid));
                let _ = write!(
                    shapes,
                    "q\n{} 0 {} {} {} {} cm\n/G{}_{gid} Do\nQ\n",
                    num6(k),
                    num6(k * slant),
                    num6(k),
                    num(pt(g.x + gx)),
                    num(pt(height - g.y - gy)),
                    g.font
                );
                continue;
            };
            let label = Some(label);
            if -gy != rise {
                if tj.len() > 1 {
                    tj.push_str("] TJ\n");
                    out.push_str(&tj);
                    tj = String::from("[");
                }
                rise = -gy;
                let _ = writeln!(out, "{} Ts", num(pt(rise)));
            }
            let target = pt(g.x + gx);
            let shift = target - pen;
            if shift.abs() > 0.0005 {
                let _ = write!(tj, "{} ", num(-shift * 1000.0 / size));
            }
            let code = codes.code(gid, label);
            let _ = write!(tj, "<{code:04X}>");
            let adv = face.glyph_hor_advance(GlyphId(gid)).unwrap_or(0) as f64;
            // The pen moves by the width written in /W, rounded the same way.
            pen = target + (adv * 1000.0 / upem).round() * size / 1000.0;
        }
        if tj.len() > 1 {
            tj.push_str("] TJ\n");
            out.push_str(&tj);
        }
        if !shapes.is_empty() {
            after.push((g.color.clone(), shapes));
        }
    }
    out.push_str("ET\nQ\n");
    for (color, shapes) in after {
        out.push_str("q\n");
        fill(out, &color, page);
        out.push_str(&shapes);
        out.push_str("Q\n");
    }
}

fn num6(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A glyph outline as PDF path operators, in font units.
struct PathSink {
    out: String,
    cur: (f32, f32),
}

impl ttf_parser::OutlineBuilder for PathSink {
    fn move_to(&mut self, x: f32, y: f32) {
        let _ = writeln!(self.out, "{} {} m", num(x as f64), num(y as f64));
        self.cur = (x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let _ = writeln!(self.out, "{} {} l", num(x as f64), num(y as f64));
        self.cur = (x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x0, y0) = self.cur;
        let c1 = (x0 + 2.0 / 3.0 * (x1 - x0), y0 + 2.0 / 3.0 * (y1 - y0));
        let c2 = (x + 2.0 / 3.0 * (x1 - x), y + 2.0 / 3.0 * (y1 - y));
        self.curve_to(c1.0, c1.1, c2.0, c2.1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let _ = writeln!(
            self.out,
            "{} {} {} {} {} {} c",
            num(x1 as f64),
            num(y1 as f64),
            num(x2 as f64),
            num(y2 as f64),
            num(x as f64),
            num(y as f64)
        );
        self.cur = (x, y);
    }
    fn close(&mut self) {
        self.out.push_str("h\n");
    }
}

fn write_shape(w: &mut Writer, obj: u32, face: &Face<'_>, gid: u16) {
    let mut sink = PathSink {
        out: String::new(),
        cur: (0.0, 0.0),
    };
    let bbox = face.outline_glyph(GlyphId(gid), &mut sink);
    if !sink.out.is_empty() {
        sink.out.push_str("f\n");
    }
    let b = bbox.unwrap_or(ttf_parser::Rect {
        x_min: 0,
        y_min: 0,
        x_max: 0,
        y_max: 0,
    });
    w.stream(
        obj,
        &format!(
            "/Type /XObject /Subtype /Form /BBox [{} {} {} {}] /Resources << >>",
            b.x_min, b.y_min, b.x_max, b.y_max
        ),
        sink.out.as_bytes(),
        true,
    );
}

fn page_content(
    items: &[Item],
    height: i32,
    lines: &[TextLine],
    tree: &mut Tree,
    page_index: usize,
    cx: &mut Ctx,
) -> PageOut {
    let mut page = PageOut {
        content: String::with_capacity(64 * 1024),
        xobjects: BTreeSet::new(),
        parents: Vec::new(),
        alphas: BTreeSet::new(),
        fonts: BTreeSet::new(),
        images: BTreeSet::new(),
    };
    // Runs of the same line are drawn together inside one marked-content
    // sequence.
    let mut line_runs: Vec<((&str, i32), Vec<&GlyphItem>)> = Vec::new();
    let mut line_at: HashMap<(&str, i32), usize> = HashMap::new();
    let mut order: Vec<Option<usize>> = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Item::Glyphs(g) if g.block.is_some() => {
                let key = (g.block.as_deref().unwrap_or_default(), g.y);
                match line_at.get(&key) {
                    Some(&i) => {
                        line_runs[i].1.push(g);
                        order.push(None);
                    }
                    None => {
                        line_at.insert(key, line_runs.len());
                        order.push(Some(line_runs.len()));
                        line_runs.push((key, vec![g]));
                    }
                }
            }
            _ => order.push(None),
        }
    }

    let mut out = String::new();
    for (item, slot) in items.iter().zip(&order) {
        match item {
            // Clickable areas are annotations, not drawing.
            Item::Link(_) | Item::Field(_) => {}
            Item::Rect(r) => {
                out.push_str("/Artifact BMC\nq\n");
                fill(&mut out, &r.fill, &mut page);
                let _ = writeln!(
                    out,
                    "{} {} {} {} re f\nQ\nEMC",
                    num(pt(r.x)),
                    num(pt(height - r.y - r.h)),
                    num(pt(r.w)),
                    num(pt(r.h))
                );
            }
            Item::Glyphs(g) if g.block.is_none() => {
                out.push_str("/Artifact BMC\n");
                text_object(&mut out, &[g], height, &mut page, cx);
                out.push_str("EMC\n");
            }
            Item::Glyphs(_) => {
                let Some(i) = slot else { continue };
                let ((block, baseline), runs) = &line_runs[*i];
                let actual = lines
                    .iter()
                    .find(|l| l.block == *block && l.baseline == *baseline)
                    .map(|l| l.text.trim_end_matches('\n').to_owned());
                match tree.by_block.get(*block) {
                    Some(&elem) => {
                        let mcid = page.parents.len() as u32;
                        page.parents.push(elem);
                        tree.elems[elem].kids.push(Kid::Mcr {
                            page: page_index,
                            mcid,
                        });
                        let _ = write!(out, "/Span << /MCID {mcid}");
                        if let Some(a) = actual.as_ref().filter(|_| cx.actual_text) {
                            let _ = write!(out, " /ActualText {}", text(a));
                        }
                        out.push_str(" >> BDC\n");
                    }
                    None => out.push_str("/Artifact BMC\n"),
                }
                text_object(&mut out, runs, height, &mut page, cx);
                out.push_str("EMC\n");
            }
            Item::Image(img) => {
                let elem = img
                    .block
                    .as_ref()
                    .and_then(|b| tree.by_block.get(b))
                    .copied();
                match elem {
                    Some(elem) => {
                        let mcid = page.parents.len() as u32;
                        page.parents.push(elem);
                        tree.elems[elem].kids.push(Kid::Mcr {
                            page: page_index,
                            mcid,
                        });
                        let _ = writeln!(out, "/Figure << /MCID {mcid} >> BDC");
                    }
                    None => out.push_str("/Artifact BMC\n"),
                }
                page.images.insert(img.image);
                let turn = img.rotate.rem_euclid(360);
                if turn == 0 {
                    let _ = writeln!(
                        out,
                        "q {} 0 0 {} {} {} cm /Im{} Do Q\nEMC",
                        num(pt(img.w)),
                        num(pt(img.h)),
                        num(pt(img.x)),
                        num(pt(height - img.y - img.h)),
                        img.image
                    );
                } else {
                    // Clockwise on the page is counter-clockwise in PDF's
                    // upward y: move to the centre, turn, then draw the
                    // unit square scaled about it.
                    let (sin, cos) = (-f64::from(turn)).to_radians().sin_cos();
                    let _ = writeln!(
                        out,
                        "q 1 0 0 1 {} {} cm {} {} {} {} 0 0 cm {} 0 0 {} {} {} cm /Im{} Do Q\nEMC",
                        num(pt(img.x) + pt(img.w) / 2.0),
                        num(pt(height - img.y) - pt(img.h) / 2.0),
                        num6(cos),
                        num6(sin),
                        num6(-sin),
                        num6(cos),
                        num(pt(img.w)),
                        num(pt(img.h)),
                        num(-pt(img.w) / 2.0),
                        num(-pt(img.h) / 2.0),
                        img.image
                    );
                }
            }
            Item::Path(p) => {
                let elem = p.block.as_ref().and_then(|b| tree.by_block.get(b)).copied();
                match elem {
                    Some(elem) => {
                        let mcid = page.parents.len() as u32;
                        page.parents.push(elem);
                        tree.elems[elem].kids.push(Kid::Mcr {
                            page: page_index,
                            mcid,
                        });
                        let _ = writeln!(out, "/Figure << /MCID {mcid} >> BDC");
                    }
                    None => out.push_str("/Artifact BMC\n"),
                }
                out.push_str("q\n");
                path_object(&mut out, p, height, &mut page);
                out.push_str("Q\nEMC\n");
            }
        }
    }
    page.content = out;
    page
}

// ---------------------------------------------------------------------------
// Images
// ---------------------------------------------------------------------------

/// Pixels decoded from a PNG or WebP file: gray or RGB, plus alpha.
struct Pixels {
    width: u32,
    height: u32,
    /// 1 (gray) or 3 (RGB) bytes per pixel.
    channels: u8,
    color: Vec<u8>,
    alpha: Option<Vec<u8>>,
}

/// Splits interleaved pixels into colour and alpha (dropped when opaque).
fn split_alpha(width: u32, height: u32, data: Vec<u8>, channels: u8, has_alpha: bool) -> Pixels {
    if !has_alpha {
        return Pixels {
            width,
            height,
            channels,
            color: data,
            alpha: None,
        };
    }
    let step = channels as usize + 1;
    let mut color = Vec::with_capacity(data.len() / step * channels as usize);
    let mut alpha = Vec::with_capacity(data.len() / step);
    for px in data.chunks_exact(step) {
        color.extend_from_slice(&px[..channels as usize]);
        alpha.push(px[channels as usize]);
    }
    let opaque = alpha.iter().all(|&a| a == 255);
    Pixels {
        width,
        height,
        channels,
        color,
        alpha: (!opaque).then_some(alpha),
    }
}

/// The decoders get a memory budget derived from the size limits that
/// document validation already enforces.
const DECODE_LIMIT: usize = (tmo_core::image::MAX_PIXELS as usize) * 4 + (1 << 20);

fn decode_png(data: &[u8]) -> Option<Pixels> {
    let limits = png::Limits {
        bytes: DECODE_LIMIT,
    };
    let mut dec = png::Decoder::new_with_limits(std::io::Cursor::new(data), limits);
    // Palette, low bit depths and tRNS become 8-bit gray/RGB with alpha.
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let (channels, alpha) = match info.color_type {
        png::ColorType::Grayscale => (1, false),
        png::ColorType::GrayscaleAlpha => (1, true),
        png::ColorType::Rgb => (3, false),
        png::ColorType::Rgba => (3, true),
        png::ColorType::Indexed => return None,
    };
    Some(split_alpha(info.width, info.height, buf, channels, alpha))
}

fn decode_webp(data: &[u8]) -> Option<Pixels> {
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(data)).ok()?;
    dec.set_memory_limit(DECODE_LIMIT);
    let (width, height) = dec.dimensions();
    let alpha = dec.has_alpha();
    let mut buf = vec![0; dec.output_buffer_size()?];
    dec.read_image(&mut buf).ok()?;
    Some(split_alpha(width, height, buf, 3, alpha))
}

/// Writes an image XObject (and its soft mask). JPEG data is embedded as
/// is; PNG and WebP are decoded and stored losslessly. An image that does
/// not decode becomes a light grey pixel, so the page still opens.
fn write_image(w: &mut Writer, obj: u32, data: &[u8]) {
    use tmo_core::image::{image_info, ImageFormat};
    let info = image_info(data);
    if let Some(i) = info.filter(|i| i.format == ImageFormat::Jpeg) {
        let (space, decode) = match i.components {
            1 => ("/DeviceGray", ""),
            // Adobe-style CMYK JPEGs store inverted values.
            4 => ("/DeviceCMYK", " /Decode [1 0 1 0 1 0 1 0]"),
            _ => ("/DeviceRGB", ""),
        };
        w.stream(
            obj,
            &format!(
                "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {space} \
                 /BitsPerComponent 8{decode} /Filter /DCTDecode",
                i.width, i.height
            ),
            data,
            false,
        );
        return;
    }
    let pixels = match info.map(|i| i.format) {
        Some(ImageFormat::Png) => decode_png(data),
        Some(ImageFormat::Webp) => decode_webp(data),
        _ => None,
    };
    let p = pixels.unwrap_or(Pixels {
        width: 1,
        height: 1,
        channels: 1,
        color: vec![0xE0],
        alpha: None,
    });
    let smask = p.alpha.as_ref().map(|alpha| {
        let m = w.alloc();
        w.stream(
            m,
            &format!(
                "/Type /XObject /Subtype /Image /Width {} /Height {} \
                 /ColorSpace /DeviceGray /BitsPerComponent 8",
                p.width, p.height
            ),
            alpha,
            true,
        );
        m
    });
    let space = if p.channels == 1 {
        "/DeviceGray"
    } else {
        "/DeviceRGB"
    };
    let mask = smask.map_or(String::new(), |m| format!(" /SMask {m} 0 R"));
    w.stream(
        obj,
        &format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {space} \
             /BitsPerComponent 8{mask}",
            p.width, p.height
        ),
        &p.color,
        true,
    );
}

// ---------------------------------------------------------------------------
// Outline (bookmarks)
// ---------------------------------------------------------------------------

struct OutlineNode {
    entry: usize,
    obj: u32,
    children: Vec<usize>,
    parent: Option<usize>,
}

fn write_outline(
    w: &mut Writer,
    root: u32,
    entries: &[OutlineEntry],
    page_objs: &[u32],
    heights: &[i32],
) {
    let mut nodes: Vec<OutlineNode> = Vec::new();
    let mut top: Vec<usize> = Vec::new();
    let mut stack: Vec<(u8, usize)> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        while stack.last().is_some_and(|&(l, _)| l >= e.level) {
            stack.pop();
        }
        let parent = stack.last().map(|&(_, n)| n);
        let n = nodes.len();
        nodes.push(OutlineNode {
            entry: i,
            obj: w.alloc(),
            children: Vec::new(),
            parent,
        });
        match parent {
            Some(p) => nodes[p].children.push(n),
            None => top.push(n),
        }
        stack.push((e.level, n));
    }
    fn count(nodes: &[OutlineNode], n: usize) -> usize {
        nodes[n].children.iter().map(|&c| 1 + count(nodes, c)).sum()
    }
    let siblings = |n: usize| -> &Vec<usize> {
        match nodes[n].parent {
            Some(p) => &nodes[p].children,
            None => &top,
        }
    };
    for n in 0..nodes.len() {
        let e = &entries[nodes[n].entry];
        let sib = siblings(n);
        let pos = sib.iter().position(|&s| s == n).unwrap_or(0);
        let parent = nodes[n].parent.map_or(root, |p| nodes[p].obj);
        let mut d = format!(
            "<< /Title {} /Parent {parent} 0 R /Dest [{} 0 R /XYZ 0 {} null]",
            text(&e.text),
            page_objs[e.page],
            num(pt(heights[e.page] - e.top) + 6.0)
        );
        if pos > 0 {
            let _ = write!(d, " /Prev {} 0 R", nodes[sib[pos - 1]].obj);
        }
        if let Some(&next) = sib.get(pos + 1) {
            let _ = write!(d, " /Next {} 0 R", nodes[next].obj);
        }
        if let (Some(&f), Some(&l)) = (nodes[n].children.first(), nodes[n].children.last()) {
            let _ = write!(
                d,
                " /First {} 0 R /Last {} 0 R /Count {}",
                nodes[f].obj,
                nodes[l].obj,
                count(&nodes, n)
            );
        }
        d.push_str(" >>");
        let obj = nodes[n].obj;
        w.obj(obj, &d);
    }
    let total = top.len() + top.iter().map(|&t| count(&nodes, t)).sum::<usize>();
    let first = top.first().map_or(0, |&t| nodes[t].obj);
    let last = top.last().map_or(0, |&t| nodes[t].obj);
    w.obj(
        root,
        &format!("<< /Type /Outlines /First {first} 0 R /Last {last} 0 R /Count {total} >>"),
    );
}

// ---------------------------------------------------------------------------
// The document
// ---------------------------------------------------------------------------

/// `2026-12-12` or `2026-12-12T10:30:00Z` → `D:20261212103000Z`.
fn pdf_date(s: &str) -> Option<String> {
    let digits: String = s.chars().filter(char::is_ascii_digit).take(14).collect();
    (digits.len() >= 8).then(|| format!("D:{digits}"))
}

/// A PDF name for any text: characters outside the regular ones as #xx.
fn pdf_name(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._+".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "#{b:02X}");
        }
    }
    out
}

/// `[r g b]` for a `#RRGGBB` color.
fn rgb_array(color: &str) -> String {
    let hex = color.trim_start_matches('#');
    let c = |i: usize| {
        u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0) as f64 / 255.0
    };
    format!("[{} {} {}]", num(c(0)), num(c(2)), num(c(4)))
}

/// Writes the document's annotations as PDF annotations; returns the
/// objects on each page.
fn annotations(
    doc: &Document,
    layout: &tmo_core::model::Layout,
    page_objs: &[(u32, u32)],
    w: &mut Writer,
) -> Vec<Vec<u32>> {
    use tmo_core::AnnotationKind;
    let mut per_page: Vec<Vec<u32>> = vec![Vec::new(); layout.pages.len()];
    let objs: HashMap<&str, u32> = doc
        .annotations
        .iter()
        .map(|a| (a.id.as_str(), w.alloc()))
        .collect();
    // Where each annotation went, for replies.
    let mut placed: HashMap<&str, (usize, [f64; 4])> = HashMap::new();
    let mut ordered: Vec<&tmo_core::Annotation> = doc.annotations.iter().collect();
    // Answers after what they answer.
    ordered.sort_by_key(|a| a.reply_to.is_some());
    for a in ordered {
        let obj = objs[a.id.as_str()];
        let (page, rect, boxes) = match a.reply_to.as_deref().and_then(|r| placed.get(r)) {
            Some(&(page, rect)) => (page, rect, Vec::new()),
            None => {
                let boxes = tmo_core::extras::text_boxes(layout, &a.block, a.range);
                let Some(first) = boxes.first() else { continue };
                let page = first.page;
                let h = layout.pages[page].height;
                let on_page: Vec<_> = boxes.iter().filter(|b| b.page == page).collect();
                let x0 = on_page.iter().map(|b| b.x).min().unwrap_or(0);
                let x1 = on_page.iter().map(|b| b.x + b.w).max().unwrap_or(0);
                let y0 = on_page.iter().map(|b| b.y).min().unwrap_or(0);
                let y1 = on_page.iter().map(|b| b.y + b.h).max().unwrap_or(0);
                let rect = [pt(x0), pt(h - y1), pt(x1), pt(h - y0)];
                let quads: Vec<[f64; 8]> = on_page
                    .iter()
                    .map(|b| {
                        let (l, r) = (pt(b.x), pt(b.x + b.w));
                        let (t, bo) = (pt(h - b.y), pt(h - b.y - b.h));
                        [l, t, r, t, l, bo, r, bo]
                    })
                    .collect();
                (page, rect, quads)
            }
        };
        placed.insert(a.id.as_str(), (page, rect));
        let subtype = match (a.kind, a.reply_to.is_some()) {
            (_, true) | (AnnotationKind::Note, _) => "Text",
            (AnnotationKind::Highlight, _) => "Highlight",
            (AnnotationKind::Underline, _) => "Underline",
            (AnnotationKind::Strike, _) => "StrikeOut",
        };
        let color = a.color.clone().unwrap_or_else(|| {
            if a.kind == AnnotationKind::Note {
                "#FFD54F".into()
            } else {
                "#FFF176".into()
            }
        });
        let r = if subtype == "Text" {
            // A note icon at the end of the text's first line.
            let x = rect[2];
            [x, rect[3] - 18.0, x + 18.0, rect[3]]
        } else {
            rect
        };
        let mut d = format!(
            "<< /Type /Annot /Subtype /{subtype} /Rect [{} {} {} {}] /P {} 0 R /NM {} /C {} /F 4",
            num(r[0]),
            num(r[1]),
            num(r[2]),
            num(r[3]),
            page_objs[page].0,
            text(&a.id),
            rgb_array(&color)
        );
        if !a.text.is_empty() {
            let _ = write!(d, " /Contents {}", text(&a.text));
        }
        if let Some(author) = &a.author {
            let _ = write!(d, " /T {}", text(author));
        }
        if let Some(date) = a.date.as_deref().and_then(pdf_date) {
            let _ = write!(d, " /M ({date})");
        }
        if subtype == "Text" {
            d.push_str(" /Name /Comment");
        } else {
            let q: Vec<String> = boxes.iter().flatten().map(|v| num(*v)).collect();
            let _ = write!(d, " /QuadPoints [{}]", q.join(" "));
        }
        if let Some(parent) = a.reply_to.as_deref().and_then(|r| objs.get(r)) {
            let _ = write!(d, " /IRT {parent} 0 R /RT /R");
        }
        d.push_str(" >>");
        w.obj(obj, &d);
        per_page[page].push(obj);
    }
    per_page
}

/// Link annotations for the link areas of each page, as direct objects: a
/// URL opens with the reader's consent; `#id` goes to the block's place.
fn links(layout: &tmo_core::model::Layout, page_objs: &[(u32, u32)]) -> Vec<Vec<String>> {
    use tmo_core::model::Item;
    // Where each block starts: page and top.
    let mut starts: HashMap<&str, (usize, i32)> = HashMap::new();
    for (p, page) in layout.pages.iter().enumerate() {
        for item in &page.items {
            let at = match item {
                Item::Glyphs(g) => g.block.as_deref().map(|b| (b, g.y - g.size)),
                Item::Image(i) => i.block.as_deref().map(|b| (b, i.y)),
                _ => None,
            };
            if let Some((b, top)) = at {
                starts.entry(b).or_insert((p, top));
            }
        }
    }
    layout
        .pages
        .iter()
        .map(|page| {
            let h = page.height;
            page.items
                .iter()
                .filter_map(|item| {
                    let Item::Link(l) = item else { return None };
                    let rect = format!(
                        "[{} {} {} {}]",
                        num(pt(l.x)),
                        num(pt(h - l.y - l.h)),
                        num(pt(l.x + l.w)),
                        num(pt(h - l.y))
                    );
                    let target = if let Some(id) = l.href.strip_prefix('#') {
                        let &(p, top) = starts.get(id)?;
                        let ph = layout.pages[p].height;
                        format!(
                            "/Dest [{} 0 R /XYZ null {} null]",
                            page_objs[p].0,
                            num(pt(ph - top + 600))
                        )
                    } else {
                        let lower = l.href.to_ascii_lowercase();
                        let ok = ["https://", "http://", "mailto:"]
                            .iter()
                            .any(|s| lower.starts_with(s));
                        if !ok {
                            return None;
                        }
                        format!("/A << /S /URI /URI ({}) >>", uri_string(&l.href))
                    };
                    Some(format!(
                        "<< /Type /Annot /Subtype /Link /Rect {rect} /Border [0 0 0] /F 4 {target} >>"
                    ))
                })
                .collect()
        })
        .collect()
}

/// Form fields as widget annotations, with the values filled in. Returns
/// the widgets of each page and every field object for the AcroForm.
fn form_widgets(
    doc: &Document,
    layout: &tmo_core::model::Layout,
    page_objs: &[(u32, u32)],
    looks: &BTreeMap<String, Vec<GlyphItem>>,
    cx: &mut Ctx,
) -> (Vec<Vec<u32>>, Vec<u32>) {
    let mut per_page: Vec<Vec<u32>> = vec![Vec::new(); layout.pages.len()];
    let mut all = Vec::new();
    let mut fields: HashMap<&str, &Block> = HashMap::new();
    doc.content.for_each_block(|b| {
        if matches!(b, Block::Field { .. }) {
            fields.insert(b.id(), b);
        }
    });
    let right = doc.manifest.dir == tmo_core::model::Direction::Rtl;
    for (p, page) in layout.pages.iter().enumerate() {
        for item in &page.items {
            let Item::Field(f) = item else { continue };
            let Some(Block::Field {
                name,
                field,
                label,
                options,
                required,
                max_length,
                ..
            }) = fields.get(f.block.as_str())
            else {
                continue;
            };
            let obj = cx.w.alloc();
            let rect = format!(
                "[{} {} {} {}]",
                num(pt(f.x)),
                num(pt(page.height - f.y - f.h)),
                num(pt(f.x + f.w)),
                num(pt(page.height - f.y))
            );
            let value = doc.form.get(name);
            let mut d = format!(
                "<< /Type /Annot /Subtype /Widget /Rect {rect} /F 4 /P {} 0 R /T {} /TU {}",
                page_objs[p].0,
                text(name),
                text(label)
            );
            let mut flags: u32 = if *required { 2 } else { 0 };
            match field {
                FieldKind::Text | FieldKind::Multiline => {
                    if *field == FieldKind::Multiline {
                        flags |= 1 << 12;
                    }
                    let _ = write!(
                        d,
                        " /FT /Tx /DA (/Helv 0 Tf 0 g) /Q {}",
                        if right { 2 } else { 0 }
                    );
                    if let Some(m) = max_length {
                        let _ = write!(d, " /MaxLen {m}");
                    }
                    if let Some(FormValue::Text(t)) = value {
                        let _ = write!(d, " /V {}", text(t));
                    }
                    appearance(&mut d, f, looks.get(&f.block), cx);
                }
                FieldKind::Choice => {
                    flags |= 1 << 17;
                    let opts: Vec<String> = options.iter().map(|o| text(o)).collect();
                    let _ = write!(d, " /FT /Ch /DA (/Helv 0 Tf 0 g) /Opt [{}]", opts.join(" "));
                    if let Some(FormValue::Text(t)) =
                        value.filter(|v| !matches!(v, FormValue::Text(t) if t.is_empty()))
                    {
                        let _ = write!(d, " /V {}", text(t));
                    }
                    appearance(&mut d, f, looks.get(&f.block), cx);
                }
                FieldKind::Checkbox => {
                    let on = matches!(value, Some(FormValue::Bool(true)));
                    let (cw, ch) = (pt(f.w), pt(f.h));
                    let yes = cx.w.alloc();
                    let off = cx.w.alloc();
                    let cross = format!(
                        "q 0 G {} w {} {} m {} {} l S {} {} m {} {} l S Q",
                        num(cw / 10.0),
                        num(cw * 0.2),
                        num(ch * 0.2),
                        num(cw * 0.8),
                        num(ch * 0.8),
                        num(cw * 0.2),
                        num(ch * 0.8),
                        num(cw * 0.8),
                        num(ch * 0.2)
                    );
                    let bbox = format!("/BBox [0 0 {} {}]", num(cw), num(ch));
                    cx.w.stream(
                        yes,
                        &format!("/Type /XObject /Subtype /Form {bbox}"),
                        cross.as_bytes(),
                        true,
                    );
                    cx.w.stream(
                        off,
                        &format!("/Type /XObject /Subtype /Form {bbox}"),
                        b"",
                        true,
                    );
                    let state = if on { "Yes" } else { "Off" };
                    let _ = write!(
                        d,
                        " /FT /Btn /V /{state} /AS /{state} /AP << /N << /Yes {yes} 0 R /Off {off} 0 R >> >>"
                    );
                }
            }
            let _ = write!(d, " /Ff {flags} >>");
            cx.w.obj(obj, &d);
            per_page[p].push(obj);
            all.push(obj);
        }
    }
    (per_page, all)
}

/// The look of a text or choice field: its answer drawn with the glyphs
/// the layout engine shaped (as outlines, clipped to the box), or nothing
/// when it is empty. Readers show this instead of drawing the answer with
/// a font of their own.
fn appearance(
    d: &mut String,
    f: &tmo_core::model::FieldItem,
    runs: Option<&Vec<GlyphItem>>,
    cx: &mut Ctx,
) {
    let (bw, bh) = (pt(f.w), pt(f.h));
    let mut used: BTreeSet<(u32, u16)> = BTreeSet::new();
    let mut alphas: BTreeSet<u8> = BTreeSet::new();
    let mut out = String::from("/Tx BMC\n");
    if let Some(runs) = runs.filter(|r| !r.is_empty()) {
        let _ = writeln!(out, "q\n0 0 {} {} re W n", num(bw), num(bh));
        for g in runs {
            let Some(face) = cx.faces.get(&g.font) else {
                continue;
            };
            let k = pt(g.size) / face.units_per_em() as f64;
            let (_, _, _, a) = rgba(&g.color);
            out.push_str("q\n");
            set_color(&mut out, &g.color, false);
            if a < 1.0 {
                let key = alpha_key(a);
                alphas.insert(key);
                let _ = writeln!(out, "/GA{key} gs");
            }
            for &(gid, gx, gy) in &g.glyphs {
                if !cx.shapes.contains_key(&(g.font, gid)) {
                    let id = cx.w.alloc();
                    cx.shapes.insert((g.font, gid), id);
                }
                used.insert((g.font, gid));
                let _ = write!(
                    out,
                    "q\n{} 0 0 {} {} {} cm\n/G{}_{gid} Do\nQ\n",
                    num6(k),
                    num6(k),
                    num(pt(g.x + gx)),
                    num(pt(f.h - g.y - gy)),
                    g.font
                );
            }
            out.push_str("Q\n");
        }
        out.push_str("Q\n");
    }
    out.push_str("EMC");
    let mut res = String::from("<<");
    if !used.is_empty() {
        res.push_str(" /XObject <<");
        for (font, gid) in &used {
            let _ = write!(res, " /G{font}_{gid} {} 0 R", cx.shapes[&(*font, *gid)]);
        }
        res.push_str(" >>");
    }
    if !alphas.is_empty() {
        res.push_str(" /ExtGState <<");
        for a in &alphas {
            let v = num(*a as f64 / 255.0);
            let _ = write!(res, " /GA{a} << /ca {v} /CA {v} >>");
        }
        res.push_str(" >>");
    }
    res.push_str(" >>");
    let obj = cx.w.alloc();
    cx.w.stream(
        obj,
        &format!(
            "/Type /XObject /Subtype /Form /BBox [0 0 {} {}] /Resources {res}",
            num(bw),
            num(bh)
        ),
        out.as_bytes(),
        true,
    );
    let _ = write!(d, " /AP << /N {obj} 0 R >>");
}

/// A URL as a PDF string of 7-bit ASCII: other bytes percent-encoded,
/// parentheses and backslashes escaped.
fn uri_string(url: &str) -> String {
    let mut out = String::new();
    for b in url.trim().bytes() {
        match b {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            0x21..=0x7E => out.push(b as char),
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

/// Exports a fixed document to PDF.
pub fn to_pdf(doc: &Document, opts: &PdfOptions<'_>) -> Result<Vec<u8>> {
    let layout = doc.layout.as_ref().ok_or(PdfError::NotFixed)?;
    let layers = tmo_render::text_layers(doc)?;
    let outline = tmo_render::outline(doc)?;
    let mut faces = BTreeMap::new();
    for (&id, data) in &doc.fonts {
        faces.insert(id, Face::parse(data, 0).map_err(|_| PdfError::BadFont(id))?);
    }
    // The fonts of the shaped answers come after the document's own, and
    // their runs are renumbered to match.
    let mut looks: BTreeMap<String, Vec<GlyphItem>> = BTreeMap::new();
    if let Some(fl) = opts.fields {
        let first = doc.fonts.keys().max().map_or(1, |m| m + 1);
        for (i, data) in fl.fonts.iter().enumerate() {
            let id = first + i as u32;
            faces.insert(id, Face::parse(data, 0).map_err(|_| PdfError::BadFont(id))?);
        }
        for (block, runs) in &fl.runs {
            let runs = runs
                .iter()
                .filter(|g| (g.font as usize) < fl.fonts.len())
                .map(|g| GlyphItem {
                    font: first + g.font,
                    block: None,
                    ..g.clone()
                })
                .collect();
            looks.insert(block.clone(), runs);
        }
    }

    let mut w = Writer::new();
    let catalog = w.alloc();
    let pages_root = w.alloc();
    let info = w.alloc();
    let struct_root = w.alloc();
    let parent_tree = w.alloc();

    let fonts: BTreeMap<u32, FontObjs> = doc
        .fonts
        .keys()
        .map(|&id| {
            (
                id,
                FontObjs {
                    type0: w.alloc(),
                    cid: w.alloc(),
                    descriptor: w.alloc(),
                    file: w.alloc(),
                    to_unicode: w.alloc(),
                    cid_to_gid: w.alloc(),
                },
            )
        })
        .collect();
    let image_objs: BTreeMap<u32, u32> = doc.images.keys().map(|&id| (id, w.alloc())).collect();
    let page_objs: Vec<(u32, u32)> = layout
        .pages
        .iter()
        .map(|_| (w.alloc(), w.alloc()))
        .collect();

    let mut tree = Tree {
        elems: Vec::new(),
        by_block: HashMap::new(),
    };
    let root_elem = tree.add("Document", None, &mut w);
    tree.blocks(&doc.content.blocks, root_elem, &mut w);

    // Annotations: readers' comments and highlights, on the pages their
    // text is on.
    let annots = annotations(doc, layout, &page_objs, &mut w);
    let link_annots = links(layout, &page_objs);
    let texts = texts(doc);
    let mut codes: BTreeMap<u32, Codes> = BTreeMap::new();
    let mut shapes: BTreeMap<(u32, u16), u32> = BTreeMap::new();
    let (widgets, form_fields) = {
        let mut cx = Ctx {
            faces: &faces,
            texts: &texts,
            codes: &mut codes,
            shapes: &mut shapes,
            w: &mut w,
            actual_text: opts.actual_text,
        };
        form_widgets(doc, layout, &page_objs, &looks, &mut cx)
    };
    let helv = if form_fields.is_empty() {
        None
    } else {
        let o = w.alloc();
        w.obj(
            o,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        );
        Some(o)
    };

    // Pages.
    let mut parent_nums = String::new();
    for (i, page) in layout.pages.iter().enumerate() {
        let mut cx = Ctx {
            faces: &faces,
            texts: &texts,
            codes: &mut codes,
            shapes: &mut shapes,
            w: &mut w,
            actual_text: opts.actual_text,
        };
        let out = page_content(&page.items, page.height, &layers[i], &mut tree, i, &mut cx);
        let (page_obj, content_obj) = page_objs[i];
        let mut res = String::from("<< /Font <<");
        for f in &out.fonts {
            if let Some(objs) = fonts.get(f) {
                let _ = write!(res, " /F{f} {} 0 R", objs.type0);
            }
        }
        res.push_str(" >>");
        if !out.xobjects.is_empty() || !out.images.is_empty() {
            res.push_str(" /XObject <<");
            for (f, g) in &out.xobjects {
                let _ = write!(res, " /G{f}_{g} {} 0 R", shapes[&(*f, *g)]);
            }
            for id in &out.images {
                if let Some(obj) = image_objs.get(id) {
                    let _ = write!(res, " /Im{id} {obj} 0 R");
                }
            }
            res.push_str(" >>");
        }
        if !out.alphas.is_empty() {
            res.push_str(" /ExtGState <<");
            for a in &out.alphas {
                let v = num(*a as f64 / 255.0);
                let _ = write!(res, " /GA{a} << /ca {v} /CA {v} >>");
            }
            res.push_str(" >>");
        }
        res.push_str(" >>");
        w.obj(
            page_obj,
            &format!(
                "<< /Type /Page /Parent {pages_root} 0 R /MediaBox [0 0 {} {}] \
                 /Resources {res} /Contents {content_obj} 0 R /StructParents {i} /Tabs /S{} >>",
                num(pt(page.width)),
                num(pt(page.height)),
                {
                    let mut refs: Vec<String> = annots
                        .get(i)
                        .into_iter()
                        .flatten()
                        .map(|o| format!("{o} 0 R"))
                        .collect();
                    refs.extend(link_annots.get(i).into_iter().flatten().cloned());
                    refs.extend(
                        widgets
                            .get(i)
                            .into_iter()
                            .flatten()
                            .map(|o| format!("{o} 0 R")),
                    );
                    if refs.is_empty() {
                        String::new()
                    } else {
                        format!(" /Annots [{}]", refs.join(" "))
                    }
                }
            ),
        );
        w.stream(content_obj, "", out.content.as_bytes(), true);
        let _ = write!(parent_nums, "{i} [");
        for &e in &out.parents {
            let _ = write!(parent_nums, "{} 0 R ", tree.elems[e].obj);
        }
        parent_nums.push_str("] ");
    }
    let kids: Vec<String> = page_objs.iter().map(|(p, _)| format!("{p} 0 R")).collect();
    w.obj(
        pages_root,
        &format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            kids.len()
        ),
    );

    for (&(font, gid), &obj) in &shapes {
        write_shape(&mut w, obj, &faces[&font], gid);
    }

    for (id, &obj) in &image_objs {
        write_image(&mut w, obj, &doc.images[id]);
    }

    // Fonts.
    let empty = Codes::default();
    for (&id, objs) in &fonts {
        write_font(
            &mut w,
            objs,
            id,
            &doc.fonts[&id],
            &faces[&id],
            codes.get(&id).unwrap_or(&empty),
        );
    }

    // Structure tree.
    for e in &tree.elems {
        let mut d = format!("<< /Type /StructElem /S /{}", e.role);
        let _ = write!(
            d,
            " /P {} 0 R",
            e.parent.map_or(struct_root, |p| tree.elems[p].obj)
        );
        if let Some(alt) = &e.alt {
            let _ = write!(d, " /Alt {}", text(alt));
        }
        d.push_str(" /K [");
        for k in &e.kids {
            match k {
                Kid::Elem(c) => {
                    let _ = write!(d, "{} 0 R ", tree.elems[*c].obj);
                }
                Kid::Mcr { page, mcid } => {
                    let _ = write!(
                        d,
                        "<< /Type /MCR /Pg {} 0 R /MCID {mcid} >> ",
                        page_objs[*page].0
                    );
                }
            }
        }
        d.push_str("] >>");
        w.obj(e.obj, &d);
    }
    w.obj(parent_tree, &format!("<< /Nums [{parent_nums}] >>"));
    w.obj(
        struct_root,
        &format!(
            "<< /Type /StructTreeRoot /K [{} 0 R] /ParentTree {parent_tree} 0 R /ParentTreeNextKey {} >>",
            tree.elems[root_elem].obj,
            layout.pages.len()
        ),
    );

    // Bookmarks.
    let outline_root = if outline.is_empty() {
        None
    } else {
        let root = w.alloc();
        let objs: Vec<u32> = page_objs.iter().map(|(p, _)| *p).collect();
        let heights: Vec<i32> = layout.pages.iter().map(|p| p.height).collect();
        write_outline(&mut w, root, &outline, &objs, &heights);
        Some(root)
    };

    // The original .tmo and the document's own attached files. Nothing is
    // set to open by itself.
    let mut files: Vec<(String, String, String, &[u8], &str)> = Vec::new();
    if let Some((name, bytes)) = opts.attach {
        files.push((
            name.to_owned(),
            "application/x-tmo".into(),
            "The original TMO document".into(),
            bytes,
            "/Source",
        ));
    }
    for a in doc.attachments.values() {
        files.push((
            a.name.clone(),
            a.mime.clone(),
            a.description.clone().unwrap_or_default(),
            &a.data,
            "/Supplement",
        ));
    }
    let mut specs: Vec<(String, u32)> = Vec::new();
    for (name, mime, desc, bytes, rel) in files {
        let file = w.alloc();
        let spec = w.alloc();
        w.stream(
            file,
            &format!(
                "/Type /EmbeddedFile /Subtype /{} /Params << /Size {} >>",
                pdf_name(&mime),
                bytes.len()
            ),
            bytes,
            false,
        );
        let ascii: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c))
            .collect();
        let ascii = if ascii.is_empty() || ascii.starts_with('.') {
            format!("file{spec}")
        } else {
            ascii
        };
        let mut d = format!(
            "<< /Type /Filespec /F ({ascii}) /UF {} /EF << /F {file} 0 R >> /AFRelationship {rel}",
            text(&name)
        );
        if !desc.is_empty() {
            let _ = write!(d, " /Desc {}", text(&desc));
        }
        d.push_str(" >>");
        w.obj(spec, &d);
        specs.push((name, spec));
    }
    // The name tree is sorted by name (by UTF-16 code units, as PDF
    // compares strings).
    specs.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
    specs.dedup_by(|a, b| a.0 == b.0);

    // Document information.
    let meta = doc.meta.clone().unwrap_or_default();
    let mut d = String::from("<<");
    if let Some(t) = &meta.title {
        let _ = write!(d, " /Title {}", text(t));
    }
    if !meta.authors.is_empty() {
        let _ = write!(d, " /Author {}", text(&meta.authors.join(", ")));
    }
    if let Some(s) = &meta.subject {
        let _ = write!(d, " /Subject {}", text(s));
    }
    if !meta.keywords.is_empty() {
        let _ = write!(d, " /Keywords {}", text(&meta.keywords.join(", ")));
    }
    let creator = doc.manifest.generator.as_deref().unwrap_or("TMO");
    let _ = write!(
        d,
        " /Creator {} /Producer {}",
        text(creator),
        text(PRODUCER)
    );
    if let Some(date) = meta.created.as_deref().and_then(pdf_date) {
        let _ = write!(d, " /CreationDate ({date})");
    }
    if let Some(date) = meta.modified.as_deref().and_then(pdf_date) {
        let _ = write!(d, " /ModDate ({date})");
    }
    d.push_str(" >>");
    w.obj(info, &d);

    // Catalog.
    // `/ViewerPreferences /Direction /R2L` is left out on purpose: PDFium
    // (Chrome) then reads every line right to left and reverses the words
    // of English lines in copied text. `/PrintScaling /None` asks readers
    // to print at actual size instead of shrinking the page to the
    // printer's margins, and `/PickTrayByPDFSize` to take paper of the
    // page's own size.
    let mut c = format!(
        "<< /Type /Catalog /Pages {pages_root} 0 R /Lang {} /MarkInfo << /Marked true >> \
         /StructTreeRoot {struct_root} 0 R /ViewerPreferences << /DisplayDocTitle true \
         /PrintScaling /None /PickTrayByPDFSize true >>",
        text(&doc.manifest.lang)
    );
    if let Some(root) = outline_root {
        let _ = write!(c, " /Outlines {root} 0 R /PageMode /UseOutlines");
    }
    if !specs.is_empty() {
        let names: Vec<String> = specs
            .iter()
            .map(|(n, o)| format!("{} {o} 0 R", text(n)))
            .collect();
        let refs: Vec<String> = specs.iter().map(|(_, o)| format!("{o} 0 R")).collect();
        let _ = write!(
            c,
            " /Names << /EmbeddedFiles << /Names [{}] >> >> /AF [{}]",
            names.join(" "),
            refs.join(" ")
        );
    }
    if let Some(helv) = helv {
        // With the answers drawn here every field has its look; without
        // them readers draw the controls themselves (`NeedAppearances`).
        // No script is involved either way.
        let fields: Vec<String> = form_fields.iter().map(|o| format!("{o} 0 R")).collect();
        let _ = write!(
            c,
            " /AcroForm << /Fields [{}] /NeedAppearances {} /DA (/Helv 0 Tf 0 g) \
             /DR << /Font << /Helv {helv} 0 R >> >> >>",
            fields.join(" "),
            opts.fields.is_none()
        );
    }
    c.push_str(" >>");
    w.obj(catalog, &c);

    Ok(w.finish(catalog, info))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_to_left_clusters_are_stored_in_drawn_order() {
        let order = |s: &str| extraction_order(s.to_owned());
        assert_eq!(order("صُ"), "ُص");
        assert_eq!(order("اً"), "ًا");
        assert_eq!(order("لا"), "ال");
        // Single characters and left-to-right text stay as they are.
        assert_eq!(order("ب"), "ب");
        assert_eq!(order("fi"), "fi");
        assert_eq!(order("é"), "é");
    }
}
