//! What a face's file may ask for. A skin's comes from a stranger, and a few kilobytes can ask
//! for years of drawing (glyphs made of glyphs made of glyphs, subroutines that call each other a
//! thousand times over) or for more points than there is memory. So what a glyph asks for is added
//! up before it is drawn, and a face that asks for too much is refused whole. The limits stand far
//! above what fonts need: of the 786 faces of a Mac (2026-12-23), no glyph has more than 4,103
//! points, 74 tuples of variations or 6,342 bytes of PostScript to run, and no family that can be
//! chosen has more than 7.6 million points.

use skrifa::outline::{OutlineGlyph, OutlineGlyphCollection, OutlineGlyphFormat};
use skrifa::raw::ps::cff::CffFontRef;
use skrifa::raw::ps::cff::blend::BlendState;
use skrifa::raw::ps::cff::index::Index;
use skrifa::raw::ps::cs::{self, CharstringContext, CharstringKind, CommandSink};
use skrifa::raw::ps::error::Error;
use skrifa::raw::tables::glyf::{Glyf, Glyph};
use skrifa::raw::tables::gvar::Gvar;
use skrifa::raw::tables::loca::Loca;
use skrifa::raw::tables::variations::PackedPointNumbers;
use skrifa::raw::types::{F2Dot14, Fixed};
use skrifa::raw::{FontRef, TableProvider};
use skrifa::{GlyphId, MetadataProvider};
use std::cell::Cell;
use std::time::{Duration, Instant};

/// The most points a glyph has: TrueType counts them in 16 bits.
const MOST_POINTS: usize = u16::MAX as usize;
/// The most all glyphs have together at one weight, nine bytes each while they are drawn.
const MOST_POINTS_IN_ALL: usize = 16 * 1024 * 1024;
/// The most steps to one TrueType glyph: a point placed, or moved by a tuple of its variations.
const MOST_STEPS: usize = 4 * 1024 * 1024;
/// The most bytes of PostScript run for one glyph, those of its subroutines each time they are
/// called included.
const MOST_RUN: usize = 256 * 1024;
/// The most axes a face varies on; every variation is weighed on each.
const MOST_AXES: usize = 64;
/// The deepest glyphs are made of glyphs, as `skrifa` draws them.
const DEEPEST: usize = 32;
/// The points past its last that every TrueType glyph has, for its own box.
const PHANTOMS: usize = 4;
/// How long the glyphs of a face may take, whatever they turned out to ask for.
const LONGEST: Duration = Duration::from_secs(10);

/// The glyphs of a face at one place on its axes, each given only once what it asks for is known.
pub struct Bounded<'a> {
    glyphs: OutlineGlyphCollection<'a>,
    asked: Asked<'a>,
    points_left: usize,
    until: Instant,
}

enum Asked<'a> {
    TrueType(TrueType<'a>),
    PostScript(PostScript<'a>),
}

/// A face or a glyph asks for more than it may.
#[derive(Debug, PartialEq)]
pub struct TooMuch;

impl<'a> Bounded<'a> {
    /// `None` for a face with no outlines, or that varies on too many axes. One made of variable
    /// parts (`VARC`) is taken by the plain outlines it has beside them.
    pub fn of(face: &FontRef<'a>, at: &'a [F2Dot14]) -> Option<Self> {
        if face.axes().len() > MOST_AXES {
            return None;
        }
        let of = |format| Some((format, OutlineGlyphCollection::with_format(face, format)?));
        let (format, glyphs) = of(OutlineGlyphFormat::Glyf)
            .or_else(|| of(OutlineGlyphFormat::Cff2))
            .or_else(|| of(OutlineGlyphFormat::Cff))?;
        let asked = match format {
            OutlineGlyphFormat::Glyf => Asked::TrueType(TrueType::of(face)?),
            _ => Asked::PostScript(PostScript::of(face, format, at)?),
        };
        Some(Self {
            glyphs,
            asked,
            points_left: MOST_POINTS_IN_ALL,
            until: Instant::now() + LONGEST,
        })
    }

    /// Glyph `glyph` to draw, none when it has no outline.
    pub fn glyph(&mut self, glyph: GlyphId) -> Result<Option<OutlineGlyph<'a>>, TooMuch> {
        if Instant::now() > self.until {
            return Err(TooMuch);
        }
        match &mut self.asked {
            Asked::TrueType(face) => {
                face.asks(glyph, 0)?;
            }
            Asked::PostScript(face) => face.asks(glyph)?,
        }
        Ok(self.glyphs.get(glyph))
    }

    /// Notes that a glyph was drawn with `points`.
    pub fn drew(&mut self, points: usize) -> Result<(), TooMuch> {
        self.points_left = self.points_left.checked_sub(points).ok_or(TooMuch)?;
        if points > MOST_POINTS {
            return Err(TooMuch);
        }
        Ok(())
    }
}

