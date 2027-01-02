//! Draws paths, strokes and pictures into an RGBA canvas with anti-aliased edges: a page's
//! picture. Coverage is accumulated as signed area per pixel and summed along each row, then
//! read by the path's fill rule: overlapping parts fill once under the nonzero rule, and every
//! second overlap is a hole under the even-odd rule. Strokes become one rectangle per segment
//! and a disc at each joint, filled together.

use super::blend::Blend;
use super::stroke::Pen;
use crate::deck::Command;
use std::borrow::Cow;

/// How far a flattened curve may stray from the true curve, in pixels.
const TOLERANCE: f64 = 0.2;
/// The most line segments one curve is flattened into.
const SEGMENTS_MAX: usize = 256;
/// The narrowest a stroke is drawn, in pixels: thinner lines are drawn this wide and fainter.
const HAIRLINE: f64 = 1.0;

/// An RGBA colour with straight alpha, each from 0 to 1.
pub type Rgba = [f32; 4];

/// A coverage mask over the whole canvas, 0 to 255 a pixel, for clipping.
pub type Mask = Vec<u8>;

/// Which parts of a path that overlaps itself are inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillRule {
    /// Inside wherever the outlines around a point don't cancel out.
    Nonzero,
    /// Inside wherever an odd number of outlines surround a point, so an outline inside
    /// another cuts a hole whichever way it turns.
    EvenOdd,
}

impl FillRule {
    /// The share of a pixel that is inside, from the signed area `sum` summed up to it.
    fn covered(self, sum: f32) -> f32 {
        match self {
            FillRule::Nonzero => sum.abs().min(1.0),
            FillRule::EvenOdd => {
                let within_two = sum.abs() % 2.0;
                within_two.min(2.0 - within_two)
            }
        }
    }
}

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    /// Premultiplied RGBA.
    pixels: Vec<u8>,
    /// How what is painted next mixes with what is there.
    pub mode: Blend,
    /// The thinnest a line is drawn, in pixels: a display pixel.
    pub hairline: f64,
    /// The rows and columns painted so far (left, top, right, bottom, exclusive), so a group
    /// composites only what it holds.
    touched: Option<[usize; 4]>,
}

/// Where both masks cover: their product, or whichever there is.
pub fn combine(a: Option<&Mask>, b: Option<&Mask>) -> Option<Mask> {
    match (a, b) {
        (Some(a), Some(b)) => Some(
            a.iter()
                .zip(b)
                .map(|(a, b)| (u16::from(*a) * u16::from(*b) / 255) as u8)
                .collect(),
        ),
        (Some(only), None) | (None, Some(only)) => Some(only.clone()),
        (None, None) => None,
    }
}

/// A path flattened into polygons, each a list of points.
type Polygons = Vec<Vec<(f64, f64)>>;

fn flatten_cubic(
    out: &mut Vec<(f64, f64)>,
    from: (f64, f64),
    a: (f64, f64),
    b: (f64, f64),
    to: (f64, f64),
) {
    let deviation = ((from.0 - 2.0 * a.0 + b.0).hypot(from.1 - 2.0 * a.1 + b.1))
        .max((a.0 - 2.0 * b.0 + to.0).hypot(a.1 - 2.0 * b.1 + to.1));
    let count = ((0.75 * deviation / TOLERANCE).sqrt().ceil() as usize).clamp(1, SEGMENTS_MAX);
    for step in 1..=count {
        let t = step as f64 / count as f64;
        let u = 1.0 - t;
        let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push((
            w0 * from.0 + w1 * a.0 + w2 * b.0 + w3 * to.0,
            w0 * from.1 + w1 * a.1 + w2 * b.1 + w3 * to.1,
        ));
    }
}

/// A path's polygons: each subpath, curves turned into line segments.
pub fn flatten(path: &[Command]) -> Polygons {
    let mut flat = Flattening::default();
    for command in path {
        flat.take(*command);
    }
    flat.end_outline();
    flat.polygons
}

/// Outlines flattened so far, and the one being flattened.
#[derive(Default)]
struct Flattening {
    polygons: Polygons,
    current: Vec<(f64, f64)>,
    start: (f64, f64),
}

impl Flattening {
    fn end_outline(&mut self) {
        if self.current.len() > 1 {
            self.polygons.push(std::mem::take(&mut self.current));
        }
        self.current.clear();
    }

