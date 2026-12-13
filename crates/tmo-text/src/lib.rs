// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! # tmo-text
//!
//! The TMO text engine: turns a paragraph of Unicode text into lines of
//! positioned glyphs, ready for the `LAYT` chunk.
//!
//! It handles:
//! - **Shaping** (OpenType, via rustybuzz): Arabic joining forms, ligatures
//!   such as lam-alef, marks.
//! - **Bidirectional text** (Unicode Bidi Algorithm, UAX #9): Arabic,
//!   English and numbers mixed in one line.
//! - **Line breaking** (UAX #14), greedy, never inside a word.
//! - **Font fallback** through a [`FontStack`].
//! - **Cluster mapping**: every glyph knows which characters it came from,
//!   so selection, copy and search work on the real text.
//!
//! All sizes and positions are integers in TMO units (1 tu = 1/100 pt), so
//! the result is the same on every machine.
//!
//! ```no_run
//! use tmo_text::{Font, FontStack, Paragraph, ParagraphStyle};
//!
//! let font = Font::from_file("NotoNaskhArabic-Regular.ttf")?;
//! let fonts = FontStack::new(vec![font])?;
//! let para = Paragraph::shape(&fonts, "مرحبا بالعالم", &ParagraphStyle::arabic(1200))?;
//! for line in para.break_lines(30_000) {
//!     println!("{} glyphs, {} tu wide", line.glyphs.len(), line.width);
//! }
//! # Ok::<(), tmo_text::TextError>(())
//! ```

mod font;
mod paragraph;
pub mod svg;

pub use font::{scale, Font, FontStack};
pub use paragraph::{
    BaseDirection, GlyphRun, Line, Paragraph, ParagraphStyle, PositionedGlyph, SpanStyle,
};

/// Errors of the text engine.
#[derive(Debug, thiserror::Error)]
pub enum TextError {
    #[error("not a valid OpenType font")]
    InvalidFont,
    #[error("a font stack needs at least one font")]
    NoFonts,
    #[error("font size must be positive, got {0} tu")]
    BadSize(i32),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
