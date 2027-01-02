//! A PDF font: which glyph each character code draws, its outline, and its width.
//!
//! Embedded programs are drawn from their own outlines: TrueType and OpenType through skrifa,
//! bare CFF wrapped as OpenType for skrifa, and Type 1 through `type1`. Type 3 glyphs are
//! content streams the interpreter runs. A font the file doesn't embed is drawn in the app's
//! own Inter, or Geist Mono for a monospaced one, at the widths the file gives.
//!
//! Left out: predefined CJK CMaps other than Identity (their codes are read as two-byte CIDs),
//! and synthetic bold and italic for fonts drawn in the fallback face.

use super::cmap::CMap;
use super::encoding::{char_of_name, name_of_char, Base};
use super::object::{Dict, Document, Object, Stream};
use super::type1::Type1;
use crate::deck::Command;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::{FontRef, TableProvider};
use skrifa::{GlyphId, MetadataProvider};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

/// A width in glyph space when the file gives none.
const DEFAULT_WIDTH: f64 = 1000.0;
/// Glyph space's units in text space: a thousandth, as PDF widths are written.
const GLYPH_UNITS: f64 = 1000.0;
/// The font descriptor's flag for a symbolic font.
const SYMBOLIC: i64 = 4;

/// Collects an outline, scaled from font units to text space.
struct Pen<'a> {
    commands: &'a mut Vec<Command>,
    scale: f64,
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::Move(
            f64::from(x) * self.scale,
            f64::from(y) * self.scale,
        ));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::Line(
            f64::from(x) * self.scale,
            f64::from(y) * self.scale,
        ));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let s = self.scale;
        self.commands.push(Command::Quad(
            f64::from(cx) * s,
            f64::from(cy) * s,
            f64::from(x) * s,
            f64::from(y) * s,
        ));
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let s = self.scale;
        self.commands.push(Command::Cubic(
            f64::from(ax) * s,
            f64::from(ay) * s,
            f64::from(bx) * s,
            f64::from(by) * s,
            f64::from(x) * s,
            f64::from(y) * s,
        ));
    }
    fn close(&mut self) {
        self.commands.push(Command::Close);
    }
}

/// An OpenType font program held in memory, and its glyph names when asked for.
struct Sfnt {
    bytes: Vec<u8>,
    names: OnceLock<HashMap<String, u32>>,
    /// A bare CFF program's built-in encoding.
    encoding: Option<super::cff::Encoding>,
    /// A CID-keyed CFF program's glyph for each CID.
    cid_glyphs: Option<HashMap<u32, u32>>,
}

impl Sfnt {
    fn new(bytes: Vec<u8>) -> Option<Self> {
        FontRef::new(&bytes).ok()?;
        Some(Self {
            bytes,
            names: OnceLock::new(),
            encoding: None,
            cid_glyphs: None,
        })
    }

