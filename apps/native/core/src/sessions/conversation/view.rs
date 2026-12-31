//! Which of a conversation's parts are in view, and where: only those are laid out.
//!
//! A conversation grows at its end all day and may hold thousands of parts, so its whole height
//! is never worked out. A part is laid out when it comes into view and kept while it is near;
//! the rest count for an estimate of their height in how long the scrollbar says the
//! conversation is. The place held is the part at the top of the view and how much of it is
//! above the view, or the conversation's end. So what the person reads stays where it is while
//! parts arrive under it and while estimates above it are replaced by heights, and a view at
//! the end stays at the end.
//!
//! It also holds what is selected (`select`), which is in places of the conversation and not
//! of the view, so it stays as the view moves.

use super::find;
use super::hit::{target, Target};
use super::layout::{
    copy_button, ends_turn, scroll_code, sheet_button, source_button, speak_button, Laid, Looks,
    LATEST_FAR,
};
use super::select::{
    answer, around, copied, is_on, marked_with, place_at, selected_ink, At, Selected,
};
use crate::board::card::{Ink, Mark};
use crate::board::Frame;
use crate::page::layout::Diagram;
use crate::sessions::history::Part;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// A part not yet laid out counts for this much until any is, then for the mean of those that
/// were.
const HEIGHT_GUESSED: f64 = 80.0;
/// Parts this many before and after the ones in view stay laid out.
const KEPT_NEAR: usize = 8;
/// A move of more than this many views is a jump to a place (the scrollbar's knob dragged, a
/// press on its track) and not a scroll through every part on the way.
const JUMP_VIEWS: f64 = 2.0;
/// How fast a selection dragged past the view's top or bottom scrolls it, in points a second:
/// the least, what each point the pointer is past the edge adds, and the most. A second the
/// window was not drawn in counts for no more than `EDGE_GAP_MOST`.
const EDGE_LEAST: f64 = 60.0;
const EDGE_PER_POINT: f64 = 12.0;
const EDGE_MOST: f64 = 3000.0;
const EDGE_GAP_MOST: f64 = 0.1;

/// How far a view `height` tall scrolls in `seconds` while a selection is dragged with the
/// pointer `y` from its top: up it (negative) above the top, down it under the bottom, the
/// faster the further past, and not at all while the pointer is in the view.
pub fn edge_scroll(y: f64, height: f64, seconds: f64) -> f64 {
    let past = if y < 0.0 {
        y
    } else if y > height {
        y - height
    } else {
        return 0.0;
    };
    let pace = (EDGE_LEAST + past.abs() * EDGE_PER_POINT).min(EDGE_MOST);
    pace.copysign(past) * seconds.clamp(0.0, EDGE_GAP_MOST)
}

/// How strong the marks under the words found are, in amber as a browser marks them: every
/// match, and the one shown.
const FOUND: f64 = 0.3;
const FOUND_SHOWN: f64 = 0.65;
/// A match brought into view is put this far down it, as a share of its height.
const REVEALED_AT: f64 = 1.0 / 3.0;
/// The room a line of a match takes, for whether it is in view already.
const REVEALED_LINE: f64 = 24.0;

/// A code block in view: its part, its place among the part's code blocks, and its ground, `y`
/// from the view's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodeAt {
    pub part: usize,
    pub code: usize,
    pub ground: Frame,
}

/// The button in view that opens a table as a sheet: the table's part, its place among the
/// part's code blocks, and the button's square, `y` from the view's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetAt {
    pub part: usize,
    pub code: usize,
    pub square: Frame,
}

/// A button in view that copies: its part, the code block it copies (none for the answer the
/// part ends), and its square, `y` from the view's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CopyAt {
    pub part: usize,
    pub code: Option<usize>,
    pub square: Frame,
}

/// The button in view that reads an answer aloud: the part the answer ends with, and its
/// square, `y` from the view's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeakAt {
    pub part: usize,
    pub square: Frame,
}

/// The button in view that edits something the person said: its part, and its square, `y`
/// from the view's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditAt {
    pub part: usize,
    pub square: Frame,
}

/// The button in view that shows a diagram's source, or its diagram again: the code block's
/// part and its place among the part's code blocks, its square, `y` from the view's top, and
/// how the block shows now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceAt {
    pub part: usize,
    pub code: usize,
    pub square: Frame,
    pub shows: Diagram,
}

/// The words being found, and the match shown, once one is.
#[derive(Clone, Debug, PartialEq)]
struct Finding {
    query: String,
    shown: Option<Selected>,
}

/// How the person has the steps of one part show: each on its line where one line stands
/// for them otherwise, and the steps among them whose holdings show under their lines.
#[derive(Clone, Copy, Debug)]
pub struct Unfolded<'a> {
    pub listed: bool,
    pub steps: &'a BTreeSet<usize>,
}

/// No step's holdings show.
static NO_STEPS: BTreeSet<usize> = BTreeSet::new();

/// Lays out the part with this place in the conversation at the view's width, its steps as
/// the person has them show.
pub type Lay<'a> = dyn FnMut(usize, &Part, Unfolded) -> Laid + 'a;

/// Where the view is in the conversation.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// At the end, and staying there as parts arrive.
    End,
    /// `part` is at the top, with `above` points of it over the view's top.
    At { part: usize, above: f64 },
}

/// One part in view: which, and where its top is from the view's top (negative above it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InView {
    pub part: usize,
    pub top: f64,
}

/// What a view shows, and what its scrollbar says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub parts: Vec<InView>,
    /// How long the conversation is, as far as it is known, and how far down it the view's top
    /// is.
    pub length: f64,
    pub offset: f64,
}

/// The sum and count of measured parts in a group. The scrollbar needs both:
/// unmeasured parts count for the current mean, which changes as the view moves.
#[derive(Clone, Copy, Default)]
struct Measured {
    height: f64,
    count: usize,
}

const GROUP: usize = 128;

/// A view of one conversation.
pub struct View {
    /// The room above the conversation's first part.
    lead: f64,
    /// The width the parts are laid out at, and the faces (`typeface::epoch`).
    width: f64,
    faces: u64,
    /// Each part's height once it was laid out at `width`.
    heights: Vec<Option<f64>>,
    groups: Vec<Measured>,
    /// The parts laid out now: those in view and near it.
    laid: BTreeMap<usize, Laid>,
    /// The parts whose steps are listed.
    open: BTreeSet<usize>,
    /// The steps whose holdings show, by their part.
    shown_steps: BTreeMap<usize, BTreeSet<usize>>,
    /// How far across its lines each code block scrolled is, by its part and its place among
    /// the part's code blocks: kept while the part is laid out again.
    code_across: BTreeMap<(usize, usize), f64>,
    place: Place,
    /// How many parts there were when last shown, and how much the last of them held: a part
    /// the agent is still adding steps to is laid out again when it has grown.
    seen: (usize, usize),
    shown: Shown,
    /// What is selected, from where a press began; nothing when its ends are one place.
    selected: Option<Selected>,
    /// The words being found (`find`), while the person finds some.
    finding: Option<Finding>,
    /// A place to bring into view at the next showing: a part, and how far down it.
    reveal: Option<(usize, f64)>,
    /// How its code showed as last laid out, and how many blocks had been coloured and
    /// diagrams drawn then (`diagram::made`).
    coloured: (Option<Looks>, u64),
    /// The diagrams the person asked to see as their source, by their source's key
    /// (`diagram::source_key`).
    sources: BTreeSet<u64>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            lead: 0.0,
            width: 0.0,
            faces: 0,
            heights: Vec::new(),
            groups: Vec::new(),
            laid: BTreeMap::new(),
            open: BTreeSet::new(),
            shown_steps: BTreeMap::new(),
            code_across: BTreeMap::new(),
            place: Place::End,
            seen: (0, 0),
            shown: Shown::default(),
            selected: None,
            finding: None,
            reveal: None,
            coloured: (None, 0),
            sources: BTreeSet::new(),
        }
    }
}

