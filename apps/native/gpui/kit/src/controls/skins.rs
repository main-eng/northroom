//! The themes (ADR-0027): a search field over a row of collections, then every theme the two
//! leave as a tile, in rows without end. Only the rows in view are drawn and only their
//! pictures are read, so a million themes cost what a screenful does. The field and the
//! collections stay at the top of the page's column while the tiles scroll under them.
//!
//! Typing leaves the themes whose name, collection or keywords start with each word typed
//! (`find`). A press keeps a theme. The arrow keys try the next one on, Return keeps it, and
//! Escape goes back: first to what was on before the trying began, then to nothing typed.

mod chips;
mod grid;

use super::input::{self, Changed, Command, Committed, Field, Ground, Keys, Placeholder};
use super::{at_window_frames, origin_of, placed};
use crate::core::{contains, frame};
use crate::draw::{cover, fill, oval, rounded, stroke};
use crate::icons::{self, Glyph};
use crate::lists::thumbs::{picture_file, skin_scene};
use crate::text::{draw_line, width};
use crate::theme::{Face, Token, color, faded, mixed, named};
use chips::Chips;
use gpui::{
    App, AppContext, Bounds, Context, Corners, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement,
    Pixels, Point, Render, ScrollDelta, ScrollEvent, StatefulInteractiveElement, Styled,
    Subscription, Window, canvas, px,
};
use grid::{CHIPS, Grid, HEAD, PAD, SEARCH};
use northroom_core::settings::page::find::Index;
use northroom_core::settings::page::{SkinPicture, SkinTile, SkinWords};
use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

pub use grid::Step;

const RADIUS: f32 = 10.0;
const RING: f32 = 2.0;
/// The search field's glyph, and what is said at its right, sit this far in.
const INSET: f32 = 12.0;

fn face() -> Face {
    Face::sans(13.0, 500.0)
}

fn typed_face() -> Face {
    Face::sans(14.0, 400.0)
}

pub enum Picked {
    /// Keep the theme with this id.
    Skin(String),
    /// Put the theme with this id on for as long as the person looks at it.
    Try(String),
    /// Put back what was on before the trying began.
    Back,
    FromPicture,
    Share(String, Point<Pixels>),
    /// What a search or a collection leaves needs another height.
    Resized,
    /// Bring into view the control from this far below its top to this far.
    Reveal(f64, f64),
}

/// The themes as the core describes them (`Control::Skins`): every tile, the one in use, the
/// person's own by their place among the tiles, and the words around them.
pub struct Themes {
    pub tiles: Vec<SkinTile>,
    pub selected: Option<usize>,
    pub yours: Vec<usize>,
    pub words: SkinWords,
}

/// Where the control is: its left and top in the window before the page scrolls, the column
/// it scrolls in, and how far that has scrolled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub left: f32,
    pub top: f32,
    pub column: Bounds<Pixels>,
    pub scrolled: f64,
}

/// What a collection in the row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Set {
    Yours,
    All,
    /// A run of tiles with one label, by its place among `Skins::groups`.
    Group(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// A tile, by its place among those shown.
    Tile(usize),
    Chip(usize),
    /// The arrows at the ends of the collections' row.
    Earlier,
    Later,
    Add,
    Clear,
}

/// The head's parts, in the window.
struct Head {
    /// Its ground when it is over the tiles: the column's width.
    band: Bounds<Pixels>,
    search: Bounds<Pixels>,
    clear: Bounds<Pixels>,
    add: Bounds<Pixels>,
    chips: Bounds<Pixels>,
}

pub struct Skins {
    tiles: Arc<[SkinTile]>,
    index: Index,
    selected: Option<usize>,
    yours: Vec<usize>,
    words: SkinWords,
    /// The collections in the tiles' order, each a run of tiles with one label.
    groups: Vec<Group>,
    /// Every tile, a collection at a time in turn, so the first rows show one of each.
    all: Vec<usize>,
    sets: Vec<Set>,
    chips: Chips,
    /// The collection shown, among `sets`.
    chip: usize,
    query: String,
    /// The tiles the collection and the search leave, in the order they show.
    shown: Vec<usize>,
    grid: Grid,
    field: Entity<Field>,
    hovered: Option<Target>,
    /// An arrow key put a theme on that is not yet kept.
    trying: bool,
    place: Place,
    _events: [Subscription; 3],
}

