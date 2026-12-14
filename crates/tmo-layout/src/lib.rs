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

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use tmo_core::model::{
    Align, Block, BlockStyle, Border, Cell, Direction, FieldItem, FieldKind, GlyphItem, ImageItem,
    ImagePlace, Item, Layout, LinkItem, Margins, Mark, Page, PageSetup, PathItem, Profile,
    RectItem, Shape, SimpleMark, Span, VAlign, Wrap,
};
use tmo_core::Document;
use tmo_text::{BaseDirection, FontStack, GlyphRun, Line, Paragraph, ParagraphStyle, SpanStyle};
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
    let rtl_doc = doc.manifest.dir == Direction::Rtl;
    let engine = Engine {
        fonts,
        opts,
        rtl_doc,
        images: &doc.images,
        families: fonts
            .fonts()
            .iter()
            .map(|f| f.family().map(str::to_lowercase))
            .collect(),
        page_no: std::cell::Cell::new(None),
        headings: Vec::new(),
        heading_pages: HashMap::new(),
        footnotes: doc
            .content
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Footnote { id, blocks, .. } => Some((id.clone(), blocks.as_slice())),
                _ => None,
            })
            .collect(),
        placed: RefCell::new(HashSet::new()),
        note_markers: HashMap::new(),
    };
    let mut engine = engine;
    doc.content.for_each_block(|b| {
        if let Block::Heading { id, level, .. } = b {
            let text = b.own_text().unwrap_or_default();
            engine.headings.push((id.clone(), *level, text));
        }
    });
    doc.content.for_each_block(|b| {
        let spans: &[Span] = match b {
            Block::Heading { content, .. } | Block::Paragraph { content, .. } => content,
            Block::Image { caption, .. } | Block::Drawing { caption, .. } => caption,
            _ => &[],
        };
        for span in spans {
            for m in &span.marks {
                if let Mark::Note { note } = m {
                    engine
                        .note_markers
                        .entry(note.clone())
                        .or_insert_with(|| span.text.clone());
                }
            }
        }
    });
    let mut has_toc = false;
    doc.content
        .for_each_block(|b| has_toc |= matches!(b, Block::Toc { .. }));
    // A table of contents shows page numbers that are only known once the
    // pages are made: lay out again until they stop changing.
    let mut pages;
    let mut passes = 0;
    loop {
        let numbers;
        (pages, numbers) = engine.pages(doc)?;
        passes += 1;
        if !has_toc || passes == 4 {
            break;
        }
        let found = heading_pages(&pages, &numbers, &engine.headings);
        if found == engine.heading_pages {
            break;
        }
        engine.heading_pages = found;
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
        attachments: doc.attachments.clone(),
        annotations: doc.annotations.clone(),
        form: doc.form.clone(),
    };
    out.validate()?;
    Ok(out)
}

/// The number shown on the page each heading starts on.
fn heading_pages(
    pages: &[Page],
    numbers: &[u32],
    headings: &[(String, u8, String)],
) -> HashMap<String, u32> {
    let wanted: std::collections::HashSet<&str> = headings.iter().map(|h| h.0.as_str()).collect();
    let mut out = HashMap::new();
    for (i, page) in pages.iter().enumerate() {
        for item in &page.items {
            if let Item::Glyphs(g) = item {
                if let Some(b) = g.block.as_deref() {
                    if wanted.contains(b) && !out.contains_key(b) {
                        out.insert(b.to_owned(), numbers[i]);
                    }
                }
            }
        }
    }
    out
}

/// A form's answers, shaped to fit their boxes, for exporters that draw
/// them (PDF): for each `field` block id, glyph runs with x and baseline y
/// in tu from the box's top left, in fonts given by their index in `fonts`.
#[derive(Clone, Debug, Default)]
pub struct Answers<'f> {
    pub fonts: Vec<&'f [u8]>,
    pub runs: BTreeMap<String, Vec<GlyphItem>>,
}

/// Shapes the text and choice answers of a fixed document into the boxes
/// its layout gave their fields: one line, made smaller if it is too wide
/// (down to 60 %), or the lines that fit a multi-line box. Aligned to the
/// document's direction, like the field itself. `fonts` should cover the
/// answers; a missing glyph comes out as the font's `.notdef`.
pub fn shape_answers<'f>(doc: &Document, fonts: &'f FontStack) -> Answers<'f> {
    let mut fields: HashMap<&str, (&str, FieldKind)> = HashMap::new();
    doc.content.for_each_block(|b| {
        if let Block::Field {
            id, name, field, ..
        } = b
        {
            fields.insert(id, (name, *field));
        }
    });
    let right = doc.manifest.dir == Direction::Rtl;
    let mut runs = BTreeMap::new();
    for item in doc
        .layout
        .iter()
        .flat_map(|l| &l.pages)
        .flat_map(|p| &p.items)
    {
        let Item::Field(f) = item else { continue };
        let Some(&(name, kind)) = fields.get(f.block.as_str()) else {
            continue;
        };
        if kind == FieldKind::Checkbox {
            continue;
        }
        let Some(tmo_core::FormValue::Text(text)) = doc.form.get(name) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        if let Ok(r) = shape_answer(fonts, text, kind, f, right) {
            if !r.is_empty() {
                runs.insert(f.block.clone(), r);
            }
        }
    }
    Answers {
        fonts: fonts.fonts().iter().map(|f| f.data()).collect(),
        runs,
    }
}

