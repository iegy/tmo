// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Vector paths (spec §4.3, `path` items, and §4.2, `drawing` blocks).
//!
//! Path data is a small, strict subset of SVG path data: the absolute
//! commands `M x y`, `L x y`, `C x1 y1 x2 y2 x y`, `Q x1 y1 x y` and `Z`,
//! with integer coordinates in tu (1/100 pt), y downward. Each command
//! letter is written once per segment; numbers are separated by spaces or
//! commas. That is enough for any outline, and simple to check and to
//! turn into PDF or SVG.

use std::fmt::Write as _;

/// The most segments one path may have.
pub const MAX_SEGMENTS: usize = 100_000;

/// One segment of a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seg {
    Move(i32, i32),
    Line(i32, i32),
    Cubic(i32, i32, i32, i32, i32, i32),
    Quad(i32, i32, i32, i32),
    Close,
}

/// A parsed path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Path {
    pub segs: Vec<Seg>,
}

impl Path {
    /// Parses path data. It must start with `M` and have at least one
    /// segment.
    pub fn parse(d: &str) -> Result<Path, String> {
        let mut tokens = d
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .peekable();
        let mut segs = Vec::new();
        let num = |tokens: &mut std::iter::Peekable<_>| -> Result<i32, String> {
            let t: &str = tokens.next().ok_or("a command is missing numbers")?;
            t.parse::<i32>()
                .ok()
                .filter(|n| n.unsigned_abs() <= 1 << 30)
                .ok_or_else(|| format!("`{t}` is not a whole number in range"))
        };
        while let Some(cmd) = tokens.next() {
            let seg = match cmd {
                "M" => Seg::Move(num(&mut tokens)?, num(&mut tokens)?),
                "L" => Seg::Line(num(&mut tokens)?, num(&mut tokens)?),
                "C" => Seg::Cubic(
                    num(&mut tokens)?,
                    num(&mut tokens)?,
                    num(&mut tokens)?,
                    num(&mut tokens)?,
                    num(&mut tokens)?,
                    num(&mut tokens)?,
                ),
                "Q" => Seg::Quad(
                    num(&mut tokens)?,
                    num(&mut tokens)?,
                    num(&mut tokens)?,
                    num(&mut tokens)?,
                ),
                "Z" => Seg::Close,
                other => return Err(format!("`{other}` is not a path command (M L C Q Z)")),
            };
            if segs.is_empty() && !matches!(seg, Seg::Move(..)) {
                return Err("a path must start with M".into());
            }
            segs.push(seg);
            if segs.len() > MAX_SEGMENTS {
                return Err(format!("a path may have at most {MAX_SEGMENTS} segments"));
            }
        }
        if segs.is_empty() {
            return Err("a path is empty".into());
        }
        Ok(Path { segs })
    }

    /// Path data in the canonical form.
    pub fn to_data(&self) -> String {
        let mut out = String::new();
        for s in &self.segs {
            if !out.is_empty() {
                out.push(' ');
            }
            let _ = match *s {
                Seg::Move(x, y) => write!(out, "M {x} {y}"),
                Seg::Line(x, y) => write!(out, "L {x} {y}"),
                Seg::Cubic(a, b, c, d, x, y) => write!(out, "C {a} {b} {c} {d} {x} {y}"),
                Seg::Quad(a, b, x, y) => write!(out, "Q {a} {b} {x} {y}"),
                Seg::Close => write!(out, "Z"),
            };
        }
        out
    }