    fn take(&mut self, command: Command) {
        let last = self.current.last().copied().unwrap_or(self.start);
        match command {
            Command::Move(x, y) => {
                self.end_outline();
                self.start = (x, y);
                self.current.push(self.start);
            }
            Command::Line(x, y) => self.current.push((x, y)),
            Command::Quad(cx, cy, x, y) => {
                let a = (
                    last.0 + 2.0 / 3.0 * (cx - last.0),
                    last.1 + 2.0 / 3.0 * (cy - last.1),
                );
                let b = (x + 2.0 / 3.0 * (cx - x), y + 2.0 / 3.0 * (cy - y));
                flatten_cubic(&mut self.current, last, a, b, (x, y));
            }
            Command::Cubic(ax, ay, bx, by, x, y) => {
                flatten_cubic(&mut self.current, last, (ax, ay), (bx, by), (x, y));
            }
            Command::Close => {
                // The closing side, which a stroke draws and a fill implies.
                if self.current.len() > 1 && last != self.start {
                    self.current.push(self.start);
                }
                self.end_outline();
                self.current.push(self.start);
            }
        }
    }
}

/// Signed area coverage, accumulated per pixel in a box.
struct Accumulator {
    left: i64,
    top: i64,
    width: usize,
    height: usize,
    cells: Vec<f32>,
}

impl Accumulator {
    fn new(left: i64, top: i64, width: usize, height: usize) -> Self {
        Self {
            left,
            top,
            width,
            height,
            cells: vec![0.0; (width + 2) * height],
        }
    }

    /// Adds a line's signed area to the cells it crosses.
    fn line(&mut self, from: (f64, f64), to: (f64, f64)) {
        let stride = self.width + 2;
        let clamp_x = |x: f64| (x - self.left as f64).clamp(0.0, self.width as f64);
        let (mut x0, mut y0) = (clamp_x(from.0), from.1 - self.top as f64);
        let (mut x1, mut y1) = (clamp_x(to.0), to.1 - self.top as f64);
        if (y0 - y1).abs() < f64::EPSILON {
            return;
        }
        let direction: f32 = if y0 < y1 { 1.0 } else { -1.0 };
        if y0 > y1 {
            std::mem::swap(&mut x0, &mut x1);
            std::mem::swap(&mut y0, &mut y1);
        }
        let slope = (x1 - x0) / (y1 - y0);
        let mut x = x0;
        if y0 < 0.0 {
            x -= y0 * slope;
            y0 = 0.0;
        }
        let y1 = y1.min(self.height as f64);
        let mut row = y0.floor().max(0.0) as usize;
        while (row as f64) < y1 && row < self.height {
            let top = (row as f64).max(y0);
            let bottom = (row as f64 + 1.0).min(y1);
            let dy = bottom - top;
            let next = (x + slope * dy).clamp(0.0, self.width as f64);
            self.cross(row * stride, x, next, dy as f32 * direction);
            x = next;
            row += 1;
        }
    }

    /// Adds one row's share of a line from `x` to `next`, `amount` its signed height.
    fn cross(&mut self, start: usize, x: f64, next: f64, amount: f32) {
        let (low, high) = if x < next { (x, next) } else { (next, x) };
        let low_floor = low.floor();
        let first = low_floor as usize;
        let high_ceil = high.ceil();
        let last = high_ceil as usize;
        if last <= first + 1 {
            let middle = (0.5 * (x + next) - low_floor) as f32;
            self.cells[start + first] += amount - amount * middle;
            self.cells[start + first + 1] += amount * middle;
            return;
        }
        let scale = (1.0 / (high - low)) as f32;
        let low_fraction = (low - low_floor) as f32;
        let first_area = 0.5 * scale * (1.0 - low_fraction) * (1.0 - low_fraction);
        let high_fraction = (high - high_ceil + 1.0) as f32;
        let last_area = 0.5 * scale * high_fraction * high_fraction;
        self.cells[start + first] += amount * first_area;
        if last == first + 2 {
            self.cells[start + first + 1] += amount * (1.0 - first_area - last_area);
        } else {
            let second = scale * (1.5 - low_fraction);
            self.cells[start + first + 1] += amount * (second - first_area);
            for column in first + 2..last - 1 {
                self.cells[start + column] += amount * scale;
            }
            let before_last = second + (last - first - 3) as f32 * scale;
            self.cells[start + last - 1] += amount * (1.0 - before_last - last_area);
        }
        self.cells[start + last] += amount * last_area;
    }