fn shape_answer(
    fonts: &FontStack,
    text: &str,
    kind: FieldKind,
    f: &FieldItem,
    right: bool,
) -> std::result::Result<Vec<GlyphItem>, tmo_text::TextError> {
    let multiline = kind == FieldKind::Multiline;
    // The layout makes a one-line box twice the body size high and a
    // multi-line box six times.
    let size = if multiline { f.h / 6 } else { f.h / 2 }.max(1);
    let pad = (size / 3).max(1);
    let inner = (f.w - 2 * pad).max(1);
    let style = |size| ParagraphStyle {
        size,
        base: BaseDirection::Auto,
        language: None,
        isolates: Vec::new(),
        spans: Vec::new(),
    };
    let mut out = Vec::new();
    let mut place = |para: &Paragraph, line: &Line, baseline: i32| {
        let x = if right { f.w - pad - line.width } else { pad };
        for run in para.glyph_runs(line) {
            if let Item::Glyphs(g) = glyph_item(run, "#000000", x, baseline) {
                out.push(g);
            }
        }
    };
    if multiline {
        let para = Paragraph::shape(fonts, text, &style(size))?;
        let mut y = pad;
        for line in para.break_lines(inner) {
            if y + line.ascent > f.h {
                break;
            }
            place(&para, &line, y + line.ascent);
            y += line.height();
        }
    } else {
        let text = text.replace(['\r', '\n'], " ");
        let mut para = Paragraph::shape(fonts, &text, &style(size))?;
        let wide = para.width(0..text.len());
        if wide > inner {
            let smaller = (i64::from(size) * i64::from(inner) / i64::from(wide)) as i32;
            para = Paragraph::shape(fonts, &text, &style(smaller.max(size * 3 / 5)))?;
        }
        let line = para.break_lines(i32::MAX).remove(0);
        place(&para, &line, (f.h + line.ascent - line.descent) / 2);
    }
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

/// Page geometry in effect: the defaults with a document's page setups
/// applied (spec §4.2.4).
#[derive(Clone, Debug)]
struct Setup {
    width: i32,
    height: i32,
    margins: Margins,
    columns: i32,
    gap: i32,
    header: Vec<Block>,
    footer: Vec<Block>,
    numbers: bool,
    first_number: Option<u32>,
    /// Whether `start` is the right side.
    rtl: bool,
}

impl Setup {
    fn new(opts: &LayoutOptions, rtl: bool) -> Self {
        let m = opts.margin;
        Setup {
            width: opts.page_width,
            height: opts.page_height,
            margins: Margins {
                top: m,
                bottom: m,
                start: m,
                end: m,
            },
            columns: 1,
            gap: opts.base_size * 2,
            header: Vec::new(),
            footer: Vec::new(),
            numbers: opts.page_numbers,
            first_number: None,
            rtl,
        }
    }

    /// This setup with `p` applied: what `p` leaves out stays as it is.
    fn apply(&self, p: &PageSetup) -> Self {
        let pick = |new: &Vec<Block>, old: &Vec<Block>| {
            if new.is_empty() {
                old.clone()
            } else {
                new.clone()
            }
        };
        Setup {
            width: p.width.unwrap_or(self.width),
            height: p.height.unwrap_or(self.height),
            margins: p.margins.unwrap_or(self.margins),
            columns: p.columns.map_or(self.columns, |c| c.clamp(1, 16) as i32),
            gap: p.column_gap.unwrap_or(self.gap),
            header: pick(&p.header, &self.header),
            footer: pick(&p.footer, &self.footer),
            numbers: p.numbers.unwrap_or(self.numbers),
            first_number: p.first_number,
            rtl: self.rtl,
        }
    }

    fn left(&self) -> i32 {
        if self.rtl {
            self.margins.end
        } else {
            self.margins.start
        }
    }

    fn body_width(&self) -> i32 {
        (self.width - self.margins.start - self.margins.end).max(1)
    }

    fn column_width(&self) -> i32 {
        ((self.body_width() - self.gap * (self.columns - 1)) / self.columns).max(1)
    }

    /// Left edge of column `c`; columns are filled from the start side.
    fn column_x(&self, c: i32) -> i32 {
        let visual = if self.rtl { self.columns - 1 - c } else { c };
        self.left() + visual * (self.column_width() + self.gap)
    }
}

/// One column of one page: where a stretch of the flow goes.
#[derive(Clone, Copy, Debug)]
struct Slot {
    page: usize,
    /// Left edge of the column on the page.
    dx: i32,
    top: i32,
    bottom: i32,
}

/// Where content goes on the pages. Blocks are laid out in coordinates
/// relative to the current column; [`Flow::push`] moves them into place.
struct Flow {
    pages: Vec<Page>,
    /// The setup of each page, an index into `setups`.
    page_setup: Vec<usize>,
    setups: Vec<Setup>,
    slots: Vec<Slot>,
    paginate: bool,
    column: i32,
    y: i32,
    /// Footnotes to draw at the foot of a slot: `(slot, items, height)`.
    notes: Vec<(usize, Vec<Item>, i32)>,
    /// Pictures in front of (`false`) or behind (`true`) the text of a
    /// page: `(page, item, behind)`, in page coordinates.
    floats: Vec<(usize, Item, bool)>,
}

impl Flow {
    fn paged(setup: Setup) -> Self {
        let mut f = Flow {
            pages: Vec::new(),
            page_setup: Vec::new(),
            setups: vec![setup],
            slots: Vec::new(),
            paginate: true,
            column: 0,
            y: 0,
            notes: Vec::new(),
            floats: Vec::new(),
        };
        f.new_page();
        f
    }

    /// An endless single page, for measuring table cells, headers and
    /// footers.
    fn unbounded() -> Self {
        Flow {
            pages: vec![Page::default()],
            page_setup: Vec::new(),
            setups: Vec::new(),
            slots: vec![Slot {
                page: 0,
                dx: 0,
                top: 0,
                bottom: i32::MAX,
            }],
            paginate: false,
            column: 0,
            y: 0,
            notes: Vec::new(),
            floats: Vec::new(),
        }
    }

    fn setup(&self) -> &Setup {
        self.setups.last().expect("a paged flow has a setup")
    }

    fn new_page(&mut self) {
        let s = self.setup();
        let page = Page {
            width: s.width,
            height: s.height,
            items: Vec::new(),
        };
        self.pages.push(page);
        self.page_setup.push(self.setups.len() - 1);
        self.column = 0;
        self.open_slot();
    }

    fn open_slot(&mut self) {
        let s = self.setup();
        let top = s.margins.top;
        let slot = Slot {
            page: self.pages.len() - 1,
            dx: s.column_x(self.column),
            top,
            bottom: (s.height - s.margins.bottom).max(top + 1),
        };
        self.slots.push(slot);
        self.y = top;
    }

    /// Moves on to the next column, or the next page after the last one.
    fn next_column(&mut self) {
        if !self.paginate {
            return;
        }
        if self.column + 1 < self.setup().columns {
            self.column += 1;
            self.open_slot();
        } else {
            self.new_page();
        }
    }

    /// A page break, optionally with a new setup for the pages from here.
    fn page_break(&mut self, setup: Option<&PageSetup>) {
        if !self.paginate {
            return;
        }
        let fresh = self.column == 0 && self.at_top() && self.pages_items_empty();
        if let Some(p) = setup {
            let s = self.setup().apply(p);
            self.setups.push(s);
            if fresh {
                // Nothing on this page yet: set it up again instead.
                self.pages.pop();
                self.page_setup.pop();
                self.slots.pop();
            }
            self.new_page();
        } else if !fresh {
            self.new_page();
        }
    }

    fn pages_items_empty(&self) -> bool {
        self.pages.last().is_none_or(|p| p.items.is_empty())
    }

    fn slot(&self) -> usize {
        self.slots.len() - 1
    }

    fn top(&self) -> i32 {
        self.slots[self.slot()].top
    }

    fn bottom(&self) -> i32 {
        self.slots[self.slot()].bottom
    }

    fn at_top(&self) -> bool {
        self.y == self.top()
    }

    /// Moves to the next column unless `h` more fits in this one.
    fn ensure(&mut self, h: i32) {
        if self.paginate && self.y + h > self.bottom() && !self.at_top() {
            self.next_column();
        }
    }

    /// Vertical space; dropped at the top of a column.
    fn space(&mut self, h: i32) {
        if !self.at_top() {
            self.y += h;
        }
    }

    fn push(&mut self, item: Item) {
        self.push_to(self.slot(), item);
    }

    fn push_to(&mut self, slot: usize, item: Item) {
        let s = self.slots[slot];
        self.pages[s.page].items.push(translate(item, s.dx, 0));
    }

    /// `(slot, item index)`: a position to insert backgrounds at later.
    fn mark(&self) -> (usize, usize) {
        let s = self.slot();
        (s, self.pages[self.slots[s].page].items.len())
    }

    fn insert_at(&mut self, (slot, at): (usize, usize), item: Item) {
        let s = self.slots[slot];
        self.pages[s.page]
            .items
            .insert(at, translate(item, s.dx, 0));
    }

    /// The width of a column, at the left edge of the column.
    fn body_area(&self) -> Area {
        Area {
            x: 0,
            width: self.setups.last().map_or(i32::MAX / 4, Setup::column_width),
        }
    }
}

/// A horizontal slice of the column.
#[derive(Clone, Copy, Debug)]
struct Area {
    x: i32,
    width: i32,
}

impl Area {
    /// The area without `start` on the start side and `end` on the other.
    fn inset(self, start: i32, end: i32, rtl: bool) -> Area {
        let (left, right) = if rtl { (end, start) } else { (start, end) };
        Area {
            x: self.x + left,
            width: (self.width - left - right).max(1),
        }
    }
}

/// Context inherited by nested blocks.
#[derive(Clone, Copy, Debug, Default)]
struct Ctx<'d> {
    /// Inside list items and table cells: less space between paragraphs.
    tight: bool,
    /// Inside a quote: muted text color.
    muted: bool,
    /// The direction every paragraph is set in, instead of the paragraph's
    /// own first strong letter (table cells, blocks with `dir`).
    rtl: Option<bool>,
    color: Option<&'d str>,
    size: Option<i32>,
    /// Font stack index to try first.
    font: Option<usize>,
    align: Option<Align>,
}

/// First baseline of a block: `(slot, y)`.
type Baseline = Option<(usize, i32)>;

/// How a run of text is drawn, apart from its shape.
#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    color: Option<String>,
    highlight: Option<String>,
    underline: bool,
    strike: bool,
    bold: bool,
    italic: bool,
    /// Where the text links to.
    link: Option<String>,
}

/// A paragraph's text with its formatting, ready for shaping.
#[derive(Debug, Default)]
struct Rich {
    text: String,
    isolates: Vec<std::ops::Range<usize>>,
    spans: Vec<(std::ops::Range<usize>, SpanStyle)>,
    /// Byte ranges that are not drawn with the default look.
    looks: Vec<(std::ops::Range<usize>, Look)>,
    /// Footnote references: the byte range and the footnote's id.
    notes: Vec<(std::ops::Range<usize>, String)>,
}

impl Rich {
    fn plain(text: &str) -> Rich {
        Rich {
            text: text.to_owned(),
            ..Rich::default()
        }
    }
}

/// How a paragraph is set.
#[derive(Clone, Copy, Debug)]
struct TextSet<'a> {
    size: i32,
    color: &'a str,
    align: Align,
    rtl: Option<bool>,
    /// Percent of the natural line height.
    line_height: u32,
    indent_start: i32,
    indent_end: i32,
    first_line: i32,
    /// Extra room that must fit below the first line.
    keep: i32,
}

impl<'a> TextSet<'a> {
    fn new(size: i32, color: &'a str) -> Self {
        TextSet {
            size,
            color,
            align: Align::Start,
            rtl: None,
            line_height: 100,
            indent_start: 0,
            indent_end: 0,
            first_line: 0,
            keep: 0,
        }
    }
}

