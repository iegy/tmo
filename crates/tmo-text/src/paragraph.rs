// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Paragraph shaping, bidi reordering and line breaking.

use std::ops::Range;
use std::str::FromStr;

use rustybuzz::{Direction, Language, UnicodeBuffer};
use unicode_bidi::{Level, ParagraphBidiInfo};
use unicode_linebreak::{linebreaks, BreakOpportunity};

use crate::font::{scale, FontStack};
use crate::TextError;

/// Base direction of a paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseDirection {
    Ltr,
    Rtl,
    /// Taken from the first strong character (UAX #9 rules P2–P3).
    Auto,
}

/// How to shape a paragraph.
#[derive(Clone, Debug)]
pub struct ParagraphStyle {
    /// Font size in tu (1200 = 12 pt).
    pub size: i32,
    pub base: BaseDirection,
    /// BCP 47 language tag, used by fonts for language-specific forms.
    pub language: Option<String>,
    /// Byte ranges of the text that are directional isolates whose
    /// direction comes from their first strong character, as if wrapped in
    /// FSI … PDI (UAX #9): inline code such as `.tmo` keeps its own order
    /// inside an Arabic sentence. Ranges must be sorted and not overlap;
    /// others are ignored.
    pub isolates: Vec<Range<usize>>,
}

impl ParagraphStyle {
    /// Automatic direction, no language.
    pub fn new(size: i32) -> Self {
        ParagraphStyle {
            size,
            base: BaseDirection::Auto,
            language: None,
            isolates: Vec::new(),
        }
    }

    /// Right-to-left Arabic paragraph.
    pub fn arabic(size: i32) -> Self {
        ParagraphStyle {
            size,
            base: BaseDirection::Rtl,
            language: Some("ar".into()),
            isolates: Vec::new(),
        }
    }
}

/// A glyph as it comes out of the shaper.
#[derive(Clone, Debug)]
struct ShapedGlyph {
    id: u16,
    /// Byte offset in the paragraph text of the cluster's first character.
    cluster: usize,
    advance: i32,
    x_offset: i32,
    /// Offset in tu, positive upward (shaper convention).
    y_offset: i32,
}

/// A stretch of text with one bidi level and one font, shaped together.
#[derive(Clone, Debug)]
struct Run {
    range: Range<usize>,
    level: Level,
    font: usize,
    /// In the shaper's output order, which is visual order for this run.
    glyphs: Vec<ShapedGlyph>,
}

/// A shaped paragraph, ready to be broken into lines.
#[derive(Clone, Debug)]
pub struct Paragraph<'f> {
    fonts: &'f FontStack,
    text: String,
    size: i32,
    para_level: Level,
    isolates: Vec<Range<usize>>,
    runs: Vec<Run>,
    /// Prefix sums of advances by byte offset: width(a..b) = adv[b] - adv[a].
    advance_prefix: Vec<i64>,
    /// Character index of each byte offset (valid at char boundaries).
    char_index: Vec<u32>,
    missing: Vec<char>,
}

/// A glyph placed on a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionedGlyph {
    /// Index of the font in the [`FontStack`].
    pub font: usize,
    pub id: u16,
    /// Drawing position in tu from the line's left edge.
    pub x: i32,
    /// Offset from the baseline in tu, positive downward.
    pub y: i32,
    pub advance: i32,
    /// Byte offset in the paragraph text of the first character this glyph
    /// comes from.
    pub cluster: usize,
    pub rtl: bool,
}

/// One line of a broken paragraph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Bytes of the paragraph text on this line, including trailing spaces.
    pub range: Range<usize>,
    /// Bytes that are drawn: `range` without trailing whitespace.
    pub content: Range<usize>,
    /// Glyphs in visual order, left to right.
    pub glyphs: Vec<PositionedGlyph>,
    /// Width of the drawn glyphs in tu.
    pub width: i32,
    pub ascent: i32,
    pub descent: i32,
    pub line_gap: i32,
}

