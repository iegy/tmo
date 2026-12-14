// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! # tmo-wasm
//!
//! The library behind the web viewer, the JavaScript package and the
//! Python package. Opening a file checks every chunk's checksum and
//! validates the document before anything is shown, verifies its
//! signatures, and decrypts it when given the password. The API passes plain
//! strings and numbers; structured results are JSON.
//!
//! [`Opened`], [`Typesetter`] and the `*_import` functions are the native
//! API, with errors as readable strings; the `wasm_bindgen` types wrap
//! them for JavaScript.

use serde::Serialize;
use tmo_core::model::{Direction, Profile};
use tmo_core::{Document, TmoFile};
use tmo_render::TextLine;
use wasm_bindgen::prelude::*;

/// Errors of the native API, as a readable message.
pub type Error = String;

fn fail(e: impl std::fmt::Display) -> Error {
    e.to_string()
}

fn js(e: Error) -> JsError {
    JsError::new(&e)
}

/// An opened, verified TMO document (the native API).
pub struct Opened {
    doc: Document,
    layers: Vec<Vec<TextLine>>,
    info: String,
    /// The file as opened, attached to exported PDFs.
    bytes: Vec<u8>,
}

#[derive(Serialize)]
struct ChunkInfo {
    #[serde(rename = "type")]
    ty: String,
    id: u32,
    encoding: &'static str,
    stored: u64,
    raw: u64,
    critical: bool,
}

#[derive(Serialize)]
struct Info<'a> {
    title: Option<&'a str>,
    authors: &'a [String],
    subject: Option<&'a str>,
    created: Option<&'a str>,
    modified: Option<&'a str>,
    keywords: &'a [String],
    lang: &'a str,
    rtl: bool,
    fixed: bool,
    generator: Option<&'a str>,
    format_version: String,
    file_size: usize,
    revisions: usize,
    pages: usize,
    fonts: usize,
    chunks: Vec<ChunkInfo>,
    /// Every chunk's CRC-32 matched and the document passed validation.
    verified: bool,
    /// The file is password-encrypted (and was opened with the password).
    encrypted: bool,
    /// Every signature the file has held, checked against its bytes.
    signatures: Vec<tmo_sign::SignatureReport>,
}

/// Whether the file is password-encrypted, so the viewer can ask for the
/// password before opening it. False for anything that does not parse.
#[wasm_bindgen(js_name = isEncrypted)]
pub fn is_encrypted(bytes: &[u8]) -> bool {
    TmoFile::parse(bytes.to_vec()).is_ok_and(|f| tmo_sign::is_encrypted(&f))
}

impl Opened {
    /// Parses, verifies and validates a `.tmo` file, decrypting it with
    /// `password` if it is locked.
    pub fn open(bytes: Vec<u8>, password: Option<&str>) -> Result<Opened, Error> {
        let file_size = bytes.len();
        let file = TmoFile::parse(bytes).map_err(fail)?;
        file.verify_all().map_err(fail)?;
        // Signatures are checked on the file as received, before decryption.
        let signatures = tmo_sign::verify(&file).map_err(fail)?;
        let encrypted = tmo_sign::is_encrypted(&file);
        let doc = if encrypted {
            let password = password.ok_or("the document is encrypted")?;
            let plain = tmo_sign::decrypt(&file, password).map_err(fail)?;
            Document::from_file(&TmoFile::parse(plain).map_err(fail)?).map_err(fail)?
        } else {
            Document::from_file(&file).map_err(fail)?
        };
        doc.validate().map_err(fail)?;
        let layers = if doc.layout.is_some() {
            tmo_render::text_layers(&doc).map_err(fail)?
        } else {
            Vec::new()
        };
        let (major, minor) = file.version();
        let meta = doc.meta.as_ref();
        let info = Info {
            title: meta.and_then(|m| m.title.as_deref()),
            authors: meta.map_or(&[], |m| m.authors.as_slice()),
            subject: meta.and_then(|m| m.subject.as_deref()),
            created: meta.and_then(|m| m.created.as_deref()),
            modified: meta.and_then(|m| m.modified.as_deref()),
            keywords: meta.map_or(&[], |m| m.keywords.as_slice()),
            lang: &doc.manifest.lang,
            rtl: doc.manifest.dir == Direction::Rtl,
            fixed: doc.manifest.profile == Profile::Fixed,
            generator: doc.manifest.generator.as_deref(),
            format_version: format!("{major}.{minor}"),
            file_size,
            revisions: file.revisions().map_err(fail)?.len(),
            pages: tmo_render::page_count(&doc),
            fonts: doc.fonts.len(),
            chunks: file
                .entries()
                .iter()
                .map(|e| ChunkInfo {
                    ty: e.ty.as_str().to_owned(),
                    id: e.id,
                    encoding: e.encoding.name(),
                    stored: e.stored_len,
                    raw: e.raw_len,
                    critical: e.ty.is_critical(),
                })
                .collect(),
            verified: true,
            encrypted,
            signatures,
        };
        let info = serde_json::to_string(&info).map_err(fail)?;
        let bytes = file.into_bytes();
        Ok(Opened {
            doc,
            layers,
            info,
            bytes,
        })
    }

