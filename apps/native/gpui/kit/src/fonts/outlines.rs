//! Any face as a static TrueType one GPUI can be given: its letters' outlines at a weight, read
//! by `skrifa` through whatever axes it varies on, whether it holds them as TrueType's
//! curves or PostScript's (CFF), written as TrueType's with the shipped faces' own tables
//! (`super::assembled`). Glyphs keep their numbers, which the core sets words by.

use super::bounds::Bounded;
use super::{Glyph, Tables, assembled, point_bounds, tag, write_outline};
use skrifa::instance::Size;
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider};

/// How far the two-degree curves drawn for a three-degree one may be from it, in font units.
const OFF_BY: f32 = 0.4;
/// The tables the written face takes from the one read: what maps letters to glyphs and places
/// them. Hinting, colours and the axes go.
const KEPT: [&[u8; 4]; 9] = [
    b"cmap", b"head", b"hhea", b"OS/2", b"post", b"GSUB", b"GPOS", b"GDEF", b"kern",
];

type Point = (f32, f32);

/// One glyph's outline: its points, whether each is on the curve, and where each contour ends.
#[derive(Default)]
struct Outline {
    points: Vec<Point>,
    on: Vec<u8>,
    ends: Vec<usize>,
}

impl Outline {
    fn begins(&self) -> usize {
        self.ends.last().map_or(0, |end| end + 1)
    }

    fn add(&mut self, point: Point, on: bool) {
        self.points.push(point);
        self.on.push(u8::from(on));
    }

    fn last(&self) -> Point {
        *self.points.last().expect("a contour begins with a move")
    }

    /// How wide the first stroke is that a line across its middle meets, its curves taken by
    /// their points: a letter's stem, whatever serifs it stands on.
    fn first_stroke(&self) -> Option<f32> {
        let (low, high) = self
            .points
            .iter()
            .fold((f32::MAX, f32::MIN), |(low, high), &(_, y)| {
                (low.min(y), high.max(y))
            });
        // Off any point's own height, so each side is met once.
        let middle = (low + high) / 2.0 + 0.25;
        let mut met = Vec::new();
        let mut begins = 0;
        for &end in &self.ends {
            let contour = &self.points[begins..=end];
            let before = contour.iter().cycle().skip(contour.len() - 1);
            for (&(x, y), &(from_x, from_y)) in contour.iter().zip(before) {
                if (from_y < middle) != (y < middle) {
                    met.push(from_x + (x - from_x) * (middle - from_y) / (y - from_y));
                }
            }
            begins = end + 1;
        }
        met.sort_by(f32::total_cmp);
        Some(met.get(1)? - met.first()?)
    }
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.add((x, y), true);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.add((x, y), true);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.add((x1, y1), false);
        self.add((x, y), true);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        for (control, end) in quadratics([self.last(), (x1, y1), (x2, y2), (x, y)]) {
            self.add(control, false);
            self.add(end, true);
        }
    }

    /// A contour closes on its first point without saying it again.
    fn close(&mut self) {
        let begins = self.begins();
        if self.points.len() > begins + 1 && self.points.last() == self.points.get(begins) {
            self.points.pop();
            self.on.pop();
        }
        if self.points.len() > begins + 1 {
            self.ends.push(self.points.len() - 1);
        } else {
            self.points.truncate(begins);
            self.on.truncate(begins);
        }
    }
}

