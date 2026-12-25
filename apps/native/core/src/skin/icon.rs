//! The app's icon as the person has it (ADR-0027): the theme in use, or a picture of their own,
//! always with Northroom's four corners on it, its one bit of branding. The shell reads
//! the pictures with the system's codecs (ADR-0004) and hands their pixels here to be drawn.
//!
//! A painting is wide and what it is of stands to one side, so the icon is cut round its
//! subject (`subject`), which is found and not named by hand: a theme anyone makes has one.

use super::picture::Pixels;
use std::path::PathBuf;
use std::time::SystemTime;

/// The icon's pixels on a side, and the tile's within them: the room Apple's own icons leave
/// round theirs, which the Dock does not add to a picture it is given.
pub const SIDE: usize = 1024;
pub const TILE: usize = 824;
/// The radius of the tile's corners, in shares of its side.
const RADIUS: f32 = 0.2237;
/// The light along the tile's edge, which keeps a dark one apart from a dark Dock.
const EDGE: f32 = 5.0;
const EDGE_LIGHT: f32 = 0.14;
/// The most pixels a picture is read with on its long side. One with a small mark in much empty
/// room would ask for tens of thousands, and a drawing (SVG) is made as large as it is asked for.
const LONGEST: f64 = 4096.0;
/// How much of a painting's height the icon takes, so its subject fills the tile.
const PAINTING: f64 = 0.82;

/// What stands behind the logo, when the icon is not Northroom's own.
#[derive(Clone, Debug, PartialEq)]
pub enum Icon {
    Picture(Picture),
    /// A theme of colours: its background, and the logo in its accent.
    Colours {
        background: [u8; 3],
        ink: [u8; 3],
    },
}

/// The picture an icon is cut from.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub path: PathBuf,
    /// The picture its subject is looked for in: the night's for both of a theme's, which are of
    /// one place, so the icon stays in place as the light changes.
    pub seen_in: PathBuf,
    /// How much of the picture's shorter side the icon takes.
    pub share: f64,
    /// When the file last changed: another picture under the same name is another icon.
    pub changed: Option<SystemTime>,
}

impl Picture {
    /// A theme's painting at `path`, its subject looked for in `night`.
    pub fn painting(path: PathBuf, night: PathBuf) -> Self {
        Self::of(path, night, PAINTING)
    }

    /// A picture of the person's own, taken as large as it goes.
    pub fn own(path: PathBuf) -> Self {
        Self::of(path.clone(), path, 1.0)
    }

    fn of(path: PathBuf, seen_in: PathBuf, share: f64) -> Self {
        let changed = std::fs::metadata(&path).and_then(|about| about.modified());
        Self {
            path,
            seen_in,
            share,
            changed: changed.ok(),
        }
    }
}

/// A square of a picture, in shares of the picture's width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Square {
    pub x: f64,
    pub y: f64,
    pub side: f64,
}

impl Square {
    /// How many pixels a picture `width` × `height` needs on its long side for the square to have
    /// one for each of the tile's, `LONGEST` at most.
    pub fn long_side(&self, width: usize, height: usize) -> u32 {
        let shape = height as f64 / width.max(1) as f64;
        let long = TILE as f64 / self.side.max(0.01) * shape.max(1.0);
        long.ceil().min(LONGEST) as u32
    }

    /// The square moved and shrunk into a picture `width` × `height`, when it was found in
    /// another, which may be of another shape.
    pub fn within(self, width: usize, height: usize) -> Self {
        let shape = height as f64 / width.max(1) as f64;
        let side = self.side.min(1.0).min(shape);
        Self {
            x: self.x.clamp(0.0, 1.0 - side),
            y: self.y.clamp(0.0, shape - side),
            side,
        }
    }
}

// MARK: What a picture is of

/// The long side a picture is looked at in.
const LOOKED_AT: usize = 192;
/// How far the detail of a place spreads round it, in pixels of the picture looked at.
const SPREAD: f64 = 3.0;
/// How far from the square's middle its subject may stand, in shares of its side.
const MIDDLE: f64 = 0.33;
/// Alpha below which a picture is see-through.
const CLEAR: u8 = 128;

