// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! PDF to TMO, best effort.
//!
//! A PDF records where each glyph is drawn, not which text is a heading or
//! a paragraph, and Arabic is usually stored in the order it is drawn (left
//! to right) rather than the order it is read. This module rebuilds what it
//! can from the page:
//!
//! - lines from glyphs that share a baseline, with the spaces the PDF left
//!   out put back from the gaps between glyphs;
//! - reading order: right-to-left lines are put back in logical order, with
//!   Latin words and numbers inside them kept left to right, harakat on
//!   their letters, ligatures such as لا in the right order, presentation
//!   forms turned back into plain letters, and brackets un-mirrored;
//! - headings from text larger than the body text, paragraphs from lines
//!   that follow each other, bulleted and numbered lists (nested by
//!   indent), tables from rows of aligned cells, two-column pages read one
//!   column at a time;
//! - pictures (JPEG as is; other pictures as PNG) where they appear;
//! - the title, author, subject, keywords and language.
//!
//! Page numbers and running headers and footers are left out. Bold,
//! italic, links and fonts are not recovered. A scanned PDF (pictures of
//! pages, no text) comes in as its pictures.
//!
//! A PDF exported from TMO carries the original `.tmo` file; when that is
//! there, [`embedded_tmo`] returns it and nothing needs rebuilding.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io::{Read, Write};

use pdf_extract::{self as pe, Dictionary, Document as PdfDoc, Object, ObjectId, Stream};
use tmo_core::model::{Align, Block, BlockStyle, Content, Mark, SimpleMark, Span};
use unicode_normalization::UnicodeNormalization;

use crate::{Defaults, DocOptions};

/// The largest PDF read.
const MAX_INPUT: usize = 512 << 20;
/// Glyphs kept from the whole document, to bound memory.
const MAX_GLYPHS: usize = 4_000_000;
/// Content stream operations looked at per page for pictures.
const MAX_OPS: usize = 2_000_000;
/// How deep form XObjects (and name trees) may nest.
const MAX_DEPTH: u32 = 8;

/// Why a file could not be read as a PDF.
#[derive(Debug)]
pub enum PdfError {
    /// Needs a password to open.
    Encrypted,
    /// Not a PDF, or too damaged to read.
    Damaged(String),
    /// Larger than this reader accepts.
    TooLarge,
    /// No text and no pictures were found.
    Empty,
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PdfError::Encrypted => f.write_str("this PDF needs a password to open"),
            PdfError::Damaged(e) => write!(f, "not a readable PDF: {e}"),
            PdfError::TooLarge => f.write_str("the PDF is too large"),
            PdfError::Empty => f.write_str("no text or pictures were found in the PDF"),
        }
    }
}

impl std::error::Error for PdfError {}

type Result<T> = std::result::Result<T, PdfError>;

/// True if the bytes look like a PDF (`%PDF-` near the start).
pub fn sniff(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(1024)]
        .windows(5)
        .any(|w| w == b"%PDF-")
}

/// The original `.tmo` file a PDF exported from TMO carries, if it has one.
/// It is the whole document, signatures included, so use it rather than
/// rebuilding from the pages. (Its pages are not compared with the PDF's.)
pub fn embedded_tmo(bytes: &[u8]) -> Option<Vec<u8>> {
    let doc = load(bytes).ok()?;
    let catalog = doc.catalog().ok()?;
    let names = dict(&doc, catalog.get(b"Names").ok()?)?;
    let tree = dict(&doc, names.get(b"EmbeddedFiles").ok()?)?;
    let mut found = None;
    walk_name_tree(&doc, tree, 0, &mut |spec| {
        if found.is_none() {
            found = attached_tmo(&doc, spec);
        }
    });
    found
}

/// The most form fields read from a PDF.
const MAX_FIELDS: usize = 10_000;

/// What was typed or ticked into the PDF's own form fields (its AcroForm),
/// by field name: a text or a choice as it is, a box as `yes` or `no`. A
/// field left empty is there with an empty text, so an answer cleared in
/// the PDF is cleared by [`take_answers`] too.
pub fn form_answers(bytes: &[u8]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(doc) = load(bytes) else {
        return out;
    };
    let form = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|o| dict(&doc, o));
    let Some(Object::Array(fields)) = form
        .and_then(|f| f.get(b"Fields").ok())
        .and_then(|o| deref(&doc, o))
    else {
        return out;
    };
    for f in fields {
        form_field(&doc, f, "", None, 0, &mut out);
    }
    out
}

/// One field of an AcroForm and the fields below it. A field's full name
/// is its parents' names and its own, joined by dots; its type may come
/// from a parent.
fn form_field(
    doc: &PdfDoc,
    obj: &Object,
    parent: &str,
    parent_type: Option<&[u8]>,
    depth: u32,
    out: &mut BTreeMap<String, String>,
) {
    if depth > MAX_DEPTH || out.len() >= MAX_FIELDS {
        return;
    }
    let Some(d) = dict(doc, obj) else {
        return;
    };
    let full = match d.get(b"T").ok().and_then(|o| raw_text_string(doc, o)) {
        Some(t) if parent.is_empty() => t,
        Some(t) => format!("{parent}.{t}"),
        None => parent.to_string(),
    };
    let ty = name(doc, d, b"FT").or(parent_type);
    // Kids with names of their own are fields; the rest are this field's
    // widgets.
    if let Some(Object::Array(kids)) = d.get(b"Kids").ok().and_then(|o| deref(doc, o)) {
        let mut fields = false;
        for kid in kids {
            if dict(doc, kid).is_some_and(|k| k.has(b"T")) {
                fields = true;
                form_field(doc, kid, &full, ty, depth + 1, out);
            }
        }
        if fields {
            return;
        }
    }
    if full.is_empty() {
        return;
    }
    let value = d.get(b"V").ok().and_then(|o| deref(doc, o));
    let answer = match ty {
        Some(b"Btn") => {
            let state = match value {
                Some(Object::Name(n)) => Some(n.as_slice()),
                _ => name(doc, d, b"AS"),
            };
            if state.is_some_and(|s| s != b"Off") {
                "yes"
            } else {
                "no"
            }
            .to_string()
        }
        Some(b"Tx" | b"Ch") => match value {
            Some(v @ Object::String(..)) => raw_text_string(doc, v).unwrap_or_default(),
            // A list that allows several choices: the first.
            Some(Object::Array(a)) => a
                .first()
                .and_then(|v| raw_text_string(doc, v))
                .unwrap_or_default(),
            _ => String::new(),
        },
        _ => return,
    };
    out.entry(full).or_insert(answer);
}

/// Puts the answers of a PDF's form ([`form_answers`]) into `doc`, the
/// document the PDF was exported from, where they differ from its own.
/// Returns the names of the fields that changed, and of those whose answer
/// does not fit the field (too long, not one of the choices), which are
/// left as they were.
pub fn take_answers(
    doc: &mut tmo_core::Document,
    answers: &BTreeMap<String, String>,
) -> (Vec<String>, Vec<String>) {
    use tmo_core::model::FieldKind;
    use tmo_core::FormValue;
    let fields: Vec<(String, FieldKind)> = doc
        .fields()
        .into_iter()
        .filter_map(|b| match b {
            Block::Field { name, field, .. } => Some((name.clone(), *field)),
            _ => None,
        })
        .collect();
    let (mut changed, mut refused) = (Vec::new(), Vec::new());
    for (name, kind) in fields {
        let Some(answer) = answers.get(&name) else {
            continue;
        };
        let now = match (doc.form.get(&name), kind) {
            (Some(FormValue::Text(t)), _) => t.clone(),
            (Some(FormValue::Bool(true)), _) => "yes".into(),
            (_, FieldKind::Checkbox) => "no".into(),
            (_, _) => String::new(),
        };
        if *answer == now {
            continue;
        }
        let before = doc.form.clone();
        if doc.set_field(&name, answer).is_ok() {
            changed.push(name);
        } else {
            doc.form = before;
            refused.push(name);
        }
    }
    (changed, refused)
}

/// Converts a PDF to a TMO content tree.
pub fn to_content(bytes: &[u8]) -> Result<Content> {
    Ok(read(bytes, false)?.0)
}

/// Converts a PDF to a reflow-only TMO document, with its pictures.
/// Options left empty are taken from the PDF: title, author, language;
/// the direction is guessed from the text. Typeset it with
/// `tmo_layout::typeset` for fixed pages.
pub fn to_document(bytes: &[u8], opts: &DocOptions) -> Result<tmo_core::Document> {
    Ok(import(bytes, opts)?.document)
}

/// What [`import`] made of a PDF.
pub struct Imported {
    pub document: tmo_core::Document,
    /// Pages (numbered from 1) whose text could not be read: they are
    /// damaged, or use something this reader does not handle.
    pub unreadable_pages: Vec<u32>,
}

/// Like [`to_document`], also saying which pages could not be read.
pub fn import(bytes: &[u8], opts: &DocOptions) -> Result<Imported> {
    let (content, defaults, images, unreadable_pages) = read(bytes, true)?;
    let mut document = crate::document(content, opts, defaults);
    document.images = images;
    Ok(Imported {
        document,
        unreadable_pages,
    })
}

type Images = BTreeMap<u32, Vec<u8>>;

fn read(bytes: &[u8], with_images: bool) -> Result<(Content, Defaults, Images, Vec<u32>)> {
    if bytes.len() > MAX_INPUT {
        return Err(PdfError::TooLarge);
    }
    let doc = load(bytes)?;
    let defaults = defaults(&doc);
    let pages = doc.get_pages();

    let mut collector = Collector::default();
    let mut pictures: Vec<Vec<Picture>> = Vec::new();
    let mut unreadable = Vec::new();
    for (&n, &id) in &pages {
        let (actual, looks) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| page_scan(&doc, id)))
                .unwrap_or_default();
        collector.begin(n, actual, looks);
        // A broken page should not cost the rest of the document. (Where
        // panics abort, as in WebAssembly, the caller isolates the call.)
        let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pe::output_doc_page(&doc, &mut collector, n).is_ok()
        }))
        .unwrap_or(false);
        if !ok {
            unreadable.push(n);
        }
        collector.finish(ok);
        let size = collector.pages.last().map(|p| (p.origin, p.height));
        pictures.push(match (with_images, size) {
            (true, Some((origin, _))) => page_pictures(&doc, id, origin),
            _ => Vec::new(),
        });
    }

    let mut store = PictureStore::default();
    let rows = rows(&collector.pages, &pictures, &mut store);
    let mut content = Content {
        page: None,
        blocks: blocks(rows, &collector.pages),
    };
    // The color most text is drawn in is the body color, not a mark.
    let mut colors: HashMap<u32, usize> = HashMap::new();
    for g in collector.pages.iter().flat_map(|p| &p.glyphs) {
        *colors.entry(g.look.color).or_default() += g.text.chars().count();
    }
    let body = colors
        .into_iter()
        .max_by_key(|&(c, n)| (n, std::cmp::Reverse(c)))
        .map_or(0, |(c, _)| c);
    for b in &mut content.blocks {
        restyle(b, body);
    }
    if content.blocks.is_empty() {
        return Err(if unreadable.is_empty() {
            PdfError::Empty
        } else {
            PdfError::Damaged("its pages could not be read".into())
        });
    }
    Ok((content, defaults, store.images, unreadable))
}

fn load(bytes: &[u8]) -> Result<PdfDoc> {
    if !sniff(bytes) {
        return Err(PdfError::Damaged("it does not start with %PDF-".into()));
    }
    let mut doc = std::panic::catch_unwind(|| PdfDoc::load_mem(bytes))
        .map_err(|_| PdfError::Damaged("the file structure is broken".into()))?
        .map_err(|e| PdfError::Damaged(e.to_string()))?;
    if doc.is_encrypted() && doc.decrypt("").is_err() {
        return Err(PdfError::Encrypted);
    }
    if doc.is_encrypted() {
        return Err(PdfError::Encrypted);
    }
    Ok(doc)
}

// ---------------------------------------------------------------------------
// Objects

fn deref<'a>(doc: &'a PdfDoc, obj: &'a Object) -> Option<&'a Object> {
    let mut obj = obj;
    for _ in 0..MAX_DEPTH {
        match obj {
            Object::Reference(id) => obj = doc.get_object(*id).ok()?,
            _ => return Some(obj),
        }
    }
    None
}