    /// Applies `x' = x * num / den + dx` (and the same for y) to every
    /// point.
    pub fn transform(&self, num: i64, den: i64, dx: i32, dy: i32) -> Path {
        let den = den.max(1);
        let f = |v: i32, d: i32| (i64::from(v) * num / den) as i32 + d;
        let p = |x: i32, y: i32| (f(x, dx), f(y, dy));
        let segs = self
            .segs
            .iter()
            .map(|s| match *s {
                Seg::Move(x, y) => {
                    let (x, y) = p(x, y);
                    Seg::Move(x, y)
                }
                Seg::Line(x, y) => {
                    let (x, y) = p(x, y);
                    Seg::Line(x, y)
                }
                Seg::Cubic(a, b, c, d, x, y) => {
                    let ((a, b), (c, d), (x, y)) = (p(a, b), p(c, d), p(x, y));
                    Seg::Cubic(a, b, c, d, x, y)
                }
                Seg::Quad(a, b, x, y) => {
                    let ((a, b), (x, y)) = (p(a, b), p(x, y));
                    Seg::Quad(a, b, x, y)
                }
                Seg::Close => Seg::Close,
            })
            .collect();
        Path { segs }
    }

    /// The same path with quadratic segments raised to cubic ones (PDF has
    /// no quadratic curves).
    pub fn cubic(&self) -> Path {
        let mut cur = (0, 0);
        let mut start = (0, 0);
        let mut segs = Vec::with_capacity(self.segs.len());
        for s in &self.segs {
            let s = match *s {
                Seg::Quad(qx, qy, x, y) => {
                    let c1 = (cur.0 + 2 * (qx - cur.0) / 3, cur.1 + 2 * (qy - cur.1) / 3);
                    let c2 = (x + 2 * (qx - x) / 3, y + 2 * (qy - y) / 3);
                    Seg::Cubic(c1.0, c1.1, c2.0, c2.1, x, y)
                }
                other => other,
            };
            cur = match s {
                Seg::Move(x, y) => {
                    start = (x, y);
                    (x, y)
                }
                Seg::Line(x, y) | Seg::Cubic(_, _, _, _, x, y) | Seg::Quad(_, _, x, y) => (x, y),
                Seg::Close => start,
            };
            segs.push(s);
        }
        Path { segs }
    }

    /// The bounding box of the points (control points included):
    /// `(min_x, min_y, max_x, max_y)`.
    pub fn bounds(&self) -> Option<(i32, i32, i32, i32)> {
        let mut b: Option<(i32, i32, i32, i32)> = None;
        let mut add = |x: i32, y: i32| {
            b = Some(match b {
                None => (x, y, x, y),
                Some((a, c, d, e)) => (a.min(x), c.min(y), d.max(x), e.max(y)),
            });
        };
        for s in &self.segs {
            match *s {
                Seg::Move(x, y) | Seg::Line(x, y) => add(x, y),
                Seg::Cubic(a, b2, c, d, x, y) => {
                    add(a, b2);
                    add(c, d);
                    add(x, y);
                }
                Seg::Quad(a, b2, x, y) => {
                    add(a, b2);
                    add(x, y);
                }
                Seg::Close => {}
            }
        }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_writes_back() {
        let p = Path::parse("M 0 0 L 100,0 C 1 2 3 4 5 6 Q 7 8 9 10 Z").unwrap();
        assert_eq!(p.segs.len(), 5);
        assert_eq!(p.to_data(), "M 0 0 L 100 0 C 1 2 3 4 5 6 Q 7 8 9 10 Z");
        assert_eq!(Path::parse(&p.to_data()).unwrap(), p);
    }

    #[test]
    fn refuses_what_it_does_not_define() {
        for bad in [
            "",
            "L 0 0",
            "M 0",
            "M 0 0 l 1 1",
            "M 0 0 A 1 1 0 0 0 1 1",
            "M 0.5 0",
            "M 0 0 L 1e3 0",
            "M 99999999999 0",
            "M0 0",
        ] {
            assert!(Path::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn transforms_and_raises_quadratics() {
        let p = Path::parse("M 0 0 Q 30 30 60 0").unwrap();
        assert_eq!(p.transform(2, 1, 10, 0).to_data(), "M 10 0 Q 70 60 130 0");
        assert_eq!(p.cubic().to_data(), "M 0 0 C 20 20 40 20 60 0");
        assert_eq!(p.bounds(), Some((0, 0, 60, 30)));
    }
}
