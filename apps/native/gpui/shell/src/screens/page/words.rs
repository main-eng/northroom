//! Words selected by dragging across the page: from one line into another, the title, a table's
//! cells and captions included. The core holds the selection and says what each slot has of it
//! (`page_words`, `page_field_words`); this finds the place under the pointer and marks what is
//! selected, both with the layout the text field uses (`field`), so a selection looks the same
//! inside one line and across many.

use super::field::{Field, Slot};
use super::{Page, marks};
use crate::screens::drag_edge::{DragEdge, DragSelects, Room};
use gpui::{App, Bounds, Context, Pixels, Point, Window, px};
use kit::controls::edit::{from_utf16, range_from_utf16, to_utf16, word_at};
use kit::core::{c, contains, frame, rect, text};
use kit::nr::*;
use kit::text::Layer;
use kit::theme::{Token, mixed};
use northroom_core::ffi::{PageFieldWords, field_of, page_field_words, page_select, page_words};
use northroom_core::page::editor;
use northroom_core::page::words::Place;
use std::collections::HashMap;

/// How wide an empty line is marked, so a selection across it has no gap.
const EMPTY_LINE: f32 = 6.0;

/// A press that may select, until the button comes up.
#[derive(Default)]
pub struct Drag {
    /// Where it began. `None` where a press selects nothing: on a button, a picture, a player.
    pub from: Option<Place>,
    /// The link pressed, opened when the button comes up unless the pointer moved away first:
    /// its address, whether ⌥ was held, and where the press was.
    pub link: Option<(String, bool, Point<Pixels>)>,
    pub edge: DragEdge,
}

/// What a selection across the page marks, in page points.
pub struct Selected {
    slots: Vec<Marked>,
    /// The blocks between its ends that hold no words.
    blocks: Vec<Bounds<Pixels>>,
}

/// What it marks of one slot.
struct Marked {
    room: Bounds<Pixels>,
    lines: Vec<Bounds<Pixels>>,
    pictures: Vec<Bounds<Pixels>>,
}

/// The slots' words laid out as they are at rest, by slot, until the page is laid out again.
#[derive(Default)]
pub struct Resting(HashMap<usize, Field>);

impl Resting {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Slot `index`, which is `slot`, holding `words`.
    fn field(&mut self, index: usize, slot: &Slot, words: &PageFieldWords) -> &mut Field {
        let made = || Field::new(slot.clone(), words.text.clone(), 0, words.formatted);
        let field = self.0.entry(index).or_insert_with(made);
        if field.text != words.text {
            *field = made();
        }
        field
    }
}

fn named(slot: &Slot) -> Option<editor::Field> {
    field_of(slot.field(), slot.block, slot.row, slot.column)
}

/// The slot whose words a point is on or nearest to: one level with it, the nearest sideways,
/// or else the lowest that starts above it, or the first of all.
fn slot_near(slots: &[Slot], at: Point<Pixels>) -> Option<usize> {
    let all = || slots.iter().map(|slot| slot.frame).enumerate();
    let aside = |frame: &Bounds<Pixels>| (frame.left() - at.x).max(at.x - frame.right());
    all()
        .filter(|(_, frame)| frame.top() <= at.y && at.y < frame.bottom())
        .min_by(|(_, one), (_, other)| {
            let zero = px(0.0);
            f32::from(aside(one).max(zero)).total_cmp(&f32::from(aside(other).max(zero)))
        })
        .or_else(|| {
            all()
                .filter(|(_, frame)| frame.top() <= at.y)
                .max_by(|(_, one), (_, other)| f32::from(one.top()).total_cmp(&other.top().into()))
        })
        .or_else(|| all().next())
        .map(|(index, _)| index)
}

