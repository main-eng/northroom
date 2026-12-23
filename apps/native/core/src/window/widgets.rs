//! Home's widgets: live pages on one grid over the message box, as on a phone's home screen.
//! They are laid in the person's order, each as many cells as its size takes, and all of them
//! are always in sight: the cells shrink before anything would have to scroll.

use crate::geometry::Rect;
use serde::{Deserialize, Serialize};

/// The most there can be. With this many at the size a pin starts with, a page still has room
/// for one plain thing in the smallest window.
pub const LIMIT: usize = 8;
/// A cell's side where there is room for it. A window with more room leaves it around the grid.
pub const CELL: f64 = 170.0;
/// Between two widgets, and the least around them all.
pub const GAP: f64 = 16.0;
const MARGIN: f64 = 24.0;
/// The most cells side by side.
const MOST_ACROSS: usize = 8;

/// How many cells a widget takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Size {
    /// One cell.
    Small,
    /// Two by two.
    Large,
    /// Two side by side.
    #[default]
    #[serde(other)]
    Medium,
}

impl Size {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    /// Cells across and down.
    fn cells(self) -> (usize, usize) {
        match self {
            Self::Small => (1, 1),
            Self::Medium => (2, 1),
            Self::Large => (2, 2),
        }
    }

    /// Its points across and down with cells `cell` wide.
    pub fn points(self, cell: f64) -> (f64, f64) {
        let (across, down) = self.cells();
        (long(across, cell), long(down, cell))
    }
}

/// `count` cells in a line, with the gaps between them.
fn long(count: usize, cell: f64) -> f64 {
    count as f64 * cell + count.saturating_sub(1) as f64 * GAP
}

/// Where each widget goes on a grid, in cells, and how many it comes to.
struct Packed {
    at: Vec<(usize, usize)>,
    across: usize,
    down: usize,
    empty: usize,
}

/// Each of `sizes` in the first place it fits, row by row, so a small one fills the hole a
/// larger one left.
fn packed(sizes: &[Size], columns: usize) -> Packed {
    let mut rows: Vec<Vec<bool>> = Vec::new();
    let mut at = Vec::with_capacity(sizes.len());
    let mut across = 0;
    for size in sizes {
        let (wide, tall) = size.cells();
        let wide = wide.min(columns);
        let free = |rows: &[Vec<bool>], column: usize, row: usize| {
            let mut under = rows.iter().skip(row).take(tall);
            under.all(|cells| cells[column..column + wide].iter().all(|taken| !taken))
        };
        let place = (0..=rows.len())
            .flat_map(|row| (0..=columns - wide).map(move |column| (column, row)))
            .find(|&(column, row)| free(&rows, column, row));
        // The row under the last is always free.
        let (column, row) = place.unwrap_or((0, rows.len()));
        rows.resize(rows.len().max(row + tall), vec![false; columns]);
        for cells in rows.iter_mut().skip(row).take(tall) {
            cells[column..column + wide].fill(true);
        }
        across = across.max(column + wide);
        at.push((column, row));
    }
    let taken = rows.iter().flatten().filter(|taken| **taken).count();
    Packed {
        at,
        across,
        down: rows.len(),
        empty: across * rows.len() - taken,
    }
}

/// Where widgets of `sizes`, in their order, are in `room`, about its middle. Of the ways to lay
/// them it takes the one with the largest cells, then the fewest holes, then the fewest rows.
pub fn tiles(room: Rect, sizes: &[Size]) -> Vec<Rect> {
    let (width, height) = (room.width - 2.0 * MARGIN, room.height - 2.0 * MARGIN);
    let share = |room: f64, count: usize| (room + GAP) / count.max(1) as f64 - GAP;
    let best = (2..=MOST_ACROSS)
        .map(|columns| {
            let packed = packed(sizes, columns);
            let fits = share(width, packed.across).min(share(height, packed.down));
            (fits.min(CELL).floor().max(0.0), packed)
        })
        .reduce(|best, next| {
            let rank = |(cell, packed): &(f64, Packed)| (-cell, packed.empty, packed.down);
            if rank(&next) < rank(&best) {
                next
            } else {
                best
            }
        });
    let Some((cell, packed)) = best else {
        return Vec::new();
    };
    let (wide, tall) = (long(packed.across, cell), long(packed.down, cell));
    let left = room.x + ((room.width - wide) / 2.0).max(0.0).round();
    let top = room.y + ((room.height - tall) / 2.0).round();
    packed
        .at
        .iter()
        .zip(sizes)
        .map(|(&(column, row), size)| {
            let (width, height) = size.points(cell);
            Rect::new(
                left + column as f64 * (cell + GAP),
                top + row as f64 * (cell + GAP),
                width,
                height,
            )
        })
        .collect()
}

