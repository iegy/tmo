// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! TMO content to Markdown: the inverse of `markdown::to_content` for
//! everything Markdown can say.

use std::collections::BTreeMap;

use crate::style_html::{block_css, Look};
use tmo_core::model::{Block, Content, Mark, SimpleMark, Span};

/// How an image is referred to: `IMAG` id → file name.
type Names<'a> = &'a dyn Fn(u32) -> String;

/// Writes a content tree as Markdown that `markdown::to_content` reads back
/// to the same blocks. What Markdown cannot say is simplified:
/// page breaks are dropped, and
/// table cells keep their text on one line.
///
/// ```
/// let content = tmo_convert::markdown::to_content("# عنوان\n\nفقرة **مهمة**.");
/// let md = tmo_convert::markdown::from_content(&content);
/// assert_eq!(md, "# عنوان\n\nفقرة **مهمة**.\n");
/// ```
pub fn from_content(content: &Content) -> String {
    write(content, &|n| format!("image-{n}"))
}

/// Writes a content tree as Markdown, the inverse of
/// [`crate::markdown::to_tree`]: image `n` is written as `sources[n - 1]`
/// (`image-n` when there is no such source).
pub fn from_tree(content: &Content, sources: &[String]) -> String {
    write(content, &|n| {
        n.checked_sub(1)
            .and_then(|i| sources.get(i as usize))
            .cloned()
            .unwrap_or_else(|| format!("image-{n}"))
    })
}

/// Writes a document's content as Markdown, and its images as files named
/// the way the Markdown refers to them (`image-1.png`, ...). Each image
/// comes with the width of the first block showing it, if it has one.
pub fn from_document(doc: &tmo_core::Document) -> (String, BTreeMap<String, crate::Image>) {
    let name = |n: u32| {
        let ext = doc
            .images
            .get(&n)
            .and_then(|d| tmo_core::image::image_info(d))
            .map_or("bin", |i| i.format.extension());
        format!("image-{n}.{ext}")
    };
    let mut files = BTreeMap::new();
    doc.content.for_each_block(|b| {
        if let Block::Image { image, width, .. } = b {
            if let Some(data) = doc.images.get(image) {
                files.entry(name(*image)).or_insert_with(|| crate::Image {
                    data: data.clone(),
                    width: *width,
                });
            }
        }
    });
    (write(&doc.content, &name), files)
}