impl Page {
    /// The place between two letters nearest page point `at`.
    pub(super) fn place_at(&mut self, at: Point<Pixels>) -> Option<Place> {
        let laid = self.laid.as_ref()?;
        let index = slot_near(&laid.slots, at)?;
        let slot = laid.slots[index].clone();
        let drawn = laid.is_drawn(&slot);
        let field = named(&slot)?;
        let open = self.field.as_mut().filter(|open| open.slot == slot);
        let words = match open {
            Some(open) => open,
            None => self.resting.field(index, &slot, &page_field_words(field)?),
        };
        let inside = at - slot.frame.origin;
        // A diagram shows none of its words, so it is taken whole or not at all.
        let edge = if drawn {
            slot.frame.size.height / 2.0
        } else {
            slot.frame.size.height
        };
        let found = if inside.y < px(0.0) || (drawn && inside.y < edge) {
            0
        } else if inside.y >= edge {
            words.text.len()
        } else {
            words.laid().index_at(inside)
        };
        Some(Place {
            field,
            at: to_utf16(&words.text, found),
        })
    }

    /// The two ends of the word page point `at` is on; `None` beside the words.
    pub(super) fn word_places(&mut self, at: Point<Pixels>) -> Option<(Place, Place)> {
        let laid = self.laid.as_ref()?;
        let index = slot_near(&laid.slots, at)?;
        let slot = laid.slots[index].clone();
        let field = named(&slot)?;
        let words = self.resting.field(index, &slot, &page_field_words(field)?);
        let letter = words.letter_at(at - slot.frame.origin)?;
        let word = word_at(&words.text, letter);
        let place = |found| Place {
            field,
            at: to_utf16(&words.text, found),
        };
        let has_letters = words.text[word.clone()].chars().any(char::is_alphanumeric);
        has_letters.then(|| (place(word.start), place(word.end)))
    }

    /// The file of the picture page point `at` is on.
    pub(super) fn picture_at(&mut self, at: Point<Pixels>) -> Option<String> {
        let mut slots = self.laid.as_ref()?.slots.iter().enumerate();
        let (index, slot) = slots.find(|(_, slot)| contains(&slot.frame, at))?;
        let slot = slot.clone();
        let words = self
            .resting
            .field(index, &slot, &page_field_words(named(&slot)?)?);
        let id = words.laid().picture_on(at - slot.frame.origin)?;
        let id = c(id);
        // SAFETY: a NUL-terminated id.
        let path = text(&unsafe { nr_entry_path(id.as_ptr()) });
        (!path.is_empty()).then_some(path)
    }

    /// Whether page point `at` is on a block that shows as a diagram, not as its words.
    pub(super) fn is_on_drawn(&self, at: Point<Pixels>) -> bool {
        self.laid.as_ref().is_some_and(|laid| {
            let mut under = laid.slots.iter().filter(|slot| contains(&slot.frame, at));
            under.any(|slot| laid.is_drawn(slot))
        })
    }

    /// What is selected across the page, where it shows.
    fn marked(&mut self) -> Vec<Marked> {
        let Some(laid) = self.laid.as_ref().filter(|_| page_words().is_some()) else {
            return Vec::new();
        };
        let (origin, shown) = (self.origin(), self.frame);
        let near = |frame: &Bounds<Pixels>| {
            origin.y + frame.top() < shown.bottom() && origin.y + frame.bottom() > shown.top()
        };
        let mut marked = Vec::new();
        for (index, slot) in laid.slots.iter().enumerate() {
            let Some(words) = named(slot)
                .filter(|_| near(&slot.frame))
                .and_then(page_field_words)
            else {
                continue;
            };
            let Some(selected) = words.selected.clone() else {
                continue;
            };
            let selected = range_from_utf16(&words.text, &selected);
            let place = |found: Vec<Bounds<Pixels>>| {
                let moved = |found: Bounds<Pixels>| found + slot.frame.origin;
                found.into_iter().map(moved).collect::<Vec<_>>()
            };
            let (lines, pictures) = if words.text.is_empty() {
                let line = frame(0.0, 0.0, EMPTY_LINE, slot.line_height);
                (place(vec![line]), Vec::new())
            } else if laid.is_drawn(slot) && !selected.is_empty() {
                (Vec::new(), vec![slot.frame])
            } else {
                let laid = self.resting.field(index, slot, &words).laid();
                (
                    place(laid.selection(&selected)),
                    place(laid.pictures_selected(&selected)),
                )
            };
            marked.push(Marked {
                room: slot.frame,
                lines,
                pictures,
            });
        }
        marked
    }

