//! A page merged with a change someone else made to its file while it was open: an agent's
//! edit while the person types, a phone's save, another program's. It is a three-way merge
//! of blocks, as `diff3` merges lines: `base` is what the page last read or wrote, `ours` the
//! page as the person has changed it since, and `theirs` the file as it reads now.
//!
//! Each of their changes is kept, and so is each of the person's. Where both changed the same
//! blocks differently, their blocks come first and the person's changed blocks after them, so
//! nothing either wrote is lost; the person sees both and keeps what they want. Blocks are
//! the same when their kind and words are (`Block::kind`), whatever their ids, which are made
//! afresh at each read.

use crate::page::{Block, Page};
use std::ops::Range;

/// The most blocks one side may differ from the base by before its whole changed middle
/// counts as one change. Finding the fewest changes costs the square of how many there are;
/// a coarser change only makes a clash more likely, and a clash keeps both sides.
const MOST_CHANGED_BLOCKS: usize = 2_000;

/// The merged page, and where each of the person's blocks went in it.
pub struct Merged {
    /// Their file's page, with every change of the person's put in.
    pub page: Page,
    /// For each block of `ours`, its place in `page`; `None` for one the person had not
    /// changed that their side changed or removed.
    pub moved: Vec<Option<usize>>,
}

/// `ours` and `theirs` merged from `base` (see the module's words). The merged page keeps
/// `theirs`' file around its blocks, so what neither side changed is written back as their
/// file has it, and the title the person changed, else theirs.
pub fn merge(base: &Page, ours: &Page, theirs: Page) -> Merged {
    let mine = changes(&base.blocks, &ours.blocks);
    let others = changes(&base.blocks, &theirs.blocks);
    let mut walk = Walk {
        ours: &ours.blocks,
        theirs: &theirs.blocks,
        blocks: Vec::with_capacity(theirs.blocks.len()),
        moved: vec![None; ours.blocks.len()],
        at: Cursor::default(),
    };
    for group in groups(&mine, &others) {
        walk.keep_alike(group.base.start);
        walk.take(&group);
    }
    walk.keep_alike(base.blocks.len());
    let title = if ours.title == base.title {
        theirs.title.clone()
    } else {
        ours.title.clone()
    };
    let (blocks, moved) = (walk.blocks, walk.moved);
    let mut page = theirs;
    page.title = title;
    page.blocks = blocks;
    page.derive();
    Merged { page, moved }
}

/// A run of `base` blocks one side replaced: `base[base]` became `side[side]`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Change {
    base: Range<usize>,
    side: Range<usize>,
}

/// Which side a change is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Ours,
    Theirs,
}

/// Changes of either side that touch the same base blocks, which are settled together.
struct Group {
    base: Range<usize>,
    changes: Vec<(Side, Change)>,
}

impl Group {
    /// How far a side's blocks run past the group's base blocks: what its changes added.
    fn grown(&self, side: Side) -> isize {
        self.of(side)
            .map(|change| change.side.len() as isize - change.base.len() as isize)
            .sum()
    }

    fn of(&self, side: Side) -> impl Iterator<Item = &Change> {
        self.changes
            .iter()
            .filter(move |(from, _)| *from == side)
            .map(|(_, change)| change)
    }
}

/// Where the walk stands in each of the three pages.
#[derive(Clone, Copy, Debug, Default)]
struct Cursor {
    base: usize,
    ours: usize,
    theirs: usize,
}

/// The merged blocks as they are put together, from the start of the pages to the end.
struct Walk<'a> {
    ours: &'a [Block],
    theirs: &'a [Block],
    blocks: Vec<Block>,
    moved: Vec<Option<usize>>,
    at: Cursor,
}

