//! The window in miniature, for the themes' tiles (ADR-0027): the person's own workspace, as it
//! stood when they opened the themes, in the colours, the painting and the glass of each.
//!
//! A theme changes no layout, so one look at the window serves every tile. `take` reads back the
//! frame the window last drew, before the themes cover it, and where its panes were. Each pixel
//! is then sorted by what it is made of (`sorted`): so much text, so much accent, so much of a
//! colour of its own. A tile lays the panes over its theme's painting and pours its colours into
//! those shares (`Shot::painted`). The window draws one frame for it, without the menu that opened
//! the themes, and nothing leaves the computer or is written down.
//!
//! Live pages (Home's widgets, an HTML file) are WebKit's and not in the frame. Their pictures
//! come a moment later and are laid under it, and the tiles are painted once more.

use crate::hosted::Picture;
use crate::platform::Pixels as Read;
use crate::scene::Laid;
use crate::theme::{Token, color};
use gpui::{App, Bounds, Hsla, Pixels, Rgba, Window, px};
use northroom_core::Relock;
use northroom_core::scene::{MOST_LEVEL, Pressed};
use northroom_core::skin::glass::Glass;
use northroom_core::theme::{Oklch, Theme, oklch_to_srgb8};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// How tall a window is for its width where none has been seen, and the most and the least a
/// tile follows one.
const SHAPE: f32 = 0.625;
const SHAPES: std::ops::RangeInclusive<f32> = 0.5..=0.75;
/// The frame is sorted at this many pixels across: enough that two colours that touch are still
/// told apart, and a fifth of the work of the whole of it.
const SORTED_AT: usize = 1200;
/// A colour this near the line from the ground to the text is text, and one this near the line
/// to one of the theme's other colours is that. Red, green and blue go from 0 to 1.
const NEAR_TEXT: f32 = 0.12;
const NEAR_KEY: f32 = 0.10;
/// Letters at this size are a few grey pixels, so they are laid on a little stronger.
const INK: f32 = 1.25;
/// Glass that blurs all it can is drawn from a copy this many cells across, about what the scene
/// blurs over, and from one twice as large for each step less (`scene.wgsl`).
const FROST: usize = 80;

type Colour = [f32; 3];

/// The theme's colours that are not text: the accent, the filled buttons, a session that needs
/// the person and one that has finished.
const KEYS: usize = 4;
/// A sorted pixel's bytes: how much text, how much of each of the `KEYS`, then a colour of its
/// own, multiplied by its opacity, and that opacity.
const SHARES: usize = 1 + KEYS + 4;

/// The colours the frame was drawn in.
#[derive(Clone, Copy)]
struct Inks {
    ground: Colour,
    text: Colour,
    keys: [Colour; KEYS],
}

/// What the window looked like, sorted.
pub struct Shot {
    width: usize,
    height: usize,
    shares: Vec<u8>,
    panes: Vec<Laid>,
    /// The glass they were laid by.
    by: Glass,
    /// It was drawn over a scene, so its panes were clear and are not in the frame.
    glass: bool,
    /// The window's width in points.
    points: f32,
    /// Which shot this is, for what is made of it.
    pub version: u64,
    /// `shares` at the size last asked for: every tile asks for the same.
    sized: Mutex<Option<(usize, Arc<Vec<u8>>)>>,
}

/// The window's shot, as far as it has come.
#[derive(Clone)]
pub enum Now {
    /// None was taken: the themes were open as the app started, or frames can't be read here.
    Nothing,
    /// On its way, a few hundredths of a second.
    Coming,
    Here(Arc<Shot>),
}

struct State {
    now: Now,
    shape: f32,
    /// The shot asked for last. An earlier one that comes after it is dropped.
    asked: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    now: Now::Nothing,
    shape: SHAPE,
    asked: 0,
});
static VERSIONS: AtomicU64 = AtomicU64::new(0);

pub fn now() -> Now {
    STATE.relock().now.clone()
}

/// How tall a tile is for its width: the window's own shape.
pub fn shape() -> f32 {
    STATE.relock().shape
}

