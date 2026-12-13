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
}

/// A block of the semantic content tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Heading {
        id: String,
        level: u8,
        content: Vec<Span>,
    },
    Paragraph {
        id: String,
        content: Vec<Span>,
    },
    List {
        id: String,
        ordered: bool,
        items: Vec<Vec<Block>>,
    },
    Table {
        id: String,
        rows: Vec<Vec<Vec<Block>>>,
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
    },
    Code {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lang: Option<String>,
    },
    Quote {
        id: String,
        blocks: Vec<Block>,
    },
    PageBreak {
        id: String,
    },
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
    Link { link: String },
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
}

impl Block {
    pub fn id(&self) -> &str {
        match self {
            Block::Heading { id, .. }
            | Block::Paragraph { id, .. }
            | Block::List { id, .. }
            | Block::Table { id, .. }
            | Block::Image { id, .. }
            | Block::Code { id, .. }
            | Block::Quote { id, .. }
            | Block::PageBreak { id } => id,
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
                            for b in cell {
                                b.write_text(&mut s);
                            }
                            s.trim_end().to_string()
                        })
                        .collect();
                    out.push_str(&cells.join("\t"));
                    out.push('\n');
                }
            }
            Block::Image { alt, .. } => {
                out.push_str(&format!("[{alt}]\n"));
            }
            Block::Code { text, .. } => {
                out.push_str(text);
                out.push('\n');
            }
            Block::Quote { blocks, .. } => {
                for b in blocks {
                    b.write_text(out);
                }
            }
            Block::PageBreak { .. } => {}
        }
    }

    fn visit<'a>(&'a self, f: &mut impl FnMut(&'a Block)) {
        f(self);
        match self {
            Block::List { items, .. } => items.iter().flatten().for_each(|b| b.visit(f)),
            Block::Table { rows, .. } => rows.iter().flatten().flatten().for_each(|b| b.visit(f)),
            Block::Quote { blocks, .. } => blocks.iter().for_each(|b| b.visit(f)),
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

    /// Calls `f` for every block, depth first.
    pub fn for_each_block<'a>(&'a self, mut f: impl FnMut(&'a Block)) {
        for b in &self.blocks {
            b.visit(&mut f);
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
            } else if let Block::Image { alt, .. } = b {
                if alt.trim().is_empty() {
                    problem = Some(format!("image `{id}` has no alt text"));
                }
            }
        });
        match problem {
            Some(p) => Err(Error::InvalidDocument(format!("content: {p}"))),
            None => Ok(()),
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
            Block::Code { text, .. } => Some(text.clone()),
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
}

/// An `IMAG` chunk drawn into a box.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<String>,
    pub image: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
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

/// Whether `c` is `#RRGGBB` or `#RRGGBBAA`.
pub fn is_valid_color(c: &str) -> bool {
    let hex = c.strip_prefix('#').unwrap_or("");
    (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}
