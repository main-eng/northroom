//! Words selected across a page's fields: from a place between two letters of one field to a
//! place in another, the title, a table's cells and captions included, as a browser selects a
//! page. A selection inside one field is the field's own (`page::editor`); this is what a drag
//! makes once it leaves the field it began in.
//!
//! Offsets are UTF-16 units of a field's text as written, its Markdown marks included. A mark
//! an end falls inside of is kept whole on the side that is copied or left
//! (`page::inline_edit`), so neither the copy nor the page is left with half a `**`.

use crate::page::edit::{join_texts, split_text, text_mut, text_of};
use crate::page::editor::{field_text, first_field, last_field, Field};
use crate::page::inline_edit::{is_at_start, replace_range, slice, snap_offset, widen_to_images};
use crate::page::{create_block_id, Block, BlockKind, Page};
use std::ops::Range;

/// A place between two letters of a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub field: Field,
    /// UTF-16 units into the field's text.
    pub at: usize,
}

/// What is selected: from where the drag began to where the pointer is, either way round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Words {
    pub from: Place,
    pub to: Place,
}

/// Where a field comes in the order a page is read: the title, then each block, a table's cells
/// row by row.
type Order = (usize, usize, usize);

fn order(field: Field) -> Order {
    match field {
        Field::Title => (0, 0, 0),
        Field::Block(block) | Field::Caption(block) => (block + 1, 0, 0),
        Field::Cell { block, row, column } => (block + 1, row, column),
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Whether `field` holds words with Markdown marks: a block's that is not source.
pub(crate) fn is_formatted(page: &Page, field: Field) -> bool {
    match field {
        Field::Block(block) => page.blocks.get(block).is_some_and(|block| {
            !matches!(block.kind, BlockKind::Code { .. } | BlockKind::Html { .. })
        }),
        Field::Title | Field::Cell { .. } | Field::Caption(_) => false,
    }
}

/// `range` of `field`'s text `text`, with every mark it crosses closed again.
fn cut_out(page: &Page, field: Field, text: &str, range: &Range<usize>) -> String {
    let raw = units(text);
    let taken = if is_formatted(page, field) {
        slice(&raw, (range.start, range.end))
    } else {
        raw.get(range.clone()).unwrap_or_default().to_vec()
    };
    String::from_utf16_lossy(&taken)
}

fn plain(text: String) -> Block {
    Block {
        id: create_block_id(),
        kind: BlockKind::Paragraph { text },
    }
}

impl Words {
    /// Every word of `page`, from its title to its last field; `None` when only the title has
    /// any.
    pub fn all(page: &Page) -> Option<Self> {
        let last = last_field(page)?;
        Some(Self {
            from: Place {
                field: Field::Title,
                at: 0,
            },
            to: Place {
                field: last,
                at: length(&field_text(page, last)),
            },
        })
    }

    /// Its two ends, the earlier first.
    pub fn ends(&self) -> (Place, Place) {
        let key = |place: &Place| (order(place.field), place.at);
        if key(&self.from) <= key(&self.to) {
            (self.from, self.to)
        } else {
            (self.to, self.from)
        }
    }

    /// The part of `field`'s text `text` that is selected, an image taken whole or not at all;
    /// `None` when the selection does not reach the field.
    pub fn within(&self, page: &Page, field: Field, text: &str) -> Option<Range<usize>> {
        let (first, last) = self.ends();
        let here = order(field);
        if here < order(first.field) || here > order(last.field) {
            return None;
        }
        let end = length(text);
        let from = if field == first.field { first.at } else { 0 };
        let until = if field == last.field { last.at } else { end };
        let (from, until) = (from.min(end), until.min(end));
        if from >= until || !is_formatted(page, field) {
            return Some(from..until.max(from));
        }
        let raw = units(text);
        let (from, until) = (snap_offset(&raw, from), snap_offset(&raw, until));
        let (from, until) = widen_to_images(&raw, from, until);
        Some(from..until.max(from))
    }

    /// Whether `place` is in it, its two ends included.
    pub fn holds(&self, place: &Place) -> bool {
        let key = |place: &Place| (order(place.field), place.at);
        let (first, last) = self.ends();
        (key(&first)..=key(&last)).contains(&key(place))
    }

    /// Whether block `block`, which holds no words of its own (a rule, a player, a picture), is
    /// between the two ends.
    pub fn covers(&self, block: usize) -> bool {
        let (first, last) = self.ends();
        order(first.field).0 < block + 1 && block + 1 < order(last.field).0
    }

    /// Whether every cell of table `block`, whose cells are `rows`, is selected whole.
    fn takes_table(&self, page: &Page, block: usize, rows: &[Vec<String>]) -> bool {
        let whole = |row: usize, column: usize| {
            let text = &rows[row][column];
            self.within(page, Field::Cell { block, row, column }, text) == Some(0..length(text))
        };
        rows.iter()
            .enumerate()
            .all(|(row, cells)| (0..cells.len()).all(|column| whole(row, column)))
    }

    /// The cells selected of table `block`: a line a row, a tab between two cells, as a
    /// spreadsheet pastes them.
    fn cells(&self, page: &Page, block: usize, rows: &[Vec<String>]) -> String {
        let mut lines = Vec::new();
        for (row, cells) in rows.iter().enumerate() {
            let taken: Vec<String> = cells
                .iter()
                .enumerate()
                .filter_map(|(column, text)| {
                    let field = Field::Cell { block, row, column };
                    let range = self.within(page, field, text)?;
                    Some(cut_out(page, field, text, &range))
                })
                .collect();
            if !taken.is_empty() {
                lines.push(taken.join("\t"));
            }
        }
        lines.join("\n")
    }

    /// What is selected of block `index` as a block to copy: itself when all of it is, else the
    /// words taken. One whose start is not selected is plain words, since its bullet, number or
    /// `#` was not selected either; code stays code.
    fn copied_block(&self, page: &Page, index: usize) -> Option<Block> {
        let block = &page.blocks[index];
        match &block.kind {
            BlockKind::Divider | BlockKind::Player { .. } => {
                self.covers(index).then(|| block.clone())
            }
            BlockKind::Media { caption, .. } => {
                let range = self.within(page, Field::Caption(index), caption)?;
                if self.covers(index) {
                    return Some(block.clone());
                }
                let field = Field::Caption(index);
                (!range.is_empty()).then(|| plain(cut_out(page, field, caption, &range)))
            }
            BlockKind::Table { rows, .. } => {
                if self.takes_table(page, index, rows) {
                    return Some(block.clone());
                }
                let cells = self.cells(page, index, rows);
                (!cells.is_empty()).then(|| plain(cells))
            }
            kind => self.copied_line(page, index, text_of(kind)?),
        }
    }

    /// `copied_block` for one that holds the line `text`.
    fn copied_line(&self, page: &Page, index: usize, text: &str) -> Option<Block> {
        let (block, field) = (&page.blocks[index], Field::Block(index));
        let range = self.within(page, field, text)?;
        if self.covers(index) || range == (0..length(text)) {
            return Some(block.clone());
        }
        if range.is_empty() {
            return None;
        }
        let words = cut_out(page, field, text, &range);
        if is_formatted(page, field) && !is_at_start(&units(text), range.start) {
            return Some(plain(words));
        }
        let mut taken = block.clone();
        *text_mut(&mut taken.kind)? = words;
        Some(taken)
    }

    /// What is selected of `page`, as Markdown. The title is its heading when it is selected
    /// from its start, else the words taken of it.
    pub fn copied(&self, page: &Page) -> String {
        let mut taken: Vec<Block> = Vec::new();
        if let Some(range) = self.within(page, Field::Title, &page.title) {
            let text = cut_out(page, Field::Title, &page.title, &range);
            if !text.is_empty() {
                taken.push(match range.start {
                    0 => Block {
                        id: create_block_id(),
                        kind: BlockKind::Heading { level: 1, text },
                    },
                    _ => plain(text),
                });
            }
        }
        taken.extend((0..page.blocks.len()).filter_map(|index| self.copied_block(page, index)));
        crate::page::markdown_from_blocks(&taken)
    }
}

/// What a cut leaves of a block.
enum Left {
    /// Nothing: the block goes.
    Gone,
    Kept(BlockKind),
}

/// What comes after a cut, which decides where the caret goes when whole blocks went from where
/// the selection began.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// Nothing: the caret goes to what took their place, when it can hold one.
    Nothing,
    /// Text is put there: it has a line of its own, since what took their place is not what was
    /// written over, and may hold no text.
    Text,
}

impl Page {
    /// Takes the words `selected` out of the page. Lines the selection began and ended in are
    /// joined, as in any text; a table or picture it ends in keeps its place and loses only the
    /// words selected, and what is between the two goes. The title loses its words only where
    /// the file holds them (`states_title`), since otherwise they are the file's name, and it is
    /// never left empty. Returns the place the caret goes, in the page as it is now.
    pub fn cut_words(&mut self, selected: &Words, after: After) -> Option<Place> {
        let (first, last) = selected.ends();
        let title = selected.within(self, Field::Title, &self.title);
        let landing = self.cut_blocks(selected, first.field, last.field, after);
        let Some(range) = title.filter(|range| !range.is_empty()) else {
            self.derive();
            return landing;
        };
        let raw = units(&self.title);
        let rest = [&raw[..range.start], &raw[range.end..]].concat();
        let rest = String::from_utf16_lossy(&rest).trim().to_owned();
        if self.states_title && !rest.is_empty() {
            self.title = rest;
        }
        self.derive();
        landing
    }

    /// `cut_words` for the blocks: the caret's place when it goes in one.
    fn cut_blocks(
        &mut self,
        selected: &Words,
        first: Field,
        last: Field,
        after: After,
    ) -> Option<Place> {
        let end = last.block()?;
        if let (Field::Block(from), Field::Block(until)) = (first, last) {
            return self.join_across(selected, from, until);
        }
        let start = first.block().unwrap_or(0);
        let kept: Vec<Left> = (start..=end.min(self.blocks.len().checked_sub(1)?))
            .map(|index| self.left_of(selected, index))
            .collect();
        let began_in = matches!(kept.first(), Some(Left::Kept(_))) && first.block().is_some();
        let went = matches!(kept.first(), Some(Left::Gone));
        let mut index = start;
        for left in kept {
            match left {
                Left::Gone => {
                    self.blocks.remove(index);
                }
                Left::Kept(kind) => {
                    self.blocks[index].kind = kind;
                    index += 1;
                }
            }
        }
        if self.blocks.is_empty() || (went && after == After::Text) {
            self.blocks.insert(start, plain(String::new()));
        }
        // The caret stays where the selection began when that is still there.
        if began_in {
            let at = selected.ends().0.at.min(length(&field_text(self, first)));
            return Some(Place { field: first, at });
        }
        let at = start.min(self.blocks.len() - 1);
        let field = first_field(self, Some(at))?;
        Some(Place { field, at: 0 })
    }

    /// The words before the selection in line `from` and after it in line `until`, on one line
    /// of `from`'s kind, with nothing left between.
    fn join_across(&mut self, selected: &Words, from: usize, until: usize) -> Option<Place> {
        let (head, tail) = (
            self.blocks.get(from)?.kind.clone(),
            self.blocks.get(until)?.kind.clone(),
        );
        let (left, right) = (text_of(&head)?, text_of(&tail)?);
        let cut_left = selected.within(self, Field::Block(from), left)?;
        let cut_right = selected.within(self, Field::Block(until), right)?;
        let (before, _) = split_text(&head, left, cut_left.start, length(left));
        let (_, after) = split_text(&tail, right, 0, cut_right.end);
        let (joined, seam) = join_texts(&head, &before, &tail, &after);
        let _ = self.set_text(from, &joined);
        self.blocks.drain(from + 1..=until);
        Some(Place {
            field: Field::Block(from),
            at: seam,
        })
    }

    /// What is left of block `index` without the words `selected` of it.
    fn left_of(&self, selected: &Words, index: usize) -> Left {
        let mut kind = self.blocks[index].kind.clone();
        let whole = selected.covers(index)
            || match &mut kind {
                BlockKind::Table { rows, .. } => {
                    let whole = selected.takes_table(self, index, rows);
                    self.cut_cells(selected, index, rows);
                    whole
                }
                BlockKind::Media { caption, .. } => {
                    self.cut_field(selected, Field::Caption(index), caption);
                    false
                }
                other => text_mut(other).is_some_and(|text| {
                    self.cut_field(selected, Field::Block(index), text) && text.is_empty()
                }),
            };
        if whole {
            Left::Gone
        } else {
            Left::Kept(kind)
        }
    }

    /// Takes the words `selected` out of the cells of the table block `block`.
    fn cut_cells(&self, selected: &Words, block: usize, rows: &mut [Vec<String>]) {
        for (row, cells) in rows.iter_mut().enumerate() {
            for (column, text) in cells.iter_mut().enumerate() {
                self.cut_field(selected, Field::Cell { block, row, column }, text);
            }
        }
    }

    /// Takes the words `selected` out of `text`, which `field` holds; whether the selection
    /// reaches it.
    fn cut_field(&self, selected: &Words, field: Field, text: &mut String) -> bool {
        let Some(range) = selected.within(self, field, text) else {
            return false;
        };
        let raw = units(text);
        let rest = if is_formatted(self, field) {
            replace_range(&raw, (range.start, range.end), &[]).text
        } else {
            [&raw[..range.start], &raw[range.end..]].concat()
        };
        *text = String::from_utf16_lossy(&rest);
        true
    }
}
