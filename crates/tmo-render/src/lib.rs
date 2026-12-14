// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! # tmo-render
//!
//! Draws the fixed pages of a TMO document. Everything comes from the file
//! itself: the `LAYT` chunk says where each glyph goes, and the embedded
//! `FONT` chunks supply the glyph outlines. No system fonts are used, so a
//! page looks the same everywhere (spec §4.4).
//!
//! Besides the picture of a page, this crate builds its *text layer*: for
//! every line, the exact logical text and the box it occupies. Viewers lay
//! that text invisibly over the drawing, so selection, copy and search work
//! on the real text instead of on guesses from glyph positions.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use serde::Serialize;
use tmo_core::model::{Block, Direction, GlyphItem, Item, Page};
use tmo_core::Document;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("the document has no fixed layout (profile \"reflow\")")]
    NotFixed,
    #[error("page {0} does not exist")]
    NoSuchPage(usize),
    #[error("embedded font {0} cannot be parsed")]
    BadFont(u32),
}

type Result<T> = std::result::Result<T, RenderError>;

/// One SVG unit per point; coordinates keep two decimals (exact tu).
fn pt(tu: impl Into<f64>) -> f64 {
    tu.into() / 100.0
}

/// A number with at most `places` decimals and no trailing zeros.
fn num(v: f64, places: usize) -> String {
    let s = format!("{v:.places$}");
    if s.contains('.') {
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" {
            "0".into()
        } else {
            s.into()
        }
    } else {
        s
    }
}

/// Collects a glyph outline as an SVG path in font units (y up).
struct Sink(String);

impl Sink {
    fn p(&mut self, x: f32, y: f32) {
        let _ = write!(self.0, "{} {} ", num(x as f64, 1), num(y as f64, 1));
    }
}