/// What a TrueType glyph is drawn with, that of the glyphs it is made of included.
#[derive(Clone, Copy, Default)]
struct Asks {
    points: usize,
    steps: usize,
}

struct TrueType<'a> {
    glyf: Glyf<'a>,
    loca: Loca<'a>,
    gvar: Option<Gvar<'a>>,
    axes: usize,
    /// What each glyph asked about so far asks for.
    known: Vec<Option<Asks>>,
}

impl<'a> TrueType<'a> {
    fn of(face: &FontRef<'a>) -> Option<Self> {
        Some(Self {
            glyf: face.glyf().ok()?,
            loca: face.loca(None).ok()?,
            gvar: face.gvar().ok(),
            axes: face.axes().len(),
            known: vec![None; usize::from(face.maxp().ok()?.num_glyphs())],
        })
    }

    /// What `glyph` asks for, `deep` in the glyphs made of it. Each is looked at once, so this
    /// takes no longer for glyphs named many times over.
    fn asks(&mut self, glyph: GlyphId, deep: usize) -> Result<Asks, TooMuch> {
        let place = glyph.to_u32() as usize;
        match self.known.get(place) {
            Some(Some(known)) => return Ok(*known),
            // A glyph the face does not have is not drawn.
            None => return Ok(Asks::default()),
            Some(None) if deep > DEEPEST => return Err(TooMuch),
            Some(None) => {}
        }
        let mut asks = Asks::default();
        // Its own points, or one for each part that places it.
        let own = match self.loca.get_glyf(glyph, &self.glyf) {
            Ok(Some(Glyph::Simple(simple))) => {
                asks.points = simple.num_points();
                asks.points
            }
            Ok(Some(Glyph::Composite(composite))) => {
                let mut parts = 0;
                for (part, _) in composite.component_glyphs_and_flags() {
                    let of_part = self.asks(part.into(), deep + 1)?;
                    asks.points += of_part.points;
                    asks.steps += of_part.steps;
                    parts += 1;
                    asks.within()?;
                }
                parts
            }
            _ => 0,
        };
        let (tuples, named) = self.varied_by(glyph).unwrap_or_default();
        asks.steps += (tuples + 1) * (own + PHANTOMS + named + self.axes);
        asks.within()?;
        self.known[place] = Some(asks);
        Ok(asks)
    }

    /// How many tuples vary `glyph`, and how many points the list they share names: it is gone
    /// through for each of them, however few points the glyph has.
    fn varied_by(&self, glyph: GlyphId) -> Option<(usize, usize)> {
        let data = self.gvar.as_ref()?.data_for_gid(glyph).ok()??;
        let count = data.read_at::<u16>(0).ok()?;
        let shared = if count & 0x8000 == 0 {
            0
        } else {
            let at = data.read_at::<u16>(2).ok()?;
            let (named, _) = PackedPointNumbers::split_off_front(data.split_off(at.into())?);
            named.count().into()
        };
        Some((usize::from(count & 0x0FFF), shared))
    }
}

impl Asks {
    fn within(&self) -> Result<(), TooMuch> {
        if self.points > MOST_POINTS || self.steps > MOST_STEPS {
            return Err(TooMuch);
        }
        Ok(())
    }
}

