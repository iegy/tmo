// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! SVG drawings to TMO `drawing` blocks.
//!
//! The shapes come across: `path` (all commands, arcs as curves), `rect`
//! (rounded corners too), `circle`, `ellipse`, `line`, `polyline` and
//! `polygon`, inside nested `g` and `svg` elements with `transform`s, with
//! their fill, stroke, line width, fill rule and opacity, from attributes
//! or the `style` attribute. Text, pictures, gradients, patterns, filters,
//! masks and clipping are left out: a gradient fill becomes its first
//! stop's colour, or grey. Nothing in the SVG is fetched or run.

use tmo_core::model::Shape;
use tmo_core::path::{Path, Seg};

/// 1 CSS px = 75 tu.
const PX: f64 = 75.0;
/// The most shapes taken from one drawing.
const MAX_SHAPES: usize = 20_000;

/// A drawing: its size in tu and its shapes.
#[derive(Debug)]
pub struct Drawing {
    pub width: i32,
    pub height: i32,
    pub shapes: Vec<Shape>,
    /// Its description: `aria-label`, or the text of its `title`.
    pub title: Option<String>,
}

/// An affine transform `[a b c d e f]`, as in SVG.
#[derive(Clone, Copy, Debug)]
struct Tf([f64; 6]);

impl Tf {
    const ID: Tf = Tf([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn then(self, o: Tf) -> Tf {
        // self applied after o: self × o.
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = o.0;
        Tf([
            a * a2 + c * b2,
            b * a2 + d * b2,
            a * c2 + c * d2,
            b * c2 + d * d2,
            a * e2 + c * f2 + e,
            b * e2 + d * f2 + f,
        ])
    }

    fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// The average scale, for line widths.
    fn scale(&self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        ((a * d - b * c).abs()).sqrt()
    }
}

/// Paint settings inherited down the tree.
#[derive(Clone, Debug)]
struct Paint {
    fill: Option<String>,
    stroke: Option<String>,
    width: f64,
    even_odd: bool,
    opacity: f64,
    fill_opacity: f64,
    stroke_opacity: f64,
    color: String,
}

impl Default for Paint {
    fn default() -> Self {
        Paint {
            fill: Some("#000000".into()),
            stroke: None,
            width: 1.0,
            even_odd: false,
            opacity: 1.0,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            color: "#000000".into(),
        }
    }
}

/// Converts SVG markup. `None` when it is not SVG or draws nothing.
pub fn to_drawing(svg: &str) -> Option<Drawing> {
    let doc = roxmltree::Document::parse(svg).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return None;
    }
    let (w, h, view) = viewport(root)?;
    let (width, height) = ((w * PX).round() as i32, (h * PX).round() as i32);
    if width <= 0 || height <= 0 {
        return None;
    }
    let mut out = Vec::new();
    let tf = Tf([PX, 0.0, 0.0, PX, 0.0, 0.0]).then(view);
    walk(root, tf, &Paint::default(), &mut out, 0);
    let title = root
        .attribute("aria-label")
        .map(str::to_string)
        .or_else(|| {
            root.children()
                .find(|c| c.tag_name().name() == "title")
                .and_then(|t| t.text())
                .map(str::to_string)
        })
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty());
    (!out.is_empty()).then_some(Drawing {
        width,
        height,
        shapes: out,
        title,
    })
}

/// The size in px of an `svg` element and the transform from its user
/// space (its `viewBox`) to that size.
fn viewport(el: roxmltree::Node) -> Option<(f64, f64, Tf)> {
    let vb: Option<Vec<f64>> = el.attribute("viewBox").map(numbers);
    let vb = vb.filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0);
    let w = el.attribute("width").and_then(length);
    let h = el.attribute("height").and_then(length);
    let (w, h) = match (w, h, &vb) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some(v)) => (w, w * v[3] / v[2]),
        (None, Some(h), Some(v)) => (h * v[2] / v[3], h),
        (None, None, Some(v)) => (v[2], v[3]),
        _ => (300.0, 150.0),
    };
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 || w > 1e5 || h > 1e5 {
        return None;
    }
    let tf = match vb {
        // preserveAspectRatio="xMidYMid meet", the default.
        Some(v) => {
            let s = (w / v[2]).min(h / v[3]);
            let dx = (w - v[2] * s) / 2.0 - v[0] * s;
            let dy = (h - v[3] * s) / 2.0 - v[1] * s;
            Tf([s, 0.0, 0.0, s, dx, dy])
        }
        None => Tf::ID,
    };
    Some((w, h, tf))
}