/// The view's inputs for one showing: the parts, how to lay one out, and the view's height.
struct Showing<'a, 'b, 'c> {
    parts: &'a [Part],
    lay: &'b mut Lay<'c>,
    height: f64,
}

impl View {
    /// A view that keeps `lead` of room above the conversation's first part.
    pub fn led(lead: f64) -> Self {
        Self {
            lead,
            ..Self::default()
        }
    }

    /// The room above part `part`, which counts in its height: the lead above the first.
    fn above(&self, part: usize) -> f64 {
        if part == 0 {
            self.lead
        } else {
            0.0
        }
    }

    /// What shows of `parts` in a view `width` wide and `height` tall, laying out what is not
    /// yet. `wanted` is how far down the conversation the scrollbar now says the view's top is:
    /// what was last told (`Shown::offset`) moved by the person's scrolling since.
    pub fn show(
        &mut self,
        parts: &[Part],
        (width, height): (f64, f64),
        wanted: f64,
        lay: &mut Lay,
    ) -> &Shown {
        self.fit(parts, width);
        let mut showing = Showing { parts, lay, height };
        let moved = wanted - self.shown.offset;
        if moved.abs() > height * JUMP_VIEWS {
            self.go_to(wanted, height);
        } else if moved != 0.0 {
            self.scroll(moved, &mut showing);
        }
        if let Some((part, y)) = self.reveal.take() {
            self.bring_into_view(part, y, &mut showing);
        }
        let in_view = self.in_view(&mut showing);
        self.keep_near(&in_view);
        let (length, offset) = self.measured(&in_view, height);
        self.shown = Shown {
            parts: in_view,
            length,
            offset,
        };
        &self.shown
    }

    /// Puts `y` down part `part` a third of the way down the view, unless it is in view
    /// already.
    fn bring_into_view(&mut self, part: usize, y: f64, showing: &mut Showing) {
        if part >= showing.parts.len() {
            return;
        }
        let height = showing.height;
        let seen = self.shown.parts.iter().find(|at| at.part == part);
        let down = seen.map(|at| at.top + y);
        if down.is_some_and(|down| down >= 0.0 && down + REVEALED_LINE <= height) {
            return;
        }
        self.place = Place::At { part, above: 0.0 };
        let by = self.above(part) + y - height * REVEALED_AT;
        self.scroll(by, showing);
    }

    /// Whether the end of the conversation is far under the bottom of a view `height` tall:
    /// the button that goes there shows.
    pub fn far_from_end(&self, height: f64) -> bool {
        let shown = &self.shown;
        !self.follows() && shown.length - shown.offset - height > LATEST_FAR
    }

    /// The last part in view, as last shown.
    pub fn last_in_view(&self) -> Option<usize> {
        self.shown.parts.last().map(|at| at.part)
    }

    // MARK: Finding

    /// Finds `query`'s words, every place they are drawn marked, or stops finding with none.
    /// No match is shown yet.
    pub fn find(&mut self, query: Option<&str>) {
        self.finding = query
            .filter(|query| !query.is_empty())
            .map(|query| Finding {
                query: query.to_owned(),
                shown: None,
            });
    }

    /// The words being found, while some are.
    pub fn finding(&self) -> Option<&str> {
        self.finding.as_ref().map(|finding| finding.query.as_str())
    }

    /// The match shown, while one is.
    pub fn found(&self) -> Option<Selected> {
        self.finding.as_ref().and_then(|finding| finding.shown)
    }

    /// Shows `found` as the match, brought into view at `y` down its part at the next showing.
    pub fn show_found(&mut self, found: Selected, y: f64) {
        if let Some(finding) = &mut self.finding {
            finding.shown = Some(found);
            self.reveal = Some((found.from.part, y));
        }
    }

    /// Whether the view is at the conversation's end, and stays there as it grows.
    pub fn follows(&self) -> bool {
        self.place == Place::End
    }

    /// Goes to the conversation's end, to stay there as it grows.
    pub fn go_to_end(&mut self) {
        self.place = Place::End;
    }

    /// What the view last showed.
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Part `part` as it is laid out, when it is in view or near it.
    pub fn laid(&self, part: usize) -> Option<&Laid> {
        self.laid.get(&part)
    }

    /// What a press at (`x`, `y`) of the view last shown is on, `x` from the column's left edge
    /// and `y` from the view's top, and the part it is in.
    pub fn target(&self, parts: &[Part], x: f64, y: f64) -> Option<(usize, Target)> {
        let over = self
            .shown
            .parts
            .iter()
            .rev()
            .find(|in_view| in_view.top <= y)?;
        let laid = self.laid.get(&over.part)?;
        let found = target(parts.get(over.part)?, laid, x, y - over.top)?;
        Some((over.part, found))
    }

    /// The code block at (`x`, `y`) of the view last shown, `x` from the column's left edge and
    /// `y` from the view's top.
    pub fn code_at(&self, x: f64, y: f64) -> Option<CodeAt> {
        let over = self
            .shown
            .parts
            .iter()
            .rev()
            .find(|in_view| in_view.top <= y)?;
        let laid = self.laid.get(&over.part)?;
        let down = y - over.top;
        let code = laid.codes.iter().position(|code| {
            let ground = code.ground;
            (ground.x..ground.x + ground.width).contains(&x)
                && (ground.y..ground.y + ground.height).contains(&down)
        })?;
        let ground = laid.codes[code].ground;
        Some(CodeAt {
            part: over.part,
            code,
            ground: Frame {
                y: ground.y + over.top,
                ..ground
            },
        })
    }

    /// Scrolls code block `code` of part `part` `by` points across its lines (back when
    /// negative), no further than they reach. True when it moved, and the part's marks are
    /// to be lent again.
    pub fn scroll_code(&mut self, part: usize, code: usize, by: f64) -> bool {
        let Some(laid) = self.laid.get_mut(&part) else {
            return false;
        };
        let Some(over) = laid.codes.get(code).map(|found| found.over) else {
            return false;
        };
        let was = self.code_across.get(&(part, code)).copied().unwrap_or(0.0);
        let across = (was + by).clamp(0.0, over);
        if across == was {
            return false;
        }
        scroll_code(laid, code, (was, across));
        self.code_across.insert((part, code), across);
        true
    }

    /// The source of code block `code` of part `part`, while the part is laid out.
    pub fn code_source(&self, part: usize, code: usize) -> Option<&str> {
        let code = self.laid.get(&part)?.codes.get(code)?;
        Some(&code.source)
    }

    /// The button that copies the answer of the turn the agent is in at `y` of the view last
    /// shown, from its top: under the last it said in that turn, when that is in view.
    pub fn answer_at(&self, parts: &[Part], y: f64) -> Option<CopyAt> {
        let in_view = &self.shown.parts;
        let over = in_view.iter().rposition(|at| at.top <= y)?;
        if matches!(parts.get(in_view[over].part), Some(Part::You { .. }) | None) {
            return None;
        }
        // The turn goes on down to what it said last, or the person's next words.
        for at in &in_view[over..] {
            if matches!(parts.get(at.part), Some(Part::You { .. })) {
                return None;
            }
            if ends_turn(parts, at.part) {
                let square = self.laid.get(&at.part)?.answer?;
                return Some(CopyAt {
                    part: at.part,
                    code: None,
                    square: Frame {
                        y: square.y + at.top,
                        ..square
                    },
                });
            }
        }
        None
    }

