//! High-level document API on top of the container.

use crate::chunk::ChunkType;
use crate::error::{Error, Result};
use crate::model::{Content, Manifest, Metadata, Profile};
use crate::reader::TmoFile;
use crate::writer::Writer;

/// A TMO document: manifest, content and optional metadata.
///
/// Fixed layout, fonts and images are added by later crates (`tmo-layout`).
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub manifest: Manifest,
    pub content: Content,
    pub meta: Option<Metadata>,
}

impl Document {
    /// Reads the document chunks from a parsed file.
    pub fn from_file(file: &TmoFile) -> Result<Self> {
        let manifest: Manifest = serde_json::from_slice(&file.read_chunk(ChunkType::MANI, 0)?)?;
        let content: Content = serde_json::from_slice(&file.read_chunk(ChunkType::CONT, 0)?)?;
        let meta = if file.has(ChunkType::META, 0) {
            Some(serde_json::from_slice(
                &file.read_chunk(ChunkType::META, 0)?,
            )?)
        } else {
            None
        };
        let doc = Document {
            manifest,
            content,
            meta,
        };
        doc.validate_against(file)?;
        Ok(doc)
    }

    /// Checks the manifest, the content, and that the chunks match the profile.
    pub fn validate_against(&self, file: &TmoFile) -> Result<()> {
        self.manifest.validate()?;
        self.content.validate()?;
        for (ty, what) in [(ChunkType::MANI, "MANI"), (ChunkType::CONT, "CONT")] {
            let n = file.entries().iter().filter(|e| e.ty == ty).count();
            if n != 1 || !file.has(ty, 0) {
                return Err(Error::InvalidDocument(format!(
                    "a document needs exactly one `{what}` chunk with id 0"
                )));
            }
        }
        let has_layout = file.has(ChunkType::LAYT, 0);
        match (self.manifest.profile, has_layout) {
            (Profile::Fixed, false) => Err(Error::InvalidDocument(
                "profile is \"fixed\" but there is no `LAYT` chunk".into(),
            )),
            (Profile::Reflow, true) => Err(Error::InvalidDocument(
                "profile is \"reflow\" but a `LAYT` chunk is present".into(),
            )),
            _ => Ok(()),
        }
    }

    /// Serializes the document as a new single-revision TMO file.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        self.manifest.validate()?;
        self.content.validate()?;
        if self.manifest.profile == Profile::Fixed {
            return Err(Error::InvalidDocument(
                "fixed layout is not supported by `Document::to_bytes` yet".into(),
            ));
        }
        let mut w = Writer::new();
        w.add_chunk_auto(ChunkType::MANI, 0, &serde_json::to_vec(&self.manifest)?)?;
        w.add_chunk_auto(ChunkType::CONT, 0, &serde_json::to_vec(&self.content)?)?;
        if let Some(meta) = &self.meta {
            w.add_chunk_auto(ChunkType::META, 0, &serde_json::to_vec(meta)?)?;
        }
        w.finish()
    }
}
