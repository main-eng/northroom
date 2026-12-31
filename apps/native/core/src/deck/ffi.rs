//! The boundary for the open file drawn as pages (ADR-0001): the deck it reads as, its pages
//! placed for a view, and its pictures as files a shell can load.

use super::layout::{self, Mark, Page};
use super::text::Glyph;
use super::{Deck, Kind, ReadError, Source};
use crate::ffi::with_columns;
use crate::geometry::Rect;
use crate::text::typeface;
use crate::workspace::EntryKind;
use crate::Relock;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// The folder in the app's caches that holds the open deck's pictures.
const PICTURES_FOLDER: &str = "deck-pictures";

/// The open file's path and kind when it is drawn as pages: a kind by name (`Kind::of_name`), of
/// at most its kind's largest size. A document package is a folder, so its size is not checked.
fn opened_path() -> Option<(PathBuf, Kind)> {
    let (path, kind) = with_columns(|columns| {
        let opened = columns.opened()?.clone();
        let kind = Kind::of_name(&opened.title).filter(|_| opened.kind == EntryKind::File)?;
        let path = columns.workspace().path_of(&opened.id).ok()?;
        kind.claims(&path).then_some((path, kind))
    })
    .flatten()?;
    let stat = std::fs::metadata(&path).ok()?;
    (stat.is_dir() || stat.len() <= kind.max_bytes()).then_some((path, kind))
}

/// A version of a file: its size and when it changed.
type Version = (u64, Option<SystemTime>);

fn version_of(path: &Path) -> Version {
    let stat = std::fs::metadata(path).ok();
    (
        stat.as_ref().map_or(0, std::fs::Metadata::len),
        stat.and_then(|stat| stat.modified().ok()),
    )
}

/// A presentation read: its path and version, and the deck it is, or `None` when it could not
/// be read.
struct Read {
    path: PathBuf,
    version: Version,
    /// The faces a document was laid out into pages in (`typeface::epoch`).
    faces: u64,
    deck: Option<Arc<Deck>>,
    /// The file is encrypted and no password given opens it.
    locked: bool,
}

/// The presentation last read, so a view asking on every change of the window reads the file
/// once per version, and a document again when its words are set in other faces.
static READ: Mutex<Option<Read>> = Mutex::new(None);

pub(crate) fn read(path: &Path, kind: Kind) -> Option<Arc<Deck>> {
    read_once(&mut READ.relock(), path, kind)
}

/// The file at `path`, from `last` when that is this version of it, else read into `last`.
fn read_once(last: &mut Option<Read>, path: &Path, kind: Kind) -> Option<Arc<Deck>> {
    let version = version_of(path);
    let faces = typeface::epoch();
    if let Some(known) = last.as_ref() {
        let faces_hold = known.faces == faces || !kind.is_paginated();
        if known.path == path && known.version == version && faces_hold {
            return known.deck.clone();
        }
    }
    let result = super::read(path, kind, &mut crate::text::typeset::width);
    let locked = matches!(result, Err(ReadError::Locked));
    let deck = match result {
        Ok(deck) => Some(Arc::new(deck)),
        Err(failure) => {
            eprintln!("the file was not read as pages: {failure}");
            None
        }
    };
    *last = Some(Read {
        path: path.to_path_buf(),
        version,
        faces,
        deck: deck.clone(),
        locked,
    });
    deck
}

/// The open file's path when it is locked: encrypted, and no password given opens it.
pub fn opened_locked() -> Option<PathBuf> {
    let (path, kind) = opened_path()?;
    read(&path, kind);
    let read = READ.relock();
    let known = read.as_ref()?;
    (known.path == path && known.locked).then_some(path)
}

/// What has been read from the open PDF's pages (their text, their links), by page, for one
/// version of it.
struct PageCache<T> {
    path: PathBuf,
    version: Version,
    pages: std::collections::HashMap<usize, Arc<Vec<T>>>,
}

type PageReader<T> = fn(Vec<u8>, Option<&[u8]>, usize) -> crate::pdf::Result<Vec<T>>;

/// Page `slide` of the open PDF as `read` reads it, once a version; empty for other files.
fn cached<T>(
    cache: &Mutex<Option<PageCache<T>>>,
    slide: usize,
    read: PageReader<T>,
) -> Arc<Vec<T>> {
    let Some((path, Kind::Pdf)) = opened_path() else {
        return Arc::new(Vec::new());
    };
    let version = version_of(&path);
    let mut known = cache.relock();
    if known
        .as_ref()
        .is_none_or(|known| known.path != path || known.version != version)
    {
        *known = Some(PageCache {
            path: path.clone(),
            version,
            pages: std::collections::HashMap::new(),
        });
    }
    let pages = &mut known.as_mut().expect("just set").pages;
    pages
        .entry(slide)
        .or_insert_with(|| {
            let password = crate::pdf::passwords::of(&path);
            let found = super::read_bytes(&path)
                .ok()
                .and_then(|bytes| read(bytes, password.as_deref(), slide).ok());
            Arc::new(found.unwrap_or_default())
        })
        .clone()
}