    /// The button that edits what the person said at `y` of the view last shown, from its
    /// top: beside the words the pointer is level with, when those are the person's. Pictures
    /// they sent with no words have none.
    pub fn edit_at(&self, parts: &[Part], y: f64) -> Option<EditAt> {
        let in_view = &self.shown.parts;
        let at = in_view[in_view.iter().rposition(|at| at.top <= y)?];
        let laid = self.laid.get(&at.part)?;
        let said = matches!(parts.get(at.part), Some(Part::You { text, .. }) if !text.is_empty());
        if !said || y >= at.top + laid.height {
            return None;
        }
        let square = super::layout::edit_button(laid)?;
        Some(EditAt {
            part: at.part,
            square: Frame {
                y: square.y + at.top,
                ..square
            },
        })
    }

    /// The button that reads aloud the answer of the turn the agent is in at `y` of the view
    /// last shown: beside the one that copies it (`answer_at`).
    pub fn speak_at(&self, parts: &[Part], y: f64) -> Option<SpeakAt> {
        let copy = self.answer_at(parts, y)?;
        Some(SpeakAt {
            part: copy.part,
            square: speak_button(copy.square),
        })
    }

    /// The buttons that copy at (`x`, `y`) of the view last shown, `x` from the column's left
    /// edge and `y` from the view's top: the code block's there, and the answer's of the turn.
    pub fn copy_buttons(&self, parts: &[Part], x: f64, y: f64) -> Vec<CopyAt> {
        let code = self.code_at(x, y).map(|found| CopyAt {
            part: found.part,
            code: Some(found.code),
            square: copy_button(found.ground),
        });
        code.into_iter().chain(self.answer_at(parts, y)).collect()
    }

    /// What the button that copies code block `code` of part `part` copies, or with none the
    /// answer the part ends, while the part is laid out.
    pub fn copy_text(&self, parts: &[Part], part: usize, code: Option<usize>) -> Option<String> {
        match code {
            Some(code) => self.code_source(part, code).map(str::to_owned),
            None => self.laid.get(&part)?.answer.map(|_| answer(parts, part)),
        }
    }

    /// Lists the steps of part `part`, or folds them into one line again. Nothing stays
    /// selected: the part is other marks now.
    pub fn toggle_steps(&mut self, part: usize) {
        if !self.open.remove(&part) {
            self.open.insert(part);
        }
        self.selected = None;
        self.unscroll(part);
        self.forget(part);
    }

    /// Shows what step `step` of part `part` holds under its line, or puts it away again.
    /// Nothing stays selected: the part is other marks now.
    pub fn toggle_step(&mut self, part: usize, step: usize) {
        let shown = self.shown_steps.entry(part).or_default();
        if !shown.remove(&step) {
            shown.insert(step);
        }
        self.selected = None;
        self.unscroll(part);
        self.forget(part);
    }