fn dict<'a>(doc: &'a PdfDoc, obj: &'a Object) -> Option<&'a Dictionary> {
    match deref(doc, obj)? {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}

fn stream<'a>(doc: &'a PdfDoc, obj: &'a Object) -> Option<&'a Stream> {
    match deref(doc, obj)? {
        Object::Stream(s) => Some(s),
        _ => None,
    }
}

fn number(doc: &PdfDoc, obj: &Object) -> Option<f64> {
    match deref(doc, obj)? {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(f64::from(*r)),
        _ => None,
    }
}

fn int(doc: &PdfDoc, d: &Dictionary, key: &[u8]) -> Option<i64> {
    match deref(doc, d.get(key).ok()?)? {
        Object::Integer(i) => Some(*i),
        Object::Real(r) => Some(*r as i64),
        _ => None,
    }
}

fn name<'a>(doc: &'a PdfDoc, d: &'a Dictionary, key: &[u8]) -> Option<&'a [u8]> {
    match deref(doc, d.get(key).ok()?)? {
        Object::Name(n) => Some(n),
        _ => None,
    }
}

/// A PDF text string: UTF-16 with a byte order mark, UTF-8 with one, or
/// PDFDocEncoding (read as Latin-1, which it matches for letters).
fn text_string(doc: &PdfDoc, obj: &Object) -> Option<String> {
    let text = raw_text_string(doc, obj)?.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// A PDF text string as it is, spaces and all.
fn raw_text_string(doc: &PdfDoc, obj: &Object) -> Option<String> {
    let Object::String(bytes, _) = deref(doc, obj)? else {
        return None;
    };
    Some(if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        String::from_utf8_lossy(rest).into_owned()
    } else {
        bytes.iter().map(|&b| char::from(b)).collect()
    })
}

fn walk_name_tree(doc: &PdfDoc, node: &Dictionary, depth: u32, f: &mut dyn FnMut(&Dictionary)) {
    if depth > MAX_DEPTH {
        return;
    }
    if let Some(Object::Array(names)) = node.get(b"Names").ok().and_then(|o| deref(doc, o)) {
        for pair in names.chunks(2) {
            if let Some(spec) = pair.get(1).and_then(|o| dict(doc, o)) {
                f(spec);
            }
        }
    }
    if let Some(Object::Array(kids)) = node.get(b"Kids").ok().and_then(|o| deref(doc, o)) {
        for kid in kids {
            if let Some(kid) = dict(doc, kid) {
                walk_name_tree(doc, kid, depth + 1, f);
            }
        }
    }
}

fn attached_tmo(doc: &PdfDoc, spec: &Dictionary) -> Option<Vec<u8>> {
    let ef = dict(doc, spec.get(b"EF").ok()?)?;
    let file = stream(doc, ef.get(b"F").ok()?)?;
    let data = if file.dict.get(b"Filter").is_ok() {
        file.decompressed_content().ok()?
    } else {
        file.content.clone()
    };
    data.starts_with(&tmo_core::format::MAGIC).then_some(data)
}

fn defaults(doc: &PdfDoc) -> Defaults {
    let mut d = Defaults::default();
    if let Some(info) = doc.trailer.get(b"Info").ok().and_then(|o| dict(doc, o)) {
        let get = |key: &[u8]| info.get(key).ok().and_then(|o| text_string(doc, o));
        d.meta.title = get(b"Title");
        d.meta.authors = get(b"Author").into_iter().collect();
        d.meta.subject = get(b"Subject");
        d.meta.keywords = get(b"Keywords")
            .map(|k| {
                k.split([',', ';', '،'])
                    .map(|w| w.trim().to_string())
                    .filter(|w| !w.is_empty())
                    .collect()
            })
            .unwrap_or_default();
    }
    if let Some(lang) = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"Lang").ok())
        .and_then(|o| text_string(doc, o))
    {
        let primary = lang
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            primary.as_str(),
            "ar" | "fa" | "ur" | "he" | "yi" | "ps" | "ckb"
        ) {
            d.lang_rtl = Some(lang);
        } else if !primary.is_empty() {
            d.lang_ltr = Some(lang);
        }
    }
    d
}

// ---------------------------------------------------------------------------
// Glyphs

/// One glyph as drawn: its origin (top-down page coordinates, in points),
/// advance, size, and the text it stands for.
#[derive(Clone, Debug)]
struct Glyph {
    /// Order drawn in.
    seq: usize,
    x: f64,
    y: f64,
    adv: f64,
    size: f64,
    text: String,
    /// Color and weight it was drawn in.
    look: Look,
}

#[derive(Default)]
struct PageGlyphs {
    width: f64,
    height: f64,
    /// Top-left corner of the media box, in PDF coordinates.
    origin: (f64, f64),
    glyphs: Vec<Glyph>,
}

#[derive(Default)]
struct Collector {
    pages: Vec<PageGlyphs>,
    page: PageGlyphs,
    total: usize,
    /// The page's runs of text with an /ActualText, by text-showing call.
    actual: Vec<ActualText>,
    /// How each text-showing call on the page draws: color and weight.
    looks: Vec<Look>,
    /// Text-showing calls seen on the page so far.
    calls: usize,
    /// The run the last glyph was in, and the glyph that stands for it
    /// (none when its text is empty), with the widest advance in it.
    in_actual: Option<(usize, Option<usize>, f64)>,
}

impl Collector {
    fn begin(&mut self, _n: u32, actual: Vec<ActualText>, looks: Vec<Look>) {
        self.page = PageGlyphs::default();
        self.actual = actual;
        self.looks = looks;
        self.calls = 0;
        self.in_actual = None;
    }

    /// The /ActualText run that the current text-showing call is in.
    fn actual_run(&self) -> Option<usize> {
        let call = self.calls.checked_sub(1)?;
        let i = self.actual.partition_point(|a| a.end <= call);
        self.actual
            .get(i)
            .is_some_and(|a| a.start <= call)
            .then_some(i)
    }

    fn finish(&mut self, ok: bool) {
        let mut page = std::mem::take(&mut self.page);
        if !ok {
            page.glyphs.clear();
        }
        self.pages.push(page);
    }
}

impl pe::OutputDev for Collector {
    fn begin_page(
        &mut self,
        _n: u32,
        mb: &pe::MediaBox,
        _art: Option<(f64, f64, f64, f64)>,
    ) -> std::result::Result<(), pe::OutputError> {
        self.page.width = (mb.urx - mb.llx).abs();
        self.page.height = (mb.ury - mb.lly).abs();
        self.page.origin = (mb.llx.min(mb.urx), mb.ury.max(mb.lly));
        self.page.glyphs.clear();
        Ok(())
    }

    fn end_page(&mut self) -> std::result::Result<(), pe::OutputError> {
        Ok(())
    }

    fn output_character(
        &mut self,
        trm: &pe::Transform,
        width: f64,
        _spacing: f64,
        font_size: f64,
        text: &str,
    ) -> std::result::Result<(), pe::OutputError> {
        if self.total >= MAX_GLYPHS {
            return Ok(());
        }
        // The text matrix leaves the font size out.
        let sx = trm.m11.hypot(trm.m12) * font_size.abs();
        let sy = trm.m21.hypot(trm.m22) * font_size.abs();
        // Rotated text (stamps, watermarks, margin notes) is left out;
        // text slanted the way italics are is kept, as italic.
        let upright = trm.m12.abs() <= 0.1 * trm.m11.abs() && trm.m21.abs() <= 0.5 * trm.m22.abs();
        let slanted = trm.m21.abs() > 0.05 * trm.m22.abs();
        if !(sx.is_finite() && sy.is_finite() && trm.m31.is_finite() && trm.m32.is_finite())
            || sy < 1.0
            || !upright
        {
            return Ok(());
        }
        let x = trm.m31 - self.page.origin.0;
        let y = self.page.origin.1 - trm.m32;
        let adv = (width * sx).max(0.0);
        // Glyphs in a run with an /ActualText stand together for that text
        // (the producer's word for what they show: a letter and its marks,
        // which the font's own map gets wrong or leaves out).
        let run = self.actual_run();
        if let (Some(run), Some((current, glyph, widest))) = (run, self.in_actual) {
            if run == current {
                if let Some(g) = glyph.and_then(|i| self.page.glyphs.get_mut(i)) {
                    let x1 = (g.x + g.adv).max(x + adv);
                    g.x = g.x.min(x);
                    g.adv = x1 - g.x;
                    if adv > widest {
                        g.y = y;
                        g.size = sy;
                        self.in_actual = Some((current, glyph, adv));
                    }
                }
                return Ok(());
            }
        }
        let text = match run {
            Some(run) => logical_unit(clean(&self.actual[run].text)),
            None => logical_unit(clean(text)),
        };
        if text.is_empty() {
            self.in_actual = run.map(|r| (r, None, adv));
            return Ok(());
        }
        self.total += 1;
        self.in_actual = run.map(|r| (r, Some(self.page.glyphs.len()), adv));
        let mut look = self
            .calls
            .checked_sub(1)
            .and_then(|c| self.looks.get(c))
            .copied()
            .unwrap_or_default();
        look.italic |= slanted;
        self.page.glyphs.push(Glyph {
            seq: self.total,
            x,
            y,
            adv,
            size: sy,
            text,
            look,
        });
        Ok(())
    }

    fn begin_word(&mut self) -> std::result::Result<(), pe::OutputError> {
        // Called once for each string a page shows (see `page_scan`).
        self.calls += 1;
        Ok(())
    }

    fn end_word(&mut self) -> std::result::Result<(), pe::OutputError> {
        Ok(())
    }

    fn end_line(&mut self) -> std::result::Result<(), pe::OutputError> {
        Ok(())
    }
}

/// A glyph's text as it should be stored: presentation forms back to
/// letters, symbol-font bullets to •, no control characters.
fn clean(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}' => {
                out.extend(c.to_string().nfkc().filter(|c| *c != '\u{FEFF}'))
            }
            // Wingdings and Symbol bullets that come through as private use.
            '\u{F0B7}' | '\u{F0A7}' | '\u{F0D8}' | '\u{F0FC}' | '\u{F076}' | '\u{F06E}'
            | '\u{F0A8}' | '\u{F0D7}' | '\u{F0E0}' => out.push('•'),
            '\u{00A0}' | '\u{2007}' | '\u{202F}' | '\t' => out.push(' '),
            // Bidi controls carry no meaning once the order is rebuilt.
            '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The text of one glyph in logical order. Producers store the text of a
/// glyph that stands for several Arabic characters (a letter and its vowel
/// mark, a ligature) in logical order, or, like TMO since 0.3, in the
/// order drawn, since most readers reverse a right-to-left line character
/// by character. The second shows: logical text never starts with a mark,
/// and a ligature never starts with a letter that does not join the next
/// one (alef, dal, ra, waw and the like: «ال» can only be «لا» drawn).
fn logical_unit(text: String) -> String {
    let mut chars = text.chars();
    let (Some(first), Some(second)) = (chars.next(), chars.next()) else {
        return text;
    };
    if !text.chars().any(is_rtl_letter) {
        return text;
    }
    let drawn = is_mark(first) || (joins_right_only(first) && is_rtl_letter(second));
    if drawn {
        text.chars().rev().collect()
    } else {
        text
    }
}

/// Arabic letters that join the letter before them but never the one after.
fn joins_right_only(c: char) -> bool {
    matches!(
        c,
        '\u{0622}'..='\u{0625}' // alef with madda or hamza, waw with hamza
            | '\u{0627}' // alef
            | '\u{0629}' // teh marbuta
            | '\u{062F}'..='\u{0632}' // dal, thal, reh, zain
            | '\u{0648}' // waw
            | '\u{0671}'..='\u{0673}'
            | '\u{0688}'..='\u{0699}'
            | '\u{06C0}'..='\u{06CB}'
            | '\u{06CD}'
            | '\u{06D2}'..='\u{06D3}'
    )
}

fn is_mark(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}'
        | '\u{0610}'..='\u{061A}'
        | '\u{064B}'..='\u{065F}'
        | '\u{0670}'
        | '\u{06D6}'..='\u{06DC}'
        | '\u{06DF}'..='\u{06E4}'
        | '\u{06E7}'..='\u{06E8}'
        | '\u{06EA}'..='\u{06ED}'
        | '\u{08D3}'..='\u{08FF}')
}

fn is_rtl_letter(c: char) -> bool {
    matches!(c,
        '\u{0590}'..='\u{05FF}'
        | '\u{0600}'..='\u{065F}'
        | '\u{066A}'..='\u{06EF}'
        | '\u{06FA}'..='\u{08FF}'
        | '\u{FB1D}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFF}')
        && !is_mark(c)
        && c != '\u{060C}' // Arabic comma: a neutral
        && c != '\u{061B}'
        && c != '\u{061F}'
}

fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '\u{0660}'..='\u{0669}' | '\u{06F0}'..='\u{06F9}')
}

/// How a unit of text behaves when the line is put back in reading order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    /// Right-to-left letters.
    R,
    /// Left-to-right letters.
    L,
    /// Digits: left to right inside, in any line.
    D,
    /// Spaces and punctuation: they take the direction around them.
    N,
}

fn class(text: &str) -> Class {
    for c in text.chars() {
        if is_rtl_letter(c) {
            return Class::R;
        }
        if is_digit(c) {
            return Class::D;
        }
        if c.is_alphabetic() {
            return Class::L;
        }
    }
    Class::N
}

fn mirror(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '(' => ')',
            ')' => '(',
            '[' => ']',
            ']' => '[',
            '{' => '}',
            '}' => '{',
            '<' => '>',
            '>' => '<',
            '«' => '»',
            '»' => '«',
            '‹' => '›',
            '›' => '‹',
            c => c,
        })
        .collect()
}

