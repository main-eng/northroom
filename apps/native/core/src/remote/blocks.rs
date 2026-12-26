//! A page (Markdown) a device types in as it is laid out (ADR-0016). The computer reads the page
//! into its blocks as its own page view does (`page::Page`) and sends each block's words as they
//! show, with their marks as runs over them, so a device draws headings, lists, to-dos, quotes,
//! code and tables in its own text views and reads no Markdown.
//!
//! The device takes each step at once, as the person types, and sends them a batch at a time.
//! The computer makes each step by the page editor's own code (`page::edit`, `page::inline_edit`)
//! on the Markdown the words stand for, so a mark a step crosses stays whole, Return in a list
//! goes on with the list and `# ` typed at a line's start makes a heading, as on the computer.
//! It writes the page as its own view does: only while the file holds what the page last read or
//! wrote, merging in block by block what someone else wrote meanwhile (`page::merge`). Each batch
//! is one change, which undo takes back.
//!
//! Offsets are UTF-16 code units of the words as they show, as a device's text view counts them.

use crate::page::edit::{Caret, History, Kind, Landing};
use crate::page::inline::{self, Mark};
use crate::page::watch::Reads;
use crate::page::{BlockKind, Page};
use crate::remote::colours::{self, Budget, Colours, Grounds};
use crate::remote::devices::Key;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;

/// The most pages one device keeps open here; opening one more lets the one left longest go.
const OPEN_MOST: usize = 8;

/// A block as a device draws it, by the id the steps name it by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub id: String,
    #[serde(flatten)]
    pub kind: ShownKind,
}

/// What a block is, and what it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ShownKind {
    Paragraph {
        #[serde(flatten)]
        words: Words,
    },
    Heading {
        level: u8,
        #[serde(flatten)]
        words: Words,
    },
    Bullet {
        indent: u8,
        #[serde(flatten)]
        words: Words,
    },
    Numbered {
        indent: u8,
        number: u32,
        #[serde(flatten)]
        words: Words,
    },
    Todo {
        indent: u8,
        checked: bool,
        #[serde(flatten)]
        words: Words,
    },
    Quote {
        #[serde(flatten)]
        words: Words,
    },
    /// Source, shown and typed as it is written, in its colours when its fence names a
    /// language the core colours and the device said what it draws code on
    /// (`remote::colours`).
    Code {
        #[serde(skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        colours: Option<Colours>,
    },
    Html {
        text: String,
    },
    Divider,
    /// The first row is the header row.
    Table {
        rows: Vec<Vec<Words>>,
    },
    /// A picture, film or sound of a board, with its caption; shown, not typed in.
    Media {
        caption: String,
    },
    /// A `<video>` or `<audio>` element; shown, not typed in.
    Player,
}

/// Words as they show, and the marks over them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Words {
    pub text: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Marked>,
}

fn is_false(flag: &bool) -> bool {
    !flag
}

/// A stretch of words, `from..to`, and how they are marked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Marked {
    pub from: usize,
    pub to: usize,
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub strike: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub code: bool,
    /// Where a link's words lead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A picture's words: what it says it shows, in its place.
    #[serde(skip_serializing_if = "is_false")]
    pub image: bool,
}

/// One step a device took in a page, on its blocks as they were after the step before.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Step {
    /// `from..to` of a block's words, or of the cell at `cell` (row, column) of a table, typed
    /// over with `text`.
    Type {
        block: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cell: Option<[usize; 2]>,
        from: usize,
        to: usize,
        text: String,
    },
    /// Return with `from..to` chosen: the block splits, and the block it makes is named `new`.
    Split {
        block: String,
        from: usize,
        to: usize,
        new: String,
    },
    /// Backspace at the start of a block.
    Join { block: String },
    /// A to-do ticked, or cleared.
    Tick { block: String },
    /// The block turned into another kind (`Turned`).
    Turn { block: String, into: Turned },
    /// Tab on a list item, or Shift-Tab with `out`.
    Indent {
        block: String,
        #[serde(default)]
        out: bool,
    },
    /// `from..to` of the page's title typed over, where the file states one.
    Title {
        from: usize,
        to: usize,
        text: String,
    },
    /// The last change taken back; alone in its batch.
    Undo,
    /// The last change taken back made again; alone in its batch.
    Redo,
}