struct PostScript<'a> {
    face: CffFontRef<'a>,
    /// The table's bytes, and whether it is of the second version.
    table: &'a [u8],
    second: bool,
    at: &'a [F2Dot14],
}

impl<'a> PostScript<'a> {
    fn of(face: &FontRef<'a>, format: OutlineGlyphFormat, at: &'a [F2Dot14]) -> Option<Self> {
        let second = format == OutlineGlyphFormat::Cff2;
        let table = if second {
            face.cff2().ok()?.offset_data()
        } else {
            face.cff().ok()?.offset_data()
        };
        let table = table.as_bytes();
        let face = if second {
            CffFontRef::new_cff2(table, None)
        } else {
            CffFontRef::new_cff(table, 0, None)
        };
        Some(Self {
            face: face.ok()?,
            table,
            second,
            at,
        })
    }

    /// Runs `glyph` as it will be when it is drawn, drawing nothing, until it is through or has
    /// run for too long. One that is broken stops where drawing it stops.
    fn asks(&self, glyph: GlyphId) -> Result<(), TooMuch> {
        let left = Cell::new(MOST_RUN);
        let _ = self.run(glyph, &left);
        if left.get() == 0 {
            return Err(TooMuch);
        }
        Ok(())
    }

    fn run(&self, glyph: GlyphId, left: &Cell<usize>) -> Result<(), Error> {
        let letters = self.face.charstrings();
        let part = self.face.subfont_index(glyph).unwrap_or(0);
        let part = self.face.subfont(part, self.at)?;
        let own = match part.subrs_offset() {
            0 => Index::Empty,
            at => Index::new(
                self.table.get(at as usize..).unwrap_or_default(),
                self.second,
            )?,
        };
        let varied = self.face.var_store().cloned();
        let varied = varied.map(|store| BlendState::new(store, self.at, part.vs_index()));
        let letter = letters.get(glyph.to_u32() as usize)?;
        let counted = Counted {
            of: (self.table, letters, self.face.global_subrs(), &own),
            left,
        };
        counted.runs(letter)?;
        cs::evaluate(&counted, varied.transpose()?, letter, &mut Nowhere)?;
        Ok(())
    }
}

/// The table's subroutines, each of whose bytes is counted off `left` each time it is called.
struct Counted<'a> {
    of: (&'a [u8], &'a Index<'a>, &'a Index<'a>, &'a Index<'a>),
    left: &'a Cell<usize>,
}

impl Counted<'_> {
    /// Counts `bytes` off, and the call itself; stops what runs once none are left.
    fn runs<'b>(&self, bytes: &'b [u8]) -> Result<&'b [u8], Error> {
        self.left
            .set(self.left.get().saturating_sub(bytes.len() + 1));
        if self.left.get() == 0 {
            return Err(Error::CharstringNestingDepthLimitExceeded);
        }
        Ok(bytes)
    }
}

impl CharstringContext for Counted<'_> {
    fn kind(&self) -> CharstringKind {
        CharstringKind::Type2
    }

    fn seac_components(&self, base: i32, accent: i32) -> Result<[&[u8]; 2], Error> {
        let [base, accent] = self.of.seac_components(base, accent)?;
        Ok([self.runs(base)?, self.runs(accent)?])
    }

    fn global_subr(&self, index: i32) -> Result<&[u8], Error> {
        self.runs(self.of.global_subr(index)?)
    }

    fn subr(&self, index: i32) -> Result<&[u8], Error> {
        self.runs(self.of.subr(index)?)
    }
}

/// Draws nothing.
struct Nowhere;

impl CommandSink for Nowhere {
    fn move_to(&mut self, _: Fixed, _: Fixed) {}
    fn line_to(&mut self, _: Fixed, _: Fixed) {}
    fn curve_to(&mut self, _: Fixed, _: Fixed, _: Fixed, _: Fixed, _: Fixed, _: Fixed) {}
    fn close(&mut self) {}
}
