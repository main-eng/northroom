//! The skins as tiles (ADR-0027): four to a row, each a small window in the colours its skin
//! gives the theme shown, over its picture when it has one, with its name under it. The skin in
//! use is ringed in the accent and the hovered one faintly. The last tile makes a skin of a
//! picture.

use super::placed;
use crate::core::frame;
use crate::draw::{cover, oval, rounded, stroke};
use crate::icons::{self, Glyph};
use crate::lists::thumbs::picture_file;
use crate::text::draw_line;
use crate::theme::{Face, Token, color, faded, mixed, named};
use gpui::{
    App, Bounds, Context, Corners, EventEmitter, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Render, StatefulInteractiveElement,
    Styled, Window, canvas, px,
};
use northroom_core::settings::page::SkinTile;

const COLUMNS: usize = 4;
const TILE_WIDTH: f32 = 128.0;
const PREVIEW_HEIGHT: f32 = 80.0;
/// The name's line under the preview.
const NAME_HEIGHT: f32 = 24.0;
const TILE_HEIGHT: f32 = PREVIEW_HEIGHT + NAME_HEIGHT;
const GAP: f32 = 12.0;
const RADIUS: f32 = 10.0;
/// The ring around the skin in use, outside its preview.
const RING: f32 = 2.0;
/// A skin's picture shows through its tile's ground as much as a skin's picture shows by
/// default (`skin::STRENGTH`).
const PICTURE_SHOWS: f32 = 0.45;

fn face() -> Face {
    Face::sans(13.0, 500.0)
}

/// What a press picked: a tile's index, or the last tile, which makes a skin of a picture.
pub enum Picked {
    Skin(usize),
    FromPicture,
    /// A skin's tile was pressed with the secondary button, at a window point: share it.
    Share(usize, gpui::Point<gpui::Pixels>),
}

#[derive(Clone)]
pub struct Skins {
    pub tiles: Vec<SkinTile>,
    pub selected: Option<usize>,
    /// The last tile's words.
    pub add: String,
    pub hovered: Option<usize>,
    pub frame: Bounds<Pixels>,
}

impl EventEmitter<Picked> for Skins {}

impl Skins {
    pub fn new(tiles: Vec<SkinTile>, selected: Option<usize>, add: String) -> Self {
        Self {
            tiles,
            selected,
            add,
            hovered: None,
            frame: Bounds::default(),
        }
    }

    /// The skins and the last tile.
    fn count(&self) -> usize {
        self.tiles.len() + 1
    }

    pub fn size(&self) -> (f32, f32) {
        let rows = self.count().div_ceil(COLUMNS) as f32;
        let width = COLUMNS as f32 * TILE_WIDTH + (COLUMNS - 1) as f32 * GAP;
        (width, rows * TILE_HEIGHT + (rows - 1.0) * GAP)
    }

    pub fn place(&mut self, frame: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.frame = frame;
        cx.notify();
    }

    /// Tile `index`'s preview.
    fn preview(&self, index: usize) -> Bounds<Pixels> {
        let (x, y) = super::origin_of(self.frame);
        let (column, row) = ((index % COLUMNS) as f32, (index / COLUMNS) as f32);
        frame(
            x + column * (TILE_WIDTH + GAP),
            y + row * (TILE_HEIGHT + GAP),
            TILE_WIDTH,
            PREVIEW_HEIGHT,
        )
    }

    /// The tile under `at`, its name included.
    fn index(&self, at: gpui::Point<Pixels>) -> Option<usize> {
        (0..self.count()).find(|index| {
            let mut tile = self.preview(*index);
            tile.size.height = px(TILE_HEIGHT);
            crate::core::contains(&tile, at)
        })
    }

