// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! # tmo-layout
//!
//! Typesets a TMO document into fixed pages: it breaks the semantic content
//! (`CONT`) into lines and pages with the `tmo-text` engine, writes the
//! `LAYT` chunk, and embeds subsets of the fonts it used (`FONT` chunks).
//!
//! The result looks the same on every conforming reader, like a PDF, while
//! keeping the real text and structure of the document.

use std::collections::{BTreeMap, BTreeSet};

use tmo_core::model::{
    Block, Direction, GlyphItem, ImageItem, Item, Layout, Mark, Page, Profile, RectItem, SimpleMark,
};
use tmo_core::Document;
use tmo_text::{BaseDirection, FontStack, GlyphRun, Line, Paragraph, ParagraphStyle};
use unicode_bidi::BidiClass;

/// Errors while typesetting.
#[derive(Debug, thiserror::Error)]
pub enum LayoutError {
    #[error(transparent)]
    Text(#[from] tmo_text::TextError),
    #[error(transparent)]
    Core(#[from] tmo_core::Error),
    #[error("cannot subset font {font}: {msg}")]
    Subset { font: usize, msg: String },
}

type Result<T> = std::result::Result<T, LayoutError>;

/// Page geometry and typography. All lengths in tu (1/100 pt).
#[derive(Clone, Debug)]
pub struct LayoutOptions {
    pub page_width: i32,
    pub page_height: i32,
    pub margin: i32,
    /// Body text size.
    pub base_size: i32,
    pub text_color: String,
    pub muted_color: String,
    pub rule_color: String,
    pub shade_color: String,
    pub page_numbers: bool,
    /// Embed only the glyphs the document uses.
    pub subset_fonts: bool,
}

impl LayoutOptions {
    pub const A4: (i32, i32) = (59528, 84189);
    pub const LETTER: (i32, i32) = (61200, 79200);

    /// A4 with 2 cm margins and 12 pt text.
    pub fn a4() -> Self {
        LayoutOptions {
            page_width: Self::A4.0,
            page_height: Self::A4.1,
            margin: 5669,
            base_size: 1200,
            text_color: "#1F2328".into(),
            muted_color: "#57606A".into(),
            rule_color: "#D0D7DE".into(),
            shade_color: "#F6F8FA".into(),
            page_numbers: true,
            subset_fonts: true,
        }
    }

    /// US Letter, otherwise like [`LayoutOptions::a4`].
    pub fn letter() -> Self {
        LayoutOptions {
            page_width: Self::LETTER.0,
            page_height: Self::LETTER.1,
            ..Self::a4()
        }
    }

    /// The paper names [`LayoutOptions::paper`] accepts.
    pub const PAPERS: &'static [&'static str] = &["a3", "a4", "a5", "b5", "letter", "legal"];

    /// A named paper size: `a3`, `a4`, `a5`, `b5` (ISO), `letter` or
    /// `legal`, optionally followed by `-landscape` (for example
    /// `a4-landscape`). Case does not matter. A5 and B5 get 1.5 cm margins,
    /// the others 2 cm.
    pub fn paper(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        let (base, landscape) = match name.strip_suffix("-landscape") {
            Some(base) => (base, true),
            None => (name.as_str(), false),
        };
        let (w, h, margin) = match base {
            "a3" => (84189, 119055, 5669),
            "a4" => (Self::A4.0, Self::A4.1, 5669),
            "a5" => (41953, 59528, 4252),
            "b5" => (49890, 70866, 4252),
            "letter" => (Self::LETTER.0, Self::LETTER.1, 5669),
            "legal" => (61200, 100800, 5669),
            _ => return None,
        };
        let (page_width, page_height) = if landscape { (h, w) } else { (w, h) };
        Some(LayoutOptions {
            page_width,
            page_height,
            margin,
            ..Self::a4()
        })
    }
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self::a4()
    }
}

