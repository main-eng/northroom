//! What a skin's picture gives the theme (ADR-0027): a palette for each mode, taken from the
//! picture's own colours as Android's Material You and pywal take them, and for each mode the
//! spot text is worst over, since the picture shows sharp behind the window. The shell decodes the
//! picture with the system's codecs (ADR-0004) and hands its pixels here.

use super::daylight::Light;
use crate::theme::{
    contrast_ratio, oklch_to_srgb8, raise_contrast, relative_luminance, srgb8_to_oklch, Mode, Oklch,
};

use std::sync::Arc;

/// A picture's pixels, `width` × `height`, four bytes each in the order the shell's decoders
/// give them: blue, green, red, alpha.
#[derive(Clone, Copy)]
pub struct Pixels<'a> {
    pub width: usize,
    pub height: usize,
    pub bgra: &'a [u8],
}

/// The colours a picture gives one mode, `#RRGGBB`.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub background: String,
    pub foreground: String,
    /// The picture's most vivid hue, or the text colour for a picture with none.
    pub accent: String,
}

/// What a picture gives the theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub light: Palette,
    pub dark: Palette,
    pub worst_light: [u8; 3],
    pub worst_dark: [u8; 3],
    /// The same where the picture shows only through frosted glass (`crate::scene`).
    pub frosted_light: [u8; 3],
    pub frosted_dark: [u8; 3],
    /// What the worst spots were looked for in, to look again while two pictures show at once.
    spots: Arc<[[u8; 3]]>,
    frosted: Arc<[[u8; 3]]>,
}

impl Reading {
    pub fn palette(&self, mode: Mode) -> &Palette {
        match mode {
            Mode::Light => &self.light,
            Mode::Dark => &self.dark,
        }
    }

    pub fn worst(&self, mode: Mode) -> [u8; 3] {
        match mode {
            Mode::Light => self.worst_light,
            Mode::Dark => self.worst_dark,
        }
    }

    pub fn frosted(&self, mode: Mode) -> [u8; 3] {
        match mode {
            Mode::Light => self.frosted_light,
            Mode::Dark => self.frosted_dark,
        }
    }

    /// The spot text of `mode` is worst over where the picture shows blurred, by as much of the
    /// most glass blurs as `blur` says: none of it is the picture as it is. Between the two it
    /// passes from one to the other, and a spot worse than it is held to it
    /// (`Theme::glass_holds`).
    pub fn blurred(&self, mode: Mode, blur: f32) -> [u8; 3] {
        between(self.worst(mode), self.frosted(mode), blur)
    }

    /// `blurred`, while this picture of the day passes into that of the `night` under `light`.
    pub fn passing(&self, night: &Self, light: Light, mode: Mode, blur: f32) -> [u8; 3] {
        between(
            passing((&self.spots, &night.spots), light, mode),
            passing((&self.frosted, &night.frosted), light, mode),
            blur,
        )
    }
}

/// The worst of the cells of a day that passes into its night under `light`, for text of `mode`.
fn passing((day, night): (&[[u8; 3]], &[[u8; 3]]), light: Light, mode: Mode) -> [u8; 3] {
    if day.len() != night.len() {
        // Of pictures too small to compare spot by spot, the worse is the worst.
        return worst(&[worst(day, mode), worst(night, mode)], mode);
    }
    let mixed: Vec<[u8; 3]> = day
        .iter()
        .zip(night.iter())
        .map(|(day, night)| {
            [0, 1, 2].map(|at| {
                let between =
                    f32::from(day[at]) + (f32::from(night[at]) - f32::from(day[at])) * light.night;
                let warmed = between * (1.0 + (WARM[at] - 1.0) * light.warm);
                warmed.round().clamp(0.0, 255.0) as u8
            })
        })
        .collect();
    worst(&mixed, mode)
}

/// The colour `share` of the way from one to the other.
fn between(from: [u8; 3], to: [u8; 3], share: f32) -> [u8; 3] {
    let share = share.clamp(0.0, 1.0);
    [0, 1, 2].map(|at| {
        let (from, to) = (f32::from(from[at]), f32::from(to[at]));
        (from + (to - from) * share).round() as u8
    })
}

/// What a low sun does to a picture's red, green and blue at its warmest, as `scene.wgsl` does it.
pub const WARM: [f32; 3] = [1.08, 0.96, 0.82];

