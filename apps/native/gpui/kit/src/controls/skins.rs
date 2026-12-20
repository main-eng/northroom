//! The theme gallery (ADR-0027). Only one page of thumbnails is drawn. Browsing
//! a collection is local to this settings screen and never changes the active skin.

mod gallery;

use super::{origin_of, placed};
use crate::core::{contains, frame};
use crate::draw::{cover, oval, rounded, stroke};
use crate::icons::{self, Glyph};
use crate::lists::thumbs::{picture_file, skin_scene};
use crate::text::{draw_line, width};
use crate::theme::{Face, Token, color, faded, mixed, named};
use gallery::{CAPTION, Gallery, Grid, MAX_WIDTH, Target};
use gpui::{
    App, Bounds, Context, Corners, EventEmitter, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Render, StatefulInteractiveElement,
    Styled, Window, canvas, px,
};
use northroom_core::settings::page::{SkinPicture, SkinTile};
use std::sync::Arc;

const GAP: f32 = 12.0;
const RADIUS: f32 = 10.0;
const RING: f32 = 2.0;

fn face() -> Face {
    Face::sans(13.0, 500.0)
}

pub enum Picked {
    Skin(usize),
    FromPicture,
    Share(usize, gpui::Point<Pixels>),
    /// A smaller collection may need fewer rows.
    Resized,
}

#[derive(Clone)]
pub struct Skins {
    tiles: Arc<[SkinTile]>,
    selected: Option<usize>,
    add: String,
    hovered: Option<Target>,
    frame: Bounds<Pixels>,
    gallery: Gallery,
    grid: Grid,
}

impl EventEmitter<Picked> for Skins {}

impl Skins {
    pub fn new(tiles: Vec<SkinTile>, selected: Option<usize>, add: String) -> Self {
        let mut gallery = Gallery::of(&tiles);
        let selected = selected.filter(|index| *index < tiles.len());
        // Introduce the illustrated collections on a fresh install. The footer always
        // links to Northroom, as it does for any selection outside the current page.
        if let Some(index) = selected.filter(|i| tiles[*i].id != "northroom") {
            gallery.reveal(index);
        }
        let grid = Grid::new(
            MAX_WIDTH,
            gallery.groups.len(),
            gallery.visible().len(),
            gallery.pages() > 1,
        );
        Self {
            tiles: tiles.into(),
            selected,
            add,
            hovered: None,
            frame: Bounds::default(),
            gallery,
            grid,
        }
    }

    /// Follow a new selection. Otherwise keep the same page through a mode switch,
    /// a changed colour or an edit to the collection on disk.
    pub fn resume(&mut self, old: &Self) {
        let selected = |view: &Self| view.selected.map(|index| view.tiles[index].id.clone());
        if selected(self) != selected(old) {
            if let Some(index) = self.selected {
                self.gallery.reveal(index);
            }
            return;
        }
        let Some(first) = old.tiles.get(old.gallery.visible().start) else {
            return;
        };
        if let Some(index) = self.tiles.iter().position(|t| t.id == first.id) {
            self.gallery.reveal(index);
        }
    }

    pub fn fit(&mut self, room: f32) -> (f32, f32) {
        self.grid = Grid::new(
            room,
            self.gallery.groups.len(),
            self.gallery.visible().len(),
            self.gallery.pages() > 1,
        );
        (self.grid.width, self.grid.height)
    }

    pub fn place(&mut self, frame: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.frame = frame;
        self.hovered = None;
        cx.notify();
    }

    fn preview(&self, index: usize) -> Bounds<Pixels> {
        self.grid
            .preview(origin_of(self.frame), index - self.gallery.visible().start)
    }

    fn footer(&self) -> impl Iterator<Item = Target> {
        let pages = self.gallery.pages();
        let page = self.gallery.page;
        [
            Some(Target::Add),
            self.selected.map(|_| Target::Current),
            (page > 0).then_some(Target::Previous),
            (page + 1 < pages).then_some(Target::Next),
        ]
        .into_iter()
        .flatten()
    }

    fn target(&self, at: gpui::Point<Pixels>) -> Option<Target> {
        let origin = origin_of(self.frame);
        let tab = (0..self.gallery.groups.len()).find(|i| contains(&self.grid.tab(origin, *i), at));
        if let Some(i) = tab {
            return Some(Target::Tab(i));
        }
        let tile = self.gallery.visible().find(|i| {
            let mut tile = self.preview(*i);
            tile.size.height += px(CAPTION);
            contains(&tile, at)
        });
        if let Some(i) = tile {
            return Some(Target::Skin(i));
        }
        self.footer()
            .find(|target| contains(&self.grid.footer(origin, *target), at))
    }