/// Puts units drawn left to right back in reading order, for a line whose
/// base direction is `rtl`. Each unit's own text is already logical (a
/// ligature such as لا maps to its letters in order).
#[cfg(test)]
fn reading_order(units: Vec<String>, rtl: bool, mirrored: bool) -> String {
    order_of(&units, rtl, mirrored)
        .into_iter()
        .map(|(i, flip)| {
            if flip {
                mirror(&units[i])
            } else {
                units[i].clone()
            }
        })
        .collect()
}

/// The units in reading order, each with whether its brackets were drawn
/// mirrored.
fn order_of(units: &[String], rtl: bool, mirrored: bool) -> Vec<(usize, bool)> {
    let classes: Vec<Class> = units.iter().map(|u| class(u)).collect();
    let n = units.len();
    let mut order: Vec<usize> = (0..n).collect();
    // `flip[i]`: unit i is read right to left, so its brackets were drawn
    // mirrored.
    let mut flip = vec![rtl && mirrored; n];
    if rtl {
        order.reverse();
        // Runs of left-to-right text (letters, digits, and the punctuation
        // between them) are read left to right: reverse them back.
        reverse_runs(
            &mut order,
            &classes,
            &mut flip,
            &|c| matches!(c, Class::L | Class::D),
            false,
        );
    } else {
        // Runs of right-to-left text are reversed; numbers inside them stay
        // left to right.
        reverse_runs(&mut order, &classes, &mut flip, &|c| c == Class::R, true);
        if !mirrored {
            flip.fill(false);
        }
    }
    order.iter().map(|&i| (i, flip[i])).collect()
}

/// Finds runs that start and end with a unit `strong` accepts (with only
/// `strong` units, digits and neutrals between them) and reverses each. `rtl_runs` says the runs are
/// right-to-left ones: their brackets were mirrored, and numbers inside
/// them are turned back to left to right.
fn reverse_runs(
    order: &mut [usize],
    classes: &[Class],
    flip: &mut [bool],
    strong: &dyn Fn(Class) -> bool,
    rtl_runs: bool,
) {
    let n = order.len();
    let blocks = |c: Class| {
        if rtl_runs {
            c == Class::L
        } else {
            c == Class::R
        }
    };
    let mut i = 0;
    while i < n {
        if !strong(classes[order[i]]) {
            i += 1;
            continue;
        }
        // The run ends at the last strong unit before anything that
        // breaks it.
        let mut end = i;
        let mut k = i + 1;
        while k < n && !blocks(classes[order[k]]) {
            if strong(classes[order[k]]) {
                end = k;
            }
            k += 1;
        }
        // Signs next to a number (12%, $5) are left where they were drawn:
        // after Arabic letters, a number is an Arabic number and its signs
        // are read with the text around it, which is how it is drawn.
        let start = i;
        order[start..=end].reverse();
        for &u in &order[start..=end] {
            flip[u] = rtl_runs;
        }
        if rtl_runs {
            // Numbers inside stay left to right.
            reverse_runs(
                &mut order[start..=end],
                classes,
                flip,
                &|c| c == Class::D,
                false,
            );
            for &u in &order[start..=end] {
                if classes[u] == Class::D {
                    flip[u] = false;
                }
            }
        }
        i = end + 1;
    }
}

// ---------------------------------------------------------------------------
// Lines

/// A piece of a line, separated from the next by a wide gap (a table cell,
/// a column, a list marker before a tab).
#[derive(Clone, Debug)]
struct Seg {
    x0: f64,
    x1: f64,
    text: String,
    /// The same text with its look marked in (see `wrap`).
    rich: String,
}

#[derive(Clone, Debug)]
struct Line {
    /// Baseline, from the top of the page.
    y: f64,
    size: f64,
    x0: f64,
    x1: f64,
    rtl: bool,
    /// In reading order.
    segs: Vec<Seg>,
    /// The width of the column the line is in, when the page has columns.
    column: Option<f64>,
}

impl Line {
    fn text(&self) -> String {
        let parts: Vec<&str> = self.segs.iter().map(|s| s.text.as_str()).collect();
        parts.join(" ")
    }

    fn rich(&self) -> String {
        let parts: Vec<&str> = self.segs.iter().map(|s| s.rich.as_str()).collect();
        parts.join(" ")
    }
}

/// Gap (in ems) wider than any space between words: a new segment.
const SEG_GAP: f64 = 1.2;
/// Gap (in ems) that stands for a missing space.
const SPACE_GAP: f64 = 0.18;

/// Whether the PDF gives brackets and quotes in right-to-left text as the
/// shapes drawn (a « drawn where the text has », as text read through glyph
/// names comes out) rather than as the characters typed. Where a line of
/// Arabic starts on the left with a closing quote or bracket, the text is
/// as typed; where it starts with an opening one, as drawn. With no
/// evidence either way, as drawn: what most producers give.
fn brackets_mirrored(pages: &[PageGlyphs]) -> bool {
    let (mut typed, mut drawn) = (0usize, 0usize);
    for page in pages {
        for (_, group) in baseline_groups(page) {
            let (mut r, mut l) = (0usize, 0usize);
            for c in group.iter().flat_map(|g| g.text.chars()) {
                if is_rtl_letter(c) {
                    r += 1;
                } else if c.is_alphabetic() {
                    l += 1;
                }
            }
            if r <= l {
                continue;
            }
            let mut group = group;
            group.sort_by(|a, b| a.x.total_cmp(&b.x));
            let first = group
                .iter()
                .flat_map(|g| g.text.chars())
                .find(|c| "«»()[]".contains(*c));
            match first {
                Some('»' | ')' | ']') => typed += 1,
                Some(_) => drawn += 1,
                None => {}
            }
        }
    }
    drawn >= typed
}

/// A page's glyphs grouped by baseline, top to bottom.
fn baseline_groups(page: &PageGlyphs) -> Vec<(f64, Vec<&Glyph>)> {
    let mut glyphs: Vec<&Glyph> = page.glyphs.iter().collect();
    glyphs.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));

    // Glyphs on (about) the same baseline.
    let mut groups: Vec<(f64, f64, Vec<&Glyph>)> = Vec::new();
    for g in glyphs {
        let found = groups
            .iter_mut()
            .rev()
            .take(4)
            .find(|(y, size, _)| (g.y - *y).abs() <= 0.35 * size.max(g.size));
        match found {
            Some(group) => {
                if g.size > group.1 && !g.text.chars().all(is_mark) {
                    group.0 = g.y;
                    group.1 = g.size;
                }
                group.2.push(g);
            }
            None => groups.push((g.y, g.size, vec![g])),
        }
    }
    groups.into_iter().map(|(y, _, g)| (y, g)).collect()
}

fn lines(page: &PageGlyphs, doc_rtl: bool, mirrored: bool) -> Vec<Line> {
    let mut out = Vec::new();
    for (y, group) in baseline_groups(page) {
        if let Some(line) = line(y, group, doc_rtl, mirrored) {
            out.push(line);
        }
    }
    out.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x0.total_cmp(&b.x0)));
    out
}

fn line(y: f64, glyphs: Vec<&Glyph>, doc_rtl: bool, mirrored: bool) -> Option<Line> {
    struct Unit {
        seq: usize,
        x0: f64,
        x1: f64,
        size: f64,
        text: String,
        look: Look,
    }
    // A glyph the PDF gives no text for comes through as whatever its
    // code is in a standard encoding: a Latin letter or sign. When such a
    // glyph takes no room on a line where others do, it is really a mark
    // (often a haraka) and is dropped rather than shown as garbage.
    let has_width = glyphs.iter().any(|g| g.adv > 0.0);
    let glyphs = glyphs
        .into_iter()
        .filter(|g| !(has_width && g.adv == 0.0 && g.text.chars().all(|c| c.is_ascii_graphic())));
    let (marks, bases): (Vec<&Glyph>, Vec<&Glyph>) =
        glyphs.partition(|g| g.text.chars().all(is_mark));
    let mut units: Vec<Unit> = Vec::new();
    let mut bases = bases;
    bases.sort_by(|a, b| a.x.total_cmp(&b.x));
    for g in bases {
        // Text drawn twice (a poor man's bold) is kept once, as bold.
        if let Some(prev) = units.last_mut() {
            if prev.text == g.text && (prev.x0 - g.x).abs() < 0.15 * g.size {
                prev.look.bold |= (prev.x0 - g.x).abs() > 0.005 * g.size;
                continue;
            }
        }
        units.push(Unit {
            seq: g.seq,
            x0: g.x,
            x1: g.x + g.adv,
            size: g.size,
            text: g.text.clone(),
            look: g.look,
        });
    }
    if units.is_empty() {
        return None;
    }
    // Harakat go on their letter. Shapers emit a mark next to its letter:
    // after it in reading order, so for Arabic drawn left to right (the
    // usual way) the letter is the one drawn right after the mark, and for
    // Arabic drawn in reading order it is the one drawn right before. Marks
    // with no neighbour close by go on the nearest letter.
    for m in marks {
        let cx = m.x + m.adv / 2.0;
        let dist = |u: &Unit| {
            if cx >= u.x0 && cx <= u.x1 {
                0.0
            } else {
                (cx - u.x0).abs().min((cx - u.x1).abs())
            }
        };
        let near = |i: &usize| dist(&units[*i]) <= 1.0 * m.size;
        let letters: Vec<usize> = (0..units.len())
            .filter(|&i| !units[i].text.trim().is_empty())
            .collect();
        let prev = letters
            .iter()
            .copied()
            .filter(|&i| units[i].seq < m.seq)
            .max_by_key(|&i| units[i].seq)
            .filter(near);
        let next = letters
            .iter()
            .copied()
            .filter(|&i| units[i].seq > m.seq)
            .min_by_key(|&i| units[i].seq)
            .filter(near);
        let arabic = m
            .text
            .chars()
            .any(|c| ('\u{0610}'..='\u{08FF}').contains(&c));
        let pick = match (prev, next) {
            (Some(p), Some(n)) if arabic && units[n].x0 > units[p].x0 => Some(n),
            (Some(p), _) => Some(p),
            (None, n) => n,
        };
        let nearest = || {
            letters
                .iter()
                .copied()
                .min_by(|&a, &b| dist(&units[a]).total_cmp(&dist(&units[b])))
        };
        if let Some(i) = pick.or_else(nearest) {
            units[i].text.push_str(&m.text);
        }
    }

    // The line's size is the one most of its glyphs have.
    let mut sizes: HashMap<i64, usize> = HashMap::new();
    for u in &units {
        *sizes.entry((u.size * 2.0).round() as i64).or_default() += u.text.chars().count();
    }
    let size = sizes
        .into_iter()
        .max_by_key(|&(s, n)| (n, s))
        .map_or(10.0, |(s, _)| s as f64 / 2.0);

    let (mut r, mut l) = (0usize, 0usize);
    for u in &units {
        for c in u.text.chars() {
            if is_rtl_letter(c) {
                r += 1;
            } else if c.is_alphabetic() {
                l += 1;
            }
        }
    }
    let mut rtl = r > l || (r == l && doc_rtl);
    // A line with no letters of the document's direction may still be set
    // in it (English inside an Arabic paragraph): its closing punctuation
    // then sits on the far side.
    let edge = |u: Option<&Unit>| u.and_then(|u| u.text.trim().chars().last());
    let closing = |c: Option<char>| c.is_some_and(|c| ".,:;!?،؛؟".contains(c));
    if doc_rtl && r == 0 && closing(edge(units.first())) && !closing(edge(units.last())) {
        rtl = true;
    }
    if !doc_rtl && l == 0 && closing(edge(units.last())) && !closing(edge(units.first())) {
        rtl = false;
    }

    // Split at wide gaps; put missing spaces back. Each piece keeps how
    // it looks next to the line's own size.
    type Piece = (String, Look, u32);
    let mut segs: Vec<(f64, f64, Vec<Piece>)> = Vec::new();
    let mut prev: Option<&Unit> = None;
    for u in &units {
        let gap = prev.map(|p| u.x0 - p.x1);
        let em = u.size.max(prev.map_or(0.0, |p| p.size));
        let pct = (100.0 * u.size / size).round() as u32;
        let piece = (u.text.clone(), u.look, pct);
        match (gap, segs.last_mut()) {
            (Some(gap), Some(seg)) if gap <= SEG_GAP * em => {
                let p = prev.unwrap();
                if gap > SPACE_GAP * em
                    && !p.text.ends_with(char::is_whitespace)
                    && !u.text.starts_with(char::is_whitespace)
                {
                    seg.2.push((" ".into(), Look::default(), 100));
                }
                seg.1 = seg.1.max(u.x1);
                seg.2.push(piece);
            }
            _ => segs.push((u.x0, u.x1, vec![piece])),
        }
        prev = Some(u);
    }
    let words = |t: String| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut segs: Vec<Seg> = segs
        .into_iter()
        .filter_map(|(x0, x1, pieces)| {
            let texts: Vec<String> = pieces.iter().map(|p| p.0.clone()).collect();
            let order = order_of(&texts, rtl, mirrored);
            let mut text = String::new();
            let mut rich = String::new();
            for (i, flip) in order {
                let t = if flip {
                    mirror(&texts[i])
                } else {
                    texts[i].clone()
                };
                wrap(&mut rich, &t, pieces[i].1, pieces[i].2);
                text.push_str(&t);
            }
            let text = words(text);
            (!text.is_empty()).then(|| Seg {
                x0,
                x1,
                text,
                rich: words(rich),
            })
        })
        .collect();
    if segs.is_empty() {
        return None;
    }
    if rtl {
        segs.reverse();
    }
    let x0 = segs.iter().map(|s| s.x0).fold(f64::INFINITY, f64::min);
    let x1 = segs.iter().map(|s| s.x1).fold(f64::NEG_INFINITY, f64::max);
    Some(Line {
        y,
        size,
        x0,
        x1,
        rtl,
        segs,
        column: None,
    })
}

