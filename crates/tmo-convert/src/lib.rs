// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! # tmo-convert
//!
//! Conversions between TMO and other formats:
//!
//! - [`markdown`]: Markdown (CommonMark with GitHub tables and
//!   strikethrough) to TMO, and TMO content back to Markdown.
//! - `docx` (feature `docx`, on by default): Word documents to TMO.
//! - `pdf` (feature `pdf`, on by default): PDF files to TMO, best effort.
//! - `html` (feature `html`, on by default): HTML pages to TMO.
//! - `svg` (feature `svg`, on by default): SVG drawings to `drawing` blocks.

pub mod markdown {
    use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
    use tmo_core::model::{Block, Content, Mark, SimpleMark, Span};

    /// Converts Markdown to a TMO content tree. Block ids are `b1`, `b2`, ...
    ///
    /// ```
    /// let content = tmo_convert::markdown::to_content("# عنوان\n\nفقرة **مهمة**.");
    /// assert_eq!(content.plain_text(), "عنوان\nفقرة مهمة.\n");
    /// ```
    pub fn to_content(markdown: &str) -> Content {
        parse(markdown).0
    }

    /// The content, and the source of each image block: `(block id, url)`.
    fn parse(markdown: &str) -> (Content, Vec<(String, String)>) {
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_MATH;
        let mut b = Builder::default();
        b.stack.push(Frame::Blocks(Vec::new()));
        for event in Parser::new_ext(markdown, options) {
            b.event(event);
        }
        b.flush_inline();
        let mut content = match b.stack.pop() {
            Some(Frame::Blocks(blocks)) => Content { page: None, blocks },
            _ => Content::default(),
        };
        // Footnotes go at the top level, in the order they were referred to;
        // references to a note that was never written stay as they were.
        b.footnotes.sort_by_key(|(n, _)| *n);
        let defined: std::collections::HashSet<String> = b
            .footnotes
            .iter()
            .map(|(_, f)| f.id().to_string())
            .collect();
        let labels = std::mem::take(&mut b.notes);
        crate::for_each_span(&mut content.blocks, &mut |span| {
            let missing = span.marks.iter().find_map(|m| match m {
                Mark::Note { note } if !defined.contains(note) => Some(note.clone()),
                _ => None,
            });
            if let Some(id) = missing {
                span.marks.retain(|m| !matches!(m, Mark::Note { .. }));
                if let Some((label, _)) = labels.iter().find(|(_, (_, i))| *i == id) {
                    span.text = format!("[^{label}]");
                }
            }
        });
        content
            .blocks
            .extend(b.footnotes.into_iter().map(|(_, f)| f));
        crate::resolve_links(&mut content);
        (content, b.image_srcs)
    }

    /// A container being filled.
    enum Frame {
        /// Root, block quote, list item or table cell.
        Blocks(Vec<Block>),
        List {
            ordered: bool,
            items: Vec<Vec<Block>>,
        },
        Table {
            rows: Vec<Vec<Vec<Block>>>,
        },
        Row(Vec<Vec<Block>>),
        /// A footnote definition, with its label.
        Note(String),
    }

    /// What the inline buffer becomes when it is flushed.
    enum Pending {
        Paragraph,
        Heading(u8),
    }

    #[derive(Default)]
    struct Builder {
        stack: Vec<Frame>,
        spans: Vec<Span>,
        marks: Vec<Mark>,
        pending: Option<Pending>,
        code: Option<(String, Option<String>)>,
        image_alt: Option<String>,
        image_src: String,
        image_srcs: Vec<(String, String)>,
        next_id: u32,
        /// Footnote labels: their number (in order of first reference) and
        /// block id.
        notes: std::collections::HashMap<String, (u32, String)>,
        /// Finished footnotes and their numbers.
        footnotes: Vec<(u32, Block)>,
        /// Inline tags (`<span style>`, `<u>`, `<mark>`...) still open, with
        /// the marks each one added.
        html_marks: Vec<(String, Vec<Mark>)>,
        /// `<div style>` wrappers still open: how their blocks are set.
        divs: Vec<tmo_core::model::BlockStyle>,
    }

