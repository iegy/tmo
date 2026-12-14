// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Data model of the `MANI`, `CONT` and `meta` chunks (spec §4).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Base text direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Rtl,
    Ltr,
}

/// Whether the document carries a fixed layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    /// Has a `LAYT` chunk: pages look the same everywhere.
    Fixed,
    /// No `LAYT` chunk: readers lay the content out themselves.
    Reflow,
}

/// The `MANI` chunk (spec §4.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
    pub lang: String,
    pub dir: Direction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_count: Option<u32>,
    pub profile: Profile,
}

impl Manifest {
    /// A manifest for a reflow document written by this library.
    pub fn new(lang: impl Into<String>, dir: Direction) -> Self {
        Manifest {
            format: "tmo".into(),
            version: format!(
                "{}.{}",
                crate::format::VERSION_MAJOR,
                crate::format::VERSION_MINOR
            ),
            generator: Some(concat!("tmo-core ", env!("CARGO_PKG_VERSION")).into()),
            lang: lang.into(),
            dir,
            page_count: None,
            profile: Profile::Reflow,
        }
    }

    pub fn validate(&self) -> Result<()> {
        let bad = |m: &str| Err(Error::InvalidDocument(format!("manifest: {m}")));
        if self.format != "tmo" {
            return bad("`format` must be \"tmo\"");
        }
        if self.lang.trim().is_empty() {
            return bad("`lang` must not be empty");
        }
        if self.profile == Profile::Fixed && self.page_count.is_none() {
            return bad("fixed documents need `page_count`");
        }
        Ok(())
    }
}

/// The `CONT` chunk (spec §4.2).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Content {
    pub blocks: Vec<Block>,
    /// How pages are set up, for layout engines (spec §4.2.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageSetup>,
}