    /// The document itself.
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// The file as opened (still encrypted, if it was).
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Number of fixed pages (0 for a reflow-only document).
    pub fn page_count(&self) -> usize {
        tmo_render::page_count(&self.doc)
    }

    /// `[width, height]` of a page in points.
    pub fn page_size(&self, index: usize) -> Result<[f64; 2], Error> {
        let page = self
            .doc
            .layout
            .as_ref()
            .and_then(|l| l.pages.get(index))
            .ok_or_else(|| format!("page {} does not exist", index + 1))?;
        Ok([page.width as f64 / 100.0, page.height as f64 / 100.0])
    }

    /// The page drawn as SVG, from the embedded fonts only.
    pub fn page_svg(&self, index: usize) -> Result<String, Error> {
        tmo_render::page_to_svg(&self.doc, index).map_err(fail)
    }

    /// The page's text lines as JSON (lengths in points).
    pub fn text_layer(&self, index: usize) -> Result<String, Error> {
        #[derive(Serialize)]
        struct Line<'a> {
            block: &'a str,
            text: &'a str,
            start: u32,
            x: f64,
            top: f64,
            width: f64,
            height: f64,
            size: f64,
            rtl: bool,
            /// Per character `[x0, x1]` in points; equal values mean no glyph.
            boxes: Vec<[f64; 2]>,
        }
        let lines = self
            .layers
            .get(index)
            .ok_or_else(|| format!("page {} does not exist", index + 1))?;
        let pt = |v: i32| v as f64 / 100.0;
        let out: Vec<Line> = lines
            .iter()
            .map(|l| Line {
                block: &l.block,
                text: &l.text,
                start: l.start,
                x: pt(l.x),
                top: pt(l.top),
                width: pt(l.width),
                height: pt(l.height),
                size: pt(l.size),
                rtl: l.rtl,
                boxes: l.boxes.iter().map(|&[a, b]| [pt(a), pt(b)]).collect(),
            })
            .collect();
        serde_json::to_string(&out).map_err(fail)
    }

    /// Headings as JSON: `[{block, level, text, page, top}]`, top in points.
    pub fn outline(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct Entry<'a> {
            block: &'a str,
            level: u8,
            text: &'a str,
            page: usize,
            top: f64,
        }
        let entries = tmo_render::outline(&self.doc).map_err(fail)?;
        let out: Vec<Entry> = entries
            .iter()
            .map(|e| Entry {
                block: &e.block,
                level: e.level,
                text: &e.text,
                page: e.page,
                top: e.top as f64 / 100.0,
            })
            .collect();
        serde_json::to_string(&out).map_err(fail)
    }

    /// The bytes of image `id` (an `IMAG` chunk: PNG, JPEG or WebP), for
    /// showing the document's content without its pages.
    pub fn image_data(&self, id: u32) -> Option<Vec<u8>> {
        self.doc.images.get(&id).cloned()
    }

    /// The MIME type of image `id`, when it is a known picture format.
    pub fn image_type(&self, id: u32) -> Option<String> {
        let data = self.doc.images.get(&id)?;
        Some(tmo_core::image::image_info(data)?.format.mime().to_owned())
    }

    /// The whole document as plain text, in logical order.
    pub fn plain_text(&self) -> String {
        self.doc.content.plain_text()
    }

    /// Attached files as JSON: `[{id, name, mime, size, description}]`.
    /// Readers only offer them for saving; nothing is opened or run.
    pub fn attachments(&self) -> Result<String, Error> {
        let list: Vec<serde_json::Value> = self
            .doc
            .attachments
            .iter()
            .map(|(id, a)| {
                serde_json::json!({
                    "id": id,
                    "name": a.name,
                    "mime": a.mime,
                    "size": a.data.len(),
                    "description": a.description,
                })
            })
            .collect();
        serde_json::to_string(&list).map_err(fail)
    }

    /// The bytes of attached file `id`.
    pub fn attachment_data(&self, id: u32) -> Option<Vec<u8>> {
        self.doc.attachments.get(&id).map(|a| a.data.clone())
    }

    /// Comments and highlights readers added, as JSON (spec §4.8).
    pub fn annotations(&self) -> Result<String, Error> {
        serde_json::to_string(&self.doc.annotations).map_err(fail)
    }

    /// The semantic content tree as JSON (the `CONT` chunk).
    pub fn content_json(&self) -> Result<String, Error> {
        serde_json::to_string(&self.doc.content).map_err(fail)
    }

    /// The form's fields as JSON, with where each box is:
    /// `[{name, kind, label, options, required, max_length, value,
    /// boxes: [{page, x, y, w, h}]}]`, boxes in points.
    pub fn fields(&self) -> Result<String, Error> {
        use tmo_core::model::{Block, Item};
        let mut boxes: std::collections::HashMap<&str, Vec<serde_json::Value>> = Default::default();
        if let Some(layout) = &self.doc.layout {
            for (p, page) in layout.pages.iter().enumerate() {
                for item in &page.items {
                    if let Item::Field(f) = item {
                        boxes
                            .entry(f.block.as_str())
                            .or_default()
                            .push(serde_json::json!({
                                "page": p,
                                "x": f.x as f64 / 100.0,
                                "y": f.y as f64 / 100.0,
                                "w": f.w as f64 / 100.0,
                                "h": f.h as f64 / 100.0,
                            }));
                    }
                }
            }
        }
        let list: Vec<serde_json::Value> = self
            .doc
            .fields()
            .into_iter()
            .filter_map(|b| {
                let Block::Field {
                    id,
                    name,
                    field,
                    label,
                    options,
                    required,
                    max_length,
                    ..
                } = b
                else {
                    return None;
                };
                Some(serde_json::json!({
                    "name": name,
                    "kind": field,
                    "label": label,
                    "options": options,
                    "required": required,
                    "max_length": max_length,
                    "value": self.doc.form.get(name),
                    "boxes": boxes.get(id.as_str()).cloned().unwrap_or_default(),
                }))
            })
            .collect();
        serde_json::to_string(&list).map_err(fail)
    }

    /// The file with the answers filled in as a new revision, so signatures
    /// over earlier revisions stay valid. `answers` is JSON,
    /// `{name: "text" | true | false}`; an empty text clears a field.
    pub fn fill(&self, answers: &str) -> Result<Vec<u8>, Error> {
        let answers: std::collections::BTreeMap<String, tmo_core::FormValue> =
            serde_json::from_str(answers).map_err(fail)?;
        let mut doc = self.doc.clone();
        for (name, value) in answers {
            let raw = match value {
                tmo_core::FormValue::Bool(b) => b.to_string(),
                tmo_core::FormValue::Text(t) => t,
            };
            doc.set_field(&name, &raw).map_err(fail)?;
        }
        doc.write_extras(self.bytes.clone()).map_err(fail)
    }

    /// The document as a tagged PDF with the same look, the real text, and
    /// the original `.tmo` attached under `name`.
    pub fn to_pdf(&self, name: &str) -> Result<Vec<u8>, Error> {
        let opts = tmo_pdf::PdfOptions {
            attach: Some((name, &self.bytes)),
            actual_text: false,
            fields: None,
        };
        tmo_pdf::to_pdf(&self.doc, &opts).map_err(fail)
    }

    /// Like [`Opened::to_pdf`], with the form's answers shaped with `font`
    /// (and the built-in symbols) and drawn into their fields, so every
    /// PDF reader shows them, Arabic included.
    #[cfg(feature = "create")]
    pub fn to_pdf_with_answers(&self, name: &str, font: Vec<u8>) -> Result<Vec<u8>, Error> {
        let fonts = tmo_text::FontStack::new(vec![
            tmo_text::Font::from_bytes(font, 0).map_err(fail)?,
            tmo_text::Font::from_bytes(
                include_bytes!("../../../fonts/DejaVuSansSymbols-subset.ttf").to_vec(),
                0,
            )
            .map_err(fail)?,
        ])
        .map_err(fail)?;
        let answers = tmo_layout::shape_answers(&self.doc, &fonts);
        let looks = tmo_pdf::FieldLooks {
            fonts: answers.fonts,
            runs: answers.runs,
        };
        let opts = tmo_pdf::PdfOptions {
            attach: Some((name, &self.bytes)),
            actual_text: false,
            fields: Some(&looks),
        };
        tmo_pdf::to_pdf(&self.doc, &opts).map_err(fail)
    }

    /// Metadata, integrity and structure as JSON.
    pub fn info(&self) -> &str {
        &self.info
    }
}

