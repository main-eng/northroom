//! The app's two bundled faces (Inter variable and Geist Mono, WOFF2), shaped and positioned the
//! way Core Text does it, so every shell on every platform measures text the same.
//!
//! Substitution matches Core Text via HarfRust: the font's `ccmp`, `locl` and `calt`, plus
//! `tnum` for tabular digits. Positions match Core Text exactly: an advance is the `hmtx`
//! advance plus `HVAR` at the weight, unrounded (weight normalized through `fvar` and `avar` in
//! floating point, then to 2.14 fixed point; region scalars in 16.16). Kerning is `GPOS` pairs
//! plus their variations, also unrounded. A fixed-pitch face (Geist Mono) advances by its
//! advance in ems truncated to 16.16. A slanted face (`Font::slanted`) is the upright one
//! sheared 0.2 by Core Text's matrix, which scales its kerning by 1.2.
//!
//! Characters neither face covers (◦, ▪, ⌘) fall back to the platform's faces, as in Core Text,
//! and the shell measures them (`set_fallback`).

use crate::board::card::Font;
use crate::skin::fonts::Source;
use crate::Relock;
use harfrust::font::{BuiltinFontFuncs, FontFuncs};
use harfrust::{
    Feature, GlyphBuffer, ShapeOptions, ShapePlan, ShaperData, ShaperInstance, UnicodeBuffer,
};
use read_fonts::tables::cmap::{Cmap, CmapIterLimits};
use read_fonts::tables::variations::{DeltaSetIndex, ItemVariationStore};
use read_fonts::types::{F2Dot14, GlyphId, Tag};
use read_fonts::{FontRef, TableProvider};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Inter, a variable font with a weight axis from 100 to 900.
pub static INTER: &[u8] = include_bytes!("../../assets/fonts/Inter-latin.woff2");
/// Geist Mono, the app's monospace.
pub static GEIST_MONO: &[u8] = include_bytes!("../../assets/fonts/GeistMono-latin.woff2");

/// Shaping precision: positions come back in 1/65536 of a font unit, so nothing Core Text keeps
/// is rounded away.
const SUBUNITS: f64 = 65536.0;
/// Shear of a slanted face: x moves 0.2 of y (Core Text's matrix `c`).
pub const SLANT: f64 = 0.2;

/// A loaded face: its decoded file (`woff2::open_type`) and the data shaping needs.
struct Face {
    file: Vec<u8>,
    data: ShaperData,
    units_per_em: f64,
    fixed_pitch: bool,
    /// Ascent and descent in ems, rounded to 16.16 as Core Text reports them.
    ascent: f64,
    descent: f64,
    /// Its x-height in font units, before any axis moves it.
    x_height: f64,
    /// The characters it has glyphs for.
    covered: Covered,
}

/// The characters a face has glyphs for (`has`), read once from its `cmap`: those of the
/// Basic Multilingual Plane a bit each, the others in order. It is asked of every letter that
/// is set, where opening the face's tables again each time took half the time of setting it.
struct Covered {
    plane: Vec<u64>,
    beyond: Vec<u32>,
}

/// The most subtables a face's `cmap` may have. Those of a Mac's fonts have 10 at most.
const MOST_CMAPS: usize = 64;

/// Every character a subtable of `cmap` lists, a bit each, and the first 256 for a table that
/// lists none. A few bytes may list every number there is: only characters are read.
fn listed(cmap: &Cmap) -> Vec<u64> {
    let records = cmap.encoding_records();
    assert!(records.len() <= MOST_CMAPS, "a face maps its letters once");
    let mut listed = vec![0_u64; (char::MAX as usize + 1) / 64];
    listed[..4].fill(u64::MAX);
    let subtables = records
        .iter()
        .filter_map(|record| record.subtable(cmap.offset_data()).ok());
    for subtable in subtables {
        for (character, _) in subtable.iter_with_limits(CmapIterLimits::default()) {
            if let Some(bits) = listed.get_mut(character as usize / 64) {
                *bits |= 1 << (character % 64);
            }
        }
    }
    listed
}

impl Covered {
    fn of(font: &FontRef) -> Self {
        let cmap = font.cmap().expect("a face's cmap");
        let mut plane = vec![0_u64; 0x10000 / 64];
        let mut beyond = Vec::new();
        for (word, bits) in listed(&cmap).into_iter().enumerate() {
            let characters = (0..64).filter(|bit| bits >> bit & 1 == 1);
            let characters = characters.map(|bit| word as u32 * 64 + bit);
            for character in characters.filter(|one| cmap.map_codepoint(*one).is_some()) {
                match plane.get_mut(word) {
                    Some(bits) => *bits |= 1 << (character % 64),
                    None => beyond.push(character),
                }
            }
        }
        Self { plane, beyond }
    }

    fn has(&self, character: char) -> bool {
        let character = u32::from(character);
        match self.plane.get(character as usize / 64) {
            Some(bits) => bits >> (character % 64) & 1 == 1,
            None => self.beyond.binary_search(&character).is_ok(),
        }
    }
}