    impl Builder {
        fn id(&mut self) -> String {
            self.next_id += 1;
            format!("b{}", self.next_id)
        }

        /// The number and block id of a footnote label.
        fn note(&mut self, label: &str) -> (u32, String) {
            let n = self.notes.len() as u32 + 1;
            self.notes
                .entry(label.to_string())
                .or_insert_with(|| (n, format!("fn{n}")))
                .clone()
        }

        fn push_block(&mut self, block: Block) {
            if let Some(Frame::Blocks(blocks)) = self.stack.last_mut() {
                blocks.push(block);
            }
        }

        fn text(&mut self, text: &str, extra: Option<Mark>) {
            if let Some(alt) = &mut self.image_alt {
                alt.push_str(text);
                return;
            }
            if let Some((code, _)) = &mut self.code {
                code.push_str(text);
                return;
            }
            let mut marks = self.marks.clone();
            marks.extend(extra);
            match self.spans.last_mut() {
                Some(last) if last.marks == marks => last.text.push_str(text),
                _ => self.spans.push(Span {
                    text: text.to_string(),
                    marks,
                }),
            }
        }

        /// Turns buffered inline text into a paragraph or heading.
        fn flush_inline(&mut self) {
            let spans = std::mem::take(&mut self.spans);
            let pending = self.pending.take();
            if spans.iter().all(|s| s.text.trim().is_empty()) {
                return;
            }
            let id = self.id();
            let block = match pending {
                Some(Pending::Heading(level)) => Block::Heading {
                    style: Default::default(),
                    id,
                    level,
                    content: spans,
                },
                // `[TOC]` on its own: a table of contents.
                _ if spans.iter().all(|s| s.marks.is_empty())
                    && spans
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect::<String>()
                        .trim()
                        .eq_ignore_ascii_case("[toc]") =>
                {
                    Block::Toc {
                        id,
                        levels: 3,
                        style: Default::default(),
                    }
                }
                _ => Block::Paragraph {
                    style: Default::default(),
                    id,
                    content: spans,
                },
            };
            self.push_block(self.styled(block));
        }

        /// A paragraph or heading, set the way the `<div>` around it says.
        fn styled(&self, mut block: Block) -> Block {
            let mut merged = tmo_core::model::BlockStyle::default();
            for d in &self.divs {
                merged = crate::style_html::overlay(merged, d);
            }
            if merged.is_empty() {
                return block;
            }
            if let Block::Paragraph { style, .. } | Block::Heading { style, .. } = &mut block {
                *style = merged;
            }
            block
        }

        /// Raw HTML: the few tags that carry formatting are read, the rest
        /// is dropped.
        fn html(&mut self, html: &str) {
            for tag in crate::style_html::tags(html) {
                use crate::style_html::Tag as T;
                match tag {
                    T::Div(style) => self.divs.push(style),
                    T::EndDiv => {
                        self.divs.pop();
                    }
                    T::Open(name, marks) => {
                        self.marks.extend(marks.iter().cloned());
                        self.html_marks.push((name, marks));
                    }
                    T::Close(name) => {
                        if let Some(at) = self.html_marks.iter().rposition(|(n, _)| *n == name) {
                            let (_, marks) = self.html_marks.remove(at);
                            for m in marks {
                                if let Some(i) = self.marks.iter().rposition(|x| *x == m) {
                                    self.marks.remove(i);
                                }
                            }
                        }
                    }
                    T::Break => self.text("\n", None),
                }
            }
        }

        /// Tags left open at the end of a block do not carry on into the next.
        fn close_html(&mut self) {
            for (_, marks) in std::mem::take(&mut self.html_marks) {
                for m in marks {
                    if let Some(i) = self.marks.iter().rposition(|x| *x == m) {
                        self.marks.remove(i);
                    }
                }
            }
        }

