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
    /// Whether the file is locked with a password.
    locked: bool,
    /// For a locked file: what it takes to save answers locked again.
    #[cfg(feature = "create")]
    unlocked: Option<Unlocked>,
}

/// A locked file opened with its password: the file decrypted, and the
/// password and its key settings, kept in memory only, so answers can be
/// saved and locked again just as strongly.
#[cfg(feature = "create")]
#[derive(Clone)]
struct Unlocked {
    plain: Vec<u8>,
    password: zeroize::Zeroizing<String>,
    params: tmo_sign::KdfParams,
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
        #[cfg(feature = "create")]
        let mut unlocked = None;
        let doc = if encrypted {
            let password = password.ok_or("the document is encrypted")?;
            let plain =
                TmoFile::parse(tmo_sign::decrypt(&file, password).map_err(fail)?).map_err(fail)?;
            let doc = Document::from_file(&plain).map_err(fail)?;
            #[cfg(feature = "create")]
            {
                unlocked = Some(Unlocked {
                    plain: plain.into_bytes(),
                    password: zeroize::Zeroizing::new(password.to_owned()),
                    params: tmo_sign::kdf_params(&file).map_err(fail)?,
                });
            }
            doc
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
            locked: encrypted,
            #[cfg(feature = "create")]
            unlocked,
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

    /// The document with the answers filled in. `answers` is JSON,
    /// `{name: "text" | true | false}`; an empty text clears a field.
    fn answered(&self, answers: &str) -> Result<Document, Error> {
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
        Ok(doc)
    }

    /// The file with the answers filled in as a new revision, so signatures
    /// over earlier revisions stay valid. `answers` is JSON,
    /// `{name: "text" | true | false}`; an empty text clears a field.
    ///
    /// A locked file is filled in and locked again with the same password,
    /// as a new file (spec §7.2: its signatures are not kept). Locking
    /// needs the create module.
    pub fn fill(&self, answers: &str) -> Result<Vec<u8>, Error> {
        let doc = self.answered(answers)?;
        Ok(self.write_answers(&doc)?.0)
    }

    /// The file with `doc`'s answers, and for a locked file the same
    /// decrypted.
    #[cfg(feature = "create")]
    fn write_answers(&self, doc: &Document) -> Result<(Vec<u8>, Option<Vec<u8>>), Error> {
        let Some(u) = &self.unlocked else {
            return Ok((doc.write_extras(self.bytes.clone()).map_err(fail)?, None));
        };
        let filled =
            TmoFile::parse(doc.write_extras(u.plain.clone()).map_err(fail)?).map_err(fail)?;
        let locked = tmo_sign::encrypt(&filled, &u.password, u.params).map_err(fail)?;
        Ok((locked, Some(filled.into_bytes())))
    }

    #[cfg(not(feature = "create"))]
    fn write_answers(&self, doc: &Document) -> Result<(Vec<u8>, Option<Vec<u8>>), Error> {
        if self.locked {
            return Err(
                "a locked form is saved by the create module, which can lock it again".into(),
            );
        }
        Ok((doc.write_extras(self.bytes.clone()).map_err(fail)?, None))
    }

    /// The document with the answers filled in ([`Opened::fill`]), opened:
    /// to export it to PDF without asking for the password again.
    #[cfg(feature = "create")]
    pub fn filled(&self, answers: &str) -> Result<Opened, Error> {
        let doc = self.answered(answers)?;
        let (bytes, plain) = self.write_answers(&doc)?;
        let unlocked = plain
            .zip(self.unlocked.as_ref())
            .map(|(plain, u)| Unlocked { plain, ..u.clone() });
        Ok(Opened {
            doc,
            layers: self.layers.clone(),
            info: self.info.clone(),
            bytes,
            locked: self.locked,
            unlocked,
        })
    }

    /// The file to attach to an exported PDF: its latest revision alone,
    /// unless signatures need the earlier ones (see
    /// [`tmo_sign::for_sharing`]).
    fn shared(&self) -> Result<Vec<u8>, Error> {
        let file = TmoFile::parse(self.bytes.clone()).map_err(fail)?;
        Ok(tmo_sign::for_sharing(&file).map_err(fail)?.into_owned())
    }

    /// The document as a tagged PDF with the same look, the real text, and
    /// the original `.tmo` attached under `name` (without the revisions
    /// before the latest, unless it is signed).
    pub fn to_pdf(&self, name: &str) -> Result<Vec<u8>, Error> {
        let shared = self.shared()?;
        let opts = tmo_pdf::PdfOptions {
            attach: Some((name, &shared)),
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
                include_bytes!("../fonts/DejaVuSansSymbols-subset.ttf").to_vec(),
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
        let shared = self.shared()?;
        let opts = tmo_pdf::PdfOptions {
            attach: Some((name, &shared)),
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

    /// [`Opened::filled`]: the document with the answers, opened.
    #[cfg(feature = "create")]
    pub fn filled(&self, answers: &str) -> Result<TmoDocument, JsError> {
        self.0.filled(answers).map(TmoDocument).map_err(js)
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
    /// What an edited document had besides its content, put back into
    /// every build from a tree.
    kept: Kept,
}

/// The answers, notes and attachments of a document opened for editing.
/// The editor works on the content; these are carried over as they were.
#[cfg(feature = "create")]
#[derive(Default, serde::Deserialize)]
pub struct Kept {
    #[serde(default)]
    form: std::collections::BTreeMap<String, tmo_core::FormValue>,
    #[serde(default)]
    annotations: Vec<tmo_core::extras::Annotation>,
    /// The text of each block a note is on, as it was: a note stays only
    /// while its block keeps that text, so it never points at other words.
    #[serde(default)]
    anchors: std::collections::BTreeMap<String, String>,
    #[serde(skip)]
    attachments: Vec<tmo_core::extras::Attachment>,
}

/// Calls `f` with the picture number and width of every image block,
/// headers and footers included.
#[cfg(any(feature = "create", feature = "import"))]
fn each_image(
    content: &mut tmo_core::model::Content,
    f: &mut impl FnMut(&mut u32, &mut Option<i32>),
) {
    use tmo_core::model::{Block, PageSetup};
    fn setup(p: &mut PageSetup, f: &mut impl FnMut(&mut u32, &mut Option<i32>)) {
        walk(&mut p.header, f);
        walk(&mut p.footer, f);
    }
    fn walk(blocks: &mut [Block], f: &mut impl FnMut(&mut u32, &mut Option<i32>)) {
        for b in blocks {
            match b {
                Block::Image { image, width, .. } => f(image, width),
                Block::List { items, .. } => items.iter_mut().for_each(|i| walk(i, f)),
                Block::Table { rows, .. } => rows
                    .iter_mut()
                    .flatten()
                    .for_each(|c| walk(&mut c.blocks, f)),
                Block::Quote { blocks, .. } | Block::Footnote { blocks, .. } => walk(blocks, f),
                Block::PageBreak { page: Some(p), .. } => setup(p, f),
                _ => {}
            }
        }
    }
    walk(&mut content.blocks, f);
    if let Some(p) = &mut content.page {
        setup(p, f);
    }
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
                include_bytes!("../fonts/DejaVuSansSymbols-subset.ttf").to_vec(),
                0,
            )
            .map_err(fail)?,
        );
        Ok(Typesetter {
            fonts: tmo_text::FontStack::new(fonts).map_err(fail)?,
            images: Default::default(),
            kept: Kept::default(),
        })
    }

    /// Adds a font that text can be set in by its family name, and returns
    /// that name. A family the stack has already is not added twice.
    pub fn add_font(&mut self, data: Vec<u8>) -> Result<String, Error> {
        let font = tmo_text::Font::from_bytes(data, 0).map_err(fail)?;
        let family = font
            .family()
            .map(str::to_owned)
            .ok_or_else(|| "the font has no family name".to_owned())?;
        let known = self
            .fonts
            .fonts()
            .iter()
            .any(|f| f.family().is_some_and(|g| g.eq_ignore_ascii_case(&family)));
        if !known {
            let mut all = self.fonts.fonts().to_vec();
            all.push(font);
            self.fonts = tmo_text::FontStack::new(all).map_err(fail)?;
        }
        Ok(family)
    }

    /// Family names of the fonts text can be set in, the first being the
    /// one used when none is chosen.
    pub fn font_families(&self) -> Vec<String> {
        self.fonts
            .fonts()
            .iter()
            .filter_map(|f| f.family().map(str::to_owned))
            .filter(|f| f != "DejaVu Sans")
            .collect()
    }

    /// Carries the answers and notes of a document opened for editing
    /// (JSON: `form`, `annotations`, `anchors`) into every build from a
    /// tree. Replaces what was kept before, attachments included.
    pub fn keep(&mut self, kept: &str) -> Result<(), Error> {
        self.kept = serde_json::from_str(kept).map_err(fail)?;
        Ok(())
    }

    /// Carries an attached file into every build from a tree.
    pub fn keep_attachment(&mut self, name: &str, mime: &str, description: &str, data: Vec<u8>) {
        self.kept.attachments.push(tmo_core::extras::Attachment {
            name: name.to_owned(),
            mime: mime.to_owned(),
            description: (!description.is_empty()).then(|| description.to_owned()),
            data,
        });
    }

    /// Builds a `.tmo` file from a content tree (the `CONT` chunk as JSON).
    /// Image block `n` shows the picture called `sources[n - 1]`; one that
    /// is not there shows its alt text. The other arguments are those of
    /// [`Typesetter::build`].
    #[allow(clippy::too_many_arguments)]
    pub fn build_tree(
        &self,
        tree: &str,
        sources: &str,
        paper: &str,
        dir: &str,
        title: &str,
        author: &str,
    ) -> Result<Vec<u8>, Error> {
        let mut content: tmo_core::model::Content = serde_json::from_str(tree).map_err(fail)?;
        let sources: Vec<String> = serde_json::from_str(sources).map_err(fail)?;
        let mut images = std::collections::BTreeMap::new();
        each_image(&mut content, &mut |image, width| {
            let found = image
                .checked_sub(1)
                .and_then(|i| sources.get(i as usize))
                .and_then(|name| self.images.get(name));
            match found {
                Some(img) => {
                    images.insert(*image, img.data.clone());
                    if width.is_none() {
                        *width = img.width.filter(|w| *w > 0);
                    }
                }
                None => *image = 0,
            }
        });
        content.validate().map_err(fail)?;
        let mut doc = tmo_convert::content_document(content, &self.doc_options(dir, title, author));
        doc.images = images;
        self.put_back(&mut doc);
        let layout =
            tmo_layout::LayoutOptions::paper(paper).unwrap_or_else(tmo_layout::LayoutOptions::a4);
        let doc = tmo_layout::typeset(&doc, &self.fonts, &layout).map_err(fail)?;
        doc.to_bytes().map_err(fail)
    }

    fn doc_options(&self, dir: &str, title: &str, author: &str) -> tmo_convert::DocOptions {
        use tmo_core::model::Direction;
        tmo_convert::DocOptions {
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
        }
    }

    /// Puts the kept answers, notes and attachments into a document built
    /// from an edited tree: answers whose field is still there, notes on
    /// blocks that are still there and on words still in them (moved with
    /// those words), with the notes that answer them, and every attachment.
    fn put_back(&self, doc: &mut tmo_core::Document) {
        use std::collections::{HashMap, HashSet};
        for (name, value) in &self.kept.form {
            let raw = match value {
                tmo_core::FormValue::Bool(true) => "yes",
                tmo_core::FormValue::Bool(false) => "no",
                tmo_core::FormValue::Text(t) => t.as_str(),
            };
            let before = doc.form.clone();
            if doc.set_field(name, raw).is_err() {
                doc.form = before;
            }
        }
        let mut texts: HashMap<&str, Option<String>> = HashMap::new();
        doc.content.for_each_block(|b| {
            texts.insert(b.id(), b.own_text());
        });
        let mut notes: Vec<_> = self
            .kept
            .annotations
            .iter()
            .filter_map(|a| {
                let now = texts.get(a.block.as_str())?;
                let Some(range) = a.range else {
                    // On the whole block: it stays while the block does.
                    return Some(a.clone());
                };
                let was = self.kept.anchors.get(&a.block)?;
                let now = now.as_deref()?;
                let range = if now == was {
                    range
                } else {
                    reanchor(was, now, range)?
                };
                Some(tmo_core::extras::Annotation {
                    range: Some(range),
                    ..a.clone()
                })
            })
            .collect();
        loop {
            let ids: HashSet<String> = notes.iter().map(|a| a.id.clone()).collect();
            let before = notes.len();
            notes.retain(|a| a.reply_to.as_ref().is_none_or(|r| ids.contains(r)));
            if notes.len() == before {
                break;
            }
        }
        doc.annotations = notes;
        doc.attachments = self
            .kept
            .attachments
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, a)| (i as u32 + 1, a))
            .collect();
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
        let opts = self.doc_options(dir, title, author);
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

    /// Builds a `.tmo` file from a content tree; see
    /// [`Typesetter::build_tree`].
    #[wasm_bindgen(js_name = buildTree)]
    pub fn build_tree(
        &self,
        tree: &str,
        sources: &str,
        paper: &str,
        dir: &str,
        title: &str,
        author: &str,
    ) -> Result<Vec<u8>, JsError> {
        self.0
            .build_tree(tree, sources, paper, dir, title, author)
            .map_err(js)
    }

    /// Adds a font text can be set in by name; returns its family name.
    #[wasm_bindgen(js_name = addFont)]
    pub fn add_font(&mut self, data: Vec<u8>) -> Result<String, JsError> {
        self.0.add_font(data).map_err(js)
    }

    /// Family names of the fonts text can be set in.
    #[wasm_bindgen(js_name = fontFamilies)]
    pub fn font_families(&self) -> Vec<String> {
        self.0.font_families()
    }

    /// Carries the answers and notes of a document opened for editing into
    /// every build from a tree; see [`Typesetter::keep`].
    pub fn keep(&mut self, kept: &str) -> Result<(), JsError> {
        self.0.keep(kept).map_err(js)
    }

    /// Carries an attached file into every build from a tree.
    #[wasm_bindgen(js_name = keepAttachment)]
    pub fn keep_attachment(&mut self, name: &str, mime: &str, description: &str, data: Vec<u8>) {
        self.0.keep_attachment(name, mime, description, data)
    }
}

/// The editor's Markdown as a content tree: JSON `{ tree, sources }`, where
/// image block `n` shows the picture called `sources[n - 1]`.
#[cfg(feature = "create")]
#[wasm_bindgen(js_name = markdownToTree)]
pub fn markdown_to_tree(markdown: &str) -> Result<String, JsError> {
    let (content, sources) = tmo_convert::markdown::to_tree(markdown);
    serde_json::to_string(&serde_json::json!({ "tree": content, "sources": sources }))
        .map_err(|e| JsError::new(&e.to_string()))
}

/// A content tree as the editor's Markdown, the inverse of
/// `markdownToTree`.
#[cfg(feature = "create")]
#[wasm_bindgen(js_name = treeToMarkdown)]
pub fn tree_to_markdown(tree: &str, sources: &str) -> Result<String, JsError> {
    let content: tmo_core::model::Content =
        serde_json::from_str(tree).map_err(|e| JsError::new(&e.to_string()))?;
    let sources: Vec<String> =
        serde_json::from_str(sources).map_err(|e| JsError::new(&e.to_string()))?;
    Ok(tmo_convert::markdown::from_tree(&content, &sources))
}

/// Whether Markdown holds all of a content tree: written as Markdown and
/// read back, it is the same apart from block ids.
#[cfg(feature = "create")]
#[wasm_bindgen(js_name = markdownKeepsTree)]
pub fn markdown_keeps_tree(tree: &str, sources: &str) -> Result<bool, JsError> {
    fn strip(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => {
                o.remove("id");
                o.values_mut().for_each(strip);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let content: tmo_core::model::Content =
        serde_json::from_str(tree).map_err(|e| JsError::new(&e.to_string()))?;
    let sources: Vec<String> =
        serde_json::from_str(sources).map_err(|e| JsError::new(&e.to_string()))?;
    let md = tmo_convert::markdown::from_tree(&content, &sources);
    let (back, back_sources) = tmo_convert::markdown::to_tree(&md);
    let used = |c: &tmo_core::model::Content, s: &[String]| {
        let mut v = serde_json::to_value(c).unwrap_or_default();
        strip(&mut v);
        // Pictures by name, not number.
        let mut names = Vec::new();
        c.for_each_block(|b| {
            if let tmo_core::model::Block::Image { image, .. } = b {
                names.push(
                    image
                        .checked_sub(1)
                        .and_then(|i| s.get(i as usize))
                        .cloned(),
                );
            }
        });
        (v, names)
    };
    let (a, na) = used(&content, &sources);
    let (mut b, nb) = used(&back, &back_sources);
    // Picture numbers may differ; compare with them taken out.
    fn unnumber(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => {
                if o.get("type").and_then(|t| t.as_str()) == Some("image") {
                    o.remove("image");
                }
                o.values_mut().for_each(unnumber);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(unnumber),
            _ => {}
        }
    }
    let mut a = a;
    unnumber(&mut a);
    unnumber(&mut b);
    Ok(a == b && na == nb)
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
    /// The content tree (the `CONT` chunk as JSON) for the editor, with
    /// image block `n` showing the picture called `sources[n - 1]`.
    pub tree: String,
    pub sources: Vec<String>,
    /// For a `.tmo` file: its answers and notes, as the builder's `keep`
    /// takes them (JSON).
    pub kept: String,
    /// For a `.tmo` file: its attached files.
    pub attachments: Vec<EditorAttachment>,
    /// For a PDF exported from TMO: how many answers filled into the PDF's
    /// form since then were taken into the original.
    pub answers: usize,
}

/// An attached file of a document opened for editing.
#[cfg(feature = "import")]
#[derive(Serialize)]
pub struct EditorAttachment {
    pub name: String,
    pub mime: String,
    pub description: String,
    /// The file, in base64.
    pub data: String,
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
    // The tree, with pictures numbered in the order of their names.
    let mut content = doc.content.clone();
    let mut ids: Vec<u32> = Vec::new();
    each_image(&mut content, &mut |image, _| {
        if doc.images.contains_key(image) && !ids.contains(image) {
            ids.push(*image);
        }
    });
    ids.sort_unstable();
    let sources: Vec<String> = ids
        .iter()
        .map(|n| {
            let ext = doc
                .images
                .get(n)
                .and_then(|d| tmo_core::image::image_info(d))
                .map_or("bin", |i| i.format.extension());
            format!("image-{n}.{ext}")
        })
        .collect();
    each_image(&mut content, &mut |image, _| {
        *image = ids
            .iter()
            .position(|n| n == image)
            .map_or(0, |i| i as u32 + 1);
    });
    let mut anchors = std::collections::BTreeMap::new();
    let on: std::collections::HashSet<&str> =
        doc.annotations.iter().map(|a| a.block.as_str()).collect();
    doc.content.for_each_block(|b| {
        if on.contains(b.id()) {
            if let Some(t) = b.own_text() {
                anchors.insert(b.id().to_owned(), t);
            }
        }
    });
    let kept = serde_json::json!({
        "form": doc.form,
        "annotations": doc.annotations,
        "anchors": anchors,
    })
    .to_string();
    let attachments = doc
        .attachments
        .values()
        .map(|a| EditorAttachment {
            name: a.name.clone(),
            mime: a.mime.clone(),
            description: a.description.clone().unwrap_or_default(),
            data: base64::engine::general_purpose::STANDARD.encode(&a.data),
        })
        .collect();
    EditorImport {
        tree: serde_json::to_string(&content).unwrap_or_default(),
        sources,
        kept,
        attachments,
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
        answers: 0,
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
/// carries (unless it is encrypted), with what was filled into the PDF's
/// form since then, else the content rebuilt from the pages. On failure the error is a short code: `encrypted` (needs a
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
        if let Some(mut doc) = doc {
            let (changed, _) = pdf::take_answers(&mut doc, &pdf::form_answers(bytes));
            let mut import = editor_import(&doc, "tmo", Vec::new());
            import.answers = changed.len();
            return Ok(import);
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

/// Where the characters `range` of `was` are in `now`: the same words,
/// nearest to where they were. None when they are gone.
pub fn reanchor(was: &str, now: &str, range: [u32; 2]) -> Option<[u32; 2]> {
    let old: Vec<char> = was.chars().collect();
    let (s, e) = (range[0] as usize, range[1] as usize);
    if s >= e || e > old.len() {
        return None;
    }
    let words: String = old[s..e].iter().collect();
    let len = (e - s) as u32;
    // Where they should be: in the same place when the text before them
    // is unchanged, moved by the change when the text after them is.
    let new: Vec<char> = now.chars().collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let tail = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let expect = if head >= e {
        s as u32
    } else if old.len() - tail <= s {
        (s + new.len()).saturating_sub(old.len()) as u32
    } else {
        s as u32
    };
    // Every place the words are, in characters.
    let mut best: Option<u32> = None;
    let mut from = 0;
    while let Some(i) = now[from..].find(&words) {
        let at = now[..from + i].chars().count() as u32;
        if best.is_none_or(|b| at.abs_diff(expect) < b.abs_diff(expect)) {
            best = Some(at);
        }
        from += i + now[from + i..].chars().next().map_or(1, char::len_utf8);
    }
    best.map(|at| [at, at + len])
}

/// The library version.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}