/// An opened, verified TMO document.
#[wasm_bindgen]
pub struct TmoDocument(Opened);

#[wasm_bindgen]
impl TmoDocument {
    /// Parses, verifies and validates a `.tmo` file.
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: Vec<u8>) -> Result<TmoDocument, JsError> {
        Opened::open(bytes, None).map(TmoDocument).map_err(js)
    }

    /// Opens a password-encrypted `.tmo` file.
    #[wasm_bindgen(js_name = withPassword)]
    pub fn with_password(bytes: Vec<u8>, password: &str) -> Result<TmoDocument, JsError> {
        Opened::open(bytes, Some(password))
            .map(TmoDocument)
            .map_err(js)
    }

    /// Number of fixed pages (0 for a reflow-only document).
    #[wasm_bindgen(js_name = pageCount)]
    pub fn page_count(&self) -> usize {
        self.0.page_count()
    }

    /// `[width, height]` of a page in points.
    #[wasm_bindgen(js_name = pageSize)]
    pub fn page_size(&self, index: usize) -> Result<Vec<f64>, JsError> {
        self.0.page_size(index).map(Vec::from).map_err(js)
    }

    /// The page drawn as SVG, from the embedded fonts only.
    #[wasm_bindgen(js_name = pageSvg)]
    pub fn page_svg(&self, index: usize) -> Result<String, JsError> {
        self.0.page_svg(index).map_err(js)
    }

    /// The page's text lines as JSON (lengths in points).
    #[wasm_bindgen(js_name = textLayer)]
    pub fn text_layer(&self, index: usize) -> Result<String, JsError> {
        self.0.text_layer(index).map_err(js)
    }

    /// Headings as JSON: `[{block, level, text, page, top}]`, top in points.
    pub fn outline(&self) -> Result<String, JsError> {
        self.0.outline().map_err(js)
    }

    /// The bytes of image `id` (PNG, JPEG or WebP).
    #[wasm_bindgen(js_name = imageData)]
    pub fn image_data(&self, id: u32) -> Option<Vec<u8>> {
        self.0.image_data(id)
    }

    /// The MIME type of image `id`, when it is a known picture format.
    #[wasm_bindgen(js_name = imageType)]
    pub fn image_type(&self, id: u32) -> Option<String> {
        self.0.image_type(id)
    }

    /// The whole document as plain text, in logical order.
    #[wasm_bindgen(js_name = plainText)]
    pub fn plain_text(&self) -> String {
        self.0.plain_text()
    }

    /// Attached files as JSON: `[{id, name, mime, size, description}]`.
    pub fn attachments(&self) -> Result<String, JsError> {
        self.0.attachments().map_err(js)
    }

    /// The bytes of attached file `id`.
    #[wasm_bindgen(js_name = attachmentData)]
    pub fn attachment_data(&self, id: u32) -> Option<Vec<u8>> {
        self.0.attachment_data(id)
    }

    /// Comments and highlights readers added, as JSON.
    pub fn annotations(&self) -> Result<String, JsError> {
        self.0.annotations().map_err(js)
    }

    /// The form's fields as JSON, with where each box is.
    pub fn fields(&self) -> Result<String, JsError> {
        self.0.fields().map_err(js)
    }

    /// The file with the answers (JSON, `{name: value}`) filled in, as a
    /// new revision.
    pub fn fill(&self, answers: &str) -> Result<Vec<u8>, JsError> {
        self.0.fill(answers).map_err(js)
    }

    /// The semantic content tree as JSON (the `CONT` chunk).
    #[wasm_bindgen(js_name = contentJson)]
    pub fn content_json(&self) -> Result<String, JsError> {
        self.0.content_json().map_err(js)
    }

    /// The document as a tagged PDF with the same look, the real text, and
    /// the original `.tmo` attached under `name`.
    #[wasm_bindgen(js_name = toPdf)]
    pub fn to_pdf(&self, name: &str) -> Result<Vec<u8>, JsError> {
        self.0.to_pdf(name).map_err(js)
    }

    /// Like `toPdf`, with the form's answers drawn into their fields with
    /// `font`, so every PDF reader shows them. Only in the create module,
    /// which has the shaper.
    #[cfg(feature = "create")]
    #[wasm_bindgen(js_name = toPdfWithAnswers)]
    pub fn to_pdf_with_answers(&self, name: &str, font: Vec<u8>) -> Result<Vec<u8>, JsError> {
        self.0.to_pdf_with_answers(name, font).map_err(js)
    }

    /// Metadata, integrity and structure as JSON.
    pub fn info(&self) -> String {
        self.0.info().to_owned()
    }
}

