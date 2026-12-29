//! How a row that is slid along a scale (`menus::Slide`) is drawn: a thick pill in the theme's
//! accent, filled as far as its round handle, with a dot for each step; its title and the name of
//! the step it is at over it. What falls or floats in the theme's own scene drifts in the filled
//! part, more of it and faster the further it is slid. The core moves all of it (`menus::glide`).
//!
//! It is drawn by itself again only while its menu is open and the window in front, and it stands
//! still with Reduce Motion, or while time is held for a check.

use super::{DrawnRow, RowPainter};
use crate::display::shown;
use crate::motion::{SWIFT, again_in, theme_moves};
use crate::theme::{Token, color, mixed, stated};
use gpui::{
    App, Background, Bounds, BoxShadow, ContentMask, Corners, Hsla, PathBuilder, Pixels, Rgba,
    Window, linear_color_stop, linear_gradient, point, px,
};
use northroom_core::menus::glide::{Glide, Moves, Piece, SHINE};
use northroom_core::menus::layout;
use northroom_core::skin::scene::Falls;

/// The handle past the scale it is on, above and below it; what it grows by while it is held, and
/// while the keys are on its row.
const PROUD: f32 = 1.5;
const HELD: f32 = 1.5;
const LIT: f32 = 1.0;
/// A step's dot, and what it swells by as the handle passes it.
const DOT: f32 = 2.1;
const SWELL: f32 = 2.4;
/// How far round the scale the last step throws its sparks.
const ROOM: f32 = 16.0;
/// How far inside the scale's round end what drifts is seen whole.
const EDGE: f32 = 4.0;

const WHITE: Rgba = Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};
/// What glows of an ember on a scale that is the embers' own colour.
const HOT: Rgba = Rgba {
    r: 1.0,
    g: 0.96,
    b: 0.77,
    a: 1.0,
};

/// How far a scale may move now in `window`.
fn may_move(window: &Window) -> Moves {
    if !crate::nr::nr_motion_spins(crate::platform::reduce_motion()) {
        Moves::Nothing
    } else if crate::nr::nr_skin_effects().motion && theme_moves(window) {
        Moves::All
    } else {
        Moves::Handle
    }
}

/// Takes the open menus' scales to where they are now, and asks for the window again as soon as one
/// is due. Call once a frame, before they are drawn.
pub(super) fn go_on<'a>(glides: impl Iterator<Item = &'a mut Glide>, window: &Window, cx: &App) {
    let (mut moves, mut drifts) = (false, false);
    let mut may = None;
    for glide in glides {
        let (may, falls) = *may.get_or_insert_with(|| (may_move(window), falling().is_some()));
        glide.tick(crate::motion::now(), may);
        moves |= glide.moves();
        drifts |= glide.drifts(falls);
    }
    if moves {
        window.request_animation_frame();
    } else if drifts {
        again_in(window, cx, SWIFT);
    }
}

/// What falls or floats in the theme's scene, and its colour.
fn falling() -> Option<(Falls, Rgba)> {
    let (falls, [r, g, b]) = northroom_core::skin::shown_scene().moves.falls()?;
    Some((falls, Rgba { r, g, b, a: 1.0 }))
}

/// `from` with `share` of `to` in it.
fn blend(from: Rgba, to: Rgba, share: f32) -> Rgba {
    let part = |from: f32, to: f32| from + (to - from) * share;
    Rgba {
        r: part(from.r, to.r),
        g: part(from.g, to.g),
        b: part(from.b, to.b),
        a: 1.0,
    }
}

/// Whether two colours are as good as one: a plain theme's accent is its text's colour.
fn is_same(one: Rgba, other: Rgba) -> bool {
    let apart = |one: f32, other: f32| (one - other).abs() < 0.08;
    apart(one.r, other.r) && apart(one.g, other.g) && apart(one.b, other.b)
}