        fn event(&mut self, event: Event) {
            match event {
                Event::Start(tag) => self.start(tag),
                Event::End(tag) => self.end(tag),
                Event::Text(t) => self.text(&t, None),
                Event::Code(t) => self.text(&t, Some(Mark::Simple(SimpleMark::Code))),
                Event::Html(h) | Event::InlineHtml(h) => self.html(&h),
                Event::SoftBreak => self.text(" ", None),
                Event::HardBreak => self.text("\n", None),
                Event::DisplayMath(t) => {
                    self.flush_inline();
                    let text = t.trim().to_string();
                    if !text.is_empty() {
                        let id = self.id();
                        self.push_block(Block::Math {
                            id,
                            text,
                            alt: None,
                            style: Default::default(),
                        });
                    }
                }
                // Inline math stays as the code it was written as.
                Event::InlineMath(t) => self.text(&t, Some(Mark::Simple(SimpleMark::Code))),
                Event::FootnoteReference(label) => {
                    let (n, note) = self.note(&label);
                    let marks = std::mem::take(&mut self.marks);
                    self.marks = marks.clone();
                    self.marks.push(Mark::Note { note });
                    // Its own span, even next to another reference.
                    self.spans.push(Span {
                        text: n.to_string(),
                        marks: self.marks.clone(),
                    });
                    self.marks = marks;
                }
                _ => {}
            }
        }

        fn start(&mut self, tag: Tag) {
            match tag {
                Tag::FootnoteDefinition(label) => {
                    self.flush_inline();
                    self.note(&label);
                    self.stack.push(Frame::Note(label.to_string()));
                    self.stack.push(Frame::Blocks(Vec::new()));
                }
                Tag::Paragraph => {
                    self.flush_inline();
                    self.pending = Some(Pending::Paragraph);
                }
                Tag::Heading { level, .. } => {
                    self.flush_inline();
                    self.pending = Some(Pending::Heading(heading_level(level)));
                }
                Tag::BlockQuote(_) => {
                    self.flush_inline();
                    self.stack.push(Frame::Blocks(Vec::new()));
                }
                Tag::List(start) => {
                    self.flush_inline();
                    self.stack.push(Frame::List {
                        ordered: start.is_some(),
                        items: Vec::new(),
                    });
                }
                Tag::Item | Tag::TableCell => {
                    self.flush_inline();
                    self.stack.push(Frame::Blocks(Vec::new()));
                }
                Tag::Table(_) => {
                    self.flush_inline();
                    self.stack.push(Frame::Table { rows: Vec::new() });
                }
                Tag::TableHead | Tag::TableRow => self.stack.push(Frame::Row(Vec::new())),
                Tag::CodeBlock(kind) => {
                    self.flush_inline();
                    let lang = match kind {
                        CodeBlockKind::Fenced(l) if !l.is_empty() => Some(l.to_string()),
                        _ => None,
                    };
                    self.code = Some((String::new(), lang));
                }
                Tag::Emphasis => self.marks.push(Mark::Simple(SimpleMark::Italic)),
                Tag::Strong => self.marks.push(Mark::Simple(SimpleMark::Bold)),
                Tag::Strikethrough => self.marks.push(Mark::Simple(SimpleMark::Strike)),
                Tag::Superscript => self.marks.push(Mark::Simple(SimpleMark::Sup)),
                Tag::Subscript => self.marks.push(Mark::Simple(SimpleMark::Sub)),
                Tag::Link { dest_url, .. } => self.marks.push(Mark::Link {
                    link: dest_url.to_string(),
                }),
                Tag::Image { dest_url, .. } => {
                    self.image_src = dest_url.to_string();
                    // Images are blocks in TMO: end the paragraph around them.
                    let resume = self.pending.is_some();
                    self.flush_inline();
                    if resume {
                        self.pending = Some(Pending::Paragraph);
                    }
                    self.image_alt = Some(String::new());
                }
                _ => {}
            }
        }

