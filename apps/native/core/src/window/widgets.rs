//! Home's widgets: live pages the person puts where they like, at any size, on one fine grid
//! that fills Home over the message box. The grid is as many cells in every window, so what is
//! arranged in one keeps its shape in another and all of it is always in sight: the cells grow
//! and shrink with the window. Nothing overlaps: the others make way for the one that is moved
//! or sized (`make_way`).

use crate::geometry::Rect;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;

/// The most there can be. With this many a page still has room for one plain thing in the
/// smallest window.
pub const LIMIT: usize = 8;
/// The grid's cells across and down. In the first window one is some 20 points a side: fine
/// enough to give a widget any shape, and coarse enough that two put side by side line up.
/// Both halve, and the first splits in three, as a person would divide Home.
pub const ACROSS: u16 = 48;
pub const DOWN: u16 = 32;
/// The fewest cells across and down a widget has.
pub const LEAST: (u16, u16) = (6, 5);
/// What a new pin takes where there is room: a third of Home by a half.
const NEW: (u16, u16) = (16, 16);
/// The points between two widgets, as the person has it: at first what is between the window's
/// panes, whose glass is drawn by this too (`kit::scene`), and never more than the most.
pub const SPACE: u16 = 8;
pub const MOST_SPACE: u16 = 48;
/// What one press on the spacing's buttons changes it by.
pub const SPACE_STEP: u16 = 4;

/// The cells a widget has: its top left one, and how many across and down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cells {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Cells {
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn right(self) -> u16 {
        self.x.saturating_add(self.width)
    }

    fn foot(self) -> u16 {
        self.y.saturating_add(self.height)
    }

    /// Whether a widget can have these: all of them on the grid, and not too few.
    pub fn can_be(self) -> bool {
        self.width >= LEAST.0
            && self.height >= LEAST.1
            && self.right() <= ACROSS
            && self.foot() <= DOWN
    }

    pub fn apart(self, other: Self) -> bool {
        self.right() <= other.x
            || other.right() <= self.x
            || self.foot() <= other.y
            || other.foot() <= self.y
    }

    pub fn apart_from(self, taken: &[Self]) -> bool {
        taken.iter().all(|other| self.apart(*other))
    }

    fn area(self) -> u32 {
        u32::from(self.width) * u32::from(self.height)
    }
}

/// Whether every one of `places` can be, and no two overlap.
pub fn stand_apart(places: &[Cells]) -> bool {
    let mut each = places.iter().enumerate();
    each.all(|(at, cells)| cells.can_be() && cells.apart_from(&places[..at]))
}

/// The grid as it is laid in a window: the room its widgets fill to the edge, and the points the
/// person wants between two of them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grid {
    pub room: Rect,
    pub space: u16,
}

impl Grid {
    /// The most there can be between two widgets here: a small window's leaves the least widget
    /// half of its cells.
    fn most_space(self) -> u16 {
        let half = |side: f64, cells: u16, least: u16| {
            side.max(0.0) / f64::from(cells) * f64::from(least) / 2.0
        };
        let across = half(self.room.width, ACROSS, LEAST.0);
        let most = across.min(half(self.room.height, DOWN, LEAST.1));
        ((most / f64::from(SPACE_STEP)) as u16 * SPACE_STEP).min(MOST_SPACE)
    }

    /// The points there are between two widgets.
    pub fn space(self) -> u16 {
        self.space.min(self.most_space())
    }

    /// The space a press for less gives, and one for more.
    pub fn spaces(self) -> [u16; 2] {
        let space = self.space();
        let more = (space + SPACE_STEP).min(self.most_space());
        [space.saturating_sub(SPACE_STEP), more.max(space)]
    }

    /// The grid's top left corner and a cell's points across and down. Half the space is on each
    /// side of a widget, and at the room's edge that half is outside it.
    fn laid(self) -> (f64, f64, f64, f64) {
        let space = f64::from(self.space());
        let across = (self.room.width.max(0.0) + space) / f64::from(ACROSS);
        let down = (self.room.height.max(0.0) + space) / f64::from(DOWN);
        let half = space / 2.0;
        (self.room.x - half, self.room.y - half, across, down)
    }