static TEXT: Mutex<Option<PageCache<Glyph>>> = Mutex::new(None);
static LINKS: Mutex<Option<PageCache<crate::pdf::Link>>> = Mutex::new(None);

/// The letters of each slide of the deck last asked, laid out at its own size in the faces of
/// `typeface::epoch`. The deck itself is `READ`'s to keep.
struct Letters {
    of: std::sync::Weak<Deck>,
    faces: u64,
    slides: std::collections::HashMap<usize, Arc<Vec<Glyph>>>,
}

impl Letters {
    /// Those kept in `known`, begun anew when they are another deck's or in other faces.
    fn of<'a>(known: &'a mut Option<Letters>, deck: &Arc<Deck>) -> &'a mut Letters {
        let faces = typeface::epoch();
        let holds = known.as_ref().is_some_and(|known| {
            std::ptr::eq(known.of.as_ptr(), Arc::as_ptr(deck)) && known.faces == faces
        });
        if !holds {
            *known = None;
        }
        known.get_or_insert_with(|| Letters {
            of: Arc::downgrade(deck),
            faces,
            slides: std::collections::HashMap::new(),
        })
    }
}

static LETTERS: Mutex<Option<Letters>> = Mutex::new(None);

/// The text of slide `slide` of the open deck, in the slide's own points: a PDF's as the file
/// places it, any other's as the view sets it (`layout::letters`).
fn page_glyphs(slide: usize) -> Arc<Vec<Glyph>> {
    // The view may still show the file as it was, with more pages: none is read for those.
    let Some(deck) = opened_deck().filter(|deck| slide < deck.slides.len()) else {
        return Arc::default();
    };
    if matches!(opened_path(), Some((_, Kind::Pdf))) {
        return cached(&TEXT, slide, |bytes, password, page| {
            crate::pdf::page_text(bytes, password, page).map(as_glyphs)
        });
    }
    let mut known = LETTERS.relock();
    let own = Rect::new(0.0, 0.0, deck.width, deck.height);
    Letters::of(&mut known, &deck)
        .slides
        .entry(slide)
        .or_insert_with(|| {
            let width = &mut crate::text::typeset::width;
            let ends = &crate::text::typeset::ends;
            Arc::new(layout::letters(&deck, slide, own, width, ends))
        })
        .clone()
}

fn as_glyphs(text: Vec<crate::pdf::TextGlyph>) -> Vec<Glyph> {
    text.into_iter()
        .map(|glyph| Glyph {
            text: glyph.text,
            frame: glyph.frame,
            begins: super::text::Begins::Apart,
        })
        .collect()
}

fn page_links(slide: usize) -> Arc<Vec<crate::pdf::Link>> {
    cached(&LINKS, slide, crate::pdf::page_links)
}

/// The text of slide `slide` of the open deck, placed in a view of it at `frame`, as the
/// view's marks are (`layout::marks`).
pub fn deck_text(slide: usize, frame: Rect) -> Vec<Glyph> {
    let Some(deck) = opened_deck() else {
        return Vec::new();
    };
    let zoom = frame.width / deck.width;
    page_glyphs(slide)
        .iter()
        .map(|glyph| Glyph {
            text: glyph.text.clone(),
            begins: glyph.begins,
            frame: Rect::new(
                frame.x + glyph.frame.x * zoom,
                frame.y + glyph.frame.y * zoom,
                glyph.frame.width * zoom,
                glyph.frame.height * zoom,
            ),
        })
        .collect()
}

/// Where the link at view point (`x`, `y`) on slide `slide`, shown at `frame`, leads.
pub fn link_at(slide: usize, frame: Rect, (x, y): (f64, f64)) -> Option<crate::pdf::links::Target> {
    let deck = opened_deck()?;
    let zoom = frame.width / deck.width;
    let (px, py) = ((x - frame.x) / zoom, (y - frame.y) / zoom);
    page_links(slide)
        .iter()
        .find(|link| {
            let box_ = &link.frame;
            px >= box_.x && px <= box_.x + box_.width && py >= box_.y && py <= box_.y + box_.height
        })
        .map(|link| link.target.clone())
}

static FIELDS: Mutex<Option<PageCache<crate::pdf::forms::Field>>> = Mutex::new(None);

fn page_fields(slide: usize) -> Arc<Vec<crate::pdf::forms::Field>> {
    cached(&FIELDS, slide, crate::pdf::forms::page_fields)
}

/// A form field of the open PDF under the pointer: which of its page's it is, and what it
/// holds.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldAt {
    pub index: usize,
    pub value: crate::pdf::forms::Value,
}