impl Face {
    fn read(woff2: &[u8]) -> Self {
        Self::of(crate::text::woff2::open_type(&crate::text::woff2::tables(
            woff2,
        )))
    }

    /// The face in the OpenType `file`. Panics on a file it cannot read, which a face that is not
    /// the app's own is proved against first (`prove`).
    fn of(file: Vec<u8>) -> Self {
        let font = FontRef::new(&file).expect("a shipped face reads");
        let units_per_em = f64::from(font.head().expect("a face's head").units_per_em());
        let fixed_pitch = font.post().expect("a face's post").is_fixed_pitch() != 0;
        let hhea = font.hhea().expect("a face's hhea");
        let ems = |units: i16| (f64::from(units) / units_per_em * 65536.0).round() / 65536.0;
        let (ascent, descent) = (
            ems(hhea.ascender().to_i16()),
            ems(-hhea.descender().to_i16()),
        );
        let x_height = x_height(&font).unwrap_or(ascent * units_per_em / 2.0);
        let data = ShaperData::new(&font);
        let covered = Covered::of(&font);
        Self {
            file,
            data,
            units_per_em,
            fixed_pitch,
            ascent,
            descent,
            x_height,
            covered,
        }
    }

    fn font(&self) -> FontRef<'_> {
        FontRef::new(&self.file).expect("a shipped face reads")
    }

    /// `weight` normalized on the face's axes as Core Text does it: through `fvar`'s range and
    /// `avar`'s map in floating point, then to 2.14 fixed point. Empty for a face with no
    /// axes.
    fn coords(&self, weight: f64) -> Vec<F2Dot14> {
        let font = self.font();
        let Ok(fvar) = font.fvar() else {
            return Vec::new();
        };
        let avar = font.avar().ok();
        let wght = Tag::new(b"wght");
        fvar.axes()
            .expect("the face's axes")
            .iter()
            .enumerate()
            .map(|(index, axis)| {
                let (minimum, default, maximum) = (
                    axis.min_value().to_f64(),
                    axis.default_value().to_f64(),
                    axis.max_value().to_f64(),
                );
                let user = if axis.axis_tag() == wght {
                    weight.clamp(minimum, maximum)
                } else {
                    default
                };
                let normalized = if user < default {
                    (user - default) / (default - minimum)
                } else if user > default {
                    (user - default) / (maximum - default)
                } else {
                    0.0
                };
                let mapped = match &avar {
                    Some(avar) => mapped(
                        avar.axis_segment_maps()
                            .get(index)
                            .expect("avar maps every axis")
                            .expect("an axis's map reads")
                            .axis_value_maps(),
                        normalized,
                    ),
                    None => normalized,
                };
                F2Dot14::from_bits((mapped * 16384.0).round() as i16)
            })
            .collect()
    }
}

/// The height of `font`'s lowercase letters, in its units: as `OS/2` says, or the top of its x
/// where that says nothing. Many a Mac's own fonts say nothing: Trebuchet MS and Optima have the
/// table as it was before it held this, and Courier has none.
fn x_height(font: &FontRef) -> Option<f64> {
    let said = font.os2().ok().and_then(|os2| os2.sx_height());
    let height = match said.filter(|height| *height > 0) {
        Some(height) => height,
        None => {
            let glyph = font.cmap().ok()?.map_codepoint('x')?;
            let outlines = font.glyf().ok()?;
            let outline = font.loca(None).ok()?.get_glyf(glyph, &outlines).ok()??;
            outline.y_max()
        }
    };
    (height > 0).then(|| f64::from(height))
}

/// Maps `value` through an axis's `avar` segments, piecewise linear.
fn mapped(points: &[read_fonts::tables::avar::AxisValueMap], value: f64) -> f64 {
    let point = |index: usize| {
        let map = &points[index];
        (
            f64::from(map.from_coordinate().to_f32()),
            f64::from(map.to_coordinate().to_f32()),
        )
    };
    for index in 1..points.len() {
        let ((from0, to0), (from1, to1)) = (point(index - 1), point(index));
        if value <= from1 {
            if from1 == from0 {
                return to1;
            }
            return to0 + (value - from0) / (from1 - from0) * (to1 - to0);
        }
    }
    value
}

struct Faces {
    inter: Face,
    mono: Face,
}

fn faces() -> &'static Faces {
    static FACES: OnceLock<Faces> = OnceLock::new();
    FACES.get_or_init(|| Faces {
        inter: Face::read(INTER),
        mono: Face::read(GEIST_MONO),
    })
}

/// Which of the app's two faces another takes the place of (ADR-0027).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// Inter: every word of the interface.
    Interface,
    /// Geist Mono: code in pages and conversations.
    Code,
}