/// How much nearer another place has to be before a widget being dragged leaves the one it has,
/// so a hand that is not quite still does not shuffle the others.
const STICKS: f64 = 12.0;

/// `0..count` with `from` put in the place `to`: what the order would be.
pub fn moved(count: usize, from: usize, to: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).filter(|at| *at != from).collect();
    order.insert(to.min(order.len()), from);
    order
}

/// The place in the order that brings widget `from` nearest to `at`, the middle of where the
/// person holds it, when the others make way. `now` is the place it has while it is held.
pub fn place_at(room: Rect, sizes: &[Size], (from, now): (usize, usize), at: (f64, f64)) -> usize {
    let away = |to: usize| {
        let order: Vec<Size> = moved(sizes.len(), from, to)
            .into_iter()
            .map(|at| sizes[at])
            .collect();
        let tile = tiles(room, &order)[to];
        let (x, y) = (tile.x + tile.width / 2.0, tile.y + tile.height / 2.0);
        let stays = if to == now { STICKS } else { 0.0 };
        (x - at.0).hypot(y - at.1) - stays
    };
    (0..sizes.len())
        .map(|to| (away(to), to.abs_diff(now), to))
        .min_by(|one, other| one.0.total_cmp(&other.0).then(one.1.cmp(&other.1)))
        .map_or(from, |(_, _, to)| to)
}

/// The size whose corner is nearest to one dragged to `across` and `down` from the widget's top
/// left, on a grid of cells `cell` wide.
pub fn size_at(cell: f64, across: f64, down: f64) -> Size {
    let away = |size: &Size| {
        let (width, height) = size.points(cell);
        (width - across).hypot(height - down)
    };
    Size::ALL
        .into_iter()
        .min_by(|one, other| away(one).total_cmp(&away(other)))
        .unwrap_or_default()
}

/// How wide the cells are that make a widget of `size` `width` points wide.
pub fn cell_of(size: Size, width: f64) -> f64 {
    let across = size.cells().0 as f64;
    (width - (across - 1.0) * GAP) / across
}

#[cfg(test)]
mod tests {
    use super::*;
    use Size::{Large, Medium, Small};

    /// Home in the first window, beside the sidebar and over the message box.
    const ROOM: Rect = Rect {
        x: 240.0,
        y: 42.0,
        width: 1040.0,
        height: 640.0,
    };

    #[test]
    fn one_widget_stands_in_the_middle_at_its_full_size() {
        for (size, points) in [
            (Small, (170.0, 170.0)),
            (Medium, (356.0, 170.0)),
            (Large, (356.0, 356.0)),
        ] {
            let [tile] = tiles(ROOM, &[size])[..] else {
                panic!("one tile")
            };
            assert_eq!((tile.width, tile.height), points);
            assert_eq!(tile.x - ROOM.x, ROOM.max_x() - tile.max_x());
            assert_eq!(tile.y - ROOM.y, ROOM.max_y() - tile.max_y());
        }
        assert!(tiles(ROOM, &[]).is_empty());
    }

    #[test]
    fn widgets_go_side_by_side_and_a_small_one_fills_a_hole() {
        let four = tiles(ROOM, &[Medium; 4]);
        assert_eq!(four[0].y, four[1].y);
        assert_eq!(four[1].x - four[0].max_x(), GAP);
        assert_eq!((four[2].x, four[2].y), (four[0].x, four[0].max_y() + GAP));
        // Two small ones beside a medium one, under it nothing is left open.
        let mixed = tiles(ROOM, &[Large, Medium, Small, Small]);
        assert_eq!(mixed[1].y, mixed[0].y);
        assert_eq!(mixed[2].y, mixed[1].max_y() + GAP);
        assert_eq!(mixed[3].max_x(), mixed[1].max_x());
        assert_eq!(mixed[3].max_y(), mixed[0].max_y());
    }

