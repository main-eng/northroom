//! The collections as one row that slides sideways (ADR-0027): however many there are, they
//! take one line. The row slides under a sideways wheel or the arrows at its ends, and brings
//! the collection chosen into view.

/// Between two collections, and each one's room around its name.
const BETWEEN: f32 = 4.0;
pub(super) const AROUND: f32 = 13.0;
/// An arrow at an end of the row, and how far from an end a collection starts to fade.
pub(super) const ARROW: f32 = 28.0;
const FADE: f32 = 56.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Chips {
    /// Each collection's left edge in the row before it slides, and its width.
    spans: Vec<(f32, f32)>,
    /// How far the row has slid to the left.
    pub slid: f32,
}

impl Chips {
    /// A row of collections whose names are this wide.
    pub fn of(names: impl IntoIterator<Item = f32>) -> Self {
        let mut left = 0.0;
        let spans = names
            .into_iter()
            .map(|name| {
                let span = (left, name + 2.0 * AROUND);
                left += span.1 + BETWEEN;
                span
            })
            .collect();
        Self { spans, slid: 0.0 }
    }

    pub fn len(&self) -> usize {
        self.spans.len()
    }

    fn length(&self) -> f32 {
        self.spans.last().map_or(0.0, |(left, width)| left + width)
    }

    /// How far the row can slide in `room`.
    fn most(&self, room: f32) -> f32 {
        (self.length() - room).max(0.0)
    }

    /// Whether collections wait past the left end of `room`, and past the right.
    pub fn more(&self, room: f32) -> (bool, bool) {
        (self.slid > 0.5, self.slid < self.most(room) - 0.5)
    }

    /// Slides the row `by` to the left, as far as its ends. Whether it moved.
    pub fn slide(&mut self, by: f32, room: f32) -> bool {
        let to = (self.slid + by).clamp(0.0, self.most(room));
        std::mem::replace(&mut self.slid, to) != to
    }

    /// Slides just far enough that collection `index` shows whole in `room`, clear of the
    /// arrow at an end that has more.
    pub fn reveal(&mut self, index: usize, room: f32) {
        let Some((left, width)) = self.spans.get(index).copied() else {
            return;
        };
        let least = left + width + ARROW - room;
        let most = left - ARROW;
        let to = self.slid.max(least).min(most);
        self.slid = to.clamp(0.0, self.most(room));
    }

    /// Collection `index`: its left edge from the row's, as slid, and its width.
    pub fn span(&self, index: usize) -> (f32, f32) {
        let (left, width) = self.spans[index];
        (left - self.slid, width)
    }

    /// The collection `across` from the row's left in `room`.
    pub fn at(&self, across: f32, room: f32) -> Option<usize> {
        if !(0.0..room).contains(&across) {
            return None;
        }
        (0..self.len()).find(|index| {
            let (left, width) = self.span(*index);
            (left..left + width).contains(&across)
        })
    }

    /// How much of collection `index` shows, 0 to 1: it fades towards an end of `room` that
    /// has more past it.
    pub fn shown(&self, index: usize, room: f32) -> f32 {
        let (left, width) = self.span(index);
        let (before, after) = self.more(room);
        let from_left = if before {
            (left + width / 2.0) / FADE
        } else {
            1.0
        };
        let from_right = if after {
            (room - left - width / 2.0) / FADE
        } else {
            1.0
        };
        from_left.min(from_right).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_slides_between_its_ends_and_brings_a_collection_into_view() {
        // Ten collections, each 74 wide with its room, 4 apart: 776 in all.
        let mut chips = Chips::of([48.0; 10]);
        assert_eq!((chips.len(), chips.length()), (10, 776.0));
        assert_eq!(chips.more(400.0), (false, true));
        assert_eq!(chips.more(800.0), (false, false), "all of them fit");
        assert!(!chips.slide(-30.0, 400.0), "already at the left end");
        assert!(chips.slide(100.0, 400.0));
        assert_eq!((chips.slid, chips.more(400.0)), (100.0, (true, true)));
        assert_eq!(chips.span(2), (56.0, 74.0));
        assert_eq!(chips.at(60.0, 400.0), Some(2));
        assert_eq!(chips.at(54.0, 400.0), None, "between two");
        assert_eq!(chips.at(410.0, 400.0), None, "past the row");
        assert!(chips.slide(900.0, 400.0));
        assert_eq!((chips.slid, chips.more(400.0)), (376.0, (true, false)));
        // The first is brought back whole, the last whole at the other end.
        chips.reveal(0, 400.0);
        assert_eq!(chips.slid, 0.0);
        chips.reveal(9, 400.0);
        assert_eq!(chips.slid, 376.0);
        // One in the middle shows clear of the arrow at the end it was past.
        chips.reveal(4, 400.0);
        assert_eq!(chips.slid, 4.0 * 78.0 - ARROW);
        chips.reveal(5, 400.0);
        assert_eq!(chips.slid, 4.0 * 78.0 - ARROW, "already in view");
        chips.reveal(99, 400.0);
    }

    #[test]
    fn a_collection_fades_towards_an_end_that_has_more() {
        let mut chips = Chips::of([48.0; 10]);
        assert_eq!(chips.shown(0, 400.0), 1.0, "nothing past the left end");
        assert!(chips.shown(5, 400.0) < 0.2, "half past the right end");
        assert_eq!(chips.shown(2, 400.0), 1.0);
        chips.slide(376.0, 400.0);
        assert_eq!(chips.shown(9, 400.0), 1.0, "nothing past the right end");
        assert!(chips.shown(5, 400.0) < 1.0);
    }
}