fn walk(el: roxmltree::Node, tf: Tf, inherited: &Paint, out: &mut Vec<Shape>, depth: usize) {
    if depth > 64 || out.len() >= MAX_SHAPES {
        return;
    }
    let mut paint = inherited.clone();
    read_paint(el, &mut paint);
    if style_value(el, "display").as_deref() == Some("none")
        || style_value(el, "visibility").as_deref() == Some("hidden")
    {
        return;
    }
    let tf = match el.attribute("transform") {
        Some(t) => tf.then(transform(t)),
        None => tf,
    };
    let name = el.tag_name().name();
    match name {
        "svg" if depth > 0 => {
            let x = el.attribute("x").and_then(length).unwrap_or(0.0);
            let y = el.attribute("y").and_then(length).unwrap_or(0.0);
            if let Some((_, _, view)) = viewport(el) {
                let tf = tf.then(Tf([1.0, 0.0, 0.0, 1.0, x, y])).then(view);
                children(el, tf, &paint, out, depth);
            }
        }
        "svg" | "g" | "a" | "switch" => children(el, tf, &paint, out, depth),
        // Definitions are only drawn through `use`, which is left out.
        "defs" | "symbol" | "clipPath" | "mask" | "pattern" | "marker" | "style" | "script"
        | "text" | "image" | "foreignObject" => {}
        _ => {
            if let Some(path) = geometry(el) {
                if let Some(shape) = shape(&path, tf, &paint) {
                    out.push(shape);
                }
            }
        }
    }
}

fn children(el: roxmltree::Node, tf: Tf, paint: &Paint, out: &mut Vec<Shape>, depth: usize) {
    for c in el.children().filter(|c| c.is_element()) {
        walk(c, tf, paint, out, depth + 1);
    }
}

/// A shape's outline in user space, as absolute segments in f64.
#[derive(Clone, Copy, Debug)]
enum F {
    M(f64, f64),
    L(f64, f64),
    C(f64, f64, f64, f64, f64, f64),
    Z,
}

fn attr(el: roxmltree::Node, name: &str) -> f64 {
    el.attribute(name).and_then(length).unwrap_or(0.0)
}

fn geometry(el: roxmltree::Node) -> Option<Vec<F>> {
    let k = 0.552_284_75; // Circle as four cubic curves.
    let ellipse = |cx: f64, cy: f64, rx: f64, ry: f64| {
        if rx <= 0.0 || ry <= 0.0 {
            return None;
        }
        let (ox, oy) = (rx * k, ry * k);
        Some(vec![
            F::M(cx + rx, cy),
            F::C(cx + rx, cy + oy, cx + ox, cy + ry, cx, cy + ry),
            F::C(cx - ox, cy + ry, cx - rx, cy + oy, cx - rx, cy),
            F::C(cx - rx, cy - oy, cx - ox, cy - ry, cx, cy - ry),
            F::C(cx + ox, cy - ry, cx + rx, cy - oy, cx + rx, cy),
            F::Z,
        ])
    };
    match el.tag_name().name() {
        "path" => parse_path(el.attribute("d")?),
        "rect" => {
            let (x, y, w, h) = (
                attr(el, "x"),
                attr(el, "y"),
                attr(el, "width"),
                attr(el, "height"),
            );
            if w <= 0.0 || h <= 0.0 {
                return None;
            }
            let rx0 = el.attribute("rx").and_then(length);
            let ry0 = el.attribute("ry").and_then(length);
            let rx = rx0.or(ry0).unwrap_or(0.0).clamp(0.0, w / 2.0);
            let ry = ry0.or(rx0).unwrap_or(0.0).clamp(0.0, h / 2.0);
            if rx == 0.0 || ry == 0.0 {
                return Some(vec![
                    F::M(x, y),
                    F::L(x + w, y),
                    F::L(x + w, y + h),
                    F::L(x, y + h),
                    F::Z,
                ]);
            }
            let (ox, oy) = (rx * (1.0 - k), ry * (1.0 - k));
            Some(vec![
                F::M(x + rx, y),
                F::L(x + w - rx, y),
                F::C(x + w - ox, y, x + w, y + oy, x + w, y + ry),
                F::L(x + w, y + h - ry),
                F::C(x + w, y + h - oy, x + w - ox, y + h, x + w - rx, y + h),
                F::L(x + rx, y + h),
                F::C(x + ox, y + h, x, y + h - oy, x, y + h - ry),
                F::L(x, y + ry),
                F::C(x, y + oy, x + ox, y, x + rx, y),
                F::Z,
            ])
        }
        "circle" => {
            let r = attr(el, "r");
            ellipse(attr(el, "cx"), attr(el, "cy"), r, r)
        }
        "ellipse" => ellipse(
            attr(el, "cx"),
            attr(el, "cy"),
            attr(el, "rx"),
            attr(el, "ry"),
        ),
        "line" => Some(vec![
            F::M(attr(el, "x1"), attr(el, "y1")),
            F::L(attr(el, "x2"), attr(el, "y2")),
        ]),
        name @ ("polyline" | "polygon") => {
            let n = numbers(el.attribute("points")?);
            if n.len() < 4 {
                return None;
            }
            let mut out: Vec<F> = n
                .chunks_exact(2)
                .enumerate()
                .map(|(i, p)| {
                    if i == 0 {
                        F::M(p[0], p[1])
                    } else {
                        F::L(p[0], p[1])
                    }
                })
                .collect();
            if name == "polygon" {
                out.push(F::Z);
            }
            Some(out)
        }
        _ => None,
    }
}