    fn press(&mut self, target: Target, cx: &mut Context<Self>) {
        match target {
            Target::Add => cx.emit(Picked::FromPicture),
            Target::Skin(index) => {
                if Some(index) != self.selected {
                    cx.emit(Picked::Skin(index));
                }
            }
            _ => {
                let height = self.grid.height;
                self.gallery.browse(target, self.selected);
                self.hovered = None;
                self.fit(self.grid.width);
                if self.grid.height != height {
                    cx.emit(Picked::Resized);
                }
                cx.notify();
            }
        }
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
        self.paint_tabs(window, cx);
        for index in self.gallery.visible() {
            let tile = &self.tiles[index];
            let preview = self.preview(index);
            paint_preview(window, tile, preview);
            if self.selected == Some(index) {
                paint_selected(window, cx, preview);
            } else if self.hovered == Some(Target::Skin(index)) {
                stroke(
                    window,
                    inset(preview, -2.),
                    mixed(Token::Foreground, 0.35),
                    RADIUS + 2.,
                    1.,
                );
            }
            paint_name(window, cx, &tile.name, preview);
        }
        self.paint_footer(window, cx);
    }

    fn paint_tabs(&self, window: &mut Window, cx: &mut App) {
        for (index, group) in self.gallery.groups.iter().enumerate() {
            let bounds = self.grid.tab(origin_of(self.frame), index);
            let active = index == self.gallery.group;
            let over = self.hovered == Some(Target::Tab(index));
            if active {
                rounded(window, bounds, mixed(Token::Foreground, 0.12), 7.);
            } else if over {
                rounded(window, bounds, mixed(Token::Foreground, 0.05), 7.);
            }
            let ink = if active || over {
                Token::Foreground
            } else {
                Token::MutedForeground
            };
            centered(window, cx, bounds, group.label, ink);
        }
    }

    fn paint_footer(&self, window: &mut Window, cx: &mut App) {
        let at = origin_of(self.frame);
        let button = |target| self.grid.footer(at, target);
        for target in self.footer() {
            if self.hovered == Some(target) {
                rounded(window, button(target), mixed(Token::Foreground, 0.08), 7.);
            }
        }
        if let Some(index) = self.selected {
            label(
                window,
                cx,
                button(Target::Current),
                Glyph::Check,
                &self.tiles[index].name,
            );
        }
        let add = button(Target::Add);
        stroke(window, inset(add, 0.5), color(Token::Border), 7., 1.);
        label(window, cx, add, Glyph::Plus, &self.add);
        let pages = self.gallery.pages();
        if pages > 1 {
            self.paint_pager(window, cx, pages);
        }
    }

    fn paint_pager(&self, window: &mut Window, cx: &mut App, pages: usize) {
        let place = |target| self.grid.footer(origin_of(self.frame), target);
        for (target, glyph) in [
            (Target::Previous, Glyph::ArrowLeft),
            (Target::Next, Glyph::ArrowRight),
        ] {
            let enabled = self.footer().any(|item| item == target);
            let ink = if enabled {
                color(Token::Foreground)
            } else {
                mixed(Token::Foreground, 0.25)
            };
            icons::draw(window, cx, glyph, inset(place(target), 7.), ink);
        }
        let (x, y) = origin_of(place(Target::Previous));
        let count = format!("{} / {pages}", self.gallery.page + 1);
        centered(
            window,
            cx,
            frame(x + 30., y, 54., 30.),
            &count,
            Token::MutedForeground,
        );
    }
}

fn label(window: &mut Window, cx: &mut App, at: Bounds<Pixels>, glyph: Glyph, name: &str) {
    let (x, y) = origin_of(at);
    let w = f32::from(at.size.width);
    let ink = color(Token::Foreground);
    icons::draw(window, cx, glyph, frame(x + 10., y + 7., 16., 16.), ink);
    if w > 44. {
        draw_line(
            window,
            cx,
            name,
            face(),
            ink,
            x + 32.,
            y + 6.,
            18.,
            w - 40.,
            None,
        );
    }
}

fn centered(window: &mut Window, cx: &mut App, at: Bounds<Pixels>, name: &str, ink: Token) {
    let (x, y) = origin_of(at);
    let room = f32::from(at.size.width);
    let offset = ((room - width(name, face())) / 2.).floor().max(3.);
    draw_line(
        window,
        cx,
        name,
        face(),
        color(ink),
        x + offset,
        y + 6.,
        18.,
        room - offset - 2.,
        None,
    );
}