    fn apart(one: &Rect, other: &Rect) -> bool {
        one.max_x() <= other.x
            || other.max_x() <= one.x
            || one.max_y() <= other.y
            || other.max_y() <= one.y
    }

    fn all_in_the_room_and_apart(room: Rect, sizes: &[Size]) {
        let tiles = tiles(room, sizes);
        assert_eq!(tiles.len(), sizes.len());
        for (n, tile) in tiles.iter().enumerate() {
            assert!(tile.width >= 60.0 && tile.height >= 60.0, "{sizes:?}");
            assert!(tile.x >= room.x && tile.max_x() <= room.max_x());
            assert!(tile.y >= room.y && tile.max_y() <= room.max_y());
            assert!(tiles[..n].iter().all(|other| apart(tile, other)));
        }
    }

    /// Every count of widgets, all of one size and of sizes mixed.
    fn some_of_each() -> Vec<Vec<Size>> {
        let each = (1..=LIMIT).flat_map(|count| (0..3).map(move |turn| (count, turn)));
        each.flat_map(|(count, turn)| {
            let mixed = (0..count).map(|n| Size::ALL[(n * turn) % 3]).collect();
            [mixed, vec![Size::ALL[turn]; count]]
        })
        .collect()
    }

    #[test]
    fn whatever_is_pinned_all_of_it_is_in_the_room_and_nothing_overlaps() {
        let small = Rect::new(240.0, 42.0, 784.0, 540.0);
        let narrow = Rect::new(520.0, 42.0, 504.0, 540.0);
        for room in [ROOM, small, narrow] {
            for sizes in some_of_each() {
                all_in_the_room_and_apart(room, &sizes);
            }
        }
        // As many as there can be, at the size a pin starts with.
        assert!(tiles(small, &[Medium; LIMIT])[0].height >= 100.0);
        // A window too small for anything draws nothing outside itself.
        assert_eq!(
            tiles(Rect::new(0.0, 0.0, 20.0, 20.0), &[Small])[0].width,
            0.0
        );
    }

    fn middle_of(tile: Rect) -> (f64, f64) {
        (tile.x + tile.width / 2.0, tile.y + tile.height / 2.0)
    }

    #[test]
    fn a_widget_dragged_over_another_takes_its_place_and_the_rest_make_way() {
        let sizes = [Medium; 4];
        let tiles = tiles(ROOM, &sizes);
        for from in 0..4 {
            for (to, tile) in tiles.iter().enumerate() {
                let at = middle_of(*tile);
                assert_eq!(place_at(ROOM, &sizes, (from, from), at), to);
            }
        }
        assert_eq!(moved(4, 0, 2), [1, 2, 0, 3]);
        assert_eq!(moved(4, 3, 0), [3, 0, 1, 2]);
        // Past the last one is the last place, and one alone has nowhere else to be.
        let below = (ROOM.max_x(), ROOM.max_y());
        assert_eq!(place_at(ROOM, &sizes, (0, 0), below), 3);
        assert_eq!(place_at(ROOM, &[Large], (0, 0), below), 0);
    }

    /// Held still, or a hand's shake away from still, it keeps the place it was given, whatever
    /// the sizes: a place that led to another would have the widgets jump for ever.
    #[test]
    fn a_widget_held_still_settles_in_one_place() {
        for sizes in some_of_each() {
            for from in 0..sizes.len() {
                for (x, y) in [
                    (300.0, 90.0),
                    (640.0, 300.0),
                    (760.0, 380.0),
                    (1200.0, 600.0),
                ] {
                    let place = |now, x| place_at(ROOM, &sizes, (from, now), (x, y));
                    let first = place(from, x);
                    let second = place(first, x);
                    assert_eq!(second, first, "{sizes:?} {from}");
                    assert_eq!(place(second, x + 4.0), second, "{sizes:?} {from}");
                }
            }
        }
    }

    #[test]
    fn a_dragged_corner_chooses_the_size_it_is_nearest_to() {
        for size in Size::ALL {
            let (across, down) = size.points(150.0);
            assert_eq!(size_at(150.0, across + 30.0, down - 30.0), size);
            assert_eq!(cell_of(size, across), 150.0);
        }
        assert_eq!(size_at(150.0, -400.0, -400.0), Small);
        assert_eq!(size_at(150.0, 2000.0, 2000.0), Large);
    }
}