/// The square of a picture that shows what it is of, `share` of its shorter side: where most
/// detail stands and most colour unlike the rest, nearest the square's middle. A picture cut out
/// already, as an icon someone made is, is taken whole.
pub fn subject(picture: &Pixels, share: f64) -> Option<Square> {
    if picture.width == 0 || picture.height == 0 {
        return None;
    }
    if let Some(whole) = cut_out(picture) {
        return Some(whole);
    }
    let seen = Seen::of(picture);
    let side = (seen.width.min(seen.height) as f64 * share).round() as usize;
    let side = side.clamp(1, seen.width.min(seen.height));
    let near: Vec<f64> = (0..side)
        .map(|at| bell(at as f64 + 0.5 - side as f64 / 2.0, side as f64 * MIDDLE))
        .collect();
    let across = slid(&seen.interest(), seen.width, &near);
    let columns = seen.width - side + 1;
    let both = slid(&turned(&across, columns), seen.height, &near);
    let rows = seen.height - side + 1;
    // `both` is turned: a run of rows for each column.
    let (best, _) =
        both.iter().enumerate().fold(
            (0, f64::MIN),
            |best, (at, sum)| {
                if *sum > best.1 {
                    (at, *sum)
                } else {
                    best
                }
            },
        );
    let width = seen.width as f64;
    Some(Square {
        x: (best / rows) as f64 / width,
        y: (best % rows) as f64 / width,
        side: side as f64 / width,
    })
}

/// The square round what a picture with see-through corners shows, or `None` for one that fills
/// its frame.
fn cut_out(picture: &Pixels) -> Option<Square> {
    let solid = |x: usize, y: usize| picture.bgra[(y * picture.width + x) * 4 + 3] >= CLEAR;
    let (right, foot) = (picture.width - 1, picture.height - 1);
    if [(0, 0), (right, 0), (0, foot), (right, foot)]
        .into_iter()
        .any(|(x, y)| solid(x, y))
    {
        return None;
    }
    let columns: Vec<usize> = (0..picture.width)
        .filter(|x| (0..picture.height).any(|y| solid(*x, y)))
        .collect();
    let rows: Vec<usize> = (0..picture.height)
        .filter(|y| (0..picture.width).any(|x| solid(x, *y)))
        .collect();
    let (left, right) = (*columns.first()? as f64, *columns.last()? as f64 + 1.0);
    let (top, foot) = (*rows.first()? as f64, *rows.last()? as f64 + 1.0);
    let side = (right - left).max(foot - top);
    let width = picture.width as f64;
    Some(Square {
        x: ((left + right - side) / 2.0) / width,
        y: ((top + foot - side) / 2.0) / width,
        side: side / width,
    })
}

/// A picture as small as it is looked at, three shares of 0 to 1 a pixel.
struct Seen {
    width: usize,
    height: usize,
    pixels: Vec<[f64; 3]>,
}

impl Seen {
    /// `picture` made small, each pixel the mean of those it covers.
    fn of(picture: &Pixels) -> Self {
        let long = picture.width.max(picture.height);
        let scale = (LOOKED_AT as f64 / long as f64).min(1.0);
        let small = |side: usize| ((side as f64 * scale).round() as usize).max(1);
        let (width, height) = (small(picture.width), small(picture.height));
        let run = |at: usize, small: usize, whole: usize| {
            let start = at * whole / small;
            start..((at + 1) * whole / small).max(start + 1)
        };
        let mean = |x: usize, y: usize| {
            let (columns, rows) = (run(x, width, picture.width), run(y, height, picture.height));
            let count = (columns.len() * rows.len()) as f64 * 255.0;
            let mut sum = [0.0; 3];
            for at in rows.flat_map(|row| columns.clone().map(move |x| row * picture.width + x)) {
                for (sum, value) in sum.iter_mut().zip(&picture.bgra[at * 4..]) {
                    *sum += f64::from(*value);
                }
            }
            sum.map(|sum| sum / count)
        };
        Self {
            width,
            height,
            pixels: (0..width * height)
                .map(|at| mean(at % width, at / width))
                .collect(),
        }
    }

