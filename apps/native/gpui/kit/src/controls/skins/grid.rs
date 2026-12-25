//! Where the themes' tiles are (ADR-0027): a head, the search field over the row of
//! collections, then rows of tiles, as many as there are. Distances down the control are `f64`:
//! a million tiles are thirty million points tall, where an `f32` no longer tells one point
//! from the next. Painting and hit testing share this geometry, so a press lands on the tile
//! drawn under it.

use std::ops::Range;

/// Between tiles, across and down.
pub(super) const GAP: f32 = 14.0;
/// A tile's name under its picture.
pub(super) const CAPTION: f32 = 26.0;
/// The search field's row and the collections' row.
pub(super) const SEARCH: f32 = 40.0;
pub(super) const CHIPS: f32 = 32.0;
/// Over the search field, and between it and the collections.
pub(super) const PAD: f32 = 10.0;
/// The head: the two rows, the room around them, and 14 pt over the first tiles.
pub(super) const HEAD: f32 = PAD + SEARCH + PAD + CHIPS + 14.0;
/// The room for the words that say no theme was found, where the tiles would be.
pub(super) const NOTHING: f32 = 120.0;
/// A tile's picture is at least this wide: as many columns as fit at that. A window in it is
/// still told from another at this size.
const LEAST: f32 = 200.0;

/// A move among the tiles with an arrow key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Grid {
    pub width: f32,
    pub cols: usize,
    /// How many tiles show.
    pub count: usize,
    /// A tile's picture, wide by tall.
    pub preview: (f32, f32),
}

impl Grid {
    /// `shape` is how tall a tile's picture is for its width.
    pub fn new(room: f32, count: usize, shape: f32) -> Self {
        let width = room.max(LEAST);
        let cols = (((width + GAP) / (LEAST + GAP)).floor() as usize).max(1);
        let wide = ((width - (cols - 1) as f32 * GAP) / cols as f32).floor();
        Self {
            width,
            cols,
            count,
            preview: (wide, (wide * shape).round()),
        }
    }

    /// From one row's top to the next.
    pub fn row(&self) -> f64 {
        f64::from(self.preview.1 + CAPTION + GAP)
    }

    /// The control's height: the head, then every row, or the words that say none was found.
    pub fn height(&self) -> f64 {
        let rows = self.count.div_ceil(self.cols);
        let tiles = if rows == 0 {
            f64::from(NOTHING)
        } else {
            rows as f64 * self.row()
        };
        f64::from(HEAD) + tiles
    }

    /// How far below the control's top the row of tile `slot` starts.
    pub fn top_of(&self, slot: usize) -> f64 {
        f64::from(HEAD) + (slot / self.cols) as f64 * self.row()
    }

    /// The tiles of every row any part of which is between `from` and `to` below the
    /// control's top.
    pub fn between(&self, from: f64, to: f64) -> Range<usize> {
        let row = |down: f64| ((down - f64::from(HEAD)) / self.row()).max(0.0);
        let first = (row(from).floor() as usize).saturating_mul(self.cols);
        let last = (row(to).ceil() as usize).saturating_mul(self.cols);
        first.min(self.count)..last.min(self.count)
    }

    /// The left of tile `slot`'s picture from the control's left.
    pub fn left_of(&self, slot: usize) -> f32 {
        (slot % self.cols) as f32 * (self.preview.0 + GAP)
    }

    /// The tile whose picture or name is `across` and `down` from the control's top-left.
    pub fn at(&self, across: f32, down: f64) -> Option<usize> {
        let down = down - f64::from(HEAD);
        if across < 0.0 || down < 0.0 {
            return None;
        }
        let stride = self.preview.0 + GAP;
        let col = (across / stride).floor();
        let row = (down / self.row()).floor();
        let on_tile = across - col * stride <= self.preview.0
            && down - row * self.row() <= f64::from(self.preview.1 + CAPTION);
        let slot = (row as usize)
            .checked_mul(self.cols)?
            .checked_add(col as usize)?;
        (on_tile && (col as usize) < self.cols && slot < self.count).then_some(slot)
    }