    /// Where a widget with `cells` is, in whole points.
    pub fn tile(self, cells: Cells) -> Rect {
        let (left, top, across, down) = self.laid();
        let half = f64::from(self.space()) / 2.0;
        let x = (left + f64::from(cells.x) * across + half).round();
        let y = (top + f64::from(cells.y) * down + half).round();
        let right = (left + f64::from(cells.right()) * across - half).round();
        let foot = (top + f64::from(cells.foot()) * down - half).round();
        Rect::new(x, y, (right - x).max(0.0), (foot - y).max(0.0))
    }

    /// `cells` where their widget's top left corner is nearest to `at`, all of it on the grid.
    pub fn moved(self, cells: Cells, at: (f64, f64)) -> Cells {
        let (left, top, across, down) = self.laid();
        let half = f64::from(self.space()) / 2.0;
        Cells {
            x: nearest(at.0 - half - left, across, 0, ACROSS - cells.width),
            y: nearest(at.1 - half - top, down, 0, DOWN - cells.height),
            ..cells
        }
    }

    /// `cells` as wide and as tall as brings their widget's bottom right corner nearest to `at`.
    pub fn sized(self, cells: Cells, at: (f64, f64)) -> Cells {
        let (left, top, across, down) = self.laid();
        let half = f64::from(self.space()) / 2.0;
        let right = nearest(at.0 + half - left, across, cells.x + LEAST.0, ACROSS);
        let foot = nearest(at.1 + half - top, down, cells.y + LEAST.1, DOWN);
        Cells {
            width: right - cells.x,
            height: foot - cells.y,
            ..cells
        }
    }
}

/// The line of a grid of cells `cell` wide that is nearest to `at`, between `least` and `most`.
fn nearest(at: f64, cell: f64, least: u16, most: u16) -> u16 {
    if cell <= 0.0 {
        return least;
    }
    let line = (at / cell).round();
    line.clamp(f64::from(least), f64::from(most.max(least))) as u16
}

/// What the person does with a widget the others make way for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// It goes elsewhere: one it lands on keeps its size where there is room for it. Where there
    /// is none it gives up cells, or takes the place the moved one left when that is larger.
    Moved,
    /// It grows: one it runs into is pushed on, or gives up the cells it needs.
    Sized,
}

/// `places` once the widget at `at` has `to`, with those it is over out of its way and the rest
/// left alone. `None` when there is no room for all of them.
pub fn make_way(places: &[Cells], at: usize, to: Cells, change: Change) -> Option<Vec<Cells>> {
    if at >= places.len() || !to.can_be() {
        return None;
    }
    let mut places = places.to_vec();
    let left = (change == Change::Moved).then_some(places[at]);
    places[at] = to;
    let others = (0..places.len()).filter(|other| *other != at);
    let (stay, mut go): (Vec<usize>, Vec<usize>) =
        others.partition(|other| places[*other].apart(to));
    let mut taken: Vec<Cells> = stay.iter().map(|at| places[*at]).collect();
    taken.push(to);
    // The largest is the hardest to find room for.
    go.sort_by_key(|at| Reverse(places[*at].area()));
    for at in go {
        places[at] = room_for(places[at], &taken, left)?;
        taken.push(places[at]);
    }
    Some(places)
}

/// The cells nearest to what a widget that had `was` had, free of those `taken`. `left` is the
/// place of the one it makes way for, when that one moved.
fn room_for(was: Cells, taken: &[Cells], left: Option<Cells>) -> Option<Cells> {
    let whole = elsewhere(was, (was.width, was.height), taken);
    let less = trimmed(was, taken);
    if let Some((away, whole)) = whole {
        // A cell given up is felt more than a cell's push.
        let gives = less.filter(|(lost, _)| left.is_none() && 2 * away > 3 * lost);
        return Some(gives.map_or(whole, |(_, less)| less));
    }
    let left = left.filter(|cells| cells.apart_from(taken));
    let less = less.map(|(_, less)| less);
    let most = left
        .into_iter()
        .chain(less)
        .max_by_key(|cells| cells.area());
    most.or_else(|| smaller(was, taken))
}