fn shape(path: &[F], tf: Tf, paint: &Paint) -> Option<Shape> {
    let alpha = |c: &Option<String>, o: f64| -> Option<String> {
        let c = c.as_ref()?;
        let a = (paint.opacity * o).clamp(0.0, 1.0);
        if a <= 0.0 {
            return None;
        }
        Some(if a < 1.0 {
            format!("{c}{:02X}", (a * 255.0).round() as u8)
        } else {
            c.clone()
        })
    };
    let fill = alpha(&paint.fill, paint.fill_opacity);
    let stroke = alpha(&paint.stroke, paint.stroke_opacity).filter(|_| paint.width > 0.0);
    if fill.is_none() && stroke.is_none() {
        return None;
    }
    let p = |x: f64, y: f64| {
        let (x, y) = tf.apply(x, y);
        (clamp(x), clamp(y))
    };
    let mut segs = Vec::with_capacity(path.len());
    for s in path {
        segs.push(match *s {
            F::M(x, y) => {
                let (x, y) = p(x, y);
                Seg::Move(x, y)
            }
            F::L(x, y) => {
                let (x, y) = p(x, y);
                Seg::Line(x, y)
            }
            F::C(a, b, c, d, x, y) => {
                let ((a, b), (c, d), (x, y)) = (p(a, b), p(c, d), p(x, y));
                Seg::Cubic(a, b, c, d, x, y)
            }
            F::Z => Seg::Close,
        });
    }
    if !matches!(segs.first(), Some(Seg::Move(..))) {
        return None;
    }
    let width = (paint.width * tf.scale()).round() as i32;
    Some(Shape {
        d: Path { segs }.to_data(),
        stroke_width: stroke.as_ref().map(|_| width.max(1)),
        fill,
        stroke,
        even_odd: paint.even_odd,
    })
}

fn clamp(v: f64) -> i32 {
    if v.is_finite() {
        v.round().clamp(-1e9, 1e9) as i32
    } else {
        0
    }
}

/// The value of a presentation property, from `style` or the attribute.
fn style_value(el: roxmltree::Node, name: &str) -> Option<String> {
    if let Some(style) = el.attribute("style") {
        for decl in style.split(';') {
            if let Some((k, v)) = decl.split_once(':') {
                if k.trim().eq_ignore_ascii_case(name) {
                    return Some(v.trim().trim_end_matches("!important").trim().to_string());
                }
            }
        }
    }
    el.attribute(name).map(|v| v.trim().to_string())
}