/// Typesets Markdown into fixed `.tmo` files (the native API). Keeps its
/// fonts parsed between builds, so live previews stay fast.
#[cfg(feature = "create")]
pub struct Typesetter {
    fonts: tmo_text::FontStack,
    /// Images the Markdown can show, by the name it uses: `![alt](name)`.
    images: std::collections::HashMap<String, tmo_convert::Image>,
}

#[cfg(feature = "create")]
impl Typesetter {
    /// `default_font` is the built-in font (the last fallback); an optional
    /// `user_font` is tried first.
    pub fn new(default_font: Vec<u8>, user_font: Option<Vec<u8>>) -> Result<Typesetter, Error> {
        let mut fonts = Vec::new();
        if let Some(f) = user_font {
            fonts.push(tmo_text::Font::from_bytes(f, 0).map_err(fail)?);
        }
        fonts.push(tmo_text::Font::from_bytes(default_font, 0).map_err(fail)?);
        // Symbols and mathematical operators the default font lacks.
        fonts.push(
            tmo_text::Font::from_bytes(
                include_bytes!("../../../fonts/DejaVuSansSymbols-subset.ttf").to_vec(),
                0,
            )
            .map_err(fail)?,
        );
        Ok(Typesetter {
            fonts: tmo_text::FontStack::new(fonts).map_err(fail)?,
            images: Default::default(),
        })
    }