/// Where field `index` of slide `slide` shows in a view of the slide at `frame`.
pub fn field_frame(slide: usize, index: usize, frame: Rect) -> Option<Rect> {
    let deck = opened_deck()?;
    let zoom = frame.width / deck.width;
    let field = page_fields(slide).get(index)?.frame;
    Some(Rect::new(
        frame.x + field.x * zoom,
        frame.y + field.y * zoom,
        field.width * zoom,
        field.height * zoom,
    ))
}

/// How text field `index` of slide `slide` sets its text in a view of the slide at `frame`:
/// the text's size and its distance from the field's left edge, as the file's own drawing of
/// the field has them (`pdf::forms`). `None` for a check box.
pub fn field_text(slide: usize, index: usize, frame: Rect) -> Option<(f64, f64)> {
    let deck = opened_deck()?;
    let zoom = frame.width / deck.width;
    let size = page_fields(slide).get(index)?.text_size?;
    Some((size * zoom, crate::pdf::forms::PADDING * zoom))
}

/// The form field that can be filled in at view point (`x`, `y`) on slide `slide`, shown at
/// `frame`.
pub fn field_at(slide: usize, frame: Rect, (x, y): (f64, f64)) -> Option<FieldAt> {
    let fields = page_fields(slide);
    (0..fields.len()).find_map(|index| {
        let box_ = field_frame(slide, index, frame)?;
        let inside =
            x >= box_.x && x <= box_.x + box_.width && y >= box_.y && y <= box_.y + box_.height;
        inside.then(|| FieldAt {
            index,
            value: fields[index].value.clone(),
        })
    })
}

/// The open file as changes were last made to it here: its id, the file's version after the
/// last change, and what is kept to take the changes back.
struct Edited<Kept> {
    id: String,
    version: Version,
    kept: Kept,
}

/// A PDF's fills: the file's length before each, and what each fill taken back had appended.
#[derive(Default)]
struct Fills {
    lengths: Vec<usize>,
    taken_back: Vec<Vec<u8>>,
}

/// The changes to a document's runs, each a replacement in the XML of the part it names.
type Typed = crate::splice::History<Arc<str>>;

static FILLED: Mutex<Option<Edited<Fills>>> = Mutex::new(None);
static TYPED: Mutex<Option<Edited<Typed>>> = Mutex::new(None);

/// Whether a run of text of a file of `kind` can be changed (`edit`).
pub(crate) fn holds_runs(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::WordDocument
            | Kind::Presentation
            | Kind::OpenDocumentText
            | Kind::OpenDocumentPresentation
            | Kind::RichText
    ) || writes_over(kind)
}

/// Whether a run of a file of `kind` is changed by writing over its characters in place: an
/// Office 97–2003 document or presentation, whose text keeps its length.
pub(crate) fn writes_over(kind: Kind) -> bool {
    matches!(kind, Kind::LegacyWordDocument | Kind::LegacyPresentation)
}

/// The changes written over the open Office 97–2003 file.
type Patched = crate::compound::Patches<()>;
static PATCHED: Mutex<Option<Edited<Patched>>> = Mutex::new(None);

/// What the run at `origin` of the file `bytes` of `kind` says, as it is typed over.
pub(crate) fn run_said(kind: Kind, bytes: &[u8], origin: &super::Origin) -> Option<String> {
    match kind {
        Kind::LegacyWordDocument => super::doc::run_text(bytes, &origin.at),
        Kind::LegacyPresentation => super::ppt::run_text(bytes, &origin.at),
        _ => super::edit::run_text(bytes, origin),
    }
}

/// The file `bytes` of `kind` with the run at `origin` saying `text`, every other byte as it
/// was; `None` when the file cannot hold that there (`edit::set_run_text`, and for an Office
/// 97–2003 file text of another length).
pub(crate) fn with_run_said(
    kind: Kind,
    bytes: &[u8],
    origin: &super::Origin,
    text: &str,
) -> Option<Vec<u8>> {
    match kind {
        Kind::LegacyWordDocument => {
            super::doc::with_run_text(bytes, &origin.at, text)?.applied(bytes)
        }
        Kind::LegacyPresentation => {
            super::ppt::with_run_text(bytes, &origin.at, text)?.applied(bytes)
        }
        _ => super::edit::set_run_text(bytes, origin, text).map(|change| change.file),
    }
}

/// The file that holds the text of the open file at `path`: itself, or for a rich text package,
/// which is a folder, the text file in it, with that file's name.
pub(crate) fn text_file(path: PathBuf) -> (Option<&'static str>, PathBuf) {
    if path.is_dir() {
        let name = super::rtf::PACKAGE_TEXT;
        (Some(name), path.join(name))
    } else {
        (None, path)
    }
}