fn paint_selected(window: &mut Window, cx: &mut App, preview: Bounds<Pixels>) {
    let ring = inset(preview, -(RING + 1.));
    stroke(window, ring, color(Token::Ring), RADIUS + RING + 1., RING);
    let (x, y) = origin_of(preview);
    let badge = frame(x + f32::from(preview.size.width) - 24., y + 6., 18., 18.);
    oval(window, inset(badge, -1.), color(Token::Panel));
    oval(window, badge, color(Token::Primary));
    icons::draw(
        window,
        cx,
        Glyph::Check,
        inset(badge, 3.),
        color(Token::PrimaryForeground),
    );
}

/// `bounds` grown (negative) or shrunk by `by` on every side.
fn inset(bounds: Bounds<Pixels>, by: f32) -> Bounds<Pixels> {
    crate::core::inset(bounds, by, by)
}

/// A picture needs all the room it can get at this scale. While it loads its ground shows.
fn paint_preview(window: &mut Window, tile: &SkinTile, preview: Bounds<Pixels>) {
    rounded(window, preview, named(&tile.background), RADIUS);
    if let Some(source) = &tile.picture {
        let pixels = (f32::from(preview.size.width) * 2.0) as u32;
        let image = match source {
            SkinPicture::File(path) => picture_file(path, pixels),
            SkinPicture::Bundled(mode) => skin_scene(&tile.id, *mode, pixels),
        };
        if let Some(picture) = image {
            cover(window, &picture, preview, Corners::all(px(RADIUS)));
        }
    } else {
        paint_palette(window, tile, preview);
    }
    stroke(
        window,
        inset(preview, 0.5),
        faded(named(&tile.foreground), 0.14),
        RADIUS - 0.5,
        1.0,
    );
}

/// A title bar, a file list with a selection, then four lines in the terminal's actual inks.
fn paint_palette(window: &mut Window, tile: &SkinTile, preview: Bounds<Pixels>) {
    let (x, y) = super::origin_of(preview);
    let text = named(&tile.foreground);
    let accent = named(&tile.accent);
    let quiet = faded(text, 0.35);
    let [green, yellow, blue, purple] = tile.terminal.each_ref().map(|ink| named(ink));
    let sx = f32::from(preview.size.width) / 128.;
    let sy = f32::from(preview.size.height) / 80.;
    let rect =
        |left: f32, top: f32, w: f32, h: f32| frame(x + left * sx, y + top * sy, w * sx, h * sy);
    for (left, ink) in [(9.0, named(&tile.needs_you)), (16.0, quiet), (23.0, quiet)] {
        oval(window, rect(left, 8.0, 4.0, 4.0), ink);
    }
    rounded(window, rect(0.0, 19.0, 128.0, 1.0), faded(text, 0.12), 0.0);
    rounded(window, rect(36.0, 20.0, 1.0, 60.0), faded(text, 0.12), 0.0);
    rounded(
        window,
        rect(4.0, 36.0, 28.0, 10.0),
        faded(accent, 0.16),
        3.0,
    );
    for (top, width, ink) in [
        (28.0, 16.0, quiet),
        (40.0, 20.0, accent),
        (52.0, 12.0, quiet),
        (64.0, 17.0, quiet),
    ] {
        rounded(window, rect(8.0, top, width, 2.5), ink, 1.25);
    }
    for (left, top, width, ink) in [
        (46.0, 28.0, 14.0, purple),
        (64.0, 28.0, 26.0, blue),
        (94.0, 28.0, 10.0, text),
        (54.0, 40.0, 19.0, text),
        (77.0, 40.0, 8.0, quiet),
        (89.0, 40.0, 25.0, green),
        (54.0, 52.0, 24.0, purple),
        (82.0, 52.0, 16.0, yellow),
        (46.0, 64.0, 8.0, text),
    ] {
        rounded(window, rect(left, top, width, 3.5), ink, 1.75);
    }
}

/// The tile's name under its preview, cut short with an ellipsis when it is too long.
fn paint_name(window: &mut Window, cx: &mut App, name: &str, preview: Bounds<Pixels>) {
    let (x, y) = super::origin_of(preview);
    draw_line(
        window,
        cx,
        name,
        face(),
        color(Token::Foreground),
        x + 2.0,
        y + f32::from(preview.size.height) + 6.0,
        18.0,
        f32::from(preview.size.width) - 4.0,
        None,
    );
}