    fn face(&self) -> FontRef<'_> {
        FontRef::new(&self.bytes).expect("checked when made")
    }

    fn glyph_by_name(&self, name: &str) -> Option<u32> {
        let names = self.names.get_or_init(|| {
            self.face()
                .glyph_names()
                .iter()
                .map(|(glyph, name)| (name.as_str().to_owned(), glyph.to_u32()))
                .collect()
        });
        names.get(name).copied()
    }

    fn glyph_by_char(&self, character: u32) -> Option<u32> {
        self.face().charmap().map(character).map(GlyphId::to_u32)
    }

    /// The glyph the font's Macintosh map gives a byte: the only map in the fonts a Mac and
    /// LibreOffice write into a PDF.
    fn glyph_by_mac_code(&self, code: u32) -> Option<u32> {
        use skrifa::raw::tables::cmap::{CmapSubtable, PlatformId};
        let code = u16::try_from(code).ok()?;
        let face = self.face();
        let cmap = face.cmap().ok()?;
        let record = cmap.encoding_records().iter().find(|record| {
            record.platform_id() == PlatformId::Macintosh && record.encoding_id() == 0
        })?;
        let glyph = match record.subtable(cmap.offset_data()).ok()? {
            CmapSubtable::Format0(map) => u32::from(*map.glyph_id_array().get(usize::from(code))?),
            CmapSubtable::Format4(map) => map.map_codepoint(code)?.to_u32(),
            CmapSubtable::Format6(map) => {
                let at = code.checked_sub(map.first_code())?;
                u32::from(map.glyph_id_array().get(usize::from(at))?.get())
            }
            _ => return None,
        };
        (glyph != 0).then_some(glyph)
    }

    fn outline(&self, glyph: u32) -> Option<Vec<Command>> {
        let face = self.face();
        let units = f64::from(face.head().ok()?.units_per_em().max(1));
        let outline = face.outline_glyphs().get(GlyphId::new(glyph))?;
        let mut commands = Vec::new();
        let mut pen = Pen {
            commands: &mut commands,
            scale: 1.0 / units,
        };
        outline
            .draw(
                DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
                &mut pen,
            )
            .ok()?;
        Some(commands)
    }

    fn advance(&self, glyph: u32) -> Option<f64> {
        let face = self.face();
        let units = f64::from(face.head().ok()?.units_per_em().max(1));
        let metrics = face.glyph_metrics(Size::unscaled(), LocationRef::default());
        Some(f64::from(metrics.advance_width(GlyphId::new(glyph))?) / units * GLYPH_UNITS)
    }
}

/// The app's own faces as OpenType programs, for fonts a file doesn't embed.
fn fallback(mono: bool) -> &'static Sfnt {
    static SANS: OnceLock<Sfnt> = OnceLock::new();
    static MONO: OnceLock<Sfnt> = OnceLock::new();
    let (cell, file) = if mono {
        (&MONO, crate::text::typeface::GEIST_MONO)
    } else {
        (&SANS, crate::text::typeface::INTER)
    };
    cell.get_or_init(|| {
        let bytes = crate::text::woff2::open_type(&crate::text::woff2::tables(file));
        Sfnt::new(bytes).expect("the app's own faces read")
    })
}

// --- CFF wrapped as OpenType ---------------------------------------------------------------

/// A bare CFF program as an OpenType font skrifa reads: the CFF with the `head`, `maxp`,
/// `hhea` and `hmtx` its outline reader needs.
fn wrap_cff(cff: &[u8]) -> Option<Vec<u8>> {
    let count = super::cff::glyph_count(cff)?.min(65_535) as u16;
    let mut head = vec![0u8; 54];
    head[..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    head[18..20].copy_from_slice(&1000u16.to_be_bytes());
    head[48..50].copy_from_slice(&2u16.to_be_bytes());
    let mut maxp = 0x0000_5000u32.to_be_bytes().to_vec();
    maxp.extend_from_slice(&count.to_be_bytes());
    // Horizontal metrics, which the outline reader requires: one zero advance for every glyph;
    // the PDF gives the widths.
    let mut hhea = vec![0u8; 36];
    hhea[..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    hhea[34..36].copy_from_slice(&1u16.to_be_bytes());
    let mut tables = std::collections::BTreeMap::new();
    tables.insert(*b"hhea", hhea);
    tables.insert(*b"hmtx", vec![0u8; 4]);
    tables.insert(*b"CFF ", cff.to_vec());
    tables.insert(*b"head", head);
    tables.insert(*b"maxp", maxp);
    Some(crate::text::woff2::open_type(&tables))
}

// --- Fonts ---------------------------------------------------------------------------------

enum Program {
    Sfnt(Rc<Sfnt>),
    Fallback(&'static Sfnt),
    Type1(Rc<Type1>),
    Type3 {
        procedures: Dict,
        matrix: [f64; 6],
        resources: Option<Dict>,
    },
}

/// How a font's codes turn into glyphs.
pub struct Font {
    program: Program,
    /// Two-byte codes (a Type 0 font), read as CIDs.
    pub two_byte: bool,
    widths: HashMap<u32, f64>,
    default_width: f64,
    names: HashMap<u32, String>,
    chars: HashMap<u32, char>,
    symbolic: bool,
    cid_to_gid: Option<Vec<u16>>,
    /// A composite font's CMap: how its bytes split into codes, and each code's CID.
    cmap: Option<CMap>,
    /// What `ToUnicode` says each code (CID in a composite font) is, ligatures whole.
    unicode: HashMap<u32, String>,
    outlines: RefCell<HashMap<u32, Option<Rc<Vec<Command>>>>>,
}

/// A code a string shows: its CID in a composite font, else the code; and whether it is the
/// single-byte space that word spacing widens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub code: u32,
    pub is_space: bool,
}

/// A font's `ToUnicode` CMap, if it has one.
fn to_unicode(document: &Document, dict: &Dict) -> Option<CMap> {
    let Object::Stream(stream) = document.entry(dict, "ToUnicode") else {
        return None;
    };
    Some(CMap::parse(&document.stream_data(&stream).ok()?))
}

/// A composite font's CMap: an embedded one, else the identity, which other names are read
/// as too.
fn composite_cmap(document: &Document, dict: &Dict) -> CMap {
    match document.entry(dict, "Encoding") {
        Object::Stream(stream) => document
            .stream_data(&stream)
            .map(|data| CMap::parse(&data))
            .unwrap_or_else(|_| CMap::identity()),
        _ => CMap::identity(),
    }
}

/// What a code draws in a Type 3 font: its procedure, run with the font's matrix and resources.
pub struct Procedure<'a> {
    pub stream: Stream,
    pub matrix: [f64; 6],
    pub resources: Option<&'a Dict>,
}

fn numbers(document: &Document, object: &Object) -> Vec<f64> {
    document
        .resolve(object)
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| document.resolve(item).as_f64())
                .collect()
        })
        .unwrap_or_default()
}