/// Changes the open file when `takes` its kind: `change` gets its bytes and what is kept of
/// the changes made so far (`edited`), and gives the new file, which is written. What is kept
/// is forgotten when another file is open, when the file is not as the last change left it,
/// and when the write fails.
fn change_open<Kept: Default>(
    edited: &Mutex<Option<Edited<Kept>>>,
    takes: fn(Kind) -> bool,
    change: impl FnOnce(&[u8], &mut Kept) -> Option<Vec<u8>>,
) -> bool {
    let Some((path, _)) = opened_path().filter(|(_, kind)| takes(*kind)) else {
        return false;
    };
    let (within, path) = text_file(path);
    let (Some(id), Ok(bytes)) = (crate::ffi::opened_file_id(), std::fs::read(&path)) else {
        return false;
    };
    let version = version_of(&path);
    let mut edited = edited.relock();
    if !edited
        .as_ref()
        .is_some_and(|edited| edited.id == id && edited.version == version)
    {
        *edited = Some(Edited {
            id: id.clone(),
            version,
            kept: Kept::default(),
        });
    }
    let Some(state) = edited.as_mut() else {
        return false;
    };
    let written = change(&bytes, &mut state.kept)
        .is_some_and(|file| crate::ffi::write_file_within(&id, within, &file));
    if written {
        state.version = version_of(&path);
    } else {
        *edited = None;
    }
    written
}

fn change_pdf(change: impl FnOnce(&[u8], &mut Fills) -> Option<Vec<u8>>) -> bool {
    change_open(&FILLED, |kind| kind == Kind::Pdf, change)
}

/// Makes field `index` of slide `slide` of the open PDF hold `value` and writes the file
/// (`pdf::forms::with_field_set`). False when nothing changed.
pub fn field_set(slide: usize, index: usize, value: &crate::pdf::forms::Value) -> bool {
    // A fill that changes nothing leaves the earlier fills as they were.
    let fills = page_fields(slide)
        .get(index)
        .is_some_and(|field| field.value != *value);
    fills
        && change_pdf(|bytes, fills| {
            let file = crate::pdf::forms::with_field_set(bytes, slide, index, value)?;
            fills.lengths.push(bytes.len());
            fills.taken_back.clear();
            Some(file)
        })
}

/// A run of text of the open document under the pointer: where it stands in the file, what
/// it says, and the byte of that text nearest the press, where the caret starts.
#[derive(Clone, Debug, PartialEq)]
pub struct RunAt {
    pub origin: super::Origin,
    pub text: String,
    pub caret: usize,
}

/// The run of text that can be changed at view point `at` on slide `slide`, shown at `frame`.
pub fn run_at(slide: usize, frame: Rect, at: (f64, f64)) -> Option<RunAt> {
    let (path, kind) = opened_path().filter(|(_, kind)| holds_runs(*kind))?;
    let marks = deck_marks(slide, frame);
    let measure = &mut crate::text::typeset::width;
    let origin = marks.iter().find_map(|mark| {
        let Mark::Words(words) = mark else {
            return None;
        };
        let width = measure(&words.text, words.font);
        let inside = at.0 >= words.x
            && at.0 <= words.x + width
            && at.1 >= words.top
            && at.1 <= words.top + words.height;
        words.origin.clone().filter(|_| inside)
    })?;
    let text = run_said(kind, &std::fs::read(text_file(path).1).ok()?, &origin)?;
    let typed = layout::Typed {
        origin: &origin,
        text: &text,
    };
    // The file's own text can differ from what the page shows of it; the caret then starts
    // at the nearest place the text has.
    let mut caret = layout::offset_at(&marks, typed, at, measure)?.min(text.len());
    while !text.is_char_boundary(caret) {
        caret -= 1;
    }
    Some(RunAt {
        origin,
        text,
        caret,
    })
}

/// A run of the open document as it is being typed: where it stands and what it says now.
#[derive(Clone, Copy, Debug)]
pub struct Typing<'a> {
    pub slide: usize,
    pub origin: &'a super::Origin,
    pub text: &'a str,
}

impl Typing<'_> {
    fn typed(&self) -> layout::Typed<'_> {
        layout::Typed {
            origin: self.origin,
            text: self.text,
        }
    }

    /// The slide's marks at `frame` with the run saying what is typed.
    fn marks(&self, frame: Rect) -> Vec<Mark> {
        opened_deck().map_or_else(Vec::new, |deck| {
            let measure = &mut crate::text::typeset::width;
            layout::marks_typed(&deck, self.slide, frame, self.typed(), measure)
        })
    }
}

/// What the view draws for the slide of `typing` at `frame`, the typed text in the run's
/// place (`layout::marks_typed`).
pub fn typing_marks(typing: Typing, frame: Rect) -> Vec<Mark> {
    typing.marks(frame)
}