/// The nearest free place of `size` to where `was` is, and how many cells away.
fn elsewhere(was: Cells, size: (u16, u16), taken: &[Cells]) -> Option<(u16, Cells)> {
    let (width, height) = size;
    let rows = 0..=DOWN.checked_sub(height)?;
    let columns = ACROSS.checked_sub(width)?;
    rows.flat_map(|y| (0..=columns).map(move |x| Cells::new(x, y, width, height)))
        .filter(|cells| cells.apart_from(taken))
        .map(|cells| (cells.x.abs_diff(was.x) + cells.y.abs_diff(was.y), cells))
        .min_by_key(|(away, _)| *away)
}

/// `was` with one side drawn in until it is free of those `taken`, losing as few cells as can
/// be, and how many lines that is.
fn trimmed(was: Cells, taken: &[Cells]) -> Option<(u16, Cells)> {
    let sides = |other: &Cells| {
        let from = |x: u16, y: u16, right: u16, foot: u16| {
            Cells::new(x, y, right.saturating_sub(x), foot.saturating_sub(y))
        };
        [
            from(other.right(), was.y, was.right(), was.foot()),
            from(was.x, other.foot(), was.right(), was.foot()),
            from(was.x, was.y, other.x, was.foot()),
            from(was.x, was.y, was.right(), other.y),
        ]
    };
    let over = taken.iter().filter(|other| !was.apart(**other));
    over.flat_map(sides)
        .filter(|cells| cells.can_be() && cells.apart_from(taken))
        .map(|cells| {
            (
                (was.width - cells.width) + (was.height - cells.height),
                cells,
            )
        })
        .min_by_key(|(lost, _)| *lost)
}

/// The largest of `was`'s shape that has a free place, down to the least a widget can be.
fn smaller(was: Cells, taken: &[Cells]) -> Option<Cells> {
    (0..10).rev().find_map(|tenths| {
        let of = |side: u16, least: u16| (side * tenths / 10).max(least);
        let size = (of(was.width, LEAST.0), of(was.height, LEAST.1));
        elsewhere(was, size, taken).map(|(_, cells)| cells)
    })
}

/// `places` with one more after them: in the first free place that holds a new pin, or a
/// smaller one; with none, in half of the largest widget's place.
pub fn with_one_more(places: &[Cells]) -> Vec<Cells> {
    let mut places = places.to_vec();
    let start = Cells::default();
    let free = |size| elsewhere(start, size, &places).map(|_| size);
    let (wide, tall) = NEW;
    let sizes = [(wide, tall), (12, tall), (wide, 10), (12, 10)];
    if let Some(size) = sizes.into_iter().find_map(free) {
        places.extend(first_free(size, &places));
        return places;
    }
    let largest = (0..places.len()).max_by_key(|at| (places[*at].area(), Reverse(*at)));
    let halves = largest.and_then(|at| Some((at, halved(places[at])?)));
    if let Some((at, (one, other))) = halves {
        places[at] = one;
        places.push(other);
        return places;
    }
    evenly(places.len() + 1)
}

/// The first free place of `size`, row by row.
fn first_free((width, height): (u16, u16), taken: &[Cells]) -> Option<Cells> {
    (0..=DOWN - height)
        .flat_map(|y| (0..=ACROSS - width).map(move |x| Cells::new(x, y, width, height)))
        .find(|cells| cells.apart_from(taken))
}

/// `cells` in two across their longer side, when each half can be a widget.
fn halved(cells: Cells) -> Option<(Cells, Cells)> {
    let half = |side: u16| (side / 2, side - side / 2);
    let halves = if cells.width >= cells.height {
        let (one, other) = half(cells.width);
        let right = Cells::new(cells.x + one, cells.y, other, cells.height);
        (
            Cells {
                width: one,
                ..cells
            },
            right,
        )
    } else {
        let (one, other) = half(cells.height);
        let under = Cells::new(cells.x, cells.y + one, cells.width, other);
        (
            Cells {
                height: one,
                ..cells
            },
            under,
        )
    };
    (halves.0.can_be() && halves.1.can_be()).then_some(halves)
}

