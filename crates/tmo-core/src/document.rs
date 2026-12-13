// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! High-level document API on top of the container.

use std::collections::{BTreeMap, HashMap};

use crate::chunk::ChunkType;
use crate::chunk::Encoding;
use crate::error::{Error, Result};
use crate::model::{is_valid_color, Block, Content, Item, Layout, Manifest, Metadata, Profile};
use crate::reader::TmoFile;
use crate::writer::Writer;

/// A TMO document: manifest, content, metadata, and, for fixed documents,
/// the layout with its embedded fonts.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub manifest: Manifest,
    pub content: Content,
    pub meta: Option<Metadata>,
    /// The `LAYT` chunk. Present exactly when the profile is `fixed`.
    pub layout: Option<Layout>,
    /// `FONT` chunks by id: complete or subset OpenType files.
    pub fonts: BTreeMap<u32, Vec<u8>>,
    /// `IMAG` chunks by id: PNG, JPEG or WebP files.
    pub images: BTreeMap<u32, Vec<u8>>,
}

fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::InvalidDocument(msg.into()))
}

impl Document {
    /// A reflow document with no metadata.
    pub fn new(manifest: Manifest, content: Content) -> Self {
        Document {
            manifest,
            content,
            meta: None,
            layout: None,
            fonts: BTreeMap::new(),
            images: BTreeMap::new(),
        }
    }

    /// Reads the document chunks from a parsed file.
    pub fn from_file(file: &TmoFile) -> Result<Self> {
        let json = |ty: ChunkType| -> Result<Vec<u8>> { file.read_chunk(ty, 0) };
        let manifest: Manifest = serde_json::from_slice(&json(ChunkType::MANI)?)?;
        let content: Content = serde_json::from_slice(&json(ChunkType::CONT)?)?;
        let meta = match file.has(ChunkType::META, 0) {
            true => Some(serde_json::from_slice(&json(ChunkType::META)?)?),
            false => None,
        };
        let layout = match file.has(ChunkType::LAYT, 0) {
            true => Some(serde_json::from_slice(&json(ChunkType::LAYT)?)?),
            false => None,
        };
        let mut fonts = BTreeMap::new();
        for e in file.entries().iter().filter(|e| e.ty == ChunkType::FONT) {
            fonts.insert(e.id, file.decode(e)?);
        }
        let mut images = BTreeMap::new();
        for e in file.entries().iter().filter(|e| e.ty == ChunkType::IMAG) {
            images.insert(e.id, file.decode(e)?);
        }
        let doc = Document {
            manifest,
            content,
            meta,
            layout,
            fonts,
            images,
        };
        doc.validate_against(file)?;
        Ok(doc)
    }

