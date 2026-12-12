//! # tmo-render
//!
//! Draws the fixed pages of a TMO document. Everything comes from the file
//! itself: the `LAYT` chunk says where each glyph goes, and the embedded
//! `FONT` chunks supply the glyph outlines. No system fonts are used, so a
//! page looks the same everywhere (spec §4.4).
//!
//! This first backend writes SVG. A raster backend and PDF export build on
//! the same walk over the page.

use std::collections::BTreeMap;
use std::fmt::Write;

use tmo_core::model::{Item, Page};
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

struct Sink<'a> {
    out: &'a mut String,
    x: f64,
    y: f64,
    k: f64,
}

impl Sink<'_> {
    fn p(&mut self, x: f32, y: f32) {
        let _ = write!(
            self.out,
            "{:.2} {:.2} ",
            self.x + x as f64 * self.k,
            self.y - y as f64 * self.k
        );
    }
}

impl OutlineBuilder for Sink<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.out.push('M');
        self.p(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.out.push('L');
        self.p(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.out.push('Q');
        self.p(x1, y1);
        self.p(x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.out.push('C');
        self.p(x1, y1);
        self.p(x2, y2);
        self.p(x, y);
    }
    fn close(&mut self) {
        self.out.push('Z');
    }
}

/// SVG color and opacity from `#RRGGBB` or `#RRGGBBAA`.
fn color(c: &str) -> (String, Option<f64>) {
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

/// Renders page `index` (0-based) as a standalone SVG document.
pub fn page_to_svg(doc: &Document, index: usize) -> Result<String> {
    let layout = doc.layout.as_ref().ok_or(RenderError::NotFixed)?;
    let page = layout
        .pages
        .get(index)
        .ok_or(RenderError::NoSuchPage(index + 1))?;
    let faces = faces(doc)?;
    Ok(svg_page(page, &faces))
}

fn svg_page(page: &Page, faces: &BTreeMap<u32, Face<'_>>) -> String {
    let (w, h) = (pt(page.width), pt(page.height));
    let mut out = String::with_capacity(64 * 1024);
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.2} {h:.2}" width="{w:.2}pt" height="{h:.2}pt">"#
    );
    let _ = writeln!(
        out,
        r##"<rect width="100%" height="100%" fill="#FFFFFF"/>"##
    );
    for item in &page.items {
        match item {
            Item::Rect(r) => {
                let _ = writeln!(
                    out,
                    r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" {}/>"#,
                    pt(r.x),
                    pt(r.y),
                    pt(r.w),
                    pt(r.h),
                    fill_attrs(&r.fill)
                );
            }
            Item::Glyphs(g) => {
                let Some(face) = faces.get(&g.font) else {
                    continue;
                };
                let k = g.size as f64 / face.units_per_em() as f64 / 100.0;
                let mut d = String::new();
                for &(id, gx, gy) in &g.glyphs {
                    let mut sink = Sink {
                        out: &mut d,
                        x: pt(g.x + gx),
                        y: pt(g.y + gy),
                        k,
                    };
                    face.outline_glyph(GlyphId(id), &mut sink);
                }
                if !d.is_empty() {
                    let _ = writeln!(
                        out,
                        r#"<path d="{}" {}/>"#,
                        d.trim_end(),
                        fill_attrs(&g.color)
                    );
                }
            }
            // Images are not part of 0.1 layouts yet.
            Item::Image(_) => {}
        }
    }
    out.push_str("</svg>\n");
    out
}

/// Renders every page into one HTML file, for quick viewing in a browser.
pub fn document_to_html(doc: &Document) -> Result<String> {
    let layout = doc.layout.as_ref().ok_or(RenderError::NotFixed)?;
    let faces = faces(doc)?;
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
        if doc.manifest.dir == tmo_core::model::Direction::Rtl { "rtl" } else { "ltr" },
        escape(&title)
    );
    for page in &layout.pages {
        out.push_str(&svg_page(page, &faces));
    }
    out.push_str("</body></html>\n");
    Ok(out)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