    /// Makes an image available as `![alt](name)`. `width` is a preferred
    /// width in tu, or 0. Returns false (and keeps nothing) unless the bytes
    /// are a PNG, JPEG or WebP file within the size limits.
    pub fn set_image(&mut self, name: &str, data: Vec<u8>, width: i32) -> bool {
        let ok = tmo_core::image::image_info(&data).is_some_and(|i| i.within_limits());
        if ok {
            let width = (width > 0).then_some(width);
            self.images
                .insert(name.to_owned(), tmo_convert::Image { data, width });
        }
        ok
    }

    pub fn remove_image(&mut self, name: &str) {
        self.images.remove(name);
    }

    /// Builds a `.tmo` file. `paper` is a paper name such as `a4`, `letter`
    /// or `a5-landscape` (A4 when unknown); `dir` is `auto`, `rtl` or
    /// `ltr`; empty `title` means the first heading.
    pub fn build(
        &self,
        markdown: &str,
        paper: &str,
        dir: &str,
        title: &str,
        author: &str,
    ) -> Result<Vec<u8>, Error> {
        use tmo_core::model::Direction;
        let opts = tmo_convert::DocOptions {
            dir: match dir {
                "rtl" => Some(Direction::Rtl),
                "ltr" => Some(Direction::Ltr),
                _ => None,
            },
            lang: None,
            title: Some(title.to_owned()),
            authors: if author.trim().is_empty() {
                Vec::new()
            } else {
                vec![author.trim().to_owned()]
            },
        };
        let doc = tmo_convert::markdown::to_document_with_images(markdown, &opts, |src| {
            self.images.get(src).cloned()
        });
        let layout =
            tmo_layout::LayoutOptions::paper(paper).unwrap_or_else(tmo_layout::LayoutOptions::a4);
        let doc = tmo_layout::typeset(&doc, &self.fonts, &layout).map_err(fail)?;
        doc.to_bytes().map_err(fail)
    }
}