/// The three-degree curve through `[from, first, second, to]` as as many of two degrees as keep
/// within `OFF_BY` of it, each its control point and its end.
fn quadratics([from, first, second, to]: [Point; 4]) -> Vec<(Point, Point)> {
    let along = |of: fn(Point) -> f32| of(from) - 3.0 * of(first) + 3.0 * of(second) - of(to);
    let bend = along(|at| at.0).hypot(along(|at| at.1));
    // A curve cut in n is off by √3⁄36 of its bend over n³.
    let count = (bend * 3.0_f32.sqrt() / 36.0 / OFF_BY)
        .cbrt()
        .ceil()
        .max(1.0);
    let at = |t: f32| {
        let u = 1.0 - t;
        let mix = |of: fn(Point) -> f32| {
            u * u * u * of(from)
                + 3.0 * u * u * t * of(first)
                + 3.0 * u * t * t * of(second)
                + t * t * t * of(to)
        };
        (mix(|at| at.0), mix(|at| at.1))
    };
    let slope = |t: f32| {
        let u = 1.0 - t;
        let mix = |of: fn(Point) -> f32| {
            3.0 * u * u * (of(first) - of(from))
                + 6.0 * u * t * (of(second) - of(first))
                + 3.0 * t * t * (of(to) - of(second))
        };
        (mix(|at| at.0), mix(|at| at.1))
    };
    let step = 1.0 / count;
    (0..count as usize)
        .map(|index| {
            let (begin, end) = (index as f32 * step, (index + 1) as f32 * step);
            let (a, b, da, db) = (at(begin), at(end), slope(begin), slope(end));
            // The middle of the controls either end's slope asks for.
            let control = (
                (a.0 + b.0) / 2.0 + (da.0 - db.0) * step / 4.0,
                (a.1 + b.1) / 2.0 + (da.1 - db.1) * step / 4.0,
            );
            (control, if index + 1 == count as usize { to } else { b })
        })
        .collect()
}

/// A face's outlines and advances at one weight.
pub struct Outlines {
    tables: Tables,
    glyphs: Vec<(Outline, u16)>,
    weight: f32,
    /// How wide the stem of the lowercase l is, in ems, if it has one.
    pub stem: Option<f64>,
}

impl Outlines {
    /// Those of the OpenType `file`, whose tables are `tables`, at `weight` or as near as it has.
    /// `None` for a file that is no face, one whose letters are pictures, or one that asks for more
    /// drawing than a font needs (`bounds`).
    pub fn read(file: &[u8], tables: &Tables, weight: f32) -> Option<Self> {
        let face = FontRef::new(file).ok()?;
        // A face that varies on other axes is taken at its own place on them.
        let at = face.axes().location([("wght", weight)]);
        let metrics = face.glyph_metrics(Size::unscaled(), &at);
        let mut drawn = Bounded::of(&face, at.coords())?;
        let glyphs = (0..metrics.glyph_count())
            .map(|glyph| {
                let glyph = GlyphId::new(glyph);
                let mut outline = Outline::default();
                if let Some(glyph) = drawn.glyph(glyph).ok()? {
                    let plain = DrawSettings::unhinted(Size::unscaled(), &at);
                    if glyph.draw(plain, &mut outline).is_err() {
                        outline = Outline::default();
                    }
                }
                outline.close();
                drawn.drew(outline.points.len()).ok()?;
                let advance = metrics.advance_width(glyph).unwrap_or(0.0);
                Some((outline, advance.round() as u16))
            })
            .collect::<Option<Vec<(Outline, u16)>>>()?;
        let letters = face.charmap();
        let letter = |of: char| glyphs.get(letters.map(of)?.to_u32() as usize);
        if letter('a')?.0.ends.is_empty() {
            return None;
        }
        let stem = letter('l').and_then(|(outline, _)| outline.first_stroke());
        let em = face.head().ok()?.units_per_em();
        let kept = KEPT.map(tag);
        Some(Self {
            tables: tables
                .iter()
                .filter(|(name, _)| kept.contains(name))
                .map(|(name, data)| (*name, data.clone()))
                .collect(),
            glyphs,
            weight,
            stem: stem.map(|stem| f64::from(stem) / f64::from(em)),
        })
    }