/// The window's last frame as read back, not yet sorted.
pub struct Taken {
    asked: u64,
    image: image::RgbaImage,
    scale: f32,
    inks: Inks,
    panes: Vec<Laid>,
    by: Glass,
    glass: bool,
}

/// Reads back the frame `window` drew last. Call before the next one is drawn, on the UI thread.
/// `None` where there is no frame to read or none can be.
pub fn take(window: &mut Window) -> Option<Taken> {
    let (panes, by) = crate::scene::last_laid();
    let image = (!panes.is_empty() && crate::layer::readable())
        .then(|| window.render_to_image().ok())
        .flatten()
        .filter(|image| image.width() > 0 && image.height() > 0);
    let mut state = STATE.relock();
    state.asked += 1;
    let Some(mut image) = image else {
        state.now = Now::Nothing;
        return None;
    };
    let shape = image.height() as f32 / image.width() as f32;
    state.shape = shape.clamp(*SHAPES.start(), *SHAPES.end());
    state.now = Now::Coming;
    let asked = state.asked;
    drop(state);
    let scale = window.scale_factor();
    crate::hosted::fill_holes(&mut image, scale);
    let ink = |token| rgb(color(token));
    Some(Taken {
        asked,
        scale,
        inks: Inks {
            ground: ink(Token::Background),
            text: ink(Token::Foreground),
            keys: [
                Token::Primary,
                Token::Cta,
                Token::StatusWarning,
                Token::StatusSuccess,
            ]
            .map(ink),
        },
        panes,
        by,
        glass: crate::scene::live(),
        image,
    })
}

fn rgb(color: Hsla) -> Colour {
    let color: Rgba = color.into();
    [color.r, color.g, color.b]
}

impl Taken {
    /// Sorts the shot off the UI thread and shows it, then once more with the live `pages` in
    /// it, each with where it stood in window points.
    pub fn show(
        self,
        pages: impl Future<Output = Vec<(Bounds<Pixels>, Picture)>> + 'static,
        cx: &App,
    ) {
        let work = cx.background_executor().clone();
        cx.spawn(async move |_| {
            let frame = work
                .spawn(async move {
                    let frame = self.smaller();
                    frame.publish();
                    frame
                })
                .await;
            let pages = pages.await;
            if !pages.is_empty() {
                work.spawn(async move { frame.over(&pages).publish() })
                    .await;
            }
        })
        .detach();
    }

    fn smaller(self) -> Frame {
        let (wide, tall) = (self.image.width() as usize, self.image.height() as usize);
        let width = wide.min(SORTED_AT);
        let height = (tall * width).div_ceil(wide);
        let whole = Area::whole(wide, tall);
        Frame {
            asked: self.asked,
            width,
            height,
            rgba: resampled::<4>(self.image.as_raw(), wide, whole, (width, height)),
            points: wide as f32 / self.scale,
            inks: self.inks,
            panes: self.panes,
            by: self.by,
            glass: self.glass,
        }
    }
}

/// The frame made smaller, its colours multiplied by their opacity, from 0 to 1.
struct Frame {
    asked: u64,
    width: usize,
    height: usize,
    rgba: Vec<[f32; 4]>,
    points: f32,
    inks: Inks,
    panes: Vec<Laid>,
    by: Glass,
    glass: bool,
}

impl Frame {
    /// The frame with the live `pages` under it, where it is clear.
    fn over(mut self, pages: &[(Bounds<Pixels>, Picture)]) -> Self {
        for (stands, picture) in pages {
            self.lay(*stands, picture);
        }
        self
    }

