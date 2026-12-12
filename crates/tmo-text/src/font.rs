// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Fonts and font fallback.

use std::sync::Arc;

use crate::TextError;

/// An OpenType font loaded in memory.
///
/// Cloning is cheap: the font data is shared.
#[derive(Clone)]
pub struct Font {
    data: Arc<[u8]>,
    index: u32,
    units_per_em: u16,
    ascender: i16,
    descender: i16,
    line_gap: i16,
    family: Option<String>,
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Font")
            .field("family", &self.family)
            .field("units_per_em", &self.units_per_em)
            .field("bytes", &self.data.len())
            .finish()
    }
}

impl Font {
    /// Loads face `index` of a TrueType/OpenType file (0 for single fonts).
    pub fn from_bytes(data: impl Into<Arc<[u8]>>, index: u32) -> Result<Self, TextError> {
        let data: Arc<[u8]> = data.into();
        let face =
            rustybuzz::ttf_parser::Face::parse(&data, index).map_err(|_| TextError::InvalidFont)?;
        let family = face
            .names()
            .into_iter()
            .filter(|n| n.name_id == rustybuzz::ttf_parser::name_id::FAMILY && n.is_unicode())
            .find_map(|n| n.to_string());
        Ok(Font {
            index,
            units_per_em: face.units_per_em(),
            ascender: face.ascender(),
            descender: face.descender(),
            line_gap: face.line_gap(),
            family,
            data,
        })
    }

    /// Reads a font file from disk.
    pub fn from_file(path: impl AsRef<std::path::Path>) -> Result<Self, TextError> {
        Self::from_bytes(std::fs::read(path)?, 0)
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Index of the face inside the font file (0 for single fonts).
    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn family(&self) -> Option<&str> {
        self.family.as_deref()
    }

    pub fn units_per_em(&self) -> u16 {
        self.units_per_em
    }

    /// Ascender at `size` tu, positive.
    pub fn ascent(&self, size: i32) -> i32 {
        scale(self.ascender as i32, size, self.units_per_em)
    }

    /// Descender at `size` tu, positive (distance below the baseline).
    pub fn descent(&self, size: i32) -> i32 {
        scale(-(self.descender as i32), size, self.units_per_em)
    }

    /// Recommended gap between lines at `size` tu.
    pub fn line_gap(&self, size: i32) -> i32 {
        scale(self.line_gap as i32, size, self.units_per_em)
    }

    pub(crate) fn face(&self) -> rustybuzz::Face<'_> {
        // Already parsed successfully in `from_bytes`.
        rustybuzz::Face::from_slice(&self.data, self.index).expect("font was validated on load")
    }
}

/// An ordered list of fonts. For each character the first font that has a
/// glyph for it is used.
#[derive(Clone, Debug)]
pub struct FontStack {
    fonts: Vec<Font>,
}

impl FontStack {
    pub fn new(fonts: Vec<Font>) -> Result<Self, TextError> {
        if fonts.is_empty() {
            return Err(TextError::NoFonts);
        }
        Ok(FontStack { fonts })
    }

    pub fn fonts(&self) -> &[Font] {
        &self.fonts
    }

    pub fn get(&self, index: usize) -> &Font {
        &self.fonts[index]
    }
}

/// Converts a value in font units to tu at `size` tu, rounding half away
/// from zero. Integer-only, so the result is the same on every machine.
pub fn scale(value: i32, size: i32, units_per_em: u16) -> i32 {
    scale_i64(value as i64 * size as i64, units_per_em)
}

/// Like [`scale`], for a value already multiplied by the size.
pub(crate) fn scale_i64(value_times_size: i64, units_per_em: u16) -> i32 {
    let d = units_per_em.max(1) as i64;
    let n = value_times_size;
    ((n.abs() * 2 + d) / (2 * d) * n.signum()) as i32
}

#[cfg(test)]
mod tests {
    use super::scale;

    #[test]
    fn scale_rounds_half_away_from_zero() {
        assert_eq!(scale(1000, 1200, 1000), 1200);
        assert_eq!(scale(1, 500, 1000), 1); // 0.5 -> 1
        assert_eq!(scale(-1, 500, 1000), -1); // -0.5 -> -1
        assert_eq!(scale(1, 499, 1000), 0);
        assert_eq!(scale(2048, 1200, 2048), 1200);
    }
}