        fn end(&mut self, tag: TagEnd) {
            match tag {
                TagEnd::Paragraph | TagEnd::Heading(_) => {
                    self.flush_inline();
                    self.close_html();
                }
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Link => {
                    self.marks.pop();
                }
                TagEnd::Image => {
                    let alt = self.image_alt.take().unwrap_or_default();
                    let id = self.id();
                    let alt = if alt.trim().is_empty() {
                        "image".to_string()
                    } else {
                        alt
                    };
                    let resume = self.pending.take();
                    self.image_srcs
                        .push((id.clone(), std::mem::take(&mut self.image_src)));
                    self.push_block(Block::Image {
                        place: Default::default(),
                        caption: Vec::new(),
                        style: Default::default(),
                        id,
                        image: 0,
                        alt,
                        width: None,
                    });
                    self.pending = resume;
                }
                TagEnd::CodeBlock => {
                    if let Some((text, lang)) = self.code.take() {
                        let id = self.id();
                        let text = text.strip_suffix('\n').unwrap_or(&text).to_string();
                        // A ```svg block is a drawing.
                        #[cfg(feature = "svg")]
                        if lang
                            .as_deref()
                            .is_some_and(|l| l.eq_ignore_ascii_case("svg"))
                        {
                            if let Some(b) = crate::drawing_block(&text, id.clone(), None) {
                                self.push_block(b);
                                return;
                            }
                        }
                        // A ```form block is a form field.
                        if lang
                            .as_deref()
                            .is_some_and(|l| l.eq_ignore_ascii_case("form"))
                        {
                            if let Some(b) = crate::form_block(&text, &id) {
                                self.push_block(b);
                                return;
                            }
                        }
                        self.push_block(Block::Code {
                            style: Default::default(),
                            id,
                            text,
                            lang,
                        });
                    }
                }
                TagEnd::FootnoteDefinition => {
                    self.flush_inline();
                    if let Some(Frame::Blocks(blocks)) = self.stack.pop() {
                        if let Some(Frame::Note(label)) = self.stack.pop() {
                            let (n, id) = self.note(&label);
                            if !self.footnotes.iter().any(|(_, f)| f.id() == id) {
                                self.footnotes.push((
                                    n,
                                    Block::Footnote {
                                        id,
                                        blocks,
                                        style: Default::default(),
                                    },
                                ));
                            }
                        }
                    }
                }
                TagEnd::BlockQuote(_) => {
                    self.flush_inline();
                    if let Some(Frame::Blocks(blocks)) = self.stack.pop() {
                        let id = self.id();
                        self.push_block(Block::Quote {
                            style: Default::default(),
                            id,
                            blocks,
                        });
                    }
                }
                TagEnd::Item => {
                    self.flush_inline();
                    if let Some(Frame::Blocks(blocks)) = self.stack.pop() {
                        if let Some(Frame::List { items, .. }) = self.stack.last_mut() {
                            items.push(blocks);
                        }
                    }
                }
                TagEnd::List(_) => {
                    if let Some(Frame::List { ordered, items }) = self.stack.pop() {
                        let id = self.id();
                        self.push_block(Block::List {
                            style: Default::default(),
                            id,
                            ordered,
                            items,
                        });
                    }
                }
                TagEnd::TableCell => {
                    self.flush_inline();
                    if let Some(Frame::Blocks(blocks)) = self.stack.pop() {
                        if let Some(Frame::Row(cells)) = self.stack.last_mut() {
                            cells.push(blocks);
                        }
                    }
                }
                TagEnd::TableHead | TagEnd::TableRow => {
                    if let Some(Frame::Row(cells)) = self.stack.pop() {
                        if let Some(Frame::Table { rows }) = self.stack.last_mut() {
                            rows.push(cells);
                        }
                    }
                }
                TagEnd::Table => {
                    if let Some(Frame::Table { rows }) = self.stack.pop() {
                        let id = self.id();
                        self.push_block(Block::Table {
                            border: None,
                            header_rows: 0,
                            style: Default::default(),
                            widths: None,
                            id,
                            rows: tmo_core::model::Cell::rows(rows),
                        });
                    }
                }
                _ => {}
            }
        }
    }

    fn heading_level(level: HeadingLevel) -> u8 {
        match level {
            HeadingLevel::H1 => 1,
            HeadingLevel::H2 => 2,
            HeadingLevel::H3 => 3,
            HeadingLevel::H4 => 4,
            HeadingLevel::H5 => 5,
            HeadingLevel::H6 => 6,
        }
    }

    pub use crate::markdown_out::{from_content, from_document};
    pub use crate::{DocOptions, Image};