/// A block of the semantic content tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Heading {
        id: String,
        level: u8,
        content: Vec<Span>,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    Paragraph {
        id: String,
        content: Vec<Span>,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    List {
        id: String,
        ordered: bool,
        items: Vec<Vec<Block>>,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    Table {
        id: String,
        /// Rows of cells. A cell that a cell above or before it spans is
        /// left out of its row.
        rows: Vec<Vec<Cell>>,
        /// Relative column widths, one per column; equal when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        widths: Option<Vec<u32>>,
        /// Rows at the top that head the table (repeated on each page).
        #[serde(default, skip_serializing_if = "is_zero")]
        header_rows: u32,
        /// Grid lines; `None` uses the reader's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        border: Option<Border>,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    Image {
        id: String,
        /// Id of an `IMAG` chunk, from 1; 0 when the image is not available
        /// and only `alt` can be shown.
        image: u32,
        alt: String,
        /// Preferred width in tu; readers scale it down to fit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<i32>,
        /// Text shown under the picture.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        caption: Vec<Span>,
        /// Turned, and set in front of or behind the text (spec §4.2.5).
        #[serde(flatten)]
        place: ImagePlace,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    /// A form field a reader fills in. Its value is not part of the
    /// content: it goes in the `form` chunk (spec §4.9).
    Field {
        id: String,
        /// The name the value is stored under; unique in the document.
        name: String,
        #[serde(rename = "kind")]
        field: FieldKind,
        /// What the field asks for.
        label: String,
        /// The choices of a `choice` field.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        required: bool,
        /// The most characters a text field takes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_length: Option<u32>,
        /// Width of the box in tu; the text width when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<i32>,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    /// A display equation in linear Unicode notation (`x² + y² = z²`),
    /// centred and set left to right.
    Math {
        id: String,
        text: String,
        /// How to read it aloud, if the text is not enough.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alt: Option<String>,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    /// A vector drawing: shapes in a box of `width` × `height` tu, scaled
    /// to fit like a picture.
    Drawing {
        id: String,
        width: i32,
        height: i32,
        shapes: Vec<Shape>,
        alt: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        caption: Vec<Span>,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    Code {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lang: Option<String>,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    Quote {
        id: String,
        blocks: Vec<Block>,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    /// A footnote. It is not shown where it stands: `note` marks refer to
    /// it, and readers show it at the foot of the page of the first
    /// reference, or on demand.
    Footnote {
        id: String,
        blocks: Vec<Block>,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    /// A table of contents: readers list the document's headings here,
    /// each linked to its heading, with page numbers on fixed pages.
    Toc {
        id: String,
        /// Deepest heading level listed, 1-6.
        #[serde(default = "default_toc_levels")]
        levels: u8,
        #[serde(default, skip_serializing_if = "BlockStyle::is_empty")]
        style: BlockStyle,
    },
    PageBreak {
        id: String,
        /// A new page setup for the pages from here on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<PageSetup>,
    },
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Horizontal alignment, relative to the text direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    /// The side lines start on: right in Arabic, left in English.
    Start,
    End,
    Center,
    /// Both sides (the last line of a paragraph at the start).
    Justify,
}

/// How a picture sits with the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Wrap {
    /// In the flow: the text goes above and below it.
    #[default]
    Inline,
    /// Over the text, which runs as if the picture were not there.
    Front,
    /// Under the text, like a watermark.
    Behind,
}

impl Wrap {
    pub fn is_inline(&self) -> bool {
        *self == Wrap::Inline
    }
}

/// Where and how a picture is placed (spec §4.2). All of it is
/// optional; the default is an upright picture in the flow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImagePlace {
    /// Clockwise turn about the centre, in degrees (0 to 359).
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub rotate: i32,
    #[serde(default, skip_serializing_if = "Wrap::is_inline")]
    pub wrap: Wrap,
    /// For a picture in front of or behind the text: its top-left corner,
    /// in tu from the top-left corner of the body (inside the margins) of
    /// the page its block falls on. Without it, the picture stays where it
    /// would be in the flow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[i32; 2]>,
}

/// Vertical alignment in a table cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

/// How a block is set (spec §4.2.2). Every field is optional: what is not
/// given comes from the reader's defaults (or, for `color`, `size` and
/// `font`, from the block around it). Lengths in tu.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BlockStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    /// Base direction of the block's text, instead of its first strong
    /// letter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<Direction>,
    /// Distance between baselines, in percent of the font's own line
    /// height (100 = single, 150, 200 = double).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_before: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_after: Option<i32>,
    /// Indent on the side lines start on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indent_start: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indent_end: Option<i32>,
    /// Extra indent of the first line; negative for a hanging indent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_line: Option<i32>,
    /// Text color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Shade behind the block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Font size in tu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<i32>,
    /// Font family name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
}

impl BlockStyle {
    pub fn is_empty(&self) -> bool {
        *self == BlockStyle::default()
    }
}

/// Lines around and between table cells.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Border {
    /// Line width in tu; 0 for no lines.
    pub width: i32,
    pub color: String,
}

/// A table cell: its blocks and how it is set. Stored as a plain list of
/// blocks when it has no settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub blocks: Vec<Block>,
    /// Columns the cell covers (1 when absent).
    pub colspan: u32,
    /// Rows the cell covers (1 when absent).
    pub rowspan: u32,
    pub background: Option<String>,
    pub valign: Option<VAlign>,
}

impl Cell {
    pub fn new(blocks: Vec<Block>) -> Self {
        Cell {
            blocks,
            colspan: 1,
            rowspan: 1,
            background: None,
            valign: None,
        }
    }

    fn is_plain(&self) -> bool {
        self.colspan == 1 && self.rowspan == 1 && self.background.is_none() && self.valign.is_none()
    }
}

impl Cell {
    /// Rows of plain cells.
    pub fn rows(rows: Vec<Vec<Vec<Block>>>) -> Vec<Vec<Cell>> {
        rows.into_iter()
            .map(|r| r.into_iter().map(Cell::new).collect())
            .collect()
    }
}

impl From<Vec<Block>> for Cell {
    fn from(blocks: Vec<Block>) -> Self {
        Cell::new(blocks)
    }
}

#[derive(Serialize, Deserialize)]
struct CellObject {
    blocks: Vec<Block>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    colspan: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rowspan: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    valign: Option<VAlign>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CellForm {
    Plain(Vec<Block>),
    Object(CellObject),
}

impl Serialize for Cell {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        if self.is_plain() {
            return self.blocks.serialize(s);
        }
        CellObject {
            blocks: self.blocks.clone(),
            colspan: (self.colspan != 1).then_some(self.colspan),
            rowspan: (self.rowspan != 1).then_some(self.rowspan),
            background: self.background.clone(),
            valign: self.valign,
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for Cell {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(match CellForm::deserialize(d)? {
            CellForm::Plain(blocks) => Cell::new(blocks),
            CellForm::Object(o) => Cell {
                blocks: o.blocks,
                colspan: o.colspan.unwrap_or(1),
                rowspan: o.rowspan.unwrap_or(1),
                background: o.background,
                valign: o.valign,
            },
        })
    }
}

/// Page margins in tu. `start` is the side lines start on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Margins {
    pub top: i32,
    pub bottom: i32,
    pub start: i32,
    pub end: i32,
}

/// How pages are set up (spec §4.2.3). All lengths in tu.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PageSetup {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margins: Option<Margins>,
    /// Text columns (1 when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_gap: Option<i32>,
    /// Blocks at the top of every page; spans marked `page` and `pages`
    /// show the page number and the number of pages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub header: Vec<Block>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub footer: Vec<Block>,
    /// Page numbers at the foot of pages without a footer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbers: Option<bool>,
    /// The number of the first page (1 when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_number: Option<u32>,
}

/// A run of inline text with formatting marks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
}

impl Span {
    pub fn plain(text: impl Into<String>) -> Self {
        Span {
            text: text.into(),
            marks: Vec::new(),
        }
    }

    pub fn with(text: impl Into<String>, mark: Mark) -> Self {
        Span {
            text: text.into(),
            marks: vec![mark],
        }
    }
}

/// An inline formatting mark.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Mark {
    Simple(SimpleMark),
    Link {
        link: String,
    },
    /// Text color.
    Color {
        color: String,
    },
    /// Shade behind the text.
    Highlight {
        highlight: String,
    },
    /// Font size in tu.
    Size {
        size: i32,
    },
    /// Font family name.
    Font {
        font: String,
    },
    /// A footnote reference: the span (usually a number) refers to the
    /// `footnote` block with this id.
    Note {
        note: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SimpleMark {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Sup,
    Sub,
    /// The span shows the number of the page it is drawn on.
    Page,
    /// The span shows the number of pages.
    Pages,
}

impl Block {
    pub fn id(&self) -> &str {
        match self {
            Block::Heading { id, .. }
            | Block::Paragraph { id, .. }
            | Block::List { id, .. }
            | Block::Table { id, .. }
            | Block::Image { id, .. }
            | Block::Drawing { id, .. }
            | Block::Math { id, .. }
            | Block::Field { id, .. }
            | Block::Code { id, .. }
            | Block::Quote { id, .. }
            | Block::Footnote { id, .. }
            | Block::Toc { id, .. }
            | Block::PageBreak { id, .. } => id,
        }
    }

    /// Appends the block's text, in logical order, to `out`.
    pub fn write_text(&self, out: &mut String) {
        let spans = |out: &mut String, s: &[Span]| {
            for span in s {
                out.push_str(&span.text);
            }
            out.push('\n');
        };
        match self {
            Block::Heading { content, .. } | Block::Paragraph { content, .. } => {
                spans(out, content)
            }
            Block::List { ordered, items, .. } => {
                for (i, item) in items.iter().enumerate() {
                    if *ordered {
                        out.push_str(&format!("{}. ", i + 1));
                    } else {
                        out.push_str("• ");
                    }
                    for b in item {
                        b.write_text(out);
                    }
                }
            }
            Block::Table { rows, .. } => {
                for row in rows {
                    let cells: Vec<String> = row
                        .iter()
                        .map(|cell| {
                            let mut s = String::new();
                            for b in &cell.blocks {
                                b.write_text(&mut s);
                            }
                            s.trim_end().to_string()
                        })
                        .collect();
                    out.push_str(&cells.join("\t"));
                    out.push('\n');
                }
            }
            Block::Image { alt, .. } | Block::Drawing { alt, .. } => {
                out.push_str(&format!("[{alt}]\n"));
            }
            Block::Code { text, .. } | Block::Math { text, .. } => {
                out.push_str(text);
                out.push('\n');
            }
            Block::Quote { blocks, .. } | Block::Footnote { blocks, .. } => {
                for b in blocks {
                    b.write_text(out);
                }
            }
            Block::Field { label, .. } => {
                out.push_str(label);
                out.push('\n');
            }
            Block::Toc { .. } | Block::PageBreak { .. } => {}
        }
    }

    fn visit<'a>(&'a self, f: &mut impl FnMut(&'a Block)) {
        f(self);
        match self {
            Block::List { items, .. } => items.iter().flatten().for_each(|b| b.visit(f)),
            Block::Table { rows, .. } => rows
                .iter()
                .flatten()
                .flat_map(|c| &c.blocks)
                .for_each(|b| b.visit(f)),
            Block::Quote { blocks, .. } | Block::Footnote { blocks, .. } => {
                blocks.iter().for_each(|b| b.visit(f))
            }
            _ => {}
        }
    }
}

impl Content {
    /// The whole document as plain text, in logical order.
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for b in &self.blocks {
            b.write_text(&mut out);
        }
        out
    }

    /// Calls `f` for every block, depth first: the body, then the headers
    /// and footers of the page setups.
    pub fn for_each_block<'a>(&'a self, mut f: impl FnMut(&'a Block)) {
        for b in &self.blocks {
            b.visit(&mut f);
        }
        let mut setups: Vec<&'a PageSetup> = self.page.iter().collect();
        for b in &self.blocks {
            b.visit(&mut |b: &'a Block| {
                if let Block::PageBreak { page: Some(p), .. } = b {
                    setups.push(p);
                }
            });
        }
        for p in setups {
            for b in p.header.iter().chain(&p.footer) {
                b.visit(&mut f);
            }
        }
    }

    /// Checks the rules of spec §4.2: unique non-empty ids, heading levels,
    /// and alt text on images.
    pub fn validate(&self) -> Result<()> {
        let mut ids = std::collections::HashSet::new();
        let mut problem = None;
        self.for_each_block(|b| {
            if problem.is_some() {
                return;
            }
            let id = b.id();
            if id.is_empty() {
                problem = Some("a block has an empty id".to_string());
            } else if !ids.insert(id) {
                problem = Some(format!("block id `{id}` is used twice"));
            } else if let Block::Heading { level, .. } = b {
                if !(1..=6).contains(level) {
                    problem = Some(format!("heading `{id}` has level {level}, expected 1-6"));
                }
            } else if let Block::Image { alt, .. } | Block::Drawing { alt, .. } = b {
                if alt.trim().is_empty() {
                    problem = Some(format!("`{id}` has no alt text"));
                }
            }
            if problem.is_none() {
                problem = b
                    .check_settings()
                    .err()
                    .map(|e| format!("block `{id}`: {e}"));
            }
        });
        if problem.is_none() {
            if let Some(p) = &self.page {
                problem = p.check().err().map(|e| format!("page: {e}"));
            }
        }
        // Footnotes stand at the top level, and hold plain blocks.
        let footnotes: std::collections::HashSet<&str> = self
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Footnote { .. }))
            .map(Block::id)
            .collect();
        if problem.is_none() {
            let mut nested = 0;
            self.for_each_block(|b| {
                if matches!(b, Block::Footnote { .. }) {
                    nested += 1;
                }
            });
            if nested != footnotes.len() {
                problem = Some("a footnote is inside another block or a page header".into());
            }
            for b in &self.blocks {
                if let Block::Footnote { id, blocks, .. } = b {
                    for inner in blocks {
                        inner.visit(&mut |x| {
                            if matches!(x, Block::Toc { .. } | Block::PageBreak { .. }) {
                                problem.get_or_insert(format!(
                                    "footnote `{id}` holds a table of contents or a page break"
                                ));
                            }
                        });
                    }
                }
            }
        }
        if problem.is_none() {
            self.for_each_block(|b| {
                let spans: &[Span] = match b {
                    Block::Heading { content, .. } | Block::Paragraph { content, .. } => content,
                    Block::Image { caption, .. } | Block::Drawing { caption, .. } => caption,
                    _ => &[],
                };
                for m in spans.iter().flat_map(|s| &s.marks) {
                    if let Mark::Note { note } = m {
                        if !footnotes.contains(note.as_str()) {
                            problem.get_or_insert(format!(
                                "a footnote reference goes to `{note}`, which is not a footnote"
                            ));
                        }
                    }
                    if let Mark::Link { link } = m {
                        if link.trim().is_empty() {
                            problem.get_or_insert("a link has no target".to_string());
                        } else if let Some(t) = link.strip_prefix('#') {
                            if !ids.contains(t) {
                                problem.get_or_insert(format!(
                                    "a link goes to `#{t}`, which is not a block"
                                ));
                            }
                        }
                    }
                }
            });
        }
        match problem {
            Some(p) => Err(Error::InvalidDocument(format!("content: {p}"))),
            None => Ok(()),
        }
    }
}