/// A simple font's widths: `FirstChar` onward.
fn simple_widths(document: &Document, dict: &Dict) -> HashMap<u32, f64> {
    let first = document
        .entry(dict, "FirstChar")
        .as_i64()
        .unwrap_or(0)
        .max(0) as u32;
    numbers(document, dict.get("Widths").unwrap_or(&Object::Null))
        .into_iter()
        .enumerate()
        .map(|(index, width)| (first + index as u32, width))
        .collect()
}

/// A CID font's widths: `[c [w…]]` runs and `[first last w]` ranges.
fn cid_widths(document: &Document, array: &Object) -> HashMap<u32, f64> {
    let items: Vec<Object> = document
        .resolve(array)
        .as_array()
        .map(<[Object]>::to_vec)
        .unwrap_or_default();
    let mut widths = HashMap::new();
    let mut at = 0;
    while at + 1 < items.len() {
        let first = document.resolve(&items[at]).as_i64().unwrap_or(0).max(0) as u32;
        match document.resolve(&items[at + 1]) {
            Object::Array(run) => {
                for (index, width) in run.iter().enumerate() {
                    widths.insert(
                        first + index as u32,
                        document.resolve(width).as_f64().unwrap_or(0.0),
                    );
                }
                at += 2;
            }
            last => {
                let last = last
                    .as_i64()
                    .unwrap_or(0)
                    .clamp(i64::from(first), i64::from(first) + 65_536)
                    as u32;
                let width = items
                    .get(at + 2)
                    .and_then(|width| document.resolve(width).as_f64())
                    .unwrap_or(0.0);
                for code in first..=last {
                    widths.insert(code, width);
                }
                at += 3;
            }
        }
    }
    widths
}