impl Render for Skins {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.clone();
        placed("skins", cx.entity_id(), self.frame)
            .on_mouse_move(cx.listener(|skins, event: &MouseMoveEvent, _, cx| {
                let over = skins.target(event.position);
                if over != skins.hovered {
                    skins.hovered = over;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|skins, hovered: &bool, _, cx| {
                if !hovered {
                    skins.hovered = None;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|skins, event: &MouseDownEvent, _, cx| {
                    if let Some(target) = skins.target(event.position) {
                        skins.press(target, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|skins, event: &MouseDownEvent, _, cx| {
                    if let Some(Target::Skin(index)) = skins.target(event.position) {
                        cx.emit(Picked::Share(index, event.position));
                    }
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    // Paint at the core's frame, not the pixel-rounded layout.
                    move |_, (), window, cx| shown.paint(window, cx),
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grouped(selected: usize) -> Skins {
        let tiles = (0..29)
            .map(|index| SkinTile {
                id: index.to_string(),
                name: format!("Theme {index}"),
                collection: match index {
                    0..=7 => "Nature",
                    8..=23 => "Colors",
                    _ => "Yours",
                },
                background: String::new(),
                foreground: String::new(),
                accent: String::new(),
                needs_you: String::new(),
                picture: None,
                terminal: Default::default(),
            })
            .collect();
        Skins::new(tiles, Some(selected), "From a picture…".into())
    }

    #[test]
    fn browsing_keeps_the_selection_and_follows_it_across_rebuilds() {
        let mut view = grouped(21);
        assert_eq!(view.gallery.visible(), 16..24);
        view.gallery.browse(Target::Previous, view.selected);
        assert_eq!(view.gallery.visible(), 8..16);
        view.gallery.browse(Target::Previous, view.selected);
        assert_eq!(view.gallery.visible(), 8..16);
        let mut switched = grouped(21);
        switched.resume(&view);
        assert_eq!(
            switched.gallery.visible(),
            8..16,
            "a mode switch keeps the page"
        );
        switched.gallery.browse(Target::Current, switched.selected);
        assert_eq!(switched.gallery.visible(), 16..24);
        switched.gallery.browse(Target::Next, switched.selected);
        assert_eq!(switched.gallery.visible(), 16..24, "past the last page");
        switched.gallery.browse(Target::Tab(0), switched.selected);
        assert_eq!(switched.gallery.visible(), 0..8);
        switched.gallery.browse(Target::Tab(1), switched.selected);
        assert_eq!(switched.gallery.visible(), 16..24);
        let mut chosen = grouped(28);
        chosen.resume(&switched);
        assert_eq!(
            chosen.gallery.visible(),
            24..29,
            "a new selection opens its page"
        );
    }

    /// A visible slot and its caption must identify the same underlying skin, including
    /// in scrolled, narrow windows and on the partial last page of the person's own set.
    #[test]
    fn the_drawn_tab_previews_and_footer_take_their_own_clicks() {
        for room in [MAX_WIDTH, 530., 392., 288., 166.] {
            let mut view = grouped(21);
            view.fit(room);
            view.frame = frame(113., -37., view.grid.width, view.grid.height);
            let origin = origin_of(view.frame);
            let hit = |bounds: Bounds<Pixels>| view.target(bounds.center());
            for tab in 0..view.gallery.groups.len() {
                assert_eq!(hit(view.grid.tab(origin, tab)), Some(Target::Tab(tab)));
            }
            for index in view.gallery.visible() {
                let mut bounds = view.preview(index);
                assert_eq!(hit(bounds), Some(Target::Skin(index)));
                bounds.origin.y += bounds.size.height;
                bounds.size.height = px(CAPTION);
                assert_eq!(hit(bounds), Some(Target::Skin(index)));
            }
            for target in [Target::Current, Target::Previous, Target::Add] {
                assert_eq!(hit(view.grid.footer(origin, target)), Some(target));
            }
            assert_eq!(hit(view.grid.footer(origin, Target::Next)), None);
            let mut personal = grouped(26);
            personal.fit(room);
            let blank = personal.grid.preview((0., 0.), 5);
            assert!(!matches!(
                personal.target(blank.center()),
                Some(Target::Skin(_))
            ));
        }
    }

    #[test]
    fn arrows_stay_put_on_a_short_final_page() {
        for room in [MAX_WIDTH, 530., 392., 288., 166.] {
            let first = Grid::new(room, 9, 8, true);
            let last = Grid::new(room, 9, 2, true);
            for target in [Target::Previous, Target::Next] {
                assert_eq!(
                    first.footer((0., 0.), target),
                    last.footer((0., 0.), target)
                );
            }
            assert!(Grid::new(room, 9, 1, false).height < first.height);
        }
    }
}