    /// The blocks between the selection's ends that hold no words (a rule, a player, a
    /// picture), where they show.
    fn blocks_marked(&self) -> Vec<Bounds<Pixels>> {
        let (Some(words), Some(laid)) = (page_words(), &self.laid) else {
            return Vec::new();
        };
        let has_words = |block: usize| {
            let block = block as i64;
            let of = |slot: &Slot| slot.block == block && !slot.caption;
            laid.slots.iter().any(of)
        };
        let origin = self.origin();
        laid.blocks
            .iter()
            .enumerate()
            .filter(|(block, frame)| {
                words.covers(*block)
                    && origin.y + frame.top() < self.frame.bottom()
                    && origin.y + frame.bottom() > self.frame.top()
                    && !has_words(*block)
            })
            .map(|(_, frame)| *frame)
            .collect()
    }

    /// What a selection across the page marks of what shows.
    pub(super) fn selected(&mut self) -> Selected {
        Selected {
            slots: self.marked(),
            blocks: self.blocks_marked(),
        }
    }
}

impl Selected {
    /// Paints `drawn`, the marks of a page at `origin` that show, each with its room in the
    /// page, and marks what is selected: under the letters and over inline code's grounds, as
    /// the open field marks its own.
    pub fn paint(
        &self,
        drawn: &[(&NrCardMark, &NrRect)],
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let tint = mixed(Token::Primary, 0.25);
        let mut over = Vec::new();
        for &(mark, bounds) in drawn {
            let middle = rect(bounds).center();
            let words = mark.kind == NrMarkKind::PageWords;
            if words && self.slots.iter().any(|slot| contains(&slot.room, middle)) {
                marks::paint_layer(window, cx, &mark.words, origin, Layer::Grounds);
                over.push(mark);
            } else {
                marks::paint(window, cx, mark, origin);
            }
        }
        for line in self.slots.iter().flat_map(|slot| &slot.lines) {
            window.paint_quad(gpui::fill(*line + origin, tint));
        }
        for mark in over {
            marks::paint_layer(window, cx, &mark.words, origin, Layer::Ink);
        }
        let pictures = self.slots.iter().flat_map(|slot| &slot.pictures);
        for frame in pictures.chain(&self.blocks) {
            kit::draw::rounded(window, *frame + origin, tint, 6.0);
        }
    }
}

impl DragSelects for Page {
    fn room(&mut self) -> Option<Room<'_>> {
        Some(Room {
            shown: self.frame,
            down: &mut self.scroller,
            across: None,
            edge: &mut self.drag.edge,
        })
    }

    /// From where the press began to `at`: the open field's words while both are in it, and
    /// from one line into another the words between (`page_select`).
    fn select_to(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(from), Some(to)) = (self.drag.from, self.place_at(self.in_page(at))) else {
            return;
        };
        // A press that has not left its place yet opens no line.
        if from == to && self.field.is_none() && page_words().is_none() {
            return;
        }
        let said = page_select(from, to, &self.typing());
        if self.run(said, window, cx).taken {
            return;
        }
        if let Some(field) = &mut self.field {
            let index = from_utf16(&field.text, to.at);
            field.select_to(index);
            self.selection_changed(window, cx);
        }
    }
}

impl super::Laid {
    /// Whether `slot`'s words show as a diagram, not as letters.
    fn is_drawn(&self, slot: &Slot) -> bool {
        self.diagrams
            .iter()
            .any(|diagram| contains(&slot.frame, *diagram))
    }
}