/// Where the caret stands before byte `offset` of the typed text (`layout::caret`).
pub fn typing_caret(typing: Typing, frame: Rect, offset: usize) -> Option<Rect> {
    let measure = &mut crate::text::typeset::width;
    layout::caret(&typing.marks(frame), typing.typed(), offset, measure)
}

/// The byte of the typed text nearest view point `at` (`layout::offset_at`).
pub fn typing_offset_at(typing: Typing, frame: Rect, at: (f64, f64)) -> Option<usize> {
    let measure = &mut crate::text::typeset::width;
    layout::offset_at(&typing.marks(frame), typing.typed(), at, measure)
}

/// Where bytes `chosen` of the typed text show, a frame a line (`layout::chosen_frames`).
pub fn typing_chosen(typing: Typing, frame: Rect, chosen: std::ops::Range<usize>) -> Vec<Rect> {
    let measure = &mut crate::text::typeset::width;
    layout::chosen_frames(&typing.marks(frame), typing.typed(), chosen, measure)
}

/// The byte of the typed text `lines` lines down from the caret at byte `offset` (up when
/// negative), at the caret's own distance along the line. A caret on the run's first line
/// goes up to its start, and one on its last line down to its end.
pub fn typing_line_from(typing: Typing, frame: Rect, offset: usize, lines: i32) -> usize {
    let measure = &mut crate::text::typeset::width;
    let (marks, typed) = (typing.marks(frame), typing.typed());
    let Some(caret) = layout::caret(&marks, typed, offset, measure) else {
        return offset;
    };
    let aim = (caret.x, caret.y + caret.height * (f64::from(lines) + 0.5));
    let Some(reached) = layout::offset_at(&marks, typed, aim, measure) else {
        return offset;
    };
    let same_line = layout::caret(&marks, typed, reached, measure)
        .is_none_or(|found| (found.y - caret.y).abs() < caret.height / 2.0);
    match (same_line, lines < 0) {
        (false, _) => reached,
        (true, true) => 0,
        (true, false) => typing.text.len(),
    }
}

/// Makes the run at `origin` of the open Word or PowerPoint file say `text` and writes the
/// file (`edit::set_run_text`). False when nothing changed.
pub fn run_set(origin: &super::Origin, text: &str) -> bool {
    if let Some((_, kind)) = opened_path().filter(|(_, kind)| writes_over(*kind)) {
        return change_open(&PATCHED, writes_over, |bytes, patched: &mut Patched| {
            let patch = match kind {
                Kind::LegacyWordDocument => super::doc::with_run_text(bytes, &origin.at, text),
                _ => super::ppt::with_run_text(bytes, &origin.at, text),
            }?;
            let file = patch.applied(bytes)?;
            patched.record(patch, ());
            Some(file)
        });
    }
    change_open(&TYPED, holds_runs, |bytes, typed: &mut Typed| {
        let change = super::edit::set_run_text(bytes, origin, text)?;
        typed.record(change.splice, origin.part.clone());
        Some(change.file)
    })
}

/// Takes back the last change to a run (`again` false) or makes the one last taken back again.
fn step_run(again: bool) -> bool {
    if opened_path().is_some_and(|(_, kind)| writes_over(kind)) {
        return change_open(&PATCHED, writes_over, |bytes, patched: &mut Patched| {
            let stepped = if again {
                patched.redo(bytes)
            } else {
                patched.undo(bytes)
            };
            stepped.map(|(file, ())| file)
        });
    }
    change_open(&TYPED, holds_runs, |bytes, typed: &mut Typed| {
        step_typed(bytes, typed, again)
    })
}

/// The file `bytes` with the last change `typed` in it taken back, or with the one last taken
/// back made again (`step_run`).
fn step_typed(bytes: &[u8], typed: &mut Typed, again: bool) -> Option<Vec<u8>> {
    let part = if again {
        typed.last_undone()
    } else {
        typed.last_done()
    }?
    .clone();
    let xml = super::edit::part_xml(bytes, &part)?;
    let (stepped, _, _) = if again {
        typed.redo(&xml)
    } else {
        typed.undo(&xml)
    }?;
    super::edit::with_part(bytes, &part, &stepped)
}

/// Takes back the last change made to the open file here: a PDF's fill is cut off the file's
/// end, which leaves the file exactly as it was before, and a document's run gets its bytes
/// back. False when there is none.
pub fn deck_take_back() -> bool {
    if !matches!(opened_path(), Some((_, Kind::Pdf))) {
        return step_run(false);
    }
    let known = FILLED
        .relock()
        .as_ref()
        .is_some_and(|filled| !filled.kept.lengths.is_empty());
    known
        && change_pdf(|bytes, fills| {
            let length = fills.lengths.pop().filter(|length| *length < bytes.len())?;
            fills.taken_back.push(bytes[length..].to_vec());
            Some(bytes[..length].to_vec())
        })
}

