// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! # tmo-core
//!
//! Reference implementation of the TMO (`.tmo`) container: reading, writing,
//! verifying, and appending revisions. See `spec/tmo-spec-v1.0.md`.
//!
//! ```
//! use tmo_core::model::{Block, Content, Direction, Manifest, Span};
//! use tmo_core::{Document, TmoFile};
//!
//! let doc = Document::new(
//!     Manifest::new("ar", Direction::Rtl),
//!     Content {
//!         blocks: vec![Block::Paragraph {
//!             id: "b1".into(),
//!             content: vec![Span::plain("مرحبا بالعالم")],
//!             style: Default::default(),
//!         }],
//!         page: None,
//!     },
//! );
//! let bytes = doc.to_bytes()?;
//! let file = TmoFile::parse(bytes)?;
//! assert_eq!(Document::from_file(&file)?.content.plain_text(), "مرحبا بالعالم\n");
//! # Ok::<(), tmo_core::Error>(())
//! ```

pub mod chunk;
pub mod document;
pub mod error;
pub mod extras;
pub mod format;
pub mod image;
pub mod model;
pub mod path;
pub mod reader;
pub mod writer;

pub use chunk::{ChunkEntry, ChunkType, Encoding};
pub use document::Document;
pub use error::{Error, Result};
pub use extras::{Annotation, AnnotationKind, Attachment, FormValue};
pub use reader::{ReadOptions, Revision, TmoFile};
pub use writer::Writer;