/// A face that has set its proof (`prove`). Kept for as long as the app runs, as the shipped
/// faces are.
#[derive(Clone, Copy)]
pub struct Proved(&'static Face);

/// The faces in a shipped one's place: where they come from, and the one for each weight there
/// is one for, the lightest first.
pub struct Put {
    pub source: Source,
    pub faces: Vec<(f64, Proved)>,
    /// How wide the stem of its regular lowercase l is, in ems.
    pub stem: Option<f64>,
}

impl Put {
    /// The face nearest in weight to `weight`.
    fn at(&self, weight: f64) -> &'static Face {
        let away = |(of, _): &&(f64, Proved)| (of - weight).abs();
        let nearest = self
            .faces
            .iter()
            .min_by(|one, other| away(one).total_cmp(&away(other)));
        nearest.expect("a face is put in place").1 .0
    }
}

static PUT: Mutex<[Option<Put>; 2]> = Mutex::new([None, None]);
/// How many times other faces were put in place.
static EPOCH: AtomicU64 = AtomicU64::new(0);

/// Goes up each time words are to be set in other faces: whatever keeps how words were laid out
/// keeps it with this, and lays them out again once it is another.
pub fn epoch() -> u64 {
    EPOCH.load(Ordering::Acquire)
}

fn face(font: Font) -> &'static Face {
    let slot = if font.mono {
        Slot::Code
    } else {
        Slot::Interface
    };
    if let Some(put) = &PUT.relock()[slot as usize] {
        return put.at(weight_of(font));
    }
    let faces = faces();
    if font.mono {
        &faces.mono
    } else {
        &faces.inter
    }
}

/// Which faces are in place is the whole app's, so the tests that put some there run one at a
/// time.
#[cfg(test)]
pub(crate) static ALONE: Mutex<()> = Mutex::new(());

/// Words a face must set, at the weights the screens use, before it is put in place.
const PROOF: &str = "Northroom 0123456789 ÆÉüñ — “quoted” (x) ≥ ✓";

/// The face in the OpenType `file` for `slot`, once it has been read and has set `PROOF`, with a
/// line under and through it, at every weight without fault.
pub fn prove(slot: Slot, file: Vec<u8>) -> Option<Proved> {
    proved(slot, file).map(|face| Proved(Box::leak(Box::new(face))))
}

/// Puts `put` in `slot`'s place, or the app's own back for `None`. Every layout made before is
/// then of other faces (`epoch`).
pub fn put(slot: Slot, put: Option<Put>) {
    PUT.relock()[slot as usize] = put.filter(|put| !put.faces.is_empty());
    EPOCH.fetch_add(1, Ordering::AcqRel);
}

/// `prove`, the face not yet kept.
fn proved(slot: Slot, file: Vec<u8>) -> Option<Face> {
    std::panic::catch_unwind(move || {
        let face = Face::of(file);
        for weight in [400.0, 500.0, 600.0, 650.0, 700.0] {
            let font = Font {
                mono: slot == Slot::Code,
                ..Font::sans(13.0, weight)
            };
            shaped_in(&face, PROOF, font);
            lines(&face, font);
        }
        face
    })
    .ok()
}

/// Where the faces in `slot`'s place come from; the app's own are in it for `None`.
pub fn in_place(slot: Slot) -> Option<Source> {
    PUT.relock()[slot as usize]
        .as_ref()
        .map(|put| put.source.clone())
}

/// How wide a glyph's stroke is drawn (`glyph::GLYPH_STROKE`, matched to Inter's stems): wider or
/// narrower by how the stems of the face in its place stand to Inter's, so the glyphs keep the
/// weight of the words beside them (ADR-0013).
pub fn glyph_stroke() -> f64 {
    let put = PUT.relock();
    stroke_beside(
        put[Slot::Interface as usize]
            .as_ref()
            .and_then(|put| put.stem),
    )
}

/// The stroke beside a face whose stems are `other` ems wide, the shipped one for none.
fn stroke_beside(other: Option<f64>) -> f64 {
    let shipped = crate::glyph::GLYPH_STROKE;
    match (other, stem(&faces().inter)) {
        (Some(stem), Some(inter)) if inter > 0.0 => (shipped * stem / inter).clamp(1.0, 2.4),
        _ => shipped,
    }
}

/// The width of the lowercase l of `face`, one without serifs, in ems: its stem.
fn stem(face: &Face) -> Option<f64> {
    let font = face.font();
    let glyph = font.cmap().ok()?.map_codepoint('l')?;
    let glyf = font.glyf().ok()?;
    let outline = font.loca(None).ok()?.get_glyf(glyph, &glyf).ok()??;
    Some(f64::from(outline.x_max() - outline.x_min()) / face.units_per_em)
}

/// The weight to set `font` at; the monospace has only one.
fn weight_of(font: Font) -> f64 {
    if font.mono {
        400.0
    } else {
        font.weight
    }
}