/// The palette is read from the picture shrunk to this many cells a side.
const SAMPLE: usize = 48;
/// The worst spot is looked for in the picture shrunk to cells about a word's size: some 16
/// points of a 1,280-point window, since the picture shows sharp and text may sit over any of it.
const SPOT_COLUMNS: usize = 80;
const SPOT_ROWS: usize = 50;
/// Frosted glass blurs the picture over about this share of it, so its worst spot is a cell of
/// these.
const FROSTED_COLUMNS: usize = 32;
const FROSTED_ROWS: usize = 18;
/// For dark-theme text the worst spot is the picture's brightest fiftieth, for light-theme text
/// its darkest: a peak alone (a star, a sun) would hide the picture behind every line, and the
/// veil is that thick only where text is (`theme::Veil`).
const WORST_SHARE: f64 = 0.98;
const HUE_BINS: usize = 36;
/// A hue weighs by its chroma squared, so a small vivid patch outweighs a wide dull one, as
/// Material You scores a picture's colours, and most near this lightness, where colour reads
/// strongest.
const VIVID_LIGHTNESS: f64 = 0.65;
const VIVID_FALLOFF: f64 = 1.4;
/// A picture whose cells' mean chroma is under this has no tint: its grounds are grey.
const NO_TINT: f64 = 0.005;
/// A picture whose strongest hues weigh under this a cell has no colour of its own (about a
/// chroma of 0.03 everywhere): its skin is monochrome.
const NO_VIVID_HUE: f64 = 4.5e-4;
const ACCENT_CHROMA: (f64, f64) = (0.12, 0.2);
/// An accent stands out from its ground by this ratio at least.
const ACCENT_MINIMUM_RATIO: f64 = 3.0;

/// What the picture gives, or `None` for no pixels.
pub fn read(pixels: &Pixels) -> Option<Reading> {
    let filled = pixels.width.checked_mul(pixels.height)?.checked_mul(4)?;
    if filled == 0 || pixels.bgra.len() < filled {
        return None;
    }
    let hues = Hues::of(&shrink(pixels, SAMPLE, SAMPLE));
    let spots = shrink(pixels, SPOT_COLUMNS, SPOT_ROWS);
    let frosted = shrink(pixels, FROSTED_COLUMNS, FROSTED_ROWS);
    Some(Reading {
        light: hues.palette(Mode::Light),
        dark: hues.palette(Mode::Dark),
        worst_light: worst(&spots, Mode::Light),
        worst_dark: worst(&spots, Mode::Dark),
        frosted_light: worst(&frosted, Mode::Light),
        frosted_dark: worst(&frosted, Mode::Dark),
        spots: spots.into(),
        frosted: frosted.into(),
    })
}

/// The picture as `columns` × `rows` cells, each the mean of the pixels it covers, as sRGB bytes.
/// Alpha is left out: a picture shows opaque.
fn shrink(pixels: &Pixels, columns: usize, rows: usize) -> Vec<[u8; 3]> {
    // A picture smaller than the cells asked for keeps its own pixels, so no cell is empty.
    let (columns, rows) = (columns.min(pixels.width), rows.min(pixels.height));
    let mut sums = vec![[0u64; 4]; columns * rows];
    for (index, pixel) in pixels
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .take(pixels.width * pixels.height)
        .enumerate()
    {
        let (x, y) = (index % pixels.width, index / pixels.width);
        let cell = &mut sums[(y * rows / pixels.height) * columns + x * columns / pixels.width];
        cell[0] += u64::from(pixel[2]);
        cell[1] += u64::from(pixel[1]);
        cell[2] += u64::from(pixel[0]);
        cell[3] += 1;
    }
    sums.iter()
        .map(|sum| {
            let count = sum[3].max(1);
            [0, 1, 2].map(|channel| ((sum[channel] + count / 2) / count) as u8)
        })
        .collect()
}

/// The spot text is worst over in `mode`.
fn worst(cells: &[[u8; 3]], mode: Mode) -> [u8; 3] {
    let mut sorted = cells.to_vec();
    sorted.sort_by(|a, b| relative_luminance(*a).total_cmp(&relative_luminance(*b)));
    let share = match mode {
        Mode::Dark => WORST_SHARE,
        Mode::Light => 1.0 - WORST_SHARE,
    };
    let last = sorted.len().saturating_sub(1);
    sorted
        .get((share * last as f64).round() as usize)
        .copied()
        .unwrap_or([128, 128, 128])
}

/// Chroma-weighted hue, summed as a vector so hues either side of 0° average well.
#[derive(Clone, Copy, Default)]
struct Bin {
    weight: f64,
    chroma: f64,
    x: f64,
    y: f64,
}