// ---------------------------------------------------------------------------
// Actual text

/// A run of a page's text-showing calls (each string a `Tj` or `TJ`
/// shows, counted as the text extractor meets them) marked with an
/// /ActualText: the text they stand for.
#[derive(Debug)]
struct ActualText {
    start: usize,
    end: usize,
    text: String,
}

/// How text is drawn: its fill color (0xRRGGBB) and weight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Look {
    color: u32,
    bold: bool,
    italic: bool,
}

/// The /ActualText runs of a page, in order, and the look of each
/// text-showing call. The page is walked the way the text extractor walks
/// it (form XObjects included, in place), so call numbers match the
/// `begin_word` calls it makes. Nested runs take the outer text.
fn page_scan(doc: &PdfDoc, page: ObjectId) -> (Vec<ActualText>, Vec<Look>) {
    let Ok(content) = doc.get_page_content(page) else {
        return Default::default();
    };
    let mut resources: Vec<&Dictionary> = Vec::new();
    if let Ok((own, inherited)) = doc.get_page_resources(page) {
        resources.extend(own);
        resources.extend(
            inherited
                .iter()
                .filter_map(|id| doc.get_dictionary(*id).ok()),
        );
    }
    let mut scan = ActualScan::default();
    let mut budget = MAX_OPS;
    if scan_actual(doc, &content, &resources, 0, &mut budget, &mut scan) {
        (scan.runs, scan.looks)
    } else {
        Default::default()
    }
}

#[derive(Default)]
struct ActualScan {
    calls: usize,
    /// Marked content open now: the run's start and text, for the
    /// outermost one with an /ActualText.
    open: Vec<Option<(usize, String)>>,
    runs: Vec<ActualText>,
    /// The graphics state: fill color, the font's weight and slant, and
    /// whether text is filled and stroked (drawn bold).
    state: DrawState,
    saved: Vec<DrawState>,
    looks: Vec<Look>,
}

#[derive(Clone, Copy, Default)]
struct DrawState {
    color: u32,
    bold_font: bool,
    italic_font: bool,
    stroked: bool,
}

impl DrawState {
    fn look(&self) -> Look {
        Look {
            color: self.color,
            bold: self.bold_font || self.stroked,
            italic: self.italic_font,
        }
    }
}

/// A fill color from `g`, `rg`, `k` or `sc`/`scn` operands (by how many
/// there are: gray, RGB or CMYK).
fn fill_color(doc: &PdfDoc, operands: &[Object]) -> Option<u32> {
    let n: Vec<f64> = operands
        .iter()
        .filter_map(|o| number(doc, o))
        .map(|v| v.clamp(0.0, 1.0))
        .collect();
    let byte = |v: f64| (v * 255.0).round() as u32;
    let (r, g, b) = match n.as_slice() {
        [g] => (*g, *g, *g),
        [r, g, b] => (*r, *g, *b),
        [c, m, y, k] => (
            (1.0 - c) * (1.0 - k),
            (1.0 - m) * (1.0 - k),
            (1.0 - y) * (1.0 - k),
        ),
        _ => return None,
    };
    Some((byte(r) << 16) | (byte(g) << 8) | byte(b))
}

/// Whether a font (by its resource name) is bold and italic, from its
/// PostScript name.
fn font_style(doc: &PdfDoc, resources: &[&Dictionary], key: &[u8]) -> (bool, bool) {
    let font = resources.iter().find_map(|r| {
        r.get(b"Font")
            .ok()
            .and_then(|o| dict(doc, o))
            .and_then(|f| f.get(key).ok())
            .and_then(|o| dict(doc, o))
    });
    let Some(base) = font.and_then(|f| name(doc, f, b"BaseFont")) else {
        return (false, false);
    };
    // A subset tag (ABCDEF+) comes before the name.
    let base = String::from_utf8_lossy(base).to_ascii_lowercase();
    let style = base.rsplit(['-', ',', '+']).next().unwrap_or("");
    let has = |words: &[&str]| words.iter().any(|w| style.contains(w) || base.ends_with(w));
    (
        has(&["bold", "black", "heavy", "semibold", "demi"]),
        has(&["italic", "oblique"]),
    )
}

/// Walks a content stream; false if it could not be read the way the text
/// extractor reads it, so call numbers might not match.
fn scan_actual(
    doc: &PdfDoc,
    content: &[u8],
    resources: &[&Dictionary],
    depth: u32,
    budget: &mut usize,
    scan: &mut ActualScan,
) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let Ok(content) = pe::content::Content::decode(content) else {
        return false;
    };
    for op in content.operations {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        match op.operator.as_str() {
            "Tj" => {
                scan.calls += 1;
                scan.looks.push(scan.state.look());
            }
            "TJ" => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    let n = items
                        .iter()
                        .filter(|o| matches!(o, Object::String(..)))
                        .count();
                    scan.calls += n;
                    let look = scan.state.look();
                    scan.looks.extend(std::iter::repeat_n(look, n));
                }
            }
            "q" => scan.saved.push(scan.state),
            "Q" => {
                if let Some(s) = scan.saved.pop() {
                    scan.state = s;
                }
            }
            "g" | "rg" | "k" | "sc" | "scn" => {
                if let Some(c) = fill_color(doc, &op.operands) {
                    scan.state.color = c;
                }
            }
            "Tf" => {
                if let Some(Object::Name(key)) = op.operands.first() {
                    let (bold, italic) = font_style(doc, resources, key);
                    scan.state.bold_font = bold;
                    scan.state.italic_font = italic;
                }
            }
            "Tr" => {
                if let Some(mode) = op.operands.first().and_then(|o| number(doc, o)) {
                    scan.state.stroked = mode as i64 == 2 || mode as i64 == 6;
                }
            }
            "BMC" => scan.open.push(None),
            "BDC" => {
                let props = match op.operands.get(1) {
                    Some(Object::Name(n)) => resources.iter().find_map(|r| {
                        r.get(b"Properties")
                            .ok()
                            .and_then(|o| dict(doc, o))
                            .and_then(|p| p.get(n).ok())
                            .and_then(|o| dict(doc, o))
                    }),
                    Some(o) => dict(doc, o),
                    None => None,
                };
                let text = props
                    .and_then(|p| p.get(b"ActualText").ok())
                    .and_then(|o| raw_text_string(doc, o));
                let inside = scan.open.iter().any(Option::is_some);
                scan.open
                    .push(text.filter(|_| !inside).map(|t| (scan.calls, t)));
            }
            "EMC" => {
                if let Some(Some((start, text))) = scan.open.pop() {
                    if scan.calls > start {
                        scan.runs.push(ActualText {
                            start,
                            end: scan.calls,
                            text,
                        });
                    }
                }
            }
            "Do" => {
                let Some(Object::Name(key)) = op.operands.first() else {
                    continue;
                };
                let Some((_, s)) = xobject(doc, resources, key) else {
                    return false;
                };
                let bytes = if s.filters().is_ok() {
                    s.decompressed_content()
                        .unwrap_or_else(|_| s.content.clone())
                } else {
                    s.content.clone()
                };
                // The extractor reads every XObject as content, pictures
                // too; a picture's bytes rarely decode, and then it stops.
                let own = s.dict.get(b"Resources").ok().and_then(|o| dict(doc, o));
                let inner: Vec<&Dictionary> = match own {
                    Some(d) => vec![d],
                    None => resources.to_vec(),
                };
                let state = scan.state;
                if !scan_actual(doc, &bytes, &inner, depth + 1, budget, scan) {
                    return false;
                }
                scan.state = state;
            }
            _ => {}
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Pictures

/// A picture drawn on a page: its box (top-down, points) and the PDF
/// object it comes from.
struct Picture {
    top: f64,
    x0: f64,
    w: f64,
    h: f64,
    obj: Option<ObjectId>,
    file: Vec<u8>,
}

#[derive(Default)]
struct PictureStore {
    images: Images,
    by_obj: HashMap<ObjectId, u32>,
}

impl PictureStore {
    fn add(&mut self, p: &Picture) -> u32 {
        if let Some(id) = p.obj.and_then(|o| self.by_obj.get(&o)) {
            return *id;
        }
        let id = self.images.len() as u32 + 1;
        self.images.insert(id, p.file.clone());
        if let Some(o) = p.obj {
            self.by_obj.insert(o, id);
        }
        id
    }
}

type Matrix = [f64; 6];

