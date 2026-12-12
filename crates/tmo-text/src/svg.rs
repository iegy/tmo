// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! SVG preview of shaped lines, for debugging and demos.
//!
//! This is not the TMO renderer (that is `tmo-render`); it only draws glyph
//! outlines so a person can check shaping, bidi and line breaking by eye.

use std::fmt::Write;

use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};

use crate::paragraph::{Line, Paragraph};

/// Horizontal alignment of lines in the preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// Right for RTL paragraphs, left for LTR ones.
    Start,
    End,
    Center,
}

struct PathSink {
    d: String,
    ox: f64,
    oy: f64,
    k: f64,
}

impl PathSink {
    fn pt(&mut self, x: f32, y: f32) {
        // Font units are y-up; SVG is y-down.
        let _ = write!(
            self.d,
            "{:.1} {:.1} ",
            self.ox + x as f64 * self.k,
            self.oy - y as f64 * self.k
        );
    }
}

impl OutlineBuilder for PathSink {
    fn move_to(&mut self, x: f32, y: f32) {
        self.d.push('M');
        self.pt(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.d.push('L');
        self.pt(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.d.push('Q');
        self.pt(x1, y1);
        self.pt(x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.d.push('C');
        self.pt(x1, y1);
        self.pt(x2, y2);
        self.pt(x, y);
    }
    fn close(&mut self) {
        self.d.push('Z');
    }
}

/// Draws `lines` of `para` into an SVG `max_width` tu wide.
/// One SVG unit is one point.
pub fn preview_svg(
    para: &Paragraph,
    lines: &[Line],
    max_width: i32,
    size: i32,
    align: Align,
) -> String {
    let margin = 1000; // 10 pt
    let total_h: i32 = lines.iter().map(Line::height).sum();
    let w = (max_width + 2 * margin) as f64 / 100.0;
    let h = (total_h + 2 * margin) as f64 / 100.0;
    let mut out = String::new();
    let _ = writeln!(
        out,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.1} {h:.1}" width="{w:.1}" height="{h:.1}">"##
    );
    let _ = writeln!(
        out,
        r##"<rect width="100%" height="100%" fill="#ffffff"/>"##
    );
    let _ = writeln!(
        out,
        r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="none" stroke="#d0d7de" stroke-dasharray="3 3"/>"##,
        margin as f64 / 100.0,
        margin as f64 / 100.0,
        max_width as f64 / 100.0,
        total_h as f64 / 100.0
    );

    let faces: Vec<_> = para.fonts().fonts().iter().map(|f| f.face()).collect();
    let mut baseline = margin;
    for line in lines {
        baseline += line.ascent;
        let start_x = match (align, para.is_rtl()) {
            (Align::Center, _) => (max_width - line.width) / 2,
            (Align::Start, true) | (Align::End, false) => max_width - line.width,
            _ => 0,
        };
        let mut d = String::new();
        for g in &line.glyphs {
            let face = &faces[g.font];
            let k = size as f64 / face.units_per_em() as f64 / 100.0;
            let mut sink = PathSink {
                d: String::new(),
                ox: (margin + start_x + g.x) as f64 / 100.0,
                oy: (baseline + g.y) as f64 / 100.0,
                k,
            };
            face.outline_glyph(GlyphId(g.id), &mut sink);
            d.push_str(&sink.d);
        }
        let _ = writeln!(out, r##"<path d="{d}" fill="#1f2328"/>"##);
        baseline += line.descent + line.line_gap;
    }
    out.push_str("</svg>\n");
    out
}