/// Typesets Markdown into fixed `.tmo` files, for the viewer's create page.
#[cfg(feature = "create")]
#[wasm_bindgen]
pub struct TmoBuilder(Typesetter);

#[cfg(feature = "create")]
#[wasm_bindgen]
impl TmoBuilder {
    /// `default_font` is the built-in font (the last fallback); an optional
    /// `user_font` is tried first.
    #[wasm_bindgen(constructor)]
    pub fn new(default_font: Vec<u8>, user_font: Option<Vec<u8>>) -> Result<TmoBuilder, JsError> {
        Typesetter::new(default_font, user_font)
            .map(TmoBuilder)
            .map_err(js)
    }

    /// Makes an image available as `![alt](name)`. `width` is a preferred
    /// width in tu, or 0. Returns false unless the bytes are a PNG, JPEG or
    /// WebP file within the size limits.
    #[wasm_bindgen(js_name = setImage)]
    pub fn set_image(&mut self, name: &str, data: Vec<u8>, width: i32) -> bool {
        self.0.set_image(name, data, width)
    }

    #[wasm_bindgen(js_name = removeImage)]
    pub fn remove_image(&mut self, name: &str) {
        self.0.remove_image(name)
    }

    /// Builds a `.tmo` file; see [`Typesetter::build`].
    pub fn build(
        &self,
        markdown: &str,
        paper: &str,
        dir: &str,
        title: &str,
        author: &str,
    ) -> Result<Vec<u8>, JsError> {
        self.0
            .build(markdown, paper, dir, title, author)
            .map_err(js)
    }
}

/// What the create page's editor needs from an imported document.
#[cfg(feature = "import")]
#[derive(Serialize)]
pub struct EditorImport {
    pub markdown: String,
    pub title: String,
    pub author: String,
    /// `rtl` or `ltr`.
    pub dir: &'static str,
    /// The pictures the Markdown refers to by name.
    pub images: Vec<EditorImage>,
    /// Pictures in formats documents cannot hold (only their alt text
    /// remains).
    pub missing: usize,
    /// Where the content came from: `word`, `html`, `pdf` (rebuilt from
    /// the pages), `tmo` (the original file a PDF exported from TMO
    /// carries) or `tmo-file` (a `.tmo` file opened for editing).
    pub source: &'static str,
    /// PDF pages whose text could not be read.
    pub unreadable: Vec<u32>,
    /// For a `.tmo` file: how many signatures it carried. Editing makes a
    /// new document, so they do not carry over.
    pub signatures: usize,
    /// For a `.tmo` file: whether it was locked with a password.
    pub encrypted: bool,
    /// The first page's width and height in tu, or zeros for a document
    /// without fixed pages, so the editor can pick the same paper.
    pub page: [i32; 2],
    /// What the document has that editing it here does not keep, so the
    /// editor can say so before anything is saved: `answers`,
    /// `attachments`, `notes`, `drawings`, `breaks`, `merged`, `spacing`,
    /// `pagesetup`, `papers`.
    pub lost: Vec<&'static str>,
}

/// What [`EditorImport::lost`] lists for a document.
#[cfg(feature = "import")]
fn lost_in_editing(doc: &tmo_core::Document) -> Vec<&'static str> {
    use tmo_core::model::Block;
    let mut lost = Vec::new();
    if !doc.form.is_empty() {
        lost.push("answers");
    }
    if !doc.attachments.is_empty() {
        lost.push("attachments");
    }
    if !doc.annotations.is_empty() {
        lost.push("notes");
    }
    let (mut drawings, mut breaks, mut merged, mut spacing) = (false, false, false, false);
    doc.content.for_each_block(|b| {
        match b {
            Block::Drawing { .. } => drawings = true,
            Block::PageBreak { .. } => breaks = true,
            Block::Table { rows, .. } => {
                merged |= rows.iter().flatten().any(|c| {
                    c.colspan > 1 || c.rowspan > 1 || c.background.is_some() || c.valign.is_some()
                })
            }
            _ => {}
        }
        if let Some(s) = b.style() {
            spacing |= s.space_before.is_some()
                || s.space_after.is_some()
                || s.indent_start.is_some()
                || s.indent_end.is_some()
                || s.first_line.is_some()
                || s.font.is_some();
        }
    });
    for (on, code) in [
        (drawings, "drawings"),
        (breaks, "breaks"),
        (merged, "merged"),
        (spacing, "spacing"),
    ] {
        if on {
            lost.push(code);
        }
    }
    if doc.content.page.as_ref().is_some_and(|p| {
        !p.header.is_empty()
            || !p.footer.is_empty()
            || p.margins.is_some()
            || p.columns.unwrap_or(1) > 1
            || p.numbers.is_some()
    }) {
        lost.push("pagesetup");
    }
    if let Some(l) = &doc.layout {
        if l.pages
            .windows(2)
            .any(|w| (w[0].width, w[0].height) != (w[1].width, w[1].height))
        {
            lost.push("papers");
        }
    }
    lost
}