/// What a scale is drawn in, from the theme's own colours.
struct Inks {
    /// The filled part, from the first step to the handle.
    least: Hsla,
    most: Hsla,
    /// How strong a dot in it is, and the light that passes over it.
    dot: f32,
    shine: f32,
    /// What drifts in it, and what the last step throws.
    falls: Option<(Falls, Hsla)>,
    sparks: (Falls, Hsla),
}

impl Inks {
    fn read() -> Self {
        let falls = falling();
        let (accent, ink) = (stated(Token::Primary), stated(Token::Foreground));
        Self::of(accent, ink, stated(Token::Popover), falls)
    }

    fn of(accent: Rgba, ink: Rgba, ground: Rgba, falls: Option<(Falls, Rgba)>) -> Self {
        // In a plain theme the handle would not be seen on a pill as white as its text.
        let is_plain = is_same(accent, ink);
        let is_dark = ground.r + ground.g + ground.b < ink.r + ink.g + ink.b;
        let (most, faint) = match (is_plain, is_dark) {
            (false, _) => (accent, 0.5),
            (true, true) => (blend(ground, ink, 0.74), 0.78),
            (true, false) => (blend(ground, ink, 0.86), 0.78),
        };
        let drifting = |(falls, colour): (Falls, Rgba)| match falls {
            Falls::Embers => (falls, shown(HOT)),
            _ => (falls, shown(blend(colour, WHITE, 0.62))),
        };
        let thrown = falls.map_or((Falls::Dust, most), |(falls, colour)| {
            (falls, blend(colour, WHITE, 0.45))
        });
        Self {
            least: shown(blend(most, ground, faint)),
            most: shown(most),
            dot: if falls.is_some() { 0.22 } else { 0.6 },
            shine: if is_plain { 0.42 } else { 0.2 },
            falls: falls.map(drifting),
            sparks: (thrown.0, shown(thrown.1)),
        }
    }
}

/// How much is seen of what is at `x` and `y` in a pill `tall` high: all of it, but near the round
/// end it begins with, where it goes as it comes to the edge.
fn seen(x: f32, y: f32, tall: f32) -> f32 {
    let round = tall / 2.0;
    let out = (round - x).max(0.0);
    let inside = ((round - out.hypot(y - round)) / EDGE).clamp(0.0, 1.0);
    let near = (out / EDGE).min(1.0);
    1.0 - near * (1.0 - inside)
}

/// One scale being drawn.
struct Scale<'a> {
    painter: &'a RowPainter<'a>,
    glide: &'a Glide,
    inks: Inks,
    /// The pill, and its first step's left edge, width and middle, in points of the panel.
    track: Bounds<Pixels>,
    left: f32,
    wide: f32,
    tall: f32,
    middle: f32,
    steps: usize,
    is_lit: bool,
}