impl Walk<'_> {
    /// Keeps the blocks neither side changed, up to base block `until`, as their file has them.
    fn keep_alike(&mut self, until: usize) {
        let count = until.saturating_sub(self.at.base);
        for step in 0..count {
            self.moved[self.at.ours + step] = Some(self.blocks.len());
            self.blocks.push(self.theirs[self.at.theirs + step].clone());
        }
        self.at.base += count;
        self.at.ours += count;
        self.at.theirs += count;
    }

    /// Settles `group`: one side's change alone is taken; the same change on both is taken once;
    /// different changes keep their blocks, then the person's changed ones.
    fn take(&mut self, group: &Group) {
        let span = |from: usize, side: Side| {
            let length = group.base.len() as isize + group.grown(side);
            from..from + length.max(0) as usize
        };
        let ours = span(self.at.ours, Side::Ours);
        let theirs = span(self.at.theirs, Side::Theirs);
        let mine = group.of(Side::Ours).next().is_some();
        let others = group.of(Side::Theirs).next().is_some();
        match (mine, others) {
            (true, false) => self.put_ours(ours.clone()),
            (false, true) => self.put_theirs(theirs.clone(), None),
            (true, true) if same_blocks(&self.ours[ours.clone()], &self.theirs[theirs.clone()]) => {
                self.put_theirs(theirs.clone(), Some(ours.clone()));
            }
            (true, true) => {
                self.put_theirs(theirs.clone(), None);
                for change in group.of(Side::Ours) {
                    self.put_ours(change.side.clone());
                }
            }
            // A group holds at least one change.
            (false, false) => {}
        }
        self.at = Cursor {
            base: group.base.end,
            ours: ours.end,
            theirs: theirs.end,
        };
    }

    /// Puts their blocks `blocks` next. Where they are the person's `alike` too, those land on
    /// them; any other block of the person's they replace is gone.
    fn put_theirs(&mut self, blocks: Range<usize>, alike: Option<Range<usize>>) {
        let start = self.blocks.len();
        self.blocks.extend_from_slice(&self.theirs[blocks]);
        for (step, block) in alike.into_iter().flatten().enumerate() {
            self.moved[block] = Some(start + step);
        }
    }

    /// Puts the person's blocks `blocks` next, each where it lands.
    fn put_ours(&mut self, blocks: Range<usize>) {
        for block in blocks {
            self.moved[block] = Some(self.blocks.len());
            self.blocks.push(self.ours[block].clone());
        }
    }
}

/// Whether two runs hold the same blocks, by kind and words.
fn same_blocks(one: &[Block], other: &[Block]) -> bool {
    one.len() == other.len() && one.iter().zip(other).all(|(a, b)| a.kind == b.kind)
}

/// Both sides' changes put in groups, in base order: changes that cover any of the same base
/// blocks, or that insert at the same place, are one group. A change ending where another
/// starts is not: an edit to one block and an edit to the next both stand.
fn groups(mine: &[Change], others: &[Change]) -> Vec<Group> {
    let mut all: Vec<(Side, Change)> = mine
        .iter()
        .map(|change| (Side::Ours, change.clone()))
        .chain(others.iter().map(|change| (Side::Theirs, change.clone())))
        .collect();
    // Insertions before a change that starts at the same place.
    all.sort_by_key(|(_, change)| (change.base.start, change.base.end));
    let mut grouped: Vec<Group> = Vec::new();
    for (side, change) in all {
        match grouped.last_mut() {
            Some(group) if joins(&group.base, &change.base) => {
                group.base.end = group.base.end.max(change.base.end);
                group.changes.push((side, change));
            }
            Some(_) | None => grouped.push(Group {
                base: change.base.clone(),
                changes: vec![(side, change)],
            }),
        }
    }
    grouped
}

/// Whether a change of base blocks `next`, starting at or after `group`'s start, belongs to
/// it: it starts inside it, or both insert at the same place.
fn joins(group: &Range<usize>, next: &Range<usize>) -> bool {
    next.start < group.end || (group.is_empty() && next.is_empty() && next.start == group.start)
}

/// Where `side` differs from `base`, block by block, in base order.
fn changes(base: &[Block], side: &[Block]) -> Vec<Change> {
    let alike = |a: &Block, b: &Block| a.kind == b.kind;
    let start = base
        .iter()
        .zip(side)
        .take_while(|(a, b)| alike(a, b))
        .count();
    let end = base[start..]
        .iter()
        .rev()
        .zip(side[start..].iter().rev())
        .take_while(|(a, b)| alike(a, b))
        .count();
    let (old, new) = (
        &base[start..base.len() - end],
        &side[start..side.len() - end],
    );
    let kept = kept_pairs(old, new).unwrap_or_default();
    let mut changes = Vec::new();
    let (mut from_old, mut from_new) = (0, 0);
    for (at_old, at_new) in kept.into_iter().chain([(old.len(), new.len())]) {
        if at_old > from_old || at_new > from_new {
            changes.push(Change {
                base: start + from_old..start + at_old,
                side: start + from_new..start + at_new,
            });
        }
        (from_old, from_new) = (at_old + 1, at_new + 1);
    }
    changes
}