/// The unrounded delta of item `index` in `store` at `coords`, with each region scalar in 16.16
/// as Core Text sums them. None of an item whose regions the store does not have: a face proves
/// itself on a few glyphs, and the others are first met while words are drawn.
fn delta(store: &ItemVariationStore, index: DeltaSetIndex, coords: &[F2Dot14]) -> Option<f64> {
    let data = store.item_variation_data();
    let data = data.get(usize::from(index.outer))?.ok()?;
    let regions = store.variation_region_list().ok()?.variation_regions();
    let values = data
        .region_indexes()
        .iter()
        .zip(data.delta_set(index.inner));
    values
        .map(|(region, value)| {
            let region = regions.get(usize::from(region.get())).ok()?;
            Some(f64::from(value) * f64::from(region.compute_scalar(coords).to_bits()) / 65536.0)
        })
        .sum()
}

/// A face's advances at a weight, in font units, as Core Text computes them.
struct Advances<'a> {
    font: FontRef<'a>,
    coords: &'a [F2Dot14],
    face: &'a Face,
}

impl Advances<'_> {
    fn units(&self, glyph: GlyphId) -> f64 {
        let advance = f64::from(
            self.font
                .hmtx()
                .expect("a face's hmtx")
                .advance(glyph)
                .unwrap_or(0),
        );
        let moved = advance + self.moved(glyph).unwrap_or(0.0);
        if self.face.fixed_pitch {
            // Core Text stores a fixed-pitch advance in ems, truncated to 16.16.
            (moved / self.face.units_per_em * 65536.0).floor() / 65536.0 * self.face.units_per_em
        } else {
            moved
        }
    }

    /// The `HVAR` delta for `glyph`'s advance at the weight, if it has one.
    fn moved(&self, glyph: GlyphId) -> Option<f64> {
        if self.coords.iter().all(|coord| *coord == F2Dot14::ZERO) {
            return None;
        }
        let hvar = self.font.hvar().ok()?;
        let index = match hvar.advance_width_mapping() {
            Some(mapping) => mapping.ok()?.get(glyph.to_u32()).ok()?,
            None => DeltaSetIndex {
                outer: 0,
                inner: glyph.to_u32() as u16,
            },
        };
        delta(&hvar.item_variation_store().ok()?, index, self.coords)
    }
}

impl FontFuncs for Advances<'_> {
    fn advance_width(&mut self, _builtin: &BuiltinFontFuncs, glyph: GlyphId) -> i32 {
        (self.units(glyph) * SUBUNITS).round() as i32
    }
}

/// One placed glyph, or a run the platform sets (`glyph` is `None` when neither face covers it).
/// In points from the text's start: `x` is the pen position and the glyph is drawn `offset` from
/// it (y up).
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub glyph: Option<u16>,
    /// The first byte it covers; it runs to the next one's `start`.
    pub start: usize,
    pub x: f64,
    pub advance: f64,
    pub offset: (f64, f64),
    /// How many letters it counts for tracking: one, or a platform run's character count.
    pub letters: usize,
}

/// Whether Core Text draws nothing for `character` (Unicode default ignorables: zero-width
/// space, joiners, direction marks, variation selectors).
fn ignored(character: char) -> bool {
    matches!(
        u32::from(character),
        0x00AD | 0x034F | 0x061C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F
            | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F
            | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8 | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A
            | 0xE0000..=0xE0FFF
    )
}

type Fallback = dyn Fn(&str, Font) -> f64 + Send + Sync;

static FALLBACK: Mutex<Option<Arc<Fallback>>> = Mutex::new(None);

/// Sets the platform measurer for text neither face covers: its one-line width in the
/// platform's faces at the font's size. Without it such text measures as the missing-glyph box.
pub fn set_fallback(measure: Box<Fallback>) {
    *FALLBACK.relock() = Some(Arc::from(measure));
    // What was measured without it is measured again.
    EPOCH.fetch_add(1, Ordering::AcqRel);
}

fn fallback() -> Option<Arc<Fallback>> {
    FALLBACK.relock().clone()
}

/// Shaping plan cache key: the face (where it lives), monospace or not, weight, digit setting and
/// script.
type PlanKey = (usize, bool, u64, bool, harfrust::Script);

fn plan(key: PlanKey, make: impl FnOnce() -> ShapePlan) -> Arc<ShapePlan> {
    static PLANS: OnceLock<Mutex<HashMap<PlanKey, Arc<ShapePlan>>>> = OnceLock::new();
    let plans = PLANS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(plan) = plans.relock().get(&key) {
        return plan.clone();
    }
    let made = Arc::new(make());
    plans.relock().insert(key, made.clone());
    made
}

/// Shapes one line of `text` (no line end or tab) in `font`'s face at its weight.
fn shaped(text: &str, font: Font) -> (GlyphBuffer, f64) {
    shaped_in(face(font), text, font)
}