impl Line {
    /// Distance from this line's baseline to the next one's.
    pub fn height(&self) -> i32 {
        self.ascent + self.descent + self.line_gap
    }
}

/// Consecutive glyphs of one font on one line: one `glyphs` item of the
/// `LAYT` chunk (spec §4.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphRun {
    pub font: usize,
    /// Position of the run in tu from the line's left edge.
    pub x: i32,
    /// `(glyph_id, x, y)`, with x relative to the run and y from the baseline.
    pub glyphs: Vec<(u16, i32, i32)>,
    /// `(glyph_index, char_index)`: the glyph starts the cluster that begins
    /// at this character index (Unicode scalar values) of the paragraph.
    pub clusters: Vec<(usize, usize)>,
}

impl<'f> Paragraph<'f> {
    /// Itemizes and shapes a paragraph.
    pub fn shape(
        fonts: &'f FontStack,
        text: &str,
        style: &ParagraphStyle,
    ) -> Result<Self, TextError> {
        if style.size <= 0 {
            return Err(TextError::BadSize(style.size));
        }
        let base_level = match style.base {
            BaseDirection::Ltr => Some(Level::ltr()),
            BaseDirection::Rtl => Some(Level::rtl()),
            BaseDirection::Auto => None,
        };
        let isolates = valid_isolates(text, &style.isolates);
        let bidi = analyze(text, base_level, &isolates);
        let faces: Vec<_> = fonts.fonts().iter().map(|f| f.face()).collect();
        let language = style
            .language
            .as_deref()
            .and_then(|l| Language::from_str(l).ok());

        // 1. Choose a font per character. Stay with the previous font while it
        //    covers the text, so marks and spaces do not split runs.
        let mut missing = Vec::new();
        let mut char_fonts = Vec::with_capacity(text.len());
        let mut prev: Option<usize> = None;
        for (i, c) in text.char_indices() {
            let covers = |f: usize| faces[f].glyph_index(c).is_some();
            let font = match prev {
                Some(p) if covers(p) => p,
                _ => match (0..faces.len()).find(|&f| covers(f)) {
                    Some(f) => f,
                    None => {
                        if !c.is_control() && !missing.contains(&c) {
                            missing.push(c);
                        }
                        prev.unwrap_or(0)
                    }
                },
            };
            char_fonts.push((i, font));
            prev = Some(font);
        }

        // 2. Split into runs of equal bidi level and font.
        let mut runs: Vec<Run> = Vec::new();
        for (idx, &(i, font)) in char_fonts.iter().enumerate() {
            let level = bidi.levels[i];
            let end = char_fonts.get(idx + 1).map_or(text.len(), |&(j, _)| j);
            match runs.last_mut() {
                Some(r) if r.level == level && r.font == font => r.range.end = end,
                _ => runs.push(Run {
                    range: i..end,
                    level,
                    font,
                    glyphs: Vec::new(),
                }),
            }
        }

        // 3. Shape each run.
        for run in &mut runs {
            let font = fonts.get(run.font);
            let upem = font.units_per_em();
            let mut buffer = UnicodeBuffer::new();
            buffer.push_str(&text[run.range.clone()]);
            buffer.set_direction(if run.level.is_rtl() {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            });
            if let Some(lang) = &language {
                buffer.set_language(lang.clone());
            }
            buffer.guess_segment_properties();
            let out = rustybuzz::shape(&faces[run.font], &[], buffer);
            run.glyphs = out
                .glyph_infos()
                .iter()
                .zip(out.glyph_positions())
                .map(|(info, pos)| ShapedGlyph {
                    id: info.glyph_id as u16,
                    cluster: run.range.start + info.cluster as usize,
                    advance: scale(pos.x_advance, style.size, upem),
                    x_offset: scale(pos.x_offset, style.size, upem),
                    y_offset: scale(pos.y_offset, style.size, upem),
                })
                .collect();
        }

        // 4. Tables for fast measuring and cluster mapping.
        let mut per_byte = vec![0i64; text.len() + 1];
        for g in runs.iter().flat_map(|r| &r.glyphs) {
            per_byte[g.cluster] += g.advance as i64;
        }
        let mut advance_prefix = vec![0i64; text.len() + 1];
        for i in 0..text.len() {
            advance_prefix[i + 1] = advance_prefix[i] + per_byte[i];
        }
        // Entry `i` holds the index of the character starting at byte `i`.
        let mut char_index = vec![0u32; text.len() + 1];
        for (n, (i, _)) in text.char_indices().enumerate() {
            char_index[i] = n as u32;
        }
        char_index[text.len()] = text.chars().count() as u32;

        Ok(Paragraph {
            fonts,
            text: text.to_owned(),
            size: style.size,
            para_level: bidi.paragraph_level,
            isolates,
            runs,
            advance_prefix,
            char_index,
            missing,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The font stack this paragraph was shaped with.
    pub fn fonts(&self) -> &'f FontStack {
        self.fonts
    }

    /// Whether the paragraph's base direction is right-to-left.
    pub fn is_rtl(&self) -> bool {
        self.para_level.is_rtl()
    }

    /// Characters no font in the stack could draw.
    pub fn missing_chars(&self) -> &[char] {
        &self.missing
    }

    /// Character index (Unicode scalar values) of a byte offset.
    pub fn char_index(&self, byte: usize) -> usize {
        self.char_index[byte] as usize
    }

    /// Width in tu of the text in `range` when laid out on one line.
    pub fn width(&self, range: Range<usize>) -> i32 {
        (self.advance_prefix[range.end] - self.advance_prefix[range.start]) as i32
    }

    /// End of `range` without trailing whitespace.
    fn trim_end(&self, range: Range<usize>) -> usize {
        let s = &self.text[range.clone()];
        range.start + s.trim_end().len()
    }

    /// Breaks the paragraph into lines no wider than `max_width` tu, at
    /// UAX #14 break opportunities. A word wider than a whole line gets a
    /// line of its own and overflows.
    pub fn break_lines(&self, max_width: i32) -> Vec<Line> {
        let text = &self.text;
        let bidi = analyze(text, Some(self.para_level), &self.isolates);
        let breaks: Vec<(usize, BreakOpportunity)> = linebreaks(text).collect();

        let mut lines = Vec::new();
        let mut start = 0;
        let mut last_fit: Option<usize> = None;
        let mut i = 0;
        while i < breaks.len() {
            let (pos, opportunity) = breaks[i];
            let fits = self.width(start..self.trim_end(start..pos)) <= max_width;
            if fits || last_fit.is_none() {
                if opportunity == BreakOpportunity::Mandatory || !fits {
                    if pos > start || lines.is_empty() {
                        lines.push(self.make_line(&bidi, start..pos));
                    }
                    start = pos;
                    last_fit = None;
                } else {
                    last_fit = Some(pos);
                }
                i += 1;
            } else {
                let end = last_fit.take().unwrap();
                lines.push(self.make_line(&bidi, start..end));
                start = end;
            }
        }
        if lines.is_empty() {
            lines.push(self.make_line(&bidi, 0..0));
        }
        lines
    }

    fn make_line(&self, bidi: &ParagraphBidiInfo, range: Range<usize>) -> Line {
        let content = range.start..self.trim_end(range.clone());
        let mut glyphs = Vec::new();
        let mut used_fonts = Vec::new();
        let mut pen = 0i32;

        if !content.is_empty() {
            let (levels, visual_runs) = bidi.visual_runs(range.clone());
            for vrun in visual_runs {
                let rtl = levels[vrun.start].is_rtl();
                let lo = vrun.start.max(content.start);
                let hi = vrun.end.min(content.end);
                if lo >= hi {
                    continue;
                }
                let pieces: Vec<&Run> = self
                    .runs
                    .iter()
                    .filter(|r| r.range.start < hi && r.range.end > lo)
                    .collect();
                let ordered: Box<dyn Iterator<Item = &&Run>> = if rtl {
                    Box::new(pieces.iter().rev())
                } else {
                    Box::new(pieces.iter())
                };
                for run in ordered {
                    if !used_fonts.contains(&run.font) {
                        used_fonts.push(run.font);
                    }
                    for g in run.glyphs.iter().filter(|g| (lo..hi).contains(&g.cluster)) {
                        glyphs.push(PositionedGlyph {
                            font: run.font,
                            id: g.id,
                            x: pen + g.x_offset,
                            y: -g.y_offset,
                            advance: g.advance,
                            cluster: g.cluster,
                            rtl: run.level.is_rtl(),
                        });
                        pen += g.advance;
                    }
                }
            }
        }
        if used_fonts.is_empty() {
            used_fonts.push(0);
        }

        let metric = |f: fn(&crate::Font, i32) -> i32| {
            used_fonts
                .iter()
                .map(|&i| f(self.fonts.get(i), self.size))
                .max()
                .unwrap_or(0)
        };
        Line {
            range,
            content,
            glyphs,
            width: pen,
            ascent: metric(crate::Font::ascent),
            descent: metric(crate::Font::descent),
            line_gap: metric(crate::Font::line_gap),
        }
    }

    /// Splits a line into runs of one font, in the shape the `LAYT` chunk
    /// stores them.
    pub fn glyph_runs(&self, line: &Line) -> Vec<GlyphRun> {
        let mut runs: Vec<GlyphRun> = Vec::new();
        let mut prev_cluster = None;
        for g in &line.glyphs {
            let new_run = runs.last().is_none_or(|r| r.font != g.font);
            if new_run {
                runs.push(GlyphRun {
                    font: g.font,
                    x: g.x,
                    glyphs: Vec::new(),
                    clusters: Vec::new(),
                });
                prev_cluster = None;
            }
            let run = runs.last_mut().unwrap();
            if prev_cluster != Some(g.cluster) {
                run.clusters
                    .push((run.glyphs.len(), self.char_index(g.cluster)));
                prev_cluster = Some(g.cluster);
            }
            run.glyphs.push((g.id, g.x - run.x, g.y));
        }
        runs
    }
}

/// The isolates that can be used: sorted, not overlapping, on character
/// boundaries and not empty.
fn valid_isolates(text: &str, isolates: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for r in isolates {
        let ok = r.start < r.end
            && r.end <= text.len()
            && text.is_char_boundary(r.start)
            && text.is_char_boundary(r.end)
            && out.last().is_none_or(|last| last.end <= r.start);
        if ok {
            out.push(r.clone());
        }
    }
    out
}

/// Bidi analysis of `text` in which each of `isolates` is a first-strong
/// isolate. The levels are computed on a copy of the text with FSI and PDI
/// around each isolate and mapped back, so offsets into `text` (and with
/// them clusters and glyphs) do not change.
fn analyze<'t>(
    text: &'t str,
    base: Option<Level>,
    isolates: &[Range<usize>],
) -> ParagraphBidiInfo<'t> {
    let mut info = ParagraphBidiInfo::new(text, base);
    if isolates.is_empty() {
        return info;
    }
    const FSI: char = '\u{2068}';
    const PDI: char = '\u{2069}';
    let mut marked = String::with_capacity(text.len() + isolates.len() * 6);
    // Offset in `marked` of each byte of `text`.
    let mut at = Vec::with_capacity(text.len());
    let mut copy = |marked: &mut String, range: Range<usize>| {
        for b in range.clone() {
            at.push(marked.len() + (b - range.start));
        }
        marked.push_str(&text[range]);
    };
    let mut pos = 0;
    for r in isolates {
        copy(&mut marked, pos..r.start);
        marked.push(FSI);
        copy(&mut marked, r.clone());
        marked.push(PDI);
        pos = r.end;
    }
    copy(&mut marked, pos..text.len());
    let with = ParagraphBidiInfo::new(&marked, base);
    info.levels = at.iter().map(|&i| with.levels[i]).collect();
    info.paragraph_level = with.paragraph_level;
    info.is_pure_ltr = info.levels.iter().all(|l| l.is_ltr()) && with.paragraph_level.is_ltr();
    info
}