/// The blocks `old` and `new` keep in common, as pairs of places in order: the longest such
/// run, by Myers' algorithm. `None` when more than `MOST_CHANGED_BLOCKS` changed.
fn kept_pairs(old: &[Block], new: &[Block]) -> Option<Vec<(usize, usize)>> {
    let (n, m) = (old.len() as isize, new.len() as isize);
    let mut search = Search::new((n + m).min(MOST_CHANGED_BLOCKS as isize));
    for changed in 0..=search.most {
        search.trail.push(search.band(changed));
        for diagonal in (-changed..=changed).step_by(2) {
            let x = search.reach(diagonal, changed, old, new);
            if x >= n && x - diagonal >= m {
                return Some(way_back(&search.trail, n, m));
            }
        }
    }
    None
}

/// Myers' search as it goes: the furthest point reached on each diagonal, and before each
/// count of changes the band of them it can reach from, for the way back.
struct Search {
    most: isize,
    furthest: Vec<isize>,
    trail: Vec<Vec<isize>>,
}

impl Search {
    fn new(most: isize) -> Self {
        Self {
            most,
            furthest: vec![0; 2 * most as usize + 3],
            trail: Vec::new(),
        }
    }

    fn index(&self, diagonal: isize) -> usize {
        (diagonal + self.most + 1) as usize
    }

    /// The furthest points of the diagonals `changed` changes reach from.
    fn band(&self, changed: isize) -> Vec<isize> {
        self.furthest[self.index(-changed - 1)..=self.index(changed + 1)].to_vec()
    }

    /// Goes as far along `diagonal` as `changed` changes and then blocks alike take it, and
    /// returns how far into `old` that is.
    fn reach(&mut self, diagonal: isize, changed: isize, old: &[Block], new: &[Block]) -> isize {
        let at = |diagonal: isize| self.furthest[self.index(diagonal)];
        let index = |diagonal: isize| self.index(diagonal);
        let mut x = if comes_down(&self.furthest, index, diagonal, changed) {
            at(diagonal + 1)
        } else {
            at(diagonal - 1) + 1
        };
        let mut y = x - diagonal;
        while (x as usize) < old.len()
            && (y as usize) < new.len()
            && old[x as usize].kind == new[y as usize].kind
        {
            x += 1;
            y += 1;
        }
        let slot = self.index(diagonal);
        self.furthest[slot] = x;
        x
    }
}

/// Whether the furthest point on `diagonal` after `changed` changes is reached by taking a
/// block of the new side (down) rather than leaving one of the old (across).
fn comes_down(
    furthest: &[isize],
    index: impl Fn(isize) -> usize,
    diagonal: isize,
    changed: isize,
) -> bool {
    diagonal == -changed
        || (diagonal != changed && furthest[index(diagonal - 1)] < furthest[index(diagonal + 1)])
}