impl OutlineBuilder for Sink {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push('M');
        self.p(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push('L');
        self.p(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.push('Q');
        self.p(x1, y1);
        self.p(x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.push('C');
        self.p(x1, y1);
        self.p(x2, y2);
        self.p(x, y);
    }
    fn close(&mut self) {
        self.0.push('Z');
    }
}

/// SVG color and opacity from `#RRGGBB` or `#RRGGBBAA`.
fn color(c: &str) -> (String, Option<f64>) {
    let converted;
    let c = match tmo_core::model::Color::parse(c) {
        Some(col @ tmo_core::model::Color::Cmyk(..)) => {
            converted = col.to_hex();
            converted.as_str()
        }
        _ => c,
    };
    if c.len() == 9 {
        let alpha = u8::from_str_radix(&c[7..9], 16).unwrap_or(255);
        (c[..7].to_string(), Some(alpha as f64 / 255.0))
    } else {
        (c.to_string(), None)
    }
}

fn fill_attrs(c: &str) -> String {
    match color(c) {
        (rgb, Some(a)) => format!(r#"fill="{rgb}" fill-opacity="{a:.3}""#),
        (rgb, None) => format!(r#"fill="{rgb}""#),
    }
}

/// Parses every embedded font once.
fn faces(doc: &Document) -> Result<BTreeMap<u32, Face<'_>>> {
    doc.fonts
        .iter()
        .map(|(&id, data)| {
            Face::parse(data, 0)
                .map(|f| (id, f))
                .map_err(|_| RenderError::BadFont(id))
        })
        .collect()
}

/// Number of fixed pages.
pub fn page_count(doc: &Document) -> usize {
    doc.layout.as_ref().map_or(0, |l| l.pages.len())
}

fn page(doc: &Document, index: usize) -> Result<&Page> {
    let layout = doc.layout.as_ref().ok_or(RenderError::NotFixed)?;
    layout
        .pages
        .get(index)
        .ok_or(RenderError::NoSuchPage(index + 1))
}

/// Renders page `index` (0-based) as a standalone SVG document.
pub fn page_to_svg(doc: &Document, index: usize) -> Result<String> {
    let page = page(doc, index)?;
    let faces = faces(doc)?;
    Ok(svg_page(page, &faces, &images(doc)))
}

/// Each image as a `data:` URI with its alt text, by `IMAG` id.
fn images(doc: &Document) -> BTreeMap<u32, (String, String)> {
    let mut alts: HashMap<u32, String> = HashMap::new();
    doc.content.for_each_block(|b| {
        if let tmo_core::model::Block::Image { image, alt, .. } = b {
            alts.entry(*image).or_insert_with(|| alt.clone());
        }
    });
    doc.images
        .iter()
        .filter_map(|(&id, data)| {
            let info = tmo_core::image::image_info(data)?;
            let uri = format!("data:{};base64,{}", info.format.mime(), base64(data));
            Some((id, (uri, alts.remove(&id).unwrap_or_default())))
        })
        .collect()
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = u32::from(c[0]) << 16
            | u32::from(*c.get(1).unwrap_or(&0)) << 8
            | u32::from(*c.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= c.len() {
                out.push(T[(n >> shift & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Each glyph outline is written once per page in `<defs>` and drawn with
/// `<use>`, which keeps text-heavy pages small.
fn svg_page(
    page: &Page,
    faces: &BTreeMap<u32, Face<'_>>,
    images: &BTreeMap<u32, (String, String)>,
) -> String {
    let (w, h) = (pt(page.width), pt(page.height));
    let mut defs = String::new();
    let mut body = String::with_capacity(32 * 1024);
    let mut defined: HashMap<(u32, u16), bool> = HashMap::new();

    for item in &page.items {
        match item {
            Item::Link(l) => {
                if let Some(href) = safe_href(&l.href) {
                    let _ = writeln!(
                        body,
                        r#"<a class="tmo-link" href="{0}" data-href="{0}"><title>{0}</title><rect x="{1}" y="{2}" width="{3}" height="{4}" fill="transparent"/></a>"#,
                        escape(href),
                        num(pt(l.x), 2),
                        num(pt(l.y), 2),
                        num(pt(l.w), 2),
                        num(pt(l.h), 2),
                    );
                }
            }
            // The box is drawn by the rectangles around it; readers add
            // the control.
            Item::Field(_) => {}
            Item::Path(p) => {
                let Ok(path) = tmo_core::path::Path::parse(&p.shape.d) else {
                    continue;
                };
                let shape = &p.shape;
                let mut paint = match &shape.fill {
                    Some(f) => fill_attrs(f),
                    None => r#"fill="none""#.to_string(),
                };
                if shape.even_odd {
                    paint.push_str(r#" fill-rule="evenodd""#);
                }
                if let Some(s) = &shape.stroke {
                    let (rgb, a) = color(s);
                    let _ = write!(
                        paint,
                        r#" stroke="{rgb}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round""#,
                        shape.line_width()
                    );
                    if let Some(a) = a {
                        let _ = write!(paint, r#" stroke-opacity="{a:.3}""#);
                    }
                }
                // Path data is in tu: scale it to points.
                let _ = writeln!(
                    body,
                    r#"<path transform="translate({} {}) scale(0.01)" d="{}" {paint}/>"#,
                    num(pt(p.x), 2),
                    num(pt(p.y), 2),
                    path.to_data()
                );
            }
            Item::Rect(r) => {
                let _ = writeln!(
                    body,
                    r#"<rect x="{}" y="{}" width="{}" height="{}" {}/>"#,
                    num(pt(r.x), 2),
                    num(pt(r.y), 2),
                    num(pt(r.w), 2),
                    num(pt(r.h), 2),
                    fill_attrs(&r.fill)
                );
            }
            Item::Glyphs(g) => {
                let Some(face) = faces.get(&g.font) else {
                    continue;
                };
                // Points per font unit.
                let k = g.size as f64 / face.units_per_em() as f64 / 100.0;
                let mut uses = String::new();
                for &(id, gx, gy) in &g.glyphs {
                    let has_outline = *defined.entry((g.font, id)).or_insert_with(|| {
                        let mut sink = Sink(String::new());
                        face.outline_glyph(GlyphId(id), &mut sink);
                        if sink.0.is_empty() {
                            return false;
                        }
                        let _ = writeln!(
                            defs,
                            r#"<path id="g{}-{id}" d="{}"/>"#,
                            g.font,
                            sink.0.trim_end()
                        );
                        true
                    });
                    if has_outline {
                        let _ = write!(
                            uses,
                            r##"<use href="#g{}-{id}" x="{}" y="{}"/>"##,
                            g.font,
                            num(pt(gx) / k, 1),
                            num(-pt(gy) / k, 1)
                        );
                    }
                }
                if !uses.is_empty() {
                    // Synthetic italic leans the glyphs right; synthetic
                    // bold strokes their outlines in the text color.
                    let skew = match g.slant {
                        0 => String::new(),
                        s => format!(" matrix(1 0 {} 1 0 0)", num(-f64::from(s) / 1000.0, 4)),
                    };
                    let stroke = match g.bold {
                        0 => String::new(),
                        w => {
                            let (rgb, a) = color(&g.color);
                            let opacity = a.map(|a| format!(r#" stroke-opacity="{a:.3}""#));
                            format!(
                                r#" stroke="{rgb}" stroke-width="{}" stroke-linejoin="round"{}"#,
                                num(pt(w) / k, 1),
                                opacity.unwrap_or_default()
                            )
                        }
                    };
                    let _ = writeln!(
                        body,
                        r#"<g transform="translate({} {}){skew} scale({} {})" {}{stroke}>{uses}</g>"#,
                        num(pt(g.x), 2),
                        num(pt(g.y), 2),
                        num(k, 6),
                        num(-k, 6),
                        fill_attrs(&g.color)
                    );
                }
            }
            Item::Image(i) => {
                let Some((uri, alt)) = images.get(&i.image) else {
                    continue;
                };
                // A turned picture turns about the centre of its box.
                let turn = if i.rotate.rem_euclid(360) == 0 {
                    String::new()
                } else {
                    format!(
                        r#" transform="rotate({} {} {})""#,
                        i.rotate.rem_euclid(360),
                        num(pt(i.x) + pt(i.w) / 2.0, 2),
                        num(pt(i.y) + pt(i.h) / 2.0, 2)
                    )
                };
                // The block it shows, so an editor can find it on the page.
                let block = i
                    .block
                    .as_deref()
                    .map(|b| format!(r#" data-block="{}""#, escape(b)))
                    .unwrap_or_default();
                let _ = writeln!(
                    body,
                    r#"<image x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none" href="{uri}" role="img" aria-label="{}"{block}{turn}/>"#,
                    num(pt(i.x), 2),
                    num(pt(i.y), 2),
                    num(pt(i.w), 2),
                    num(pt(i.h), 2),
                    escape(alt)
                );
            }
        }
    }

    let mut out = String::with_capacity(defs.len() + body.len() + 256);
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" width="{w:.2}pt" height="{h:.2}pt">"#,
        num(w, 2),
        num(h, 2)
    );
    if !defs.is_empty() {
        let _ = write!(out, "<defs>\n{defs}</defs>\n");
    }
    out.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#FFFFFF\"/>\n");
    out.push_str(&body);
    out.push_str("</svg>\n");
    out
}

/// Renders every page into one HTML file, for quick viewing in a browser.
pub fn document_to_html(doc: &Document) -> Result<String> {
    let layout = doc.layout.as_ref().ok_or(RenderError::NotFixed)?;
    let faces = faces(doc)?;
    let images = images(doc);
    let title = doc
        .meta
        .as_ref()
        .and_then(|m| m.title.clone())
        .unwrap_or_else(|| "TMO document".into());
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<!DOCTYPE html>\n<html lang=\"{}\" dir=\"{}\"><head><meta charset=\"utf-8\"><title>{}</title>\
         <style>body{{margin:0;background:#E9ECEF;display:flex;flex-direction:column;align-items:center;gap:24px;padding:24px}}\
         svg{{box-shadow:0 2px 12px rgba(0,0,0,.15);max-width:100%;height:auto}}</style></head><body>",
        escape(&doc.manifest.lang),
        if doc.manifest.dir == Direction::Rtl { "rtl" } else { "ltr" },
        escape(&title)
    );
    for page in &layout.pages {
        out.push_str(&svg_page(page, &faces, &images));
    }
    out.push_str("</body></html>\n");
    Ok(out)
}

/// A link target that is safe to put in a page: `#block`, http(s) or
/// mailto. Anything else (`javascript:`, `file:`, ...) is dropped.
pub fn safe_href(href: &str) -> Option<&str> {
    let h = href.trim();
    let lower = h.to_ascii_lowercase();
    (h.starts_with('#') && h.len() > 1
        || lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("mailto:"))
    .then_some(h)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ---------------------------------------------------------------------------
// Text layer
// ---------------------------------------------------------------------------

/// One laid-out line of real text. Lengths are in tu, from the page's
/// top-left corner.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TextLine {
    /// The block the text belongs to.
    pub block: String,
    /// The line's text in logical order, exactly as in the content tree.
    pub text: String,
    /// Range of the line in the block's text, in Unicode scalars.
    pub start: u32,
    pub end: u32,
    pub x: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    /// Font size in tu.
    pub size: i32,
    /// Baseline of the line's glyph runs, in tu. Together with `block` it
    /// identifies the `LAYT` glyph items the line is made of.
    pub baseline: i32,
    pub rtl: bool,
    /// For each character of `text`, `[x0, x1]` of the glyphs drawn for its
    /// cluster, in tu; `[0, 0]` for characters with no glyph (a trailing
    /// space or line break). Viewers use it to highlight search hits
    /// exactly over the drawn glyphs.
    pub boxes: Vec<[i32; 2]>,
}

/// A heading, for a table of contents.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutlineEntry {
    pub block: String,
    pub level: u8,
    pub text: String,
    /// 0-based page index and the heading's top, in tu.
    pub page: usize,
    pub top: i32,
}

struct LineGeom {
    page: usize,
    block: String,
    start: u32,
    x0: i32,
    x1: i32,
    top: i32,
    bottom: i32,
    size: i32,
    baseline: i32,
    code: bool,
    /// Cluster start character → horizontal extent of its glyphs.
    clusters: BTreeMap<u32, (i32, i32)>,
}

/// The text layer of every page.
///
/// Glyph runs of one block that share a baseline form a line. A line starts
/// at its smallest cluster character and ends where the next line of the
/// same block starts, so trailing spaces and line-break characters stay in
/// the text and the lines of a block join back into its exact text.
pub fn text_layers(doc: &Document) -> Result<Vec<Vec<TextLine>>> {
    let layout = doc.layout.as_ref().ok_or(RenderError::NotFixed)?;
    let faces = faces(doc)?;

    let mut texts: HashMap<&str, (Vec<char>, bool)> = HashMap::new();
    doc.content.for_each_block(|b| {
        if let Some(t) = b.own_text() {
            texts.insert(
                b.id(),
                (t.chars().collect(), matches!(b, Block::Code { .. })),
            );
        }
    });

    let mut lines: Vec<LineGeom> = Vec::new();
    for (p, page) in layout.pages.iter().enumerate() {
        // (block, baseline) → index in `lines`, for this page.
        let mut open: HashMap<(&str, i32), usize> = HashMap::new();
        for item in &page.items {
            let Item::Glyphs(g) = item else { continue };
            let Some(block) = g.block.as_deref() else {
                continue;
            };
            let Some((_, code)) = texts.get(block) else {
                continue;
            };
            let Some(face) = faces.get(&g.font) else {
                continue;
            };
            let Some(geom) = run_geometry(g, face) else {
                continue;
            };
            match open.get(&(block, g.y)) {
                Some(&i) => {
                    let l = &mut lines[i];
                    l.start = l.start.min(geom.start);
                    l.x0 = l.x0.min(geom.x0);
                    l.x1 = l.x1.max(geom.x1);
                    l.top = l.top.min(geom.top);
                    l.bottom = l.bottom.max(geom.bottom);
                    l.size = l.size.max(g.size);
                    for (c, (a, b)) in geom.clusters {
                        let e = l.clusters.entry(c).or_insert((a, b));
                        e.0 = e.0.min(a);
                        e.1 = e.1.max(b);
                    }
                }
                None => {
                    open.insert((block, g.y), lines.len());
                    lines.push(LineGeom {
                        page: p,
                        block: block.to_owned(),
                        code: *code,
                        size: g.size,
                        baseline: g.y,
                        ..geom
                    });
                }
            }
        }
    }

    // Line ends: the next start within the same block.
    let mut by_block: HashMap<&str, Vec<u32>> = HashMap::new();
    for l in &lines {
        by_block.entry(l.block.as_str()).or_default().push(l.start);
    }
    for starts in by_block.values_mut() {
        starts.sort_unstable();
        starts.dedup();
    }

    let mut out = vec![Vec::new(); layout.pages.len()];
    for l in &lines {
        let (chars, _) = &texts[l.block.as_str()];
        let starts = &by_block[l.block.as_str()];
        let end = starts
            .iter()
            .find(|&&s| s > l.start)
            .copied()
            .unwrap_or(chars.len() as u32)
            .min(chars.len() as u32);
        let start = l.start.min(end);
        let text: String = chars[start as usize..end as usize].iter().collect();
        let rtl = !l.code && first_strong_is_rtl(&text);
        // Every character takes the box of the cluster it belongs to.
        let boxes = (start..end)
            .map(|c| {
                l.clusters
                    .range(..=c)
                    .next_back()
                    .filter(|(&cs, _)| cs >= l.start)
                    .map_or([0, 0], |(_, &(a, b))| [a, b])
            })
            .collect();
        out[l.page].push(TextLine {
            block: l.block.clone(),
            text,
            start,
            end,
            x: l.x0,
            top: l.top,
            width: l.x1 - l.x0,
            height: l.bottom - l.top,
            size: l.size,
            baseline: l.baseline,
            rtl,
            boxes,
        });
    }
    Ok(out)
}

fn run_geometry(g: &GlyphItem, face: &Face<'_>) -> Option<LineGeom> {
    let start = g.clusters.iter().map(|&(_, c)| c).min()?;
    let upem = face.units_per_em() as i64;
    let scale = |v: i64| (v * g.size as i64 / upem) as i32;
    let mut x0 = i32::MAX;
    let mut x1 = i32::MIN;
    let mut clusters: BTreeMap<u32, (i32, i32)> = BTreeMap::new();
    // A glyph not listed in `clusters` continues the previous glyph's cluster.
    let cluster_of: HashMap<u32, u32> = g.clusters.iter().copied().collect();
    let mut current = None;
    for (i, &(id, gx, _)) in g.glyphs.iter().enumerate() {
        current = cluster_of.get(&(i as u32)).copied().or(current);
        let adv = scale(face.glyph_hor_advance(GlyphId(id)).unwrap_or(0) as i64);
        let (a, b) = (g.x + gx, g.x + gx + adv);
        x0 = x0.min(a);
        x1 = x1.max(b);
        if let Some(c) = current {
            let e = clusters.entry(c).or_insert((a, b));
            e.0 = e.0.min(a);
            e.1 = e.1.max(b);
        }
    }
    if x0 > x1 {
        return None;
    }
    let ascent = scale(face.ascender() as i64);
    let descent = scale(face.descender() as i64);
    Some(LineGeom {
        page: 0,
        block: String::new(),
        start,
        x0,
        x1,
        top: g.y - ascent,
        bottom: g.y - descent,
        size: g.size,
        baseline: g.y,
        code: false,
        clusters,
    })
}

fn first_strong_is_rtl(text: &str) -> bool {
    use unicode_bidi::BidiClass::{AL, L, R};
    for c in text.chars() {
        match unicode_bidi::bidi_class(c) {
            R | AL => return true,
            L => return false,
            _ => {}
        }
    }
    false
}

/// The headings of a fixed document with where they first appear.
pub fn outline(doc: &Document) -> Result<Vec<OutlineEntry>> {
    let layout = doc.layout.as_ref().ok_or(RenderError::NotFixed)?;
    let faces = faces(doc)?;
    let mut first: HashMap<&str, (usize, i32)> = HashMap::new();
    for (p, page) in layout.pages.iter().enumerate() {
        for item in &page.items {
            if let Item::Glyphs(g) = item {
                if let Some(b) = g.block.as_deref() {
                    first.entry(b).or_insert_with(|| {
                        let ascent = faces.get(&g.font).map_or(g.size, |f| {
                            (f.ascender() as i64 * g.size as i64 / f.units_per_em() as i64) as i32
                        });
                        (p, g.y - ascent)
                    });
                }
            }
        }
    }
    let mut out = Vec::new();
    doc.content.for_each_block(|b| {
        if let Block::Heading { id, level, .. } = b {
            if let Some(&(page, top)) = first.get(id.as_str()) {
                out.push(OutlineEntry {
                    block: id.clone(),
                    level: *level,
                    text: b.own_text().unwrap_or_default(),
                    page,
                    top,
                });
            }
        }
    });
    Ok(out)
}
