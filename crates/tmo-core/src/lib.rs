// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! # tmo-core
//!
//! Reference implementation of the TMO (`.tmo`) container: reading, writing,
//! verifying, and appending revisions. See `spec/tmo-spec-v0.1.md`.
//!
//! ```
//! use tmo_core::model::{Block, Content, Direction, Manifest, Span};
//! use tmo_core::{Document, TmoFile};
//!
//! let doc = Document {
//!     manifest: Manifest::new("ar", Direction::Rtl),
//!     content: Content {
//!         blocks: vec![Block::Paragraph {
//!             id: "b1".into(),
//!             content: vec![Span::plain("مرحبا بالعالم")],
//!             style: Default::default(),
//!         }],
//!         page: None,
//!     },
//!     meta: None,
//!     layout: None,
//!     fonts: Default::default(),
//!     images: Default::default(),
//! };
//! let bytes = doc.to_bytes()?;
//! let file = TmoFile::parse(bytes)?;
//! assert_eq!(Document::from_file(&file)?.content.plain_text(), "مرحبا بالعالم\n");
//! # Ok::<(), tmo_core::Error>(())
//! ```

pub mod chunk;
pub mod document;
pub mod error;
pub mod format;
pub mod image;
pub mod model;
pub mod reader;
pub mod writer;

pub use chunk::{ChunkEntry, ChunkType, Encoding};
pub use document::Document;
pub use error::{Error, Result};
pub use reader::{ReadOptions, Revision, TmoFile};
pub use writer::Writer;