fn read_paint(el: roxmltree::Node, p: &mut Paint) {
    if let Some(c) = style_value(el, "color").and_then(|c| parse_color(&c, &p.color)) {
        p.color = c;
    }
    let paint = |v: &str, p: &Paint| -> Option<Option<String>> {
        let v = v.trim();
        if v.eq_ignore_ascii_case("none") || v.eq_ignore_ascii_case("transparent") {
            Some(None)
        } else if v.starts_with("url(") {
            // Gradients and patterns: a fallback colour, else grey.
            let fallback = v.split_once(')').map(|(_, f)| f.trim()).unwrap_or("");
            Some(Some(
                parse_color(fallback, &p.color).unwrap_or_else(|| "#808080".into()),
            ))
        } else {
            parse_color(v, &p.color).map(Some)
        }
    };
    if let Some(v) = style_value(el, "fill").and_then(|v| paint(&v, p)) {
        p.fill = v;
    }
    if let Some(v) = style_value(el, "stroke").and_then(|v| paint(&v, p)) {
        p.stroke = v;
    }
    if let Some(w) = style_value(el, "stroke-width").and_then(|v| length(&v)) {
        p.width = w.max(0.0);
    }
    if let Some(r) = style_value(el, "fill-rule") {
        p.even_odd = r == "evenodd";
    }
    let unit = |v: Option<String>| {
        v.and_then(|v| {
            let v = v.trim();
            match v.strip_suffix('%') {
                Some(n) => n.trim().parse::<f64>().ok().map(|n| n / 100.0),
                None => v.parse::<f64>().ok(),
            }
        })
        .filter(|n| n.is_finite())
        .map(|n| n.clamp(0.0, 1.0))
    };
    if let Some(o) = unit(style_value(el, "opacity")) {
        p.opacity *= o;
    }
    if let Some(o) = unit(style_value(el, "fill-opacity")) {
        p.fill_opacity = o;
    }
    if let Some(o) = unit(style_value(el, "stroke-opacity")) {
        p.stroke_opacity = o;
    }
}

/// `#RRGGBB` for a CSS colour.
fn parse_color(v: &str, current: &str) -> Option<String> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("currentcolor") {
        return Some(current.to_string());
    }
    if let Some(hex) = v.strip_prefix('#') {
        let h: Vec<u8> = hex.bytes().collect();
        if !h.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        let full = match h.len() {
            3 | 4 => h[..3].iter().flat_map(|&c| [c, c]).collect::<Vec<u8>>(),
            6 | 8 => h[..6].to_vec(),
            _ => return None,
        };
        return Some(format!("#{}", String::from_utf8(full).ok()?.to_uppercase()));
    }
    if let Some(args) = v
        .strip_prefix("rgb(")
        .or_else(|| v.strip_prefix("rgba("))
        .and_then(|a| a.strip_suffix(')'))
    {
        let parts: Vec<&str> = args
            .split([',', ' ', '/'])
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() < 3 {
            return None;
        }
        let mut rgb = [0u8; 3];
        for (i, p) in parts[..3].iter().enumerate() {
            let n = match p.strip_suffix('%') {
                Some(n) => n.parse::<f64>().ok()? * 2.55,
                None => p.parse::<f64>().ok()?,
            };
            rgb[i] = n.round().clamp(0.0, 255.0) as u8;
        }
        return Some(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]));
    }
    let named = match v.to_ascii_lowercase().as_str() {
        "black" => "#000000",
        "white" => "#FFFFFF",
        "red" => "#FF0000",
        "green" => "#008000",
        "lime" => "#00FF00",
        "blue" => "#0000FF",
        "yellow" => "#FFFF00",
        "orange" => "#FFA500",
        "purple" => "#800080",
        "gray" | "grey" => "#808080",
        "silver" => "#C0C0C0",
        "maroon" => "#800000",
        "navy" => "#000080",
        "teal" => "#008080",
        "olive" => "#808000",
        "aqua" | "cyan" => "#00FFFF",
        "fuchsia" | "magenta" => "#FF00FF",
        "brown" => "#A52A2A",
        "pink" => "#FFC0CB",
        "gold" => "#FFD700",
        "darkgray" | "darkgrey" => "#A9A9A9",
        "lightgray" | "lightgrey" => "#D3D3D3",
        _ => return None,
    };
    Some(named.to_string())
}

/// A length in px (`12`, `12px`, `9pt`, `1in`, `2cm`, `10mm`, `1em`).
fn length(v: &str) -> Option<f64> {
    let v = v.trim();
    let split = v
        .find(|c: char| c.is_ascii_alphabetic() || c == '%')
        .unwrap_or(v.len());
    let (n, unit) = v.split_at(split);
    let n: f64 = n.trim().parse().ok()?;
    let k = match unit.trim() {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "em" | "rem" => 16.0,
        _ => return None,
    };
    let px = n * k;
    px.is_finite().then_some(px)
}