    fn polygon(&mut self, points: &[(f64, f64)]) {
        for pair in points.windows(2) {
            self.line(pair[0], pair[1]);
        }
        if let (Some(first), Some(last)) = (points.first(), points.last()) {
            self.line(*last, *first);
        }
    }

    /// Each pixel's coverage under `rule`, row by row, from 0 to 1.
    fn coverage(&self, rule: FillRule, mut each: impl FnMut(usize, usize, f32)) {
        let stride = self.width + 2;
        for row in 0..self.height {
            let mut sum = 0.0f32;
            for column in 0..self.width {
                sum += self.cells[row * stride + column];
                let covered = rule.covered(sum);
                if covered > 0.002 {
                    each(column, row, covered);
                }
            }
        }
    }
}

/// The pixel box polygons cover, inside a canvas `width` × `height`.
fn bounds(polygons: &Polygons, width: usize, height: usize) -> Option<(i64, i64, usize, usize)> {
    let points = polygons.iter().flatten();
    let (mut left, mut top, mut right, mut bottom) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(x, y) in points {
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
    }
    let left = left.floor().max(0.0) as i64;
    let top = top.floor().max(0.0) as i64;
    let right = right.ceil().min(width as f64) as i64;
    let bottom = bottom.ceil().min(height as f64) as i64;
    (right > left && bottom > top)
        .then(|| (left, top, (right - left) as usize, (bottom - top) as usize))
}

/// A picture's straight-alpha RGBA pixels as they are sampled: its own, or, where it is drawn
/// smaller than it is, the average of each block of them, so a thin line isn't stepped over.
struct Samples<'a> {
    pixels: Cow<'a, [u8]>,
    columns: usize,
    rows: usize,
    /// The picture's size in blocks, the last of which may be a part of one.
    width: f64,
    height: f64,
}

impl<'a> Samples<'a> {
    /// Of a picture of `size` drawn by `matrix`.
    fn of(pixels: &'a [u8], size: (usize, usize), matrix: [f64; 6]) -> Self {
        let block = |pixels: usize, drawn: f64| {
            let whole = (pixels as f64 / drawn).floor();
            whole.min(pixels as f64).max(1.0) as usize
        };
        let across = block(size.0, matrix[0].hypot(matrix[1]));
        let down = block(size.1, matrix[2].hypot(matrix[3]));
        let pixels = if (across, down) == (1, 1) {
            Cow::Borrowed(pixels)
        } else {
            Cow::Owned(averaged(pixels, size.0, across, down))
        };
        Self {
            pixels,
            columns: size.0.div_ceil(across),
            rows: size.1.div_ceil(down),
            width: size.0 as f64 / across as f64,
            height: size.1 as f64 / down as f64,
        }
    }

    /// The colour `u` across and `v` up the picture, each from 0 to 1, blended from the four
    /// samples around it.
    fn at(&self, u: f64, v: f64) -> Rgba {
        let x = (u * self.width - 0.5).clamp(0.0, self.columns as f64 - 1.0);
        let y = ((1.0 - v) * self.height - 0.5).clamp(0.0, self.rows as f64 - 1.0);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.columns - 1), (y0 + 1).min(self.rows - 1));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let sample = |x: usize, y: usize, channel: usize| {
            f32::from(self.pixels[(y * self.columns + x) * 4 + channel]) / 255.0
        };
        std::array::from_fn(|channel| {
            let top = sample(x0, y0, channel) * (1.0 - fx) + sample(x1, y0, channel) * fx;
            let bottom = sample(x0, y1, channel) * (1.0 - fx) + sample(x1, y1, channel) * fx;
            top * (1.0 - fy) + bottom * fy
        })
    }
}