    pub fn paint(&self, window: &mut Window, cx: &mut App) {
        for (index, tile) in self.tiles.iter().enumerate() {
            let preview = self.preview(index);
            paint_preview(window, cx, tile, preview);
            if Some(index) == self.selected {
                let ring = inset(preview, -(RING + 1.0));
                stroke(window, ring, color(Token::Ring), RADIUS + RING + 1.0, RING);
            } else if Some(index) == self.hovered {
                let ring = inset(preview, -2.0);
                stroke(
                    window,
                    ring,
                    mixed(Token::Foreground, 0.3),
                    RADIUS + 2.0,
                    1.0,
                );
            }
            paint_name(window, cx, &tile.name, preview);
        }
        self.paint_add(window, cx);
    }

    /// The last tile: a plus and its words in a faint box.
    fn paint_add(&self, window: &mut Window, cx: &mut App) {
        let index = self.tiles.len();
        let preview = self.preview(index);
        if Some(index) == self.hovered {
            rounded(window, preview, mixed(Token::Foreground, 0.08), RADIUS);
        }
        stroke(window, preview, color(Token::Border), RADIUS, 1.0);
        let (x, y) = super::origin_of(preview);
        let glyph = frame(
            x + TILE_WIDTH / 2.0 - 8.0,
            y + PREVIEW_HEIGHT / 2.0 - 8.0,
            16.0,
            16.0,
        );
        icons::draw(
            window,
            cx,
            Glyph::Plus,
            glyph,
            color(Token::MutedForeground),
        );
        paint_name(window, cx, &self.add, preview);
    }
}

/// `bounds` grown (negative) or shrunk by `by` on every side.
fn inset(bounds: Bounds<Pixels>, by: f32) -> Bounds<Pixels> {
    crate::core::inset(bounds, by, by)
}

/// A small window in the skin's colours: its ground (over its picture), two lines of text, a
/// line of muted text, a session's needs-you dot and the accent's button.
fn paint_preview(window: &mut Window, cx: &mut App, tile: &SkinTile, preview: Bounds<Pixels>) {
    let ground = named(&tile.background);
    let picture = tile
        .picture
        .as_deref()
        .and_then(|path| picture_file(path, (TILE_WIDTH * 2.0) as u32));
    match picture {
        Some(picture) => {
            cover(window, &picture, preview, Corners::all(px(RADIUS)));
            rounded(
                window,
                preview,
                faded(ground, f64::from(1.0 - PICTURE_SHOWS)),
                RADIUS,
            );
        }
        None => rounded(window, preview, ground, RADIUS),
    }
    stroke(
        window,
        preview,
        faded(named(&tile.foreground), 0.1),
        RADIUS,
        1.0,
    );
    let (x, y) = super::origin_of(preview);
    let text = named(&tile.foreground);
    let line = |window: &mut Window, top: f32, width: f32, ink| {
        rounded(window, frame(x + 26.0, y + top, width, 4.0), ink, 2.0);
    };
    oval(
        window,
        frame(x + 12.0, y + 13.0, 8.0, 8.0),
        named(&tile.needs_you),
    );
    line(window, 15.0, 56.0, text);
    line(window, 29.0, 72.0, faded(text, 0.55));
    line(window, 41.0, 44.0, faded(text, 0.55));
    let button = frame(x + TILE_WIDTH - 30.0, y + PREVIEW_HEIGHT - 28.0, 18.0, 16.0);
    rounded(window, button, named(&tile.accent), 4.0);
    let _ = cx;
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
        y + PREVIEW_HEIGHT + 6.0,
        18.0,
        TILE_WIDTH - 4.0,
        None,
    );
}

impl Render for Skins {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.clone();
        placed("skins", cx.entity_id(), self.frame)
            .on_mouse_move(cx.listener(|skins, event: &MouseMoveEvent, _, cx| {
                let over = skins.index(event.position);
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
                    match skins.index(event.position) {
                        Some(index) if index == skins.tiles.len() => cx.emit(Picked::FromPicture),
                        Some(index) if Some(index) != skins.selected => {
                            cx.emit(Picked::Skin(index));
                        }
                        _ => {}
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|skins, event: &MouseDownEvent, _, cx| {
                    if let Some(index) = skins.index(event.position)
                        && index < skins.tiles.len()
                    {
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