/// Shapes one line of `text` in `face` at `font`'s weight.
fn shaped_in(face: &Face, text: &str, font: Font) -> (GlyphBuffer, f64) {
    let weight = weight_of(font);
    let font_ref = face.font();
    let coords = face.coords(weight);
    let instance = ShaperInstance::from_coords(&font_ref, coords.iter().copied());
    let shaper = face
        .data
        .shaper(&font_ref)
        .instance(Some(&instance))
        .build();
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    let features: Vec<Feature> = if font.tabular {
        vec![Feature::new(Tag::new(b"tnum"), 1, ..)]
    } else {
        Vec::new()
    };
    let key = (
        std::ptr::from_ref(face) as usize,
        font.mono,
        weight.to_bits(),
        font.tabular,
        buffer.script(),
    );
    let plan = plan(key, || {
        ShapePlan::new(
            &shaper,
            buffer.direction(),
            Some(buffer.script()),
            buffer.language().as_ref(),
            &features,
        )
    });
    let mut advances = Advances {
        font: font_ref.clone(),
        coords: &coords,
        face,
    };
    let scale = (face.units_per_em * SUBUNITS) as i32;
    let options = ShapeOptions::new()
        .plan(Some(&plan))
        .scale(Some(scale))
        .features(&features)
        .font_funcs(Some(&mut advances));
    let glyphs = shaper.shape(buffer, options);
    (glyphs, font.size / (face.units_per_em * SUBUNITS))
}

/// Whether a face has a glyph for `character`.
fn has(face: &Face, character: char) -> bool {
    face.covered.has(character)
}

/// Sets `text` on one line in `font`, returning each glyph and its position from 0. Line ends
/// and tabs get no special handling (`typeset` lays those out).
pub fn place(text: &str, font: Font) -> Vec<Placed> {
    let face = face(font);
    let mut placed = Vec::new();
    let mut x = 0.0;
    let mut start = 0;
    // Covered runs are shaped here; uncovered runs go to the platform whole, as Core Text sets
    // a run in a fallback face.
    while start < text.len() {
        let (covered, end) = coverage_run(face, text, start);
        x = match (covered, fallback()) {
            (false, Some(measure)) => {
                let measured = measured_by_platform(&text[start..end], start, x, font, &*measure);
                let after = x + measured.advance;
                placed.push(measured);
                after
            }
            _ => place_shaped(face, text, start..end, font, x, &mut placed),
        };
        start = end;
    }
    placed
}

/// The run from byte `start` that `face` either fully covers or does not cover at all. Returns
/// whether it is covered and the byte where the run ends.
fn coverage_run(face: &Face, text: &str, start: usize) -> (bool, usize) {
    let covered = text[start..]
        .chars()
        .next()
        .is_some_and(|character| has(face, character));
    let end = text[start..]
        .char_indices()
        .find(|&(_, character)| has(face, character) != covered)
        .map_or(text.len(), |(at, _)| start + at);
    (covered, end)
}

/// Places uncovered text from byte `start` at `x` as one run, measured by the platform.
fn measured_by_platform(
    part: &str,
    start: usize,
    x: f64,
    font: Font,
    measure: &Fallback,
) -> Placed {
    Placed {
        glyph: None,
        start,
        x,
        advance: measure(part, font),
        offset: (0.0, 0.0),
        letters: part
            .chars()
            .filter(|&character| !ignored(character))
            .count(),
    }
}

/// Shapes the bytes `run` of `text` in `face` from `x`, appending to `placed`. Returns the pen
/// position after the run.
fn place_shaped(
    face: &Face,
    text: &str,
    run: std::ops::Range<usize>,
    font: Font,
    mut x: f64,
    placed: &mut Vec<Placed>,
) -> f64 {
    let (glyphs, points) = shaped(&text[run.clone()], font);
    let kerning = if font.slanted { 1.0 + SLANT } else { 1.0 };
    let advances = Advances {
        font: face.font(),
        coords: &face.coords(weight_of(font)),
        face,
    };
    for (info, position) in glyphs.glyph_infos().iter().zip(glyphs.glyph_positions()) {
        let cluster = run.start + info.cluster as usize;
        if text[cluster..].chars().next().is_some_and(ignored) {
            continue;
        }
        let nominal = (advances.units(GlyphId::new(info.glyph_id)) * SUBUNITS).round();
        // A glyph shaping hides (a zero-width space) takes no room.
        let advance = if position.x_advance == 0 {
            0.0
        } else {
            (nominal + (f64::from(position.x_advance) - nominal) * kerning) * points
        };
        placed.push(Placed {
            glyph: Some(info.glyph_id as u16),
            start: cluster,
            x,
            advance,
            offset: (
                f64::from(position.x_offset) * points,
                f64::from(position.y_offset) * points,
            ),
            letters: 1,
        });
        x += advance;
    }
    x
}

/// The width of `text` set on one line in `font`.
pub fn width(text: &str, font: Font) -> f64 {
    place(text, font).iter().map(|placed| placed.advance).sum()
}

/// `font`'s ascent and descent in points, both positive, as Core Text reports them.
pub fn metrics(font: Font) -> (f64, f64) {
    let face = face(font);
    (face.ascent * font.size, face.descent * font.size)
}