/// The glyph names a simple font's codes draw: its base encoding, its own program's, and its
/// differences.
fn read_names(
    document: &Document,
    dict: &Dict,
    built_in: Option<&HashMap<u8, String>>,
    symbolic: bool,
) -> HashMap<u32, String> {
    let encoding = document.entry(dict, "Encoding");
    let (base, differences) = match &encoding {
        Object::Name(name) => (Base::named(name), None),
        Object::Dict(encoding) => (
            document
                .entry(encoding, "BaseEncoding")
                .as_name()
                .and_then(Base::named),
            Some(document.entry(encoding, "Differences")),
        ),
        _ => (None, None),
    };
    // A named base, else the font's own, else (for a text font) the standard encoding.
    let mut names: HashMap<u32, String> = match (base, built_in) {
        (Some(base), _) => names_of(base),
        (None, Some(built_in)) => built_in
            .iter()
            .map(|(code, name)| (u32::from(*code), name.clone()))
            .collect(),
        (None, None) if !symbolic => names_of(Base::Standard),
        (None, None) => HashMap::new(),
    };
    apply_differences(document, differences.as_ref(), &mut names);
    names
}

/// Each code's glyph name in encoding `base`.
fn names_of(base: Base) -> HashMap<u32, String> {
    (0..=255u8)
        .filter_map(|code| {
            base.char_of(code)
                .map(|character| (u32::from(code), name_of_char(character)))
        })
        .collect()
}

/// An encoding's `Differences`: a code, then the names from it on.
fn apply_differences(
    document: &Document,
    differences: Option<&Object>,
    names: &mut HashMap<u32, String>,
) {
    let mut code = 0u32;
    for item in differences.and_then(Object::as_array).unwrap_or(&[]) {
        match document.resolve(item) {
            Object::Integer(value) => code = value.clamp(0, 255) as u32,
            Object::Name(name) => {
                names.insert(code, name);
                code += 1;
            }
            _ => {}
        }
    }
}

/// The program a font descriptor embeds.
fn embedded(document: &Document, descriptor: &Dict) -> Option<Program> {
    if let Object::Stream(stream) = document.entry(descriptor, "FontFile2") {
        return Sfnt::new(document.stream_data(&stream).ok()?)
            .map(|sfnt| Program::Sfnt(Rc::new(sfnt)));
    }
    if let Object::Stream(stream) = document.entry(descriptor, "FontFile3") {
        let data = document.stream_data(&stream).ok()?;
        if data.starts_with(b"OTTO") || data.starts_with(&[0, 1, 0, 0]) || data.starts_with(b"true")
        {
            return Sfnt::new(data).map(|sfnt| Program::Sfnt(Rc::new(sfnt)));
        }
        let mut sfnt = Sfnt::new(wrap_cff(&data)?)?;
        sfnt.encoding = super::cff::encoding(&data);
        sfnt.cid_glyphs = super::cff::cid_glyphs(&data);
        return Some(Program::Sfnt(Rc::new(sfnt)));
    }
    if let Object::Stream(stream) = document.entry(descriptor, "FontFile") {
        let data = document.stream_data(&stream).ok()?;
        let clear = document
            .entry(&stream.dict, "Length1")
            .as_i64()
            .unwrap_or(0)
            .max(0) as usize;
        return Type1::read(&data, clear).map(|font| Program::Type1(Rc::new(font)));
    }
    None
}

fn is_monospaced(name: &str, descriptor: Option<&Dict>) -> bool {
    let fixed = descriptor
        .and_then(|descriptor| descriptor.get("Flags"))
        .and_then(Object::as_i64)
        .is_some_and(|flags| flags & 1 != 0);
    fixed || name.contains("Courier") || name.contains("Mono")
}