    /// Converts Markdown to a reflow-only TMO document with a manifest and
    /// metadata. Typeset it with `tmo_layout::typeset` for fixed pages.
    pub fn to_document(markdown: &str, opts: &DocOptions) -> tmo_core::Document {
        crate::document(to_content(markdown), opts, crate::Defaults::default())
    }

    /// Like [`to_document`], with images: `load` gets each image's URL as
    /// written (`![alt](url)`) and returns the file's bytes, or `None` to
    /// leave the image out and show its alt text. Only PNG, JPEG and WebP
    /// files within the size limits are kept. Each URL is loaded once.
    pub fn to_document_with_images(
        markdown: &str,
        opts: &DocOptions,
        mut load: impl FnMut(&str) -> Option<Image>,
    ) -> tmo_core::Document {
        let (mut content, srcs) = parse(markdown);
        let images = crate::attach_images(&mut content, srcs, |url| {
            load(url).filter(|i| crate::usable_image(&i.data))
        });
        let mut doc = crate::document(content, opts, crate::Defaults::default());
        doc.images = images;
        doc
    }

    /// Reads Markdown into a content tree for an editor that keeps its
    /// pictures itself: image blocks are numbered from 1, one number per
    /// distinct source, and the sources come back in that order (number
    /// `n` is `sources[n - 1]`). [`from_tree`] is the inverse.
    pub fn to_tree(markdown: &str) -> (Content, Vec<String>) {
        let (mut content, srcs) = parse(markdown);
        let mut sources = Vec::new();
        crate::attach_images(&mut content, srcs, |src| {
            sources.push(src.to_owned());
            Some(Image {
                data: Vec::new(),
                width: None,
            })
        });
        (content, sources)
    }

    pub use crate::markdown_out::from_tree;
}

/// A reflow document from a content tree, with a manifest and metadata
/// from `opts` (direction and language guessed from the text when not
/// given), the way the `to_document` functions make them.
pub fn content_document(content: Content, opts: &DocOptions) -> tmo_core::Document {
    document(content, opts, Defaults::default())
}

#[cfg(feature = "docx")]
pub mod docx;
#[cfg(feature = "html")]
pub mod html;
mod markdown_out;
#[cfg(feature = "pdf")]
pub mod pdf;
mod style_html;
#[cfg(feature = "svg")]
pub mod svg;

/// A form field from the JSON of a ```form block, or `None` when it is not
/// a valid field.
fn form_block(text: &str, id: &str) -> Option<Block> {
    let mut v: serde_json::Value = serde_json::from_str(text).ok()?;
    let o = v.as_object_mut()?;
    o.insert("type".into(), "field".into());
    o.insert("id".into(), id.into());
    let b: Block = serde_json::from_value(v).ok()?;
    let content = Content {
        page: None,
        blocks: vec![b.clone()],
    };
    content.validate().ok()?;
    Some(b)
}

/// A `drawing` block from SVG markup, if it draws anything.
#[cfg(feature = "svg")]
pub(crate) fn drawing_block(
    svg: &str,
    id: String,
    alt: Option<String>,
) -> Option<tmo_core::model::Block> {
    if svg.len() > 4 << 20 {
        return None;
    }
    let d = svg::to_drawing(svg)?;
    let alt = alt
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .or(d.title)
        .unwrap_or_else(|| "رسم".to_string());
    Some(tmo_core::model::Block::Drawing {
        id,
        width: d.width,
        height: d.height,
        shapes: d.shapes,
        alt,
        caption: Vec::new(),
        style: Default::default(),
    })
}

use tmo_core::model::{Block, Content, Direction, Manifest, Metadata};

/// Whether `data` is an image a document can hold.
pub(crate) fn usable_image(data: &[u8]) -> bool {
    tmo_core::image::image_info(data).is_some_and(|i| i.within_limits())
}

/// An image file for a document, with an optional preferred width in tu.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub data: Vec<u8>,
    pub width: Option<i32>,
}

impl From<Vec<u8>> for Image {
    fn from(data: Vec<u8>) -> Self {
        Image { data, width: None }
    }
}