/// What a block can be turned into, as the computer's `/` menu turns one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Turned {
    Paragraph,
    #[serde(rename = "heading-1")]
    HeadingOne,
    #[serde(rename = "heading-2")]
    HeadingTwo,
    #[serde(rename = "heading-3")]
    HeadingThree,
    Bullet,
    Numbered,
    Todo,
    Quote,
    Code,
    Divider,
    Table,
}

impl Turned {
    fn kind(self) -> Kind {
        match self {
            Self::Paragraph => Kind::Paragraph,
            Self::HeadingOne => Kind::Heading(1),
            Self::HeadingTwo => Kind::Heading(2),
            Self::HeadingThree => Kind::Heading(3),
            Self::Bullet => Kind::Bullet,
            Self::Numbered => Kind::Numbered,
            Self::Todo => Kind::Todo,
            Self::Quote => Kind::Quote,
            Self::Code => Kind::Code,
            Self::Divider => Kind::Divider,
            Self::Table => Kind::Table,
        }
    }
}

/// Where the caret goes after a batch: a block, and an offset in its words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Landed {
    pub block: String,
    pub at: usize,
}

/// A page as a device is sent it (`Tell::Blocks`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub revision: u64,
    /// The title, and whether it is typed in: only where the file states it.
    pub title: String,
    pub titled: bool,
    /// `None` when the page is as it was at the revision the device has.
    pub blocks: Option<Vec<Shown>>,
    pub landing: Option<Landed>,
    pub undo: bool,
    pub redo: bool,
}

/// Where the computer keeps and writes a page a device types in.
pub trait PageFiles {
    /// Where the page (Markdown) `file` of the drive is, when it may be typed in.
    fn page_path(&self, file: &str) -> Option<PathBuf>;
    /// Writes `text` as the whole of the page `file`. False when it could not.
    fn write_page(&self, file: &str, text: &str) -> bool;
}