impl Font {
    pub fn load(document: &Document, dict: &Dict) -> Self {
        let subtype = document.entry(dict, "Subtype");
        if subtype.as_name() == Some("Type0") {
            return Self::load_composite(document, dict);
        }
        if subtype.as_name() == Some("Type3") {
            return Self::load_type3(document, dict);
        }
        let descriptor = document.entry(dict, "FontDescriptor");
        let descriptor = descriptor.as_dict();
        let flags = descriptor
            .and_then(|descriptor| document.entry(descriptor, "Flags").as_i64())
            .unwrap_or(0);
        let symbolic = flags & SYMBOLIC != 0;
        let base_name = document
            .entry(dict, "BaseFont")
            .as_name()
            .unwrap_or("")
            .to_owned();
        let program = descriptor
            .and_then(|descriptor| embedded(document, descriptor))
            .unwrap_or_else(|| Program::Fallback(fallback(is_monospaced(&base_name, descriptor))));
        let built_in = match &program {
            Program::Type1(font) => Some(font.encoding.clone()),
            _ => None,
        };
        let names = read_names(
            document,
            dict,
            built_in.as_ref(),
            symbolic && built_in.is_none(),
        );
        let mut chars: HashMap<u32, char> = names
            .iter()
            .filter_map(|(code, name)| Some((*code, char_of_name(name)?)))
            .collect();
        // What `ToUnicode` says fills in codes the names don't.
        let mut unicode = HashMap::new();
        if let Some(text) = to_unicode(document, dict) {
            for (code, text) in text.texts() {
                if let Some(character) = text.chars().next() {
                    chars.entry(code).or_insert(character);
                }
                unicode.insert(code, text.to_owned());
            }
        }
        let missing =
            descriptor.and_then(|descriptor| document.entry(descriptor, "MissingWidth").as_f64());
        Font {
            program,
            two_byte: false,
            widths: simple_widths(document, dict),
            default_width: missing.unwrap_or(-1.0),
            names,
            chars,
            symbolic,
            cid_to_gid: None,
            cmap: None,
            unicode,
            outlines: RefCell::default(),
        }
    }

