//! Which of a conversation's parts are in view, and where: only those are laid out.
//!
//! A conversation grows at its end all day and may hold thousands of parts, so its whole height
//! is never worked out. A part is laid out when it comes into view and kept while it is near;
//! the rest count for an estimate of their height in how long the scrollbar says the
//! conversation is. The place held is the part at the top of the view and how much of it is
//! above the view, or the conversation's end. So what the person reads stays where it is while
//! parts arrive under it and while estimates above it are replaced by heights, and a view at
//! the end stays at the end.

use super::hit::{target, Target};
use super::layout::Laid;
use crate::sessions::history::Part;
use std::collections::{BTreeMap, BTreeSet};

/// A part not yet laid out counts for this much until any is, then for the mean of those that
/// were.
const HEIGHT_GUESSED: f64 = 80.0;
/// Parts this many before and after the ones in view stay laid out.
const KEPT_NEAR: usize = 8;
/// A move of more than this many views is a jump to a place (the scrollbar's knob dragged, a
/// press on its track) and not a scroll through every part on the way.
const JUMP_VIEWS: f64 = 2.0;

/// Lays out the part with this place in the conversation at the view's width; `true` with its
/// steps listed.
pub type Lay<'a> = dyn FnMut(usize, &Part, bool) -> Laid + 'a;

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

/// A view of one conversation.
pub struct View {
    /// The room above the conversation's first part.
    lead: f64,
    /// The width the parts are laid out at.
    width: f64,
    /// Each part's height once it was laid out at `width`.
    heights: Vec<Option<f64>>,
    /// The parts laid out now: those in view and near it.
    laid: BTreeMap<usize, Laid>,
    /// The parts whose steps are listed.
    open: BTreeSet<usize>,
    place: Place,
    /// How many parts there were when last shown, and how much the last of them held: a part
    /// the agent is still adding steps to is laid out again when it has grown.
    seen: (usize, usize),
    shown: Shown,
}

impl Default for View {
    fn default() -> Self {
        Self {
            lead: 0.0,
            width: 0.0,
            heights: Vec::new(),
            laid: BTreeMap::new(),
            open: BTreeSet::new(),
            place: Place::End,
            seen: (0, 0),
            shown: Shown::default(),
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

    /// Lists the steps of part `part`, or folds them into one line again.
    pub fn toggle_steps(&mut self, part: usize) {
        if !self.open.remove(&part) {
            self.open.insert(part);
        }
        self.forget(part);
    }

    /// Has part `part` laid out again when it is next in view.
    fn forget(&mut self, part: usize) {
        if let Some(height) = self.heights.get_mut(part) {
            *height = None;
        }
        self.laid.remove(&part);
    }

    /// Takes in `parts` as they are now and the `width` they are to be laid out at: every part
    /// is laid out again at another width, and the part that was last is when the conversation
    /// has grown, since the agent may have added steps to it.
    fn fit(&mut self, parts: &[Part], width: f64) {
        // A history shorter than it was has been written anew: none of it is what was shown.
        let anew = parts.len() < self.seen.0;
        if anew {
            self.open.clear();
            self.place = Place::End;
        }
        if anew || width != self.width {
            self.width = width;
            self.heights.clear();
            self.laid.clear();
        }
        let now = (parts.len(), parts.last().map_or(0, Part::weight));
        if now != self.seen {
            self.forget(self.seen.0.saturating_sub(1));
            self.seen = now;
        }
        self.heights.resize(parts.len(), None);
    }

    /// Part `part`'s height, laying it out when that is not known or its marks were let go.
    fn height(&mut self, part: usize, showing: &mut Showing) -> f64 {
        if let (Some(height), true) = (self.heights[part], self.laid.contains_key(&part)) {
            return height;
        }
        let laid = (showing.lay)(part, &showing.parts[part], self.open.contains(&part));
        let height = laid.height + self.above(part);
        self.heights[part] = Some(height);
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
        let known: Vec<f64> = self.heights.iter().copied().flatten().collect();
        if known.is_empty() {
            return HEIGHT_GUESSED;
        }
        known.iter().sum::<f64>() / known.len() as f64
    }

    /// What part `part` counts for in the conversation's length: its height once it was laid
    /// out, else `guessed` and the room above it.
    fn counted(&self, part: usize, guessed: f64) -> f64 {
        self.known(part)
            .unwrap_or_else(|| guessed + self.above(part))
    }

    /// How long the conversation is with each part not laid out counting for `guessed`.
    fn length(&self, guessed: f64) -> f64 {
        (0..self.heights.len())
            .map(|part| self.counted(part, guessed))
            .sum()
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
        let before: f64 = (0..first.part)
            .map(|part| self.counted(part, guessed))
            .sum();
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

    fn tall(_: usize, part: &Part, open: bool) -> Laid {
        let height = match part {
            Part::You { text } | Part::Said { text } => text.parse().expect("a height"),
            Part::Did { steps } if open => steps.len() as f64 * 20.0,
            Part::Did { .. } => 20.0,
        };
        Laid {
            marks: Vec::new(),
            links: Vec::new(),
            height,
        }
    }

    /// Shows `parts` in a view 300 wide and 100 tall with the scrollbar moved `by` since last
    /// shown, and says how many parts were laid out for it.
    fn show(view: &mut View, parts: &[Part], by: f64) -> (Shown, usize) {
        let laid = Cell::new(0);
        let wanted = view.shown.offset + by;
        let shown = view
            .show(parts, (300.0, 100.0), wanted, &mut |at, part, open| {
                laid.set(laid.get() + 1);
                tall(at, part, open)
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
            .show(&said, (500.0, 100.0), wanted, &mut |at, part, open| {
                laid.set(laid.get() + 1);
                tall(at, part, open)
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
    fn a_press_is_on_the_part_under_it() {
        use crate::sessions::conversation::layout::lay_out;
        use crate::text::typeset::measure;
        let said = vec![
            Part::Said {
                text: "First words".to_owned(),
            },
            Part::Did {
                steps: vec!["One".to_owned(), "Two".to_owned()],
            },
        ];
        let mut view = View::default();
        view.show(&said, (600.0, 400.0), 0.0, &mut |_, part, open| {
            lay_out(part, open, 600.0, "en", &mut measure)
        });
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
}
