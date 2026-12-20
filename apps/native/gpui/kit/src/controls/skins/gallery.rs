//! The gallery keeps indices into the settings page, including when a collection spans
//! more than one page. A secondary click and a primary click always name the same skin.

use super::{GAP, SkinTile, frame};
use gpui::{Bounds, Pixels};
use std::ops::Range;

pub(super) const PER_PAGE: usize = 8;
pub(super) const MAX_WIDTH: f32 = 692.0;
pub(super) const CAPTION: f32 = 24.0;
const TAB: f32 = 30.0;
const FOOT: f32 = 30.0;
const TAB_GAP: f32 = 4.0;

#[derive(Clone)]
pub(super) struct Group {
    pub label: &'static str,
    pub tiles: Range<usize>,
}

impl Group {
    pub fn pages(&self) -> usize {
        self.tiles.len().div_ceil(PER_PAGE)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Tab(usize),
    Skin(usize),
    Current,
    Add,
    Previous,
    Next,
}

#[derive(Clone, Default)]
pub(super) struct Gallery {
    pub groups: Vec<Group>,
    pub group: usize,
    pub page: usize,
}

impl Gallery {
    pub fn of(tiles: &[SkinTile]) -> Self {
        let mut gallery = Self::default();
        let mut start = 0;
        for group in tiles.chunk_by(|a, b| a.collection == b.collection) {
            let end = start + group.len();
            gallery.groups.push(Group {
                label: group[0].collection,
                tiles: start..end,
            });
            start = end;
        }
        gallery
    }

    pub fn visible(&self) -> Range<usize> {
        let Some(group) = self.groups.get(self.group) else {
            return 0..0;
        };
        let start = group.tiles.start + self.page * PER_PAGE;
        start..(start + PER_PAGE).min(group.tiles.end)
    }

    pub fn pages(&self) -> usize {
        self.groups.get(self.group).map_or(0, Group::pages)
    }

    pub fn reveal(&mut self, index: usize) {
        if let Some(group) = self.groups.iter().position(|g| g.tiles.contains(&index)) {
            self.group = group;
            self.page = (index - self.groups[group].tiles.start) / PER_PAGE;
        }
    }

    pub fn browse(&mut self, target: Target, selected: Option<usize>) {
        match target {
            Target::Tab(index) if index < self.groups.len() => {
                self.group = index;
                self.page = 0;
                // Come back to the current skin even if it is on a later page.
                if let Some(index) = selected.filter(|i| self.groups[index].tiles.contains(i)) {
                    self.reveal(index);
                }
            }
            Target::Current => {
                if let Some(index) = selected {
                    self.reveal(index);
                }
            }
            Target::Previous => self.page = self.page.saturating_sub(1),
            Target::Next if self.page + 1 < self.pages() => self.page += 1,
            _ => {}
        }
    }
}

/// Geometry shared by painting and hit testing. Wrap the tabs and change column count as a
/// split gets narrow. Keep the picture aspect and the caption size on every width.
#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub width: f32,
    pub height: f32,
    pub preview_width: f32,
    pub preview_height: f32,
    tab_cols: usize,
    tile_cols: usize,
    top: f32,
    footer: f32,
    pager: bool,
}

impl Grid {
    pub fn new(room: f32, groups: usize, count: usize, pager: bool) -> Self {
        let width = room.clamp(156.0, MAX_WIDTH);
        let cols = ((width + GAP) / 136.0).floor().clamp(1., 4.) as usize;
        let preview_width = ((width - (cols - 1) as f32 * GAP) / cols as f32).floor();
        let preview_height = (preview_width * 0.625).round();
        let per_row = (width / 76.).floor().max(1.) as usize;
        let rows = groups.div_ceil(per_row).max(1);
        let tab_cols = groups.div_ceil(rows).max(1);
        let top = (TAB + TAB_GAP) * rows as f32 + GAP;
        // Leave empty slots below a short last page so the arrows stay under the pointer.
        let slots = if pager { PER_PAGE } else { count };
        let footer = top + slots.div_ceil(cols) as f32 * (preview_height + CAPTION + GAP);
        let height = footer
            + FOOT
            + if width < 410. && pager {
                FOOT + TAB_GAP
            } else {
                0.
            };
        Self {
            width,
            height,
            preview_width,
            preview_height,
            tab_cols,
            tile_cols: cols,
            top,
            footer,
            pager,
        }
    }

    pub fn tab(&self, at: (f32, f32), index: usize) -> Bounds<Pixels> {
        let (x, y) = at;
        let stride = (self.width + TAB_GAP) / self.tab_cols as f32;
        frame(
            x + (stride * (index % self.tab_cols) as f32).round(),
            y + (index / self.tab_cols) as f32 * (TAB + TAB_GAP),
            stride.floor() - TAB_GAP,
            TAB,
        )
    }

    pub fn preview(&self, at: (f32, f32), slot: usize) -> Bounds<Pixels> {
        let (x, y) = at;
        let row = (slot / self.tile_cols) as f32;
        let col = (slot % self.tile_cols) as f32;
        frame(
            x + col * (self.preview_width + GAP),
            y + self.top + row * (self.preview_height + CAPTION + GAP),
            self.preview_width,
            self.preview_height,
        )
    }

    pub fn footer(&self, at: (f32, f32), target: Target) -> Bounds<Pixels> {
        let (x, y) = at;
        let top = y + self.footer;
        let center = x + (self.width / 2.).floor();
        let add = if self.width >= 275. { 144. } else { 36. };
        let current = if self.width >= 410. && self.pager {
            self.width / 2. - 64.
        } else {
            self.width - add - 8.
        };
        let pager_y = y + self.height - FOOT;
        match target {
            Target::Current => frame(x, top, current.min(212.), FOOT),
            Target::Add => frame(x + self.width - add, top, add, FOOT),
            Target::Previous => frame(center - 57., pager_y, 30., FOOT),
            Target::Next => frame(center + 27., pager_y, 30., FOOT),
            _ => Bounds::default(),
        }
    }
}