/// The words a block's Markdown `raw` shows, and their marks, as the page draws them at rest
/// (`page::inline::parse`): each stretch is its Markdown's own letters, the marks around it hidden.
pub fn words_of(raw: &str) -> Words {
    let mut words = Words::default();
    let mut at = 0;
    for segment in inline::parse(raw) {
        let length = units(&segment.text);
        let marked = Marked {
            from: at,
            to: at + length,
            bold: segment.marks.contains(&Mark::Bold),
            italic: segment.marks.contains(&Mark::Italic),
            strike: segment.marks.contains(&Mark::Strike),
            code: segment.marks.contains(&Mark::Code),
            link: segment.link.map(|link| link.href),
            image: segment.image.is_some(),
        };
        let plain = !(marked.bold || marked.italic || marked.strike || marked.code)
            && marked.link.is_none()
            && !marked.image;
        if !plain && length > 0 {
            words.marks.push(marked);
        }
        words.text.push_str(&segment.text);
        at += length;
    }
    words
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// A stretch of shown words and where it stands in its block's Markdown.
struct Stretch {
    shown: usize,
    raw: usize,
    length: usize,
}

fn stretches(raw: &str) -> Vec<Stretch> {
    let mut shown = 0;
    inline::parse(raw)
        .into_iter()
        .map(|segment| {
            let length = units(&segment.text);
            let stretch = Stretch {
                shown,
                raw: segment.raw_start,
                length,
            };
            shown += length;
            stretch
        })
        .collect()
}

/// Where shown words `from..to` stand in the Markdown `raw` they show. Typing at a caret goes
/// in after the letter before it, inside that letter's marks, as a text view gives typing the
/// look of the letter before the caret.
pub fn raw_range(raw: &str, from: usize, to: usize) -> (usize, usize) {
    let stretches = stretches(raw);
    let (from, to) = (from.min(to), from.max(to));
    let Some(first) = stretches.first() else {
        let end = units(raw);
        return (end, end);
    };
    if to == 0 {
        return (first.raw, first.raw);
    }
    let end = raw_after(&stretches, to - 1);
    if from == to {
        return (end, end);
    }
    (raw_before(&stretches, from), end)
}

/// The place in the Markdown just before shown letter `letter`.
fn raw_before(stretches: &[Stretch], letter: usize) -> usize {
    let stretch = stretches
        .iter()
        .find(|stretch| letter < stretch.shown + stretch.length)
        .or(stretches.last())
        .expect("a stretch");
    stretch.raw + letter.saturating_sub(stretch.shown).min(stretch.length)
}

/// The place in the Markdown just after shown letter `letter`.
fn raw_after(stretches: &[Stretch], letter: usize) -> usize {
    let stretch = stretches
        .iter()
        .find(|stretch| letter < stretch.shown + stretch.length)
        .or(stretches.last())
        .expect("a stretch");
    stretch.raw
        + (letter + 1)
            .saturating_sub(stretch.shown)
            .min(stretch.length)
}

/// The offset in the shown words of place `at` in the Markdown `raw`.
pub fn shown_offset(raw: &str, at: usize) -> usize {
    let mut shown = 0;
    for stretch in stretches(raw) {
        if at <= stretch.raw {
            break;
        }
        shown = stretch.shown + (at - stretch.raw).min(stretch.length);
    }
    shown
}

/// Whether a block's words are its source, shown and typed as written.
fn is_source(kind: &BlockKind) -> bool {
    matches!(kind, BlockKind::Code { .. } | BlockKind::Html { .. })
}

/// `text` with UTF-16 range `from..to` replaced by `with`, cut at letters.
fn spliced(text: &str, from: usize, to: usize, with: &str) -> String {
    let units = utf16(text);
    let to = to.min(units.len());
    let from = from.min(to);
    let mut out = units[..from].to_vec();
    out.extend(with.encode_utf16());
    out.extend_from_slice(&units[to..]);
    String::from_utf16_lossy(&out)
}

/// A block's Markdown with shown words `from..to` typed over with `text`, and where the caret
/// is in it after.
fn typed_raw(raw: &str, source: bool, (from, to): (usize, usize), text: &str) -> (String, usize) {
    if source {
        return (spliced(raw, from, to, text), from.min(to) + units(text));
    }
    let range = raw_range(raw, from, to);
    let edit = crate::page::inline_edit::replace_range(&utf16(raw), range, &utf16(text));
    (String::from_utf16_lossy(&edit.text), edit.caret)
}

impl Shown {
    fn of(page: &Page, index: usize) -> Self {
        let block = &page.blocks[index];
        let number = page.numbers.get(index).copied().flatten().unwrap_or(1);
        let kind = match &block.kind {
            BlockKind::Paragraph { text } => ShownKind::Paragraph {
                words: words_of(text),
            },
            BlockKind::Heading { level, text } => ShownKind::Heading {
                level: *level,
                words: words_of(text),
            },
            BlockKind::Bullet { indent, text } => ShownKind::Bullet {
                indent: *indent,
                words: words_of(text),
            },
            BlockKind::Numbered { indent, text } => ShownKind::Numbered {
                indent: *indent,
                number,
                words: words_of(text),
            },
            BlockKind::Todo {
                indent,
                checked,
                text,
            } => ShownKind::Todo {
                indent: *indent,
                checked: *checked,
                words: words_of(text),
            },
            BlockKind::Quote { text } => ShownKind::Quote {
                words: words_of(text),
            },
            BlockKind::Code { language, text } => ShownKind::Code {
                language: language.clone(),
                text: text.clone(),
                colours: None,
            },
            BlockKind::Html { text } => ShownKind::Html { text: text.clone() },
            BlockKind::Divider => ShownKind::Divider,
            BlockKind::Table { rows, .. } => ShownKind::Table {
                rows: rows
                    .iter()
                    .map(|cells| cells.iter().map(|cell| words_of(cell)).collect())
                    .collect(),
            },
            BlockKind::Media { caption, .. } => ShownKind::Media {
                caption: caption.clone(),
            },
            BlockKind::Player { .. } => ShownKind::Player,
        };
        Self {
            id: block.id.clone(),
            kind,
        }
    }
}

/// Every block of `page` as a device draws it.
pub fn shown(page: &Page) -> Vec<Shown> {
    (0..page.blocks.len())
        .map(|index| Shown::of(page, index))
        .collect()
}

/// The block the device saw when it made this step.
fn target_block(step: &Step) -> Option<&str> {
    match step {
        Step::Type { block, .. }
        | Step::Split { block, .. }
        | Step::Join { block }
        | Step::Tick { block }
        | Step::Turn { block, .. }
        | Step::Indent { block, .. } => Some(block),
        Step::Title { .. } | Step::Undo | Step::Redo => None,
    }
}

/// The block named `id`.
fn index_of(page: &Page, id: &str) -> Option<usize> {
    page.blocks.iter().position(|block| block.id == id)
}

/// Where a step left the caret, as the device names it.
fn landed(page: &Page, landing: Landing) -> Option<Landed> {
    let (index, caret) = landing?;
    let block = page.blocks.get(index)?;
    let at = match (caret, page.text(index)) {
        (Caret::Start, _) | (_, None) => 0,
        (Caret::End, Some(raw)) if is_source(&block.kind) => units(raw),
        (Caret::End, Some(raw)) => units(&words_of(raw).text),
        (Caret::At(at), Some(_)) if is_source(&block.kind) => at,
        (Caret::At(at), Some(raw)) => shown_offset(raw, at),
    };
    Some(Landed {
        block: block.id.clone(),
        at,
    })
}

/// Makes `step` on `page` as the computer's page editor makes it, and says where it left the
/// caret. A step that names no block of the page, or one that takes no such step, changes
/// nothing.
fn take(page: &mut Page, step: &Step) -> Landing {
    match step {
        Step::Type {
            block,
            cell: Some([row, column]),
            from,
            to,
            text,
        } => type_cell(page, block, (*row, *column), (*from, *to), text),
        Step::Type {
            block,
            cell: None,
            from,
            to,
            text,
        } => type_words(page, block, (*from, *to), text),
        Step::Split {
            block,
            from,
            to,
            new,
        } => split(page, block, (*from, *to), new),
        Step::Join { block } => index_of(page, block).and_then(|index| page.merge_backward(index)),
        Step::Tick { block } => tick(page, block),
        Step::Turn { block, into } => {
            index_of(page, block).and_then(|index| page.set_kind(index, into.kind()))
        }
        Step::Indent { block, out } => {
            let index = index_of(page, block)?;
            page.indent(index, !out);
            None
        }
        Step::Title { from, to, text } => retitle(page, (*from, *to), text),
        Step::Undo | Step::Redo => None,
    }
}

fn type_words(page: &mut Page, id: &str, range: (usize, usize), text: &str) -> Landing {
    let index = index_of(page, id)?;
    let source = is_source(&page.blocks[index].kind);
    let raw = page.text(index)?.to_owned();
    let (typed, caret) = typed_raw(&raw, source, range, text);
    page.set_text(index, &typed);
    let kind = &page.blocks[index].kind;
    if crate::page::edit::takes_shortcut(kind, &typed, caret) {
        return page.apply_shortcut(index, caret);
    }
    Some((index, Caret::At(caret)))
}

fn type_cell(
    page: &mut Page,
    id: &str,
    (row, column): (usize, usize),
    range: (usize, usize),
    text: &str,
) -> Landing {
    let index = index_of(page, id)?;
    let BlockKind::Table { rows, .. } = &page.blocks[index].kind else {
        return None;
    };
    let raw = rows.get(row)?.get(column)?.clone();
    let (typed, _) = typed_raw(&raw, false, range, text);
    page.set_table_cell(index, row, column, &typed);
    None
}

fn split(page: &mut Page, id: &str, (from, to): (usize, usize), new: &str) -> Landing {
    let index = index_of(page, id)?;
    let count = page.blocks.len();
    let (start, end) = match page.text(index) {
        Some(_) if is_source(&page.blocks[index].kind) => (from.min(to), from.max(to)),
        Some(raw) => raw_range(raw, from, to),
        None => return None,
    };
    let landing = page.split(index, start, end);
    if page.blocks.len() > count && index_of(page, new).is_none() {
        // The block a split makes is the one it did not keep the id of: below, or above when
        // Return at a line's start opened a line over it.
        let made = if page.blocks[index].id == id {
            index + 1
        } else {
            index
        };
        page.blocks[made].id = new.to_owned();
    }
    landing
}

fn tick(page: &mut Page, id: &str) -> Landing {
    let index = index_of(page, id)?;
    page.toggle_todo(index);
    None
}

fn retitle(page: &mut Page, (from, to): (usize, usize), text: &str) -> Landing {
    if page.states_title {
        let title = spliced(&page.title, from, to, text);
        // A title is one line.
        page.title = title.replace(['\n', '\r'], " ");
    }
    None
}

/// A page a device has open, as this computer keeps it between the device's batches.
struct Open {
    file: String,
    path: PathBuf,
    /// The file's name without `.md`: the title of a page that states none.
    name: String,
    /// What the file held when the page last read or wrote it.
    base: String,
    /// When the file was written, as last looked at.
    looks: Reads,
    /// The page with the ids the device was sent.
    page: Page,
    revision: u64,
    /// The next batch to save. A phone can keep counting across a computer restart.
    next_batch: Option<u64>,
    history: History,
    /// What the device draws code on, to send its blocks' colours for; `None` sends none.
    grounds: Option<Grounds>,
}

/// Why a page could not be read.
#[derive(Debug)]
pub enum Unread {
    /// No page of the drive that may be typed in has that id.
    NoPage,
    Read(std::io::Error),
    Unsaved,
    /// The file is larger than the computer's page view reads.
    TooLarge,
}

impl std::fmt::Display for Unread {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPage => write!(formatter, "no page of the drive may be typed in by that id"),
            Self::Unsaved => write!(formatter, "the change could not be saved"),
            Self::Read(error) => write!(formatter, "the page could not be read: {error}"),
            Self::TooLarge => write!(formatter, "the page is larger than a page is read at"),
        }
    }
}