    /// How much each place draws the eye: its detail, and how far its colour is from the
    /// picture's usual one, spread to what is round it.
    fn interest(&self) -> Vec<f64> {
        let light: Vec<f64> = self
            .pixels
            .iter()
            .map(|pixel| pixel.iter().sum::<f64>() / 3.0)
            .collect();
        let detail = evened((0..light.len()).map(|at| self.slope(&light, at)).collect());
        let usual = self.usual();
        let unlike = evened(
            self.pixels
                .iter()
                .map(|pixel| distance(*pixel, usual))
                .collect(),
        );
        let both: Vec<f64> = detail
            .iter()
            .zip(&unlike)
            .map(|(detail, unlike)| (detail + unlike) / 2.0)
            .collect();
        let once = turned(&spread(&both, self.width), self.width);
        let twice = turned(&spread(&once, self.height), self.height);
        // A strong place counts for more than several weak ones.
        twice.into_iter().map(|value| value.powf(1.5)).collect()
    }

    /// How fast the light changes at `at`.
    fn slope(&self, light: &[f64], at: usize) -> f64 {
        let (x, y) = (at % self.width, at / self.width);
        let of = |x: usize, y: usize| light[y * self.width + x];
        let across = of((x + 1).min(self.width - 1), y) - of(x.saturating_sub(1), y);
        let down = of(x, (y + 1).min(self.height - 1)) - of(x, y.saturating_sub(1));
        across.hypot(down)
    }

    /// The picture's usual colour: the middle one of each channel.
    fn usual(&self) -> [f64; 3] {
        std::array::from_fn(|channel| {
            let mut values: Vec<f64> = self.pixels.iter().map(|pixel| pixel[channel]).collect();
            let middle = values.len() / 2;
            *values.select_nth_unstable_by(middle, f64::total_cmp).1
        })
    }
}

fn distance(one: [f64; 3], other: [f64; 3]) -> f64 {
    let squares = one
        .iter()
        .zip(other)
        .map(|(one, other)| (one - other).powi(2));
    squares.sum::<f64>().sqrt()
}

/// `values` as shares of the greatest.
fn evened(mut values: Vec<f64>) -> Vec<f64> {
    let most = values.iter().copied().fold(0.0, f64::max);
    if most > 0.0 {
        values.iter_mut().for_each(|value| *value /= most);
    }
    values
}

fn bell(away: f64, wide: f64) -> f64 {
    (-away * away / (2.0 * wide * wide)).exp()
}

/// Each row of `values`, `width` long, blurred along itself.
fn spread(values: &[f64], width: usize) -> Vec<f64> {
    let reach = (SPREAD * 3.0) as usize;
    let weights: Vec<f64> = (0..=2 * reach)
        .map(|at| bell(at as f64 - reach as f64, SPREAD))
        .collect();
    let whole: f64 = weights.iter().sum();
    let at = |row: &[f64], x: usize| {
        let sum = weights.iter().enumerate().map(|(step, weight)| {
            let from = (x + step).saturating_sub(reach).min(row.len() - 1);
            row[from] * weight
        });
        sum.sum::<f64>() / whole
    };
    values
        .chunks(width)
        .flat_map(|row| (0..row.len()).map(move |x| (row, x)))
        .map(|(row, x)| at(row, x))
        .collect()
}

/// For each row of `values`, `width` long, the sum of every run as long as `weights`, weighed.
fn slid(values: &[f64], width: usize, weights: &[f64]) -> Vec<f64> {
    let sum = |run: &[f64]| run.iter().zip(weights).map(|(value, by)| value * by).sum();
    values
        .chunks(width)
        .flat_map(|row| row.windows(weights.len()))
        .map(sum)
        .collect()
}

/// `values`, rows `width` long, with its columns for rows.
fn turned(values: &[f64], width: usize) -> Vec<f64> {
    (0..width)
        .flat_map(|x| values.iter().skip(x).step_by(width).copied())
        .collect()
}

// MARK: Drawing

/// What the tile is painted with.
#[derive(Clone, Copy)]
pub enum Paint<'a> {
    /// `square` of a picture, its colours kept as they are given. The logo is white on it.
    Picture(&'a Pixels<'a>, Square),
    /// A theme of colours, the logo in `ink`.
    Plain { background: [u8; 3], ink: [u8; 3] },
}