fn write(content: &Content, names: Names) -> String {
    let mut out = blocks(&content.blocks, names);
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn blocks(list: &[Block], names: Names) -> String {
    let mut parts: Vec<String> = Vec::new();
    for b in list {
        let s = block(b, names);
        if s.is_empty() {
            continue;
        }
        parts.push(s);
    }
    parts.join("\n\n")
}

fn block(b: &Block, names: Names) -> String {
    let text = plain_block(b, names);
    // Alignment, colour and the like go in a `<div>` around the block.
    if let Block::Paragraph { style, .. } | Block::Heading { style, .. } = b {
        let css = block_css(style);
        if !css.is_empty() && !text.is_empty() {
            return format!("<div style=\"{css}\">\n\n{text}\n\n</div>");
        }
    }
    text
}

fn plain_block(b: &Block, names: Names) -> String {
    match b {
        Block::Heading { level, content, .. } => {
            let text = inline(content).replace('\n', " ");
            format!(
                "{} {}",
                "#".repeat((*level).clamp(1, 6) as usize),
                text.trim()
            )
        }
        Block::Paragraph { content, .. } => paragraph(content),
        Block::List { ordered, items, .. } => list(*ordered, items, names),
        Block::Table { rows, .. } => table(rows),
        Block::Image { alt, image, .. } => {
            if *image == 0 {
                format!("![{}]()", escape(alt))
            } else {
                let src = names(*image).replace(['<', '>'], "");
                format!("![{}](<{src}>)", escape(alt))
            }
        }
        Block::Code { text, lang, .. } => {
            let mut fence = "```".to_string();
            while text.contains(&fence) {
                fence.push('`');
            }
            format!("{fence}{}\n{text}\n{fence}", lang.as_deref().unwrap_or(""))
        }
        Block::Quote { blocks: inner, .. } => blocks(inner, names)
            .lines()
            .map(|l| {
                if l.is_empty() {
                    ">".to_string()
                } else {
                    format!("> {l}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Toc { .. } => "[TOC]".to_string(),
        // A form field is a ```form block of JSON.
        Block::Field { .. } => {
            let mut v = serde_json::to_value(b).unwrap_or_default();
            if let Some(o) = v.as_object_mut() {
                o.remove("type");
                o.remove("id");
                o.remove("style");
            }
            format!("```form\n{v}\n```")
        }
        Block::Math { text, .. } => format!("$$\n{text}\n$$"),
        // Markdown has no drawings: keep the description.
        Block::Drawing { alt, .. } => format!("*[{}]*", escape(alt)),
        Block::Footnote {
            id, blocks: inner, ..
        } => {
            let body = blocks(inner, names);
            let mut out = format!("[^{}]:", note_label(id));
            for (n, l) in body.lines().enumerate() {
                if n == 0 {
                    out.push(' ');
                } else {
                    out.push_str(if l.is_empty() { "\n" } else { "\n    " });
                }
                out.push_str(l);
            }
            out
        }
        Block::PageBreak { .. } => String::new(),
    }
}

/// A footnote id as a Markdown label: no spaces or brackets.
fn note_label(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_whitespace() || matches!(c, '[' | ']' | '^') {
                '-'
            } else {
                c
            }
        })
        .collect()
}

fn paragraph(content: &[Span]) -> String {
    let text = inline(content);
    let lines: Vec<String> = text
        .split('\n')
        .map(|l| guard_line_start(l.trim()))
        .filter(|l| !l.is_empty())
        .collect();
    // A backslash at the end of a line is a hard break.
    lines.join("\\\n")
}

fn list(ordered: bool, items: &[Vec<Block>], names: Names) -> String {
    let mut out = Vec::new();
    for (n, item) in items.iter().enumerate() {
        let marker = if ordered {
            format!("{}. ", n + 1)
        } else {
            "- ".to_string()
        };
        let pad = " ".repeat(marker.len());
        // Nested lists follow their paragraph directly, keeping the list
        // tight; other blocks in an item are separated by a blank line.
        let mut body = String::new();
        for b in item {
            let s = block(b, names);
            if s.is_empty() {
                continue;
            }
            if !body.is_empty() {
                body.push_str(if matches!(b, Block::List { .. }) {
                    "\n"
                } else {
                    "\n\n"
                });
            }
            body.push_str(&s);
        }
        let mut lines = body.lines();
        let first = lines.next().unwrap_or("");
        let mut entry = format!("{marker}{first}");
        for l in lines {
            entry.push('\n');
            if !l.is_empty() {
                entry.push_str(&pad);
                entry.push_str(l);
            }
        }
        out.push(entry.trim_end().to_string());
    }
    out.join("\n")
}

/// Markdown has no merged cells: a cell that spans columns or rows is
/// written in its first position, and the others are left empty.
fn table(rows: &[Vec<tmo_core::model::Cell>]) -> String {
    let mut grid: Vec<Vec<Option<String>>> = vec![Vec::new(); rows.len()];
    for (r, row) in rows.iter().enumerate() {
        let mut c = 0;
        for cell in row {
            while grid[r].get(c).is_some_and(Option::is_some) {
                c += 1;
            }
            let cols = (cell.colspan.max(1) as usize).min(64);
            let down = (cell.rowspan.max(1) as usize).min(rows.len() - r);
            for (i, line) in grid[r..r + down].iter_mut().enumerate() {
                if line.len() < c + cols {
                    line.resize(c + cols, None);
                }
                for (j, slot) in line[c..c + cols].iter_mut().enumerate() {
                    *slot = Some(if i == 0 && j == 0 {
                        self::cell(&cell.blocks)
                    } else {
                        String::new()
                    });
                }
            }
            c += cols;
        }
    }
    let cols = grid.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let line = |cells: &[Option<String>]| {
        let mut texts: Vec<String> = cells
            .iter()
            .map(|c| c.clone().unwrap_or_default())
            .collect();
        texts.resize(cols, String::new());
        format!("| {} |", texts.join(" | "))
    };
    let mut lines = Vec::new();
    lines.push(line(grid.first().map_or(&[][..], |r| r)));
    lines.push(format!("|{}", " --- |".repeat(cols)));
    for r in grid.iter().skip(1) {
        lines.push(line(r));
    }
    lines.join("\n")
}

/// A table cell on one line: its paragraphs' text joined by spaces.
fn cell(content: &[Block]) -> String {
    let mut parts = Vec::new();
    collect_inline(content, &mut parts);
    parts.join(" ").replace('|', "\\|")
}

fn collect_inline(list: &[Block], out: &mut Vec<String>) {
    for b in list {
        match b {
            Block::Heading { content, .. } | Block::Paragraph { content, .. } => {
                let t = inline(content).replace('\n', " ");
                let t = t.trim();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
            }
            Block::Code { text, .. } | Block::Math { text, .. } => {
                out.push(format!("`{}`", text.replace('\n', " ")))
            }
            Block::Image { alt, .. } | Block::Drawing { alt, .. } => out.push(escape(alt)),
            Block::List { items, .. } => items.iter().for_each(|i| collect_inline(i, out)),
            Block::Quote { blocks, .. } => collect_inline(blocks, out),
            Block::Table { rows, .. } => rows
                .iter()
                .flatten()
                .for_each(|c| collect_inline(&c.blocks, out)),
            Block::Field { label, .. } => out.push(escape(label)),
            Block::Toc { .. } | Block::PageBreak { .. } | Block::Footnote { .. } => {}
        }
    }
}

/// The marks Markdown can write, outermost first.
#[derive(Clone, Copy)]
enum Layer {
    Link,
    /// Colour, highlight, size and underline: a `<span>`/`<u>` pair.
    Look,
    Bold,
    Italic,
    Strike,
    Code,
}

const LAYERS: [Layer; 6] = [
    Layer::Link,
    Layer::Look,
    Layer::Bold,
    Layer::Italic,
    Layer::Strike,
    Layer::Code,
];

fn has(span: &Span, m: SimpleMark) -> bool {
    span.marks.contains(&Mark::Simple(m))
}

fn link_of(span: &Span) -> Option<&str> {
    span.marks.iter().find_map(|m| match m {
        Mark::Link { link } => Some(link.as_str()),
        _ => None,
    })
}

/// The key that groups neighbouring spans under one delimiter pair.
fn key(span: &Span, layer: Layer) -> Option<String> {
    let on = |m| has(span, m).then(String::new);
    match layer {
        Layer::Link => link_of(span).map(str::to_string),
        Layer::Look => {
            let look = Look::of(&span.marks);
            (!look.is_plain()).then(|| format!("{look:?}"))
        }
        Layer::Bold => on(SimpleMark::Bold),
        Layer::Italic => on(SimpleMark::Italic),
        Layer::Strike => on(SimpleMark::Strike),
        Layer::Code => on(SimpleMark::Code),
    }
}

fn inline(spans: &[Span]) -> String {
    render(spans, 0)
}

/// Renders spans, opening one mark per level so that neighbouring spans
/// share delimiters: `**a *b***` rather than `**a****b**`.
fn render(spans: &[Span], level: usize) -> String {
    let Some(&layer) = LAYERS.get(level) else {
        return spans
            .iter()
            .map(|s| {
                match s.marks.iter().find_map(|m| match m {
                    Mark::Note { note } => Some(note),
                    _ => None,
                }) {
                    Some(note) => format!("[^{}]", note_label(note)),
                    None => escape(&s.text),
                }
            })
            .collect();
    };
    let mut out = String::new();
    let mut i = 0;
    while i < spans.len() {
        let k = key(&spans[i], layer);
        let mut j = i + 1;
        while j < spans.len() && key(&spans[j], layer) == k {
            j += 1;
        }
        let run = &spans[i..j];
        out.push_str(&match k {
            None => render(run, level + 1),
            Some(url) => wrap(run, layer, &url),
        });
        i = j;
    }
    out
}

fn wrap(run: &[Span], layer: Layer, url: &str) -> String {
    if let Layer::Code = layer {
        let text: String = run.iter().map(|s| s.text.as_str()).collect();
        return code_span(&text);
    }
    let inner = render(run, LAYERS.len().min(layer as usize + 1));
    // Delimiters must touch the text: keep surrounding spaces outside.
    let body = inner.trim();
    if body.is_empty() {
        return inner;
    }
    let lead = &inner[..inner.len() - inner.trim_start().len()];
    let trail = &inner[inner.trim_end().len()..];
    let wrapped = match layer {
        Layer::Look => {
            let (open, close) = Look::of(&run[0].marks).tags();
            format!("{open}{body}{close}")
        }
        Layer::Link => format!("[{body}](<{}>)", url.replace(['<', '>'], "")),
        Layer::Bold => format!("**{body}**"),
        Layer::Italic => format!("*{body}*"),
        Layer::Strike => format!("~~{body}~~"),
        Layer::Code => unreachable!(),
    };
    format!("{lead}{wrapped}{trail}")
}

fn code_span(text: &str) -> String {
    let mut ticks = "`".to_string();
    while text.contains(&ticks) {
        ticks.push('`');
    }
    let pad = if text.starts_with('`') || text.ends_with('`') || text.starts_with(' ') {
        " "
    } else {
        ""
    };
    format!("{ticks}{pad}{text}{pad}{ticks}")
}

/// Backslash-escapes the characters that could start Markdown syntax.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let entity = c == '&'
            && chars
                .peek()
                .is_some_and(|n| n.is_alphanumeric() || *n == '#');
        if entity
            || matches!(
                c,
                '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '~' | '|' | '$'
            )
        {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Escapes what would make a line a heading, list item, quote or rule.
fn guard_line_start(line: &str) -> String {
    let first = line.chars().next();
    let block_char = matches!(first, Some('#' | '-' | '+' | '=' | '>'));
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let numbered = digits > 0 && matches!(line[digits..].chars().next(), Some('.' | ')'));
    if block_char {
        format!("\\{line}")
    } else if numbered {
        format!("{}\\{}", &line[..digits], &line[digits..])
    } else {
        line.to_string()
    }
}