/// Numbers images from 1 (one id per distinct source) and points image
/// blocks at them; an image's width fills in blocks that have none. `srcs`
/// pairs block ids with sources; `load` returns the image of a source, or
/// `None` to leave the block without one.
pub(crate) fn attach_images(
    content: &mut Content,
    srcs: Vec<(String, String)>,
    mut load: impl FnMut(&str) -> Option<Image>,
) -> std::collections::BTreeMap<u32, Vec<u8>> {
    use std::collections::{BTreeMap, HashMap};
    let mut images = BTreeMap::new();
    let mut by_src: HashMap<String, Option<(u32, Option<i32>)>> = HashMap::new();
    let mut by_block: HashMap<String, (u32, Option<i32>)> = HashMap::new();
    for (block, src) in srcs {
        let found = *by_src.entry(src.clone()).or_insert_with(|| {
            let img = load(&src)?;
            let id = images.len() as u32 + 1;
            images.insert(id, img.data);
            Some((id, img.width))
        });
        if let Some(found) = found {
            by_block.insert(block, found);
        }
    }
    fn walk(blocks: &mut [Block], ids: &HashMap<String, (u32, Option<i32>)>) {
        for b in blocks {
            match b {
                Block::Image {
                    id, image, width, ..
                } => {
                    if let Some(&(n, w)) = ids.get(id.as_str()) {
                        *image = n;
                        if width.is_none() {
                            *width = w.filter(|w| *w > 0);
                        }
                    }
                }
                Block::List { items, .. } => items.iter_mut().for_each(|i| walk(i, ids)),
                Block::Table { rows, .. } => rows
                    .iter_mut()
                    .flatten()
                    .for_each(|c| walk(&mut c.blocks, ids)),
                Block::Quote { blocks, .. } => walk(blocks, ids),
                _ => {}
            }
        }
    }
    walk(&mut content.blocks, &by_block);
    images
}

/// Options for the `to_document` functions. Every field left empty is
/// taken from the source document, or guessed.
#[derive(Clone, Debug, Default)]
pub struct DocOptions {
    /// `None` picks RTL or LTR from the text.
    pub dir: Option<Direction>,
    /// Defaults to the source's language, else `ar` for RTL documents and
    /// `en` for LTR ones.
    pub lang: Option<String>,
    /// Defaults to the source's title, else the first heading.
    pub title: Option<String>,
    /// Defaults to the source's authors.
    pub authors: Vec<String>,
}

/// What a source format knows about itself, used where [`DocOptions`] is
/// silent.
#[derive(Clone, Debug, Default)]
pub(crate) struct Defaults {
    pub dir: Option<Direction>,
    pub lang_rtl: Option<String>,
    pub lang_ltr: Option<String>,
    pub meta: Metadata,
}

/// RTL if the first strong letter is Arabic or Hebrew.
pub(crate) fn first_strong_direction(content: &Content) -> Direction {
    let rtl = content.plain_text().chars().find_map(|c| match c {
        'a'..='z' | 'A'..='Z' => Some(false),
        '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FEFC}' => Some(true),
        _ => None,
    });
    if rtl.unwrap_or(false) {
        Direction::Rtl
    } else {
        Direction::Ltr
    }
}

/// A heading's anchor as GitHub and most Markdown tools make it: lower
/// case, punctuation dropped, spaces as hyphens. Arabic letters stay.
pub fn slug(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || is_combining(c) {
                Some(c)
            } else if c.is_whitespace() {
                Some('-')
            } else {
                None
            }
        })
        .collect()
}

fn is_combining(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0300}'..='\u{036F}')
}