fn check_color(c: &Option<String>, what: &str) -> std::result::Result<(), String> {
    match c {
        Some(c) if !is_valid_color(c) => Err(format!("{what} `{c}` is not a color")),
        _ => Ok(()),
    }
}

fn check_positive(n: Option<i32>, what: &str) -> std::result::Result<(), String> {
    match n {
        Some(n) if n <= 0 => Err(format!("{what} must be greater than 0")),
        _ => Ok(()),
    }
}

fn check_spans(spans: &[Span]) -> std::result::Result<(), String> {
    for m in spans.iter().flat_map(|s| &s.marks) {
        match m {
            Mark::Color { color } => check_color(&Some(color.clone()), "color")?,
            Mark::Highlight { highlight } => check_color(&Some(highlight.clone()), "highlight")?,
            Mark::Size { size } => check_positive(Some(*size), "size")?,
            Mark::Font { font } if font.trim().is_empty() => {
                return Err("font must not be empty".into())
            }
            Mark::Note { note } if note.trim().is_empty() => {
                return Err("a footnote reference has no target".into())
            }
            _ => {}
        }
    }
    Ok(())
}

impl BlockStyle {
    fn check(&self) -> std::result::Result<(), String> {
        check_color(&self.color, "color")?;
        check_color(&self.background, "background")?;
        check_positive(self.size, "size")?;
        check_positive(
            self.line_height.map(|n| n.min(i32::MAX as u32) as i32),
            "line_height",
        )?;
        for (n, what) in [
            (self.space_before, "space_before"),
            (self.space_after, "space_after"),
            (self.indent_start, "indent_start"),
            (self.indent_end, "indent_end"),
        ] {
            if n.is_some_and(|n| n < 0) {
                return Err(format!("{what} must not be negative"));
            }
        }
        if self.font.as_ref().is_some_and(|f| f.trim().is_empty()) {
            return Err("font must not be empty".into());
        }
        Ok(())
    }
}