impl From<std::io::Error> for Unread {
    fn from(error: std::io::Error) -> Self {
        Self::Read(error)
    }
}

/// The text of the page file at `path`, no larger than the computer's page view reads.
fn read_text(path: &Path) -> Result<String, Unread> {
    let details = std::fs::metadata(path)?;
    if !details.is_file() {
        return Err(Unread::NoPage);
    }
    if details.len() > crate::ffi::PAGE_MAX_BYTES {
        return Err(Unread::TooLarge);
    }
    Ok(std::fs::read_to_string(path)?)
}

/// The page `text` reads as, named `name` where it states no title.
fn read_page(name: &str, text: &str) -> Page {
    Page::from_file(
        name,
        text,
        crate::strings::LANGUAGES[0],
        &mut crate::page::create_block_id,
    )
}

impl Open {
    /// Every block as the device draws it, its code in its colours on the device's grounds.
    fn shown(&self) -> Vec<Shown> {
        let mut blocks = shown(&self.page);
        if let Some(grounds) = &self.grounds {
            colours::colour_blocks(&mut blocks, grounds, &mut Budget::default());
        }
        blocks
    }

    fn read(file: &str, files: &dyn PageFiles) -> Result<Self, Unread> {
        let path = files.page_path(file).ok_or(Unread::NoPage)?;
        // Looked at before it is read, so what is written between the two is a change.
        let looks = Reads::new(&path);
        let base = read_text(&path)?;
        let name = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Self {
            file: file.to_owned(),
            page: read_page(&name, &base),
            path,
            name,
            base,
            looks,
            revision: 1,
            next_batch: None,
            history: History::default(),
            grounds: None,
        })
    }

    /// Keep the device's ids on the blocks that survived the merge.
    fn merged(&self, ours: &Page, disk: &str) -> Page {
        let base = read_page(&self.name, &self.base);
        let merged = crate::page::merge::merge(&base, ours, read_page(&self.name, disk));
        let mut page = merged.page;
        for (ours_at, at) in merged.moved.iter().enumerate() {
            if let Some(block) = at.and_then(|at| page.blocks.get_mut(at)) {
                block.id.clone_from(&ours.blocks[ours_at].id);
            }
        }
        page
    }

    fn follow(&mut self, disk: String) {
        if disk != self.base {
            self.page = self.merged(&self.page, &disk);
            self.base = disk;
            self.history.clear();
            self.revision += 1;
        }
    }

    /// Whether the file holds something else than the page since the last look, so that what the
    /// device typed itself is no change.
    fn moved_on(&mut self) -> bool {
        self.looks.changed() && read_text(&self.path).map_or(true, |text| text != self.base)
    }

    /// A batch is acknowledged only once its changes are on disk. Keep the old page, ids
    /// and undo steps available for a retry if another writer got there first or saving failed.
    fn save(&self, files: &dyn PageFiles, page: &Page, disk: &str) -> Result<String, Unread> {
        let text = page.to_file();
        if read_text(&self.path)? != disk || (text != disk && !files.write_page(&self.file, &text))
        {
            return Err(Unread::Unsaved);
        }
        Ok(text)
    }

    fn history_step(&mut self, step: &Step, files: &dyn PageFiles) -> Result<(), Unread> {
        let redo = matches!(step, Step::Redo);
        let changed = if redo {
            self.history.redo(&mut self.page)
        } else {
            self.history.undo(&mut self.page)
        };
        if !changed {
            return Ok(());
        }
        match self.save(files, &self.page, &self.base) {
            Ok(text) => {
                self.base = text;
                self.revision += 1;
                Ok(())
            }
            Err(error) => {
                if redo {
                    self.history.undo(&mut self.page);
                } else {
                    self.history.redo(&mut self.page);
                }
                Err(error)
            }
        }
    }

    /// Apply the edits to the page the device saw, before merging a concurrent change.
    /// Otherwise a rewrite of the same paragraph drops its id and the device's words.
    fn edit(&mut self, steps: &[Step], files: &dyn PageFiles) -> Result<Option<Landed>, Unread> {
        let disk = read_text(&self.path)?;
        if let [step @ (Step::Undo | Step::Redo)] = steps {
            self.follow(disk);
            self.history_step(step, files)?;
            return Ok(None);
        }
        let mut page = self.page.clone();
        let mut landing = None;
        for step in steps {
            if target_block(step).is_some_and(|id| index_of(&page, id).is_none()) {
                return Err(Unread::Unsaved);
            }
            landing = take(&mut page, step).or(landing);
        }
        let landing = landed(&page, landing);
        if disk != self.base {
            page = self.merged(&page, &disk);
        }
        let text = self.save(files, &page, &disk)?;
        self.follow(disk);
        if self.page.title != page.title || self.page.blocks != page.blocks {
            self.history.record(&self.page);
            self.revision += 1;
        }
        self.page = page;
        self.base = text;
        Ok(landing)
    }

    fn sent(&self, known: Option<u64>, landing: Option<Landed>) -> Sent {
        let changed = known != Some(self.revision);
        Sent {
            revision: self.revision,
            title: self.page.title.clone(),
            titled: self.page.states_title,
            blocks: changed.then(|| self.shown()),
            landing,
            undo: self.history.can_undo(),
            redo: self.history.can_redo(),
        }
    }
}