/// Lays out `doc` into fixed pages and returns a fixed document with its
/// layout and embedded fonts. `doc`'s content and metadata are kept as is.
pub fn typeset(doc: &Document, fonts: &FontStack, opts: &LayoutOptions) -> Result<Document> {
    doc.content.validate()?;
    let engine = Engine {
        fonts,
        opts,
        rtl_doc: doc.manifest.dir == Direction::Rtl,
        images: &doc.images,
    };
    let mut flow = Flow::paged(opts);
    engine.blocks(
        &mut flow,
        &doc.content.blocks,
        engine.body_area(),
        Ctx::default(),
    )?;
    let mut pages = flow.pages;
    if opts.page_numbers {
        engine.number_pages(&mut pages)?;
    }
    let mut layout = Layout { pages };
    let fonts_out = embed_fonts(&mut layout, fonts, opts.subset_fonts)?;

    let mut manifest = doc.manifest.clone();
    manifest.profile = Profile::Fixed;
    manifest.page_count = Some(layout.pages.len() as u32);
    manifest.generator = Some(concat!("tmo-layout ", env!("CARGO_PKG_VERSION")).into());
    let out = Document {
        manifest,
        content: doc.content.clone(),
        meta: doc.meta.clone(),
        layout: Some(layout),
        fonts: fonts_out,
        images: doc.images.clone(),
    };
    out.validate()?;
    Ok(out)
}

/// Replaces font stack indices with `FONT` chunk ids (index + 1) and glyph
/// ids with those of the embedded subsets.
fn embed_fonts(
    layout: &mut Layout,
    fonts: &FontStack,
    subset: bool,
) -> Result<BTreeMap<u32, Vec<u8>>> {
    let mut used: BTreeMap<usize, BTreeSet<u16>> = BTreeMap::new();
    for item in layout.pages.iter().flat_map(|p| &p.items) {
        if let Item::Glyphs(g) = item {
            let set = used.entry(g.font as usize).or_default();
            set.extend(g.glyphs.iter().map(|&(id, _, _)| id));
        }
    }

    let mut out = BTreeMap::new();
    let mut maps: BTreeMap<usize, BTreeMap<u16, u16>> = BTreeMap::new();
    for (&index, glyphs) in &used {
        let font = fonts.get(index);
        let (data, map) = if subset {
            let mut remapper = subsetter::GlyphRemapper::new();
            for &g in glyphs {
                remapper.remap(g);
            }
            let data = subsetter::subset(font.data(), font.index(), &remapper).map_err(|e| {
                LayoutError::Subset {
                    font: index,
                    msg: format!("{e:?}"),
                }
            })?;
            let map = glyphs
                .iter()
                .map(|&g| (g, remapper.get(g).expect("glyph was remapped")))
                .collect();
            (data, map)
        } else {
            (
                font.data().to_vec(),
                glyphs.iter().map(|&g| (g, g)).collect(),
            )
        };
        out.insert(index as u32 + 1, data);
        maps.insert(index, map);
    }

    for item in layout.pages.iter_mut().flat_map(|p| &mut p.items) {
        if let Item::Glyphs(g) = item {
            let map = &maps[&(g.font as usize)];
            for glyph in &mut g.glyphs {
                glyph.0 = map[&glyph.0];
            }
            g.font += 1;
        }
    }
    Ok(out)
}

/// Where content goes on the pages.
struct Flow {
    pages: Vec<Page>,
    paginate: bool,
    top: i32,
    bottom: i32,
    y: i32,
    page_size: (i32, i32),
}

impl Flow {
    fn paged(opts: &LayoutOptions) -> Self {
        let mut f = Flow {
            pages: Vec::new(),
            paginate: true,
            top: opts.margin,
            bottom: opts.page_height - opts.margin,
            y: opts.margin,
            page_size: (opts.page_width, opts.page_height),
        };
        f.new_page();
        f
    }

    /// An endless single page, for measuring table cells.
    fn unbounded() -> Self {
        Flow {
            pages: vec![Page::default()],
            paginate: false,
            top: 0,
            bottom: i32::MAX,
            y: 0,
            page_size: (0, 0),
        }
    }

    fn new_page(&mut self) {
        self.pages.push(Page {
            width: self.page_size.0,
            height: self.page_size.1,
            items: Vec::new(),
        });
        self.y = self.top;
    }

    fn at_top(&self) -> bool {
        self.y == self.top
    }

    /// Starts a new page unless `h` more fits on this one.
    fn ensure(&mut self, h: i32) {
        if self.paginate && self.y + h > self.bottom && !self.at_top() {
            self.new_page();
        }
    }

    /// Vertical space; dropped at the top of a page.
    fn space(&mut self, h: i32) {
        if !self.at_top() {
            self.y += h;
        }
    }

    fn push(&mut self, item: Item) {
        self.pages
            .last_mut()
            .expect("flow has a page")
            .items
            .push(item);
    }