impl PageSetup {
    fn check(&self) -> std::result::Result<(), String> {
        check_positive(self.width, "width")?;
        check_positive(self.height, "height")?;
        if let Some(m) = self.margins {
            if [m.top, m.bottom, m.start, m.end].iter().any(|&n| n < 0) {
                return Err("margins must not be negative".into());
            }
        }
        if self.columns == Some(0) {
            return Err("columns must be at least 1".into());
        }
        if self.column_gap.is_some_and(|n| n < 0) {
            return Err("column_gap must not be negative".into());
        }
        Ok(())
    }
}

impl Block {
    /// The block's style, if it can have one.
    pub fn style(&self) -> Option<&BlockStyle> {
        match self {
            Block::Heading { style, .. }
            | Block::Paragraph { style, .. }
            | Block::List { style, .. }
            | Block::Table { style, .. }
            | Block::Image { style, .. }
            | Block::Drawing { style, .. }
            | Block::Math { style, .. }
            | Block::Field { style, .. }
            | Block::Code { style, .. }
            | Block::Quote { style, .. }
            | Block::Footnote { style, .. }
            | Block::Toc { style, .. } => Some(style),
            Block::PageBreak { .. } => None,
        }
    }

    /// The rules of spec §4.2.1–§4.2.3 for one block's settings.
    fn check_settings(&self) -> std::result::Result<(), String> {
        if let Some(style) = self.style() {
            style.check()?;
        }
        match self {
            Block::Heading { content, .. } | Block::Paragraph { content, .. } => {
                check_spans(content)
            }
            Block::Image { caption, place, .. } => {
                if !(0..360).contains(&place.rotate) {
                    return Err("an image's rotate must be 0 to 359".into());
                }
                if place
                    .position
                    .is_some_and(|p| p.iter().any(|n| n.unsigned_abs() > 1 << 30))
                {
                    return Err("an image's position is out of range".into());
                }
                check_spans(caption)
            }
            Block::Field {
                name,
                label,
                field,
                options,
                max_length,
                width,
                ..
            } => {
                if name.trim().is_empty() || label.trim().is_empty() {
                    return Err("a field needs a name and a label".into());
                }
                if *field == FieldKind::Choice {
                    if options.is_empty() || options.iter().any(|o| o.trim().is_empty()) {
                        return Err("a choice field needs non-empty options".into());
                    }
                    let mut seen = std::collections::HashSet::new();
                    if !options.iter().all(|o| seen.insert(o)) {
                        return Err("a choice field has an option twice".into());
                    }
                } else if !options.is_empty() {
                    return Err("only a choice field has options".into());
                }
                if max_length.is_some() && !matches!(field, FieldKind::Text | FieldKind::Multiline)
                {
                    return Err("only a text field has a max_length".into());
                }
                if max_length == &Some(0) || width.is_some_and(|w| w <= 0) {
                    return Err("max_length and width must be greater than 0".into());
                }
                Ok(())
            }
            Block::Math { text, alt, .. } => {
                if text.trim().is_empty() {
                    return Err("an equation is empty".into());
                }
                if alt.as_ref().is_some_and(|a| a.trim().is_empty()) {
                    return Err("an equation's alt must not be empty".into());
                }
                Ok(())
            }
            Block::Drawing {
                width,
                height,
                shapes,
                caption,
                ..
            } => {
                if *width <= 0 || *height <= 0 {
                    return Err("a drawing needs a width and height greater than 0".into());
                }
                for shape in shapes {
                    shape.check()?;
                }
                check_spans(caption)
            }
            Block::Toc { levels, .. } if !(1..=6).contains(levels) => {
                Err("a table of contents lists levels 1-6".into())
            }
            Block::PageBreak { page: Some(p), .. } => p.check(),
            Block::Table {
                rows,
                widths,
                border,
                ..
            } => {
                if let Some(b) = border {
                    if b.width < 0 {
                        return Err("border width must not be negative".into());
                    }
                    check_color(&Some(b.color.clone()), "border color")?;
                }
                if widths.as_ref().is_some_and(|w| w.contains(&0)) {
                    return Err("column widths must be greater than 0".into());
                }
                for cell in rows.iter().flatten() {
                    if cell.colspan == 0 || cell.rowspan == 0 {
                        return Err("colspan and rowspan must be at least 1".into());
                    }
                    check_color(&cell.background, "cell background")?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

/// The `meta` chunk (spec §4.6). Unknown fields are kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Block {
    /// The text a `LAYT` glyph run's `clusters` index into (spec §4.3):
    /// the concatenated spans of a heading or paragraph, or a code block's
    /// text. Other blocks have no text of their own.
    pub fn own_text(&self) -> Option<String> {
        match self {
            Block::Heading { content, .. } | Block::Paragraph { content, .. } => {
                Some(content.iter().map(|s| s.text.as_str()).collect())
            }
            Block::Code { text, .. } | Block::Math { text, .. } => Some(text.clone()),
            Block::Field { label, .. } => Some(label.clone()),
            _ => None,
        }
    }
}

/// The `LAYT` chunk: fixed pages (spec §4.3). All lengths in tu.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub pages: Vec<Page>,
}

/// One fixed page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub width: i32,
    pub height: i32,
    pub items: Vec<Item>,
}

/// Something drawn on a page, in painting order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Item {
    Glyphs(GlyphItem),
    Image(ImageItem),
    Rect(RectItem),
    /// A clickable area: nothing is drawn.
    Link(LinkItem),
    /// A vector shape.
    Path(PathItem),
    /// Where a form field's box is: readers put the control here.
    Field(FieldItem),
}

/// The box of a form field on a page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldItem {
    /// The `field` block it belongs to.
    pub block: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A vector shape: path data (see [`crate::path`]), filled, stroked or
/// both.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub d: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    /// Line width in tu; 100 (1 pt) when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<i32>,
    /// Fill with the even-odd rule instead of non-zero.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub even_odd: bool,
}