impl EventEmitter<Picked> for Skins {}

/// A collection's name and its tiles.
type Group = (Cow<'static, str>, Range<usize>);

/// The runs of tiles with one label.
fn groups_of(tiles: &[SkinTile]) -> Vec<Group> {
    let mut start = 0;
    tiles
        .chunk_by(|a, b| a.collection == b.collection)
        .map(|run| {
            let tiles = start..start + run.len();
            start = tiles.end;
            (run[0].collection.clone(), tiles)
        })
        .collect()
}

/// Every tile of `groups`, the first of each, then the second of each, and so on.
fn in_turn(groups: &[Group]) -> Vec<usize> {
    let longest = groups.iter().map(|(_, tiles)| tiles.len()).max();
    (0..longest.unwrap_or(0))
        .flat_map(|turn| {
            groups
                .iter()
                .filter_map(move |(_, tiles)| tiles.clone().nth(turn))
        })
        .collect()
}

/// `count` with its thousands apart, as English writes it.
fn counted(count: usize) -> String {
    let digits = count.to_string();
    let mut said = String::new();
    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place).is_multiple_of(3) {
            said.push(',');
        }
        said.push(digit);
    }
    said
}

impl Skins {
    pub fn new(themes: Themes, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            let mut field = Field::new(&themes.words.search, "", window, cx);
            field.ground = Ground::Bare;
            field.face = typed_face();
            field.keys = Keys::Dialog;
            field
        });
        let events = [
            cx.subscribe(&field, |skins, _, typed: &Changed, cx| {
                skins.search(&typed.0, cx)
            }),
            cx.subscribe(&field, |skins, _, command: &Command, cx| match command {
                Command::Return => skins.keep(cx),
                Command::Escape => skins.escape(cx),
                Command::Tab | Command::BackTab => {}
            }),
            // The field lost the keys: a theme tried on stays.
            cx.subscribe(&field, |skins, _, _: &Committed, cx| {
                if skins.trying {
                    skins.keep(cx);
                }
            }),
        ];
        let mut skins = Self {
            tiles: Vec::new().into(),
            index: Index::default(),
            selected: None,
            yours: Vec::new(),
            words: SkinWords::default(),
            groups: Vec::new(),
            all: Vec::new(),
            sets: Vec::new(),
            chips: Chips::default(),
            chip: 0,
            query: String::new(),
            shown: Vec::new(),
            grid: Grid::new(0.0, 0),
            field,
            hovered: None,
            trying: false,
            place: Place::default(),
            _events: events,
        };
        skins.set(themes, cx);
        // Every theme first: the ones the person used are a press away.
        skins.chip = skins.set_at(&Set::All);
        skins.refresh(cx);
        skins
    }

    /// The view that takes the keys: the search field.
    pub fn keys(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }

    /// Takes the themes as the core now describes them, keeping what is typed, the collection
    /// shown and the keys.
    pub fn set(&mut self, themes: Themes, cx: &mut Context<Self>) {
        let Themes {
            tiles,
            selected,
            yours,
            words,
        } = themes;
        let shown = self.sets.get(self.chip).cloned();
        let label = |skins: &Self, set: &Set| match set {
            Set::Group(group) => Some(skins.groups[*group].0.clone()),
            _ => None,
        };
        let group = shown.as_ref().and_then(|set| label(self, set));
        let same_tiles = tiles.len() == self.tiles.len()
            && tiles
                .iter()
                .zip(self.tiles.iter())
                .all(|(a, b)| a.id == b.id);
        // Yours keeps its order while it shows and holds the same themes, and while themes
        // are tried on: a tile does not move from under the pointer or the arrow keys.
        let keep_order = same_tiles
            && shown == Some(Set::Yours)
            && (self.trying || same_members(&self.yours, &yours));
        if !keep_order {
            self.yours = yours;
        }
        if tiles[..] != self.tiles[..] {
            self.index = Index::of(&tiles);
            self.groups = groups_of(&tiles);
            self.all = in_turn(&self.groups);
            self.tiles = tiles.into();
        }
        self.selected = selected.filter(|index| *index < self.tiles.len());
        if words != self.words {
            self.field.update(cx, |field, cx| {
                field.placeholder = Placeholder::Words(words.search.clone());
                cx.notify();
            });
            self.words = words;
        }
        self.name_sets();
        self.chip = match (shown, group) {
            (_, Some(label)) => self
                .groups
                .iter()
                .position(|(name, _)| *name == label)
                .map_or_else(|| self.set_at(&Set::All), |at| self.set_at(&Set::Group(at))),
            (Some(set), None) => self.set_at(&set),
            (None, None) => self.set_at(&Set::All),
        };
        self.refresh(cx);
    }

    /// The row of collections: Yours when it holds anything, All, then each run of tiles by
    /// its label. The person's own themes are in Yours, so their run is not named twice.
    fn name_sets(&mut self) {
        let mut sets = Vec::new();
        let mut names = Vec::new();
        if !self.yours.is_empty() {
            sets.push(Set::Yours);
            names.push(self.words.yours.as_str());
        }
        sets.push(Set::All);
        names.push(self.words.all.as_str());
        for (at, (label, _)) in self.groups.iter().enumerate() {
            if *label != self.words.yours {
                sets.push(Set::Group(at));
                names.push(label);
            }
        }
        let slid = self.chips.slid;
        self.chips = Chips::of(names.iter().map(|name| width(name, face())));
        self.chips.slid = slid;
        self.sets = sets;
    }

    /// Where `set` is in the row, or All where it is not.
    fn set_at(&self, set: &Set) -> usize {
        let at = |wanted: &Set| self.sets.iter().position(|each| each == wanted);
        at(set).or_else(|| at(&Set::All)).unwrap_or(0)
    }

    fn label(&self, chip: usize) -> &str {
        match &self.sets[chip] {
            Set::Yours => &self.words.yours,
            Set::All => &self.words.all,
            Set::Group(group) => &self.groups[*group].0,
        }
    }

    /// Shows what the collection and the search leave, and says so when that needs another
    /// height.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let among: Vec<usize> = match self.sets.get(self.chip) {
            Some(Set::Yours) => self.yours.clone(),
            Some(Set::Group(group)) => self.groups[*group].1.clone().collect(),
            Some(Set::All) | None => self.all.clone(),
        };
        self.shown = self.index.found(among.into_iter(), &self.query);
        let before = self.grid.height();
        self.grid = Grid::new(self.grid.width, self.shown.len());
        self.hovered = None;
        self.chips.reveal(self.chip, self.grid.width);
        self.place_field(cx);
        if self.grid.height() != before {
            cx.emit(Picked::Resized);
        }
        cx.notify();
    }

    /// The control's size in `room`: as wide as the room, as tall as its head and its rows.
    pub fn fit(&mut self, room: f32) -> (f64, f64) {
        self.grid = Grid::new(room, self.shown.len());
        self.chips.reveal(self.chip, self.grid.width);
        (f64::from(self.grid.width), self.grid.height())
    }

    pub fn place(&mut self, place: Place, cx: &mut Context<Self>) {
        if place != self.place {
            self.place = place;
            self.hovered = None;
            self.place_field(cx);
            cx.notify();
        }
    }

    // MARK: Where things are

    /// The control's top in the window now; far above it once the page has scrolled.
    fn top(&self) -> f64 {
        f64::from(self.place.top) - self.place.scrolled
    }

    /// Whether the head is held at the column's top, the tiles scrolling under it.
    fn pinned(&self) -> bool {
        self.top() < f64::from(f32::from(self.place.column.top()))
    }

    /// The head's top: the control's, or the column's once the control's has scrolled past it.
    fn head_top(&self) -> f32 {
        let column = f64::from(f32::from(self.place.column.top()));
        self.top().max(column) as f32
    }

    /// The part of the control in view, which is all its element covers.
    fn frame(&self) -> Bounds<Pixels> {
        let top = self.head_top();
        let column = f64::from(f32::from(self.place.column.bottom()));
        let bottom = (self.top() + self.grid.height()).min(column) as f32;
        frame(
            self.place.left,
            top,
            self.grid.width,
            (bottom - top).max(0.0),
        )
    }

    fn add_width(&self) -> f32 {
        if self.grid.width >= 420.0 {
            width(&self.words.add, face()) + 46.0
        } else {
            SEARCH
        }
    }

    fn head(&self) -> Head {
        let (x, y) = (self.place.left, self.head_top());
        let wide = self.grid.width;
        let add = self.add_width();
        let column = self.place.column;
        let search = frame(x, y + PAD, wide - add - 10.0, SEARCH);
        Head {
            band: frame(
                f32::from(column.left()),
                y,
                f32::from(column.size.width),
                HEAD - 6.0,
            ),
            clear: frame(f32::from(search.right()) - 34.0, y + PAD + 8.0, 24.0, 24.0),
            search,
            add: frame(x + wide - add, y + PAD, add, SEARCH),
            chips: frame(x, y + PAD + SEARCH + PAD, wide, CHIPS),
        }
    }

    /// How many themes the search leaves, as the field says it at its right.
    fn found(&self) -> String {
        counted(self.shown.len())
    }

    /// Puts the field between the glyph and what is said at the field's right.
    fn place_field(&mut self, cx: &mut Context<Self>) {
        let search = self.head().search;
        let (x, y) = origin_of(search);
        let said = if self.query.is_empty() {
            INSET
        } else {
            width(&self.found(), face()) + 34.0 + INSET
        };
        let left = x + INSET + 16.0 + 10.0;
        let room = (f32::from(search.size.width) - (left - x) - said).max(0.0);
        let at = frame(left, y, room, SEARCH);
        let words = frame(left, y + 10.0, room, 20.0);
        self.field.update(cx, |field, cx| {
            if field.frame != at || field.words != words {
                field.place(at, words, cx);
            }
        });
    }

    fn preview(&self, slot: usize) -> Bounds<Pixels> {
        let (wide, tall) = self.grid.preview;
        frame(
            self.place.left + self.grid.left_of(slot),
            (self.top() + self.grid.top_of(slot)) as f32,
            wide,
            tall,
        )
    }

    /// The tiles of the rows in view.
    fn in_view(&self) -> Range<usize> {
        let top = self.top();
        let column = self.place.column;
        self.grid.between(
            f64::from(f32::from(column.top())) - top,
            f64::from(f32::from(column.bottom())) - top,
        )
    }

    fn target(&self, at: Point<Pixels>) -> Option<Target> {
        let head = self.head();
        if f32::from(at.y) < self.head_top() + HEAD - 6.0 {
            return self.head_target(&head, at);
        }
        let across = f32::from(at.x) - self.place.left;
        let down = f64::from(f32::from(at.y)) - self.top();
        self.grid.at(across, down).map(Target::Tile)
    }

    fn head_target(&self, head: &Head, at: Point<Pixels>) -> Option<Target> {
        if contains(&head.add, at) {
            return Some(Target::Add);
        }
        if !self.query.is_empty() && contains(&head.clear, at) {
            return Some(Target::Clear);
        }
        if !contains(&head.chips, at) {
            return None;
        }
        let room = f32::from(head.chips.size.width);
        let across = f32::from(at.x - head.chips.left());
        let (earlier, later) = self.chips.more(room);
        if earlier && across < chips::ARROW {
            Some(Target::Earlier)
        } else if later && across > room - chips::ARROW {
            Some(Target::Later)
        } else {
            self.chips.at(across, room).map(Target::Chip)
        }
    }

    // MARK: What the person does

    fn id_shown(&self, slot: usize) -> Option<String> {
        let index = *self.shown.get(slot)?;
        Some(self.tiles[index].id.clone())
    }

    /// The tile in use, by its place among those shown.
    fn slot_in_use(&self) -> Option<usize> {
        let selected = self.selected?;
        self.shown.iter().position(|index| *index == selected)
    }

    /// The theme in use, shown or not.
    fn id_in_use(&self) -> Option<String> {
        Some(self.tiles.get(self.selected?)?.id.clone())
    }

    /// The theme tried on and not kept, when there is one, for a screen that goes while it
    /// is on: the field never loses the keys then, so nothing else keeps it. The trying ends.
    pub fn tried(&mut self) -> Option<String> {
        if std::mem::take(&mut self.trying) {
            self.id_in_use()
        } else {
            None
        }
    }

    fn search(&mut self, typed: &str, cx: &mut Context<Self>) {
        if typed == self.query {
            return;
        }
        // A search starts among every theme; a collection pressed after narrows it.
        if self.query.is_empty() {
            self.chip = self.set_at(&Set::All);
        }
        self.query = typed.to_owned();
        self.refresh(cx);
        self.reveal_first(cx);
    }

    /// Brings the first rows under the head, when the tiles have scrolled past them.
    fn reveal_first(&mut self, cx: &mut Context<Self>) {
        if self.pinned() {
            let column = f64::from(f32::from(self.place.column.size.height));
            cx.emit(Picked::Reveal(0.0, column));
        }
    }

    fn choose(&mut self, chip: usize, cx: &mut Context<Self>) {
        if chip != self.chip && chip < self.sets.len() {
            self.chip = chip;
            self.refresh(cx);
            self.reveal_first(cx);
        }
    }

    /// An arrow key: tries the next theme on and brings its row into view. Left and right
    /// are the field's while something is typed in it. Whether the key was taken.
    pub fn arrow(&mut self, step: Step, cx: &mut Context<Self>) -> bool {
        let sideways = matches!(step, Step::Left | Step::Right);
        if sideways && !self.query.is_empty() {
            return false;
        }
        let from = self.slot_in_use();
        let to = self.grid.moved(from, step).filter(|to| Some(*to) != from);
        if let Some((to, id)) = to.and_then(|to| Some((to, self.id_shown(to)?))) {
            let top = self.grid.top_of(to);
            self.trying = true;
            cx.emit(Picked::Reveal(top - f64::from(HEAD), top + self.grid.row()));
            cx.emit(Picked::Try(id));
        }
        true
    }

    /// An arrow key on its way to the field: one the tiles take goes no further.
    fn arrowed(&mut self, step: Step, cx: &mut Context<Self>) {
        if self.arrow(step, cx) {
            cx.stop_propagation();
        }
    }

    /// Return, or the keys going elsewhere: the theme tried on stays, though what was typed
    /// since no longer finds it, or with none tried, the first the search found is put on.
    fn keep(&mut self, cx: &mut Context<Self>) {
        let id = if std::mem::take(&mut self.trying) {
            self.id_in_use()
        } else if self.query.is_empty() {
            None
        } else {
            self.id_shown(0)
        };
        if let Some(id) = id {
            cx.emit(Picked::Skin(id));
        }
    }

    /// Escape takes back the last thing done: a theme tried on goes back to what was on
    /// before the trying began, and only then does what was typed go.
    fn escape(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.trying) {
            cx.emit(Picked::Back);
        } else if !self.query.is_empty() {
            self.clear(cx);
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.set_content("", cx));
        self.query.clear();
        self.refresh(cx);
        self.reveal_first(cx);
    }

    fn press(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        let room = self.grid.width;
        match target {
            Target::Add => cx.emit(Picked::FromPicture),
            Target::Clear => self.clear(cx),
            Target::Chip(chip) => self.choose(chip, cx),
            Target::Earlier => self.slide(-room * 0.6, cx),
            Target::Later => self.slide(room * 0.6, cx),
            Target::Tile(slot) => {
                let kept = !self.trying && Some(slot) == self.slot_in_use();
                self.trying = false;
                if let Some(id) = self.id_shown(slot).filter(|_| !kept) {
                    cx.emit(Picked::Skin(id));
                }
            }
        }
        // The keys stay with the field, so the arrows go on from the tile or the collection
        // pressed: GPUI would otherwise hand them to whatever around the tiles takes focus on
        // a press. A picture is chosen in the system's own window, which takes them.
        if target != Target::Add {
            self.field.update(cx, |field, cx| field.focus(window, cx));
            window.prevent_default();
        }
    }

    fn slide(&mut self, by: f32, cx: &mut Context<Self>) {
        if self.chips.slide(by, self.grid.width) {
            self.hovered = None;
            cx.notify();
        }
    }

    /// A wheel turned sideways over the collections slides their row; any other is the page's.
    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let (across, down) = match event.delta {
            ScrollDelta::Pixels(delta) => (f32::from(delta.x), f32::from(delta.y)),
            ScrollDelta::Lines(delta) => (delta.x * 20.0, delta.y * 20.0),
        };
        if across.abs() > down.abs() && contains(&self.head().chips, event.position) {
            self.slide(-across, cx);
            cx.stop_propagation();
        }
    }

    // MARK: Drawing

    fn paint(&self, window: &mut Window, cx: &mut App) {
        self.paint_tiles(window, cx);
        let head = self.head();
        if self.pinned() {
            fill(window, head.band, color(Token::Background).alpha(1.0));
            let mut edge = head.band;
            edge.origin.y += edge.size.height - px(1.0);
            edge.size.height = px(1.0);
            fill(window, edge, color(Token::Border));
        }
        self.paint_search(window, cx, &head);
        self.paint_add(window, cx, head.add);
        self.paint_chips(window, cx, head.chips);
    }

    fn paint_tiles(&self, window: &mut Window, cx: &mut App) {
        if self.shown.is_empty() {
            return self.paint_nothing(window, cx);
        }
        let in_use = self.slot_in_use();
        for slot in self.in_view() {
            let tile = &self.tiles[self.shown[slot]];
            let preview = self.preview(slot);
            paint_preview(window, tile, preview, RADIUS);
            if tile.coming {
                paint_marked(window, cx, preview, Glyph::ArrowDown);
            } else if in_use == Some(slot) {
                paint_marked(window, cx, preview, Glyph::Check);
            } else if self.hovered == Some(Target::Tile(slot)) {
                let around = inset(preview, -2.);
                stroke(
                    window,
                    around,
                    mixed(Token::Foreground, 0.35),
                    RADIUS + 2.,
                    1.,
                );
            }
            paint_name(window, cx, &tile.name, preview);
        }
    }

    /// Where the tiles would be, what the search found none of.
    fn paint_nothing(&self, window: &mut Window, cx: &mut App) {
        let said = self.words.nothing.replace("{query}", self.query.trim());
        let face = typed_face();
        let room = self.grid.width;
        let across = ((room - width(&said, face)) / 2.0).max(0.0);
        let top = (self.top() + f64::from(HEAD)) as f32 + 36.0;
        let ink = color(Token::MutedForeground);
        let x = self.place.left + across;
        draw_line(window, cx, &said, face, ink, x, top, 20.0, room, None);
    }

    fn paint_search(&self, window: &mut Window, cx: &mut App, head: &Head) {
        let search = head.search;
        let (x, y) = origin_of(search);
        rounded(window, search, mixed(Token::Foreground, 0.06), RADIUS);
        if self.field.read(cx).is_focused(window) {
            let ring = inset(search, 0.5);
            stroke(window, ring, mixed(Token::Ring, 0.7), RADIUS - 0.5, 1.0);
        }
        let quiet = color(Token::MutedForeground);
        let glass = frame(x + INSET, y + 12.0, 16.0, 16.0);
        icons::draw(window, cx, Glyph::MagnifyingGlass, glass, quiet);
        if self.query.is_empty() {
            return;
        }
        if self.hovered == Some(Target::Clear) {
            rounded(window, head.clear, mixed(Token::Foreground, 0.1), 6.0);
        }
        icons::draw(window, cx, Glyph::Close, inset(head.clear, 5.0), quiet);
        let found = self.found();
        let wide = width(&found, face());
        let left = f32::from(head.clear.left()) - 6.0 - wide;
        draw_line(
            window,
            cx,
            &found,
            face(),
            quiet,
            left,
            y + 11.0,
            18.0,
            wide + 2.0,
            None,
        );
    }

    fn paint_add(&self, window: &mut Window, cx: &mut App, at: Bounds<Pixels>) {
        let over = self.hovered == Some(Target::Add);
        let ground = mixed(Token::Foreground, if over { 0.1 } else { 0.06 });
        rounded(window, at, ground, RADIUS);
        let (x, y) = origin_of(at);
        let ink = color(Token::Foreground);
        icons::draw(
            window,
            cx,
            Glyph::Plus,
            frame(x + INSET, y + 12.0, 16.0, 16.0),
            ink,
        );
        let room = f32::from(at.size.width) - 46.0;
        if room > 0.0 {
            let add = &self.words.add;
            draw_line(
                window,
                cx,
                add,
                face(),
                ink,
                x + 34.0,
                y + 11.0,
                18.0,
                room + 2.0,
                None,
            );
        }
    }

    fn paint_chips(&self, window: &mut Window, cx: &mut App, row: Bounds<Pixels>) {
        let (x, y) = origin_of(row);
        let room = f32::from(row.size.width);
        window.with_content_mask(Some(gpui::ContentMask { bounds: row }), |window| {
            for chip in 0..self.sets.len() {
                let (left, wide) = self.chips.span(chip);
                if left + wide < 0.0 || left > room {
                    continue;
                }
                let at = frame(x + left, y, wide, CHIPS);
                let shown = f64::from(self.chips.shown(chip, room));
                self.paint_chip(window, cx, chip, at, shown);
            }
        });
        let (earlier, later) = self.chips.more(room);
        if earlier {
            self.paint_more(window, cx, Target::Earlier, x, y);
        }
        if later {
            self.paint_more(window, cx, Target::Later, x + room - 16.0, y);
        }
    }

    /// The arrow at an end of the collections' row, while more of them are past it.
    fn paint_more(&self, window: &mut Window, cx: &mut App, target: Target, left: f32, y: f32) {
        let glyph = if target == Target::Earlier {
            Glyph::ArrowLeft
        } else {
            Glyph::ArrowRight
        };
        let ink = if self.hovered == Some(target) {
            Token::Foreground
        } else {
            Token::MutedForeground
        };
        let at = frame(left, y + 8.0, 16.0, 16.0);
        icons::draw(window, cx, glyph, at, color(ink));
    }

    fn paint_chip(
        &self,
        window: &mut Window,
        cx: &mut App,
        chip: usize,
        at: Bounds<Pixels>,
        shown: f64,
    ) {
        let active = chip == self.chip;
        let over = self.hovered == Some(Target::Chip(chip));
        if active {
            rounded(window, at, faded(mixed(Token::Foreground, 0.12), shown), 8.);
        } else if over {
            rounded(window, at, faded(mixed(Token::Foreground, 0.05), shown), 8.);
        }
        let ink = if active || over {
            Token::Foreground
        } else {
            Token::MutedForeground
        };
        let (x, y) = origin_of(at);
        let ink = faded(color(ink), shown);
        let name = self.label(chip);
        let room = f32::from(at.size.width);
        draw_line(
            window,
            cx,
            name,
            face(),
            ink,
            x + chips::AROUND,
            y + 7.0,
            18.0,
            room,
            None,
        );
    }
}