/// A picture from an imported document.
#[cfg(feature = "import")]
#[derive(Serialize)]
pub struct EditorImage {
    pub name: String,
    /// The file, base64.
    pub data: String,
    /// Preferred width in tu, or 0.
    pub width: i32,
}

#[cfg(feature = "import")]
fn editor_import(
    doc: &tmo_core::Document,
    source: &'static str,
    unreadable: Vec<u32>,
) -> EditorImport {
    use base64::Engine;
    let mut missing = 0;
    doc.content.for_each_block(|b| {
        if let tmo_core::model::Block::Image { image: 0, .. } = b {
            missing += 1;
        }
    });
    let (markdown, files) = tmo_convert::markdown::from_document(doc);
    let images = files
        .into_iter()
        .map(|(name, img)| EditorImage {
            name,
            data: base64::engine::general_purpose::STANDARD.encode(&img.data),
            width: img.width.unwrap_or(0),
        })
        .collect();
    let meta = doc.meta.clone().unwrap_or_default();
    let page = doc
        .layout
        .as_ref()
        .and_then(|l| l.pages.first())
        .map_or([0, 0], |p| [p.width, p.height]);
    EditorImport {
        markdown,
        title: meta.title.unwrap_or_default(),
        author: meta.authors.join("، "),
        dir: match doc.manifest.dir {
            Direction::Rtl => "rtl",
            Direction::Ltr => "ltr",
        },
        images,
        missing,
        source,
        unreadable,
        signatures: 0,
        encrypted: false,
        page,
        lost: lost_in_editing(doc),
    }
}

/// Reads a `.tmo` file for the editor, decrypting it with the password if
/// it is locked. On failure the error is a short code: `encrypted` (needs
/// a password), `password` (the password is wrong), `damaged` (a chunk
/// fails its checksum) or `invalid`.
#[cfg(feature = "import")]
pub fn tmo_import(bytes: &[u8], password: Option<&str>) -> Result<EditorImport, &'static str> {
    let file = TmoFile::parse(bytes.to_vec()).map_err(|_| "invalid")?;
    file.verify_all().map_err(|_| "damaged")?;
    let signatures = tmo_sign::verify(&file).map_or(0, |s| s.len());
    let encrypted = tmo_sign::is_encrypted(&file);
    let doc = if encrypted {
        let password = password.ok_or("encrypted")?;
        let plain = tmo_sign::decrypt(&file, password).map_err(|_| "password")?;
        let plain = TmoFile::parse(plain).map_err(|_| "invalid")?;
        Document::from_file(&plain).map_err(|_| "invalid")?
    } else {
        Document::from_file(&file).map_err(|_| "invalid")?
    };
    doc.validate().map_err(|_| "invalid")?;
    let mut import = editor_import(&doc, "tmo-file", Vec::new());
    import.signatures = signatures;
    import.encrypted = encrypted;
    Ok(import)
}

/// [`tmo_import`] for JavaScript: a JSON [`EditorImport`].
#[cfg(feature = "import")]
#[wasm_bindgen(js_name = importTmo)]
pub fn import_tmo(bytes: &[u8], password: Option<String>) -> Result<String, JsError> {
    let import = tmo_import(bytes, password.as_deref()).map_err(JsError::new)?;
    serde_json::to_string(&import).map_err(|e| JsError::new(&e.to_string()))
}

/// Reads a Word (.docx) file for the editor. On failure the error is a
/// short code: `legacy` (an old .doc or a password-protected file),
/// `notzip` or `invalid`.
#[cfg(feature = "import")]
pub fn word_import(bytes: &[u8]) -> Result<EditorImport, &'static str> {
    use tmo_convert::docx::{self, DocxError};
    let doc = docx::to_document(bytes, &Default::default()).map_err(|e| match e {
        DocxError::Legacy => "legacy",
        DocxError::NotZip(_) => "notzip",
        _ => "invalid",
    })?;
    Ok(editor_import(&doc, "word", Vec::new()))
}