    /// `(page, item index)`: a position to insert backgrounds at later.
    fn mark(&self) -> (usize, usize) {
        let p = self.pages.len() - 1;
        (p, self.pages[p].items.len())
    }
}

/// A horizontal slice of the page.
#[derive(Clone, Copy, Debug)]
struct Area {
    x: i32,
    width: i32,
}

/// Context inherited by nested blocks.
#[derive(Clone, Copy, Debug, Default)]
struct Ctx {
    /// Inside list items and table cells: less space between paragraphs.
    tight: bool,
    /// Inside a quote: muted text color.
    muted: bool,
    /// Inside a table cell: the table's direction (`true` = RTL), used for
    /// every paragraph instead of the paragraph's own first strong letter.
    rtl: Option<bool>,
}

/// First baseline of a block: `(page, y)`.
type Baseline = Option<(usize, i32)>;

struct Engine<'a> {
    fonts: &'a FontStack,
    opts: &'a LayoutOptions,
    rtl_doc: bool,
    images: &'a BTreeMap<u32, Vec<u8>>,
}

impl Engine<'_> {
    fn body_area(&self) -> Area {
        Area {
            x: self.opts.margin,
            width: self.opts.page_width - 2 * self.opts.margin,
        }
    }

    /// Direction of the first strong character, else the document's.
    fn is_rtl(&self, text: &str) -> bool {
        for c in text.chars() {
            match unicode_bidi::bidi_class(c) {
                BidiClass::L => return false,
                BidiClass::R | BidiClass::AL => return true,
                _ => {}
            }
        }
        self.rtl_doc
    }

    fn body_line_height(&self) -> i32 {
        let f = self.fonts.get(0);
        let s = self.opts.base_size;
        f.ascent(s) + f.descent(s) + f.line_gap(s)
    }

    fn color(&self, ctx: Ctx) -> &str {
        if ctx.muted {
            &self.opts.muted_color
        } else {
            &self.opts.text_color
        }
    }

    fn blocks(&self, flow: &mut Flow, blocks: &[Block], area: Area, ctx: Ctx) -> Result<Baseline> {
        let mut first = None;
        for b in blocks {
            let baseline = self.block(flow, b, area, ctx)?;
            first = first.or(baseline);
        }
        Ok(first)
    }

    fn block(&self, flow: &mut Flow, block: &Block, area: Area, ctx: Ctx) -> Result<Baseline> {
        let base = self.opts.base_size;
        let after = if ctx.tight { base / 4 } else { base * 3 / 4 };
        match block {
            Block::Heading { id, level, .. } => {
                let size = match level {
                    1 => base * 2,
                    2 => base * 8 / 5,
                    3 => base * 13 / 10,
                    4 => base * 23 / 20,
                    _ => base,
                };
                let text = block.own_text().unwrap_or_default();
                let isolates = code_spans(block);
                flow.space(size * 3 / 4);
                // Keep the heading with at least two lines of what follows.
                let keep = 2 * self.body_line_height();
                let first = self.text(
                    flow,
                    Some(id),
                    &text,
                    &isolates,
                    size,
                    self.color(ctx),
                    area,
                    ctx.rtl,
                    keep,
                )?;
                flow.y += size / 3;
                Ok(first)
            }
            Block::Paragraph { id, .. } => {
                let text = block.own_text().unwrap_or_default();
                let isolates = code_spans(block);
                let first = self.text(
                    flow,
                    Some(id),
                    &text,
                    &isolates,
                    base,
                    self.color(ctx),
                    area,
                    ctx.rtl,
                    0,
                )?;
                flow.y += after;
                Ok(first)
            }
            Block::List { ordered, items, .. } => self.list(flow, *ordered, items, area, ctx),
            Block::Quote { blocks, .. } => self.quote(flow, blocks, area, ctx),
            Block::Code { id, text, .. } => self.code(flow, id, text, area),
            Block::Table { rows, .. } => self.table(flow, rows, area, ctx),
            Block::Image {
                id,
                image,
                alt,
                width,
            } => self.image(flow, id, *image, alt, *width, area),
            Block::PageBreak { .. } => {
                if !flow.at_top() {
                    flow.new_page();
                }
                Ok(None)
            }
        }
    }

    /// Shapes `text` and places its lines, breaking pages between lines.
    /// `keep` is extra room that must fit below the first line.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &self,
        flow: &mut Flow,
        block: Option<&str>,
        text: &str,
        isolates: &[std::ops::Range<usize>],
        size: i32,
        color: &str,
        area: Area,
        rtl: Option<bool>,
        keep: i32,
    ) -> Result<Baseline> {
        let rtl = rtl.unwrap_or_else(|| self.is_rtl(text));
        let style = ParagraphStyle {
            size,
            base: if rtl {
                BaseDirection::Rtl
            } else {
                BaseDirection::Ltr
            },
            language: None,
            isolates: isolates.to_vec(),
        };
        let para = Paragraph::shape(self.fonts, text, &style)?;
        let mut first = None;
        for (n, line) in para.break_lines(area.width).iter().enumerate() {
            flow.ensure(line.height() + if n == 0 { keep } else { 0 });
            let baseline = flow.y + line.ascent;
            let x = if rtl {
                area.x + area.width - line.width
            } else {
                area.x
            };
            for run in para.glyph_runs(line) {
                flow.push(glyph_item(block, run, size, color, x, baseline));
            }
            first = first.or(Some((flow.pages.len() - 1, baseline)));
            flow.y += line.height();
        }
        Ok(first)
    }

    /// Shapes a short decoration (bullet, page number) as one line.
    fn decoration(&self, text: &str, size: i32, rtl: bool) -> Result<(Vec<GlyphRun>, Line)> {
        let style = ParagraphStyle {
            size,
            base: if rtl {
                BaseDirection::Rtl
            } else {
                BaseDirection::Ltr
            },
            language: None,
            isolates: Vec::new(),
        };
        let para = Paragraph::shape(self.fonts, text, &style)?;
        let line = para.break_lines(i32::MAX).remove(0);
        Ok((para.glyph_runs(&line), line))
    }

    fn list(
        &self,
        flow: &mut Flow,
        ordered: bool,
        items: &[Vec<Block>],
        area: Area,
        ctx: Ctx,
    ) -> Result<Baseline> {
        let base = self.opts.base_size;
        let indent = base * 2;
        let gap = base / 2;
        let inner = Area {
            x: if self.rtl_doc {
                area.x
            } else {
                area.x + indent
            },
            width: area.width - indent,
        };
        let item_ctx = Ctx { tight: true, ..ctx };
        let mut first = None;
        for (i, item) in items.iter().enumerate() {
            let Some((page, baseline)) = self.blocks(flow, item, inner, item_ctx)? else {
                continue;
            };
            first = first.or(Some((page, baseline)));
            let marker = if ordered {
                format!("{}.", i + 1)
            } else {
                "•".to_string()
            };
            let (runs, line) = self.decoration(&marker, base, self.rtl_doc)?;
            let x = if self.rtl_doc {
                area.x + area.width - indent + gap
            } else {
                area.x + indent - gap - line.width
            };
            for run in runs {
                let item = glyph_item(None, run, base, self.color(ctx), x, baseline);
                flow.pages[page].items.push(item);
            }
        }
        flow.space(if ctx.tight { 0 } else { base / 2 });
        Ok(first)
    }

    fn quote(&self, flow: &mut Flow, blocks: &[Block], area: Area, ctx: Ctx) -> Result<Baseline> {
        let base = self.opts.base_size;
        let bar = 300;
        let pad = base;
        let inner = Area {
            x: if self.rtl_doc {
                area.x
            } else {
                area.x + bar + pad
            },
            width: area.width - bar - pad,
        };
        let bar_x = if self.rtl_doc {
            area.x + area.width - bar
        } else {
            area.x
        };
        let start = (flow.pages.len() - 1, flow.y);
        let first = self.blocks(flow, blocks, inner, Ctx { muted: true, ..ctx })?;
        let end = (flow.pages.len() - 1, flow.y - base * 3 / 4);
        for p in start.0..=end.0 {
            let y0 = if p == start.0 { start.1 } else { flow.top };
            let y1 = if p == end.0 { end.1 } else { flow.bottom };
            if y1 > y0 {
                flow.pages[p].items.push(Item::Rect(RectItem {
                    x: bar_x,
                    y: y0,
                    w: bar,
                    h: y1 - y0,
                    fill: self.opts.rule_color.clone(),
                }));
            }
        }
        flow.y += base / 4;
        Ok(first)
    }

    fn code(&self, flow: &mut Flow, id: &str, text: &str, area: Area) -> Result<Baseline> {
        let base = self.opts.base_size;
        let pad = base / 2;
        flow.space(base / 4);
        let start = flow.mark();
        let start_y = flow.y;
        flow.y += pad;
        let inner = Area {
            x: area.x + pad,
            width: area.width - 2 * pad,
        };
        let size = base * 9 / 10;
        let first = self.text(
            flow,
            Some(id),
            text,
            &[],
            size,
            &self.opts.text_color,
            inner,
            Some(false),
            0,
        )?;
        flow.y += pad;
        // Shade behind the code, page by page, painted before its glyphs.
        let end_page = flow.pages.len() - 1;
        for p in start.0..=end_page {
            let y0 = if p == start.0 { start_y } else { flow.top };
            let y1 = if p == end_page { flow.y } else { flow.bottom };
            let at = if p == start.0 { start.1 } else { 0 };
            flow.pages[p].items.insert(
                at,
                Item::Rect(RectItem {
                    x: area.x,
                    y: y0,
                    w: area.width,
                    h: y1 - y0,
                    fill: self.opts.shade_color.clone(),
                }),
            );
        }
        flow.y += base * 3 / 4;
        Ok(first)
    }

    fn table(
        &self,
        flow: &mut Flow,
        rows: &[Vec<Vec<Block>>],
        area: Area,
        ctx: Ctx,
    ) -> Result<Baseline> {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0) as i32;
        if cols == 0 {
            return Ok(None);
        }
        let base = self.opts.base_size;
        let pad = base / 3;
        let border = 50;
        let col_w = area.width / cols;
        let table_w = col_w * cols;
        let line = |x, y, w, h| {
            Item::Rect(RectItem {
                x,
                y,
                w,
                h,
                fill: self.opts.rule_color.clone(),
            })
        };
        flow.space(base / 4);
        let mut first = None;
        for (r, row) in rows.iter().enumerate() {
            // Lay out each cell on its own endless page to measure it.
            let mut cells = Vec::new();
            for cell in row {
                let mut f = Flow::unbounded();
                let cell_area = Area {
                    x: 0,
                    width: col_w - 2 * pad,
                };
                let cell_ctx = Ctx {
                    tight: true,
                    rtl: Some(self.rtl_doc),
                    ..ctx
                };
                self.blocks(&mut f, cell, cell_area, cell_ctx)?;
                let h = (f.y - base / 4).max(0);
                cells.push((f.pages.remove(0).items, h));
            }
            let row_h = cells.iter().map(|c| c.1).max().unwrap_or(0) + 2 * pad;
            flow.ensure(row_h);
            let y0 = flow.y;
            if r == 0 {
                flow.push(Item::Rect(RectItem {
                    x: area.x,
                    y: y0,
                    w: table_w,
                    h: row_h,
                    fill: self.opts.shade_color.clone(),
                }));
            }
            for (c, (items, _)) in cells.into_iter().enumerate() {
                let visual = if self.rtl_doc {
                    cols - 1 - c as i32
                } else {
                    c as i32
                };
                let dx = area.x + visual * col_w + pad;
                let dy = y0 + pad;
                for item in items {
                    let item = translate(item, dx, dy);
                    if let (None, Item::Glyphs(g)) = (&first, &item) {
                        first = Some((flow.pages.len() - 1, g.y));
                    }
                    flow.push(item);
                }
            }
            // Grid: line above the row, side lines, and line below the last row.
            flow.push(line(area.x, y0, table_w, border));
            for c in 0..=cols {
                flow.push(line(area.x + c * col_w, y0, border, row_h));
            }
            flow.y += row_h;
            if r + 1 == rows.len() || flow.paginate && flow.y + border > flow.bottom {
                flow.push(line(area.x, flow.y, table_w, border));
            }
        }
        flow.y += base * 3 / 4;
        Ok(first)
    }

    /// Images are not embedded yet: draw a box with the alt text.
    /// An image at its natural size (96 pixels per inch) or its preferred
    /// width, scaled down to fit the area and the page, centred.
    fn image(
        &self,
        flow: &mut Flow,
        id: &str,
        image: u32,
        alt: &str,
        width: Option<i32>,
        area: Area,
    ) -> Result<Baseline> {
        let info = self
            .images
            .get(&image)
            .and_then(|d| tmo_core::image::image_info(d));
        let Some(info) = info else {
            return self.image_placeholder(flow, alt, area);
        };
        let (iw, ih) = (i64::from(info.width), i64::from(info.height));
        // 1 px = 1/96 in = 75 tu.
        let mut w = width.map_or(iw * 75, i64::from).min(i64::from(area.width));
        let mut h = w * ih / iw;
        if flow.paginate {
            let max_h = i64::from(flow.bottom - flow.top);
            if h > max_h {
                h = max_h;
                w = h * iw / ih;
            }
        }
        let (w, h) = (w.max(1) as i32, h.max(1) as i32);
        flow.ensure(h);
        flow.push(Item::Image(ImageItem {
            block: Some(id.to_string()),
            image,
            x: area.x + (area.width - w) / 2,
            y: flow.y,
            w,
            h,
        }));
        flow.y += h + self.opts.base_size * 3 / 4;
        Ok(None)
    }

    fn image_placeholder(&self, flow: &mut Flow, alt: &str, area: Area) -> Result<Baseline> {
        let base = self.opts.base_size;
        let h = base * 6;
        flow.ensure(h);
        let y0 = flow.y;
        flow.push(Item::Rect(RectItem {
            x: area.x,
            y: y0,
            w: area.width,
            h,
            fill: self.opts.shade_color.clone(),
        }));
        let size = base * 9 / 10;
        let label = format!("[{alt}]");
        let (runs, line) = self.decoration(&label, size, self.is_rtl(alt))?;
        let x = area.x + (area.width - line.width) / 2;
        let baseline = y0 + (h + line.ascent - line.descent) / 2;
        for run in runs {
            flow.push(glyph_item(
                None,
                run,
                size,
                &self.opts.muted_color,
                x,
                baseline,
            ));
        }
        flow.y += h + base * 3 / 4;
        Ok(None)
    }

    fn number_pages(&self, pages: &mut [Page]) -> Result<()> {
        let size = self.opts.base_size * 9 / 10;
        for (i, page) in pages.iter_mut().enumerate() {
            let (runs, line) = self.decoration(&(i + 1).to_string(), size, false)?;
            let x = (page.width - line.width) / 2;
            let baseline = page.height - self.opts.margin / 2;
            for run in runs {
                page.items.push(glyph_item(
                    None,
                    run,
                    size,
                    &self.opts.muted_color,
                    x,
                    baseline,
                ));
            }
        }
        Ok(())
    }
}