    /// The tile an arrow key moves to from `from`: the first with none to move from, the
    /// last for a step down that would pass it from a row above, and `from` itself at an edge.
    pub fn moved(&self, from: Option<usize>, step: Step) -> Option<usize> {
        let last = self.count.checked_sub(1)?;
        let Some(from) = from else {
            return Some(0);
        };
        Some(match step {
            Step::Left => from.saturating_sub(1),
            Step::Right => (from + 1).min(last),
            Step::Up => from.checked_sub(self.cols).unwrap_or(from),
            Step::Down if from + self.cols <= last => from + self.cols,
            Step::Down if from / self.cols < last / self.cols => last,
            Step::Down => from,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid(room: f32, count: usize) -> Grid {
        Grid::new(room, count, 0.625)
    }

    #[test]
    fn as_many_columns_as_fit_and_a_picture_keeps_its_shape() {
        let wide = laid(960.0, 200);
        assert_eq!((wide.cols, wide.preview), (4, (229.0, 143.0)));
        assert_eq!(wide.row(), 183.0);
        assert_eq!(wide.height(), 106.0 + 50.0 * 183.0);
        assert_eq!(laid(544.0, 200).cols, 2);
        let narrow = laid(120.0, 3);
        assert_eq!((narrow.cols, narrow.width), (1, 200.0));
        // Nothing found leaves room to say so.
        assert_eq!(laid(960.0, 0).height(), 106.0 + 120.0);
    }

    #[test]
    fn a_press_lands_on_the_tile_drawn_under_it_and_nowhere_between_tiles() {
        for room in [960.0, 700.0, 544.0, 300.0, 150.0] {
            let grid = laid(room, 23);
            for slot in 0..23 {
                let (left, top) = (grid.left_of(slot), grid.top_of(slot));
                assert_eq!(grid.at(left + 1.0, top + 1.0), Some(slot), "{room}");
                let name = top + f64::from(grid.preview.1) + 10.0;
                assert_eq!(grid.at(left + grid.preview.0 - 1.0, name), Some(slot));
            }
            assert_eq!(grid.at(5.0, 50.0), None, "the head is no tile");
            assert_eq!(grid.at(5.0, grid.top_of(0) + grid.row() - 2.0), None);
            assert_eq!(grid.at(5.0, grid.height() + 1.0), None, "past the last row");
            if grid.cols > 1 {
                assert_eq!(grid.at(grid.preview.0 + 5.0, grid.top_of(0) + 5.0), None);
                let blank = grid.cols * (23 / grid.cols) + 23 % grid.cols;
                assert_eq!(
                    grid.at(grid.left_of(blank) + 5.0, grid.top_of(22) + 5.0),
                    None
                );
            }
        }
    }

    #[test]
    fn only_the_rows_in_view_are_drawn_of_a_million_tiles() {
        let grid = laid(960.0, 1_000_000);
        assert_eq!(grid.height(), 106.0 + 250_000.0 * 183.0);
        // An 800 pt window from the top: the head, then rows 0 to 3.
        assert_eq!(grid.between(0.0, 800.0), 0..16);
        // The same window thirty million points down, to the point.
        let deep = grid.top_of(999_000) + 0.25;
        assert_eq!(grid.top_of(999_000), 106.0 + 249_750.0 * 183.0);
        let shown = grid.between(deep, deep + 800.0);
        assert_eq!(shown, 999_000..999_020);
        assert_eq!(grid.at(250.0, deep + 10.0), Some(999_001));
        assert_eq!(grid.top_of(999_001), grid.top_of(999_000));
        // Past the end nothing is drawn.
        assert_eq!(
            grid.between(grid.height() + 5.0, grid.height() + 800.0)
                .len(),
            0
        );
        assert_eq!(
            grid.between(-900.0, -100.0),
            0..0,
            "all of it below the window"
        );
    }

    #[test]
    fn the_arrows_move_a_tile_at_a_time_and_stop_at_the_edges() {
        let grid = laid(960.0, 14);
        assert_eq!(
            grid.moved(None, Step::Down),
            Some(0),
            "the first, from none"
        );
        assert_eq!(grid.moved(Some(0), Step::Left), Some(0));
        assert_eq!(grid.moved(Some(0), Step::Up), Some(0));
        assert_eq!(
            grid.moved(Some(3), Step::Right),
            Some(4),
            "on to the next row"
        );
        assert_eq!(grid.moved(Some(6), Step::Up), Some(2));
        assert_eq!(grid.moved(Some(6), Step::Down), Some(10));
        assert_eq!(
            grid.moved(Some(10), Step::Down),
            Some(13),
            "the last, from above it"
        );
        assert_eq!(
            grid.moved(Some(12), Step::Down),
            Some(12),
            "the last row stays"
        );
        assert_eq!(grid.moved(Some(13), Step::Right), Some(13));
        assert_eq!(laid(960.0, 0).moved(None, Step::Down), None);
    }
}