    fn lay(&mut self, at: Bounds<Pixels>, picture: &Picture) {
        let scale = self.width as f32 / self.points;
        let whole = |points: Pixels| (f32::from(points) * scale).round().max(0.0) as usize;
        let (left, top) = (whole(at.left()), whole(at.top()));
        let (width, height) = (whole(at.size.width), whole(at.size.height));
        let (wide, tall) = (picture.width as usize, picture.height as usize);
        if width == 0 || height == 0 || wide == 0 || tall == 0 {
            return;
        }
        let mut rgb = picture.rgb.clone();
        crate::display::convert(&mut rgb, picture.width, picture.height, 3, [0, 1, 2]);
        let opaque = |at: usize| picture.alpha.as_ref().map_or(255, |alpha| alpha[at]);
        let rgba: Vec<u8> = (rgb.as_chunks::<3>().0.iter().enumerate())
            .flat_map(|(at, &[r, g, b])| [r, g, b, opaque(at)])
            .collect();
        let page = resampled::<4>(&rgba, wide, Area::whole(wide, tall), (width, height));
        for y in top..(top + height).min(self.height) {
            for x in left..(left + width).min(self.width) {
                let over = &mut self.rgba[y * self.width + x];
                let under = page[(y - top) * width + x - left];
                let clear = 1.0 - over[3];
                for (over, under) in over.iter_mut().zip(under) {
                    *over += under * clear;
                }
            }
        }
    }

    /// Sorts the frame and shows it, unless another was asked for since.
    fn publish(&self) {
        let shot = Shot {
            width: self.width,
            height: self.height,
            shares: (self.rgba.iter())
                .flat_map(|pixel| sorted(*pixel, &self.inks))
                .collect(),
            panes: self.panes.clone(),
            by: self.by,
            glass: self.glass,
            points: self.points,
            version: VERSIONS.fetch_add(1, Ordering::Relaxed) + 1,
            sized: Mutex::new(None),
        };
        let mut state = STATE.relock();
        if state.asked == self.asked {
            state.now = Now::Here(Arc::new(shot));
            drop(state);
            crate::wake::wake();
        }
    }
}

