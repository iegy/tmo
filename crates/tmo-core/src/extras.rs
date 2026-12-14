// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Attachments (`atch` and `file` chunks, spec §4.7) and annotations
//! (`anno` chunk, spec §4.8). Both are ancillary: a reader that does not
//! know them still shows the document, and adding them in a new revision
//! leaves the content, and any signature over it, as it was.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::{is_valid_color, Block, Content, FieldKind};

/// The value of a form field (spec §4.9).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FormValue {
    /// The value of a checkbox.
    Bool(bool),
    /// The text of a text field, or the chosen option.
    Text(String),
}

/// The `form` chunk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct FormValues {
    pub values: BTreeMap<String, FormValue>,
}

/// The longest text a form field takes when it sets no `max_length`.
pub const MAX_FIELD_TEXT: usize = 100_000;

pub(crate) fn validate_form(values: &BTreeMap<String, FormValue>, content: &Content) -> Result<()> {
    let mut fields: HashMap<&str, &Block> = HashMap::new();
    let mut problem = None;
    content.for_each_block(|b| {
        if let Block::Field { name, .. } = b {
            if fields.insert(name.as_str(), b).is_some() {
                problem.get_or_insert(format!("two fields are named `{name}`"));
            }
        }
    });
    if let Some(p) = problem {
        return invalid(p);
    }
    for (name, value) in values {
        let Some(Block::Field {
            field,
            options,
            max_length,
            ..
        }) = fields.get(name.as_str())
        else {
            return invalid(format!("a value for `{name}`, which is not a field"));
        };
        let ok = match (field, value) {
            (FieldKind::Checkbox, FormValue::Bool(_)) => true,
            (FieldKind::Choice, FormValue::Text(t)) => t.is_empty() || options.contains(t),
            (FieldKind::Text, FormValue::Text(t)) => {
                !t.contains(['\n', '\r'])
                    && t.chars().count() <= max_length.map_or(MAX_FIELD_TEXT, |m| m as usize)
            }
            (FieldKind::Multiline, FormValue::Text(t)) => {
                t.chars().count() <= max_length.map_or(MAX_FIELD_TEXT, |m| m as usize)
            }
            _ => false,
        };
        if !ok {
            return invalid(format!("the value of `{name}` does not fit the field"));
        }
    }
    Ok(())
}

fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::InvalidDocument(msg.into()))
}

/// Longest attachment or annotation text field, in characters.
pub const MAX_NAME: usize = 255;
pub const MAX_NOTE: usize = 100_000;

/// A file carried inside the document. Readers offer it for saving only:
/// they never open or run it by themselves (spec §5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    /// File name, without any folder.
    pub name: String,
    /// Media type, such as `application/pdf`.
    pub mime: String,
    pub description: Option<String>,
    pub data: Vec<u8>,
}

impl Attachment {
    pub fn new(name: impl Into<String>, data: Vec<u8>) -> Self {
        let name = name.into();
        let mime = mime_for(&name).to_string();
        Attachment {
            name,
            mime,
            description: None,
            data,
        }
    }
}

/// A media type guessed from a file name's extension.
pub fn mime_for(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "tmo" => "application/vnd.tmo",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "md" => "text/markdown",
        "json" => "application/json",
        "xml" => "application/xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// The `atch` chunk: what each `file` chunk is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct AttachmentList {
    pub files: Vec<AttachmentEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct AttachmentEntry {
    pub id: u32,
    pub name: String,
    pub mime: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Whether a file name is safe to offer for saving: no folders, no
/// control characters, not `.` or `..`.
pub fn is_valid_file_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_NAME
        && name != "."
        && name != ".."
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(c, '/' | '\\' | ':' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
}

/// A media type of the form `type/subtype`.
pub fn is_valid_mime(mime: &str) -> bool {
    let ok = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b))
    };
    mime.len() <= 127 && mime.split_once('/').is_some_and(|(a, b)| ok(a) && ok(b))
}

pub(crate) fn validate_attachments(files: &BTreeMap<u32, Attachment>) -> Result<()> {
    let mut names = HashSet::new();
    for (&id, a) in files {
        if id == 0 {
            return invalid("attachment ids start at 1");
        }
        if !is_valid_file_name(&a.name) {
            return invalid(format!("attachment {id} has an unsafe file name"));
        }
        if !names.insert(a.name.to_lowercase()) {
            return invalid(format!("two attachments are named `{}`", a.name));
        }
        if !is_valid_mime(&a.mime) {
            return invalid(format!("attachment {id} has a bad media type"));
        }
        if a.description
            .as_ref()
            .is_some_and(|d| d.chars().count() > MAX_NOTE)
        {
            return invalid(format!(
                "attachment {id} has a description that is too long"
            ));
        }
    }
    Ok(())
}