/// Points links within the document (`#...`) at block ids. A target that
/// is not a block id is looked up as a heading's anchor (its [`slug`],
/// with `-1`, `-2` for repeats); a link that leads nowhere becomes plain
/// text, so the content stays valid.
pub(crate) fn resolve_links(content: &mut Content) {
    let mut ids = std::collections::HashSet::new();
    let mut anchors: std::collections::HashMap<String, String> = Default::default();
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    content.for_each_block(|b| {
        ids.insert(b.id().to_string());
        if let Block::Heading { id, .. } = b {
            let base = slug(&b.own_text().unwrap_or_default());
            let n = seen.entry(base.clone()).or_default();
            let anchor = if *n == 0 {
                base.clone()
            } else {
                format!("{base}-{n}")
            };
            *n += 1;
            anchors.entry(anchor).or_insert_with(|| id.clone());
        }
    });
    let fix = |spans: &mut Vec<tmo_core::model::Span>| {
        for span in spans {
            span.marks.retain_mut(|m| match m {
                tmo_core::model::Mark::Link { link } => match link.strip_prefix('#') {
                    None => !link.trim().is_empty(),
                    Some(t) if ids.contains(t) => true,
                    Some(t) => {
                        let decoded = percent_decode(t);
                        match anchors
                            .get(&decoded)
                            .or_else(|| anchors.get(&slug(&decoded)))
                        {
                            Some(id) => {
                                *link = format!("#{id}");
                                true
                            }
                            None => false,
                        }
                    }
                },
                _ => true,
            });
        }
    };
    fn walk(blocks: &mut [Block], fix: &dyn Fn(&mut Vec<tmo_core::model::Span>)) {
        for b in blocks {
            match b {
                Block::Heading { content, .. } | Block::Paragraph { content, .. } => fix(content),
                Block::Image { caption, .. } => fix(caption),
                Block::List { items, .. } => items.iter_mut().for_each(|i| walk(i, fix)),
                Block::Quote { blocks, .. } | Block::Footnote { blocks, .. } => walk(blocks, fix),
                Block::Table { rows, .. } => rows
                    .iter_mut()
                    .flatten()
                    .for_each(|c| walk(&mut c.blocks, fix)),
                Block::PageBreak { page: Some(p), .. } => {
                    walk(&mut p.header, fix);
                    walk(&mut p.footer, fix);
                }
                _ => {}
            }
        }
    }
    walk(&mut content.blocks, &fix);
    if let Some(p) = &mut content.page {
        walk(&mut p.header, &fix);
        walk(&mut p.footer, &fix);
    }
}

/// Calls `f` for every span of `blocks`, nested blocks included.
pub(crate) fn for_each_span(blocks: &mut [Block], f: &mut dyn FnMut(&mut tmo_core::model::Span)) {
    for b in blocks {
        match b {
            Block::Heading { content, .. } | Block::Paragraph { content, .. } => {
                content.iter_mut().for_each(&mut *f)
            }
            Block::Image { caption, .. } => caption.iter_mut().for_each(&mut *f),
            Block::List { items, .. } => items.iter_mut().for_each(|i| for_each_span(i, f)),
            Block::Quote { blocks, .. } | Block::Footnote { blocks, .. } => {
                for_each_span(blocks, f)
            }
            Block::Table { rows, .. } => rows
                .iter_mut()
                .flatten()
                .for_each(|c| for_each_span(&mut c.blocks, f)),
            _ => {}
        }
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Wraps content in a reflow document: manifest plus metadata.
pub(crate) fn document(content: Content, opts: &DocOptions, d: Defaults) -> tmo_core::Document {
    let mut content = content;
    resolve_links(&mut content);
    let dir = opts
        .dir
        .or(d.dir)
        .unwrap_or_else(|| first_strong_direction(&content));
    let source_lang = match dir {
        Direction::Rtl => d.lang_rtl,
        Direction::Ltr => d.lang_ltr,
    };
    let lang = opts
        .lang
        .clone()
        .or(source_lang)
        .unwrap_or_else(|| if dir == Direction::Rtl { "ar" } else { "en" }.to_string());
    let nonblank = |t: &Option<String>| t.clone().filter(|t| !t.trim().is_empty());
    let title = nonblank(&opts.title)
        .or_else(|| nonblank(&d.meta.title))
        .or_else(|| {
            content.blocks.iter().find_map(|b| match b {
                Block::Heading { .. } => b.own_text(),
                _ => None,
            })
        });
    let authors = if opts.authors.is_empty() {
        d.meta.authors.clone()
    } else {
        opts.authors.clone()
    };
    let mut doc = tmo_core::Document::new(Manifest::new(lang, dir), content);
    doc.meta = Some(Metadata {
        title,
        authors,
        ..d.meta
    });
    doc
}