    /// How the person has part `part`'s steps show.
    fn unfolded(&self, part: usize) -> Unfolded<'_> {
        Unfolded {
            listed: self.open.contains(&part),
            steps: self.shown_steps.get(&part).unwrap_or(&NO_STEPS),
        }
    }

    // MARK: What is selected

    /// The place nearest (`x`, `y`) of the view last shown, `x` from the column's left edge and
    /// `y` from the view's top: in the part there, or the first in view above them all.
    fn place(&self, x: f64, y: f64) -> Option<At> {
        let parts = &self.shown.parts;
        let over = parts.iter().rev().find(|in_view| in_view.top <= y);
        let over = over.or(parts.first())?;
        place_at(over.part, self.laid.get(&over.part)?, x, y - over.top)
    }

    /// A press at (`x`, `y`) of the view begins selecting there: nothing yet, the word there
    /// at a second press, its block at a third. With `extend` (Shift) it selects from where
    /// the last press began to there instead. True when what is selected changed.
    pub fn press(&mut self, x: f64, y: f64, presses: usize, extend: bool) -> bool {
        let (was, shown) = (self.selected, self.selected().copied());
        let Some(at) = self.place(x, y) else {
            self.selected = None;
            return shown.is_some();
        };
        let begun = match (extend, was) {
            (true, Some(selected)) => Selected {
                from: selected.from,
                to: at,
            },
            _ => Selected { from: at, to: at },
        };
        let taken = (presses > 1 && !extend)
            .then(|| around(at, self.laid.get(&at.part)?, presses > 2))
            .flatten();
        self.selected = Some(taken.unwrap_or(begun));
        self.selected().copied() != shown
    }

    /// Whether (`x`, `y`) of the view is on what is selected.
    fn is_on_selected(&self, x: f64, y: f64) -> bool {
        let Some(selected) = self.selected() else {
            return false;
        };
        let mut parts = self.shown.parts.iter().rev();
        let over = parts.find(|in_view| in_view.top <= y);
        over.filter(|over| selected.reaches(over.part))
            .and_then(|over| Some((over, self.laid.get(&over.part)?)))
            .is_some_and(|(over, laid)| is_on(over.part, laid, selected, (x, y - over.top)))
    }

    /// A right click at (`x`, `y`) of the view: what is selected stays when it is there, else
    /// the word there is selected. Beside the words nothing changes, so a click that just
    /// misses what was selected loses nothing. True when what is selected changed.
    pub fn press_for_menu(&mut self, x: f64, y: f64) -> bool {
        if self.is_on_selected(x, y) {
            return false;
        }
        let was = self.selected;
        let changed = self.press(x, y, 2, false);
        // The word nearest the pointer is taken, which may not be one the pointer is on.
        if !self.is_on_selected(x, y) {
            self.selected = was;
            return false;
        }
        changed
    }

    /// The pointer went to (`x`, `y`) of the view with the button held: what is selected runs
    /// to there. True when it changed.
    pub fn drag(&mut self, x: f64, y: f64) -> bool {
        let (Some(selected), Some(to)) = (self.selected, self.place(x, y)) else {
            return false;
        };
        self.selected = Some(Selected { to, ..selected });
        selected.to != to
    }

    /// Selects nothing. True when something was.
    pub fn deselect(&mut self) -> bool {
        self.selected
            .take()
            .is_some_and(|selected| !selected.is_empty())
    }

    /// Selects all of a conversation of `parts` parts. True when that changed what is selected.
    pub fn select_all(&mut self, parts: usize) -> bool {
        let all = parts.checked_sub(1).map(|last| Selected {
            from: At::start_of(0),
            to: At::end_of(last),
        });
        let changed = self.selected != all;
        self.selected = all;
        changed
    }

    /// What is selected, when anything is.
    pub fn selected(&self) -> Option<&Selected> {
        self.selected
            .as_ref()
            .filter(|selected| !selected.is_empty())
    }

    /// Part `part`'s marks as they are drawn, when it is in view or near it: as laid out, with
    /// the words found in it and what is selected of it marked under their letters.
    pub fn drawn(&self, part: usize) -> Option<Cow<'_, [(Mark, Frame)]>> {
        let laid = self.laid.get(&part)?;
        let mut under = Vec::new();
        if let Some(finding) = &self.finding {
            for found in find::matches(part, laid, &finding.query) {
                let strength = match finding.shown == Some(found) {
                    true => FOUND_SHOWN,
                    false => FOUND,
                };
                let ink = Ink {
                    paint: crate::theme::Token::StatusWarning.into(),
                    opacity: strength,
                };
                under.push((found, ink));
            }
        }
        if let Some(selected) = self.selected().filter(|selected| selected.reaches(part)) {
            under.push((*selected, selected_ink()));
        }
        Some(match under.is_empty() {
            true => Cow::Borrowed(&laid.marks),
            false => Cow::Owned(marked_with(part, laid, &under)),
        })
    }

    /// Part `at` of `parts` laid out as it shows: as it is, when it is near the view, else
    /// laid out now by `lay` and not kept.
    pub fn lay_now(&self, at: usize, parts: &[Part], lay: &mut Lay) -> Laid {
        match self.laid.get(&at) {
            Some(laid) => laid.clone(),
            None => lay(at, &parts[at], self.unfolded(at)),
        }
    }

    /// What is selected of `parts`, as words (`select::copied`); empty when nothing is.
    pub fn copied(&self, parts: &[Part], lay: &mut Lay) -> String {
        let Some(selected) = self.selected() else {
            return String::new();
        };
        copied(parts, selected, &mut |at| match self.laid.get(&at) {
            Some(laid) => laid.clone(),
            None => lay(at, &parts[at], self.unfolded(at)),
        })
    }

    /// Its code blocks are others once part `part`'s steps show otherwise: none is scrolled.
    fn unscroll(&mut self, part: usize) {
        self.code_across
            .retain(|&(scrolled, _), _| scrolled != part);
    }

    /// Takes in how code shows now: in other `looks` every part with a code block is laid out
    /// again, and once more blocks are coloured, diagrams drawn or files here (`done`), each part
    /// that waited on its colours, its diagram or its picture.
    pub fn colour(&mut self, looks: Option<Looks>, done: u64) {
        let (was, seen) = self.coloured;
        let again: Vec<usize> = self
            .laid
            .iter()
            .filter(|(_, laid)| match was == looks {
                true => seen != done && (laid.waits || laid.codes.iter().any(|code| code.waiting)),
                false => !laid.codes.is_empty(),
            })
            .map(|(part, _)| *part)
            .collect();
        for part in again {
            self.forget(part);
        }
        self.coloured = (looks, done);
    }

    /// How its code showed as last laid out.
    pub fn looks(&self) -> Option<Looks> {
        self.coloured.0
    }

    /// The diagrams the person asked to see as their source.
    pub fn sources(&self) -> &BTreeSet<u64> {
        &self.sources
    }

    /// The button at (`x`, `y`) of the view last shown that shows the source of the diagram
    /// there, or its diagram again: in the block's corner, beside the button that copies it.
    pub fn source_button(&self, x: f64, y: f64) -> Option<SourceAt> {
        let found = self.code_at(x, y)?;
        let shows = self.laid.get(&found.part)?.codes.get(found.code)?.diagram?;
        Some(SourceAt {
            part: found.part,
            code: found.code,
            square: source_button(found.ground),
            shows,
        })
    }

    /// The button at (`x`, `y`) of the view last shown that opens the table there as a sheet,
    /// beside the one that copies it. None on a code block.
    pub fn sheet_button(&self, x: f64, y: f64) -> Option<SheetAt> {
        let found = self.code_at(x, y)?;
        // Only a table's cells show in a part of its ground.
        self.laid
            .get(&found.part)?
            .codes
            .get(found.code)?
            .shows
            .map(|_| SheetAt {
                part: found.part,
                code: found.code,
                square: sheet_button(found.ground),
            })
    }

    /// Shows code block `code` of part `part` as its source, or as its diagram again. Nothing
    /// stays selected: the part is other marks now. False when it is no diagram.
    pub fn show_other(&mut self, part: usize, code: usize) -> bool {
        let Some(found) = self.laid.get(&part).and_then(|laid| laid.codes.get(code)) else {
            return false;
        };
        if found.diagram.is_none() {
            return false;
        }
        let key = crate::diagram::source_key(&found.source);
        if !self.sources.remove(&key) {
            self.sources.insert(key);
        }
        self.selected = None;
        self.forget(part);
        true
    }

    /// Has part `part` laid out again when it is next in view: it is another than it was.
    pub fn forget(&mut self, part: usize) {
        if let Some(height) = self.heights.get_mut(part).and_then(Option::take) {
            let group = &mut self.groups[part / GROUP];
            group.height -= height;
            group.count -= 1;
        }
        self.laid.remove(&part);
    }

    /// Takes in `parts` as they are now and the `width` they are to be laid out at: every part
    /// is laid out again at another width or in other faces, and the part that was last is when the conversation
    /// has grown, since the agent may have added steps to it.
    fn fit(&mut self, parts: &[Part], width: f64) {
        // A history shorter than it was has been written anew: none of it is what was shown.
        let anew = parts.len() < self.seen.0;
        if anew {
            self.open.clear();
            self.shown_steps.clear();
            self.code_across.clear();
            self.selected = None;
            self.place = Place::End;
            if let Some(finding) = &mut self.finding {
                finding.shown = None;
            }
        }
        let faces = crate::text::typeface::epoch();
        if anew || (width, faces) != (self.width, self.faces) {
            (self.width, self.faces) = (width, faces);
            self.heights.clear();
            self.groups.clear();
            self.laid.clear();
        }
        let now = (parts.len(), parts.last().map_or(0, Part::weight));
        if now != self.seen {
            self.forget(self.seen.0.saturating_sub(1));
            self.seen = now;
        }
        self.heights.resize(parts.len(), None);
        self.groups
            .resize(parts.len().div_ceil(GROUP), Measured::default());
    }

    /// Part `part`'s height, laying it out when that is not known or its marks were let go.
    fn height(&mut self, part: usize, showing: &mut Showing) -> f64 {
        if let (Some(height), true) = (self.heights[part], self.laid.contains_key(&part)) {
            return height;
        }
        let mut laid = (showing.lay)(part, &showing.parts[part], self.unfolded(part));
        // Its code blocks are scrolled as they were, as far as their lines still reach.
        for (&(_, code), across) in self.code_across.range_mut((part, 0)..=(part, usize::MAX)) {
            let over = laid.codes.get(code).map_or(0.0, |found| found.over);
            *across = across.min(over);
            scroll_code(&mut laid, code, (0.0, *across));
        }
        let height = laid.height + self.above(part);
        let group = &mut self.groups[part / GROUP];
        match self.heights[part].replace(height) {
            Some(old) => group.height -= old,
            None => group.count += 1,
        }
        group.height += height;
        self.laid.insert(part, laid);
        height
    }

    /// Part `part`'s height if it was ever laid out at this width, without laying it out.
    fn known(&self, part: usize) -> Option<f64> {
        self.heights.get(part).copied().flatten()
    }

    /// The part at the view's top and how much of it is above the view: the place held, or for
    /// a view at the end, the part the view's height reaches up to from the last one.
    fn top(&mut self, showing: &mut Showing) -> (usize, f64) {
        if let Place::At { part, above } = self.place {
            return (part.min(showing.parts.len().saturating_sub(1)), above);
        }
        let mut part = showing.parts.len();
        let mut reached = 0.0;
        while part > 0 && reached < showing.height {
            part -= 1;
            reached += self.height(part, showing);
        }
        (part, (reached - showing.height).max(0.0))
    }

    /// Moves the view `by` points down the conversation (up it when negative), through the
    /// parts on the way, each laid out as it is passed.
    fn scroll(&mut self, by: f64, showing: &mut Showing) {
        if showing.parts.is_empty() {
            return;
        }
        let (mut part, mut above) = self.top(showing);
        above += by;
        while above < 0.0 && part > 0 {
            part -= 1;
            above += self.height(part, showing);
        }
        above = above.max(0.0);
        while part + 1 < showing.parts.len() && above >= self.height(part, showing) {
            above -= self.height(part, showing);
            part += 1;
        }
        self.place = Place::At { part, above };
    }

    /// Puts the view's top `offset` down the conversation, by the heights known and the
    /// estimate for the rest, laying out nothing on the way.
    fn go_to(&mut self, offset: f64, height: f64) {
        let guessed = self.guessed();
        let length = self.length(guessed);
        if offset >= length - height {
            self.place = Place::End;
            return;
        }
        let mut before = 0.0;
        for part in 0..self.heights.len() {
            let tall = self.counted(part, guessed);
            if before + tall > offset {
                let above = (offset - before).max(0.0);
                self.place = Place::At { part, above };
                return;
            }
            before += tall;
        }
    }

    /// The parts in view from the place held, each with its top. A place that leaves room under
    /// the last part is the end: the view is filled up from the last part, or down from the
    /// first when the whole conversation is shorter than the view.
    fn in_view(&mut self, showing: &mut Showing) -> Vec<InView> {
        if showing.parts.is_empty() {
            self.place = Place::End;
            return Vec::new();
        }
        if let Place::At { part, above } = self.place {
            let (in_view, end) = self.down_from(part, -above, showing);
            if end >= showing.height {
                return in_view;
            }
            self.place = Place::End;
        }
        let (part, above) = self.top(showing);
        self.down_from(part, -above, showing).0
    }

    /// The parts from `part` on, the first with its top at `top`, as far as the view's bottom,
    /// and where the last of them ends.
    fn down_from(&mut self, part: usize, top: f64, showing: &mut Showing) -> (Vec<InView>, f64) {
        let mut in_view = Vec::new();
        let (mut part, mut top) = (part, top);
        while part < showing.parts.len() && top < showing.height {
            in_view.push(InView {
                part,
                top: top + self.above(part),
            });
            top += self.height(part, showing);
            part += 1;
        }
        (in_view, top)
    }

    /// Lets go of the marks of parts far from those `in_view`. Their heights are kept.
    fn keep_near(&mut self, in_view: &[InView]) {
        let (Some(first), Some(last)) = (in_view.first(), in_view.last()) else {
            return;
        };
        let near = first.part.saturating_sub(KEPT_NEAR)..=last.part + KEPT_NEAR;
        self.laid.retain(|part, _| near.contains(part));
    }

    /// What a part not laid out yet counts for: the mean of those that were.
    fn guessed(&self) -> f64 {
        let measured = self.measured_before(self.heights.len());
        if measured.count == 0 {
            return HEIGHT_GUESSED;
        }
        measured.height / measured.count as f64
    }

    /// Count whole groups, then at most one partial group. Even a stationary frame
    /// used to walk the entire history several times and allocate a copy of the heights.
    fn measured_before(&self, end: usize) -> Measured {
        let mut known = Measured::default();
        let whole = end / GROUP;
        for group in &self.groups[..whole] {
            known.height += group.height;
            known.count += group.count;
        }
        for height in self.heights[whole * GROUP..end].iter().flatten() {
            known.height += height;
            known.count += 1;
        }
        known
    }

    fn before(&self, end: usize, guessed: f64) -> f64 {
        let known = self.measured_before(end);
        let lead = if end > 0 && self.known(0).is_none() {
            self.lead
        } else {
            0.0
        };
        known.height + (end - known.count) as f64 * guessed + lead
    }

    /// What part `part` counts for in the conversation's length: its height once it was laid
    /// out, else `guessed` and the room above it.
    fn counted(&self, part: usize, guessed: f64) -> f64 {
        self.known(part)
            .unwrap_or_else(|| guessed + self.above(part))
    }

    /// How long the conversation is with each part not laid out counting for `guessed`.
    fn length(&self, guessed: f64) -> f64 {
        self.before(self.heights.len(), guessed)
    }

    /// What the scrollbar says with `in_view` shown in a view `height` tall: how long the
    /// conversation is, and how far down it the view's top is.
    fn measured(&self, in_view: &[InView], height: f64) -> (f64, f64) {
        let guessed = self.guessed();
        let length = self.length(guessed);
        let Some(first) = in_view.first() else {
            return (length, 0.0);
        };
        if self.place == Place::End {
            return (length, (length - height).max(0.0));
        }
        let before = self.before(first.part, guessed);
        (length, before + self.above(first.part) - first.top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Parts that are each as many points tall as their number says: "40" is 40 points.
    fn parts(heights: &[u32]) -> Vec<Part> {
        heights
            .iter()
            .map(|height| Part::Said {
                text: height.to_string(),
            })
            .collect()
    }

    fn tall(_: usize, part: &Part, unfolded: Unfolded) -> Laid {
        let height = match part {
            Part::You { text, .. } | Part::Said { text } => text.parse().expect("a height"),
            Part::Agents { agents } => agents.len() as f64 * 24.0,
            Part::Did { steps } if unfolded.listed => {
                (steps.len() + unfolded.steps.len()) as f64 * 20.0
            }
            Part::Did { .. } => 20.0,
        };
        Laid {
            marks: Vec::new(),
            links: Vec::new(),
            steps: Vec::new(),
            codes: Vec::new(),
            answer: None,
            files: Vec::new(),
            verdict: None,
            waits: false,
            height,
        }
    }

    /// Lays a part out as it is drawn, 300 or 600 wide, its steps holding nothing.
    fn drawn(width: f64) -> impl FnMut(usize, &Part, Unfolded) -> Laid {
        use crate::sessions::conversation::layout::{lay_out, Opened};
        use crate::text::typeset::measure;
        move |_, part, unfolded| {
            let opened = Opened::plainly(unfolded.listed);
            lay_out(part, &opened, width, "en", &mut measure)
        }
    }

    #[test]
    fn what_is_selected_stays_with_the_conversation_as_the_view_moves() {
        let parts: Vec<Part> = (0..6)
            .map(|at| Part::Said {
                text: format!("Answer {at} has words"),
            })
            .collect();
        let mut lay = drawn(300.0);
        let mut view = View::default();
        let last = *view
            .show(&parts, (300.0, 100.0), 0.0, &mut lay)
            .parts
            .last()
            .expect("a part in view");
        assert_eq!(last.part, 5);
        // A press selects nothing yet; the drag from it does.
        assert!(!view.press(0.0, last.top + 12.0, 1, false));
        assert_eq!(view.selected(), None);
        assert!(view.drag(290.0, last.top + 12.0));
        assert!(!view.drag(290.0, last.top + 12.0), "the same place again");
        assert_eq!(view.copied(&parts, &mut lay), "Answer 5 has words");
        let marks = view.drawn(5).expect("laid out");
        assert!(matches!(marks[0].0, Mark::Fill { .. }), "marked under it");
        assert!(matches!(view.drawn(4).expect("laid out"), Cow::Borrowed(_)));
        // Scrolled away, it is still what is selected, and is copied the same.
        let offset = view.shown().offset;
        view.show(&parts, (300.0, 100.0), offset - 150.0, &mut lay);
        assert!(view.shown().parts.iter().all(|in_view| in_view.part != 5));
        assert_eq!(view.copied(&parts, &mut lay), "Answer 5 has words");
        // A second press takes the word under it, with Shift from there to the press.
        let first = view.shown().parts[0];
        assert!(view.press(2.0, first.top + 12.0, 2, false));
        assert_eq!(view.copied(&parts, &mut lay), "Answer");
        assert!(view.press(290.0, first.top + 12.0, 1, true));
        assert_eq!(
            view.copied(&parts, &mut lay),
            format!("Answer {} has words", first.part)
        );
        // All of it is every part as written; then nothing.
        assert!(view.select_all(parts.len()));
        assert!(!view.select_all(parts.len()));
        let all: Vec<String> = (0..6).map(|at| format!("Answer {at} has words")).collect();
        assert_eq!(view.copied(&parts, &mut lay), all.join("\n\n"));
        assert!(view.deselect());
        assert_eq!(view.copied(&parts, &mut lay), "");
        assert!(
            !view.select_all(0),
            "an empty conversation has nothing to select"
        );
    }

    /// Shows `parts` in a view 300 wide and 100 tall with the scrollbar moved `by` since last
    /// shown, and says how many parts were laid out for it.
    fn show(view: &mut View, parts: &[Part], by: f64) -> (Shown, usize) {
        let laid = Cell::new(0);
        let wanted = view.shown.offset + by;
        let shown = view
            .show(parts, (300.0, 100.0), wanted, &mut |at, part, unfolded| {
                laid.set(laid.get() + 1);
                tall(at, part, unfolded)
            })
            .clone();
        (shown, laid.get())
    }

    fn tops(shown: &Shown) -> Vec<(usize, f64)> {
        shown
            .parts
            .iter()
            .map(|in_view| (in_view.part, in_view.top))
            .collect()
    }

    #[test]
    fn a_short_conversation_starts_at_the_top_and_a_long_one_ends_at_the_bottom() {
        let mut view = View::default();
        let (none, _) = show(&mut view, &[], 0.0);
        assert_eq!((tops(&none), none.length, none.offset), (vec![], 0.0, 0.0));

        let (short, _) = show(&mut view, &parts(&[30, 40]), 0.0);
        assert_eq!(tops(&short), [(0, 0.0), (1, 30.0)]);
        assert_eq!((short.length, short.offset), (70.0, 0.0));
        assert!(view.follows());

        // Longer than the view: its last part ends at the view's bottom, and only the parts in
        // view were laid out, the rest counting for their mean.
        let mut view = View::default();
        let long = parts(&[50; 40]);
        let (shown, laid) = show(&mut view, &long, 0.0);
        assert_eq!(tops(&shown), [(38, 0.0), (39, 50.0)]);
        assert_eq!(laid, 2);
        assert_eq!((shown.length, shown.offset), (2000.0, 1900.0));
    }

    #[test]
    fn a_view_at_the_end_stays_there_and_one_scrolled_up_stays_on_what_it_shows() {
        let mut view = View::default();
        let mut said = parts(&[50; 40]);
        show(&mut view, &said, 0.0);
        // A part arrives: the view is still at the end, and what was last is laid out again
        // with the new one, since it may have grown.
        said.extend(parts(&[30]));
        let (shown, laid) = show(&mut view, &said, 0.0);
        assert_eq!(tops(&shown), [(38, -30.0), (39, 20.0), (40, 70.0)]);
        assert_eq!(laid, 2);
        assert!(view.follows());

        // Scrolled up 60 points, it shows what is there, and no longer follows.
        let (up, _) = show(&mut view, &said, -60.0);
        assert_eq!(tops(&up), [(37, -20.0), (38, 30.0), (39, 80.0)]);
        assert!(!view.follows());
        // Parts arriving under it move nothing it shows.
        said.extend(parts(&[80, 80]));
        let (held, _) = show(&mut view, &said, 0.0);
        assert_eq!(tops(&held), tops(&up));
        // What the scrollbar says is an estimate and may change as parts arrive; the shell
        // takes it as told, so nothing moves.
        assert_eq!(tops(&show(&mut view, &said, 0.0).0), tops(&up));
        // Shown again with nothing changed, nothing is laid out.
        assert_eq!(show(&mut view, &said, 0.0).1, 0);

        // Scrolled down as far as it goes, it is at the end again and follows.
        show(&mut view, &said, 150.0);
        let (down, _) = show(&mut view, &said, 150.0);
        assert_eq!(tops(&down).last(), Some(&(42, 20.0)));
        assert!(view.follows());
        assert_eq!(down.offset, down.length - 100.0);
    }

    #[test]
    fn a_view_keeps_its_lead_above_the_first_part_only() {
        let mut view = View::led(16.0);
        let said = parts(&[60, 60, 60]);
        let (end, _) = show(&mut view, &said, 0.0);
        assert_eq!(tops(&end), [(1, -20.0), (2, 40.0)]);
        assert_eq!((end.length, end.offset), (196.0, 96.0));
        let (top, _) = show(&mut view, &said, -500.0);
        assert_eq!(tops(&top), [(0, 16.0), (1, 76.0)]);
        assert_eq!(top.offset, 0.0);
        // Scrolled a little, the lead scrolls away with the part it is above.
        let (down, _) = show(&mut view, &said, 10.0);
        assert_eq!(tops(&down), [(0, 6.0), (1, 66.0)]);
        assert_eq!(down.offset, 10.0);
    }

    #[test]
    fn scrolling_past_either_end_stops_at_it() {
        let mut view = View::default();
        let said = parts(&[60, 60, 60]);
        show(&mut view, &said, 0.0);
        let (top, _) = show(&mut view, &said, -500.0);
        assert_eq!(tops(&top), [(0, 0.0), (1, 60.0)]);
        assert_eq!(top.offset, 0.0);
        let (bottom, _) = show(&mut view, &said, 150.0);
        assert_eq!(tops(&bottom), [(1, -20.0), (2, 40.0)]);
        assert!(view.follows());
    }

    #[test]
    fn grouped_heights_agree_with_every_part_after_jumps_and_invalidations() {
        let parts = parts(&vec![25; GROUP * 4 + 3]);
        let mut view = View::led(12.0);
        for wanted in [0.0, 0.0, 5100.0, 3200.0, 0.0, 14000.0] {
            view.show(&parts, (640.0, 400.0), wanted, &mut tall);
            view.forget(GROUP);
            view.forget(GROUP);
            let guess = view.guessed();
            for end in [0, 1, GROUP, GROUP + 1, GROUP * 3, parts.len()] {
                let counted: f64 = (0..end).map(|part| view.counted(part, guess)).sum();
                assert!((counted - view.before(end, guess)).abs() < 0.0001);
            }
        }
    }

    #[test]
    fn a_far_move_is_a_jump_that_lays_out_only_where_it_lands() {
        let mut view = View::default();
        let said = parts(&[50; 400]);
        let (end, _) = show(&mut view, &said, 0.0);
        assert_eq!(end.length, 20_000.0);
        // The knob dragged to the middle: only the parts there are laid out.
        let (middle, laid) = show(&mut view, &said, -9_925.0);
        assert_eq!(tops(&middle), [(199, -25.0), (200, 25.0), (201, 75.0)]);
        assert_eq!(laid, 3);
        assert_eq!(middle.offset, 9_975.0);
        // And back to the end.
        show(&mut view, &said, 20_000.0);
        assert!(view.follows());
    }

    #[test]
    fn another_width_lays_the_parts_out_again_where_the_view_was() {
        let mut view = View::default();
        let said = parts(&[50; 40]);
        show(&mut view, &said, 0.0);
        let (up, _) = show(&mut view, &said, -120.0);
        assert_eq!(tops(&up)[0], (35, -30.0));
        let laid = Cell::new(0);
        let wanted = view.shown.offset;
        let wider = view
            .show(&said, (500.0, 100.0), wanted, &mut |at, part, unfolded| {
                laid.set(laid.get() + 1);
                tall(at, part, unfolded)
            })
            .clone();
        assert_eq!(tops(&wider), tops(&up));
        assert_eq!(laid.get(), 3);
    }

    #[test]
    fn steps_open_and_fold_and_a_history_written_shorter_is_shown_from_its_end() {
        let mut view = View::default();
        let did = vec![
            Part::Said {
                text: "40".to_owned(),
            },
            Part::Did {
                steps: vec!["One".to_owned(), "Two".to_owned(), "Three".to_owned()],
            },
        ];
        assert_eq!(tops(&show(&mut view, &did, 0.0).0), [(0, 0.0), (1, 40.0)]);
        assert_eq!(view.laid(1).map(|laid| laid.height), Some(20.0));
        view.toggle_steps(1);
        show(&mut view, &did, 0.0);
        assert_eq!(view.laid(1).map(|laid| laid.height), Some(60.0));
        view.toggle_steps(1);
        show(&mut view, &did, 0.0);
        assert_eq!(view.laid(1).map(|laid| laid.height), Some(20.0));
        // A step's holdings show under it while its part is listed, and are put away again.
        view.toggle_steps(1);
        view.toggle_step(1, 2);
        show(&mut view, &did, 0.0);
        assert_eq!(view.laid(1).map(|laid| laid.height), Some(80.0));
        view.toggle_step(1, 2);
        view.toggle_steps(1);
        show(&mut view, &did, 0.0);
        assert_eq!(view.laid(1).map(|laid| laid.height), Some(20.0));

        // The agent adds a step to the last part: it is laid out again.
        let mut grown = did.clone();
        if let Some(Part::Did { steps }) = grown.last_mut() {
            steps.push("Four".to_owned());
        }
        assert_eq!(show(&mut view, &grown, 0.0).1, 1);

        // Written anew with one part, the view shows that one.
        let anew = parts(&[70]);
        let (shown, _) = show(&mut view, &anew, 0.0);
        assert_eq!(tops(&shown), [(0, 0.0)]);
        assert_eq!(shown.length, 70.0);
    }

    #[test]
    fn a_right_click_keeps_a_selection_it_is_on_and_else_takes_the_word_there() {
        let parts = vec![
            Part::Said {
                text: "First words here".to_owned(),
            },
            Part::Said {
                text: "Second answer".to_owned(),
            },
        ];
        let mut lay = drawn(600.0);
        let mut view = View::default();
        view.show(&parts, (600.0, 400.0), 0.0, &mut lay);
        let second = view.shown.parts[1].top + 14.0;
        // With nothing selected it takes the word there, and beside the words nothing.
        assert!(!view.press_for_menu(590.0, 14.0));
        assert_eq!(view.selected(), None);
        assert!(view.press_for_menu(10.0, 14.0));
        assert_eq!(view.copied(&parts, &mut lay), "First");
        // On what is selected, all of that stays, from one part to another.
        view.press(0.0, 14.0, 1, false);
        view.drag(590.0, second);
        let all = view.copied(&parts, &mut lay);
        assert!(!view.press_for_menu(10.0, 14.0));
        assert!(!view.press_for_menu(10.0, second));
        // A click that just misses it loses none of it.
        assert!(!view.press_for_menu(590.0, second));
        assert_eq!(view.copied(&parts, &mut lay), all);
        // On a word outside it, that word is taken instead.
        view.press(10.0, 14.0, 2, false);
        assert!(view.press_for_menu(10.0, second));
        assert_eq!(view.copied(&parts, &mut lay), "Second");
    }

    #[test]
    fn a_press_is_on_the_part_under_it() {
        let said = vec![
            Part::Said {
                text: "First words".to_owned(),
            },
            Part::Did {
                steps: vec!["One".to_owned(), "Two".to_owned()],
            },
        ];
        let mut view = View::default();
        view.show(&said, (600.0, 400.0), 0.0, &mut drawn(600.0));
        let second = view.shown.parts[1].top;
        assert_eq!(
            view.target(&said, 10.0, 14.0),
            Some((0, Target::Word("First".to_owned())))
        );
        assert_eq!(
            view.target(&said, 10.0, second + 10.0),
            Some((1, Target::Steps))
        );
        assert_eq!(view.target(&said, 590.0, 14.0), None);
    }

    #[test]
    fn a_code_block_scrolled_across_stays_so_when_it_is_laid_out_again() {
        let wide = format!("```\n{}\n```", "x".repeat(200));
        let parts = vec![Part::Said { text: wide }];
        let mut lay = drawn(300.0);
        let mut view = View::default();
        view.show(&parts, (300.0, 400.0), 0.0, &mut lay);
        let over = view.laid(0).expect("laid out").codes[0].over;
        let x = |view: &View| match &view.laid(0).expect("laid out").marks
            [view.laid(0).expect("laid out").codes[0].words.start]
            .0
        {
            Mark::PageWords(words) => words.x,
            _ => panic!("a code block's words"),
        };
        let at_rest = x(&view);
        // Scrolled back from its start, it does not move; across, it does, no further than
        // its lines reach.
        assert!(!view.scroll_code(0, 0, -10.0));
        assert!(view.scroll_code(0, 0, 40.0));
        assert_eq!(x(&view), at_rest - 40.0);
        assert!(view.scroll_code(0, 0, over * 2.0));
        assert_eq!(x(&view), at_rest - over);
        assert!(!view.scroll_code(0, 0, 1.0), "at its end");
        assert!(!view.scroll_code(0, 1, 1.0), "no such block");
        // Laid out again, it is where it was.
        view.forget(0);
        view.show(&parts, (300.0, 400.0), 0.0, &mut lay);
        assert_eq!(x(&view), at_rest - over);
    }

    #[test]
    fn a_table_has_a_button_that_opens_it_beside_the_one_that_copies_it_and_code_has_none() {
        let text = "| Plan | Price |\n|---|---|\n| Team | $9 |\n\n```\ncargo run\n```";
        let said = vec![Part::Said {
            text: text.to_owned(),
        }];
        let mut view = View::default();
        view.show(&said, (600.0, 400.0), 0.0, &mut drawn(600.0));
        let codes = &view.laid(0).expect("laid out").codes;
        let (table, code) = (codes[0].clone(), codes[1].clone());
        let opens = view
            .sheet_button(table.ground.x + 1.0, table.ground.y + 1.0)
            .expect("a button on the table");
        assert_eq!((opens.part, opens.code), (0, 0));
        let copies = view.copy_buttons(&said, table.ground.x + 1.0, table.ground.y + 1.0)[0].square;
        assert_eq!(opens.square.y, copies.y);
        assert!(opens.square.x + opens.square.width < copies.x);
        // It never covers a cell.
        let shows = table
            .shows
            .expect("a table's cells show in a part of its ground");
        assert!(opens.square.x >= shows.x + shows.width);
        assert_eq!(
            view.sheet_button(code.ground.x + 1.0, code.ground.y + 1.0),
            None
        );
        assert_eq!(view.sheet_button(590.0, 390.0), None);
    }

    #[test]
    fn a_code_block_in_view_is_found_under_the_pointer_with_its_source() {
        let said = vec![
            Part::You {
                text: "How do I run it?".to_owned(),
                pictures: Vec::new(),
            },
            Part::Said {
                text: "Run this:\n\n```sh\ncargo run --release\n```\n\nThen look.".to_owned(),
            },
        ];
        let mut view = View::led(16.0);
        view.show(&said, (600.0, 400.0), 0.0, &mut drawn(600.0));
        let part = view.shown.parts[1];
        let ground = view.laid(1).expect("laid out").codes[0].ground;
        // In the middle of the block: it, with its ground from the view's top.
        let (x, y) = (ground.x + 40.0, part.top + ground.y + ground.height / 2.0);
        let found = view.code_at(x, y).expect("a code block");
        assert_eq!((found.part, found.code), (1, 0));
        assert_eq!(found.ground.y, part.top + ground.y);
        assert_eq!(view.code_source(1, 0), Some("cargo run --release"));
        // Over the words before it, and over what was asked, there is none.
        assert_eq!(view.code_at(x, part.top + 4.0), None);
        assert_eq!(view.code_at(x, view.shown.parts[0].top + 4.0), None);
        assert_eq!(view.code_source(1, 1), None);
    }

    /// Lays a part of `parts` out as it is drawn, 600 wide, what ends a turn with the row for
    /// copying the answer.
    fn answered(parts: Vec<Part>) -> impl FnMut(usize, &Part, Unfolded) -> Laid {
        use crate::sessions::conversation::layout::{lay_out, Opened};
        use crate::text::typeset::measure;
        move |at, part, unfolded| {
            let opened = Opened {
                answer: ends_turn(&parts, at),
                ..Opened::plainly(unfolded.listed)
            };
            lay_out(part, &opened, 600.0, "en", &mut measure)
        }
    }

    #[test]
    fn a_diagram_said_shows_with_a_button_for_its_source_and_back_but_not_while_written() {
        use crate::sessions::conversation::layout::{lay_out, Looks, Opened};
        use crate::text::typeset::measure;
        let ground = [0x1F, 0x1F, 0x22];
        let looks = Looks {
            palette: crate::highlight::Palette {
                look: crate::highlight::Look::Dark,
                ground,
            },
            diagrams: crate::diagram::Colours {
                look: crate::highlight::Look::Dark,
                ground,
                surface: [0x16, 0x16, 0x18],
                ink: [0xE8, 0xE8, 0xEA],
                muted: [0x9A, 0x9A, 0xA0],
                data: [ground; 8],
                faces: 0,
                narrow: false,
            },
        };
        let source = "flowchart LR\n  Said --> Drawn";
        let parts = vec![
            Part::Said {
                text: format!("Here:\n\n```mermaid\n{source}\n```\n"),
            },
            Part::Said {
                text: format!("Still writing:\n\n```mermaid\n{source}"),
            },
        ];
        let lay_with = |sources: BTreeSet<u64>| {
            move |_: usize, part: &Part, unfolded: Unfolded| {
                let opened = Opened {
                    looks: Some(looks),
                    sources: sources.clone(),
                    ..Opened::plainly(unfolded.listed)
                };
                lay_out(part, &opened, 600.0, "en", &mut measure)
            }
        };
        let mut view = View::default();
        view.show(&parts, (600.0, 2000.0), 0.0, &mut lay_with(BTreeSet::new()));
        crate::diagram::settle();
        view.colour(Some(looks), crate::diagram::made());
        view.show(&parts, (600.0, 2000.0), 0.0, &mut lay_with(BTreeSet::new()));
        let code = |view: &View, part: usize| view.laid(part).expect("laid out").codes[0].clone();
        assert_eq!(code(&view, 0).diagram, Some(Diagram::Drawn));
        // One still being written shows its source, with no button beside the copy button.
        assert_eq!(code(&view, 1).diagram, None);
        let tops: Vec<f64> = view.shown.parts.iter().map(|at| at.top).collect();
        let ground = code(&view, 0).ground;
        let on = (ground.x + 8.0, tops[0] + ground.y + 8.0);
        let button = view.source_button(on.0, on.1).expect("a button");
        assert_eq!(button.shows, Diagram::Drawn);
        let copy = copy_button(ground);
        assert!(button.square.x + button.square.width < copy.x && button.square.y == copy.y);
        let not_drawn = code(&view, 1).ground;
        assert_eq!(view.source_button(8.0, tops[1] + not_drawn.y + 8.0), None);
        // Pressed, the diagram shows its source, and pressed again its diagram.
        assert!(view.show_other(0, 0));
        view.show(
            &parts,
            (600.0, 2000.0),
            0.0,
            &mut lay_with(view.sources().clone()),
        );
        assert_eq!(code(&view, 0).diagram, Some(Diagram::Source));
        assert!(view.show_other(0, 0));
        assert!(view.sources().is_empty());
        assert!(!view.show_other(1, 0), "no diagram to show");
    }

    #[test]
    fn the_answer_button_is_under_the_turns_last_words_from_anywhere_in_the_turn() {
        let parts = vec![
            Part::You {
                text: "Why does it fail?".to_owned(),
                pictures: Vec::new(),
            },
            Part::Said {
                text: "Let me look.".to_owned(),
            },
            Part::Did {
                steps: vec!["Read main.rs".to_owned()],
            },
            Part::Said {
                text: "It reads the wrong file.".to_owned(),
            },
        ];
        let mut view = View::default();
        view.show(&parts, (600.0, 400.0), 0.0, &mut answered(parts.clone()));
        let tops: Vec<f64> = view.shown.parts.iter().map(|at| at.top).collect();
        // On the agent's first words of the turn: the button under its last.
        let button = view.answer_at(&parts, tops[1] + 4.0).expect("a button");
        assert_eq!((button.part, button.code), (3, None));
        let square = view.laid(3).and_then(|laid| laid.answer).expect("a row");
        assert_eq!(button.square.y, tops[3] + square.y);
        assert_eq!(view.answer_at(&parts, tops[3] + 4.0), Some(button));
        // On what the person asked: none.
        assert_eq!(view.answer_at(&parts, tops[0] + 4.0), None);
        // It copies all the agent said in the turn, and nothing for a part that ends none.
        assert_eq!(
            view.copy_text(&parts, 3, None).as_deref(),
            Some("Let me look.\n\nIt reads the wrong file.")
        );
        assert_eq!(view.copy_text(&parts, 1, None), None);
        assert_eq!(view.copy_buttons(&parts, 20.0, tops[1] + 4.0), [button]);
        // The button that reads the answer aloud is at its right, wherever it shows.
        let speak = view.speak_at(&parts, tops[1] + 4.0).expect("a button");
        assert_eq!((speak.part, speak.square.y), (3, button.square.y));
        assert!(speak.square.x > button.square.x + button.square.width);
        assert_eq!(view.speak_at(&parts, tops[0] + 4.0), None);
    }

    #[test]
    fn words_found_are_marked_and_the_match_shown_is_brought_into_view() {
        use crate::sessions::conversation::find;
        let parts: Vec<Part> = (0..40)
            .map(|at| Part::Said {
                text: match at {
                    3 => "Here is the needle, and another needle.".to_owned(),
                    _ => format!("Answer {at} has words"),
                },
            })
            .collect();
        let mut lay = drawn(300.0);
        let mut view = View::default();
        view.show(&parts, (300.0, 100.0), 0.0, &mut lay);
        assert!(view.follows());
        assert!(!view.far_from_end(100.0));
        view.find(Some("needle"));
        assert_eq!(view.finding(), Some("needle"));
        // The second needle of part 3, far up the conversation, is shown.
        let laid = lay(3, &parts[3], view.unfolded(3));
        let found = find::matches(3, &laid, "needle");
        assert_eq!(found.len(), 2);
        let y = crate::sessions::conversation::select::frame_of(3, &laid, &found[1])
            .expect("drawn")
            .y;
        view.show_found(found[1], y);
        let offset = view.shown.offset;
        view.show(&parts, (300.0, 100.0), offset, &mut lay);
        let at = view
            .shown
            .parts
            .iter()
            .find(|at| at.part == 3)
            .expect("in view");
        assert!(at.top + y >= 0.0 && at.top + y < 100.0);
        assert!(view.far_from_end(100.0));
        // Both are marked under their letters, the one shown stronger.
        let marks = view.drawn(3).expect("laid out");
        let strengths: Vec<f64> = marks
            .iter()
            .filter_map(|(mark, _)| match mark {
                Mark::Fill { ink, .. } if ink.opacity < 1.0 => Some(ink.opacity),
                _ => None,
            })
            .collect();
        assert_eq!(strengths, [FOUND, FOUND_SHOWN]);
        // Shown again where it is, the view stays.
        view.show_found(found[1], y);
        let tops = view.shown.clone();
        view.show(&parts, (300.0, 100.0), view.shown.offset, &mut lay);
        assert_eq!(view.shown.parts, tops.parts);
        // Finding stopped, nothing is marked.
        view.find(None);
        assert!(matches!(view.drawn(3), Some(Cow::Borrowed(_))));
        assert_eq!(view.found(), None);
        view.go_to_end();
        view.show(&parts, (300.0, 100.0), view.shown.offset, &mut lay);
        assert!(!view.far_from_end(100.0));
    }

    #[test]
    fn a_selection_dragged_past_an_edge_scrolls_faster_the_further_past() {
        // In the view, nothing.
        assert_eq!(edge_scroll(0.0, 300.0, 0.5), 0.0);
        assert_eq!(edge_scroll(300.0, 300.0, 0.5), 0.0);
        // Above it up, under it down, by the same for the same distance.
        let up = edge_scroll(-10.0, 300.0, 0.05);
        assert!(up < 0.0);
        assert_eq!(edge_scroll(310.0, 300.0, 0.05), -up);
        // Further past is faster, to a most.
        assert!(edge_scroll(-60.0, 300.0, 0.05) < up);
        assert_eq!(edge_scroll(-5000.0, 300.0, 0.05), -EDGE_MOST * 0.05);
        // A long gap between draws is no jump.
        assert_eq!(
            edge_scroll(-10.0, 300.0, 3.0),
            edge_scroll(-10.0, 300.0, EDGE_GAP_MOST)
        );
    }
}