/// The pairs kept on the way back from the end (`n`, `m`) to the start through `trail`.
fn way_back(trail: &[Vec<isize>], n: isize, m: isize) -> Vec<(usize, usize)> {
    let (mut x, mut y) = (n, m);
    let mut kept = Vec::new();
    for changed in (0..trail.len() as isize).rev() {
        // The round's band starts at diagonal -changed - 1.
        let band = |diagonal: isize| (diagonal + changed + 1) as usize;
        let before = &trail[changed as usize];
        let diagonal = x - y;
        let from = if comes_down(before, band, diagonal, changed) {
            diagonal + 1
        } else {
            diagonal - 1
        };
        let from_x = if changed == 0 { 0 } else { before[band(from)] };
        let from_y = from_x - from;
        while x > from_x && y > from_y {
            x -= 1;
            y -= 1;
            kept.push((x as usize, y as usize));
        }
        (x, y) = (from_x, from_y);
    }
    kept.reverse();
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::BlockKind;

    /// A page of paragraphs, one a word.
    fn page(words: &[&str]) -> Page {
        let mut made = 0;
        let mut page = Page::from_file("Notes", "# Notes\n", "en", &mut || {
            made += 1;
            format!("b{made}")
        });
        page.blocks = words
            .iter()
            .enumerate()
            .map(|(at, word)| Block {
                id: format!("{word}{at}"),
                kind: BlockKind::Paragraph {
                    text: (*word).to_owned(),
                },
            })
            .collect();
        page.derive();
        page
    }

    fn words(page: &Page) -> Vec<String> {
        (0..page.blocks.len())
            .map(|at| page.text(at).unwrap_or_default().to_owned())
            .collect()
    }

    fn merged(base: &[&str], ours: &[&str], theirs: &[&str]) -> (Vec<String>, Vec<Option<usize>>) {
        let merged = merge(&page(base), &page(ours), page(theirs));
        (words(&merged.page), merged.moved)
    }

    #[test]
    fn a_block_typed_in_and_their_change_elsewhere_both_stand() {
        let (words, moved) = merged(
            &["a", "b", "c", "d"],
            &["a", "B typed", "c", "d"],
            &["a", "b", "c", "agent", "d"],
        );
        assert_eq!(words, ["a", "B typed", "c", "agent", "d"]);
        assert_eq!(moved, [Some(0), Some(1), Some(2), Some(4)]);
    }

    #[test]
    fn edits_to_next_blocks_are_no_clash() {
        let (words, _) = merged(&["a", "b", "c"], &["a", "B", "c"], &["a", "b", "C"]);
        assert_eq!(words, ["a", "B", "C"]);
        // A block added by each side at the same place keeps both, theirs first.
        let (words, moved) = merged(&["a", "b"], &["a", "mine", "b"], &["a", "theirs", "b"]);
        assert_eq!(words, ["a", "theirs", "mine", "b"]);
        assert_eq!(moved, [Some(0), Some(2), Some(3)]);
    }

    #[test]
    fn one_block_changed_by_both_keeps_both_theirs_first() {
        let (words, moved) = merged(
            &["a", "b", "c"],
            &["a", "b by the person", "c"],
            &["a", "b by the agent", "c"],
        );
        assert_eq!(words, ["a", "b by the agent", "b by the person", "c"]);
        assert_eq!(moved, [Some(0), Some(2), Some(3)]);
        // The same change on both is kept once.
        let (words, moved) = merged(&["a", "b"], &["a", "B"], &["a", "B"]);
        assert_eq!(words, ["a", "B"]);
        assert_eq!(moved, [Some(0), Some(1)]);
    }

    #[test]
    fn a_block_they_removed_goes_unless_the_person_changed_it() {
        let (words, moved) = merged(&["a", "b", "c"], &["a", "b", "c"], &["a", "c"]);
        assert_eq!(words, ["a", "c"]);
        assert_eq!(moved, [Some(0), None, Some(1)]);
        let (words, moved) = merged(&["a", "b", "c"], &["a", "B", "c"], &["a", "c"]);
        assert_eq!(words, ["a", "B", "c"], "what the person typed is kept");
        assert_eq!(moved, [Some(0), Some(1), Some(2)]);
    }

    #[test]
    fn their_whole_rewrite_keeps_the_persons_changed_block() {
        let (words, moved) = merged(&["a", "b", "c"], &["a", "b", "c", "typed"], &["x", "y"]);
        assert_eq!(words, ["x", "y", "typed"]);
        assert_eq!(moved, [None, None, None, Some(2)]);
    }

    #[test]
    fn unchanged_blocks_are_their_files_and_the_title_the_persons_if_changed() {
        let base = page(&["a", "b"]);
        let mut ours = page(&["a", "b"]);
        ours.title = "Renamed".into();
        let mut theirs = page(&["a", "b", "c"]);
        theirs.blocks[0].id = "theirs".into();
        theirs.title = "Theirs".into();
        let merged = merge(&base, &ours, theirs);
        assert_eq!(
            merged.page.blocks[0].id, "theirs",
            "kept as their file has it"
        );
        assert_eq!(merged.page.title, "Renamed");
    }

    #[test]
    fn many_blocks_merge_as_a_diff_would() {
        // A long page where the person changed one block and an agent five others.
        let base: Vec<String> = (0..400).map(|at| format!("line {at}")).collect();
        let base: Vec<&str> = base.iter().map(String::as_str).collect();
        let mut ours = base.clone();
        ours[200] = "typed";
        let mut theirs = base.clone();
        for at in [3, 90, 199, 201, 390] {
            theirs[at] = "agent";
        }
        let (words, moved) = merged(&base, &ours, &theirs);
        let mut expected = theirs.clone();
        expected[200] = "typed";
        assert_eq!(words, expected);
        assert_eq!(moved[200], Some(200));
        assert_eq!(moved[3], None, "their change to a block the person left");
    }

    #[test]
    fn the_fewest_changes_are_found_between_two_runs() {
        let blocks = |words: &[&str]| page(words).blocks;
        let (old, new) = (
            blocks(&["a", "b", "c", "a", "b", "b", "a"]),
            blocks(&["c", "b", "a", "b", "a", "c"]),
        );
        let kept = kept_pairs(&old, &new).expect("few changes");
        // Myers' own example: four of the seven kept.
        assert_eq!(kept.len(), 4);
        assert!(kept
            .windows(2)
            .all(|pair| pair[0].0 < pair[1].0 && pair[0].1 < pair[1].1));
        assert!(kept.iter().all(|&(x, y)| old[x].kind == new[y].kind));
        assert_eq!(kept_pairs(&old, &old).expect("none").len(), old.len());
        assert!(kept_pairs(&[], &new).expect("all new").is_empty());
    }
}