/// The numbers in a list (`1,2 3-4.5e1`).
fn numbers(v: &str) -> Vec<f64> {
    let mut s = Scanner::new(v);
    let mut out = Vec::new();
    while let Some(n) = s.number() {
        out.push(n);
    }
    out
}

fn transform(v: &str) -> Tf {
    let mut tf = Tf::ID;
    let mut rest = v;
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim().trim_start_matches(',').trim();
        let Some(close) = rest[open..].find(')') else {
            break;
        };
        let args = numbers(&rest[open + 1..open + close]);
        let a = |i: usize| args.get(i).copied().unwrap_or(0.0);
        let t = match (name, args.len()) {
            ("matrix", 6) => Tf([a(0), a(1), a(2), a(3), a(4), a(5)]),
            ("translate", 1) => Tf([1.0, 0.0, 0.0, 1.0, a(0), 0.0]),
            ("translate", 2) => Tf([1.0, 0.0, 0.0, 1.0, a(0), a(1)]),
            ("scale", 1) => Tf([a(0), 0.0, 0.0, a(0), 0.0, 0.0]),
            ("scale", 2) => Tf([a(0), 0.0, 0.0, a(1), 0.0, 0.0]),
            ("rotate", 1 | 3) => {
                let (s, c) = a(0).to_radians().sin_cos();
                let r = Tf([c, s, -s, c, 0.0, 0.0]);
                if args.len() == 3 {
                    Tf([1.0, 0.0, 0.0, 1.0, a(1), a(2)]).then(r).then(Tf([
                        1.0,
                        0.0,
                        0.0,
                        1.0,
                        -a(1),
                        -a(2),
                    ]))
                } else {
                    r
                }
            }
            ("skewX", 1) => Tf([1.0, 0.0, a(0).to_radians().tan(), 1.0, 0.0, 0.0]),
            ("skewY", 1) => Tf([1.0, a(0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            _ => Tf::ID,
        };
        tf = tf.then(t);
        rest = &rest[open + close + 1..];
    }
    tf
}

struct Scanner<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Scanner<'a> {
    fn new(s: &'a str) -> Self {
        Scanner {
            b: s.as_bytes(),
            i: 0,
        }
    }

    fn skip(&mut self) {
        while self.i < self.b.len()
            && (self.b[self.i].is_ascii_whitespace() || self.b[self.i] == b',')
        {
            self.i += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.b.get(self.i)?;
        if c.is_ascii_alphabetic() && c != b'e' && c != b'E' {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<f64> {
        self.skip();
        let start = self.i;
        let mut j = self.i;
        if j < self.b.len() && matches!(self.b[j], b'+' | b'-') {
            j += 1;
        }
        let mut digits = false;
        while j < self.b.len() && self.b[j].is_ascii_digit() {
            j += 1;
            digits = true;
        }
        if j < self.b.len() && self.b[j] == b'.' {
            j += 1;
            while j < self.b.len() && self.b[j].is_ascii_digit() {
                j += 1;
                digits = true;
            }
        }
        if !digits {
            return None;
        }
        if j < self.b.len() && matches!(self.b[j], b'e' | b'E') {
            let mut k = j + 1;
            if k < self.b.len() && matches!(self.b[k], b'+' | b'-') {
                k += 1;
            }
            if k < self.b.len() && self.b[k].is_ascii_digit() {
                while k < self.b.len() && self.b[k].is_ascii_digit() {
                    k += 1;
                }
                j = k;
            }
        }
        self.i = j;
        std::str::from_utf8(&self.b[start..j])
            .ok()?
            .parse()
            .ok()
            .filter(|n: &f64| n.is_finite())
    }

    /// An arc flag: a single `0` or `1`, which may touch what follows.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let c = *self.b.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }
}

/// Full SVG path data to absolute moves, lines and cubic curves. Stops at
/// the first error, keeping what came before, as SVG does.
fn parse_path(d: &str) -> Option<Vec<F>> {
    let mut s = Scanner::new(d);
    let mut out = Vec::new();
    let (mut cx, mut cy) = (0.0, 0.0);
    let (mut sx, mut sy) = (0.0, 0.0);
    // The last control point, for S and T.
    let mut last_c: Option<(f64, f64)> = None;
    let mut last_q: Option<(f64, f64)> = None;
    let mut cmd = s.command()?;
    loop {
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        let upper = cmd.to_ascii_uppercase();
        let mut next_c = None;
        let mut next_q = None;
        let ok = (|| -> Option<()> {
            match upper {
                b'M' => {
                    let (x, y) = (s.number()? + ox, s.number()? + oy);
                    out.push(F::M(x, y));
                    (cx, cy, sx, sy) = (x, y, x, y);
                    // Further pairs are lines.
                    cmd = if rel { b'l' } else { b'L' };
                }
                b'L' => {
                    let (x, y) = (s.number()? + ox, s.number()? + oy);
                    out.push(F::L(x, y));
                    (cx, cy) = (x, y);
                }
                b'H' => {
                    let x = s.number()? + ox;
                    out.push(F::L(x, cy));
                    cx = x;
                }
                b'V' => {
                    let y = s.number()? + oy;
                    out.push(F::L(cx, y));
                    cy = y;
                }
                b'C' => {
                    let v = [
                        s.number()?,
                        s.number()?,
                        s.number()?,
                        s.number()?,
                        s.number()?,
                        s.number()?,
                    ];
                    let (x1, y1, x2, y2, x, y) = (
                        v[0] + ox,
                        v[1] + oy,
                        v[2] + ox,
                        v[3] + oy,
                        v[4] + ox,
                        v[5] + oy,
                    );
                    out.push(F::C(x1, y1, x2, y2, x, y));
                    next_c = Some((x2, y2));
                    (cx, cy) = (x, y);
                }
                b'S' => {
                    let v = [s.number()?, s.number()?, s.number()?, s.number()?];
                    let (x1, y1) = match last_c {
                        Some((px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                        None => (cx, cy),
                    };
                    let (x2, y2, x, y) = (v[0] + ox, v[1] + oy, v[2] + ox, v[3] + oy);
                    out.push(F::C(x1, y1, x2, y2, x, y));
                    next_c = Some((x2, y2));
                    (cx, cy) = (x, y);
                }
                b'Q' | b'T' => {
                    let (qx, qy) = if upper == b'Q' {
                        (s.number()? + ox, s.number()? + oy)
                    } else {
                        match last_q {
                            Some((px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                            None => (cx, cy),
                        }
                    };
                    let (x, y) = (s.number()? + ox, s.number()? + oy);
                    out.push(F::C(
                        cx + 2.0 / 3.0 * (qx - cx),
                        cy + 2.0 / 3.0 * (qy - cy),
                        x + 2.0 / 3.0 * (qx - x),
                        y + 2.0 / 3.0 * (qy - y),
                        x,
                        y,
                    ));
                    next_q = Some((qx, qy));
                    (cx, cy) = (x, y);
                }
                b'A' => {
                    let (rx, ry, rot) = (s.number()?, s.number()?, s.number()?);
                    let (large, sweep) = (s.flag()?, s.flag()?);
                    let (x, y) = (s.number()? + ox, s.number()? + oy);
                    arc(&mut out, (cx, cy), (rx, ry), rot, large, sweep, (x, y));
                    (cx, cy) = (x, y);
                }
                b'Z' => {
                    out.push(F::Z);
                    (cx, cy) = (sx, sy);
                }
                _ => return None,
            }
            Some(())
        })();
        if ok.is_none() || out.len() > 200_000 {
            break;
        }
        last_c = next_c;
        last_q = next_q;
        // Another command letter, or more numbers for the same command.
        let save = s.i;
        match s.command() {
            Some(c) => cmd = c,
            None => {
                s.i = save;
                s.skip();
                if s.i >= s.b.len() || upper == b'Z' {
                    break;
                }
                if upper == b'M' {
                    // `cmd` was already turned into L / l.
                } else {
                    cmd = if rel {
                        upper.to_ascii_lowercase()
                    } else {
                        upper
                    };
                }
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

/// An elliptical arc as cubic curves (SVG implementation notes, F.6).
fn arc(
    out: &mut Vec<F>,
    (x1, y1): (f64, f64),
    (rx, ry): (f64, f64),
    rot: f64,
    large: bool,
    sweep: bool,
    (x2, y2): (f64, f64),
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || (x1 == x2 && y1 == y2) {
        out.push(F::L(x2, y2));
        return;
    }
    let (sin, cos) = rot.to_radians().sin_cos();
    let (dx, dy) = ((x1 - x2) / 2.0, (y1 - y2) / 2.0);
    let x1p = cos * dx + sin * dy;
    let y1p = -sin * dx + cos * dy;
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let l = lambda.sqrt();
        rx *= l;
        ry *= l;
    }
    let num = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = if den == 0.0 { 0.0 } else { (num / den).sqrt() };
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1p / ry;
    let cyp = -coef * ry * x1p / rx;
    let cx = cos * cxp - sin * cyp + (x1 + x2) / 2.0;
    let cy = sin * cxp + cos * cyp + (y1 + y2) / 2.0;
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let t1 = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dt = angle(
        (x1p - cxp) / rx,
        (y1p - cyp) / ry,
        (-x1p - cxp) / rx,
        (-y1p - cyp) / ry,
    );
    if !sweep && dt > 0.0 {
        dt -= std::f64::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f64::consts::TAU;
    }
    let n = (dt.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let step = dt / n as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |t: f64| {
        let (st, ct) = t.sin_cos();
        let (ex, ey) = (rx * ct, ry * st);
        (cos * ex - sin * ey + cx, sin * ex + cos * ey + cy)
    };
    let deriv = |t: f64| {
        let (st, ct) = t.sin_cos();
        let (ex, ey) = (-rx * st, ry * ct);
        (cos * ex - sin * ey, sin * ex + cos * ey)
    };
    let mut t = t1;
    for i in 0..n {
        let t2 = t + step;
        let (p0, d0) = (point(t), deriv(t));
        let (p3, d3) = if i + 1 == n {
            ((x2, y2), deriv(t2))
        } else {
            (point(t2), deriv(t2))
        };
        out.push(F::C(
            p0.0 + k * d0.0,
            p0.1 + k * d0.1,
            p3.0 - k * d3.0,
            p3.1 - k * d3.1,
            p3.0,
            p3.1,
        ));
        t = t2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_paths_and_viewbox() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50" viewBox="0 0 200 100">
            <rect x="0" y="0" width="200" height="100" fill="#eee"/>
            <g transform="translate(10 10)" style="stroke: red; stroke-width: 2; fill: none">
              <path d="M0 0h20v20H0z m30 0 a10 10 0 1 0 20 0"/>
              <circle cx="100" cy="40" r="10" fill="blue" fill-opacity="0.5"/>
            </g>
            <text x="0" y="0">ignored</text>
          </svg>"##;
        let d = to_drawing(svg).unwrap();
        assert_eq!((d.width, d.height), (7500, 3750));
        assert_eq!(d.shapes.len(), 3);
        assert_eq!(d.shapes[0].fill.as_deref(), Some("#EEEEEE"));
        // viewBox halves everything: 200 user units → 100 px → 7500 tu.
        assert!(d.shapes[0].d.contains("L 7500 0"));
        let p = &d.shapes[1];
        assert_eq!(
            (p.fill.as_deref(), p.stroke.as_deref()),
            (None, Some("#FF0000"))
        );
        assert_eq!(p.stroke_width, Some(75));
        assert!(p.d.starts_with("M 375 375 L 1125 375"));
        assert_eq!(d.shapes[2].fill.as_deref(), Some("#0000FF80"));
        for s in &d.shapes {
            s.check().unwrap();
        }
    }

    #[test]
    fn not_svg_or_nothing_drawn() {
        assert!(to_drawing("<html/>").is_none());
        assert!(
            to_drawing("<svg xmlns='http://www.w3.org/2000/svg'><text>x</text></svg>").is_none()
        );
        assert!(to_drawing("<svg><!DOCTYPE x [<!ENTITY a 'b'>]></svg>").is_none());
    }

    #[test]
    fn path_syntax() {
        let p = parse_path("M10-20L30,40l1e1 0Q 0 0 5 5T10 10 C1 2 3 4 5 6s1 1 2 2z").unwrap();
        assert!(matches!(p[0], F::M(x, y) if x == 10.0 && y == -20.0));
        assert!(matches!(p[2], F::L(x, y) if x == 40.0 && y == 40.0));
        assert!(matches!(p.last(), Some(F::Z)));
        // A half circle ends where it should.
        let a = parse_path("M0 0 A 10 10 0 0 1 20 0").unwrap();
        assert!(
            matches!(a.last(), Some(F::C(.., x, y)) if (*x - 20.0).abs() < 1e-9 && y.abs() < 1e-9)
        );
    }
}