/// How far along the line from `from` to `to` the colour nearest to `at` is, 0 to 1, and how far
/// `at` is from it.
fn along(from: Colour, to: Colour, at: Colour) -> (f32, f32) {
    let way = [0, 1, 2].map(|part| to[part] - from[part]);
    let gone = [0, 1, 2].map(|part| at[part] - from[part]);
    let dot = |a: Colour, b: Colour| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let long = dot(way, way);
    let share = if long > 0.0 {
        (dot(gone, way) / long).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let off = [0, 1, 2].map(|part| gone[part] - way[part] * share);
    (share, dot(off, off).sqrt())
}

/// What the pixel `[r, g, b, a]`, multiplied by its opacity, is made of. Text at any strength,
/// a border, a panel a shade off the ground: all lie on the line from the ground to the text.
fn sorted([r, g, b, a]: [f32; 4], inks: &Inks) -> [u8; SHARES] {
    let mut shares = [0; SHARES];
    let byte = |value: f32| (value * 255.0).round().clamp(0.0, 255.0) as u8;
    if a < 1.0 / 255.0 {
        return shares;
    }
    let colour = [r / a, g / a, b / a];
    let (text, off) = along(inks.ground, inks.text, colour);
    if off <= NEAR_TEXT {
        shares[0] = byte(text * a);
        return shares;
    }
    let nearest = (inks.keys.iter())
        .map(|key| along(inks.ground, *key, colour))
        .enumerate()
        .min_by(|(_, one), (_, other)| one.1.total_cmp(&other.1));
    match nearest {
        Some((key, (share, off))) if off <= NEAR_KEY => shares[1 + key] = byte(share * a),
        _ => {
            for (at, own) in [r, g, b, a].into_iter().enumerate() {
                shares[1 + KEYS + at] = byte(own);
            }
        }
    }
    shares
}

// MARK: Painting

/// A theme's colours in the window's colour space.
struct Paints {
    ground: Colour,
    surface: Colour,
    text: Colour,
    keys: [Colour; KEYS],
    /// The light on a pane's rim and how bright, as `scene::lay` has it.
    rim: [f32; 4],
}

impl Paints {
    fn of(theme: &Theme) -> Self {
        let stated: [Oklch; 8] = [
            theme.background,
            theme.surface,
            theme.foreground,
            theme.primary,
            theme.cta,
            theme.statuses.needs_you,
            theme.statuses.finished,
            theme.popover,
        ];
        let mut bytes: Vec<u8> = stated.into_iter().flat_map(oklch_to_srgb8).collect();
        crate::display::convert(&mut bytes, stated.len() as u32, 1, 3, [0, 1, 2]);
        let at = |index: usize| [0, 1, 2].map(|part| f32::from(bytes[index * 3 + part]) / 255.0);
        Self {
            ground: at(0),
            surface: at(1),
            text: at(2),
            keys: [at(3), at(4), at(5), at(6)],
            rim: northroom_core::scene::rim(at(0), at(2), at(7)),
        }
    }
}

fn mix(under: &mut Colour, over: Colour, share: f32) {
    for (under, over) in under.iter_mut().zip(over) {
        *under += (over - *under) * share;
    }
}

impl Shot {
    /// How tall the window is at `width` pixels across.
    fn tall(&self, width: usize) -> usize {
        ((self.height * width) as f32 / self.width as f32)
            .round()
            .max(1.0) as usize
    }

    /// The window `width` pixels across in the colours of `theme`, over `picture` when it has one
    /// (in the window's colour space), through `glass`. For a thread of its own.
    pub fn painted(
        &self,
        theme: &Theme,
        picture: Option<&Read>,
        glass: &Glass,
        width: usize,
    ) -> Read {
        let height = self.tall(width);
        let paints = Paints::of(theme);
        let mut canvas = match picture {
            Some(picture) => covering(picture, width, height),
            None => vec![paints.ground; width * height],
        };
        match (picture, &theme.veil) {
            (Some(_), Some(veil)) => {
                let sharp = canvas.clone();
                for pixel in &mut canvas {
                    mix(pixel, paints.ground, veil.scene as f32);
                }
                let veiled = |mut seen: Colour| {
                    mix(&mut seen, paints.ground, veil.alpha as f32);
                    seen
                };
                if veil.glass {
                    let ([r, g, b], holds) = (paints.ground, theme.glass_holds());
                    let tint = [r, g, b, veil.alpha as f32];
                    let as_glass =
                        |seen: Colour| northroom_core::scene::as_glass(seen, holds, tint);
                    let blur = glass.blur as f32 / 100.0;
                    let frost = Frost::of(&sharp, (width, height), blur, as_glass);
                    let seen = |x: f32, y: f32| veiled(frost.at(x, y));
                    self.lay_glass(&mut canvas, width, &paints, glass, seen);
                } else {
                    self.each_pane(&mut canvas, width, glass, 1.0, |pixel, (x, y), away, _| {
                        let under = sharp[y as usize * width + x as usize];
                        mix(pixel, veiled(under), (0.5 - away).clamp(0.0, 1.0));
                    });
                }
            }
            // A frame drawn without a scene has its panels in it.
            _ if self.glass => self.lay_panels(&mut canvas, width, &paints),
            _ => {}
        }
        self.pour(&mut canvas, width, &paints);
        let bgra = (canvas.iter())
            .flat_map(|[r, g, b]| {
                [*b, *g, *r, 1.0].map(|part| (part * 255.0).round().clamp(0.0, 255.0) as u8)
            })
            .collect();
        Read {
            width: width as u32,
            height: height as u32,
            bgra,
        }
    }

    /// Every pane and what is round it, back to front: `draw` gets the canvas's pixel, where it
    /// is, and how far outside the pane that is in pixels (less than nothing inside).
    fn each_pane(
        &self,
        canvas: &mut [Colour],
        width: usize,
        glass: &Glass,
        reach: f32,
        mut draw: impl FnMut(&mut Colour, (f32, f32), f32, &Placed),
    ) {
        let height = canvas.len() / width;
        for pane in &self.panes {
            let pane = self.placed(pane, glass, width);
            let span = |from: f32, to: f32, most: usize| {
                (from - reach).max(0.0) as usize..((to + reach).ceil().max(0.0) as usize).min(most)
            };
            for y in span(pane.top, pane.top + pane.height, height) {
                for x in span(pane.left, pane.left + pane.width, width) {
                    let at = (x as f32 + 0.5, y as f32 + 0.5);
                    draw(&mut canvas[y * width + x], at, pane.outside(at), &pane);
                }
            }
        }
    }

    /// Where `pane` is on a canvas `width` across, as `glass` has it.
    fn placed(&self, pane: &Laid, glass: &Glass, width: usize) -> Placed {
        let tall = self.points * self.height as f32 / self.width as f32;
        let whole = gpui::size(px(self.points), px(tall));
        let (frame, radius) = pane.in_glass(whole, &self.by, glass);
        Placed::of(frame, radius, width as f32 / self.points)
    }

    /// The panes as `scene.wgsl` draws them: a soft shadow, the frosted picture under the
    /// theme's tint, and light on the top edge.
    fn lay_glass(
        &self,
        canvas: &mut [Colour],
        width: usize,
        paints: &Paints,
        glass: &Glass,
        behind: impl Fn(f32, f32) -> Colour,
    ) {
        let point = width as f32 / self.points;
        let [r, g, b, bright] = paints.rim;
        let light = [r, g, b];
        let shadow = 0.30 * Pressed::from(glass).shadow;
        let reach = 26.0 * point;
        self.each_pane(canvas, width, glass, reach, |pixel, (x, y), away, pane| {
            let inside = (0.5 - away).clamp(0.0, 1.0);
            let shade = shadow * (1.0 - inside) * (-away.max(0.0) / point * 0.16).exp();
            for part in pixel.iter_mut() {
                *part *= 1.0 - shade;
            }
            if inside > 0.0 {
                let mut seen = behind(x, y);
                let down = ((y - pane.top) / pane.height).clamp(0.0, 1.0);
                let rim = (1.0 - (away + 0.5).abs()).max(0.0) * (1.0 - 0.72 * down) * 0.6;
                for (part, light) in seen.iter_mut().zip(light) {
                    *part += light * bright * rim;
                }
                mix(pixel, seen, inside);
            }
        });
    }

    /// The panes of a theme with no picture: a shade off the ground, with a line round them.
    fn lay_panels(&self, canvas: &mut [Colour], width: usize, paints: &Paints) {
        // A theme with no picture has no glass, so they are as they were laid.
        self.each_pane(canvas, width, &self.by, 1.0, |pixel, _, away, _| {
            mix(pixel, paints.surface, (0.5 - away).clamp(0.0, 1.0));
            mix(
                pixel,
                paints.text,
                (1.0 - (away + 0.5).abs()).max(0.0) * 0.12,
            );
        });
    }

    /// Lays the frame's own marks over the canvas, each share in the theme's colour for it.
    fn pour(&self, canvas: &mut [Colour], width: usize, paints: &Paints) {
        let shares = self.sized(width);
        for (pixel, shares) in canvas.iter_mut().zip(shares.as_chunks::<SHARES>().0) {
            let share = |at: usize| f32::from(shares[at]) / 255.0;
            let clear = 1.0 - share(SHARES - 1);
            for (part, pixel) in pixel.iter_mut().enumerate() {
                *pixel = *pixel * clear + share(1 + KEYS + part);
            }
            mix(pixel, paints.text, (share(0) * INK).min(1.0));
            for (key, paint) in paints.keys.iter().enumerate() {
                mix(pixel, *paint, share(1 + key));
            }
        }
    }

    /// The sorted pixels at `width` across. Every tile is as wide, so it is worked out once.
    fn sized(&self, width: usize) -> Arc<Vec<u8>> {
        let mut sized = self.sized.relock();
        if let Some((at, shares)) = sized.as_ref()
            && *at == width
        {
            return shares.clone();
        }
        let whole = Area::whole(self.width, self.height);
        let to = (width, self.tall(width));
        let shares = resampled::<SHARES>(&self.shares, self.width, whole, to);
        let bytes = (shares.iter().flatten()).map(|share| (share * 255.0).round() as u8);
        let shares = Arc::new(bytes.collect::<Vec<u8>>());
        *sized = Some((width, shares.clone()));
        shares
    }
}

/// A pane where it is on a canvas, in pixels.
struct Placed {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
}

impl Placed {
    /// A pane at `frame`, on a canvas with `scale` pixels to a point.
    fn of(frame: Bounds<Pixels>, radius: f32, scale: f32) -> Self {
        let pixels = |points: Pixels| f32::from(points) * scale;
        let (width, height) = (pixels(frame.size.width), pixels(frame.size.height));
        Self {
            left: pixels(frame.left()),
            top: pixels(frame.top()),
            width,
            height,
            radius: (radius * scale).min(width / 2.0).min(height / 2.0),
        }
    }

    /// How far outside its edge a point is, less than nothing inside.
    fn outside(&self, (x, y): (f32, f32)) -> f32 {
        let beyond = |at: f32, from: f32, long: f32| {
            (at - from - long / 2.0).abs() - (long / 2.0 - self.radius)
        };
        let (x, y) = (
            beyond(x, self.left, self.width),
            beyond(y, self.top, self.height),
        );
        x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - self.radius
    }
}

/// `picture` filling `width` × `height`, its middle in sight, as the scene shows it.
fn covering(picture: &Read, width: usize, height: usize) -> Vec<Colour> {
    let (wide, tall) = (picture.width as f32, picture.height as f32);
    let scale = (width as f32 / wide).max(height as f32 / tall);
    let (seen_wide, seen_tall) = (width as f32 / scale, height as f32 / scale);
    let area = Area {
        left: (wide - seen_wide) / 2.0,
        top: (tall - seen_tall) / 2.0,
        width: seen_wide,
        height: seen_tall,
    };
    let across = picture.width as usize;
    resampled::<4>(&picture.bgra, across, area, (width, height))
        .into_iter()
        .map(|[b, g, r, _]| [r, g, b])
        .collect()
}

/// The picture behind the glass, so small that one cell is what the glass blurs over.
struct Frost {
    cells: Vec<Colour>,
    across: usize,
    down: usize,
    /// Cells to a pixel.
    scale: (f32, f32),
}

impl Frost {
    /// `canvas`, blurred by `blur` of the most there is, each cell as the glass has it
    /// (`as_glass`).
    fn of(
        canvas: &[Colour],
        (width, height): (usize, usize),
        blur: f32,
        as_glass: impl Fn(Colour) -> Colour,
    ) -> Self {
        let cells = (FROST as f32 * (MOST_LEVEL * (1.0 - blur)).exp2()) as usize;
        let across = cells.min(width);
        let down = (across * height).div_ceil(width).max(1);
        if cells > width {
            // Sharper than a tile has pixels for.
            return Self {
                cells: canvas.iter().map(|seen| as_glass(*seen)).collect(),
                across,
                down,
                scale: (1.0, 1.0),
            };
        }
        let bytes: Vec<u8> = (canvas.iter().flatten())
            .map(|part| (part * 255.0).round() as u8)
            .collect();
        let whole = Area::whole(width, height);
        let cells = resampled::<3>(&bytes, width, whole, (across, down));
        // Each cell with some of those round it, so none shows as a square.
        let near = |at: usize, by: isize, most: usize| at.saturating_add_signed(by).min(most - 1);
        let soft = (0..across * down)
            .map(|at| {
                let (x, y) = (at % across, at / across);
                let mut sum = [0.0; 3];
                for (over, down_by) in [(1.0, -1), (2.0, 0), (1.0, 1)] {
                    for (beside, across_by) in [(1.0, -1), (2.0, 0), (1.0, 1)] {
                        let cell = near(y, down_by, down) * across + near(x, across_by, across);
                        for (sum, part) in sum.iter_mut().zip(cells[cell]) {
                            *sum += part * over * beside / 16.0;
                        }
                    }
                }
                as_glass(sum)
            })
            .collect();
        Self {
            cells: soft,
            across,
            down,
            scale: (across as f32 / width as f32, down as f32 / height as f32),
        }
    }

    /// The frost at a pixel of the canvas, between the four cells nearest it.
    fn at(&self, x: f32, y: f32) -> Colour {
        let place = |at: f32, scale: f32, most: usize| {
            let at = (at * scale - 0.5).clamp(0.0, (most - 1) as f32);
            (at as usize, (at as usize + 1).min(most - 1), at.fract())
        };
        let (left, right, across) = place(x, self.scale.0, self.across);
        let (top, foot, down) = place(y, self.scale.1, self.down);
        let row = |y: usize| {
            let mut cell = self.cells[y * self.across + left];
            mix(&mut cell, self.cells[y * self.across + right], across);
            cell
        };
        let mut seen = row(top);
        mix(&mut seen, row(foot), down);
        seen
    }
}

// MARK: Making a picture smaller

/// A part of a picture, in its pixels.
#[derive(Clone, Copy)]
struct Area {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl Area {
    fn whole(width: usize, height: usize) -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            width: width as f32,
            height: height as f32,
        }
    }
}