impl Bin {
    fn add(&mut self, color: Oklch, weight: f64) {
        let radians = color.h.to_radians();
        self.weight += weight;
        self.chroma += color.c * weight;
        self.x += radians.cos() * weight;
        self.y += radians.sin() * weight;
    }

    fn joined(self, other: Self) -> Self {
        Self {
            weight: self.weight + other.weight,
            chroma: self.chroma + other.chroma,
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }

    fn hue(self) -> f64 {
        self.y.atan2(self.x).to_degrees().rem_euclid(360.0)
    }
}

/// The picture's most vivid hue and its overall tint.
struct Hues {
    /// Hue and chroma of the accent, `None` for a picture without colour.
    accent: Option<(f64, f64)>,
    /// The hue the grounds and text lean toward, and how far.
    tint: (f64, f64),
}

impl Hues {
    fn of(cells: &[[u8; 3]]) -> Self {
        let mut bins = [Bin::default(); HUE_BINS];
        let mut whole = Bin::default();
        for color in cells.iter().map(|cell| srgb8_to_oklch(*cell)) {
            let vivid = (1.0 - (color.l - VIVID_LIGHTNESS).abs() * VIVID_FALLOFF).max(0.0);
            bins[(color.h / 10.0) as usize % HUE_BINS].add(color, color.c * color.c * vivid);
            whole.add(color, color.c);
        }
        // The strongest run of three neighbouring bins, so one hue split by a bin edge counts
        // as one.
        let best = (0..HUE_BINS)
            .map(|at| {
                bins[(at + HUE_BINS - 1) % HUE_BINS]
                    .joined(bins[at])
                    .joined(bins[(at + 1) % HUE_BINS])
            })
            .max_by(|a, b| a.weight.total_cmp(&b.weight))
            .unwrap_or_default();
        let cells = cells.len().max(1) as f64;
        let accent = (best.weight / cells > NO_VIVID_HUE).then(|| {
            let chroma = (best.chroma / best.weight).clamp(ACCENT_CHROMA.0, ACCENT_CHROMA.1);
            (best.hue(), chroma)
        });
        let tint = if whole.weight / cells > NO_TINT {
            (whole.hue(), 1.0)
        } else {
            (0.0, 0.0)
        };
        Self { accent, tint }
    }