const LINK_COLOR: &str = "#0969DA";

struct Engine<'a> {
    fonts: &'a FontStack,
    opts: &'a LayoutOptions,
    rtl_doc: bool,
    images: &'a BTreeMap<u32, Vec<u8>>,
    /// Lower-case family name of each font in the stack.
    families: Vec<Option<String>>,
    /// While laying out headers and footers: `(page number, pages)`.
    page_no: std::cell::Cell<Option<(u32, u32)>>,
    /// The document's headings: `(id, level, text)`, for tables of
    /// contents.
    headings: Vec<(String, u8, String)>,
    /// The page number each heading was on in the last pass.
    heading_pages: HashMap<String, u32>,
    /// The blocks of each footnote.
    footnotes: HashMap<String, &'a [Block]>,
    /// Footnotes already placed in this pass.
    placed: RefCell<HashSet<String>>,
    /// The text of each footnote's first reference.
    note_markers: HashMap<String, String>,
}

impl Engine<'_> {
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

    fn font_index(&self, name: &str) -> Option<usize> {
        let name = name.trim().to_lowercase();
        self.families
            .iter()
            .position(|f| f.as_deref() == Some(name.as_str()))
    }

    fn color<'c>(&'c self, ctx: Ctx<'c>) -> &'c str {
        match ctx.color {
            Some(c) => c,
            None if ctx.muted => &self.opts.muted_color,
            None => &self.opts.text_color,
        }
    }

    /// `ctx` with what `style` sets for the blocks inside.
    fn inherit<'d>(&self, ctx: Ctx<'d>, style: &'d BlockStyle) -> Ctx<'d> {
        Ctx {
            rtl: style.dir.map(|d| d == Direction::Rtl).or(ctx.rtl),
            color: style.color.as_deref().or(ctx.color),
            size: style.size.or(ctx.size),
            font: style
                .font
                .as_deref()
                .and_then(|f| self.font_index(f))
                .or(ctx.font),
            align: style.align.or(ctx.align),
            ..ctx
        }
    }

    fn blocks<'d>(
        &self,
        flow: &mut Flow,
        blocks: &'d [Block],
        area: Area,
        ctx: Ctx<'d>,
    ) -> Result<Baseline> {
        let mut first = None;
        for b in blocks {
            let baseline = self.block(flow, b, area, ctx)?;
            first = first.or(baseline);
        }
        Ok(first)
    }

    fn block<'d>(
        &self,
        flow: &mut Flow,
        block: &'d Block,
        area: Area,
        outer: Ctx<'d>,
    ) -> Result<Baseline> {
        let empty = BlockStyle::default();
        let style = block.style().unwrap_or(&empty);
        let ctx = self.inherit(outer, style);
        let base = ctx.size.unwrap_or(self.opts.base_size);
        let rtl = ctx.rtl.unwrap_or(self.rtl_doc);

        // Default space before and after each kind of block.
        let after_para = if outer.tight { base / 4 } else { base * 3 / 4 };
        let heading_size = |level: u8| {
            let b = outer.size.unwrap_or(self.opts.base_size);
            style.size.unwrap_or(match level {
                1 => b * 2,
                2 => b * 8 / 5,
                3 => b * 13 / 10,
                4 => b * 23 / 20,
                _ => b,
            })
        };
        let (before, after) = match block {
            // Drawn at the foot of the page that refers to it.
            Block::Footnote { .. } => return Ok(None),
            Block::Heading { level, .. } => {
                let size = heading_size(*level);
                (size * 3 / 4, size / 3)
            }
            Block::Paragraph { .. } => (0, after_para),
            Block::List { .. } => (0, if outer.tight { 0 } else { base / 2 }),
            Block::Quote { .. } => (0, base / 4),
            Block::Code { .. } | Block::Table { .. } => (base / 4, base * 3 / 4),
            Block::Math { .. } => (base / 4, base),
            Block::Field { .. } => (0, base),
            // In front of or behind the text: no room, so no space either.
            Block::Image { place, caption, .. }
                if !place.wrap.is_inline() && caption.is_empty() && flow.paginate =>
            {
                (0, 0)
            }
            Block::Image { .. } | Block::Drawing { .. } => (0, base * 3 / 4),
            Block::Toc { .. } => (0, base * 3 / 4),
            Block::PageBreak { page, .. } => {
                flow.page_break(page.as_ref());
                return Ok(None);
            }
        };
        flow.space(style.space_before.unwrap_or(before));

        // Paragraphs and headings indent their own lines; other blocks
        // are narrowed.
        let text_block = matches!(block, Block::Heading { .. } | Block::Paragraph { .. });
        let mut inner = if text_block {
            area
        } else {
            area.inset(
                style.indent_start.unwrap_or(0),
                style.indent_end.unwrap_or(0),
                rtl,
            )
        };
        let shade = style.background.as_deref();
        let pad = base / 3;
        let start = flow.mark();
        let start_y = flow.y;
        if shade.is_some() {
            flow.y += pad;
            inner = inner.inset(pad, pad, rtl);
        }

        let first = match block {
            Block::Heading { id, content, .. } | Block::Paragraph { id, content, .. } => {
                let size = match block {
                    Block::Heading { level, .. } => heading_size(*level),
                    _ => base,
                };
                let rich = self.rich(content, size, ctx.font);
                let set = TextSet {
                    align: ctx.align.unwrap_or(Align::Start),
                    rtl: ctx.rtl,
                    line_height: style.line_height.unwrap_or(100),
                    indent_start: style.indent_start.unwrap_or(0),
                    indent_end: style.indent_end.unwrap_or(0),
                    first_line: style.first_line.unwrap_or(0),
                    keep: match block {
                        // Keep a heading with two lines of what follows.
                        Block::Heading { .. } => 2 * self.body_line_height(),
                        _ => 0,
                    },
                    ..TextSet::new(size, self.color(ctx))
                };
                self.text(flow, Some(id), &rich, &set, inner)?
            }
            Block::List { ordered, items, .. } => self.list(flow, *ordered, items, inner, ctx)?,
            Block::Quote { blocks, .. } => self.quote(flow, blocks, inner, ctx)?,
            Block::Math { id, text, .. } => {
                let rich = Rich::plain(text);
                let set = TextSet {
                    // Equations read left to right, centred unless told.
                    align: ctx.align.unwrap_or(Align::Center),
                    rtl: Some(false),
                    ..TextSet::new(base * 11 / 10, self.color(ctx))
                };
                self.text(flow, Some(id), &rich, &set, inner)?
            }
            Block::Code { id, text, .. } => {
                let size = style.size.unwrap_or(base * 9 / 10);
                let color = ctx.color.unwrap_or(&self.opts.text_color);
                self.code(flow, id, text, size, color, shade.is_none(), inner)?
            }
            Block::Table {
                rows,
                widths,
                header_rows,
                border,
                ..
            } => self.table(
                flow,
                rows,
                widths.as_deref(),
                *header_rows as usize,
                border.as_ref(),
                inner,
                ctx,
            )?,
            Block::Image {
                id,
                image,
                alt,
                width,
                caption,
                place,
                ..
            } => self.image(flow, id, (*image, place), alt, *width, caption, inner, ctx)?,
            Block::Drawing {
                id,
                width,
                height,
                shapes,
                caption,
                ..
            } => self.drawing(flow, id, (*width, *height), shapes, caption, inner, ctx)?,
            Block::Field {
                id,
                field,
                label,
                width,
                ..
            } => self.field(flow, id, *field, label, *width, inner, ctx)?,
            Block::Toc { levels, .. } => self.toc(flow, *levels, inner, ctx)?,
            Block::PageBreak { .. } | Block::Footnote { .. } => None,
        };

        if let Some(fill) = shade {
            flow.y += pad;
            let shade_area = if text_block {
                area
            } else {
                area.inset(
                    style.indent_start.unwrap_or(0),
                    style.indent_end.unwrap_or(0),
                    rtl,
                )
            };
            self.paint_behind(flow, start, start_y, shade_area, fill);
        }
        flow.y += style.space_after.unwrap_or(after);
        Ok(first)
    }

    /// Paints `fill` behind everything laid out since `start`, column by
    /// column.
    fn paint_behind(
        &self,
        flow: &mut Flow,
        start: (usize, usize),
        start_y: i32,
        area: Area,
        fill: &str,
    ) {
        let end = flow.slot();
        // From the last slot back, so the insert positions stay right.
        for s in (start.0..=end).rev() {
            let slot = flow.slots[s];
            let y0 = if s == start.0 { start_y } else { slot.top };
            let y1 = if s == end { flow.y } else { slot.bottom };
            if y1 <= y0 {
                continue;
            }
            let at = if s == start.0 { start.1 } else { 0 };
            flow.insert_at(
                (s, at),
                Item::Rect(RectItem {
                    x: area.x,
                    y: y0,
                    w: area.width,
                    h: y1 - y0,
                    fill: fill.to_owned(),
                }),
            );
        }
    }

    /// The text of `content` with its marks. In headers and footers, spans
    /// marked `page` and `pages` show the numbers.
    fn rich(&self, content: &[Span], size: i32, font: Option<usize>) -> Rich {
        let mut out = Rich::default();
        let numbers = self.page_no.get();
        for span in content {
            let mut look = Look::default();
            let mut style = SpanStyle {
                font,
                ..SpanStyle::default()
            };
            let (mut code, mut sup, mut sub, mut link) = (false, false, false, false);
            let mut text = span.text.as_str();
            let mut note = None;
            let number;
            for m in &span.marks {
                match m {
                    Mark::Simple(SimpleMark::Bold) => look.bold = true,
                    Mark::Simple(SimpleMark::Italic) => look.italic = true,
                    Mark::Simple(SimpleMark::Underline) => look.underline = true,
                    Mark::Simple(SimpleMark::Strike) => look.strike = true,
                    Mark::Simple(SimpleMark::Code) => code = true,
                    Mark::Simple(SimpleMark::Sup) => sup = true,
                    Mark::Simple(SimpleMark::Sub) => sub = true,
                    Mark::Simple(SimpleMark::Page) | Mark::Simple(SimpleMark::Pages) => {}
                    Mark::Link { link: to } => {
                        link = true;
                        look.link = Some(to.clone());
                    }
                    Mark::Color { color } => look.color = Some(color.clone()),
                    Mark::Highlight { highlight } => look.highlight = Some(highlight.clone()),
                    Mark::Size { size } => style.size = *size,
                    Mark::Font { font } => {
                        style.font = self.font_index(font).or(style.font);
                    }
                    Mark::Note { note: to } => {
                        // A raised number that leads to the note.
                        sup = true;
                        note = Some(to.clone());
                        if look.link.is_none() {
                            look.link = self
                                .footnotes
                                .get(to)
                                .and_then(|b| b.first())
                                .map(|b| format!("#{}", b.id()));
                        }
                    }
                }
            }
            if let Some((page, pages)) = numbers {
                let marked = |m: SimpleMark| span.marks.contains(&Mark::Simple(m));
                if marked(SimpleMark::Page) {
                    number = page.to_string();
                    text = &number;
                } else if marked(SimpleMark::Pages) {
                    number = pages.to_string();
                    text = &number;
                }
            }
            if link && look.color.is_none() {
                look.color = Some(LINK_COLOR.into());
            }
            let own = if style.size > 0 { style.size } else { size };
            if sup || sub {
                style.size = own * 7 / 10;
                style.rise = if sup { own * 35 / 100 } else { -own * 15 / 100 };
            }
            let range = out.text.len()..out.text.len() + text.len();
            out.text.push_str(text);
            if range.is_empty() {
                continue;
            }
            if let Some(n) = note {
                out.notes.push((range.clone(), n));
            }
            if style != SpanStyle::default() {
                match out.spans.last_mut() {
                    Some((r, s)) if r.end == range.start && *s == style => r.end = range.end,
                    _ => out.spans.push((range.clone(), style)),
                }
            }
            if look != Look::default() {
                match out.looks.last_mut() {
                    Some((r, l)) if r.end == range.start && *l == look => r.end = range.end,
                    _ => out.looks.push((range.clone(), look)),
                }
            }
            if code {
                // Neighbouring code spans form one isolate.
                match out.isolates.last_mut() {
                    Some(last) if last.end == range.start => last.end = range.end,
                    _ => out.isolates.push(range),
                }
            }
        }
        out
    }

    /// Shapes `rich` and places its lines, breaking pages between lines.
    fn text(
        &self,
        flow: &mut Flow,
        block: Option<&str>,
        rich: &Rich,
        set: &TextSet,
        area: Area,
    ) -> Result<Baseline> {
        // Headers and footers are drawn on every page: decoration.
        let block = if self.page_no.get().is_some() {
            None
        } else {
            block
        };
        let rtl = set.rtl.unwrap_or_else(|| self.is_rtl(&rich.text));
        let style = ParagraphStyle {
            size: set.size,
            base: if rtl {
                BaseDirection::Rtl
            } else {
                BaseDirection::Ltr
            },
            language: None,
            isolates: rich.isolates.clone(),
            spans: rich.spans.clone(),
        };
        let para = Paragraph::shape(self.fonts, &rich.text, &style)?;
        let mut look_at = vec![0usize; rich.text.len() + 1];
        let mut looks = vec![Look::default()];
        for (r, look) in &rich.looks {
            looks.push(look.clone());
            look_at[r.clone()].fill(looks.len() - 1);
        }

        let full = (area.width - set.indent_start - set.indent_end).max(1);
        let lines = para.break_lines_indented((full - set.first_line).max(1), full);
        let count = lines.len();
        let mut first = None;
        for (n, mut line) in lines.into_iter().enumerate() {
            let natural = line.height();
            let height = (i64::from(natural) * i64::from(set.line_height) / 100) as i32;
            // Footnotes first referred to on this line go to the foot of
            // the column it lands in.
            let notes = match block {
                Some(_) if flow.paginate => self.measure_notes(rich, &line.range, flow)?,
                _ => Vec::new(),
            };
            let notes_h: i32 = notes.iter().map(|n| n.2).sum();
            let rule = if notes.is_empty() {
                0
            } else {
                self.note_rule()
            };
            flow.ensure(height + if n == 0 { set.keep } else { 0 } + notes_h + rule);
            if !notes.is_empty() {
                let slot = flow.slot();
                if !flow.notes.iter().any(|n| n.0 == slot) {
                    flow.slots[slot].bottom -= rule;
                }
                flow.slots[slot].bottom -= notes_h;
                for (id, items, h) in notes {
                    self.placed.borrow_mut().insert(id);
                    flow.notes.push((slot, items, h));
                }
            }
            let baseline = flow.y + line.ascent + (height - natural) / 2;
            let indent = set.indent_start + if n == 0 { set.first_line } else { 0 };
            let (left, right) = if rtl {
                (area.x + set.indent_end, area.x + area.width - indent)
            } else {
                (area.x + indent, area.x + area.width - set.indent_end)
            };
            let last = n + 1 == count || rich.text[line.range.clone()].ends_with('\n');
            if set.align == Align::Justify && !last {
                justify(&mut line, &rich.text, right - left);
            }
            let x = match (set.align, rtl) {
                (Align::Center, _) => left + (right - left - line.width) / 2,
                (Align::Start | Align::Justify, false) | (Align::End, true) => left,
                (Align::Start | Align::Justify, true) | (Align::End, false) => right - line.width,
            };
            self.draw_line(
                flow, block, &para, &line, &looks, &look_at, set, x, baseline,
            );
            first = first.or(Some((flow.slot(), baseline)));
            flow.y += height;
        }
        Ok(first)
    }

    /// Draws one line: highlights, then the glyphs in runs of one font,
    /// size and look, then underlines and strike-through lines.
    #[allow(clippy::too_many_arguments)]
    fn draw_line(
        &self,
        flow: &mut Flow,
        block: Option<&str>,
        para: &Paragraph,
        line: &Line,
        looks: &[Look],
        look_at: &[usize],
        set: &TextSet,
        x: i32,
        baseline: i32,
    ) {
        let mut groups: Vec<(usize, GlyphItem, i32, i32)> = Vec::new();
        let mut prev_cluster = None;
        for g in &line.glyphs {
            let look = look_at[g.cluster];
            let new = groups.last().is_none_or(|(l, item, _, _)| {
                *l != look || item.font != g.font as u32 || item.size != g.size
            });
            if new {
                let l = &looks[look];
                groups.push((
                    look,
                    GlyphItem {
                        block: block.map(str::to_owned),
                        font: g.font as u32,
                        size: g.size,
                        color: l.color.clone().unwrap_or_else(|| set.color.to_owned()),
                        x: x + g.x,
                        y: baseline,
                        glyphs: Vec::new(),
                        clusters: Vec::new(),
                        bold: if l.bold { (g.size * 3 / 100).max(1) } else { 0 },
                        slant: if l.italic { 200 } else { 0 },
                    },
                    g.x,
                    g.x,
                ));
                prev_cluster = None;
            }
            let (_, item, lo, hi) = groups.last_mut().expect("a group was just pushed");
            if block.is_some() && prev_cluster != Some(g.cluster) {
                item.clusters
                    .push((item.glyphs.len() as u32, para.char_index(g.cluster) as u32));
                prev_cluster = Some(g.cluster);
            }
            item.glyphs.push((g.id, x + g.x - item.x, g.y));
            *lo = (*lo).min(g.x);
            *hi = (*hi).max(g.x + g.advance);
        }

        let rect = |x0: i32, y: i32, w: i32, h: i32, fill: &str| {
            Item::Rect(RectItem {
                x: x0,
                y,
                w,
                h,
                fill: fill.to_owned(),
            })
        };
        for (look, _, lo, hi) in &groups {
            if let Some(fill) = &looks[*look].highlight {
                let top = baseline - line.ascent;
                flow.push(rect(x + lo, top, hi - lo, line.ascent + line.descent, fill));
            }
        }
        // Clickable areas over linked text, one per run of the same target.
        let mut links: Vec<LinkItem> = Vec::new();
        for (look, _, lo, hi) in &groups {
            let Some(href) = &looks[*look].link else {
                continue;
            };
            let (x0, x1) = (x + lo, x + hi);
            match links.last_mut() {
                Some(l) if &l.href == href && (l.x + l.w - x0).abs() <= 1 + line.ascent / 2 => {
                    let right = (l.x + l.w).max(x1);
                    l.x = l.x.min(x0);
                    l.w = right - l.x;
                }
                _ => links.push(LinkItem {
                    x: x0,
                    y: baseline - line.ascent,
                    w: x1 - x0,
                    h: line.ascent + line.descent,
                    href: href.clone(),
                }),
            }
        }
        // Not in headers and footers, which are drawn on every page.
        if self.page_no.get().is_none() {
            for l in links {
                flow.push(Item::Link(l));
            }
        }
        let mut lines = Vec::new();
        for (look, item, lo, hi) in groups {
            let l = &looks[look];
            let thick = (item.size / 18).max(30);
            if l.underline {
                let y = baseline + item.size * 12 / 100;
                lines.push(rect(x + lo, y, hi - lo, thick, &item.color));
            }
            if l.strike {
                let y = baseline - item.size * 30 / 100 - thick / 2;
                lines.push(rect(x + lo, y, hi - lo, thick, &item.color));
            }
            if !item.glyphs.is_empty() {
                flow.push(Item::Glyphs(item));
            }
        }
        for l in lines {
            flow.push(l);
        }
    }

    /// A table of contents: each heading down to `levels`, indented by
    /// level, linked to the heading, with its page number at the far end.
    fn toc(&self, flow: &mut Flow, levels: u8, area: Area, ctx: Ctx) -> Result<Baseline> {
        let base = ctx.size.unwrap_or(self.opts.base_size);
        let color = self.color(ctx);
        let rtl = ctx.rtl.unwrap_or(self.rtl_doc);
        let mut first = None;
        let room = base * 3;
        for (id, level, text) in &self.headings {
            if *level > levels {
                continue;
            }
            let size = if *level == 1 { base } else { base * 19 / 20 };
            let mut rich = Rich::plain(text);
            if *level == 1 {
                rich.looks.push((
                    0..text.len(),
                    Look {
                        bold: true,
                        ..Look::default()
                    },
                ));
            }
            let set = TextSet {
                rtl: Some(rtl),
                indent_start: base * 3 / 2 * (i32::from(*level) - 1),
                indent_end: room,
                ..TextSet::new(size, color)
            };
            let top = flow.y;
            let slot = flow.slot();
            let Some((line_slot, baseline)) = self.text(flow, None, &rich, &set, area)? else {
                continue;
            };
            first = first.or(Some((line_slot, baseline)));
            // The page number, at the far end of the first line.
            let number = self
                .heading_pages
                .get(id)
                .map(u32::to_string)
                .unwrap_or_default();
            if !number.is_empty() {
                let (runs, line) = self.decoration(&number, size, false)?;
                let x = if rtl {
                    area.x
                } else {
                    area.x + area.width - line.width
                };
                for run in runs {
                    flow.push_to(line_slot, glyph_item(run, color, x, baseline));
                }
            }
            // The whole entry links to its heading (if it moved to the next
            // column, from there).
            let link_top = if line_slot == slot {
                top
            } else {
                self.slot_top(flow, line_slot)
            };
            flow.push_to(
                line_slot,
                Item::Link(LinkItem {
                    x: area.x,
                    y: link_top,
                    w: area.width,
                    h: (flow.y - link_top).max(1),
                    href: format!("#{id}"),
                }),
            );
            flow.y += base / 4;
        }
        Ok(first)
    }

    /// The footnotes first referred to in `range` of `rich`, laid out at
    /// the width of a column: `(id, items, height)`.
    fn measure_notes(
        &self,
        rich: &Rich,
        range: &std::ops::Range<usize>,
        flow: &Flow,
    ) -> Result<Vec<(String, Vec<Item>, i32)>> {
        let mut out: Vec<(String, Vec<Item>, i32)> = Vec::new();
        for (r, id) in &rich.notes {
            if r.start < range.start || r.start >= range.end {
                continue;
            }
            if self.placed.borrow().contains(id) || out.iter().any(|n| &n.0 == id) {
                continue;
            }
            let Some(blocks) = self.footnotes.get(id) else {
                continue;
            };
            let marker = &rich.text[r.clone()];
            let (items, h) = self.lay_note(blocks, marker, flow.body_area())?;
            out.push((id.clone(), items, h));
        }
        Ok(out)
    }

    /// Lays out a footnote's blocks in small type, from y = 0, with its
    /// `marker` (the reference's text) in front.
    fn lay_note(&self, blocks: &[Block], marker: &str, area: Area) -> Result<(Vec<Item>, i32)> {
        let mut f = Flow::unbounded();
        self.note_blocks(&mut f, blocks, marker, area)?;
        let h = f.y.max(1);
        Ok((f.pages.remove(0).items, h))
    }

    fn note_blocks(
        &self,
        flow: &mut Flow,
        blocks: &[Block],
        marker: &str,
        area: Area,
    ) -> Result<()> {
        let size = self.opts.base_size * 17 / 20;
        let ctx = Ctx {
            tight: true,
            size: Some(size),
            ..Ctx::default()
        };
        let rtl = self.rtl_doc;
        let indent = size * 3 / 2;
        let inner = area.inset(indent, 0, rtl);
        if let Some((slot, baseline)) = self.blocks(flow, blocks, inner, ctx)? {
            let (runs, line) = self.decoration(marker.trim(), size, rtl)?;
            let x = if rtl {
                area.x + area.width - line.width
            } else {
                area.x
            };
            for run in runs {
                flow.push_to(slot, glyph_item(run, &self.opts.text_color, x, baseline));
            }
        }
        Ok(())
    }

    /// Room for the short rule above a column's footnotes.
    fn note_rule(&self) -> i32 {
        self.opts.base_size * 3 / 4
    }

    /// Draws each slot's footnotes under a short rule at its foot.
    fn place_notes(&self, flow: &mut Flow) {
        let notes = std::mem::take(&mut flow.notes);
        let mut y_of: HashMap<usize, i32> = HashMap::new();
        let width = flow.body_area().width;
        for (slot, items, h) in notes {
            let y = *y_of.entry(slot).or_insert_with(|| {
                let top = flow.slots[slot].bottom;
                let w = width / 3;
                let x = if self.rtl_doc { width - w } else { 0 };
                flow.push_to(
                    slot,
                    Item::Rect(RectItem {
                        x,
                        y: top + self.note_rule() / 3,
                        w,
                        h: 50,
                        fill: self.opts.muted_color.clone(),
                    }),
                );
                top + self.note_rule()
            });
            for item in items {
                flow.push_to(slot, translate(item, 0, y));
            }
            y_of.insert(slot, y + h);
        }
    }

    fn slot_top(&self, flow: &Flow, slot: usize) -> i32 {
        flow.slots[slot].top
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
            spans: Vec::new(),
        };
        let para = Paragraph::shape(self.fonts, text, &style)?;
        let line = para.break_lines(i32::MAX).remove(0);
        Ok((para.glyph_runs(&line), line))
    }

    fn list<'d>(
        &self,
        flow: &mut Flow,
        ordered: bool,
        items: &'d [Vec<Block>],
        area: Area,
        ctx: Ctx<'d>,
    ) -> Result<Baseline> {
        let base = ctx.size.unwrap_or(self.opts.base_size);
        let rtl = ctx.rtl.unwrap_or(self.rtl_doc);
        let indent = base * 2;
        let gap = base / 2;
        let inner = area.inset(indent, 0, rtl);
        let item_ctx = Ctx { tight: true, ..ctx };
        let mut first = None;
        for (i, item) in items.iter().enumerate() {
            let Some((slot, baseline)) = self.blocks(flow, item, inner, item_ctx)? else {
                continue;
            };
            first = first.or(Some((slot, baseline)));
            let marker = if ordered {
                format!("{}.", i + 1)
            } else {
                "•".to_string()
            };
            let (runs, line) = self.decoration(&marker, base, rtl)?;
            let x = if rtl {
                area.x + area.width - indent + gap
            } else {
                area.x + indent - gap - line.width
            };
            for run in runs {
                flow.push_to(slot, glyph_item(run, self.color(ctx), x, baseline));
            }
        }
        Ok(first)
    }

    fn quote<'d>(
        &self,
        flow: &mut Flow,
        blocks: &'d [Block],
        area: Area,
        ctx: Ctx<'d>,
    ) -> Result<Baseline> {
        let base = ctx.size.unwrap_or(self.opts.base_size);
        let rtl = ctx.rtl.unwrap_or(self.rtl_doc);
        let bar = 300;
        let inner = area.inset(bar + base, 0, rtl);
        let bar_x = if rtl {
            area.x + area.width - bar
        } else {
            area.x
        };
        let start = (flow.slot(), flow.y);
        let first = self.blocks(flow, blocks, inner, Ctx { muted: true, ..ctx })?;
        let end = (flow.slot(), flow.y - base * 3 / 4);
        for s in start.0..=end.0 {
            let slot = flow.slots[s];
            let y0 = if s == start.0 { start.1 } else { slot.top };
            let y1 = if s == end.0 { end.1 } else { slot.bottom };
            if y1 > y0 {
                let rule = Item::Rect(RectItem {
                    x: bar_x,
                    y: y0,
                    w: bar,
                    h: y1 - y0,
                    fill: self.opts.rule_color.clone(),
                });
                flow.push_to(s, rule);
            }
        }
        Ok(first)
    }

    #[allow(clippy::too_many_arguments)]
    fn code(
        &self,
        flow: &mut Flow,
        id: &str,
        text: &str,
        size: i32,
        color: &str,
        shade: bool,
        area: Area,
    ) -> Result<Baseline> {
        let base = self.opts.base_size;
        let pad = if shade { base / 2 } else { 0 };
        let start = flow.mark();
        let start_y = flow.y;
        flow.y += pad;
        let inner = area.inset(pad, pad, false);
        let set = TextSet {
            rtl: Some(false),
            ..TextSet::new(size, color)
        };
        let first = self.text(flow, Some(id), &Rich::plain(text), &set, inner)?;
        flow.y += pad;
        if shade {
            self.paint_behind(flow, start, start_y, area, &self.opts.shade_color);
        }
        Ok(first)
    }

    #[allow(clippy::too_many_arguments)]
    fn table<'d>(
        &self,
        flow: &mut Flow,
        rows: &'d [Vec<Cell>],
        widths: Option<&[u32]>,
        header_rows: usize,
        border: Option<&Border>,
        area: Area,
        ctx: Ctx<'d>,
    ) -> Result<Baseline> {
        let grid = Grid::place(rows);
        let cols = grid.cols;
        if cols == 0 {
            return Ok(None);
        }
        let n_rows = rows.len();
        let base = ctx.size.unwrap_or(self.opts.base_size);
        let pad = base / 3;
        let rtl = ctx.rtl.unwrap_or(self.rtl_doc);
        let (line_w, line_color) = match border {
            Some(b) => (b.width, b.color.as_str()),
            None => (50, self.opts.rule_color.as_str()),
        };

        // Column edges from the relative widths.
        let given: Vec<u64> = widths
            .unwrap_or_default()
            .iter()
            .map(|&w| u64::from(w.max(1)))
            .collect();
        let mean = if given.is_empty() {
            1
        } else {
            (given.iter().sum::<u64>() / given.len() as u64).max(1)
        };
        let weights: Vec<u64> = (0..cols)
            .map(|c| given.get(c).copied().unwrap_or(mean))
            .collect();
        let total: u64 = weights.iter().sum();
        let mut edges = vec![0i32];
        let mut acc = 0u64;
        for w in &weights {
            acc += w;
            edges.push((acc * area.width.max(0) as u64 / total) as i32);
        }
        let table_w = edges[cols];

        // Lay out each cell on its own endless page to measure it.
        let cell_ctx = Ctx {
            tight: true,
            rtl: Some(rtl),
            ..ctx
        };
        let mut laid = Vec::with_capacity(grid.cells.len());
        for p in &grid.cells {
            let mut f = Flow::unbounded();
            let w = edges[p.col + p.cols] - edges[p.col] - 2 * pad;
            let cell_area = Area {
                x: 0,
                width: w.max(1),
            };
            self.blocks(&mut f, &p.cell.blocks, cell_area, cell_ctx)?;
            let h = (f.y - base / 4).max(0);
            laid.push((f.pages.remove(0).items, h));
        }
        let mut row_h = vec![2 * pad; n_rows];
        for (p, (_, h)) in grid.cells.iter().zip(&laid) {
            if p.rows == 1 {
                row_h[p.row] = row_h[p.row].max(h + 2 * pad);
            }
        }
        for (p, (_, h)) in grid.cells.iter().zip(&laid) {
            if p.rows > 1 {
                let have: i32 = row_h[p.row..p.row + p.rows].iter().sum();
                if h + 2 * pad > have {
                    row_h[p.row + p.rows - 1] += h + 2 * pad - have;
                }
            }
        }

        // Rows joined by a cell that spans them stay on one page.
        let mut groups: Vec<std::ops::Range<usize>> = Vec::new();
        let mut r = 0;
        while r < n_rows {
            let mut end = r + 1;
            let mut i = r;
            while i < end {
                for p in grid.cells.iter().filter(|p| p.row == i) {
                    end = end.max(p.row + p.rows);
                }
                i += 1;
            }
            groups.push(r..end);
            r = end;
        }
        let header_rows = header_rows.min(n_rows);
        let shaded = |row: usize| {
            if header_rows > 0 {
                row < header_rows
            } else {
                row == 0
            }
        };

        let mut first = None;
        let draw = |flow: &mut Flow, g: &std::ops::Range<usize>, first: &mut Baseline| {
            let y0 = flow.y;
            let group_h: i32 = row_h[g.clone()].iter().sum();
            for (p, (items, h)) in grid.cells.iter().zip(&laid) {
                if !g.contains(&p.row) {
                    continue;
                }
                // Edges are logical; RTL tables start on the right.
                let cw = edges[p.col + p.cols] - edges[p.col];
                let cx = area.x
                    + if rtl {
                        table_w - edges[p.col + p.cols]
                    } else {
                        edges[p.col]
                    };
                let cy = y0 + row_h[g.start..p.row].iter().sum::<i32>();
                let ch: i32 = row_h[p.row..p.row + p.rows].iter().sum();
                let fill = p
                    .cell
                    .background
                    .as_deref()
                    .or(shaded(p.row).then_some(self.opts.shade_color.as_str()));
                if let Some(fill) = fill {
                    flow.push(Item::Rect(RectItem {
                        x: cx,
                        y: cy,
                        w: cw,
                        h: ch,
                        fill: fill.to_owned(),
                    }));
                }
                let free = ch - 2 * pad - h;
                let dy = match p.cell.valign {
                    Some(VAlign::Middle) => free / 2,
                    Some(VAlign::Bottom) => free,
                    _ => 0,
                };
                for item in items {
                    let item = translate(item.clone(), cx + pad, cy + pad + dy);
                    if let (None, Item::Glyphs(gl)) = (&*first, &item) {
                        *first = Some((flow.slot(), gl.y));
                    }
                    flow.push(item);
                }
                if line_w > 0 {
                    for (x, y, w, h) in [(cx, cy, cw, line_w), (cx, cy, line_w, ch)] {
                        flow.push(Item::Rect(RectItem {
                            x,
                            y,
                            w,
                            h,
                            fill: line_color.to_owned(),
                        }));
                    }
                }
            }
            if line_w > 0 {
                flow.push(Item::Rect(RectItem {
                    x: area.x + table_w,
                    y: y0,
                    w: line_w,
                    h: group_h,
                    fill: line_color.to_owned(),
                }));
            }
            flow.y += group_h;
        };
        let bottom_line = |flow: &mut Flow| {
            if line_w > 0 {
                flow.push(Item::Rect(RectItem {
                    x: area.x,
                    y: flow.y,
                    w: table_w + line_w,
                    h: line_w,
                    fill: line_color.to_owned(),
                }));
            }
        };
        let heads: Vec<_> = groups
            .iter()
            .filter(|g| g.end <= header_rows)
            .cloned()
            .collect();
        let mut drawn_here = false;
        for g in &groups {
            let h: i32 = row_h[g.clone()].iter().sum();
            if flow.paginate && flow.y + h > flow.bottom() && !flow.at_top() {
                if drawn_here {
                    bottom_line(flow);
                }
                flow.next_column();
                if g.start >= header_rows {
                    for head in &heads {
                        draw(flow, head, &mut first);
                    }
                }
            }
            draw(flow, g, &mut first);
            drawn_here = true;
        }
        bottom_line(flow);
        Ok(first)
    }

    /// An image at its natural size (96 pixels per inch) or its preferred
    /// width, scaled down to fit the area and the page, centred unless the
    /// block says otherwise, with its caption under it. A turned picture
    /// takes the room of its turned box. One in front of or behind the
    /// text takes no room: it is drawn over or under the page where its
    /// block falls.
    #[allow(clippy::too_many_arguments)]
    fn image(
        &self,
        flow: &mut Flow,
        id: &str,
        (image, place): (u32, &ImagePlace),
        alt: &str,
        width: Option<i32>,
        caption: &[Span],
        area: Area,
        ctx: Ctx,
    ) -> Result<Baseline> {
        let info = self
            .images
            .get(&image)
            .and_then(|d| tmo_core::image::image_info(d));
        match info {
            None => self.image_placeholder(flow, alt, area)?,
            Some(info) => {
                let (iw, ih) = (i64::from(info.width), i64::from(info.height));
                let rotate = place.rotate.rem_euclid(360);
                let (sin, cos) = (f64::from(rotate)).to_radians().sin_cos();
                // The turned box of a w × h picture.
                let turned = |w: i64, h: i64| {
                    let (w, h) = (w as f64, h as f64);
                    (
                        (w * cos.abs() + h * sin.abs()).round() as i64,
                        (w * sin.abs() + h * cos.abs()).round() as i64,
                    )
                };
                // 1 px = 1/96 in = 75 tu.
                let mut w = width.map_or(iw * 75, i64::from).max(1);
                let mut h = (w * ih / iw).max(1);
                // Scaled down so the turned box fits the column and the page.
                let (bw, bh) = turned(w, h);
                let max_w = i64::from(area.width).max(1);
                let max_h = if flow.paginate {
                    i64::from(flow.bottom() - flow.top()).max(1)
                } else {
                    i64::MAX
                };
                let floating = !place.wrap.is_inline() && flow.paginate;
                let (lim_w, lim_h) = if floating {
                    let s = flow.setup();
                    (i64::from(s.width), i64::from(s.height))
                } else {
                    (max_w, max_h)
                };
                if bw > lim_w || bh > lim_h {
                    let k = (lim_w as f64 / bw as f64).min(lim_h as f64 / bh as f64);
                    w = ((w as f64 * k) as i64).max(1);
                    h = ((h as f64 * k) as i64).max(1);
                }
                let (bw, bh) = turned(w, h);
                let (w, h, bw, bh) = (w as i32, h as i32, bw as i32, bh as i32);
                let rtl = ctx.rtl.unwrap_or(self.rtl_doc);
                let x = match (ctx.align, rtl) {
                    (Some(Align::Start), false) | (Some(Align::End), true) => area.x,
                    (Some(Align::Start), true) | (Some(Align::End), false) => {
                        area.x + area.width - bw
                    }
                    _ => area.x + (area.width - bw) / 2,
                };
                if floating {
                    let slot = flow.slots[flow.slot()];
                    let s = &flow.setups[flow.page_setup[slot.page]];
                    // The turned box's top-left corner on the page.
                    let (bx, by) = match place.position {
                        Some([px, py]) => (s.left() + px, s.margins.top + py),
                        None => (slot.dx + x, flow.y),
                    };
                    // At least part of it stays on the page.
                    let bx = bx.clamp(-bw / 2, s.width - bw / 2);
                    let by = by.clamp(-bh / 2, s.height - bh / 2);
                    let item = Item::Image(ImageItem {
                        block: Some(id.to_string()),
                        image,
                        x: bx + (bw - w) / 2,
                        y: by + (bh - h) / 2,
                        w,
                        h,
                        rotate,
                    });
                    flow.floats
                        .push((slot.page, item, place.wrap == Wrap::Behind));
                } else {
                    flow.ensure(bh);
                    flow.push(Item::Image(ImageItem {
                        block: Some(id.to_string()),
                        image,
                        x: x + (bw - w) / 2,
                        y: flow.y + (bh - h) / 2,
                        w,
                        h,
                        rotate,
                    }));
                    flow.y += bh;
                }
            }
        }
        self.caption(flow, caption, area, ctx)?;
        Ok(None)
    }

    /// The caption under a picture or drawing.
    fn caption(&self, flow: &mut Flow, caption: &[Span], area: Area, ctx: Ctx) -> Result<()> {
        if !caption.is_empty() {
            let base = ctx.size.unwrap_or(self.opts.base_size);
            flow.y += base / 3;
            let size = base * 9 / 10;
            let rich = self.rich(caption, size, ctx.font);
            let set = TextSet {
                align: ctx.align.unwrap_or(Align::Center),
                rtl: ctx.rtl,
                ..TextSet::new(size, ctx.color.unwrap_or(&self.opts.muted_color))
            };
            self.text(flow, None, &rich, &set, area)?;
        }
        Ok(())
    }

    /// A vector drawing, scaled down to fit like a picture.
    #[allow(clippy::too_many_arguments)]
    fn drawing(
        &self,
        flow: &mut Flow,
        id: &str,
        (dw, dh): (i32, i32),
        shapes: &[Shape],
        caption: &[Span],
        area: Area,
        ctx: Ctx,
    ) -> Result<Baseline> {
        let (iw, ih) = (i64::from(dw.max(1)), i64::from(dh.max(1)));
        // Scale = num / den.
        let (mut num, mut den) = (1i64, 1i64);
        if iw > i64::from(area.width) {
            (num, den) = (i64::from(area.width.max(1)), iw);
        }
        if flow.paginate {
            let max_h = i64::from(flow.bottom() - flow.top()).max(1);
            if ih * num / den > max_h {
                (num, den) = (max_h, ih);
            }
        }
        let (w, h) = (
            (iw * num / den).max(1) as i32,
            (ih * num / den).max(1) as i32,
        );
        flow.ensure(h);
        let rtl = ctx.rtl.unwrap_or(self.rtl_doc);
        let x = match (ctx.align, rtl) {
            (Some(Align::Start), false) | (Some(Align::End), true) => area.x,
            (Some(Align::Start), true) | (Some(Align::End), false) => area.x + area.width - w,
            _ => area.x + (area.width - w) / 2,
        };
        for shape in shapes {
            let Ok(path) = tmo_core::path::Path::parse(&shape.d) else {
                continue;
            };
            let mut shape = shape.clone();
            shape.d = path.transform(num, den, 0, 0).to_data();
            if let Some(sw) = shape.stroke_width.or(shape.stroke.as_ref().map(|_| 100)) {
                if shape.stroke.is_some() {
                    shape.stroke_width = Some(((i64::from(sw) * num / den) as i32).max(1));
                }
            }
            flow.push(Item::Path(PathItem {
                block: Some(id.to_string()),
                x,
                y: flow.y,
                shape,
            }));
        }
        flow.y += h;
        self.caption(flow, caption, area, ctx)?;
        Ok(None)
    }

    /// A form field: its label, then the box a reader fills in.
    #[allow(clippy::too_many_arguments)]
    fn field(
        &self,
        flow: &mut Flow,
        id: &str,
        kind: FieldKind,
        label: &str,
        width: Option<i32>,
        area: Area,
        ctx: Ctx,
    ) -> Result<Baseline> {
        let base = self.opts.base_size;
        let (bw, bh) = match kind {
            FieldKind::Checkbox => (base * 3 / 2, base * 3 / 2),
            FieldKind::Multiline => (width.unwrap_or(area.width), base * 6),
            FieldKind::Text | FieldKind::Choice => (width.unwrap_or(area.width), base * 2),
        };
        let bw = bw.clamp(1, area.width.max(1));
        let gap = base / 4;
        let rich = Rich::plain(label);
        let set = TextSet {
            align: ctx.align.unwrap_or(Align::Start),
            rtl: ctx.rtl,
            keep: bh + gap,
            ..TextSet::new(base, self.color(ctx))
        };
        let first = self.text(flow, Some(id), &rich, &set, area)?;
        flow.y += gap;
        flow.ensure(bh);
        let rtl = ctx.rtl.unwrap_or(self.rtl_doc);
        let x = if rtl {
            area.x + area.width - bw
        } else {
            area.x
        };
        let y = flow.y;
        let edge = (base / 14).max(6);
        flow.push(Item::Rect(RectItem {
            x,
            y,
            w: bw,
            h: bh,
            fill: self.opts.muted_color.clone(),
        }));
        flow.push(Item::Rect(RectItem {
            x: x + edge,
            y: y + edge,
            w: (bw - 2 * edge).max(0),
            h: (bh - 2 * edge).max(0),
            fill: "#FFFFFF".to_owned(),
        }));
        flow.push(Item::Field(FieldItem {
            block: id.to_owned(),
            x,
            y,
            w: bw,
            h: bh,
        }));
        flow.y += bh;
        Ok(first)
    }

    fn image_placeholder(&self, flow: &mut Flow, alt: &str, area: Area) -> Result<()> {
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
            flow.push(glyph_item(run, &self.opts.muted_color, x, baseline));
        }
        flow.y += h;
        Ok(())
    }

    /// Headers, footers and page numbers, once the number of pages is known.
    /// Lays out the body and decorates the pages; returns them with the
    /// number printed on each.
    fn pages(&self, doc: &Document) -> Result<(Vec<Page>, Vec<u32>)> {
        let base = Setup::new(self.opts, self.rtl_doc);
        let setup = match &doc.content.page {
            Some(p) => base.apply(p),
            None => base,
        };
        let mut flow = Flow::paged(setup);
        self.placed.borrow_mut().clear();
        for block in &doc.content.blocks {
            let area = flow.body_area();
            self.block(&mut flow, block, area, Ctx::default())?;
        }
        // Footnotes no line led to (referred to only from a table, say, or
        // not at all) close the document.
        let rest: Vec<&Block> = doc
            .content
            .blocks
            .iter()
            .filter(
                |b| matches!(b, Block::Footnote { id, .. } if !self.placed.borrow().contains(id)),
            )
            .collect();
        if !rest.is_empty() {
            let area = flow.body_area();
            flow.ensure(self.note_rule() * 2);
            let w = area.width / 3;
            let x = if self.rtl_doc { area.width - w } else { 0 };
            flow.space(self.note_rule());
            flow.push(Item::Rect(RectItem {
                x,
                y: flow.y,
                w,
                h: 50,
                fill: self.opts.muted_color.clone(),
            }));
            flow.y += self.note_rule() * 2 / 3;
            for b in rest {
                if let Block::Footnote { id, blocks, .. } = b {
                    let marker = self.note_markers.get(id).map_or("", String::as_str);
                    self.note_blocks(&mut flow, blocks, marker, area)?;
                }
            }
        }
        self.place_notes(&mut flow);
        let Flow {
            mut pages,
            page_setup,
            setups,
            floats,
            ..
        } = flow;
        let numbers = self.decorate(&mut pages, &page_setup, &setups)?;
        // Pictures behind the text are drawn first, those in front last
        // (after headers and footers too), in the order of their blocks.
        let mut under: Vec<Vec<Item>> = vec![Vec::new(); pages.len()];
        for (page, item, behind) in floats {
            if behind {
                under[page].push(item);
            } else {
                pages[page].items.push(item);
            }
        }
        for (page, items) in pages.iter_mut().zip(under) {
            page.items.splice(0..0, items);
        }
        Ok((pages, numbers))
    }

    fn decorate(
        &self,
        pages: &mut [Page],
        page_setup: &[usize],
        setups: &[Setup],
    ) -> Result<Vec<u32>> {
        let mut numbers = Vec::with_capacity(pages.len());
        let total = pages.len() as u32;
        let mut number = 0u32;
        let mut prev = None;
        for (i, page) in pages.iter_mut().enumerate() {
            let si = page_setup[i];
            let s = &setups[si];
            number = match (prev != Some(si), s.first_number) {
                (true, Some(n)) => n,
                _ => number + 1,
            };
            prev = Some(si);
            numbers.push(number);
            self.page_no.set(Some((number, total)));
            let result = self.decorate_page(page, s, number);
            self.page_no.set(None);
            result?;
        }
        Ok(numbers)
    }

    fn decorate_page(&self, page: &mut Page, s: &Setup, number: u32) -> Result<()> {
        let base = self.opts.base_size;
        let place = |page: &mut Page, blocks: &[Block], top: i32, room: i32| -> Result<()> {
            let mut f = Flow::unbounded();
            let area = Area {
                x: 0,
                width: s.body_width(),
            };
            let ctx = Ctx {
                tight: true,
                ..Ctx::default()
            };
            self.blocks(&mut f, blocks, area, ctx)?;
            let h = (f.y - base / 4).max(0);
            let y = top + ((room - h) / 2).max(0);
            for item in f.pages.remove(0).items {
                page.items.push(translate(item, s.left(), y));
            }
            Ok(())
        };
        if !s.header.is_empty() {
            place(page, &s.header, 0, s.margins.top)?;
        }
        if !s.footer.is_empty() {
            let bottom = s.margins.bottom;
            place(page, &s.footer, s.height - bottom, bottom)?;
        } else if s.numbers {
            let size = base * 9 / 10;
            let (runs, line) = self.decoration(&number.to_string(), size, false)?;
            let x = (page.width - line.width) / 2;
            let baseline = page.height - s.margins.bottom / 2;
            for run in runs {
                let item = glyph_item(run, &self.opts.muted_color, x, baseline);
                page.items.push(item);
            }
        }
        Ok(())
    }
}