/// Northroom's logo, four corners, on every ground as they stand in its own icon. In shares of the
/// tile's side: how far in they stand, how long an arm is and how thick.
const INSET: f32 = 239.0 / 1024.0;
const ARM: f32 = 205.0 / 1024.0;
const THICK: f32 = 69.0 / 1024.0;
/// How far the shadow reaches that keeps the logo apart from a picture, in shares of the tile's
/// side, and how dark it is.
const SHADE: f32 = 0.045;
const SHADE_DARK: f32 = 0.5;

/// The icon as `SIDE` × `SIDE` pixels, red, green, blue and alpha, the alpha straight.
pub fn drawn(paint: Paint) -> Vec<u8> {
    let margin = (SIDE - TILE) as f32 / 2.0;
    (0..SIDE * SIDE)
        .flat_map(|at| {
            let place = |at: usize| (at as f32 + 0.5 - margin) / TILE as f32;
            pixel(paint, place(at % SIDE), place(at / SIDE))
        })
        .collect()
}

/// The icon's pixel at `x`, `y` of the tile, in shares of its side.
fn pixel(paint: Paint, x: f32, y: f32) -> [u8; 4] {
    // How far in from the tile's edge the pixel is, in pixels.
    let inside = -rounded(x, y) * TILE as f32;
    let covered = (inside + 0.5).clamp(0.0, 1.0);
    if covered == 0.0 {
        return [0; 4];
    }
    let shares = |colour: [u8; 3]| colour.map(|value| f32::from(value) / 255.0);
    let (ground, ink, shade) = match paint {
        Paint::Plain { background, ink } => {
            let [red, green, blue] = shares(background);
            ([red, green, blue, 1.0], shares(ink), 0.0)
        }
        Paint::Picture(picture, square) => (sampled(picture, square, x, y), [1.0; 3], SHADE_DARK),
    };
    let edge = (EDGE - inside).clamp(0.0, 1.0) * EDGE_LIGHT * ground[3];
    let lit = over(ground, [1.0; 3], edge);
    let away = from_logo(x, y);
    let near = (1.0 - away / SHADE).clamp(0.0, 1.0);
    let shaded = over(lit, [0.0; 3], near * near * shade);
    let on = (0.5 - away * TILE as f32).clamp(0.0, 1.0);
    let mut colour = over(shaded, ink, on);
    colour[3] *= covered;
    colour.map(|value| (value * 255.0).round() as u8)
}

/// How far `x`, `y` is from the logo, in shares of the tile's side: 0 or less on it. Its corners
/// are alike, so each is measured as the first.
fn from_logo(x: f32, y: f32) -> f32 {
    let (x, y) = (x.min(1.0 - x) - INSET, y.min(1.0 - y) - INSET);
    let bar = |wide: f32, tall: f32| {
        let across = (x - wide / 2.0).abs() - wide / 2.0;
        let down = (y - tall / 2.0).abs() - tall / 2.0;
        across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0)
    };
    bar(ARM, THICK).min(bar(THICK, ARM))
}

/// How far `x`, `y` is from the tile's rounded edge, in shares of its side: below 0 inside.
fn rounded(x: f32, y: f32) -> f32 {
    let from = |at: f32| (at - 0.5).abs() - 0.5 + RADIUS;
    let (across, down) = (from(x), from(y));
    across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0) - RADIUS
}

/// `colour` laid `alpha` thick over `under`, whose alpha is straight.
fn over(under: [f32; 4], colour: [f32; 3], alpha: f32) -> [f32; 4] {
    let whole = alpha + under[3] * (1.0 - alpha);
    if whole <= 0.0 {
        return [0.0; 4];
    }
    let mixed = |at: usize| (colour[at] * alpha + under[at] * under[3] * (1.0 - alpha)) / whole;
    [mixed(0), mixed(1), mixed(2), whole]
}

