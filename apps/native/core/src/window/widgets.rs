//! Home's widgets: live pages the person puts where they like, at any size, on one fine grid
//! that fills Home over the message box. The grid is as many cells in every window, so what is
//! arranged in one keeps its shape in another and all of it is always in sight: the cells grow
//! and shrink with the window. Nothing overlaps: the others make way for the one that is moved
//! or sized (`make_way`). There are pages of it side by side, as on a phone, each with a grid of
//! its own: two widgets on different pages are never in each other's way.

mod background;
pub use background::Background;

use crate::geometry::Rect;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;

/// The most there can be on a page. With this many each still has room for one plain thing in
/// the smallest window.
pub const LIMIT: usize = 8;
/// The most pages there can be: each widget is a live page that runs while it is out of sight.
pub const PAGES: u16 = 5;
/// The grid's cells across and down. In the first window one is some 20 points a side: fine
/// enough to give a widget any shape, and coarse enough that two put side by side line up.
/// Both halve, and the first splits in three, as a person would divide Home.
pub const ACROSS: u16 = 48;
pub const DOWN: u16 = 32;
/// The fewest cells across and down a widget has.
pub const LEAST: (u16, u16) = (6, 5);
/// What a new pin takes where there is room: a third of Home by a half.
const NEW: (u16, u16) = (16, 16);
/// The points between two widgets and round all of them, as the person has it, and never more than
/// the most: at first what is between the window's panes in a theme that says nothing of it
/// (`skin::glass`).
pub const SPACE: u16 = 8;
pub const MOST_SPACE: u16 = 48;
/// What one press on the spacing's buttons changes it by.
pub const SPACE_STEP: u16 = 4;

/// The cells a widget has: its page, the first being 0, its top left cell there, and how many
/// across and down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cells {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    #[serde(default)]
    pub page: u16,
}