fn glyph_item(
    block: Option<&str>,
    run: GlyphRun,
    size: i32,
    color: &str,
    line_x: i32,
    baseline: i32,
) -> Item {
    Item::Glyphs(GlyphItem {
        block: block.map(str::to_owned),
        // Font stack index for now; `embed_fonts` turns it into a FONT id.
        font: run.font as u32,
        size,
        color: color.to_owned(),
        x: line_x + run.x,
        y: baseline,
        glyphs: run.glyphs,
        clusters: match block {
            Some(_) => run
                .clusters
                .into_iter()
                .map(|(g, c)| (g as u32, c as u32))
                .collect(),
            None => Vec::new(),
        },
    })
}

fn translate(item: Item, dx: i32, dy: i32) -> Item {
    match item {
        Item::Glyphs(mut g) => {
            g.x += dx;
            g.y += dy;
            Item::Glyphs(g)
        }
        Item::Image(mut i) => {
            i.x += dx;
            i.y += dy;
            Item::Image(i)
        }
        Item::Rect(mut r) => {
            r.x += dx;
            r.y += dy;
            Item::Rect(r)
        }
    }
}

/// Byte ranges of a heading's or paragraph's inline code in its text. Each
/// is laid out as a directional isolate (spec §4.2), so `.tmo` in an Arabic
/// sentence reads `.tmo`, not `tmo.`.
fn code_spans(block: &Block) -> Vec<std::ops::Range<usize>> {
    let content = match block {
        Block::Heading { content, .. } | Block::Paragraph { content, .. } => content,
        _ => return Vec::new(),
    };
    let code = |s: &tmo_core::model::Span| {
        s.marks
            .iter()
            .any(|m| matches!(m, Mark::Simple(SimpleMark::Code)))
    };
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    let mut pos = 0;
    for span in content {
        let end = pos + span.text.len();
        if code(span) && end > pos {
            // Neighbouring code spans form one isolate.
            match out.last_mut() {
                Some(last) if last.end == pos => last.end = end,
                _ => out.push(pos..end),
            }
        }
        pos = end;
    }
    out
}