/// Whether two lists hold the same tiles, in whatever order.
fn same_members(a: &[usize], b: &[usize]) -> bool {
    a.len() == b.len() && a.iter().all(|index| b.contains(index))
}

/// A ring round the tile in use, or the one on its way from the library, with its `glyph`.
fn paint_marked(window: &mut Window, cx: &mut App, preview: Bounds<Pixels>, glyph: Glyph) {
    let ring = inset(preview, -(RING + 1.));
    stroke(window, ring, color(Token::Ring), RADIUS + RING + 1., RING);
    let (x, y) = origin_of(preview);
    let badge = frame(x + f32::from(preview.size.width) - 24., y + 6., 18., 18.);
    oval(window, inset(badge, -1.), color(Token::Panel));
    oval(window, badge, color(Token::Primary));
    icons::draw(
        window,
        cx,
        glyph,
        inset(badge, 3.),
        color(Token::PrimaryForeground),
    );
}

/// `bounds` grown (negative) or shrunk by `by` on every side.
fn inset(bounds: Bounds<Pixels>, by: f32) -> Bounds<Pixels> {
    crate::core::inset(bounds, by, by)
}

/// A picture needs all the room it can get at this scale. While it loads its ground shows.
fn paint_preview(window: &mut Window, tile: &SkinTile, preview: Bounds<Pixels>, radius: f32) {
    rounded(window, preview, named(&tile.background), radius);
    if let Some(source) = &tile.picture {
        let pixels = (f32::from(preview.size.width) * 2.0) as u32;
        let image = match source {
            SkinPicture::File(path) => picture_file(path, pixels),
            SkinPicture::Bundled(mode) => skin_scene(&tile.id, *mode, pixels),
            // Asked for as its tile comes into sight, and not before.
            SkinPicture::Library(digest) => northroom_core::skin::library::preview(digest)
                .and_then(|path| picture_file(&path.to_string_lossy(), pixels)),
        };
        if let Some(picture) = image {
            cover(window, &picture, preview, Corners::all(px(radius)));
        }
    } else {
        paint_palette(window, tile, preview);
    }
    stroke(
        window,
        inset(preview, 0.5),
        faded(named(&tile.foreground), 0.14),
        radius - 0.5,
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
        let view = cx.entity();
        let at = self.frame();
        placed("skins", cx.entity_id(), at)
            // The tiles take the arrows the field has no use for.
            .capture_action(cx.listener(|skins, _: &input::Up, _, cx| {
                skins.arrowed(Step::Up, cx);
            }))
            .capture_action(cx.listener(|skins, _: &input::Down, _, cx| {
                skins.arrowed(Step::Down, cx);
            }))
            .capture_action(cx.listener(|skins, _: &input::Left, _, cx| {
                skins.arrowed(Step::Left, cx);
            }))
            .capture_action(cx.listener(|skins, _: &input::Right, _, cx| {
                skins.arrowed(Step::Right, cx);
            }))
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
                cx.listener(|skins, event: &MouseDownEvent, window, cx| {
                    if let Some(target) = skins.target(event.position) {
                        skins.press(target, window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|skins, event: &MouseDownEvent, _, cx| {
                    let Some(Target::Tile(slot)) = skins.target(event.position) else {
                        return;
                    };
                    if let Some(id) = skins.id_shown(slot) {
                        cx.emit(Picked::Share(id, event.position));
                    }
                }),
            )
            .on_scroll(cx.listener(|skins, event: &ScrollEvent, _, cx| skins.wheel(event, cx)))
            .child(
                canvas(
                    |_, _, _| (),
                    // Paint at the core's frame, not the pixel-rounded layout.
                    move |_, (), window, cx| view.update(cx, |skins, cx| skins.paint(window, cx)),
                )
                .size_full(),
            )
            .child(at_window_frames(at).child(self.field.clone()))
    }
}

// MARK: The theme in use

/// The picture beside the name is this wide and tall, and the words start this far after it.
const IN_USE: (f32, f32) = (72.0, 45.0);
const IN_USE_GAP: f32 = 14.0;

fn in_use_name() -> Face {
    Face::sans(14.0, 600.0)
}

/// The theme in use: its tile, small, beside its name and its collection.
pub struct InUse {
    tile: SkinTile,
    frame: Bounds<Pixels>,
}

impl InUse {
    pub fn new(tile: SkinTile) -> Self {
        Self {
            tile,
            frame: Bounds::default(),
        }
    }

    pub fn size(&self) -> (f32, f32) {
        let words = width(&self.tile.name, in_use_name()).max(width(&self.tile.collection, face()));
        (IN_USE.0 + IN_USE_GAP + words.ceil() + 2.0, IN_USE.1 + 1.0)
    }

    pub fn place(&mut self, frame: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.frame = frame;
        cx.notify();
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
        let (x, y) = origin_of(self.frame);
        paint_preview(window, &self.tile, frame(x, y, IN_USE.0, IN_USE.1), 8.0);
        let left = x + IN_USE.0 + IN_USE_GAP;
        let room = f32::from(self.frame.size.width) - IN_USE.0 - IN_USE_GAP;
        if room <= 0.0 {
            return;
        }
        let ink = color(Token::Foreground);
        let name = &self.tile.name;
        draw_line(
            window,
            cx,
            name,
            in_use_name(),
            ink,
            left,
            y + 3.0,
            20.0,
            room,
            None,
        );
        let quiet = color(Token::MutedForeground);
        let collection = &self.tile.collection;
        draw_line(
            window,
            cx,
            collection,
            face(),
            quiet,
            left,
            y + 24.0,
            18.0,
            room,
            None,
        );
    }
}

impl Render for InUse {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        placed("skin-in-use", cx.entity_id(), self.frame).child(
            canvas(
                |_, _, _| (),
                move |_, (), window, cx| view.update(cx, |shown, cx| shown.paint(window, cx)),
            )
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests;