    fn palette(&self, mode: Mode) -> Palette {
        let (hue, lean) = self.tint;
        let at = |l: f64, c: f64| Oklch {
            l,
            c: c * lean,
            h: hue,
        };
        let (background, foreground, accent_lightness) = match mode {
            Mode::Dark => (at(0.17, 0.025), at(0.95, 0.012), 0.78),
            Mode::Light => (at(0.965, 0.014), at(0.22, 0.02), 0.52),
        };
        let accent = self.accent.map_or(foreground, |(h, c)| {
            let wanted = Oklch {
                l: accent_lightness,
                c,
                h,
            };
            raise_contrast(wanted, &[background], ACCENT_MINIMUM_RATIO).0
        });
        debug_assert!(
            self.accent.is_none() || contrast_ratio(accent, background) >= ACCENT_MINIMUM_RATIO
        );
        Palette {
            background: hex(background),
            foreground: hex(foreground),
            accent: hex(accent),
        }
    }
}

fn hex(color: Oklch) -> String {
    let [red, green, blue] = oklch_to_srgb8(color);
    format!("#{red:02X}{green:02X}{blue:02X}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::hex_to_oklch;

    /// A picture `width` × `height` whose pixel at (x, y) is `paint(x, y)` as RGB.
    fn picture(width: usize, height: usize, paint: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        (0..width * height)
            .flat_map(|index| {
                let [r, g, b] = paint(index % width, index / width);
                [b, g, r, 255]
            })
            .collect()
    }

    fn read_of(width: usize, height: usize, bgra: &[u8]) -> Reading {
        read(&Pixels {
            width,
            height,
            bgra,
        })
        .expect("a reading")
    }

    fn hue_of(hex: &str) -> f64 {
        hex_to_oklch(hex).expect("hex").h
    }

    #[test]
    fn the_most_vivid_hue_is_the_accent_and_the_grounds_lean_toward_the_picture() {
        // Mostly a dim violet sky, with a pink band: pink is the vivid hue.
        let bgra = picture(200, 120, |_, y| {
            if (50..70).contains(&y) {
                [255, 120, 170]
            } else {
                [40, 30, 70]
            }
        });
        let reading = read_of(200, 120, &bgra);
        let pink = hex_to_oklch("#FF78AA").expect("pink").h;
        for mode in [Mode::Light, Mode::Dark] {
            let palette = reading.palette(mode);
            let gap = (hue_of(&palette.accent) - pink).rem_euclid(360.0);
            assert!(gap.min(360.0 - gap) < 15.0, "{mode:?} {}", palette.accent);
            let accent = hex_to_oklch(&palette.accent).expect("accent");
            let ground = hex_to_oklch(&palette.background).expect("ground");
            assert!(contrast_ratio(accent, ground) >= ACCENT_MINIMUM_RATIO - 0.01);
        }
        assert!(hex_to_oklch(&reading.dark.background).expect("ground").l < 0.25);
        assert!(hex_to_oklch(&reading.light.background).expect("ground").l > 0.9);
    }

    #[test]
    fn a_faint_tint_gives_grounds_that_lean_but_no_accent() {
        let bgra = picture(64, 64, |x, _| {
            let grey = (x * 3) as u8 + 40;
            [grey + 4, grey, grey.saturating_sub(2)]
        });
        let palette = read_of(64, 64, &bgra).dark;
        assert_eq!(palette.accent, palette.foreground);
    }

    #[test]
    fn a_picture_without_colour_gives_a_monochrome_skin() {
        let bgra = picture(64, 64, |x, _| [(x * 4) as u8; 3]);
        let reading = read_of(64, 64, &bgra);
        for mode in [Mode::Light, Mode::Dark] {
            let palette = reading.palette(mode);
            assert_eq!(palette.accent, palette.foreground, "{mode:?}");
            assert!(hex_to_oklch(&palette.background).expect("ground").c < 0.001);
        }
    }

    #[test]
    fn the_worst_spot_is_a_bright_fiftieth_for_dark_text_and_a_dark_fiftieth_for_light() {
        // Left fifth white, the rest mid grey, a single black pixel: a peak alone sets no veil.
        let bgra = picture(100, 50, |x, y| match (x, y) {
            (99, 49) => [0, 0, 0],
            (0..=19, _) => [255, 255, 255],
            _ => [100, 100, 100],
        });
        let reading = read_of(100, 50, &bgra);
        assert!(
            reading.worst(Mode::Dark)[0] > 240,
            "{:?}",
            reading.worst_dark
        );
        assert!(
            (90..=110).contains(&reading.worst(Mode::Light)[0]),
            "{:?}",
            reading.worst_light
        );
    }

    #[test]
    fn the_clearer_the_glass_the_nearer_its_worst_spot_is_the_picture_s_own() {
        // Fine lines, which frost has none of.
        let lines = picture(320, 200, |x, _| if x % 8 < 4 { [240; 3] } else { [0; 3] });
        let reading = read_of(320, 200, &lines);
        let [clear, half, frosted] =
            [0.0, 0.5, 1.0].map(|blur| reading.blurred(Mode::Dark, blur)[0]);
        assert_eq!(clear, reading.worst(Mode::Dark)[0]);
        assert_eq!(frosted, reading.frosted(Mode::Dark)[0]);
        assert!(frosted < half && half < clear, "{frosted} {half} {clear}");
    }

    #[test]
    fn while_two_pictures_pass_the_worst_spot_is_that_of_what_shows() {
        let plain = |tone: u8| read_of(100, 60, &picture(100, 60, |_, _| [tone; 3]));
        let (day, night) = (plain(220), plain(20));
        let at = |share: f32, blur| day.passing(&night, Light::by(share), Mode::Dark, blur);
        assert_eq!(at(0.0, 0.0), [220; 3]);
        assert_eq!(at(1.0, 1.0), [20; 3]);
        let [red, green, blue] = at(0.5, 1.0);
        assert!(red > green && green > blue, "warm at sunset");
        assert_eq!(green, 115);
        // A picture too small to have the same cells.
        let small = read_of(3, 2, &picture(3, 2, |_, _| [250; 3]));
        assert_eq!(
            day.passing(&small, Light::by(0.5), Mode::Dark, 0.0),
            [250; 3]
        );
    }

    #[test]
    fn no_pixels_is_no_reading() {
        let empty = Pixels {
            width: 0,
            height: 0,
            bgra: &[],
        };
        assert_eq!(read(&empty), None);
        let short = Pixels {
            width: 10,
            height: 10,
            bgra: &[0; 12],
        };
        assert_eq!(read(&short), None);
    }

    #[test]
    fn a_picture_smaller_than_the_sample_still_reads() {
        let bgra = picture(3, 2, |_, _| [200, 40, 40]);
        let reading = read_of(3, 2, &bgra);
        assert_eq!(reading.worst_dark, reading.worst_light);
    }
}