/// [`word_import`] for JavaScript: a JSON [`EditorImport`].
#[cfg(feature = "import")]
#[wasm_bindgen(js_name = importWord)]
pub fn import_word(bytes: &[u8]) -> Result<String, JsError> {
    let import = word_import(bytes).map_err(JsError::new)?;
    serde_json::to_string(&import).map_err(|e| JsError::new(&e.to_string()))
}

/// Reads a PDF for the editor: the original `.tmo` a PDF exported from TMO
/// carries (unless it is encrypted), else the content rebuilt from the
/// pages. On failure the error is a short code: `encrypted` (needs a
/// password), `empty` (no text or pictures, such as a blank scan),
/// `toolarge` or `invalid`.
///
/// Damaged files can make the PDF reader panic, which aborts a WebAssembly
/// instance: call this from a worker that can be thrown away.
#[cfg(feature = "import")]
pub fn pdf_import(bytes: &[u8]) -> Result<EditorImport, &'static str> {
    use tmo_convert::pdf::{self, PdfError};
    if let Some(original) = pdf::embedded_tmo(bytes) {
        let doc = TmoFile::parse(original).ok().and_then(|file| {
            if tmo_sign::is_encrypted(&file) || file.verify_all().is_err() {
                return None;
            }
            tmo_core::Document::from_file(&file).ok()
        });
        if let Some(doc) = doc {
            return Ok(editor_import(&doc, "tmo", Vec::new()));
        }
    }
    let imported = pdf::import(bytes, &Default::default()).map_err(|e| match e {
        PdfError::Encrypted => "encrypted",
        PdfError::Empty => "empty",
        PdfError::TooLarge => "toolarge",
        PdfError::Damaged(_) => "invalid",
    })?;
    Ok(editor_import(
        &imported.document,
        "pdf",
        imported.unreadable_pages,
    ))
}

/// [`pdf_import`] for JavaScript: a JSON [`EditorImport`].
#[cfg(feature = "import")]
#[wasm_bindgen(js_name = importPdf)]
pub fn import_pdf(bytes: &[u8]) -> Result<String, JsError> {
    let import = pdf_import(bytes).map_err(JsError::new)?;
    serde_json::to_string(&import).map_err(|e| JsError::new(&e.to_string()))
}

/// Reads an HTML page for the editor, with the pictures it carries as
/// `data:` addresses (others keep their alt text). On failure the error is
/// a short code: `empty` (no text or pictures), `toolarge` or `toocomplex`
/// (elements nested too deep, or too many).
#[cfg(feature = "import")]
pub fn html_import(bytes: &[u8]) -> Result<EditorImport, &'static str> {
    use tmo_convert::html::{self, HtmlError};
    let doc = html::to_document(bytes, &Default::default()).map_err(|e| match e {
        HtmlError::Empty => "empty",
        HtmlError::TooLarge => "toolarge",
        HtmlError::TooComplex => "toocomplex",
    })?;
    Ok(editor_import(&doc, "html", Vec::new()))
}

/// [`html_import`] for JavaScript: a JSON [`EditorImport`].
#[cfg(feature = "import")]
#[wasm_bindgen(js_name = importHtml)]
pub fn import_html(bytes: &[u8]) -> Result<String, JsError> {
    let import = html_import(bytes).map_err(JsError::new)?;
    serde_json::to_string(&import).map_err(|e| JsError::new(&e.to_string()))
}

/// Encrypts a `.tmo` file with a password (spec §7.2).
#[cfg(feature = "create")]
pub fn encrypt(bytes: Vec<u8>, password: &str) -> Result<Vec<u8>, Error> {
    if password.is_empty() {
        return Err("empty password".into());
    }
    let file = TmoFile::parse(bytes).map_err(fail)?;
    tmo_sign::encrypt(&file, password, tmo_sign::KdfParams::default()).map_err(fail)
}

/// [`encrypt`] for JavaScript.
#[cfg(feature = "create")]
#[wasm_bindgen(js_name = encryptTmo)]
pub fn encrypt_tmo(bytes: Vec<u8>, password: &str) -> Result<Vec<u8>, JsError> {
    encrypt(bytes, password).map_err(js)
}

/// The library version.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}