impl Shape {
    /// The line width, in tu.
    pub fn line_width(&self) -> i32 {
        self.stroke_width.unwrap_or(100)
    }

    /// The rules of spec §4.3 for a shape.
    pub fn check(&self) -> std::result::Result<(), String> {
        crate::path::Path::parse(&self.d)?;
        if self.fill.is_none() && self.stroke.is_none() {
            return Err("a shape needs a fill, a stroke or both".into());
        }
        check_color(&self.fill, "fill")?;
        check_color(&self.stroke, "stroke")?;
        if self.stroke_width.is_some_and(|w| w <= 0) {
            return Err("stroke_width must be greater than 0".into());
        }
        Ok(())
    }
}

/// A shape on a page, with its path data relative to `x`, `y`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathItem {
    /// The drawing block it belongs to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<String>,
    pub x: i32,
    pub y: i32,
    #[serde(flatten)]
    pub shape: Shape,
}

/// Where a link on a page goes: a URL, or `#id` for a block of the
/// document. Readers show a URL before opening it (spec §5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkItem {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub href: String,
}

/// A run of glyphs from one font at one size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlyphItem {
    /// The `CONT` block this text comes from. `None` marks decoration, such
    /// as list bullets, that is not part of the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<String>,
    /// Id of a `FONT` chunk.
    pub font: u32,
    pub size: i32,
    pub color: String,
    pub x: i32,
    /// Baseline.
    pub y: i32,
    /// `(glyph_id, x, y)` in visual order; x relative to the run, y from
    /// the baseline, positive downward.
    pub glyphs: Vec<(u16, i32, i32)>,
    /// `(glyph_index, char_index)` pairs mapping glyphs to the block's text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clusters: Vec<(u32, u32)>,
    /// Synthetic bold: the outlines are also stroked with a line this wide
    /// (tu), for fonts without a bold face.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub bold: i32,
    /// Synthetic italic: the glyphs lean right by this many thousandths of
    /// their height (200 is about 11 degrees).
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub slant: i32,
}