/// What an annotation does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationKind {
    /// A comment on a block or a piece of its text.
    #[default]
    Note,
    Highlight,
    Underline,
    Strike,
}

/// A comment or mark a reader added on top of the content.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: String,
    #[serde(default)]
    pub kind: AnnotationKind,
    /// The block it is on.
    pub block: String,
    /// Characters `[start, end)` of the block's text; the whole block when
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[u32; 2]>,
    /// The comment.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// ISO 8601 date and time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The annotation this one answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
}

/// The `anno` chunk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct AnnotationList {
    pub annotations: Vec<Annotation>,
}

pub(crate) fn validate_annotations(list: &[Annotation], content: &Content) -> Result<()> {
    let mut lens: HashMap<&str, Option<usize>> = HashMap::new();
    content.for_each_block(|b| {
        lens.insert(b.id(), b.own_text().map(|t| t.chars().count()));
    });
    let ids: HashSet<&str> = list.iter().map(|a| a.id.as_str()).collect();
    if ids.len() != list.len() {
        return invalid("two annotations have the same id");
    }
    for a in list {
        if a.id.is_empty() {
            return invalid("an annotation has an empty id");
        }
        let Some(len) = lens.get(a.block.as_str()) else {
            return invalid(format!(
                "annotation `{}` is on block `{}`, which does not exist",
                a.id, a.block
            ));
        };
        if let Some([start, end]) = a.range {
            if start >= end || len.is_none_or(|l| end as usize > l) {
                return invalid(format!("annotation `{}` has a bad range", a.id));
            }
        }
        if a.color.as_deref().is_some_and(|c| !is_valid_color(c)) {
            return invalid(format!("annotation `{}` has a bad color", a.id));
        }
        if a.text.chars().count() > MAX_NOTE
            || a.author
                .as_ref()
                .is_some_and(|s| s.chars().count() > MAX_NAME)
        {
            return invalid(format!("annotation `{}` is too long", a.id));
        }
        if let Some(r) = &a.reply_to {
            if r == &a.id || !ids.contains(r.as_str()) {
                return invalid(format!("annotation `{}` answers a missing one", a.id));
            }
        }
    }
    Ok(())
}

/// A box on a page around a piece of text, in tu from the top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextBox {
    /// From 0.
    pub page: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Where characters `[start, end)` of a block's text are drawn (the whole
/// block's text when `range` is `None`): one box per glyph run they touch,
/// in page order. Glyph widths are taken from the next glyph's position;
/// a run's last glyph is taken to be half an em wide.
pub fn text_boxes(
    layout: &crate::model::Layout,
    block: &str,
    range: Option<[u32; 2]>,
) -> Vec<TextBox> {
    use crate::model::Item;
    let mut out = Vec::new();
    for (page, p) in layout.pages.iter().enumerate() {
        for item in &p.items {
            let Item::Glyphs(g) = item else { continue };
            if g.block.as_deref() != Some(block) || g.glyphs.is_empty() {
                continue;
            }
            // The character each glyph stands for.
            let mut chars = vec![None; g.glyphs.len()];
            let mut clusters = g.clusters.clone();
            clusters.sort_unstable();
            for (k, &(gi, ci)) in clusters.iter().enumerate() {
                let next = clusters.get(k + 1).map_or(g.glyphs.len(), |c| c.0 as usize);
                for c in chars.iter_mut().take(next).skip(gi as usize) {
                    *c = Some(ci);
                }
            }
            let inside = |c: Option<u32>| match (c, range) {
                (Some(c), Some([s, e])) => c >= s && c < e,
                (Some(_), None) => true,
                (None, _) => false,
            };
            let (mut x0, mut x1) = (i32::MAX, i32::MIN);
            for (i, &(_, gx, _)) in g.glyphs.iter().enumerate() {
                if !inside(chars[i]) {
                    continue;
                }
                let right = g
                    .glyphs
                    .get(i + 1)
                    .map(|n| n.1)
                    .filter(|&n| n > gx)
                    .unwrap_or(gx + g.size / 2);
                x0 = x0.min(gx);
                x1 = x1.max(right);
            }
            if x0 < x1 {
                out.push(TextBox {
                    page,
                    x: g.x + x0,
                    y: g.y - g.size * 9 / 10,
                    w: x1 - x0,
                    h: g.size * 12 / 10,
                });
            }
        }
    }
    out
}