/// An underline or strikethrough: its top's distance below the baseline (negative is above)
/// and its thickness, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub top: f64,
    pub thickness: f64,
}

/// The line metrics of `face` at `font`'s size and weight, in points, as Core Text reads them:
/// underline position (its middle, negative below the baseline) and thickness from `post`, and
/// the x-height (`x_height`), each plus `MVAR` at the weight, unrounded. A face without
/// variations keeps them in ems truncated to 16.16, as Core Text does.
fn lines(face: &Face, font: Font) -> (f64, f64, f64) {
    let file = face.font();
    let coords = face.coords(weight_of(font));
    let varied = coords.iter().any(|coord| *coord != F2Dot14::ZERO);
    let mvar = file.mvar().ok();
    let moved = |tag: &[u8; 4]| {
        let mvar = mvar.as_ref()?;
        let tag = Tag::new(tag);
        let records = mvar.value_records();
        let record = records.iter().find(|record| record.value_tag() == tag)?;
        let index = DeltaSetIndex {
            outer: record.delta_set_outer_index(),
            inner: record.delta_set_inner_index(),
        };
        delta(&mvar.item_variation_store()?.ok()?, index, &coords)
    };
    let moved = |tag: &[u8; 4]| moved(tag).unwrap_or(0.0);
    let ems = |units: f64| {
        let ems = units / face.units_per_em;
        if varied {
            ems
        } else {
            (ems * 65536.0).trunc() / 65536.0
        }
    };
    let post = file.post().expect("a face's post");
    let position = ems(f64::from(post.underline_position().to_i16()) + moved(b"undo"));
    let thickness = ems(f64::from(post.underline_thickness().to_i16()) + moved(b"unds"));
    let x_height = (face.x_height + moved(b"xhgt")) / face.units_per_em;
    (
        position * font.size,
        thickness * font.size,
        x_height * font.size,
    )
}

/// How thick Core Text draws a `thickness` pt line at `scale` pixels per point: whole device
/// pixels, at least one.
fn drawn_thickness(thickness: f64, scale: f64) -> f64 {
    (thickness * scale).ceil().max(1.0)
}

/// The underline Core Text draws for `font` at `scale` pixels per point: the font's underline
/// with thickness snapped to whole pixels and centred on its position, offset a whole number of
/// pixels from the baseline and never closer to it than its thickness.
pub fn underline(font: Font, scale: f64) -> Rule {
    let (position, thickness, _) = lines(face(font), font);
    let drawn = drawn_thickness(thickness, scale);
    let top = (-position * scale - drawn / 2.0 + 0.5).floor().max(drawn);
    Rule {
        top: top / scale,
        thickness: drawn / scale,
    }
}