/// Makes the change last taken back again. False when there is none.
pub fn deck_make_again() -> bool {
    if !matches!(opened_path(), Some((_, Kind::Pdf))) {
        return step_run(true);
    }
    let known = FILLED
        .relock()
        .as_ref()
        .is_some_and(|filled| !filled.kept.taken_back.is_empty());
    known
        && change_pdf(|bytes, fills| {
            let appended = fills.taken_back.pop()?;
            fills.lengths.push(bytes.len());
            Some([bytes, appended.as_slice()].concat())
        })
}

/// What the page says under typed text the file could not take, in the interface language:
/// an Office 97–2003 file holds text of the length it had (`writes_over`).
pub fn refused_note() -> &'static str {
    crate::strings::text(
        crate::ffi::interface_language(),
        crate::strings::key::DECK_SAME_LENGTH,
    )
}

/// The find field's placeholder, in the interface language.
pub fn find_placeholder() -> &'static str {
    crate::strings::text(
        crate::ffi::interface_language(),
        crate::strings::key::DECK_FIND,
    )
}

/// Where `query` occurs in the open deck's text, page by page: each match's page and its first
/// and last glyph (`text::find`); nothing is found nowhere, and no page is read for it.
/// `text_unread` says what is to be read before.
pub fn deck_find(query: &str) -> Vec<(usize, usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    let Some(deck) = opened_deck() else {
        return Vec::new();
    };
    (0..deck.slides.len())
        .flat_map(|slide| {
            super::text::find(&page_glyphs(slide), query)
                .into_iter()
                .map(move |(first, last)| (slide, first, last))
        })
        .collect()
}

/// The open PDF, of whose pages the text of some is not known yet. Reading it takes seconds in
/// a long one, so it is done off the window's thread, once for all of its pages.
pub struct Unread {
    path: PathBuf,
    version: Version,
    count: usize,
}

/// The text of every page of a PDF, for `keep_text`.
pub struct ReadText(PageCache<Glyph>);

/// What is to be read before the text of `pages` of the open deck is asked for; `None` when that
/// is known, or is not a PDF's, whose deck holds it.
pub fn text_unread(pages: std::ops::Range<usize>) -> Option<Unread> {
    let deck = opened_deck()?;
    // The view may still show the file as it was, with more pages.
    let mut pages = pages.start..pages.end.min(deck.slides.len());
    let (path, Kind::Pdf) = opened_path()? else {
        return None;
    };
    let version = version_of(&path);
    let known = TEXT.relock().as_ref().is_some_and(|known| {
        known.path == path
            && known.version == version
            && pages.all(|page| known.pages.contains_key(&page))
    });
    (!known).then_some(Unread {
        path,
        version,
        count: deck.slides.len(),
    })
}

impl Unread {
    /// Reads the text of every page: none of one that cannot be read. `None` when the file
    /// cannot be, and its text stays unread, for the next ask to try again.
    pub fn read(self) -> Option<ReadText> {
        let password = crate::pdf::passwords::of(&self.path);
        let read = super::read_bytes(&self.path)
            .map_err(|failure| failure.to_string())
            .and_then(|bytes| {
                crate::pdf::document_text(bytes, password.as_deref())
                    .map_err(|failure| failure.to_string())
            });
        let mut read = match read {
            Ok(read) => read,
            Err(failure) => {
                eprintln!("the PDF's text was not read: {failure}");
                return None;
            }
        };
        read.resize_with(self.count, Vec::new);
        let pages = read.into_iter().map(|page| Arc::new(as_glyphs(page)));
        Some(ReadText(PageCache {
            pages: pages.enumerate().collect(),
            path: self.path,
            version: self.version,
        }))
    }
}

impl ReadText {
    /// The glyphs of page `page`, in its own points.
    pub fn page(&self, page: usize) -> &[Glyph] {
        self.0.pages.get(&page).map_or(&[], |glyphs| glyphs)
    }
}

/// Keeps `text` for the view that asked for it, unless another file is open by now.
pub fn keep_text(text: ReadText) {
    if opened_path().is_some_and(|(path, _)| path == text.0.path) {
        *TEXT.relock() = Some(text.0);
    }
}

/// Forgets the file last read and all that was read of it, so the next ask reads it again, as
/// after a password is typed, and one no tab shows takes no memory.
pub fn forget_read() {
    *READ.relock() = None;
    *LETTERS.relock() = None;
    *TEXT.relock() = None;
    *LINKS.relock() = None;
    *FIELDS.relock() = None;
}

/// The path of the file last read as pages.
pub fn last_read() -> Option<PathBuf> {
    READ.relock().as_ref().map(|read| read.path.clone())
}