/// The pages each device has open here, by the device's key, so a link that ends and comes
/// back finds them as they were.
#[derive(Default)]
pub struct Pages {
    open: HashMap<Key, Vec<Open>>,
}

impl Pages {
    /// The page `file` as `device` is sent it: opened when it is not open yet, else brought up
    /// to its file. With `known`, the revision the device has, the blocks are left out when the
    /// page is as it was then. With `grounds`, what the device draws code on, its code blocks
    /// come in their colours, from then on; grounds it did not say before send every block.
    pub fn look(
        &mut self,
        device: Key,
        file: &str,
        known: Option<u64>,
        grounds: Option<Grounds>,
        files: &dyn PageFiles,
    ) -> Result<Sent, Unread> {
        let open = self.opened(device, file, Some(files))?;
        open.follow(read_text(&open.path)?);
        let known = known.filter(|_| open.grounds == grounds);
        open.grounds = grounds;
        Ok(open.sent(known, None))
    }

    /// Makes batch `batch` of `steps` in the page `file`, and writes it. A batch made already
    /// (sent again after the link came back) is not made again.
    pub fn edit(
        &mut self,
        device: Key,
        file: &str,
        batch: u64,
        steps: &[Step],
        files: &dyn PageFiles,
    ) -> Result<Sent, Unread> {
        // Only a lookup opens a page. After a restart even a title edit, which has no
        // block id, must not be replayed against a fresh copy of the file.
        let open = self.opened(device, file, None)?;
        // The first attempt sets the sequence even if its write fails, so no later
        // acknowledgement can make the phone discard a batch that never reached disk.
        let next = *open.next_batch.get_or_insert(batch);
        if batch < next {
            return Ok(open.sent(None, None));
        }
        if batch != next {
            return Err(Unread::Unsaved);
        }
        let following = batch.checked_add(1).ok_or(Unread::Unsaved)?;
        let landing = open.edit(steps, files)?;
        open.next_batch = Some(following);
        Ok(open.sent(None, landing))
    }