impl Cells {
    /// Those on the first page.
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
            page: 0,
        }
    }

    pub const fn on(self, page: u16) -> Self {
        Self { page, ..self }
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
            && self.page < PAGES
    }

    pub fn apart(self, other: Self) -> bool {
        self.page != other.page
            || self.right() <= other.x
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

/// Whether every one of `places` can be, no two overlap and no page has too many.
pub fn stand_apart(places: &[Cells]) -> bool {
    let mut each = places.iter().enumerate();
    each.all(|(at, cells)| cells.can_be() && cells.apart_from(&places[..at]))
        && places
            .iter()
            .all(|cells| count_on(places, cells.page) <= LIMIT)
}

fn count_on(places: &[Cells], page: u16) -> usize {
    places.iter().filter(|cells| cells.page == page).count()
}

/// How many pages `places` are on.
pub fn pages(places: &[Cells]) -> u16 {
    places.iter().map(|cells| cells.page + 1).max().unwrap_or(0)
}

/// `places` with no page left empty between two others, and where `page` is then: the same page,
/// or, when it is gone, the one that has its place.
pub fn close_up(places: &[Cells], page: u16) -> (Vec<Cells>, u16) {
    let before = |page: u16| (0..page).filter(|page| count_on(places, *page) > 0).count() as u16;
    let closed = places.iter().map(|cells| cells.on(before(cells.page)));
    (closed.collect(), before(page))
}

/// The grid as it is laid in a window: the room there is, from one thing beside Home to the other,
/// and the points the person wants between two widgets, which are between them and the room's edge
/// too.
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
    /// side of a widget, and the other half is between the grid and the room's edge.
    fn laid(self) -> (f64, f64, f64, f64) {
        let space = f64::from(self.space());
        let across = (self.room.width - space).max(0.0) / f64::from(ACROSS);
        let down = (self.room.height - space).max(0.0) / f64::from(DOWN);
        let half = space / 2.0;
        (self.room.x + half, self.room.y + half, across, down)
    }

    /// How far it is from one page to the next, whose widgets are as far apart as two on one page.
    pub fn stride(self) -> f64 {
        (self.room.width - f64::from(self.space())).max(1.0)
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
    let comes = to.page != places[at].page;
    if comes && count_on(places, to.page) >= LIMIT {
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
    // To another page it goes only when nothing else is left: there it would be out of sight.
    let (here, away): (Vec<_>, Vec<_>) = left.into_iter().partition(|left| left.page == was.page);
    let most = here
        .into_iter()
        .chain(less)
        .max_by_key(|cells| cells.area());
    most.or_else(|| smaller(was, taken))
        .or_else(|| away.first().copied())
}

/// The nearest free place of `size` to where `was` is, on its page, and how many cells away.
fn elsewhere(was: Cells, size: (u16, u16), taken: &[Cells]) -> Option<(u16, Cells)> {
    let (width, height) = size;
    let rows = 0..=DOWN.checked_sub(height)?;
    let columns = ACROSS.checked_sub(width)?;
    rows.flat_map(|y| (0..=columns).map(move |x| Cells::new(x, y, width, height).on(was.page)))
        .filter(|cells| cells.apart_from(taken))
        .map(|cells| (cells.x.abs_diff(was.x) + cells.y.abs_diff(was.y), cells))
        .min_by_key(|(away, _)| *away)
}

/// `was` with one side drawn in until it is free of those `taken`, losing as few cells as can
/// be, and how many lines that is.
fn trimmed(was: Cells, taken: &[Cells]) -> Option<(u16, Cells)> {
    let sides = |other: &Cells| {
        let from = |x: u16, y: u16, right: u16, foot: u16| {
            Cells::new(x, y, right.saturating_sub(x), foot.saturating_sub(y)).on(was.page)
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
/// smaller one, on `page`, else on the pages after it, a new one the last, else on those before.
/// With no such place on any it has half of the largest widget's that can be halved. `None` when
/// every page is full.
pub fn with_one_more(places: &[Cells], page: u16) -> Option<Vec<Cells>> {
    let open = |page: &u16| count_on(places, *page) < LIMIT;
    let last = pages(places).min(PAGES - 1);
    let page = page.min(last);
    let order: Vec<u16> = (page..=last).chain(0..page).filter(open).collect();
    let (wide, tall) = NEW;
    let sizes = [(wide, tall), (12, tall), (wide, 10), (12, 10)];
    let mut free = order
        .iter()
        .flat_map(|page| sizes.map(|size| (size, *page)));
    let mut more = places.to_vec();
    if let Some(cells) = free.find_map(|(size, page)| first_free(size, page, places)) {
        more.push(cells);
        return Some(more);
    }
    let of_open = (0..places.len()).filter(|at| order.contains(&places[*at].page));
    let halves = of_open.filter_map(|at| Some((at, halved(places[at])?)));
    let (at, (one, other)) = halves.max_by_key(|(at, _)| (places[*at].area(), Reverse(*at)))?;
    more[at] = one;
    more.push(other);
    Some(more)
}

/// The first free place of `size` on `page`, row by row.
fn first_free((width, height): (u16, u16), page: u16, taken: &[Cells]) -> Option<Cells> {
    (0..=DOWN - height)
        .flat_map(|y| (0..=ACROSS - width).map(move |x| Cells::new(x, y, width, height).on(page)))
        .find(|cells| cells.apart_from(taken))
}

/// `cells` in two across their longer side, when each half can be a widget.
fn halved(cells: Cells) -> Option<(Cells, Cells)> {
    let half = |side: u16| (side / 2, side - side / 2);
    let halves = if cells.width >= cells.height {
        let (one, other) = half(cells.width);
        let right = Cells {
            x: cells.x + one,
            width: other,
            ..cells
        };
        (
            Cells {
                width: one,
                ..cells
            },
            right,
        )
    } else {
        let (one, other) = half(cells.height);
        let under = Cells {
            y: cells.y + one,
            height: other,
            ..cells
        };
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

/// Places on one page for `count` widgets, up to the most it can have, that no one has arranged:
/// up to three side by side, and more in two rows that fill Home.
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
    fn the_space_the_person_chose_is_between_widgets_round_them_and_between_pages() {
        for space in [0, 4, SPACE, MOST_SPACE] {
            let grid = Grid { room: ROOM, space };
            let [left, right] = HALVES.map(|cells| grid.tile(cells));
            let round = [
                right.x - left.max_x(),
                left.x - ROOM.x,
                left.y - ROOM.y,
                ROOM.max_x() - right.max_x(),
                ROOM.max_y() - left.max_y(),
                left.x + grid.stride() - right.max_x(),
            ];
            assert_eq!(round, [f64::from(space); 6]);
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
            let more = with_one_more(&places, 0).expect("room");
            assert_eq!(more.len(), count);
            assert!(stand_apart(&more), "{more:?}");
            if count <= 6 {
                assert_eq!(more[..count - 1], places[..]);
            }
            places = more;
        }
        // With one over all of a page, it is on the next, and the page in sight comes first.
        let whole = Cells::new(0, 0, ACROSS, DOWN);
        let new = Cells::new(0, 0, NEW.0, NEW.1);
        assert_eq!(with_one_more(&[whole], 0), Some(vec![whole, new.on(1)]));
        let two = [new, whole.on(1)];
        let more = with_one_more(&two, 1).expect("room");
        assert_eq!(more[2], new.on(2));
        // With no page left to begin, the largest gives it half.
        let all: Vec<Cells> = (0..PAGES).map(|page| whole.on(page)).collect();
        let more = with_one_more(&all, 0).expect("room");
        assert_eq!((more[0], more[usize::from(PAGES)]), (HALVES[0], HALVES[1]));
        assert!(stand_apart(&more));
        let full: Vec<Cells> = (0..PAGES)
            .flat_map(|page| evenly(LIMIT).into_iter().map(move |cells| cells.on(page)))
            .collect();
        assert!(stand_apart(&full));
        assert_eq!(with_one_more(&full, 2), None);
    }

    #[test]
    fn a_page_is_a_grid_of_its_own_and_none_is_left_empty() {
        let [left, right] = HALVES;
        assert!(stand_apart(&[left, left.on(1)]));
        assert!(!left.on(PAGES).can_be());
        // One that comes from another page is made way for, and none goes back there unasked.
        let small = Cells::new(0, 0, 10, 10);
        let now = make_way(&[small, left.on(1)], 0, small.on(1), Change::Moved).expect("room");
        assert_eq!(now[0], small.on(1));
        assert!(stand_apart(&now) && now[1].page == 1);
        // Over one that fills its page, they change pages.
        let whole = Cells::new(0, 0, ACROSS, DOWN);
        let now = make_way(&[whole, whole.on(1)], 0, whole.on(1), Change::Moved);
        assert_eq!(now, Some(vec![whole.on(1), whole]));
        // A page with the most there can be takes no more.
        let mut full = evenly(LIMIT);
        full.push(left.on(1));
        assert_eq!(make_way(&full, LIMIT, left, Change::Moved), None);
        // The empty page closes up, and who looks at one stays with it.
        let gap = [left, right.on(2)];
        assert_eq!(pages(&gap), 3);
        assert_eq!(close_up(&gap, 2), (vec![left, right.on(1)], 1));
        assert_eq!(close_up(&gap, 1).1, 1);
        assert_eq!(close_up(&[], 3), (vec![], 0));
    }

    #[test]
    fn four_that_no_one_arranged_fill_home() {
        let tiles: Vec<Rect> = evenly(4).into_iter().map(|at| GRID.tile(at)).collect();
        let space = f64::from(SPACE);
        assert_eq!((tiles[0].x, tiles[0].y), (ROOM.x + space, ROOM.y + space));
        assert_eq!(
            (tiles[3].max_x(), tiles[3].max_y()),
            (ROOM.max_x() - space, ROOM.max_y() - space)
        );
        assert_eq!(tiles[2].y - tiles[0].max_y(), f64::from(SPACE));
    }
}