    fn load_composite(document: &Document, dict: &Dict) -> Self {
        let descendant = document
            .entry(dict, "DescendantFonts")
            .as_array()
            .and_then(|fonts| fonts.first())
            .map(|font| document.resolve(font))
            .and_then(|font| font.as_dict().cloned())
            .unwrap_or_default();
        let descriptor = document.entry(&descendant, "FontDescriptor");
        let descriptor = descriptor.as_dict();
        let base_name = document
            .entry(dict, "BaseFont")
            .as_name()
            .unwrap_or("")
            .to_owned();
        let program = descriptor
            .and_then(|descriptor| embedded(document, descriptor))
            .unwrap_or_else(|| Program::Fallback(fallback(is_monospaced(&base_name, descriptor))));
        let cid_to_gid = match document.entry(&descendant, "CIDToGIDMap") {
            Object::Stream(stream) => document.stream_data(&stream).ok().map(|data| {
                data.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_be_bytes(*pair))
                    .collect()
            }),
            _ => None,
        };
        let cmap = composite_cmap(document, dict);
        // Text by CID, for drawing in the app's own face when the font isn't embedded, and
        // for reading.
        let unicode: HashMap<u32, String> = to_unicode(document, dict)
            .map(|text| {
                text.texts()
                    .map(|(code, text)| (cmap.cid(code), text.to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        let chars = unicode
            .iter()
            .filter_map(|(cid, text)| Some((*cid, text.chars().next()?)))
            .collect();
        Font {
            program,
            two_byte: true,
            widths: cid_widths(document, descendant.get("W").unwrap_or(&Object::Null)),
            default_width: document
                .entry(&descendant, "DW")
                .as_f64()
                .unwrap_or(DEFAULT_WIDTH),
            names: HashMap::new(),
            chars,
            symbolic: false,
            cid_to_gid,
            cmap: Some(cmap),
            unicode,
            outlines: RefCell::default(),
        }
    }

    fn load_type3(document: &Document, dict: &Dict) -> Self {
        let matrix = numbers(document, dict.get("FontMatrix").unwrap_or(&Object::Null));
        let matrix: [f64; 6] = matrix
            .try_into()
            .unwrap_or([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]);
        let names = read_names(document, dict, None, true);
        Font {
            program: Program::Type3 {
                procedures: document
                    .entry(dict, "CharProcs")
                    .as_dict()
                    .cloned()
                    .unwrap_or_default(),
                matrix,
                resources: document.entry(dict, "Resources").as_dict().cloned(),
            },
            two_byte: false,
            // Type 3 widths are in glyph space, which the font matrix maps to text space.
            widths: simple_widths(document, dict)
                .into_iter()
                .map(|(code, width)| (code, width * matrix[0] * GLYPH_UNITS))
                .collect(),
            default_width: 0.0,
            chars: HashMap::new(),
            names,
            symbolic: true,
            cid_to_gid: None,
            cmap: None,
            unicode: HashMap::new(),
            outlines: RefCell::default(),
        }
    }

    /// The codes a string shows: one byte each, or in a composite font as its CMap splits
    /// them, each read as its CID.
    pub fn codes(&self, bytes: &[u8]) -> Vec<Shown> {
        let Some(cmap) = &self.cmap else {
            return bytes
                .iter()
                .map(|byte| Shown {
                    code: u32::from(*byte),
                    is_space: *byte == b' ',
                })
                .collect();
        };
        cmap.split(bytes)
            .into_iter()
            .map(|(code, length)| Shown {
                code: cmap.cid(code),
                is_space: length == 1 && code == 32,
            })
            .collect()
    }

    /// The glyph an OpenType program draws for `code`.
    fn sfnt_glyph(&self, sfnt: &Sfnt, code: u32) -> Option<u32> {
        if self.two_byte {
            return Some(match (&self.cid_to_gid, &sfnt.cid_glyphs) {
                (Some(map), _) => u32::from(*map.get(code as usize)?),
                (None, Some(glyphs)) => *glyphs.get(&code)?,
                (None, None) => sfnt.glyph_by_name(&format!("cid{code:05}")).unwrap_or(code),
            });
        }
        let named = self
            .names
            .get(&code)
            .and_then(|name| sfnt.glyph_by_name(name));
        let by_char = || {
            self.chars
                .get(&code)
                .and_then(|character| sfnt.glyph_by_char(u32::from(*character)))
        };
        let symbol = || {
            sfnt.glyph_by_char(0xF000 + code)
                .or_else(|| sfnt.glyph_by_char(code))
                .or_else(|| sfnt.glyph_by_mac_code(code))
        };
        // The character's own place in the Macintosh map, for a text font that has no other.
        let by_mac = || {
            let character = self.chars.get(&code)?;
            let place = (0..=255u8).find(|at| Base::MacRoman.char_of(*at) == Some(*character))?;
            sfnt.glyph_by_mac_code(u32::from(place))
        };
        let built_in = || match &sfnt.encoding {
            Some(super::cff::Encoding::Glyphs(glyphs)) => glyphs.get(&code).copied(),
            Some(super::cff::Encoding::Standard) => {
                let character = Base::Standard.char_of(code as u8).filter(|_| code < 256)?;
                sfnt.glyph_by_name(&name_of_char(character))
            }
            None => None,
        };
        let found = if self.symbolic {
            symbol().or_else(built_in).or(named).or_else(by_char)
        } else {
            named
                .or_else(by_char)
                .or_else(by_mac)
                .or_else(built_in)
                .or_else(symbol)
        };
        found.filter(|glyph| *glyph != 0)
    }

    fn fallback_glyph(&self, sfnt: &Sfnt, code: u32) -> Option<u32> {
        let character = match self.chars.get(&code) {
            Some(character) => u32::from(*character),
            None if self.two_byte => return None,
            None => code,
        };
        sfnt.glyph_by_char(character)
    }

    fn make_outline(&self, code: u32) -> Option<Vec<Command>> {
        match &self.program {
            Program::Sfnt(sfnt) => sfnt.outline(self.sfnt_glyph(sfnt, code)?),
            Program::Fallback(sfnt) => sfnt.outline(self.fallback_glyph(sfnt, code)?),
            Program::Type1(font) => {
                let name = self.names.get(&code)?;
                let (commands, _) = font.glyph(name)?;
                let scale = font.scale;
                Some(
                    commands
                        .into_iter()
                        .map(|command| scaled(command, scale))
                        .collect(),
                )
            }
            Program::Type3 { .. } => None,
        }
    }

    /// The outline `code` draws, in text space (an em is 1).
    pub fn outline(&self, code: u32) -> Option<Rc<Vec<Command>>> {
        if let Some(known) = self.outlines.borrow().get(&code) {
            return known.clone();
        }
        let made = self.make_outline(code).map(Rc::new);
        self.outlines.borrow_mut().insert(code, made.clone());
        made
    }

    /// The text `code` stands for: as `ToUnicode` says, else its glyph name's character.
    pub fn text_of(&self, code: u32) -> Option<String> {
        if let Some(text) = self.unicode.get(&code) {
            return Some(text.clone());
        }
        self.chars.get(&code).map(char::to_string)
    }

    /// How far `code` moves the pen, in text space.
    pub fn width(&self, code: u32) -> f64 {
        if let Some(width) = self.widths.get(&code) {
            return width / GLYPH_UNITS;
        }
        if self.default_width >= 0.0 {
            return self.default_width / GLYPH_UNITS;
        }
        let advance = match &self.program {
            Program::Fallback(sfnt) => self
                .fallback_glyph(sfnt, code)
                .and_then(|glyph| sfnt.advance(glyph)),
            Program::Sfnt(sfnt) => self
                .sfnt_glyph(sfnt, code)
                .and_then(|glyph| sfnt.advance(glyph)),
            Program::Type1(font) => self
                .names
                .get(&code)
                .and_then(|name| font.glyph(name))
                .map(|(_, width)| width),
            Program::Type3 { .. } => None,
        };
        advance.unwrap_or(DEFAULT_WIDTH * 0.5) / GLYPH_UNITS
    }

    /// The procedure that draws `code` in a Type 3 font.
    pub fn procedure(&self, document: &Document, code: u32) -> Option<Procedure<'_>> {
        let Program::Type3 {
            procedures,
            matrix,
            resources,
        } = &self.program
        else {
            return None;
        };
        let name = self.names.get(&code)?;
        let Object::Stream(stream) = document.entry(procedures, name) else {
            return None;
        };
        Some(Procedure {
            stream,
            matrix: *matrix,
            resources: resources.as_ref(),
        })
    }

    pub fn is_type3(&self) -> bool {
        matches!(self.program, Program::Type3 { .. })
    }
}

fn scaled(command: Command, scale: f64) -> Command {
    match command {
        Command::Move(x, y) => Command::Move(x * scale, y * scale),
        Command::Line(x, y) => Command::Line(x * scale, y * scale),
        Command::Quad(a, b, x, y) => Command::Quad(a * scale, b * scale, x * scale, y * scale),
        Command::Cubic(a, b, c, d, x, y) => Command::Cubic(
            a * scale,
            b * scale,
            c * scale,
            d * scale,
            x * scale,
            y * scale,
        ),
        Command::Close => Command::Close,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::tests::{hex, pdf_of};
    use std::collections::BTreeMap;

    /// A bare CFF program with one glyph, a square called `square`.
    const SQUARE: &[u8] = include_bytes!("../../tests/fixtures/pdf/square.cff");

    fn is_the_square(outline: &[Command]) -> bool {
        outline.contains(&Command::Move(0.1, 0.0)) && outline.contains(&Command::Line(0.4, 0.3))
    }

    /// Whether `code` draws the square in a font that embeds `program`.
    fn draws_the_square(program: &[u8], flags: i64, encoding: &str, code: u32) -> bool {
        let program = hex(program);
        let document = Document::open(pdf_of(&[
            format!("<< /Type /Font /Subtype /TrueType /FontDescriptor 2 0 R {encoding} >>"),
            format!("<< /Type /FontDescriptor /Flags {flags} /FontFile3 3 0 R >>"),
            format!(
                "<< /Filter /ASCIIHexDecode /Length {} >>\nstream\n{program}\nendstream",
                program.len()
            ),
        ]))
        .expect("open");
        let font = document.get(1);
        Font::load(&document, font.as_dict().expect("a font"))
            .outline(code)
            .is_some_and(|outline| is_the_square(&outline))
    }

    /// The square as OpenType whose only character map is `map`, a Macintosh one.
    fn with_mac_map(map: &[u8]) -> Vec<u8> {
        let plain = wrap_cff(SQUARE).expect("wrapped");
        let face = FontRef::new(&plain).expect("readable");
        let mut tables: BTreeMap<[u8; 4], Vec<u8>> = face
            .table_directory
            .table_records()
            .iter()
            .map(|record| {
                let data = face.table_data(record.tag()).expect("in the font");
                (record.tag().to_be_bytes(), data.as_bytes().to_vec())
            })
            .collect();
        // Version 0, one map: platform 1 (Macintosh), encoding 0 (Roman), 12 bytes in.
        let mut maps = vec![0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 12];
        maps.extend_from_slice(map);
        tables.insert(*b"cmap", maps);
        crate::text::woff2::open_type(&tables)
    }

    /// The three ways a Macintosh map is written, each giving `code` glyph 1.
    fn mac_maps(code: u8) -> [Vec<u8>; 3] {
        let mut table = vec![0, 0, 1, 6, 0, 0];
        table.extend((0..=255).map(|at| u8::from(at == code)));
        let [high, low] = 1u16.wrapping_sub(u16::from(code)).to_be_bytes();
        let segments = [
            // Its format, length and language, and how to search its two segments.
            vec![0, 4, 0, 32, 0, 0, 0, 4, 0, 4, 0, 1, 0, 0],
            // Where they end and start, and how far each glyph is from its code.
            vec![0, code, 255, 255, 0, 0, 0, code, 255, 255],
            vec![high, low, 0, 1, 0, 0, 0, 0],
        ];
        let run = vec![0, 6, 0, 12, 0, 0, 0, code, 0, 1, 0, 1];
        [table, segments.concat(), run]
    }

    #[test]
    fn a_bare_cff_program_draws_its_glyphs_by_name() {
        let sfnt = Sfnt::new(wrap_cff(SQUARE).expect("wrapped")).expect("readable");
        let glyph = sfnt.glyph_by_name("square").expect("named");
        let outline = sfnt.outline(glyph).expect("an outline");
        assert!(is_the_square(&outline), "{outline:?}");
    }

    /// Fonts call a digit by its word: the tax office's forms lost every number here.
    #[test]
    fn a_digit_draws_the_glyph_named_by_its_word() {
        // The same program, its square under the standard name 18, `one`.
        let mut digit = SQUARE.to_vec();
        digit[0x3a..0x3c].copy_from_slice(&18u16.to_be_bytes());
        for encoding in ["", "/Encoding /WinAnsiEncoding"] {
            assert!(draws_the_square(&digit, 32, encoding, 0x31), "{encoding:?}");
        }
    }

    /// The fonts a Mac and LibreOffice write into a PDF have the old Macintosh map alone.
    #[test]
    fn a_font_with_a_macintosh_map_alone_draws_its_letters() {
        for map in mac_maps(0x21) {
            let program = with_mac_map(&map);
            assert!(draws_the_square(&program, SYMBOLIC, "", 0x21), "{map:?}");
            assert!(!draws_the_square(&program, SYMBOLIC, "", 0x22), "{map:?}");
        }
        // A text font's code is a character first: “ is 0x93 on Windows, 0xD2 on a Mac.
        for map in mac_maps(0xd2) {
            let program = with_mac_map(&map);
            let windows = "/Encoding /WinAnsiEncoding";
            assert!(draws_the_square(&program, 32, windows, 0x93), "{map:?}");
        }
    }

    #[test]
    fn the_fallback_faces_draw_and_measure_letters() {
        let sans = fallback(false);
        let glyph = sans.glyph_by_char(u32::from('A')).expect("a glyph for A");
        let outline = sans.outline(glyph).expect("an outline");
        assert!(outline.len() > 4);
        let width = sans.advance(glyph).expect("an advance");
        assert!((500.0..900.0).contains(&width), "{width}");
        assert!(fallback(true).glyph_by_char(u32::from('m')).is_some());
    }
}