/// Places for `count` widgets, up to the most there can be, that no one has arranged: up to
/// three side by side, and more in two rows that fill Home.
pub fn evenly(count: usize) -> Vec<Cells> {
    let row = |count: u16, y: u16, wide: u16| {
        (0..count).map(move |at| Cells::new(at * wide, y, wide, NEW.1))
    };
    let count = count.min(LIMIT) as u16;
    if count <= ACROSS / NEW.0 {
        return row(count, 0, NEW.0).collect();
    }
    let (over, under) = (count.div_ceil(2), count / 2);
    row(over, 0, ACROSS / over)
        .chain(row(under, NEW.1, ACROSS / under))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Home in the first window, beside the sidebar and over the message box.
    const ROOM: Rect = Rect {
        x: 240.0,
        y: 42.0,
        width: 1040.0,
        height: 640.0,
    };
    const GRID: Grid = Grid {
        room: ROOM,
        space: SPACE,
    };
    const HALVES: [Cells; 2] = [Cells::new(0, 0, 24, 32), Cells::new(24, 0, 24, 32)];

    #[test]
    fn the_grid_fills_home_with_the_space_the_person_chose() {
        for space in [0, 4, SPACE, MOST_SPACE] {
            let grid = Grid { room: ROOM, space };
            let whole = grid.tile(Cells::new(0, 0, ACROSS, DOWN));
            assert_eq!(whole, ROOM);
            let [left, right] = HALVES.map(|cells| grid.tile(cells));
            assert_eq!(right.x - left.max_x(), f64::from(space));
        }
    }

    #[test]
    fn the_least_widget_and_the_most_of_them_are_in_sight_in_a_small_window() {
        for room in [ROOM, Rect::new(520.0, 42.0, 504.0, 540.0)] {
            for space in [0, SPACE] {
                let least = Grid { room, space }.tile(Cells::new(0, 0, LEAST.0, LEAST.1));
                assert!(least.width >= 40.0 && least.height >= 50.0, "{least:?}");
            }
            // The most space gives way before the least widget is too small to be picked up.
            let grid = Grid {
                room,
                space: MOST_SPACE,
            };
            let least = grid.tile(Cells::new(0, 0, LEAST.0, LEAST.1));
            assert!(least.width >= 25.0 && least.height >= 35.0, "{least:?}");
            // A press for more says so by giving no more, and one for less gives less.
            let most = grid.space();
            assert_eq!(grid.spaces(), [most - SPACE_STEP, most]);
        }
        // A window too small for anything draws nothing outside itself.
        let tiny = Grid {
            room: Rect::new(0.0, 0.0, 10.0, 10.0),
            space: SPACE,
        };
        assert!(tiny.tile(HALVES[1]).max_x() <= 10.0);
        assert_eq!(tiny.moved(HALVES[0], (900.0, 900.0)).x, ACROSS / 2);
    }

    #[test]
    fn a_hand_gives_a_widget_the_nearest_cells() {
        let cells = Cells::new(10, 8, 12, 9);
        let tile = GRID.tile(cells);
        assert_eq!(GRID.moved(cells, (tile.x + 6.0, tile.y - 6.0)), cells);
        assert_eq!(GRID.sized(cells, (tile.max_x() - 6.0, tile.max_y())), cells);
        let step = GRID.tile(Cells { x: 11, ..cells });
        assert_eq!(GRID.moved(cells, (step.x, step.y)).x, 11);
        // Wherever the hand goes, all of it is on the grid, and never too small.
        for at in [(-900.0, -900.0), (9000.0, 9000.0), (-900.0, 9000.0)] {
            assert!(GRID.moved(cells, at).can_be() && GRID.sized(cells, at).can_be());
        }
        let least = GRID.sized(cells, (0.0, 0.0));
        assert_eq!((least.width, least.height), LEAST);
        let most = GRID.sized(cells, (9000.0, 9000.0));
        assert_eq!((most.right(), most.foot()), (ACROSS, DOWN));
    }

    #[test]
    fn a_widget_put_on_another_changes_places_with_it() {
        let now = make_way(&HALVES, 0, HALVES[1], Change::Moved).expect("room");
        assert_eq!(now, [HALVES[1], HALVES[0]]);
        // One in a free place moves nothing.
        let places = [Cells::new(0, 0, 10, 10), Cells::new(20, 0, 10, 10)];
        let to = Cells::new(0, 20, 10, 10);
        assert_eq!(
            make_way(&places, 0, to, Change::Moved),
            Some(vec![to, places[1]])
        );
    }

    /// A short wide one put over most of a larger one, which has no room of its size anywhere.
    #[test]
    fn one_that_must_be_smaller_has_the_larger_of_what_is_left_of_it_and_the_place_left() {
        let short = Cells::new(28, 0, 20, 9);
        let brief = Cells::new(0, 20, 28, 12);
        let places = [
            short,
            brief,
            Cells::new(0, 0, 28, 20),
            Cells::new(28, 9, 20, 23),
        ];
        let over = Cells::new(8, 21, 20, 9);
        let now = make_way(&places, 0, over, Change::Moved).expect("room");
        assert_eq!(now, [over, short, places[2], places[3]]);
        let beside = Cells::new(21, 20, 20, 9);
        let places = [short, brief, Cells::new(0, 0, 28, 20)];
        let now = make_way(&places, 0, beside, Change::Moved).expect("room");
        assert_eq!(now[1], Cells { width: 21, ..brief });
    }

    #[test]
    fn a_widget_that_grows_pushes_the_next_or_takes_from_it() {
        // Beside free room the next one keeps its size.
        let places = [Cells::new(0, 0, 16, 16), Cells::new(16, 0, 16, 16)];
        let to = Cells::new(0, 0, 20, 16);
        let now = make_way(&places, 0, to, Change::Sized).expect("room");
        assert_eq!(now[1], Cells::new(20, 0, 16, 16));
        // Against Home's edge it gives up what is needed, down to the least there can be.
        let to = Cells::new(0, 0, 30, 32);
        let now = make_way(&HALVES, 0, to, Change::Sized).expect("room");
        assert_eq!(now[1], Cells::new(30, 0, 18, 32));
        let whole = Cells::new(0, 0, ACROSS, DOWN);
        assert_eq!(make_way(&HALVES, 0, whole, Change::Sized), None);
        assert_eq!(make_way(&HALVES, 2, whole, Change::Sized), None);
        let off = Cells::new(40, 0, 16, 16);
        assert_eq!(make_way(&HALVES, 0, off, Change::Moved), None);
    }

    /// Whatever is moved or sized to wherever, what comes of it stands apart, the moved one has
    /// what it was given, and one that was not in its way is where it was.
    #[test]
    fn nothing_ever_overlaps_or_leaves_home() {
        let shapes = |n: u16| Cells::new(n * 7 % 42, n * 5 % 27, 6 + n % 40, 5 + n * 3 % 26);
        for count in 1..=LIMIT {
            let places = evenly(count);
            assert!(stand_apart(&places) && places.len() == count);
            let each = (0..count).flat_map(|at| (0..60).map(move |n| (at, shapes(n))));
            for (at, to) in each {
                stands(&places, at, to, Change::Moved);
                stands(&places, at, to, Change::Sized);
            }
        }
    }

    fn stands(places: &[Cells], at: usize, to: Cells, change: Change) {
        let Some(now) = make_way(places, at, to, change) else {
            return;
        };
        assert!(stand_apart(&now), "{places:?} {at} {to:?} {now:?}");
        assert_eq!(now[at], to);
        let mut others = (0..places.len()).filter(|other| *other != at);
        assert!(others.all(|other| !places[other].apart(to) || now[other] == places[other]));
    }

    #[test]
    fn each_new_pin_finds_room_and_leaves_the_others_where_it_can() {
        let mut places = Vec::new();
        for count in 1..=LIMIT {
            let more = with_one_more(&places);
            assert_eq!(more.len(), count);
            assert!(stand_apart(&more), "{more:?}");
            if count <= 6 {
                assert_eq!(more[..count - 1], places[..]);
            }
            places = more;
        }
        // With one over all of Home, that one gives it half.
        let whole = Cells::new(0, 0, ACROSS, DOWN);
        assert_eq!(with_one_more(&[whole]), HALVES);
    }

    #[test]
    fn four_that_no_one_arranged_fill_home() {
        let tiles: Vec<Rect> = evenly(4).into_iter().map(|at| GRID.tile(at)).collect();
        assert_eq!((tiles[0].x, tiles[0].y), (ROOM.x, ROOM.y));
        assert_eq!(
            (tiles[3].max_x(), tiles[3].max_y()),
            (ROOM.max_x(), ROOM.max_y())
        );
        assert_eq!(tiles[2].y - tiles[0].max_y(), f64::from(SPACE));
    }
}