/// Spreads the room left on a line over its spaces.
fn justify(line: &mut Line, text: &str, width: i32) {
    let extra = width - line.width;
    let is_space = |cluster: usize| {
        text[cluster..]
            .chars()
            .next()
            .is_some_and(|c| c == ' ' || c == '\u{a0}')
    };
    let spaces = line.glyphs.iter().filter(|g| is_space(g.cluster)).count() as i32;
    if extra <= 0 || spaces == 0 {
        return;
    }
    let (mut shift, mut seen) = (0, 0);
    for g in &mut line.glyphs {
        g.x += shift;
        if is_space(g.cluster) {
            seen += 1;
            shift = extra * seen / spaces;
        }
    }
    line.width += extra;
}

/// A table's cells on the grid of rows and columns.
struct Grid<'d> {
    cells: Vec<Placed<'d>>,
    cols: usize,
}

struct Placed<'d> {
    cell: &'d Cell,
    row: usize,
    col: usize,
    rows: usize,
    cols: usize,
}

impl<'d> Grid<'d> {
    /// Each cell goes in the first column of its row that no cell above or
    /// before it covers.
    fn place(rows: &'d [Vec<Cell>]) -> Self {
        const MAX_COLS: usize = 1000;
        let mut taken: Vec<Vec<bool>> = vec![Vec::new(); rows.len()];
        let mut cells = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let mut c = 0;
            for cell in row {
                while taken[r].get(c).copied().unwrap_or(false) {
                    c += 1;
                }
                if c >= MAX_COLS {
                    break;
                }
                let span_c = (cell.colspan.max(1) as usize).min(MAX_COLS - c);
                let span_r = (cell.rowspan.max(1) as usize).min(rows.len() - r);
                for t in &mut taken[r..r + span_r] {
                    if t.len() < c + span_c {
                        t.resize(c + span_c, false);
                    }
                    t[c..c + span_c].fill(true);
                }
                cells.push(Placed {
                    cell,
                    row: r,
                    col: c,
                    rows: span_r,
                    cols: span_c,
                });
                c += span_c;
            }
        }
        let cols = taken.iter().map(Vec::len).max().unwrap_or(0);
        Grid { cells, cols }
    }
}

/// A decoration run: no block, no clusters.
fn glyph_item(run: GlyphRun, color: &str, line_x: i32, baseline: i32) -> Item {
    Item::Glyphs(GlyphItem {
        block: None,
        // Font stack index for now; `embed_fonts` turns it into a FONT id.
        font: run.font as u32,
        size: run.size,
        color: color.to_owned(),
        x: line_x + run.x,
        y: baseline,
        glyphs: run.glyphs,
        clusters: Vec::new(),
        bold: 0,
        slant: 0,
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
        Item::Link(mut l) => {
            l.x += dx;
            l.y += dy;
            Item::Link(l)
        }
        Item::Path(mut p) => {
            p.x += dx;
            p.y += dy;
            Item::Path(p)
        }
        Item::Field(mut f) => {
            f.x += dx;
            f.y += dy;
            Item::Field(f)
        }
    }
}