impl Scale<'_> {
    fn x_of(&self, step: usize) -> f32 {
        let scale = (f64::from(self.left), f64::from(self.wide));
        layout::step_x(scale, self.steps, step) as f32
    }

    /// The handle's middle.
    fn handle(&self) -> f32 {
        let run = self.wide - layout::HANDLE as f32;
        self.left + layout::HANDLE as f32 / 2.0 + run * self.glide.along() as f32
    }

    fn draw(&self, window: &mut Window) {
        let rail = if self.is_lit { 0.2 } else { 0.13 };
        let round = self.tall / 2.0;
        let rail = mixed(Token::Foreground, rail);
        self.painter.fill(window, self.track, rail, round);
        if self.glide.is_on() {
            self.fill(window);
        }
        self.dots(window);
        if self.glide.is_on() {
            self.sparks(window);
            self.knob(window);
        }
    }

    /// The part up to the handle, and what drifts in it.
    fn fill(&self, window: &mut Window) {
        let (pose, handle) = (&self.painter.pose, self.handle());
        let filled = crate::core::frame(
            self.left,
            self.middle - self.tall / 2.0,
            handle + self.tall / 2.0 - self.left,
            self.tall,
        );
        let glow = self.glide.glow() as f32;
        if glow > 0.0 {
            let light = pose.color(self.inks.most.alpha(0.75 * glow));
            self.shadow(window, filled, light, (0.0, 7.0));
        }
        let ends = [(self.inks.least, 0.0), (self.inks.most, 1.0)];
        self.wash(window, filled, ends);
        // The handle covers the rest of it.
        let inside = crate::core::frame(
            self.left,
            self.middle - self.tall / 2.0,
            handle - self.left,
            self.tall,
        );
        let mask = ContentMask {
            bounds: pose.rect(inside),
        };
        window.with_content_mask(Some(mask), |window| {
            if let Some((falls, ink)) = self.inks.falls {
                self.drift(window, falls, ink);
            }
            self.shine(window, filled);
        });
    }

    /// Fills a pill from one colour to another between two shares of its width.
    fn wash(&self, window: &mut Window, pill: Bounds<Pixels>, ends: [(Hsla, f32); 2]) {
        let pose = &self.painter.pose;
        let [from, to] = ends.map(|(ink, at)| linear_color_stop(pose.color(ink), at));
        let wash: Background = linear_gradient(90.0, from, to);
        let round = px(pose.length(self.tall / 2.0));
        window.paint_quad(gpui::fill(pose.rect(pill), wash).corner_radii(round));
    }

    /// Draws the shadow or glow of a pill, `down` from it and spread by `blur`, which is what CSS
    /// gives half of.
    fn shadow(
        &self,
        window: &mut Window,
        of: Bounds<Pixels>,
        color: Hsla,
        (down, blur): (f32, f32),
    ) {
        let pose = &self.painter.pose;
        let shadow = BoxShadow {
            color,
            offset: point(px(0.0), px(pose.length(down))),
            blur_radius: px(pose.length(blur)),
            spread_radius: px(0.0),
            inset: false,
        };
        let round = pose.length(f32::from(of.size.height) / 2.0);
        window.paint_drop_shadows(pose.rect(of), Corners::all(px(round)), &[shadow]);
    }

    fn drift(&self, window: &mut Window, falls: Falls, ink: Hsla) {
        let end = f64::from(self.handle() - self.left);
        let size = (f64::from(self.wide), f64::from(self.tall));
        for piece in self.glide.drift(falls, size).filter(|it| it.x < end) {
            let seen = seen(piece.x as f32, piece.y as f32, self.tall);
            let ink = ink.alpha(piece.strength as f32 * seen);
            let from = (self.left, self.middle - self.tall / 2.0);
            self.piece(window, falls, piece, from, ink);
        }
    }

    /// The light that passes over the `filled` part, brightest in its middle.
    fn shine(&self, window: &mut Window, filled: Bounds<Pixels>) {
        let Some((at, share)) = self.glide.shine(f64::from(self.wide)) else {
            return;
        };
        let (clear, bright) = (
            gpui::white().alpha(0.0),
            gpui::white().alpha(self.inks.shine * share as f32),
        );
        let (at, half) = (at as f32, SHINE as f32 / 2.0);
        let across = f32::from(filled.size.width);
        let shown = self.painter.pose.rect(filled);
        // The two halves meet between two pixels of the screen, or one would have both.
        let pixels = window.scale_factor();
        let middle = f32::from(self.painter.pose.place(self.left + at + half, 0.0).x);
        let middle = px((middle * pixels).round() / pixels);
        let (mut before, mut after) = (shown, shown);
        before.size.width = middle - shown.left();
        after.origin.x = middle;
        after.size.width = shown.right() - middle;
        for (bounds, at, from, to) in [
            (before, at, clear, bright),
            (after, at + half, bright, clear),
        ] {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                let ends = [(from, at / across), (to, (at + half) / across)];
                self.wash(window, filled, ends);
            });
        }
    }

    /// A dot for each step, on the filled part and ahead of it.
    fn dots(&self, window: &mut Window) {
        let handle = self.glide.is_on().then(|| self.handle());
        for step in 0..self.steps {
            let x = self.x_of(step);
            let swell = self.glide.swell(step) as f32;
            let ink = if handle.is_some_and(|handle| x < handle) {
                gpui::white().alpha((self.inks.dot + 0.7 * swell).min(1.0))
            } else {
                mixed(Token::Foreground, 0.34)
            };
            self.round(window, (x, self.middle), DOT + SWELL * swell, ink);
        }
    }

    /// Fills a circle.
    fn round(&self, window: &mut Window, (x, y): (f32, f32), radius: f32, ink: Hsla) {
        let across = 2.0 * radius;
        let frame = crate::core::frame(x - radius, y - radius, across, across);
        self.painter.fill(window, frame, ink, radius);
    }

    fn sparks(&self, window: &mut Window) {
        let (falls, ink) = self.inks.sparks;
        let room = crate::core::inset(self.track, -ROOM, -ROOM);
        let bounds = self.painter.pose.rect(room);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for piece in self.glide.burst() {
                let ink = ink.alpha(piece.strength as f32);
                self.piece(window, falls, piece, (self.handle(), self.middle), ink);
            }
        });
    }

    fn knob(&self, window: &mut Window) {
        let lit = if self.is_lit { LIT } else { 0.0 };
        let held = self.glide.held() as f32;
        let radius = self.tall / 2.0 + PROUD + (HELD * held).max(lit);
        let longer = self.glide.stretch() as f32;
        let (across, high) = (
            2.0 * radius * (1.0 + longer),
            2.0 * radius * (1.0 - 0.6 * longer),
        );
        let frame = crate::core::frame(
            self.handle() - across / 2.0,
            self.middle - high / 2.0,
            across,
            high,
        );
        let shade = self.painter.pose.color(gpui::black().alpha(0.38));
        self.shadow(window, frame, shade, (1.0, 2.5));
        self.painter
            .fill(window, frame, gpui::white(), high.min(across) / 2.0);
    }

    /// Draws one piece of `falls`, its place measured `from` a point of the panel.
    fn piece(&self, window: &mut Window, falls: Falls, piece: Piece, from: (f32, f32), ink: Hsla) {
        if ink.a < 0.01 {
            return;
        }
        let size = piece.size as f32;
        let (x, y) = (from.0 + piece.x as f32, from.1 + piece.y as f32);
        let radius = match falls {
            Falls::Petals => return self.petal(window, (x, y), (size, piece.turn as f32), ink),
            Falls::Rain => return self.drop(window, (x, y), size, ink),
            Falls::Snow => 0.9 + 1.3 * size,
            Falls::Embers => 0.8 + 1.5 * size,
            Falls::Dust => 0.5 + 1.1 * size,
        };
        self.round(window, (x, y), radius, ink);
    }

    /// A petal with its notch, turned as it falls, so it shows wide and narrow by turns.
    fn petal(&self, window: &mut Window, (x, y): (f32, f32), (size, turn): (f32, f32), ink: Hsla) {
        let long = 3.4 + 2.6 * size;
        let wide = long * (0.35 + 0.3 * (turn * 1.7).sin().abs());
        let (sin, cos) = turn.sin_cos();
        let pose = &self.painter.pose;
        let at = |along: f32, off: f32| {
            let (along, off) = (along * long, off * wide);
            pose.place(x + along * cos - off * sin, y + along * sin + off * cos)
        };
        let mut path = PathBuilder::fill();
        path.move_to(at(-1.0, 0.0));
        path.curve_to(at(1.0, -0.25), at(-0.1, -1.5));
        path.line_to(at(0.72, 0.0));
        path.line_to(at(1.0, 0.25));
        path.curve_to(at(-1.0, 0.0), at(-0.1, 1.5));
        if let Ok(path) = path.build() {
            window.paint_path(path, pose.color(ink));
        }
    }

    /// A drop of rain, slanting as it falls.
    fn drop(&self, window: &mut Window, (x, y): (f32, f32), size: f32, ink: Hsla) {
        let pose = &self.painter.pose;
        let mut path = PathBuilder::stroke(px(pose.length(1.0)));
        path.move_to(pose.place(x, y));
        path.line_to(pose.place(x - 2.0, y + 6.0 + 4.0 * size));
        if let Ok(path) = path.build() {
            window.paint_path(path, pose.color(ink));
        }
    }
}