/// RGBA pixels, `width` a row, with each block of `across` by `down` averaged into one. A
/// pixel's colour counts by its alpha, so a clear one's never shows.
fn averaged(pixels: &[u8], width: usize, across: usize, down: usize) -> Vec<u8> {
    let mut blocks = Vec::new();
    for rows in pixels.chunks(width * 4 * down) {
        let mut sums = vec![[0u64; 5]; width.div_ceil(across)];
        for row in rows.chunks(width * 4) {
            for (sum, block) in sums.iter_mut().zip(row.chunks(across * 4)) {
                add_block(sum, block);
            }
        }
        blocks.extend(sums.iter().flat_map(|[red, green, blue, alpha, count]| {
            let colour = [red, green, blue].map(|channel| (channel / (*alpha).max(1)) as u8);
            [colour[0], colour[1], colour[2], (alpha / count) as u8]
        }));
    }
    blocks
}

/// Adds pixels to a block's sum: each colour times its alpha, the alphas, and how many.
fn add_block(sum: &mut [u64; 5], pixels: &[u8]) {
    for [red, green, blue, alpha] in pixels.as_chunks::<4>().0 {
        let alpha = u64::from(*alpha);
        for (total, channel) in sum.iter_mut().zip([red, green, blue]) {
            *total += u64::from(*channel) * alpha;
        }
        sum[3] += alpha;
        sum[4] += 1;
    }
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height * 4],
            mode: Blend::Normal,
            hairline: HAIRLINE,
            touched: None,
        }
    }

    fn blend(&mut self, index: usize, colour: Rgba, amount: f32) {
        let alpha = colour[3] * amount;
        if alpha <= 0.0 {
            return;
        }
        let (column, row) = (index % self.width, index / self.width);
        self.touched = Some(match self.touched {
            Some([left, top, right, bottom]) => [
                left.min(column),
                top.min(row),
                right.max(column + 1),
                bottom.max(row + 1),
            ],
            None => [column, row, column + 1, row + 1],
        });
        if self.mode != Blend::Normal {
            self.blend_mixed(index, colour, alpha);
            return;
        }
        let pixel = &mut self.pixels[index * 4..index * 4 + 4];
        let keep = 1.0 - alpha;
        for channel in 0..3 {
            let value = colour[channel] * alpha * 255.0 + f32::from(pixel[channel]) * keep;
            pixel[channel] = value.round().clamp(0.0, 255.0) as u8;
        }
        pixel[3] = (alpha * 255.0 + f32::from(pixel[3]) * keep)
            .round()
            .clamp(0.0, 255.0) as u8;
    }

    /// Paints `colour` at `alpha` in a blend mode other than normal: the source's own colour
    /// where the backdrop is clear, the blended one where both are, weighed by their alphas.
    fn blend_mixed(&mut self, index: usize, colour: Rgba, alpha: f32) {
        let pixel = &mut self.pixels[index * 4..index * 4 + 4];
        let backdrop_alpha = f32::from(pixel[3]) / 255.0;
        let premultiplied = [0, 1, 2].map(|channel| f32::from(pixel[channel]) / 255.0);
        let backdrop = premultiplied.map(|channel| {
            if backdrop_alpha > 0.0 {
                (channel / backdrop_alpha).min(1.0)
            } else {
                0.0
            }
        });
        let source = [colour[0], colour[1], colour[2]];
        let mixed = self.mode.mix(backdrop, source);
        for channel in 0..3 {
            let value = (1.0 - alpha) * premultiplied[channel]
                + (1.0 - backdrop_alpha) * alpha * source[channel]
                + alpha * backdrop_alpha * mixed[channel];
            pixel[channel] = (value * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        let out = alpha + backdrop_alpha - alpha * backdrop_alpha;
        pixel[3] = (out * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// Paints a group drawn on its own canvas onto this one, at `alpha`, within `mask`, in this
    /// canvas's blend mode.
    pub fn composite(&mut self, group: &Canvas, alpha: f32, mask: Option<&Mask>) {
        let Some([left, top, right, bottom]) = group.touched else {
            return;
        };
        let width = self.width;
        for index in
            (top..bottom).flat_map(|row| (left..right).map(move |column| row * width + column))
        {
            let pixel = &group.pixels[index * 4..index * 4 + 4];
            if pixel[3] == 0 {
                continue;
            }
            let own = f32::from(pixel[3]) / 255.0;
            let colour =
                [0, 1, 2].map(|channel| (f32::from(pixel[channel]) / 255.0 / own).min(1.0));
            let masked = mask.map_or(1.0, |mask| f32::from(mask[index]) / 255.0);
            self.blend(
                index,
                [colour[0], colour[1], colour[2], own],
                alpha * masked,
            );
        }
    }

    /// A soft mask from what this canvas holds: its luminosity over an opaque `backdrop`, or
    /// its alpha when there is none.
    pub fn mask_of(&self, backdrop: Option<[f32; 3]>) -> Mask {
        self.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| match backdrop {
                Some(backdrop) => {
                    let keep = 1.0 - f32::from(pixel[3]) / 255.0;
                    let [r, g, b] = [0, 1, 2].map(|channel| {
                        f32::from(pixel[channel]) / 255.0 + keep * backdrop[channel]
                    });
                    ((0.3 * r + 0.59 * g + 0.11 * b) * 255.0)
                        .round()
                        .clamp(0.0, 255.0) as u8
                }
                None => pixel[3],
            })
            .collect()
    }

    fn paint(&mut self, polygons: &Polygons, rule: FillRule, colour: Rgba, clip: Option<&Mask>) {
        let Some((left, top, width, height)) = bounds(polygons, self.width, self.height) else {
            return;
        };
        let mut accumulator = Accumulator::new(left, top, width, height);
        for polygon in polygons {
            accumulator.polygon(polygon);
        }
        let stride = self.width;
        let mut covered = Vec::new();
        accumulator.coverage(rule, |column, row, amount| {
            covered.push((column, row, amount))
        });
        for (column, row, amount) in covered {
            let index = (top as usize + row) * stride + left as usize + column;
            let clipped = clip.map_or(1.0, |mask| f32::from(mask[index]) / 255.0);
            self.blend(index, colour, amount * clipped);
        }
    }

    /// Fills a path given in pixels, its inside decided by `rule`.
    pub fn fill(&mut self, path: &[Command], rule: FillRule, colour: Rgba, clip: Option<&Mask>) {
        self.paint(&flatten(path), rule, colour, clip);
    }

    /// Strokes a path given in pixels with `pen`, its lengths in pixels. A line thinner than a
    /// pixel is drawn a pixel wide and fainter.
    pub fn stroke(&mut self, path: &[Command], pen: &Pen, colour: Rgba, clip: Option<&Mask>) {
        // A zero width is the thinnest line the device draws, and solid.
        let faint = if pen.width <= 0.0 {
            1.0
        } else {
            (pen.width / self.hairline).clamp(0.0, 1.0) as f32
        };
        let colour = [colour[0], colour[1], colour[2], colour[3] * faint.max(0.35)];
        let pen = Pen {
            width: pen.width.max(self.hairline),
            ..pen.clone()
        };
        let polygons = super::stroke::outline(&flatten(path), &pen);
        self.paint(&polygons, FillRule::Nonzero, colour, clip);
    }

    /// The coverage of a path given in pixels, its inside decided by `rule`, as a clip mask
    /// within `within`, if any.
    pub fn clip_mask(&self, path: &[Command], rule: FillRule, within: Option<&Mask>) -> Mask {
        let mut mask = vec![0u8; self.width * self.height];
        let polygons = flatten(path);
        if let Some((left, top, width, height)) = bounds(&polygons, self.width, self.height) {
            let mut accumulator = Accumulator::new(left, top, width, height);
            for polygon in &polygons {
                accumulator.polygon(polygon);
            }
            let stride = self.width;
            accumulator.coverage(rule, |column, row, amount| {
                mask[(top as usize + row) * stride + left as usize + column] =
                    (amount * 255.0) as u8;
            });
        }
        if let Some(within) = within {
            for (value, outer) in mask.iter_mut().zip(within) {
                *value = (u16::from(*value) * u16::from(*outer) / 255) as u8;
            }
        }
        mask
    }

    /// Draws straight-alpha RGBA pixels `size` wide and high, the unit square mapped to pixels by
    /// `matrix` (the image's top row at y = 1), sampled smoothly.
    pub fn image(
        &mut self,
        pixels: &[u8],
        size: (usize, usize),
        matrix: [f64; 6],
        alpha: f32,
        clip: Option<&Mask>,
    ) {
        let Some(inverse) = super::render::invert(matrix) else {
            return;
        };
        let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .map(|point| super::render::apply(matrix, point));
        let Some((left, top, box_width, box_height)) =
            bounds(&vec![corners.to_vec()], self.width, self.height)
        else {
            return;
        };
        let samples = Samples::of(pixels, size, matrix);
        for row in top as usize..top as usize + box_height {
            for column in left as usize..left as usize + box_width {
                let (u, v) = super::render::apply(inverse, (column as f64 + 0.5, row as f64 + 0.5));
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let index = row * self.width + column;
                let clipped = clip.map_or(1.0, |mask| f32::from(mask[index]) / 255.0);
                self.blend(index, samples.at(u, v), alpha * clipped);
            }
        }
    }

    /// Paints each pixel the colour `colour_at` gives for its centre, within the clip.
    pub fn shade(&mut self, colour_at: impl Fn((f64, f64)) -> Option<Rgba>, clip: Option<&Mask>) {
        for row in 0..self.height {
            for column in 0..self.width {
                let index = row * self.width + column;
                let clipped = clip.map_or(1.0, |mask| f32::from(mask[index]) / 255.0);
                if clipped <= 0.0 {
                    continue;
                }
                if let Some(colour) = colour_at((column as f64 + 0.5, row as f64 + 0.5)) {
                    self.blend(index, colour, clipped);
                }
            }
        }
    }

    /// Pixel (`x`, `y`) as straight RGBA from 0 to 1.
    pub fn straight(&self, x: usize, y: usize) -> Rgba {
        let at = (y * self.width + x) * 4;
        let alpha = f32::from(self.pixels[at + 3]) / 255.0;
        if alpha <= 0.0 {
            return [0.0; 4];
        }
        let channel =
            |offset: usize| (f32::from(self.pixels[at + offset]) / 255.0 / alpha).min(1.0);
        [channel(0), channel(1), channel(2), alpha]
    }

    pub fn is_blank(&self) -> bool {
        self.pixels
            .iter()
            .skip(3)
            .step_by(4)
            .all(|alpha| *alpha == 0)
    }

    /// The canvas as a PNG, alpha straight.
    pub fn png(&self) -> Vec<u8> {
        let mut straight = self.pixels.clone();
        for pixel in straight.as_chunks_mut::<4>().0 {
            let alpha = f32::from(pixel[3]);
            if alpha > 0.0 && alpha < 255.0 {
                for channel in &mut pixel[..3] {
                    *channel = (f32::from(*channel) * 255.0 / alpha).round().min(255.0) as u8;
                }
            }
        }
        crate::deck::picture::encode_png(self.width as u32, self.height as u32, &straight)
    }

    #[cfg(test)]
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let at = (y * self.width + x) * 4;
        self.pixels[at..at + 4].try_into().expect("four")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(left: f64, top: f64, size: f64) -> Vec<Command> {
        vec![
            Command::Move(left, top),
            Command::Line(left + size, top),
            Command::Line(left + size, top + size),
            Command::Line(left, top + size),
            Command::Close,
        ]
    }

    #[test]
    fn a_square_fills_its_pixels_and_half_covers_its_edge() {
        let mut canvas = Canvas::new(10, 10);
        canvas.fill(
            &square(2.0, 2.0, 4.5),
            FillRule::Nonzero,
            [1.0, 0.0, 0.0, 1.0],
            None,
        );
        assert_eq!(canvas.pixel(3, 3), [255, 0, 0, 255]);
        assert_eq!(canvas.pixel(0, 0), [0, 0, 0, 0]);
        let edge = canvas.pixel(6, 3);
        assert!((120..=135).contains(&edge[3]), "{edge:?}");
        // Overlapping squares fill once.
        let mut overlap = Canvas::new(10, 10);
        let mut both = square(1.0, 1.0, 5.0);
        both.extend(square(3.0, 3.0, 5.0));
        overlap.fill(&both, FillRule::Nonzero, [0.0, 0.0, 0.0, 0.5], None);
        assert_eq!(overlap.pixel(4, 4)[3], 128);
    }

    #[test]
    fn a_square_inside_another_is_a_hole_under_the_even_odd_rule_alone() {
        // Both turn the same way, so only the even-odd rule tells the inner one apart.
        let mut ring = square(1.0, 1.0, 8.0);
        ring.extend(square(3.0, 3.0, 4.0));
        let black = [0.0, 0.0, 0.0, 1.0];
        let mut even_odd = Canvas::new(10, 10);
        even_odd.fill(&ring, FillRule::EvenOdd, black, None);
        assert_eq!(even_odd.pixel(2, 2)[3], 255);
        assert_eq!(even_odd.pixel(5, 5)[3], 0);
        assert_eq!(even_odd.pixel(8, 8)[3], 255);
        let mut nonzero = Canvas::new(10, 10);
        nonzero.fill(&ring, FillRule::Nonzero, black, None);
        assert_eq!(nonzero.pixel(5, 5)[3], 255);
        // A clip shaped the same way lets nothing through its hole.
        let clip = even_odd.clip_mask(&ring, FillRule::EvenOdd, None);
        assert_eq!((clip[2 * 10 + 2], clip[5 * 10 + 5]), (255, 0));
    }

    #[test]
    fn a_thick_strokes_corners_fill_solid() {
        let mut canvas = Canvas::new(40, 40);
        let square = [
            Command::Move(10.0, 10.0),
            Command::Line(30.0, 10.0),
            Command::Line(30.0, 30.0),
            Command::Line(10.0, 30.0),
            Command::Close,
        ];
        canvas.stroke(&square, &Pen::solid(6.0), [0.0, 0.0, 0.0, 1.0], None);
        for (x, y) in [(10, 10), (30, 10), (30, 30), (10, 30), (31, 9), (9, 31)] {
            assert_eq!(canvas.pixels[(y * 40 + x) * 4 + 3], 255, "({x}, {y})");
        }
    }

    #[test]
    fn a_clip_limits_a_fill_and_a_stroke_covers_its_width() {
        let mut canvas = Canvas::new(10, 10);
        let clip = canvas.clip_mask(&square(0.0, 0.0, 5.0), FillRule::Nonzero, None);
        canvas.fill(
            &square(0.0, 0.0, 10.0),
            FillRule::Nonzero,
            [0.0, 0.0, 1.0, 1.0],
            Some(&clip),
        );
        assert_eq!(canvas.pixel(2, 2)[3], 255);
        assert_eq!(canvas.pixel(7, 7)[3], 0);
        let mut lines = Canvas::new(10, 10);
        lines.stroke(
            &[Command::Move(0.0, 5.0), Command::Line(10.0, 5.0)],
            &Pen::solid(2.0),
            [0.0, 0.0, 0.0, 1.0],
            None,
        );
        assert_eq!(lines.pixel(5, 4)[3], 255);
        assert_eq!(lines.pixel(5, 2)[3], 0);
    }

    #[test]
    fn an_image_maps_its_top_row_to_the_top() {
        let mut canvas = Canvas::new(4, 4);
        // Two pixels tall: red on top, blue below.
        let pixels = [255, 0, 0, 255, 0, 0, 255, 255];
        canvas.image(&pixels, (1, 2), [4.0, 0.0, 0.0, -4.0, 0.0, 4.0], 1.0, None);
        assert_eq!(canvas.pixel(1, 0)[0], 255);
        assert_eq!(canvas.pixel(1, 3)[2], 255);
    }

    /// A page scanned at 600 dots an inch has more pixels than are drawn of it: read one in
    /// eight, its thin lines were gone and its letters ragged.
    #[test]
    fn a_picture_drawn_small_keeps_its_thin_lines() {
        // White, with a black line one pixel wide, drawn an eighth as large.
        let pixels: Vec<u8> = (0..64 * 64)
            .flat_map(|at| match at % 64 {
                30 => [0, 0, 0, 255],
                _ => [255; 4],
            })
            .collect();
        let mut canvas = Canvas::new(8, 8);
        canvas.image(
            &pixels,
            (64, 64),
            [8.0, 0.0, 0.0, -8.0, 0.0, 8.0],
            1.0,
            None,
        );
        assert_eq!(canvas.pixel(3, 4), [223, 223, 223, 255]);
        assert_eq!(canvas.pixel(5, 4), [255; 4]);
        // A clear pixel's colour is no part of the average.
        let edge = [255, 0, 0, 255, 0, 255, 0, 0];
        let mut canvas = Canvas::new(1, 1);
        canvas.image(&edge, (2, 1), [1.0, 0.0, 0.0, -1.0, 0.0, 1.0], 1.0, None);
        assert_eq!(canvas.pixel(0, 0), [127, 0, 0, 127]);
    }
}
