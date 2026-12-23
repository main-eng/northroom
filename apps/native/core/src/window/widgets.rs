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

/// Where widgets of `sizes`, in their order, are in `room`. Of the ways to lay them it takes
/// the one with the largest cells, then the fewest holes, then the fewest rows. The grid's
/// middle is at `middle` across the window, or as near as the room lets it, and at the room's own
/// middle down.
pub fn tiles(room: Rect, middle: f64, sizes: &[Size]) -> Vec<Rect> {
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
    let last = (room.max_x() - MARGIN - wide).max(room.x);
    let left = (middle - wide / 2.0)
        .min(last)
        .max((room.x + MARGIN).min(last))
        .round();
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

/// The place widget `from` takes when it is let go at `x`, `y`: that of the widget there.
pub fn drop_at(tiles: &[Rect], from: usize, x: f64, y: f64) -> Option<usize> {
    let over =
        |tile: &Rect| (tile.x..tile.max_x()).contains(&x) && (tile.y..tile.max_y()).contains(&y);
    tiles.iter().position(over).filter(|to| *to != from)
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
            let [tile] = tiles(ROOM, 760.0, &[size])[..] else {
                panic!("one tile")
            };
            assert_eq!((tile.width, tile.height), points);
            assert_eq!(tile.x - ROOM.x, ROOM.max_x() - tile.max_x());
            assert_eq!(tile.y - ROOM.y, ROOM.max_y() - tile.max_y());
        }
        assert!(tiles(ROOM, 760.0, &[]).is_empty());
        // Over a message box a skin moved aside, as far as the room goes.
        assert_eq!(tiles(ROOM, 640.0, &[Large])[0].x, 640.0 - 178.0);
        assert_eq!(tiles(ROOM, 300.0, &[Large])[0].x, ROOM.x + MARGIN);
        assert_eq!(
            tiles(ROOM, 1270.0, &[Large])[0].max_x(),
            ROOM.max_x() - MARGIN
        );
    }

    #[test]
    fn widgets_go_side_by_side_and_a_small_one_fills_a_hole() {
        let four = tiles(ROOM, 760.0, &[Medium; 4]);
        assert_eq!(four[0].y, four[1].y);
        assert_eq!(four[1].x - four[0].max_x(), GAP);
        assert_eq!((four[2].x, four[2].y), (four[0].x, four[0].max_y() + GAP));
        // Two small ones beside a medium one, under it nothing is left open.
        let mixed = tiles(ROOM, 760.0, &[Large, Medium, Small, Small]);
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

    fn all_in_the_room_and_apart(room: Rect, middle: f64, sizes: &[Size]) {
        let tiles = tiles(room, middle, sizes);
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
        let rooms = [
            (ROOM, 760.0),
            (ROOM, 500.0),
            (small, 632.0),
            (narrow, 900.0),
        ];
        for (room, middle) in rooms {
            for sizes in some_of_each() {
                all_in_the_room_and_apart(room, middle, &sizes);
            }
        }
        // As many as there can be, at the size a pin starts with.
        assert!(tiles(small, 632.0, &[Medium; LIMIT])[0].height >= 100.0);
        // A window too small for anything draws nothing outside itself.
        assert_eq!(
            tiles(Rect::new(0.0, 0.0, 20.0, 20.0), 10.0, &[Small])[0].width,
            0.0
        );
    }

    #[test]
    fn a_widget_let_go_over_another_takes_its_place_and_elsewhere_stays() {
        let tiles = tiles(ROOM, 760.0, &[Medium; 3]);
        let middle = |n: usize| {
            let tile: Rect = tiles[n];
            (tile.x + tile.width / 2.0, tile.y + tile.height / 2.0)
        };
        let (x, y) = middle(2);
        assert_eq!(drop_at(&tiles, 0, x, y), Some(2));
        assert_eq!(drop_at(&tiles, 2, x, y), None);
        assert_eq!(drop_at(&tiles, 0, tiles[0].max_x() + 4.0, y), None);
        assert_eq!(drop_at(&tiles, 0, 10.0, y), None);
    }
}