impl RowPainter<'_> {
    /// Draws the scale of a row that is slid, and over its far end what it is at.
    pub(super) fn draw_slide(
        &self,
        window: &mut Window,
        cx: &mut App,
        drawn: &DrawnRow,
        is_lit: bool,
    ) {
        let (Some(slide), Some(glide)) = (&drawn.entry.slide, &drawn.row.glide) else {
            return;
        };
        let track = drawn.place.track;
        let scale = Scale {
            painter: self,
            glide,
            inks: Inks::read(),
            track,
            left: f32::from(track.origin.x),
            wide: f32::from(track.size.width),
            tall: f32::from(track.size.height),
            middle: f32::from(track.center().y),
            steps: slide.steps.len(),
            is_lit,
        };
        scale.draw(window);
        self.draw_step(window, cx, slide.now(), drawn);
    }

    /// The name of the step it is at, which rolls into its line as it changes.
    fn draw_step(&self, window: &mut Window, cx: &mut App, name: &str, drawn: &DrawnRow) {
        let (line, face) = (drawn.place.keys, drawn.place.keys_face);
        let (down, shows) = drawn
            .row
            .glide
            .as_ref()
            .map_or((0.0, 1.0), |glide| glide.roll());
        let spare = f32::from(line.size.width) - crate::text::width(name, face);
        let frame = crate::core::offset(line, spare.max(0.0), down as f32);
        let ink = color(Token::Primary);
        let ink = ink.alpha(ink.a * drawn.fade * shows as f32);
        let bounds = self.pose.rect(line);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.draw_words(window, cx, name, face, ink, frame);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Rgba = Rgba {
        r: 0.93,
        g: 0.93,
        b: 0.94,
        a: 1.0,
    };
    const GROUND: Rgba = Rgba {
        r: 0.07,
        g: 0.07,
        b: 0.07,
        a: 1.0,
    };
    const CORAL: Rgba = Rgba {
        r: 0.91,
        g: 0.44,
        b: 0.36,
        a: 1.0,
    };

    #[test]
    fn a_theme_of_its_own_colour_fills_with_it_and_a_plain_one_never_with_white() {
        let coral = Inks::of(CORAL, INK, GROUND, Some((Falls::Petals, CORAL)));
        assert_eq!(coral.most, shown(CORAL));
        assert!(coral.falls.is_some_and(|(_, ink)| ink != coral.most));
        // The handle is white, so it is seen on either.
        for (ink, ground) in [(INK, GROUND), (GROUND, INK)] {
            let plain = Inks::of(ink, ink, ground, None);
            assert!(plain.most.l < 0.8, "{:?}", plain.most);
            assert!(plain.falls.is_none());
        }
    }

    #[test]
    fn what_drifts_goes_at_the_round_end_and_is_whole_everywhere_else() {
        for y in [0.0, 14.0, 28.0] {
            assert_eq!(seen(14.0, y, 28.0), 1.0);
            assert_eq!(seen(100.0, y, 28.0), 1.0);
        }
        assert_eq!(seen(0.0, 0.0, 28.0), 0.0);
        assert_eq!(seen(0.0, 14.0, 28.0), 0.0);
        assert_eq!(seen(6.0, 14.0, 28.0), 1.0);
        // It comes and goes softly along any line.
        for y in [1.0, 5.0, 14.0, 27.0] {
            for x in 0..200 {
                let (one, next) = (x as f32 / 10.0, (x + 1) as f32 / 10.0);
                let apart = (seen(one, y, 28.0) - seen(next, y, 28.0)).abs();
                assert!(apart < 0.12, "{one} {y}: {apart}");
            }
        }
    }
}