fn mul(m: &Matrix, n: &Matrix) -> Matrix {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

fn page_pictures(doc: &PdfDoc, page: ObjectId, origin: (f64, f64)) -> Vec<Picture> {
    let Ok(content) = doc.get_page_content(page) else {
        return Vec::new();
    };
    let mut resources: Vec<&Dictionary> = Vec::new();
    if let Ok((own, inherited)) = doc.get_page_resources(page) {
        resources.extend(own);
        resources.extend(
            inherited
                .iter()
                .filter_map(|id| doc.get_dictionary(*id).ok()),
        );
    }
    let mut out = Vec::new();
    let mut budget = MAX_OPS;
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    draw(
        doc,
        &content,
        &resources,
        identity,
        0,
        &mut budget,
        &mut out,
    );
    for p in &mut out {
        p.top = origin.1 - p.top;
        p.x0 -= origin.0;
    }
    out
}

fn draw(
    doc: &PdfDoc,
    content: &[u8],
    resources: &[&Dictionary],
    ctm: Matrix,
    depth: u32,
    budget: &mut usize,
    out: &mut Vec<Picture>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(ops) = pe::content::Content::decode(content) else {
        return;
    };
    let mut stack = vec![ctm];
    for op in ops.operations {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        let top = *stack.last().unwrap_or(&ctm);
        match op.operator.as_str() {
            "q" if stack.len() < 64 => stack.push(top),
            "Q" if stack.len() > 1 => {
                stack.pop();
            }
            "cm" if op.operands.len() == 6 => {
                let m: Vec<f64> = op.operands.iter().filter_map(|o| number(doc, o)).collect();
                if let (Ok(m), Some(last)) = (<[f64; 6]>::try_from(m), stack.last_mut()) {
                    *last = mul(&m, &top);
                }
            }
            "Do" => {
                let Some(Object::Name(n)) = op.operands.first() else {
                    continue;
                };
                let Some((obj, xobj)) = xobject(doc, resources, n) else {
                    continue;
                };
                match name(doc, &xobj.dict, b"Subtype") {
                    Some(b"Image") => {
                        if let Some(p) = place(doc, obj, xobj, &top) {
                            out.push(p);
                        }
                    }
                    Some(b"Form") => {
                        let matrix = match xobj.dict.get(b"Matrix").ok().and_then(|o| deref(doc, o))
                        {
                            Some(Object::Array(a)) => {
                                let m: Vec<f64> = a.iter().filter_map(|o| number(doc, o)).collect();
                                <[f64; 6]>::try_from(m).unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
                            }
                            _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                        };
                        let mut res: Vec<&Dictionary> = Vec::new();
                        res.extend(xobj.dict.get(b"Resources").ok().and_then(|o| dict(doc, o)));
                        res.extend(resources.iter().copied());
                        let data = xobj
                            .decompressed_content()
                            .unwrap_or_else(|_| xobj.content.clone());
                        draw(doc, &data, &res, mul(&matrix, &top), depth + 1, budget, out);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn xobject<'a>(
    doc: &'a PdfDoc,
    resources: &[&'a Dictionary],
    key: &[u8],
) -> Option<(Option<ObjectId>, &'a Stream)> {
    for res in resources {
        let Some(xobjects) = res.get(b"XObject").ok().and_then(|o| dict(doc, o)) else {
            continue;
        };
        let Ok(obj) = xobjects.get(key) else {
            continue;
        };
        let id = match obj {
            Object::Reference(id) => Some(*id),
            _ => None,
        };
        if let Some(s) = stream(doc, obj) {
            return Some((id, s));
        }
    }
    None
}

fn place(doc: &PdfDoc, obj: Option<ObjectId>, s: &Stream, ctm: &Matrix) -> Option<Picture> {
    let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(u, v)| {
        (
            u * ctm[0] + v * ctm[2] + ctm[4],
            u * ctm[1] + v * ctm[3] + ctm[5],
        )
    });
    let xs = corners.map(|c| c.0);
    let ys = corners.map(|c| c.1);
    let (x0, x1) = (
        xs.iter().copied().fold(f64::INFINITY, f64::min),
        xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    );
    let (y0, y1) = (
        ys.iter().copied().fold(f64::INFINITY, f64::min),
        ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    );
    let (w, h) = (x1 - x0, y1 - y0);
    // Rules, bullets and specks drawn as pictures are not content.
    if !(w.is_finite() && h.is_finite()) || w < 16.0 || h < 16.0 {
        return None;
    }
    let file = picture_file(doc, s)?;
    Some(Picture {
        top: y1,
        x0,
        w,
        h,
        obj,
        file,
    })
}

/// A picture XObject as a JPEG (as stored) or PNG file.
fn picture_file(doc: &PdfDoc, s: &Stream) -> Option<Vec<u8>> {
    let d = &s.dict;
    if matches!(
        d.get(b"ImageMask").ok().and_then(|o| deref(doc, o)),
        Some(Object::Boolean(true))
    ) {
        return None;
    }
    let w = u32::try_from(int(doc, d, b"Width")?).ok()?;
    let h = u32::try_from(int(doc, d, b"Height")?).ok()?;
    let limits = tmo_core::image::ImageInfo {
        format: tmo_core::image::ImageFormat::Png,
        width: w,
        height: h,
        components: 4,
    };
    if w == 0 || h == 0 || !limits.within_limits() {
        return None;
    }
    let filters: Vec<&[u8]> = match d.get(b"Filter").ok().and_then(|o| deref(doc, o)) {
        None => Vec::new(),
        Some(Object::Name(n)) => vec![n.as_slice()],
        Some(Object::Array(a)) => a
            .iter()
            .filter_map(|o| match deref(doc, o) {
                Some(Object::Name(n)) => Some(n.as_slice()),
                _ => None,
            })
            .collect(),
        _ => return None,
    };
    if filters == [b"DCTDecode".as_slice()] {
        return crate::usable_image(&s.content).then(|| s.content.clone());
    }
    let space = color_space(doc, d.get(b"ColorSpace").ok()?)?;
    let bpc = int(doc, d, b"BitsPerComponent").unwrap_or(8) as u8;
    if !matches!(bpc, 1 | 2 | 4 | 8 | 16) {
        return None;
    }
    let comps = space.components();
    let row = (w as usize * comps * bpc as usize).div_ceil(8);
    let mut pixels = raw_pixels(doc, s, &filters, row, h as usize, comps, bpc)?;

    // Gray pictures with an inverted decode array (common in scans).
    if let (Space::Gray, Some(Object::Array(dec))) =
        (&space, d.get(b"Decode").ok().and_then(|o| deref(doc, o)))
    {
        if dec.first().and_then(|o| number(doc, o)) == Some(1.0) {
            pixels.iter_mut().for_each(|b| *b = !*b);
        }
    }

    let alpha = d
        .get(b"SMask")
        .ok()
        .and_then(|o| stream(doc, o))
        .and_then(|m| soft_mask(doc, m, w, h));

    let png = match (space, alpha) {
        (Space::Gray, None) => png(w, h, bpc, 0, None, &pixels, row),
        (Space::Rgb, None) => png(w, h, bpc, 2, None, &pixels, row),
        (Space::Indexed(palette), None) => png(w, h, bpc, 3, Some(&palette), &pixels, row),
        (Space::Cmyk, alpha) if bpc == 8 => {
            let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
            for px in pixels.chunks_exact(4) {
                let k = 255 - u32::from(px[3]);
                for c in &px[..3] {
                    rgb.push(((255 - u32::from(*c)) * k / 255) as u8);
                }
            }
            match alpha {
                None => png(w, h, 8, 2, None, &rgb, w as usize * 3),
                Some(a) => with_alpha(w, h, &rgb, 3, &a),
            }
        }
        (Space::Gray, Some(a)) if bpc == 8 => with_alpha(w, h, &pixels, 1, &a),
        (Space::Rgb, Some(a)) if bpc == 8 => with_alpha(w, h, &pixels, 3, &a),
        (Space::Indexed(palette), Some(a)) if bpc == 8 => {
            let rgb: Vec<u8> = pixels
                .iter()
                .flat_map(|&i| {
                    let at = usize::from(i) * 3;
                    palette.get(at..at + 3).unwrap_or(&[0, 0, 0]).to_vec()
                })
                .collect();
            with_alpha(w, h, &rgb, 3, &a)
        }
        // Alpha on pictures with fewer bits is dropped.
        (Space::Gray, Some(_)) => png(w, h, bpc, 0, None, &pixels, row),
        (Space::Rgb, Some(_)) => png(w, h, bpc, 2, None, &pixels, row),
        (Space::Indexed(palette), Some(_)) => png(w, h, bpc, 3, Some(&palette), &pixels, row),
        _ => return None,
    };
    crate::usable_image(&png).then_some(png)
}

enum Space {
    Gray,
    Rgb,
    Cmyk,
    /// An RGB palette.
    Indexed(Vec<u8>),
}

impl Space {
    fn components(&self) -> usize {
        match self {
            Space::Gray | Space::Indexed(_) => 1,
            Space::Rgb => 3,
            Space::Cmyk => 4,
        }
    }
}

fn color_space(doc: &PdfDoc, obj: &Object) -> Option<Space> {
    match deref(doc, obj)? {
        Object::Name(n) => match n.as_slice() {
            b"DeviceGray" | b"CalGray" | b"G" => Some(Space::Gray),
            b"DeviceRGB" | b"CalRGB" | b"RGB" => Some(Space::Rgb),
            b"DeviceCMYK" | b"CMYK" => Some(Space::Cmyk),
            _ => None,
        },
        Object::Array(a) => {
            let Some(Object::Name(kind)) = a.first().and_then(|o| deref(doc, o)) else {
                return None;
            };
            match kind.as_slice() {
                b"ICCBased" => {
                    let s = stream(doc, a.get(1)?)?;
                    match int(doc, &s.dict, b"N")? {
                        1 => Some(Space::Gray),
                        3 => Some(Space::Rgb),
                        4 => Some(Space::Cmyk),
                        _ => None,
                    }
                }
                b"CalGray" => Some(Space::Gray),
                b"CalRGB" => Some(Space::Rgb),
                b"Indexed" | b"I" => {
                    let base = color_space(doc, a.get(1)?)?;
                    let hival = usize::try_from(match deref(doc, a.get(2)?)? {
                        Object::Integer(i) => *i,
                        _ => return None,
                    })
                    .ok()?
                    .min(255);
                    let lookup = match deref(doc, a.get(3)?)? {
                        Object::String(b, _) => b.clone(),
                        Object::Stream(s) => s
                            .decompressed_content()
                            .unwrap_or_else(|_| s.content.clone()),
                        _ => return None,
                    };
                    let n = hival + 1;
                    let palette: Vec<u8> = match base {
                        Space::Rgb => lookup.get(..n * 3)?.to_vec(),
                        Space::Gray => lookup.get(..n)?.iter().flat_map(|&g| [g, g, g]).collect(),
                        Space::Cmyk => lookup
                            .get(..n * 4)?
                            .chunks_exact(4)
                            .flat_map(|c| {
                                let k = 255 - u32::from(c[3]);
                                [0, 1, 2].map(|i| ((255 - u32::from(c[i])) * k / 255) as u8)
                            })
                            .collect(),
                        Space::Indexed(_) => return None,
                    };
                    Some(Space::Indexed(palette))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// A picture's pixel rows, unpacked from Flate (or nothing) and any PNG
/// predictor: `h` rows of `row` bytes.
fn raw_pixels(
    doc: &PdfDoc,
    s: &Stream,
    filters: &[&[u8]],
    row: usize,
    h: usize,
    comps: usize,
    bpc: u8,
) -> Option<Vec<u8>> {
    let size = row.checked_mul(h)?;
    let data = match filters {
        [] => s.content.clone(),
        [f] if *f == b"FlateDecode" || *f == b"Fl" => {
            let mut out = Vec::new();
            flate2::read::ZlibDecoder::new(s.content.as_slice())
                .take(size as u64 + h as u64 + 1024)
                .read_to_end(&mut out)
                .ok()
                .filter(|_| true)?;
            out
        }
        _ => return None,
    };
    let params = s
        .dict
        .get(b"DecodeParms")
        .ok()
        .and_then(|o| match deref(doc, o) {
            Some(Object::Array(a)) => a.first().and_then(|o| dict(doc, o)),
            _ => dict(doc, o),
        });
    let predictor = params.and_then(|p| int(doc, p, b"Predictor")).unwrap_or(1);
    let pixels = match predictor {
        1 => data,
        10..=15 => unpredict(&data, row, h, (comps * usize::from(bpc)).div_ceil(8).max(1))?,
        _ => return None,
    };
    (pixels.len() >= size).then(|| pixels[..size].to_vec())
}

/// Undoes PNG row filters.
fn unpredict(data: &[u8], row: usize, h: usize, bpp: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; row * h];
    let mut prev = vec![0u8; row];
    for (y, line) in data.chunks(row + 1).take(h).enumerate() {
        let (&kind, src) = line.split_first()?;
        if src.len() < row {
            return None;
        }
        let cur = &mut out[y * row..(y + 1) * row];
        for x in 0..row {
            let a = if x >= bpp { cur[x - bpp] } else { 0 };
            let b = prev[x];
            let c = if x >= bpp { prev[x - bpp] } else { 0 };
            let pred = match kind {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let (pa, pb, pc) = (
                        (p - i16::from(a)).abs(),
                        (p - i16::from(b)).abs(),
                        (p - i16::from(c)).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => return None,
            };
            cur[x] = src[x].wrapping_add(pred);
        }
        prev.copy_from_slice(cur);
    }
    Some(out)
}

/// An 8-bit gray soft mask the size of its picture, as alpha values.
fn soft_mask(doc: &PdfDoc, m: &Stream, w: u32, h: u32) -> Option<Vec<u8>> {
    if int(doc, &m.dict, b"Width")? != i64::from(w) || int(doc, &m.dict, b"Height")? != i64::from(h)
    {
        return None;
    }
    if int(doc, &m.dict, b"BitsPerComponent").unwrap_or(8) != 8 {
        return None;
    }
    let filters: Vec<&[u8]> = match m.dict.get(b"Filter").ok().and_then(|o| deref(doc, o)) {
        None => Vec::new(),
        Some(Object::Name(n)) => vec![n.as_slice()],
        _ => return None,
    };
    raw_pixels(doc, m, &filters, w as usize, h as usize, 1, 8)
}

fn with_alpha(w: u32, h: u32, color: &[u8], comps: usize, alpha: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(color.len() + alpha.len());
    for (px, a) in color.chunks_exact(comps).zip(alpha) {
        out.extend_from_slice(px);
        out.push(*a);
    }
    let kind = if comps == 1 { 4 } else { 6 };
    png(w, h, 8, kind, None, &out, w as usize * (comps + 1))
}

/// Writes a PNG file (no row filters).
fn png(
    w: u32,
    h: u32,
    depth: u8,
    kind: u8,
    palette: Option<&[u8]>,
    pixels: &[u8],
    row: usize,
) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(ty);
        out.extend(data);
        let mut crc = flate2::Crc::new();
        crc.update(ty);
        crc.update(data);
        out.extend(crc.sum().to_be_bytes());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([depth, kind, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    if let Some(p) = palette {
        chunk(&mut out, b"PLTE", p);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    for line in pixels.chunks(row).take(h as usize) {
        let _ = z.write_all(&[0]);
        let _ = z.write_all(line);
    }
    let idat = z.finish().unwrap_or_default();
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    out
}

// ---------------------------------------------------------------------------
// Rows: lines and pictures, page by page, top to bottom

#[derive(Clone, Debug)]
enum RowKind {
    Text(Line),
    Picture {
        image: u32,
        width: i32,
    },
    /// Cells, in reading order, of each row of a table.
    Table(Vec<Vec<String>>),
}

#[derive(Clone, Debug)]
struct Row {
    page: usize,
    top: f64,
    kind: RowKind,
}

fn rows(pages: &[PageGlyphs], pictures: &[Vec<Picture>], store: &mut PictureStore) -> Vec<Row> {
    let (mut r, mut l) = (0usize, 0usize);
    for g in pages.iter().flat_map(|p| &p.glyphs) {
        for c in g.text.chars() {
            if is_rtl_letter(c) {
                r += 1;
            } else if c.is_alphabetic() {
                l += 1;
            }
        }
    }
    let doc_rtl = r > l;
    let mirrored = brackets_mirrored(pages);

    let mut page_lines: Vec<Vec<Line>> =
        pages.iter().map(|p| lines(p, doc_rtl, mirrored)).collect();
    drop_running_text(&mut page_lines, pages);

    // Pictures repeated in the margins of several pages are decoration.
    let mut margin_seen: HashMap<ObjectId, usize> = HashMap::new();
    for (n, pics) in pictures.iter().enumerate() {
        let height = pages.get(n).map_or(0.0, |p| p.height);
        for p in pics {
            if let Some(o) = p.obj {
                if in_margin(p.top, height) || in_margin(p.top + p.h, height) {
                    *margin_seen.entry(o).or_default() += 1;
                }
            }
        }
    }

    let mut out = Vec::new();
    for (n, lines) in page_lines.into_iter().enumerate() {
        let width = pages.get(n).map_or(0.0, |p| p.width);
        let mut page_rows: Vec<Row> = Vec::new();
        for item in tables(columns(lines, width, doc_rtl), width, doc_rtl) {
            page_rows.push(Row {
                page: n,
                top: match &item {
                    Item::Line(l) => l.y - l.size * 0.8,
                    Item::Table(top, _) => *top,
                },
                kind: match item {
                    Item::Line(l) => RowKind::Text(l),
                    Item::Table(_, cells) => RowKind::Table(cells),
                },
            });
        }
        // Text keeps its reading order (columns one after the other);
        // each picture goes before the first text below its top.
        let mut pics: Vec<&Picture> = pictures.get(n).into_iter().flatten().collect();
        pics.sort_by(|a, b| a.top.total_cmp(&b.top));
        for p in pics {
            if p.obj
                .is_some_and(|o| margin_seen.get(&o).copied().unwrap_or(0) >= 2)
            {
                continue;
            }
            let image = store.add(p);
            let at = page_rows
                .iter()
                .position(|r| !matches!(r.kind, RowKind::Picture { .. }) && r.top > p.top)
                .unwrap_or(page_rows.len());
            page_rows.insert(
                at,
                Row {
                    page: n,
                    top: p.top,
                    kind: RowKind::Picture {
                        image,
                        width: (p.w * 100.0).round() as i32,
                    },
                },
            );
        }
        out.extend(page_rows);
    }
    out
}

fn in_margin(y: f64, height: f64) -> bool {
    y < 0.08 * height || y > 0.92 * height
}

/// Leaves out page numbers and running headers and footers: short lines in
/// the top or bottom margin that are a page number, or that come back on
/// other pages (page numbers aside).
fn drop_running_text(pages: &mut [Vec<Line>], geometry: &[PageGlyphs]) {
    let key = |l: &Line| -> String {
        l.text()
            .chars()
            .filter(|c| !is_digit(*c))
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut seen: HashMap<(bool, String), usize> = HashMap::new();
    for (n, lines) in pages.iter().enumerate() {
        let h = geometry[n].height;
        let mut keys: Vec<(bool, String)> = lines
            .iter()
            .filter(|l| in_margin(l.y, h))
            .map(|l| (l.y < h / 2.0, key(l)))
            .filter(|(_, k)| !k.is_empty())
            .collect();
        keys.sort();
        keys.dedup();
        for k in keys {
            *seen.entry(k).or_default() += 1;
        }
    }
    for (n, lines) in pages.iter_mut().enumerate() {
        let h = geometry[n].height;
        lines.retain(|l| {
            if !in_margin(l.y, h) {
                return true;
            }
            let text = l.text();
            let page_number = {
                let t = text
                    .replace("صفحة", "")
                    .replace("الصفحة", "")
                    .replace("Page", "")
                    .replace("page", "")
                    .replace(" of ", " ")
                    .replace(" من ", " ");
                t.chars().any(is_digit)
                    && t.chars()
                        .all(|c| is_digit(c) || c.is_whitespace() || "-–—/|.()[]".contains(c))
            };
            let repeated = seen
                .get(&(l.y < h / 2.0, key(l)))
                .is_some_and(|&count| count >= 2);
            !(page_number || repeated)
        });
    }
}

/// Reads text set in two columns one column at a time. A stretch of the
/// page is in columns when its lines leave a common gap (the gutter) clear
/// and several of them have text on both sides of it.
fn columns(lines: Vec<Line>, page_width: f64, doc_rtl: bool) -> Vec<Line> {
    // The gutter: the gap shared by lines split in two long halves.
    let mut gutter: Option<(f64, f64)> = None;
    let mut split_lines = 0;
    for l in &lines {
        if l.segs.len() != 2 {
            continue;
        }
        let mut segs: Vec<&Seg> = l.segs.iter().collect();
        segs.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let long = segs.iter().all(|s| s.x1 - s.x0 > page_width * 0.25);
        if !long {
            continue;
        }
        let gap = (segs[0].x1, segs[1].x0);
        gutter = Some(match gutter {
            None => gap,
            Some(g) => (g.0.max(gap.0), g.1.min(gap.1)),
        });
        split_lines += 1;
    }
    let centred = |g: &(f64, f64)| {
        let mid = (g.0 + g.1) / 2.0;
        mid > page_width * 0.3 && mid < page_width * 0.7
    };
    let Some((g0, g1)) = gutter.filter(|g| g.1 - g.0 > 2.0 && split_lines >= 2 && centred(g))
    else {
        return lines;
    };
    let mid = (g0 + g1) / 2.0;
    let crosses = |l: &Line| l.segs.iter().any(|s| s.x0 < g0 - 1.0 && s.x1 > g1 + 1.0);
    let half = |l: &Line, left: bool| -> Option<Line> {
        let segs: Vec<Seg> = l
            .segs
            .iter()
            .filter(|s| ((s.x0 + s.x1) / 2.0 < mid) == left)
            .cloned()
            .collect();
        if segs.is_empty() {
            return None;
        }
        let x0 = segs.iter().map(|s| s.x0).fold(f64::INFINITY, f64::min);
        let x1 = segs.iter().map(|s| s.x1).fold(f64::NEG_INFINITY, f64::max);
        Some(Line {
            x0,
            x1,
            segs,
            ..l.clone()
        })
    };

    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if crosses(&lines[i]) {
            out.push(lines[i].clone());
            i += 1;
            continue;
        }
        // A stretch of lines that keep clear of the gutter.
        let mut j = i;
        while j < lines.len() && !crosses(&lines[j]) {
            j += 1;
        }
        let stretch = &lines[i..j];
        let both = stretch
            .iter()
            .filter(|l| l.segs.iter().any(|s| s.x1 < mid) && l.segs.iter().any(|s| s.x0 > mid))
            .count();
        if both >= 2 {
            let (first, second) = if doc_rtl {
                (false, true)
            } else {
                (true, false)
            };
            for side in [first, second] {
                let halves: Vec<Line> = stretch.iter().filter_map(|l| half(l, side)).collect();
                let x0 = halves.iter().map(|l| l.x0).fold(f64::INFINITY, f64::min);
                let x1 = halves
                    .iter()
                    .map(|l| l.x1)
                    .fold(f64::NEG_INFINITY, f64::max);
                out.extend(halves.into_iter().map(|l| Line {
                    column: Some(x1 - x0),
                    ..l
                }));
            }
        } else {
            out.extend(stretch.iter().cloned());
        }
        i = j;
    }
    out
}

enum Item {
    Line(Line),
    /// Top, then the cells of each row in reading order.
    Table(f64, Vec<Vec<String>>),
}

fn is_marker(text: &str) -> bool {
    marker(text).is_some_and(|(_, rest)| rest.is_empty())
}

/// Finds tables (two or more rows of aligned cells) among a page's lines.
fn tables(lines: Vec<Line>, page_width: f64, doc_rtl: bool) -> Vec<Item> {
    let multi = |l: &Line| {
        let cells = l.segs.len() - usize::from(is_marker(&l.segs[0].text));
        cells >= 2
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if !multi(&lines[i]) {
            out.push(Item::Line(lines[i].clone()));
            i += 1;
            continue;
        }
        // Rows with the same number of cells, each under its column (a
        // centred header may be a little off).
        let first = &lines[i];
        let by_x = |l: &Line| {
            let mut segs: Vec<(f64, f64)> = l.segs.iter().map(|s| (s.x0, s.x1)).collect();
            segs.sort_by(|a, b| a.0.total_cmp(&b.0));
            segs
        };
        let mut columns = by_x(first);
        let mut j = i + 1;
        while j < lines.len() {
            let l = &lines[j];
            let prev = &lines[j - 1];
            let segs = by_x(l);
            let slack = 3.0 * l.size;
            let overlaps =
                |a: (f64, f64), b: (f64, f64), pad: f64| a.0 - pad < b.1 && b.0 < a.1 + pad;
            let aligned = segs.len() == columns.len()
                && segs.iter().enumerate().all(|(k, &s)| {
                    overlaps(s, columns[k], slack)
                        && (k == 0 || !overlaps(s, columns[k - 1], 0.0))
                        && columns.get(k + 1).is_none_or(|&c| !overlaps(s, c, 0.0))
                });
            let close = l.y - prev.y <= 3.5 * prev.size.max(l.size);
            if !(aligned && close) {
                break;
            }
            for (c, s) in columns.iter_mut().zip(&segs) {
                *c = (c.0.min(s.0), c.1.max(s.1));
            }
            j += 1;
        }
        if j - i < 2 {
            out.push(Item::Line(lines[i].clone()));
            i += 1;
            continue;
        }
        let group = &lines[i..j];
        let cells: usize = group.iter().map(|l| l.segs.len()).sum();
        let chars: usize = group
            .iter()
            .flat_map(|l| &l.segs)
            .map(|s| s.text.chars().count())
            .sum();
        let wide = group
            .iter()
            .flat_map(|l| &l.segs)
            .all(|s| s.x1 - s.x0 > page_width * 0.28);
        if wide && chars / cells.max(1) > 30 {
            // Long text side by side that the column pass did not split:
            // not a table.
            out.extend(group.iter().cloned().map(Item::Line));
        } else {
            let top = first.y - first.size * 0.8;
            let rows = group
                .iter()
                .map(|l| {
                    let mut segs = l.segs.clone();
                    // Cells in the document's reading order, whatever the
                    // direction of each row's own text.
                    segs.sort_by(|a, b| a.x0.total_cmp(&b.x0));
                    if doc_rtl {
                        segs.reverse();
                    }
                    segs.into_iter().map(|s| s.rich).collect()
                })
                .collect();
            out.push(Item::Table(top, rows));
        }
        i = j;
    }
    out
}

// ---------------------------------------------------------------------------
// Looks in text

// While lines are joined into blocks, a piece of text that does not look
// like plain body text carries its look in characters from a private-use
// plane: flags (bold, italic), the color in two halves, the size as a
// percentage of its line's, then the text, then an end. `restyle` turns
// them into marks once the blocks are made.
const LOOK_FLAGS: u32 = 0xF0000;
const LOOK_HI: u32 = 0xF1000;
const LOOK_LO: u32 = 0xF2000;
const LOOK_SIZE: u32 = 0xF3000;
const LOOK_END: char = '\u{FFFFD}';

fn is_look(c: char) -> bool {
    (LOOK_FLAGS..LOOK_SIZE + 0x1000).contains(&(c as u32)) || c == LOOK_END
}

/// Appends `text`, marked with its look when that is not plain body text.
fn wrap(out: &mut String, text: &str, look: Look, pct: u32) {
    // Text near white is taken for text on a shaded box, which is not
    // kept: shown on white it would vanish.
    let (r, g, b) = (
        look.color >> 16,
        (look.color >> 8) & 0xFF,
        look.color & 0xFF,
    );
    let color = if r.min(g).min(b) > 225 { 0 } else { look.color };
    let sized = !(85..=115).contains(&pct);
    if text.trim().is_empty() || (!look.bold && !look.italic && color == 0 && !sized) {
        out.push_str(text);
        return;
    }
    let ch = |base: u32, v: u32| char::from_u32(base + v).unwrap_or(LOOK_END);
    if look.bold || look.italic {
        out.push(ch(
            LOOK_FLAGS,
            u32::from(look.bold) | u32::from(look.italic) << 1,
        ));
    }
    if color != 0 {
        out.push(ch(LOOK_HI, color >> 12));
        out.push(ch(LOOK_LO, color & 0xFFF));
    }
    if sized {
        out.push(ch(LOOK_SIZE, pct.min(0xFFF)));
    }
    out.push_str(text);
    out.push(LOOK_END);
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Marked {
    flags: u32,
    color: u32,
    pct: u32,
}

/// Spans for text with looks marked in. `base` is the block's size in tu,
/// for size marks; `heading` leaves bold out (headings are bold anyway).
fn spans(text: &str, base: Option<i32>, heading: bool, body: u32) -> Vec<Span> {
    let mut chars: Vec<(char, Marked)> = Vec::new();
    let mut cur = Marked::default();
    for c in text.chars() {
        let v = c as u32;
        if c == LOOK_END {
            cur = Marked::default();
        } else if (LOOK_FLAGS..LOOK_HI).contains(&v) {
            cur.flags = v - LOOK_FLAGS;
        } else if (LOOK_HI..LOOK_LO).contains(&v) {
            cur.color = (cur.color & 0xFFF) | (v - LOOK_HI) << 12;
        } else if (LOOK_LO..LOOK_SIZE).contains(&v) {
            cur.color = (cur.color & !0xFFF) | (v - LOOK_LO);
        } else if (LOOK_SIZE..LOOK_SIZE + 0x1000).contains(&v) {
            cur.pct = v - LOOK_SIZE;
        } else {
            chars.push((c, cur));
        }
    }
    // Spaces between two pieces that look the same look like them.
    let n = chars.len();
    for i in 0..n {
        if !chars[i].0.is_whitespace() {
            continue;
        }
        let before = chars[..i].iter().rev().find(|c| !c.0.is_whitespace());
        let after = chars[i + 1..].iter().find(|c| !c.0.is_whitespace());
        if let (Some(a), Some(b)) = (before, after) {
            if a.1 == b.1 {
                chars[i].1 = a.1;
            }
        }
    }
    let marks = |m: Marked| {
        let mut out = Vec::new();
        if m.flags & 1 != 0 && !heading {
            out.push(Mark::Simple(SimpleMark::Bold));
        }
        if m.flags & 2 != 0 {
            out.push(Mark::Simple(SimpleMark::Italic));
        }
        if m.color != 0 && m.color != body {
            out.push(Mark::Color {
                color: format!("#{:06X}", m.color),
            });
        }
        if let (Some(base), true) = (base, m.pct != 0 && m.pct != 100) {
            let size = (i64::from(base) * i64::from(m.pct) / 100).clamp(400, 20_000) as i32;
            out.push(Mark::Size { size });
        }
        out
    };
    let mut out: Vec<Span> = Vec::new();
    let mut last: Option<Marked> = None;
    for (c, m) in chars {
        match out.last_mut() {
            Some(span) if last == Some(m) => span.text.push(c),
            _ => {
                out.push(Span {
                    text: c.to_string(),
                    marks: marks(m),
                });
                last = Some(m);
            }
        }
    }
    // Neighbours that came out with the same marks (a look that only
    // differed in what was dropped) are one span.
    let mut merged: Vec<Span> = Vec::new();
    for span in out {
        match merged.last_mut() {
            Some(prev) if prev.marks == span.marks => prev.text.push_str(&span.text),
            _ => merged.push(span),
        }
    }
    merged
}

/// Turns the looks marked into a block's text into marks; `body` is the
/// color of body text.
fn restyle(block: &mut Block, body: u32) {
    let fix = |content: &mut Vec<Span>, base: Option<i32>, heading: bool| {
        if content.iter().any(|s| s.text.chars().any(is_look)) {
            let text: String = content.iter().map(|s| s.text.as_str()).collect();
            *content = spans(&text, base, heading, body);
        }
    };
    let restyle = |b: &mut Block| restyle(b, body);
    match block {
        Block::Paragraph { content, .. } => fix(content, Some(1200), false),
        Block::Heading { content, .. } => fix(content, None, true),
        Block::List { items, .. } => items.iter_mut().flatten().for_each(restyle),
        Block::Quote { blocks, .. } => blocks.iter_mut().for_each(restyle),
        Block::Table { rows, .. } => rows
            .iter_mut()
            .flatten()
            .flat_map(|c| c.blocks.iter_mut())
            .for_each(restyle),
        _ => {}
    }
}

/// What is left of `rich` after the first `n` bytes of its plain text.
fn after_plain(rich: &str, n: usize) -> &str {
    let mut seen = 0;
    for (i, c) in rich.char_indices() {
        if seen >= n {
            return &rich[i..];
        }
        if !is_look(c) {
            seen += c.len_utf8();
        }
    }
    ""
}

// ---------------------------------------------------------------------------
// Blocks

/// A list marker at the start of a line: `(ordered, rest of the line)`.
fn marker(text: &str) -> Option<(bool, &str)> {
    let mut chars = text.char_indices();
    let (_, first) = chars.next()?;
    if matches!(
        first,
        '•' | '◦'
            | '▪'
            | '▫'
            | '‣'
            | '●'
            | '○'
            | '■'
            | '□'
            | '◆'
            | '◇'
            | '➢'
            | '➤'
            | '►'
            | '✓'
            | '✔'
            | '-'
            | '–'
            | '—'
            | '*'
            | '·'
    ) {
        let rest = &text[first.len_utf8()..];
        if rest.is_empty() || rest.starts_with(' ') {
            return Some((false, rest.trim_start()));
        }
        return None;
    }
    // 1. 1) (1) ١. أ) a.
    let body = text.strip_prefix('(').unwrap_or(text);
    let digits = body.chars().take_while(|c| is_digit(*c)).count();
    let letter = digits == 0
        && body
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || ('ء'..='ي').contains(&c));
    let len: usize = if digits > 0 && digits <= 3 {
        body.chars().take(digits).map(char::len_utf8).sum()
    } else if letter {
        body.chars().next().map_or(0, char::len_utf8)
    } else {
        return None;
    };
    let after = &body[len..];
    let punct = after.chars().next()?;
    if !matches!(punct, '.' | ')' | '-' | '/' | '،') {
        return None;
    }
    let rest = &after[punct.len_utf8()..];
    if !(rest.is_empty() || rest.starts_with(' ')) {
        return None;
    }
    // A single letter followed by "." is more often an initial than a list.
    if letter && punct == '.' && text.len() > 40 {
        return None;
    }
    Some((true, rest.trim_start()))
}

struct Ids(usize);

impl Ids {
    fn next(&mut self, prefix: &str) -> String {
        self.0 += 1;
        format!("{prefix}{}", self.0)
    }
}

fn para(ids: &mut Ids, text: String) -> Block {
    Block::Paragraph {
        style: Default::default(),
        id: ids.next("p"),
        content: vec![Span::plain(text)],
    }
}

/// Joins wrapped lines: Latin words split with a hyphen are put back
/// together.
fn join(a: &mut String, b: &str) {
    let mut tail = a.chars().rev().filter(|c| !is_look(*c));
    let hyphen = tail.next() == Some('-') && tail.next().is_some_and(|c| c.is_ascii_alphabetic());
    if hyphen
        && b.chars()
            .find(|c| !is_look(*c))
            .is_some_and(|c| c.is_ascii_lowercase())
    {
        if let Some(i) = a.rfind('-') {
            a.remove(i);
        }
    } else if !a.is_empty() {
        a.push(' ');
    }
    a.push_str(b);
}

/// Where a line starts in its reading direction: distance from the left
/// edge (LTR) or from the right edge (RTL) of the page.
fn start(l: &Line, page_width: f64) -> f64 {
    if l.rtl {
        page_width - l.x1
    } else {
        l.x0
    }
}

struct ListItem {
    level: usize,
    ordered: bool,
    text: String,
}

fn list_blocks(ids: &mut Ids, items: &[ListItem], level: usize) -> Vec<Block> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let ordered = items[i].ordered;
        let mut entries: Vec<Vec<Block>> = Vec::new();
        while i < items.len() && items[i].level == level && items[i].ordered == ordered {
            let mut entry = vec![para(ids, items[i].text.clone())];
            i += 1;
            let start = i;
            while i < items.len() && items[i].level > level {
                i += 1;
            }
            if i > start {
                entry.extend(list_blocks(ids, &items[start..i], level + 1));
            }
            entries.push(entry);
        }
        if entries.is_empty() {
            // Deeper items with no parent at this level.
            let start = i;
            while i < items.len() && items[i].level > level {
                i += 1;
            }
            out.extend(list_blocks(ids, &items[start..i], level + 1));
            continue;
        }
        out.push(Block::List {
            style: Default::default(),
            id: ids.next("l"),
            ordered,
            items: entries,
        });
    }
    out
}

fn blocks(rows: Vec<Row>, pages: &[PageGlyphs]) -> Vec<Block> {
    // The body text size: the size most text is set in.
    let mut weight: HashMap<i64, usize> = HashMap::new();
    for r in &rows {
        if let RowKind::Text(l) = &r.kind {
            *weight.entry((l.size * 2.0).round() as i64).or_default() += l.text().chars().count();
        }
    }
    let body = weight
        .iter()
        .max_by_key(|&(s, n)| (*n, -*s))
        .map_or(12.0, |(s, _)| *s as f64 / 2.0);
    let is_heading = |l: &Line| l.size >= body * 1.15 && l.text().chars().count() <= 200;
    let mut heading_sizes: Vec<i64> = rows
        .iter()
        .filter_map(|r| match &r.kind {
            RowKind::Text(l) if is_heading(l) => Some((l.size * 2.0).round() as i64),
            _ => None,
        })
        .collect();
    heading_sizes.sort_unstable_by(|a, b| b.cmp(a));
    heading_sizes.dedup();
    let level = |l: &Line| {
        let s = (l.size * 2.0).round() as i64;
        heading_sizes
            .iter()
            .position(|h| *h == s)
            .unwrap_or(0)
            .min(5) as u8
            + 1
    };

    // The width of a full line of body text, per page.
    let full_width: Vec<f64> = (0..pages.len())
        .map(|n| {
            rows.iter()
                .filter(|r| r.page == n)
                .filter_map(|r| match &r.kind {
                    RowKind::Text(l)
                        if l.column.is_none() && (l.size - body).abs() < 0.15 * body =>
                    {
                        Some(l.x1 - l.x0)
                    }
                    _ => None,
                })
                .fold(0.0, f64::max)
        })
        .collect();

    // How far apart lines of a paragraph are: 1.75 em covers single and
    // one-and-a-half spacing; where the body is set wider (double spacing),
    // the usual distance between its lines, with room for a little more.
    let mut pitches: HashMap<i64, usize> = HashMap::new();
    let mut prev: Option<(usize, f64)> = None;
    for r in &rows {
        let RowKind::Text(l) = &r.kind else {
            prev = None;
            continue;
        };
        if (l.size - body).abs() >= 0.15 * body || l.column.is_some() {
            prev = None;
            continue;
        }
        if let Some((page, y)) = prev {
            let gap = l.y - y;
            if page == r.page && gap > 0.5 * body && gap < 4.0 * body {
                *pitches
                    .entry((gap / body * 20.0).round() as i64)
                    .or_default() += 1;
            }
        }
        prev = Some((r.page, l.y));
    }
    let pitch = pitches
        .into_iter()
        .max_by_key(|&(p, n)| (n, -p))
        .map_or(0.0, |(p, _)| p as f64 / 20.0);
    let line_gap = 1.75f64.max(pitch * 1.12);

    // The left and right edges of the body text, per page: where full
    // lines start and end.
    let edges: Vec<(f64, f64)> = (0..pages.len())
        .map(|n| {
            let full = full_width.get(n).copied().unwrap_or(0.0);
            let (mut left, mut right) = (f64::INFINITY, f64::NEG_INFINITY);
            for r in rows.iter().filter(|r| r.page == n) {
                if let RowKind::Text(l) = &r.kind {
                    if l.column.is_none() && full > 0.0 && l.x1 - l.x0 >= 0.8 * full {
                        left = left.min(l.x0);
                        right = right.max(l.x1);
                    }
                }
            }
            if left < right {
                (left, right)
            } else {
                (0.0, pages.get(n).map_or(0.0, |p| p.width))
            }
        })
        .collect();
    // How a short line sits between the edges: centred, or against the
    // far edge.
    let align_of = |l: &Line, page: usize| -> Option<Align> {
        let (left, right) = edges.get(page).copied()?;
        let width = right - left;
        if l.column.is_some() || width <= 0.0 || l.x1 - l.x0 >= 0.85 * width {
            return None;
        }
        let tol = l.size.max(0.02 * width);
        let mid = (l.x0 + l.x1) / 2.0;
        if (mid - (left + right) / 2.0).abs() <= tol && l.x0 > left + 2.0 * l.size {
            Some(Align::Center)
        } else if (!l.rtl && (l.x1 - right).abs() <= tol && l.x0 > left + 4.0 * l.size)
            || (l.rtl && (l.x0 - left).abs() <= tol && l.x1 < right - 4.0 * l.size)
        {
            Some(Align::End)
        } else {
            None
        }
    };
    // Whether a line runs from edge to edge (a justified line).
    let flush = |l: &Line, page: usize| {
        edges.get(page).is_some_and(|&(left, right)| {
            l.column.is_none() && (l.x0 - left).abs() <= 1.0 && (l.x1 - right).abs() <= 1.0
        })
    };

    let mut ids = Ids(0);
    let mut out: Vec<Block> = Vec::new();

    enum Open {
        None,
        Heading {
            level: u8,
            text: String,
            last: Line,
            align: Option<Align>,
        },
        Para {
            text: String,
            last: Line,
            page: usize,
            align: Option<Align>,
            /// Lines so far, and whether all but the last run edge to edge.
            lines: usize,
            flush: bool,
        },
        List {
            items: Vec<ListItem>,
            indents: Vec<f64>,
            last: Line,
            page: usize,
            text_start: f64,
        },
    }
    let mut open = Open::None;

    fn close(open: &mut Open, out: &mut Vec<Block>, ids: &mut Ids) {
        match std::mem::replace(open, Open::None) {
            Open::None => {}
            Open::Heading {
                level, text, align, ..
            } => out.push(Block::Heading {
                style: BlockStyle {
                    align,
                    ..Default::default()
                },
                id: ids.next("h"),
                level,
                content: vec![Span::plain(text)],
            }),
            Open::Para {
                text,
                align,
                lines,
                flush,
                ..
            } => {
                let mut block = para(ids, text);
                if let Block::Paragraph { style, .. } = &mut block {
                    style.align = if lines >= 2 && flush {
                        Some(Align::Justify)
                    } else {
                        align
                    };
                }
                out.push(block);
            }
            Open::List { items, .. } => out.extend(list_blocks(ids, &items, 0)),
        }
    }

    // Does `l` carry on the text of `last`?
    let follows = |last: &Line, last_page: usize, l: &Line, page: usize| -> bool {
        if (l.size - last.size).abs() > 0.12 * last.size.max(l.size) {
            return false;
        }
        let width = last
            .column
            .unwrap_or_else(|| full_width.get(last_page).copied().unwrap_or(0.0));
        let full = last.x1 - last.x0 >= 0.8 * width;
        let ends_sentence = || last.text().ends_with(['.', '!', '?', '؟', ':', '։', '۔']);
        let side_by_side = l.x1 < last.x0 || l.x0 > last.x1;
        if page == last_page && l.y < last.y && side_by_side {
            // From the foot of one column to the head of the next.
            full && !ends_sentence()
        } else if page == last_page {
            let gap = l.y - last.y;
            gap > 0.0 && gap <= line_gap * last.size.max(l.size) && full
        } else {
            // Over a page break: only if the last line was full and did not
            // end a sentence.
            page == last_page + 1 && full && !ends_sentence()
        }
    };

    for row in rows {
        let page_width = pages.get(row.page).map_or(0.0, |p| p.width);
        let line = match row.kind {
            RowKind::Picture { image, width } => {
                close(&mut open, &mut out, &mut ids);
                out.push(Block::Image {
                    place: Default::default(),
                    caption: Vec::new(),
                    style: Default::default(),
                    id: ids.next("i"),
                    image,
                    alt: String::new(),
                    width: Some(width),
                });
                continue;
            }
            RowKind::Table(rows) => {
                close(&mut open, &mut out, &mut ids);
                let rows = rows
                    .into_iter()
                    .map(|cells| {
                        cells
                            .into_iter()
                            .map(|c| tmo_core::model::Cell::new(vec![para(&mut ids, c)]))
                            .collect()
                    })
                    .collect();
                out.push(Block::Table {
                    border: None,
                    header_rows: 0,
                    style: Default::default(),
                    widths: None,
                    id: ids.next("t"),
                    rows,
                });
                continue;
            }
            RowKind::Text(l) => l,
        };
        let text = line.text();
        let rich = line.rich();

        if is_heading(&line) {
            let lv = level(&line);
            let here = align_of(&line, row.page);
            if let Open::Heading {
                level,
                text: t,
                last,
                align,
            } = &mut open
            {
                if *level == lv && line.y - last.y <= 1.8 * line.size && line.y > last.y {
                    join(t, &rich);
                    if *align != here {
                        *align = None;
                    }
                    *last = line;
                    continue;
                }
            }
            close(&mut open, &mut out, &mut ids);
            open = Open::Heading {
                level: lv,
                text: rich,
                last: line,
                align: here,
            };
            continue;
        }

        // Markers may be a cell of their own (a tab after them).
        let item = if line.segs.len() >= 2 && is_marker(&line.segs[0].text) {
            marker(&line.segs[0].text).map(|(ordered, _)| {
                let rest: Vec<&str> = line.segs[1..].iter().map(|s| s.rich.as_str()).collect();
                (
                    ordered,
                    rest.join(" "),
                    start_of(&line.segs[1], &line, page_width),
                )
            })
        } else {
            marker(&text).map(|(o, rest)| {
                let rest = after_plain(&rich, text.len() - rest.len());
                // An end left over from a marker that had its own look.
                let rest = rest.strip_prefix(LOOK_END).unwrap_or(rest);
                (o, rest.trim_start().to_string(), start(&line, page_width))
            })
        };

        if let Some((ordered, rest, text_start)) = item {
            let indent = start(&line, page_width);
            if !matches!(open, Open::List { .. }) {
                close(&mut open, &mut out, &mut ids);
                open = Open::List {
                    items: Vec::new(),
                    indents: Vec::new(),
                    last: line.clone(),
                    page: row.page,
                    text_start,
                };
            }
            if let Open::List {
                items,
                indents,
                last,
                page,
                text_start: ts,
            } = &mut open
            {
                let em = line.size;
                while indents.last().is_some_and(|&top| indent < top - 0.6 * em) {
                    indents.pop();
                }
                if indents.last().is_none_or(|&top| indent > top + 0.6 * em) {
                    indents.push(indent);
                }
                items.push(ListItem {
                    level: indents.len() - 1,
                    ordered,
                    text: rest,
                });
                *last = line;
                *page = row.page;
                *ts = text_start;
            }
            continue;
        }

        match &mut open {
            Open::List {
                items,
                last,
                page,
                text_start,
                ..
            } => {
                let aligned = (start(&line, page_width) - *text_start).abs() <= 1.2 * line.size;
                let gap_ok = row.page == *page
                    && line.y > last.y
                    && line.y - last.y <= line_gap * last.size.max(line.size);
                if aligned && gap_ok && (line.size - last.size).abs() <= 0.12 * last.size {
                    if let Some(it) = items.last_mut() {
                        join(&mut it.text, &rich);
                    }
                    *last = line;
                    continue;
                }
            }
            Open::Para {
                text: t,
                last,
                page,
                align,
                lines,
                flush: all_flush,
            } => {
                // A first-line indent moves where the line starts but not
                // where it ends; centred lines move both.
                let far = |l: &Line| if l.rtl { l.x0 } else { l.x1 };
                let indented = start(&line, page_width)
                    > start(last, pages.get(*page).map_or(0.0, |p| p.width)) + line.size
                    && (far(&line) - far(last)).abs() <= 0.5 * line.size;
                // A first-line indent starts a paragraph (unless the text
                // moved on to the next column).
                let below = line.y > last.y;
                if follows(last, *page, &line, row.page)
                    && !(row.page == *page && below && indented)
                {
                    join(t, &rich);
                    *all_flush &= flush(last, *page);
                    *lines += 1;
                    if *align != align_of(&line, row.page) {
                        *align = None;
                    }
                    *last = line;
                    *page = row.page;
                    continue;
                }
            }
            _ => {}
        }
        close(&mut open, &mut out, &mut ids);
        open = Open::Para {
            text: rich,
            align: align_of(&line, row.page),
            last: line,
            page: row.page,
            lines: 1,
            flush: true,
        };
    }
    close(&mut open, &mut out, &mut ids);

    // Pictures need a description; until someone writes one, say what it is.
    let rtl = out
        .iter()
        .filter_map(|b| b.own_text())
        .any(|t| t.chars().any(is_rtl_letter));
    for b in &mut out {
        if let Block::Image { alt, .. } = b {
            if alt.is_empty() {
                *alt = if rtl { "صورة" } else { "Picture" }.to_string();
            }
        }
    }
    out
}

/// Where a segment starts, in its line's reading direction.
fn start_of(seg: &Seg, line: &Line, page_width: f64) -> f64 {
    if line.rtl {
        page_width - seg.x1
    } else {
        seg.x0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-page PDF with the given page content and a Helvetica /F1.
    fn tiny_pdf(content: &str) -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] \
             /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
                .to_string(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len() + 1
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica \
             /Encoding /WinAnsiEncoding >>"
                .to_string(),
        ];
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
        for o in offsets {
            out.extend(format!("{o:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .bytes(),
        );
        out
    }

    #[test]
    fn centred_double_spaced_lines_make_paragraphs() {
        // Lines centred on the page, 2.8 em apart, paragraphs a little
        // further apart: each line starts somewhere else, and that is not
        // a first-line indent.
        let (size, pitch, para) = (6.0, 16.8, 20.0);
        let paragraphs = [
            vec![
                "one two three four five six seven eight",
                "nine ten eleven twelve thirteen four",
                "fifteen sixteen seventeen eighteen ni",
                "the end of it.",
            ],
            vec![
                "another one two three four five six se",
                "seven eight nine ten eleven twelve th",
                "the end too.",
            ],
        ];
        let mut content = String::new();
        let mut y = 280.0;
        for lines in &paragraphs {
            for l in lines {
                let width = l.len() as f64 * 0.5 * size;
                content += &format!(
                    "BT /F1 {size} Tf 1 0 0 1 {:.1} {y:.1} Tm ({l}) Tj ET\n",
                    150.0 - width / 2.0
                );
                y -= pitch;
            }
            y -= para - pitch;
        }
        let content = to_content(&tiny_pdf(&content)).unwrap();
        let texts: Vec<String> = content
            .blocks
            .iter()
            .filter_map(|b| b.own_text())
            .map(|t| t.to_string())
            .collect();
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert!(texts[0].starts_with("one two") && texts[0].ends_with("the end of it."));
        assert!(texts[1].starts_with("another") && texts[1].ends_with("the end too."));
    }

    #[test]
    fn actual_text_stands_for_its_glyphs_and_typed_quotes_stay() {
        // Drawn left to right, each glyph with the text it stands for, as
        // LibreOffice writes Arabic: the quotes as typed, and a dal whose
        // shadda is a glyph of its own that the font maps to nothing (so
        // its code reads as a Latin "G").
        let glyph = |x: f64, y: f64, actual: &str, shown: &str| {
            let hex: String = std::iter::once(0xFEFFu16)
                .chain(actual.encode_utf16())
                .map(|u| format!("{u:04X}"))
                .collect();
            format!(
                "/Span <</ActualText <{hex}>>> BDC BT /F1 12 Tf 1 0 0 1 {x} {y} Tm ({shown}) Tj ET EMC\n"
            )
        };
        let mut content = String::new();
        content += &glyph(100.0, 200.0, "»", "a");
        content += &glyph(108.0, 200.0, "ج", "b");
        content += &glyph(116.0, 200.0, "ب", "c");
        content += "/Span <</ActualText <FEFF062F0651>>> BDC \
             BT /F1 12 Tf 1 0 0 1 125 202 Tm (G) Tj ET \
             BT /F1 12 Tf 1 0 0 1 124 200 Tm (d) Tj ET EMC\n";
        content += &glyph(132.0, 200.0, "«", "e");
        let content = to_content(&tiny_pdf(&content)).unwrap();
        let Block::Paragraph { content: spans, .. } = &content.blocks[0] else {
            panic!("{:?}", content.blocks);
        };
        let text: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(text, "«دّبج»");
    }

    fn order(units: &[&str], rtl: bool) -> String {
        reading_order(units.iter().map(|s| s.to_string()).collect(), rtl, true)
    }

    #[test]
    fn glyph_text_stored_in_drawn_order_is_turned_back() {
        let unit = |s: &str| logical_unit(s.to_owned());
        // Logical: a letter and its mark, a lam-alef, Latin, one letter.
        for s in ["صُ", "اً", "لا", "fi", "ب", "ًٌ"] {
            assert_eq!(unit(s), s);
        }
        // Drawn: the mark first, or alef before lam.
        assert_eq!(unit("ُص"), "صُ");
        assert_eq!(unit("ًا"), "اً");
        assert_eq!(unit("ال"), "لا");
    }

    #[test]
    fn right_to_left_lines_are_put_back_in_reading_order() {
        // Drawn left to right: "TMO مشروع تقرير".
        let drawn = [
            "T", "M", "O", " ", "ع", "و", "ر", "ش", "م", " ", "ر", "ي", "ر", "ق", "ت",
        ];
        assert_eq!(order(&drawn, true), "تقرير مشروع TMO");
        // A number with its sign (drawn on its left, as in Arabic), and
        // mirrored brackets.
        let drawn = [
            "%", "1", "2", " ", "ة", "ب", "س", "ن", "ب", " ", "(", "ا", "د", "ج", ")",
        ];
        assert_eq!(order(&drawn, true), "(جدا) بنسبة 12%");
        // A ligature's letters stay in order; Arabic-Indic digits too.
        let drawn = ["١", "٢", " ", "لا"];
        assert_eq!(order(&drawn, true), "لا ١٢");
        // Arabic inside an English line, with a number in it.
        let drawn = [
            "s", "e", "e", " ", "ة", "ح", "ف", "ص", " ", "1", "2", " ", "ن", "ي", "ب", " ", "o",
            "k",
        ];
        assert_eq!(order(&drawn, false), "see بين 12 صفحة ok");
    }

    #[test]
    fn presentation_forms_become_letters() {
        assert_eq!(clean("\u{FEDF}\u{FEE4}\u{FE8E}"), "لما");
        assert_eq!(clean("\u{FEFB}"), "لا");
        assert_eq!(clean("\u{F0B7}\u{200F}x\u{0007}"), "•x");
    }

    #[test]
    fn list_markers() {
        assert_eq!(marker("• بند"), Some((false, "بند")));
        assert_eq!(marker("1. أول"), Some((true, "أول")));
        assert_eq!(marker("١) أول"), Some((true, "أول")));
        assert_eq!(marker("(3) third"), Some((true, "third")));
        assert_eq!(marker("2026 سنة"), None);
        assert_eq!(marker("-5 degrees"), None);
        assert_eq!(marker("3.5 كجم"), None);
    }

    #[test]
    fn png_writer_makes_readable_files() {
        let file = png(2, 1, 8, 2, None, &[255, 0, 0, 0, 0, 255], 6);
        let info = tmo_core::image::image_info(&file).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        let rows = unpredict(&[2, 1, 1, 1, 2, 2, 2], 3, 2, 1);
        assert_eq!(rows, None, "a short row is refused");
        let rows = unpredict(&[1, 1, 1, 1, 2, 1, 1, 1], 3, 2, 1).unwrap();
        assert_eq!(rows, [1, 2, 3, 2, 3, 4]);
    }
}