/// The open file as a deck; `None` when it is not a presentation or cannot be read, and it
/// shows as its details.
pub fn opened_deck() -> Option<Arc<Deck>> {
    let (path, kind) = opened_path()?;
    read(&path, kind)
}

/// Where each slide of the open deck sits in a view `width` × `height` (`layout::page`).
pub fn deck_page(width: f64, height: f64) -> Option<Page> {
    opened_deck().map(|deck| layout::page(&deck, width, height))
}

/// What the view draws for slide `slide` of the open deck at `frame` (`layout::marks`).
pub fn deck_marks(slide: usize, frame: Rect) -> Vec<Mark> {
    opened_deck().map_or_else(Vec::new, |deck| {
        layout::marks(&deck, slide, frame, &mut crate::text::typeset::width)
    })
}

/// The file name a picture is kept under: the presentation's path and version, the picture's
/// place in the deck, and its own extension, which says how to decode it.
fn kept_name(path: &Path, version: Version, index: usize, source: &Source) -> String {
    let modified = version
        .1
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    let of = format!("{}\n{}\n{modified}", path.display(), version.0);
    let digest = crate::digest::sha256_hex(of.as_bytes());
    format!("{}-{index}.{}", &digest[..16], source.extension())
}

/// Removes the pictures kept for another file or an earlier version of this one, so
/// the folder holds one deck's pictures.
fn forget_others(folder: &Path, keep_prefix: &str) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(keep_prefix) {
            // A file that stays is only wasted space until the next deck opens.
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Reads a picture's bytes and writes them as `file`, through a temporary name so a view never
/// loads half a picture.
fn write_picture(
    path: &Path,
    source: &Source,
    folder: &Path,
    file: &Path,
    prefix: &str,
) -> Result<(), String> {
    let bytes = source.read(path).map_err(|failure| failure.to_string())?;
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    forget_others(folder, prefix);
    let writing = file.with_extension("writing");
    std::fs::write(&writing, bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&writing, file).map_err(|error| error.to_string())
}

/// A picture to write off the UI thread.
struct Job {
    path: PathBuf,
    source: Source,
    folder: PathBuf,
    file: PathBuf,
    prefix: String,
}

/// Pictures waiting to be written, those being written, and those that failed.
#[derive(Default)]
struct Queue {
    jobs: Vec<Job>,
    busy: std::collections::HashSet<PathBuf>,
    failed: std::collections::HashSet<PathBuf>,
}

static QUEUE: Mutex<Option<Queue>> = Mutex::new(None);
static WAITING: std::sync::Condvar = std::sync::Condvar::new();
static WAKE: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();
static WORKER: std::sync::Once = std::sync::Once::new();

/// Lets the core ask the window to redraw when a picture written off the UI thread is ready.
/// The shell calls it once at launch.
pub fn start_rendering(wake: fn()) {
    let _ = WAKE.set(wake);
}

/// Whether pictures are waiting to be written or being written.
pub fn drawing() -> bool {
    QUEUE
        .relock()
        .as_ref()
        .is_some_and(|queue| !queue.busy.is_empty())
}

/// Writes queued pictures, newest asked first, so the page in view comes before pages scrolled
/// past.
fn work() {
    loop {
        let job = {
            let mut queue = QUEUE.relock();
            loop {
                if let Some(job) = queue.get_or_insert_with(Queue::default).jobs.pop() {
                    break job;
                }
                queue = WAITING
                    .wait(queue)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };
        // One picture that stops its reader is that picture's loss, not every later one's.
        let written = crate::contained::contained(|| {
            write_picture(&job.path, &job.source, &job.folder, &job.file, &job.prefix)
        })
        .unwrap_or_else(|| Err("its reader stopped".into()));
        {
            let mut queue = QUEUE.relock();
            let queue = queue.get_or_insert_with(Queue::default);
            queue.busy.remove(&job.file);
            if let Err(why) = written {
                eprintln!("a picture of {} was not drawn: {why}", job.path.display());
                queue.failed.insert(job.file);
            }
        }
        if let Some(wake) = WAKE.get() {
            wake();
        }
    }
}

/// Asks for a slow picture to be written; it shows once the window redraws.
fn queue_picture(job: Job) {
    let mut queue = QUEUE.relock();
    let queue = queue.get_or_insert_with(Queue::default);
    if queue.busy.contains(&job.file) || queue.failed.contains(&job.file) {
        return;
    }
    queue.busy.insert(job.file.clone());
    queue.jobs.push(job);
    WORKER.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("deck-pictures".into())
            .spawn(work);
    });
    WAITING.notify_one();
}