/// The colour of `picture` at `x`, `y` of `square`, between the four pixels round it. Nothing
/// where the square runs out of the picture.
fn sampled(picture: &Pixels, square: Square, x: f32, y: f32) -> [f32; 4] {
    let width = picture.width as f64;
    let at = |start: f64, share: f32| (start + square.side * f64::from(share)) * width - 0.5;
    let (x, y) = (at(square.x, x), at(square.y, y));
    let outside = |at: f64, most: usize| at < -0.5 || at > most as f64 - 0.5;
    if outside(x, picture.width) || outside(y, picture.height) {
        return [0.0; 4];
    }
    let (left, top) = (x.floor(), y.floor());
    let (right_by, down_by) = ((x - left) as f32, (y - top) as f32);
    let mut sum = [0.0f32; 4];
    for (column, row, by) in [
        (left, top, (1.0 - right_by) * (1.0 - down_by)),
        (left + 1.0, top, right_by * (1.0 - down_by)),
        (left, top + 1.0, (1.0 - right_by) * down_by),
        (left + 1.0, top + 1.0, right_by * down_by),
    ] {
        let held = |at: f64, most: usize| at.clamp(0.0, (most - 1) as f64) as usize;
        let at = held(row, picture.height) * picture.width + held(column, picture.width);
        let [blue, green, red, alpha] =
            std::array::from_fn(|value| f32::from(picture.bgra[at * 4 + value]) / 255.0);
        // Weighed by alpha, so a see-through pixel's colour does not bleed in.
        for (sum, value) in sum
            .iter_mut()
            .zip([red * alpha, green * alpha, blue * alpha, alpha])
        {
            *sum += value * by;
        }
    }
    let alpha = sum[3];
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    [sum[0] / alpha, sum[1] / alpha, sum[2] / alpha, alpha]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture `width` × `height` whose pixels are `colour` of each place, blue first.
    fn made(width: usize, height: usize, colour: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        (0..width * height)
            .flat_map(|at| colour(at % width, at / width))
            .collect()
    }

    #[test]
    fn a_small_mark_in_much_empty_room_asks_for_no_more_than_a_picture_s_size() {
        // A drawing is made as large as it is asked for: these asked for 82,400 pixels on a side,
        // which is 27 GB, and for 527,360.
        for (width, height, mark) in [(640, 640, 6), (64, 640, 1)] {
            let dot = |at: usize, whole: usize| at.abs_diff(whole / 2) * 2 < mark;
            let bgra = made(width, height, |x, y| {
                [0, 0, 0, u8::from(dot(x, width) && dot(y, height)) * 255]
            });
            let square = subject(&pixels(width, height, &bgra), 1.0).expect("the mark");
            assert!(square.side < 0.02, "{square:?}");
            assert_eq!(square.long_side(width, height), LONGEST as u32);
        }
        // One of a usual size is read as large as the tile has pixels for.
        let half = Square {
            x: 0.0,
            y: 0.0,
            side: 0.5,
        };
        assert_eq!(half.long_side(300, 200), 2 * TILE as u32);
    }

    fn pixels(width: usize, height: usize, bgra: &[u8]) -> Pixels<'_> {
        Pixels {
            width,
            height,
            bgra,
        }
    }

    const SEA: [u8; 4] = [90, 50, 20, 255];

    /// A quiet sea with something bright and busy round `x`, `y`.
    fn sea_with(x: usize, y: usize) -> impl Fn(usize, usize) -> [u8; 4] {
        move |at_x, at_y| {
            let near = at_x.abs_diff(x) < 40 && at_y.abs_diff(y) < 40;
            match (near, (at_x / 8 + at_y / 8) % 2) {
                (false, _) => SEA,
                (true, 0) => [40, 140, 240, 255],
                (true, _) => [20, 60, 250, 255],
            }
        }
    }

    fn at(icon: &[u8], x: usize, y: usize) -> [u8; 4] {
        let at = (y * SIDE + x) * 4;
        icon[at..at + 4].try_into().expect("four")
    }

    #[test]
    fn the_icon_is_cut_round_what_the_picture_is_of() {
        for (x, y) in [(500, 200), (170, 160), (320, 180)] {
            let sea = made(640, 360, sea_with(x, y));
            let square = subject(&pixels(640, 360, &sea), 0.82).expect("a square");
            let middle = |start: f64| (start + square.side / 2.0) * 640.0;
            assert!((middle(square.x) - x as f64).abs() < 24.0, "{square:?}");
            assert!((square.side * 640.0 - 0.82 * 360.0).abs() < 8.0);
            // As near as the picture's edge lets it be.
            assert!(square.y >= 0.0 && (square.y + square.side) * 640.0 <= 364.0);
        }
        // Standing up, and too small to be anything.
        let tall = made(360, 640, sea_with(180, 500));
        let square = subject(&pixels(360, 640, &tall), 1.0).expect("a square");
        assert!(
            (square.x, square.side) == (0.0, 1.0) && square.y > 0.7,
            "{square:?}"
        );
        assert!(subject(&pixels(1, 1, &SEA), 0.82).is_some());
        assert!(subject(&pixels(0, 0, &[]), 0.82).is_none());
        // Nothing in it anywhere: the middle is as good as any other place.
        let plain = made(640, 360, |_, _| SEA);
        assert!(subject(&pixels(640, 360, &plain), 0.82).is_some());
    }

    #[test]
    fn a_picture_cut_out_already_is_taken_whole() {
        let disc = made(200, 100, |x, y| {
            let inside = x.abs_diff(150) < 20 && y.abs_diff(50) < 30;
            [0, 0, 255, if inside { 255 } else { 0 }]
        });
        let square = subject(&pixels(200, 100, &disc), 1.0).expect("a square");
        let near = |one: f64, other: f64| (one - other).abs() < 0.011;
        assert!(near(square.side, 59.0 / 200.0), "{square:?}");
        assert!(near(square.x + square.side / 2.0, 0.75), "{square:?}");
        assert!(near(square.y + square.side / 2.0, 0.25), "{square:?}");
        let icon = drawn(Paint::Picture(&pixels(200, 100, &disc), square));
        assert_eq!(at(&icon, SIDE / 2, SIDE / 2), [255, 0, 0, 255]);
        assert_eq!(at(&icon, 120, SIDE / 2), [0; 4], "see-through beside it");
    }

    #[test]
    fn a_square_found_in_one_picture_stays_inside_another() {
        let square = Square {
            x: 0.6,
            y: 0.1,
            side: 0.4,
        };
        assert_eq!(square.within(1600, 900), square);
        let low = square.within(1000, 200);
        assert_eq!((low.x, low.y, low.side), (0.6, 0.0, 0.2));
        assert_eq!(square.long_side(1600, 900), 2060);
        assert_eq!(square.long_side(900, 1200), 2747, "a tall one's long side");
    }

    #[test]
    fn the_tile_is_round_with_room_round_it_and_the_logo_is_on_every_ground_alike() {
        let (background, ink) = ([10, 20, 30], [200, 100, 50]);
        let plain = drawn(Paint::Plain { background, ink });
        assert_eq!(plain.len(), SIDE * SIDE * 4);
        let margin = (SIDE - TILE) / 2;
        assert_eq!(at(&plain, SIDE / 2, SIDE / 2), [10, 20, 30, 255]);
        assert_eq!(at(&plain, SIDE / 2, margin - 2), [0; 4], "room round it");
        assert_eq!(at(&plain, margin + 8, margin + 8), [0; 4], "its corner");
        let tile = &at(&plain, SIDE / 2, margin + 1);
        assert!(tile[0] > 10 && tile[3] == 255, "the light at its edge");
        let on = |share: f32| margin + (share * TILE as f32) as usize;
        for (x, y) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            assert_eq!(at(&plain, on(x), on(y))[..3], ink, "a corner");
        }
        assert_eq!(at(&plain, on(0.22), on(0.25)), [10, 20, 30, 255]);

        // On a picture it is the same size in the same place, white, with a shadow round it.
        let sea = made(100, 100, |_, _| SEA);
        let whole = Square {
            x: 0.0,
            y: 0.0,
            side: 1.0,
        };
        let pictured = drawn(Paint::Picture(&pixels(100, 100, &sea), whole));
        for at_y in (0..SIDE).step_by(7) {
            for at_x in (0..SIDE).step_by(7) {
                let logo = at(&plain, at_x, at_y)[..3] == ink;
                assert_eq!(logo, at(&pictured, at_x, at_y) == [255; 4], "{at_x} {at_y}");
            }
        }
        assert_eq!(at(&pictured, SIDE / 2, SIDE / 2), [20, 50, 90, 255]);
        let shade = at(&pictured, on(0.25), on(INSET) - 14)[2];
        assert!(shade < 90, "a shadow keeps it apart from the picture");
    }
}