    /// Checks the document on its own: manifest, content, and that the
    /// layout only refers to blocks, fonts and characters that exist.
    pub fn validate(&self) -> Result<()> {
        self.manifest.validate()?;
        self.content.validate()?;
        for (&id, data) in &self.images {
            if id == 0 {
                return invalid("image ids start at 1");
            }
            match crate::image::image_info(data) {
                None => return invalid(format!("image {id} is not a PNG, JPEG or WebP file")),
                Some(info) if !info.within_limits() => {
                    return invalid(format!(
                        "image {id} is {}x{} pixels, over the limit",
                        info.width, info.height
                    ))
                }
                Some(_) => {}
            }
        }
        let mut missing = None;
        self.content.for_each_block(|b| {
            if let Block::Image {
                id, image, width, ..
            } = b
            {
                if *image != 0 && !self.images.contains_key(image) {
                    missing.get_or_insert(format!("block `{id}` refers to missing image {image}"));
                } else if width.is_some_and(|w| w <= 0) {
                    missing.get_or_insert(format!("block `{id}` has a width of zero or less"));
                }
            }
        });
        if let Some(m) = missing {
            return invalid(m);
        }

        let layout = match (self.manifest.profile, &self.layout) {
            (Profile::Fixed, Some(layout)) => layout,
            (Profile::Fixed, None) => {
                return invalid("profile is \"fixed\" but there is no layout")
            }
            (Profile::Reflow, Some(_)) => {
                return invalid("profile is \"reflow\" but a layout is present")
            }
            (Profile::Reflow, None) => return Ok(()),
        };
        if self.manifest.page_count != Some(layout.pages.len() as u32) {
            return invalid("manifest `page_count` does not match the layout");
        }

        // Length in characters of every block that has text.
        let mut text_len: HashMap<&str, usize> = HashMap::new();
        let mut ids = std::collections::HashSet::new();
        self.content.for_each_block(|b| {
            ids.insert(b.id());
            if let Some(t) = b.own_text() {
                text_len.insert(b.id(), t.chars().count());
            }
        });

        for (n, page) in layout.pages.iter().enumerate() {
            let page_no = n + 1;
            if page.width <= 0 || page.height <= 0 {
                return invalid(format!("page {page_no} has no size"));
            }
            for item in &page.items {
                match item {
                    Item::Glyphs(g) => {
                        if !self.fonts.contains_key(&g.font) {
                            return invalid(format!(
                                "page {page_no} uses font {} which is not embedded",
                                g.font
                            ));
                        }
                        if g.size <= 0 || !is_valid_color(&g.color) {
                            return invalid(format!("page {page_no}: bad glyph size or color"));
                        }
                        if let Some(block) = &g.block {
                            let Some(&len) = text_len.get(block.as_str()) else {
                                return invalid(format!(
                                    "page {page_no}: glyphs refer to block `{block}` which has no text"
                                ));
                            };
                            let mut prev_glyph = None;
                            for &(gi, ci) in &g.clusters {
                                if gi as usize >= g.glyphs.len() || ci as usize > len {
                                    return invalid(format!(
                                        "page {page_no}: cluster ({gi}, {ci}) out of range in `{block}`"
                                    ));
                                }
                                if prev_glyph.is_some_and(|p| gi <= p) {
                                    return invalid(format!(
                                        "page {page_no}: clusters of `{block}` are not in glyph order"
                                    ));
                                }
                                prev_glyph = Some(gi);
                            }
                        } else if !g.clusters.is_empty() {
                            return invalid(format!(
                                "page {page_no}: decorative glyphs must not have clusters"
                            ));
                        }
                    }
                    Item::Image(i) => {
                        if let Some(block) = &i.block {
                            if !ids.contains(block.as_str()) {
                                return invalid(format!("page {page_no}: unknown block `{block}`"));
                            }
                        }
                        if !self.images.contains_key(&i.image) {
                            return invalid(format!("page {page_no}: missing image {}", i.image));
                        }
                        if i.w < 0 || i.h < 0 {
                            return invalid(format!("page {page_no}: bad image box"));
                        }
                    }
                    Item::Rect(r) => {
                        if !is_valid_color(&r.fill) || r.w < 0 || r.h < 0 {
                            return invalid(format!("page {page_no}: bad rectangle"));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Like [`Document::validate`], and also checks that the file's chunks
    /// match the document.
    pub fn validate_against(&self, file: &TmoFile) -> Result<()> {
        self.validate()?;
        for (ty, what) in [(ChunkType::MANI, "MANI"), (ChunkType::CONT, "CONT")] {
            let n = file.entries().iter().filter(|e| e.ty == ty).count();
            if n != 1 || !file.has(ty, 0) {
                return invalid(format!(
                    "a document needs exactly one `{what}` chunk with id 0"
                ));
            }
        }
        Ok(())
    }

    /// Serializes the document as a new single-revision TMO file.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut w = Writer::new();
        w.add_chunk_auto(ChunkType::MANI, 0, &serde_json::to_vec(&self.manifest)?)?;
        w.add_chunk_auto(ChunkType::CONT, 0, &serde_json::to_vec(&self.content)?)?;
        if let Some(meta) = &self.meta {
            w.add_chunk_auto(ChunkType::META, 0, &serde_json::to_vec(meta)?)?;
        }
        if let Some(layout) = &self.layout {
            w.add_chunk_auto(ChunkType::LAYT, 0, &serde_json::to_vec(layout)?)?;
        }
        for (&id, data) in &self.fonts {
            w.add_chunk_auto(ChunkType::FONT, id, data)?;
        }
        // Image files are compressed already.
        for (&id, data) in &self.images {
            w.add_chunk(ChunkType::IMAG, id, data, Encoding::Stored)?;
        }
        w.finish()
    }
}