/// For each of `to` pixels, the first of `most` it covers and how much of it each one is.
fn covers(from: f32, long: f32, most: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let step = long / to as f32;
    (0..to)
        .map(|at| {
            let start = (from + at as f32 * step).clamp(0.0, most as f32 - 1.0);
            let end = (start + step).min(most as f32);
            let first = start as usize;
            let last = (end.ceil() as usize).clamp(first + 1, most);
            let mut weights: Vec<f32> = (first..last)
                .map(|cell| (end.min(cell as f32 + 1.0) - start.max(cell as f32)).max(0.0))
                .collect();
            let sum: f32 = weights.iter().sum();
            if sum > 0.0 {
                weights.iter_mut().for_each(|weight| *weight /= sum);
            } else {
                weights[0] = 1.0;
            }
            (first, weights)
        })
        .collect()
}

/// Adds to `sum` each of `pixels` by its weight, all of them by `share`.
fn add<const N: usize>(sum: &mut [f32; N], pixels: &[[u8; N]], weights: &[f32], share: f32) {
    for (pixel, weight) in pixels.iter().zip(weights) {
        for (sum, part) in sum.iter_mut().zip(pixel) {
            *sum += f32::from(*part) * weight * share;
        }
    }
}

/// `area` of a picture `wide` pixels across with `N` bytes to a pixel, at the size `to`: each
/// pixel the mean of what it covers, from 0 to 1.
fn resampled<const N: usize>(
    bytes: &[u8],
    wide: usize,
    area: Area,
    to: (usize, usize),
) -> Vec<[f32; N]> {
    let pixels = bytes.as_chunks::<N>().0;
    let tall = pixels.len() / wide.max(1);
    if wide == 0 || tall == 0 {
        return vec![[0.0; N]; to.0 * to.1];
    }
    let across = covers(area.left, area.width, wide, to.0);
    let mut made = Vec::with_capacity(to.0 * to.1);
    let mut sums = vec![[0.0_f32; N]; to.0];
    for (first, weights) in covers(area.top, area.height, tall, to.1) {
        sums.fill([0.0; N]);
        for (row, down) in (first..).zip(&weights) {
            let row = &pixels[row * wide..][..wide];
            for (sum, (first, weights)) in sums.iter_mut().zip(&across) {
                add(sum, &row[*first..], weights, down / 255.0);
            }
        }
        made.extend_from_slice(&sums);
    }
    made
}

/// How many pixels across a tile's picture is painted for one `wide` points wide: in steps, so a
/// window dragged wider does not paint every tile at every size.
pub fn pixels_for(wide: Pixels, window: &Window) -> usize {
    const STEP: usize = 32;
    let pixels = f32::from(wide.max(px(1.0))) * window.scale_factor();
    (pixels.ceil() as usize).div_ceil(STEP) * STEP
}

#[cfg(test)]
mod tests;