/// Picture `index` of the deck read from `path`, as a file in `folder`: written on first ask,
/// off the UI thread when it is slow to make (a PDF page's layer).
fn keep_picture(path: &Path, deck: &Deck, index: usize, folder: &Path) -> Option<PathBuf> {
    let source = deck.pictures.get(index)?;
    let kept = kept_name(path, version_of(path), index, source);
    let file = folder.join(&kept);
    if file.is_file() {
        return Some(file);
    }
    let prefix = kept[..17].to_owned();
    if source.is_slow() && !cfg!(test) {
        queue_picture(Job {
            path: path.to_path_buf(),
            source: source.clone(),
            folder: folder.to_path_buf(),
            file,
            prefix,
        });
        return None;
    }
    match write_picture(path, source, folder, &file, &prefix) {
        Ok(()) => Some(file),
        Err(why) => {
            eprintln!("picture {index} of {} was not kept: {why}", path.display());
            None
        }
    }
}

/// Picture `index` of the open deck as a file a shell loads like any picture, in the app's
/// caches. `None` when there is no such picture or it cannot be written.
pub fn deck_picture(index: usize) -> Option<PathBuf> {
    let (path, kind) = opened_path()?;
    let deck = read(&path, kind)?;
    let folder = crate::paths::get().caches.join(PICTURES_FOLDER);
    keep_picture(&path, &deck, index, &folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdfs_text_read_at_once_is_what_each_page_says() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("two.pdf");
        let bytes = crate::pdf::tests::sample();
        std::fs::write(&path, &bytes).expect("the file");
        let version = version_of(&path);
        // A page the file turned out not to have says nothing, and is not read again.
        let count = 9;
        let read = Unread {
            path: path.clone(),
            version,
            count,
        }
        .read()
        .expect("read");
        assert_eq!(read.0.pages.len(), count);
        assert!(!read.page(0).is_empty());
        for page in 0..count {
            let alone = crate::pdf::page_text(bytes.clone(), None, page).unwrap_or_default();
            assert_eq!(read.page(page), as_glyphs(alone));
        }
        // A file that cannot be read has no text to keep in place of what is known.
        std::fs::remove_file(&path).expect("removed");
        let gone = Unread {
            path,
            version,
            count,
        };
        assert!(gone.read().is_none());
    }

    /// A document's pages and a deck's letters are where the faces they were laid out in put
    /// them.
    #[test]
    fn a_document_is_laid_out_again_in_other_faces() {
        let _alone = typeface::ALONE.relock();
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("letter.rtf");
        std::fs::write(&path, br"{\rtf1\ansi one two three\par}").expect("the file");
        // The app's one place for the last file is every test's that reads a file.
        let mut last = None;
        let mut kept = |path: &Path, kind| read_once(&mut last, path, kind).expect("read");
        let first = kept(&path, Kind::RichText);
        assert!(Arc::ptr_eq(&first, &kept(&path, Kind::RichText)));
        let mut letters = None;
        Letters::of(&mut letters, &first)
            .slides
            .insert(0, Arc::default());
        assert_eq!(Letters::of(&mut letters, &first).slides.len(), 1);
        typeface::put(typeface::Slot::Interface, None);
        assert_eq!(Letters::of(&mut letters, &first).slides.len(), 0);
        assert!(!Arc::ptr_eq(&first, &kept(&path, Kind::RichText)));
        // Slides are where the file says, whatever the faces.
        let slides =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/deck/Pitch deck.pptx");
        let first = kept(&slides, Kind::Presentation);
        typeface::put(typeface::Slot::Interface, None);
        assert!(Arc::ptr_eq(&first, &kept(&slides, Kind::Presentation)));
    }

    #[test]
    fn finding_nothing_finds_it_nowhere() {
        assert_eq!(deck_find(""), []);
    }

    #[test]
    fn a_picture_is_written_once_and_another_decks_pictures_are_removed() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/deck/Pitch deck.pptx");
        let deck = super::super::pptx::read(&fixture).expect("read");
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("0000000000000000-0.png"), b"old").expect("write");

        let first = keep_picture(&fixture, &deck, 0, folder.path()).expect("kept");
        assert_eq!(first.extension().and_then(|e| e.to_str()), Some("jpeg"));
        assert!(std::fs::read(&first)
            .expect("bytes")
            .starts_with(&[0xff, 0xd8]));
        let third = keep_picture(&fixture, &deck, 2, folder.path()).expect("kept");
        assert_eq!(keep_picture(&fixture, &deck, 0, folder.path()), Some(first));
        let mut kept: Vec<PathBuf> = std::fs::read_dir(folder.path())
            .expect("the folder")
            .map(|entry| entry.expect("an entry").path())
            .collect();
        kept.sort();
        let mut expected = vec![
            keep_picture(&fixture, &deck, 0, folder.path()).unwrap(),
            third,
        ];
        expected.sort();
        assert_eq!(kept, expected);
        assert_eq!(keep_picture(&fixture, &deck, 9, folder.path()), None);
    }
}