    /// The face they make, in `family` as its `style`, sheared by `slant` (`super::instance`).
    pub fn face(&self, family: &str, style: &str, slant: f32) -> Vec<u8> {
        let glyphs: Vec<Glyph> = self
            .glyphs
            .iter()
            .map(|(outline, advance)| glyph(outline, *advance, slant))
            .collect();
        let most = |of: fn(&Outline) -> usize| {
            let counts = self.glyphs.iter().map(|(outline, _)| of(outline));
            counts.max().unwrap_or(0) as u16
        };
        let mut out = self.tables.clone();
        // Version 1.0, no composite glyphs and no instructions: only its points and contours.
        let mut maxp = 0x0001_0000_u32.to_be_bytes().to_vec();
        for value in [
            self.glyphs.len() as u16,
            most(|outline| outline.points.len()),
            most(|outline| outline.ends.len()),
            0,
            0,
            2,
        ] {
            maxp.extend(value.to_be_bytes());
        }
        maxp.resize(32, 0);
        out.insert(tag(b"maxp"), maxp);
        super::write(&assembled(out, &glyphs, self.weight, family, style, slant))
    }
}

fn glyph(outline: &Outline, advance: u16, slant: f32) -> Glyph {
    if outline.ends.is_empty() {
        return Glyph {
            bytes: Vec::new(),
            advance,
            lsb: 0,
        };
    }
    let points: Vec<(i32, i32)> = outline
        .points
        .iter()
        .map(|&(x, y)| ((x + slant * y).round() as i32, y.round() as i32))
        .collect();
    let bounds = point_bounds(&points);
    Glyph {
        bytes: write_outline(&outline.ends, &outline.on, &points, bounds),
        advance,
        lsb: bounds[0] as i16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The place on the two-degree curve from `a` by `control` to `b` at `t`.
    fn on_quadratic(a: Point, control: Point, b: Point, t: f32) -> Point {
        let u = 1.0 - t;
        let mix = |a: f32, c: f32, b: f32| u * u * a + 2.0 * u * t * c + t * t * b;
        (mix(a.0, control.0, b.0), mix(a.1, control.1, b.1))
    }

    /// A quarter of a circle as PostScript draws it stays a quarter of a circle.
    #[test]
    fn a_curve_of_three_degrees_is_drawn_within_half_a_unit() {
        let bend = 552.285;
        let cubic = [(1000.0, 0.0), (1000.0, bend), (bend, 1000.0), (0.0, 1000.0)];
        let parts = quadratics(cubic);
        assert!((2..=6).contains(&parts.len()), "{}", parts.len());
        let mut from = cubic[0];
        for (control, end) in parts {
            for step in 0..=8 {
                let (x, y) = on_quadratic(from, control, end, step as f32 / 8.0);
                assert!((x.hypot(y) - 1000.0).abs() < 1.0, "{x} {y}");
            }
            from = end;
        }
        assert_eq!(from, cubic[3]);
        // A straight one is one.
        let straight = [(0.0, 0.0), (10.0, 10.0), (20.0, 20.0), (30.0, 30.0)];
        assert_eq!(quadratics(straight).len(), 1);
    }

    #[test]
    fn a_stem_is_measured_between_its_serifs() {
        let mut l = Outline::default();
        l.move_to(0.0, 0.0);
        for (x, y) in [
            (300.0, 0.0),
            (300.0, 20.0),
            (190.0, 20.0),
            (190.0, 700.0),
            (30.0, 660.0),
            (110.0, 640.0),
            (110.0, 20.0),
            (0.0, 20.0),
        ] {
            l.line_to(x, y);
        }
        l.close();
        assert_eq!(l.first_stroke(), Some(80.0));
        assert_eq!(Outline::default().first_stroke(), None);
    }

    #[test]
    fn a_contour_closes_on_its_first_point_and_a_lone_point_is_none() {
        let mut outline = Outline::default();
        outline.move_to(5.0, 5.0);
        outline.move_to(0.0, 0.0);
        outline.line_to(10.0, 0.0);
        outline.line_to(10.0, 10.0);
        outline.line_to(0.0, 0.0);
        outline.close();
        assert_eq!(outline.points, [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        assert_eq!(outline.ends, [2]);
    }
}