    /// The pages `device` has open whose files someone else changed, each change said once. They
    /// stay as the device has them until it asks: the steps it is typing name their blocks.
    pub fn changed(&mut self, device: &Key) -> Vec<String> {
        let open = self.open.get_mut(device).into_iter().flatten();
        open.filter_map(|page| page.moved_on().then(|| page.file.clone()))
            .collect()
    }

    /// `device` left the page `file`.
    pub fn close(&mut self, device: Key, file: &str) {
        if let Some(open) = self.open.get_mut(&device) {
            open.retain(|page| page.file != file);
        }
    }

    /// Lets go of every page `device` has open, as when it is forgotten.
    pub fn forget(&mut self, device: &Key) {
        self.open.remove(device);
    }

    fn opened(
        &mut self,
        device: Key,
        file: &str,
        open_from: Option<&dyn PageFiles>,
    ) -> Result<&mut Open, Unread> {
        let pages = self.open.entry(device).or_default();
        if let Some(at) = pages.iter().position(|page| page.file == file) {
            // The page used last is kept longest.
            let page = pages.remove(at);
            pages.push(page);
        } else {
            let page = Open::read(file, open_from.ok_or(Unread::NoPage)?)?;
            if pages.len() >= OPEN_MOST {
                pages.remove(0);
            }
            pages.push(page);
        }
        Ok(pages.last_mut().expect("the page just put last"))
    }
}