fn is_zero_i32(n: &i32) -> bool {
    *n == 0
}

/// An `IMAG` chunk drawn into a box.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<String>,
    pub image: u32,
    /// The picture's box before it is turned.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Clockwise turn about the box's centre, in degrees.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub rotate: i32,
}

/// A filled rectangle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RectItem {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub fill: String,
}

fn default_toc_levels() -> u8 {
    3
}

/// What kind of value a form field takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    /// One line of text.
    Text,
    /// Several lines of text.
    Multiline,
    /// On or off.
    Checkbox,
    /// One of the field's options.
    Choice,
}

/// A colour: sRGB with optional transparency, or CMYK for print.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    /// Red, green, blue and alpha, 0-255.
    Rgb(u8, u8, u8, u8),
    /// Cyan, magenta, yellow and black, in whole percent (0-100).
    Cmyk(u8, u8, u8, u8),
}

impl Color {
    /// Parses `#RRGGBB`, `#RRGGBBAA` or `cmyk(c, m, y, k)` (whole percents,
    /// for example `cmyk(0, 100, 100, 0)`).
    pub fn parse(s: &str) -> Option<Color> {
        if let Some(hex) = s.strip_prefix('#') {
            if !(hex.len() == 6 || hex.len() == 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let ch = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
            let a = if hex.len() == 8 { ch(6)? } else { 255 };
            return Some(Color::Rgb(ch(0)?, ch(2)?, ch(4)?, a));
        }
        let args = s.strip_prefix("cmyk(")?.strip_suffix(')')?;
        let mut v = [0u8; 4];
        let mut parts = args.split(',');
        for slot in &mut v {
            let t = parts.next()?.trim();
            if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) || t.len() > 3 {
                return None;
            }
            *slot = t.parse().ok().filter(|n| *n <= 100)?;
        }
        parts
            .next()
            .is_none()
            .then_some(Color::Cmyk(v[0], v[1], v[2], v[3]))
    }

    /// The colour on a screen, as `(r, g, b, a)` (0-255). CMYK is
    /// converted the plain way, `255 × (1 − c) × (1 − k)`: print colour
    /// management is the printer's job.
    pub fn to_rgba(self) -> (u8, u8, u8, u8) {
        match self {
            Color::Rgb(r, g, b, a) => (r, g, b, a),
            Color::Cmyk(c, m, y, k) => {
                let f = |v: u8| {
                    (255.0 * (1.0 - f64::from(v) / 100.0) * (1.0 - f64::from(k) / 100.0)).round()
                        as u8
                };
                (f(c), f(m), f(y), 255)
            }
        }
    }

    /// `#RRGGBB` or `#RRGGBBAA`, for screens.
    pub fn to_hex(self) -> String {
        let (r, g, b, a) = self.to_rgba();
        if a == 255 {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
        }
    }
}

/// Whether `c` is a colour: `#RRGGBB`, `#RRGGBBAA` or `cmyk(c, m, y, k)`.
pub fn is_valid_color(c: &str) -> bool {
    Color::parse(c).is_some()
}
