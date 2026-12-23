//! The fonts of the person's computer, which they may set the app's words in
//! (`northroom_core::skin::fonts`).

use super::{Tables, any_tables, write};
use northroom_core::Relock;
use northroom_core::skin::fonts::{Installed, MOST_BYTES};
use resvg::usvg::fontdb::{Database, Family, ID, Query, Stretch, Style, Weight};
use skrifa::instance::{LocationRef, Size};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// What the computer had when last read.
static READ: Mutex<Option<Arc<Database>>> = Mutex::new(None);

fn read() -> Arc<Database> {
    let mut database = Database::new();
    database.load_system_fonts();
    let database = Arc::new(database);
    *READ.relock() = Some(database.clone());
    database
}

/// The families the computer has now that words can be set in. Reads every font's directory:
/// call it off the thread that draws.
pub fn families() -> Vec<Installed> {
    let database = read();
    let mut found: BTreeMap<&str, Option<bool>> = BTreeMap::new();
    for face in database.faces() {
        let upright = face.style == Style::Normal && face.stretch == Stretch::Normal;
        let Some((name, _)) = face.families.first().filter(|_| upright) else {
            continue;
        };
        // One with a dot first is the system's alone.
        if !name.starts_with('.') && !found.contains_key(name.as_str()) {
            let fixed = database.with_face_data(face.id, fixed);
            found.insert(name, fixed.flatten());
        }
    }
    found
        .into_iter()
        .filter_map(|(name, fixed)| {
            Some(Installed {
                name: name.to_owned(),
                fixed: fixed?,
            })
        })
        .collect()
}

/// Whether every letter of face `index` of the font `data` is as wide as every other, or `None`
/// for a face that has not the letters and digits words here are written in (a script of its own,
/// or signs where the letters go) or is too large to use.
fn fixed(data: &[u8], index: u32) -> Option<bool> {
    let face = FontRef::from_index(data, index).ok()?;
    let tables = face.table_directory().table_records();
    let bytes: u64 = tables.iter().map(|table| u64::from(table.length())).sum();
    if says_signs(&face) || bytes > MOST_BYTES {
        return None;
    }
    let (letters, metrics) = (
        face.charmap(),
        face.glyph_metrics(Size::unscaled(), LocationRef::default()),
    );
    let advance = |letter: char| {
        let glyph = letters.map(letter)?;
        let ink = metrics.bounds(glyph)?;
        let advance = metrics.advance_width(glyph)?;
        (ink.x_max > ink.x_min).then_some(advance)
    };
    let mut advances = Vec::new();
    for letter in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
        advances.push(advance(letter)?);
    }
    Some(advances.iter().all(|each| *each == advances[0]))
}

/// Whether the face says it holds signs, such as Webdings: bit 31 of `OS/2`'s code pages.
fn says_signs(face: &FontRef) -> bool {
    let pages = face
        .os2()
        .ok()
        .and_then(|table| table.ul_code_page_range_1());
    pages.is_some_and(|pages| pages >> 31 == 1)
}

/// The font files `family` sets words in at each of `weights`: each face's own OpenType file and
/// tables once, and which of them each weight takes.
pub(super) fn faces(family: &str, weights: &[f32]) -> Option<super::Files> {
    let kept = READ.relock().clone();
    let database = kept.unwrap_or_else(read);
    let mut ids: Vec<ID> = Vec::new();
    let mut at = Vec::new();
    for &weight in weights {
        let id = database.query(&Query {
            families: &[Family::Name(family)],
            weight: Weight(weight as u16),
            stretch: Stretch::Normal,
            style: Style::Normal,
        })?;
        let place = ids.iter().position(|each| *each == id);
        at.push((
            weight,
            place.unwrap_or_else(|| {
                ids.push(id);
                ids.len() - 1
            }),
        ));
    }
    let files = ids
        .into_iter()
        .map(|id| database.with_face_data(id, alone).flatten())
        .collect::<Option<Vec<(Vec<u8>, Tables)>>>()?;
    Some(super::Files { files, at })
}

/// Face `index` of the font `data` as a file of its own, and its tables.
fn alone(data: &[u8], index: u32) -> Option<(Vec<u8>, Tables)> {
    let tables = any_tables(data, index)?;
    let bytes: usize = tables.values().map(Vec::len).sum();
    (bytes as u64 <= MOST_BYTES).then(|| (write(&tables), tables))
}