/// The strikethrough Core Text draws for `font` at `scale` pixels per point: the underline's
/// thickness snapped to whole pixels, centred on half the x-height, a whole number of pixels from
/// the baseline.
pub fn strike(font: Font, scale: f64) -> Rule {
    let (_, thickness, x_height) = lines(face(font), font);
    let drawn = drawn_thickness(thickness, scale);
    let top = (-x_height / 2.0 * scale - drawn / 2.0 + 0.5).floor();
    Rule {
        top: top / scale,
        thickness: drawn / scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_set_in_the_face_nearest_their_weight() {
        let inter = crate::text::woff2::open_type(&crate::text::woff2::tables(INTER));
        let [light, bold] = [(); 2].map(|()| prove(Slot::Interface, inter.clone()).expect("Inter"));
        let put = Put {
            source: Source::Installed("Inter".to_owned()),
            faces: vec![(400.0, light), (700.0, bold)],
            stem: None,
        };
        for (weight, Proved(expected)) in
            [(100.0, light), (500.0, light), (600.0, bold), (900.0, bold)]
        {
            assert!(std::ptr::eq(put.at(weight), expected), "{weight}");
        }
    }

    #[test]
    fn another_face_is_used_only_once_it_has_set_its_proof() {
        let inter = crate::text::woff2::open_type(&crate::text::woff2::tables(INTER));
        let face = proved(Slot::Interface, inter.clone()).expect("Inter proves");
        assert_eq!(stem(&face), stem(&faces().inter));
        assert!(proved(Slot::Interface, b"not a font at all".to_vec()).is_none());
        assert!(proved(Slot::Code, inter[..inter.len() / 3].to_vec()).is_none());
        // With none in use, glyphs keep the stroke matched to Inter; beside heavier stems they
        // are as much heavier, within what still reads as a line.
        let shipped = crate::glyph::GLYPH_STROKE;
        assert_eq!(glyph_stroke(), shipped);
        let inter = stem(&faces().inter).expect("Inter's l");
        assert_eq!(stroke_beside(Some(inter)), shipped);
        assert!((stroke_beside(Some(inter * 1.2)) - shipped * 1.2).abs() < 1e-9);
        assert_eq!(stroke_beside(Some(inter * 9.0)), 2.4);
    }

    /// Inter's file with `change` made to its tables.
    fn changed(change: impl FnOnce(&mut std::collections::BTreeMap<[u8; 4], Vec<u8>>)) -> Vec<u8> {
        let mut tables = crate::text::woff2::tables(INTER);
        change(&mut tables);
        crate::text::woff2::open_type(&tables)
    }

    /// Trebuchet MS has `OS/2` as it was before it held the x-height, and Courier has none: their
    /// words are underlined and struck through all the same.
    #[test]
    fn a_face_that_says_no_x_height_is_struck_through_at_its_own_x() {
        let first = changed(|tables| {
            let os2 = tables.get_mut(b"OS/2").expect("OS/2");
            os2[..2].copy_from_slice(&1u16.to_be_bytes());
            os2.truncate(86);
        });
        let without = changed(|tables| drop(tables.remove(b"OS/2")));
        let empty = changed(|tables| {
            tables.get_mut(b"OS/2").expect("OS/2")[86..88].copy_from_slice(&[0, 0]);
        });
        let font = Font::sans(13.0, Font::REGULAR);
        let (position, thickness, x_height) = lines(&faces().inter, font);
        for file in [first, without, empty] {
            let face = proved(Slot::Interface, file).expect("it proves");
            let made = lines(&face, font);
            assert_eq!((made.0, made.1), (position, thickness));
            // The x of a face without serifs is as tall as it says, to a hair.
            assert!((made.2 - x_height).abs() < 0.02, "{made:?} for {x_height}");
        }
        // With no x to measure either, it is a guess within the letters.
        let bare = changed(|tables| {
            tables.remove(b"OS/2");
            tables.remove(b"glyf");
        });
        let face = proved(Slot::Interface, bare).expect("it proves");
        let guess = lines(&face, font).2 / x_height;
        assert!((0.8..1.2).contains(&guess), "{guess}");
    }

    /// The ones the person has are among those that say none.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_s_older_fonts_are_ruled_as_core_text_measures_them() {
        for (name, x_height) in [("Trebuchet MS", 1081.0), ("Andale Mono", 1054.0)] {
            let file = format!("/System/Library/Fonts/Supplemental/{name}.ttf");
            let Ok(file) = std::fs::read(file) else {
                continue;
            };
            let face = proved(Slot::Interface, file).expect(name);
            let font = Font::sans(2048.0, Font::REGULAR);
            let made = lines(&face, font).2;
            // A hundredth of an em is an eighth of a point under words at 13.
            assert!((made - x_height).abs() < 20.0, "{name}: {made}");
        }
    }

    /// Twelve bytes can say that every number there is maps to a glyph, and a table can say it
    /// many times.
    #[test]
    fn a_face_that_maps_more_than_there_are_characters_costs_no_more() {
        let mapped = |records: u16, last: u32| {
            changed(|tables| {
                let at = 4 + u32::from(records) * 8;
                let mut cmap = [0, records].map(u16::to_be_bytes).concat();
                for _ in 0..records {
                    cmap.extend([3u16, 10].map(u16::to_be_bytes).concat());
                    cmap.extend(at.to_be_bytes());
                }
                // Format 12, its length, no language, and one group: up to `last` from glyph 1.
                for word in [12 << 16, 28, 0, 1, 0, last, 1] {
                    cmap.extend(word.to_be_bytes());
                }
                tables.insert(*b"cmap", cmap);
            })
        };
        let glyphs = 0x200;
        let face = proved(Slot::Interface, mapped(1, u32::MAX)).expect("it proves");
        assert!(has(&face, 'a'));
        assert!(!has(&face, '\u{10FFFF}'), "past its last glyph");
        assert!(proved(Slot::Interface, mapped(2, glyphs)).is_some());
        assert!(proved(Slot::Interface, mapped(u16::MAX, glyphs)).is_none());
    }

    #[test]
    fn what_a_face_covers_is_what_its_cmap_maps() {
        for font in [Font::sans(13.0, Font::REGULAR), Font::mono(13.0)] {
            let face = face(font);
            let cmap = face.font().cmap().expect("a face's cmap");
            let mut covered = 0;
            for code in (0..0x3_0000).chain([0x10_FFFF]) {
                let Some(character) = char::from_u32(code) else {
                    continue;
                };
                let mapped = cmap.map_codepoint(character).is_some();
                assert_eq!(has(face, character), mapped, "U+{code:04X}");
                covered += usize::from(mapped);
            }
            assert!(covered > 200, "{covered} characters");
        }
    }

    /// Widths Core Text gives (`scripts/text-widths-check.sh` holds every case to it).
    #[test]
    fn a_word_measures_what_core_text_measures() {
        let close = |text: &str, font: Font, core_text: f64| {
            let width = width(text, font);
            assert!(
                (width - core_text).abs() < 1e-5,
                "{text}: {width} against {core_text}"
            );
        };
        close("workspace", Font::sans(13.0, Font::MEDIUM), 68.599084);
        close("workspace", Font::sans(13.0, Font::REGULAR), 67.685059);
        close("workspace", Font::sans(2048.0, Font::MEDIUM), 10806.994141);
        close("AV To", Font::sans(2048.0, Font::REGULAR), 5652.0);
        close("workspace", Font::mono(13.0), 70.198929);
        let mut slanted = Font::sans(13.0, Font::MEDIUM);
        slanted.slanted = true;
        close("workspace", slanted, 68.622011);
        close("1234", Font::sans(13.0, Font::REGULAR).tabular(), 33.71875);
        close("12:30 3x4", Font::sans(13.0, Font::REGULAR), 61.876953);
    }

    /// Core Text's `CTFontGetUnderlinePosition`, `CTFontGetUnderlineThickness` and
    /// `CTFontGetXHeight`, and the lines `CTLineDraw` draws (`scripts/text-widths-check.sh`'s
    /// faces, measured in a bitmap at one and two device pixels a point).
    #[test]
    fn lines_under_and_through_words_sit_where_core_text_draws_them() {
        let close = |font: Font, core_text: (f64, f64, f64)| {
            let (position, thickness, x_height) = lines(face(font), font);
            assert!(
                (position - core_text.0).abs() < 1e-9
                    && (thickness - core_text.1).abs() < 1e-9
                    && (x_height - core_text.2).abs() < 1e-9,
                "{font:?}: {:?} against {core_text:?}",
                (position, thickness, x_height)
            );
        };
        close(
            Font::sans(13.0, Font::REGULAR),
            (-2.208984375, 0.888671875, 7.0966796875),
        );
        close(
            Font::sans(13.0, Font::MEDIUM),
            (-2.1564279198646545, 0.9937847852706909, 7.0966796875),
        );
        close(
            Font::sans(13.0, Font::BOLD),
            (-2.0513150095939636, 1.2040106058120728, 7.0966796875),
        );
        close(Font::mono(12.0), (-1.19989013671875, 0.599853515625, 6.36));
        let rule = |top: f64, thickness: f64| Rule { top, thickness };
        // Source monospace at 2x and 1x.
        assert_eq!(underline(Font::mono(12.0), 2.0), rule(1.0, 1.0));
        assert_eq!(strike(Font::mono(12.0), 2.0), rule(-3.5, 1.0));
        assert_eq!(underline(Font::mono(12.0), 1.0), rule(1.0, 1.0));
        assert_eq!(strike(Font::mono(12.0), 1.0), rule(-4.0, 1.0));
        // Card text and page text.
        assert_eq!(
            underline(Font::sans(13.0, Font::REGULAR), 2.0),
            rule(1.5, 1.0)
        );
        assert_eq!(
            strike(Font::sans(13.0, Font::REGULAR), 2.0),
            rule(-4.0, 1.0)
        );
        assert_eq!(
            underline(Font::sans(15.0, Font::REGULAR), 2.0),
            rule(2.0, 1.5)
        );
        assert_eq!(
            strike(Font::sans(15.0, Font::REGULAR), 2.0),
            rule(-5.0, 1.5)
        );
        // A line just over whole pixels stays at least its thickness from the baseline.
        assert_eq!(underline(Font::sans(10.8, Font::BOLD), 2.0), rule(1.5, 1.5));
        assert_eq!(
            underline(Font::sans(28.0, Font::SEMIBOLD), 1.0),
            rule(3.0, 3.0)
        );
        assert_eq!(
            strike(Font::sans(28.0, Font::SEMIBOLD), 1.0),
            rule(-9.0, 3.0)
        );
    }

    #[test]
    fn faces_measure_up_and_down_as_core_text_does() {
        assert_eq!(
            metrics(Font::sans(15.0, Font::REGULAR)),
            (14.53125, 3.6181640625)
        );
        assert_eq!(
            metrics(Font::sans(28.0, Font::SEMIBOLD)),
            (27.125, 6.75390625)
        );
        assert_eq!(
            metrics(Font::mono(13.0)),
            (13.0650634765625, 3.8349761962890625)
        );
    }

    #[test]
    fn an_arrow_typed_as_two_letters_is_one_glyph() {
        let placed = place("->", Font::sans(13.0, Font::REGULAR));
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].start, 0);
    }

    #[test]
    fn words_neither_face_has_are_the_platforms_to_measure() {
        let _alone = ALONE.relock();
        set_fallback(Box::new(|text, font| {
            text.chars().count() as f64 * font.size
        }));
        let placed = place("a◦▪b", Font::sans(10.0, Font::REGULAR));
        assert_eq!(placed.len(), 3);
        assert_eq!(
            (placed[1].glyph, placed[1].start, placed[1].advance),
            (None, 1, 20.0)
        );
        assert_eq!(placed[2].start, "a◦▪".len());
    }
}
