//! The studio a model is lit in: a photographer's room of soft panels (a broad key above left,
//! a thin rim behind right, a fill, a warm strip along the horizon, flags that shade the sides)
//! seen as a picture all round (`radiance`), the studio of the editor the stills were first
//! made in (`studio-environment.ts` there). Each channel's mean over the sphere is made one.
//!
//! What a surface of each roughness reflects of it is worked out here once, on the processor,
//! as a picture all round for each of `LEVELS` roughnesses (`Prefiltered`), each half the size
//! of the one before, so the renderer reads it as a texture's smaller copies; and the table a
//! physically based renderer reads to split a reflection's colour from its edge (`dfg`), as
//! three.js reads its own. The renderer then lights a model as three.js lit the stills: these
//! reflections at a fifth of their strength, three lights, and a soft light from all round that
//! is stronger from above.

use std::f32::consts::PI;

/// The widest picture of the studio, and how many roughnesses it is worked out for.
pub const WIDTH: usize = 512;
pub const HEIGHT: usize = 256;
pub const LEVELS: usize = 6;
/// Samples taken for each pixel of a rough level.
const SAMPLES: u32 = 192;
/// The side of the DFG table, and the samples taken for each of its cells.
pub const DFG_SIDE: usize = 16;
const DFG_SAMPLES: u32 = 1024;

/// A soft-edged panel of light, placed by its middle on the sphere.
struct Panel {
    azimuth: f32,
    elevation: f32,
    half_width: f32,
    half_height: f32,
    corner_radius: f32,
    radiance: [f32; 3],
}

const EDGE_SOFTNESS: f32 = 0.02;
const FLOOR: [f32; 3] = [0.034, 0.033, 0.032];
const CEILING_AT_HORIZON: [f32; 3] = [0.17, 0.17, 0.175];
const CEILING_AT_ZENITH: [f32; 3] = [0.62, 0.63, 0.66];
const FLOOR_TO_CEILING: [f32; 2] = [-0.03, 0.05];
const HORIZON_STRIP: (f32, f32, [f32; 3]) = (0.012, 0.022, [1.05, 0.88, 0.7]);
const COOL_WASH: (f32, f32, [f32; 3]) = (-0.07, 0.06, [0.075, 0.088, 0.105]);
const FLOOR_BOUNCE: (f32, f32, f32, [f32; 3]) = (0.0, -0.42, 0.38, [0.13, 0.125, 0.115]);
const KEY: Panel = Panel {
    azimuth: -0.22,
    elevation: 0.44,
    half_width: 0.6,
    half_height: 0.22,
    corner_radius: 0.07,
    radiance: [5.2, 5.2, 5.1],
};
const KEY_GLOW: (f32, [f32; 3]) = (0.09, [0.42, 0.34, 0.25]);
const RIM: Panel = Panel {
    azimuth: 2.45,
    elevation: 0.28,
    half_width: 0.05,
    half_height: 0.55,
    corner_radius: 0.03,
    radiance: [2.6, 2.7, 2.85],
};
const FILL: Panel = Panel {
    azimuth: -2.25,
    elevation: 0.2,
    half_width: 0.32,
    half_height: 0.3,
    corner_radius: 0.08,
    radiance: [0.85, 0.85, 0.85],
};
/// Flags shading the sides: azimuth, half width, the elevations they span, what they let by.
const FLAGS: (f32, f32, [f32; 2], f32) = (1.45, 0.36, [-0.25, 1.0], 0.08);

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn gaussian(offset: f32, width: f32) -> f32 {
    (-(offset / width).powi(2)).exp()
}

/// `to - from` as an angle between -π and π.
fn azimuth_delta(to: f32, from: f32) -> f32 {
    let delta = (to - from) % (2.0 * PI);
    if delta > PI {
        delta - 2.0 * PI
    } else if delta <= -PI {
        delta + 2.0 * PI
    } else {
        delta
    }
}

/// How far a direction is outside a panel's rounded rectangle, negative inside.
fn panel_distance(panel: &Panel, azimuth: f32, elevation: f32) -> f32 {
    let qx = azimuth_delta(azimuth, panel.azimuth).abs() * elevation.cos() - panel.half_width
        + panel.corner_radius;
    let qy = (elevation - panel.elevation).abs() - panel.half_height + panel.corner_radius;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - panel.corner_radius
}

fn coverage(panel: &Panel, azimuth: f32, elevation: f32) -> f32 {
    1.0 - smoothstep(
        -EDGE_SOFTNESS,
        EDGE_SOFTNESS,
        panel_distance(panel, azimuth, elevation),
    )
}

/// The light arriving from the unit direction `(x, y, z)`, y up, before normalizing.
pub fn radiance(x: f32, y: f32, z: f32) -> [f32; 3] {
    let elevation = y.clamp(-1.0, 1.0).asin();
    let azimuth = x.atan2(z);
    let ceiling_blend = smoothstep(0.0, 1.0, y);
    let sky = smoothstep(FLOOR_TO_CEILING[0], FLOOR_TO_CEILING[1], elevation);
    let strip = gaussian(elevation - HORIZON_STRIP.0, HORIZON_STRIP.1);
    let wash = gaussian(elevation - COOL_WASH.0, COOL_WASH.1);
    let bounce = gaussian(azimuth_delta(azimuth, FLOOR_BOUNCE.0), FLOOR_BOUNCE.2)
        * gaussian(elevation - FLOOR_BOUNCE.1, FLOOR_BOUNCE.2);
    let (flag_azimuth, flag_half, [flag_low, flag_high], flag_shade) = FLAGS;
    let edge = EDGE_SOFTNESS;
    let flagged = smoothstep(
        flag_half + edge,
        flag_half - edge,
        (azimuth.abs() - flag_azimuth).abs(),
    ) * smoothstep(flag_low - edge, flag_low + edge, elevation)
        * smoothstep(flag_high + edge, flag_high - edge, elevation);
    let shade = 1.0 - flagged * (1.0 - flag_shade);
    let key_distance = panel_distance(&KEY, azimuth, elevation);
    let key = coverage(&KEY, azimuth, elevation);
    let glow = if key_distance > 0.0 {
        (-key_distance / KEY_GLOW.0).exp()
    } else {
        0.0
    };
    let rim = coverage(&RIM, azimuth, elevation);
    let fill = coverage(&FILL, azimuth, elevation);
    std::array::from_fn(|c| {
        let ceiling =
            CEILING_AT_HORIZON[c] + (CEILING_AT_ZENITH[c] - CEILING_AT_HORIZON[c]) * ceiling_blend;
        let room = FLOOR[c]
            + (ceiling - FLOOR[c]) * sky
            + HORIZON_STRIP.2[c] * strip
            + COOL_WASH.2[c] * wash * (1.0 - sky)
            + FLOOR_BOUNCE.3[c] * bounce * (1.0 - sky);
        room * shade
            + KEY.radiance[c] * key
            + KEY_GLOW.1[c] * glow * (1.0 - key)
            + RIM.radiance[c] * rim
            + FILL.radiance[c] * fill
    })
}

/// The unit direction a picture all round shows at `(u, v)`, both 0 to 1, v down from the top:
/// u is the angle from +x towards +z, as three.js lays out such a picture.
fn direction_at(u: f32, v: f32) -> [f32; 3] {
    let elevation = (0.5 - v) * PI;
    let around = (u - 0.5) * 2.0 * PI;
    [
        around.cos() * elevation.cos(),
        elevation.sin(),
        around.sin() * elevation.cos(),
    ]
}

/// Where a picture all round shows the unit direction `d`, as `(u, v)`.
fn place_of(d: [f32; 3]) -> (f32, f32) {
    let u = d[2].atan2(d[0]) / (2.0 * PI) + 0.5;
    let v = 0.5 - d[1].clamp(-1.0, 1.0).asin() / PI;
    (u, v)
}

/// A picture all round in linear RGB, rows top to bottom.
#[derive(Clone, Debug)]
pub struct Round {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<[f32; 3]>,
}

impl Round {
    /// Its colour at `(u, v)`, blended between the four nearest pixels, u wrapping round.
    fn at(&self, u: f32, v: f32) -> [f32; 3] {
        let x = u * self.width as f32 - 0.5;
        let y = (v * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let column = |offset: f32| (x0 + offset).rem_euclid(self.width as f32) as usize;
        let row = |offset: f32| ((y0 + offset) as usize).min(self.height - 1);
        let pixel = |c: usize, r: usize| self.rgb[r * self.width + c];
        let (a, b) = (pixel(column(0.0), row(0.0)), pixel(column(1.0), row(0.0)));
        let (c, d) = (pixel(column(0.0), row(1.0)), pixel(column(1.0), row(1.0)));
        std::array::from_fn(|k| {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bottom = c[k] + (d[k] - c[k]) * fx;
            top + (bottom - top) * fy
        })
    }

    /// Half its size each way, each pixel the mean of four.
    fn halved(&self) -> Self {
        let (width, height) = (self.width / 2, self.height / 2);
        let rgb = (0..width * height)
            .map(|at| {
                let (x, y) = (at % width * 2, at / width * 2);
                let pixel = |dx: usize, dy: usize| self.rgb[(y + dy) * self.width + x + dx];
                std::array::from_fn(|k| {
                    (pixel(0, 0)[k] + pixel(1, 0)[k] + pixel(0, 1)[k] + pixel(1, 1)[k]) / 4.0
                })
            })
            .collect();
        Self { width, height, rgb }
    }
}

/// The studio as a picture all round, each channel's mean over the sphere made one.
pub fn picture() -> Round {
    let mut rgb = Vec::with_capacity(WIDTH * HEIGHT);
    let (mut sums, mut weight) = ([0.0f64; 3], 0.0f64);
    for row in 0..HEIGHT {
        let v = (row as f32 + 0.5) / HEIGHT as f32;
        let area = f64::from(((0.5 - v) * PI).cos());
        for column in 0..WIDTH {
            let [x, y, z] = direction_at((column as f32 + 0.5) / WIDTH as f32, v);
            let light = radiance(x, y, z);
            for k in 0..3 {
                sums[k] += f64::from(light[k]) * area;
            }
            weight += area;
            rgb.push(light);
        }
    }
    let means = sums.map(|sum| (sum / weight) as f32);
    for pixel in &mut rgb {
        for k in 0..3 {
            pixel[k] /= means[k];
        }
    }
    Round {
        width: WIDTH,
        height: HEIGHT,
        rgb,
    }
}

/// Point `index` of `count` in the Hammersley set, spread evenly over the unit square.
fn hammersley(index: u32, count: u32) -> (f32, f32) {
    (
        index as f32 / count as f32,
        index.reverse_bits() as f32 / 4_294_967_296.0,
    )
}

/// A direction of the GGX lobe of roughness `alpha` about +z, for the square's point `(a, b)`.
fn ggx_half(alpha: f32, a: f32, b: f32) -> [f32; 3] {
    let phi = 2.0 * PI * a;
    let cos_theta = ((1.0 - b) / (1.0 + (alpha * alpha - 1.0) * b)).sqrt();
    let sin_theta = (1.0 - cos_theta * cos_theta).max(0.0).sqrt();
    [sin_theta * phi.cos(), sin_theta * phi.sin(), cos_theta]
}

/// Two unit vectors at right angles to `n` and each other.
fn frame_around(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let up = if n[1].abs() < 0.999 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let tangent = cross(up, n);
    let length = tangent.iter().map(|axis| axis * axis).sum::<f32>().sqrt();
    let tangent = tangent.map(|axis| axis / length);
    (tangent, cross(n, tangent))
}

/// What a surface of `roughness` facing `n` reflects of `pyramid` (the picture and its
/// halvings), seen straight on, as a GGX lobe; each sample reads the halving whose pixels are
/// about its share of the lobe, so a few samples see the whole of it.
fn prefiltered_at(pyramid: &[Round], n: [f32; 3], roughness: f32) -> [f32; 3] {
    let alpha = roughness * roughness;
    let (tangent, bitangent) = frame_around(n);
    let texel = 4.0 * PI / (WIDTH * HEIGHT) as f32;
    let (mut sum, mut weight) = ([0.0f32; 3], 0.0f32);
    for index in 0..SAMPLES {
        let (a, b) = hammersley(index, SAMPLES);
        let h = ggx_half(alpha, a, b);
        let half: [f32; 3] =
            std::array::from_fn(|k| tangent[k] * h[0] + bitangent[k] * h[1] + n[k] * h[2]);
        let n_dot_h = h[2];
        let l: [f32; 3] = std::array::from_fn(|k| 2.0 * n_dot_h * half[k] - n[k]);
        let n_dot_l = (0..3).map(|k| n[k] * l[k]).sum::<f32>();
        if n_dot_l <= 0.0 {
            continue;
        }
        let a2 = alpha * alpha;
        let d = a2 / (PI * (n_dot_h * n_dot_h * (a2 - 1.0) + 1.0).powi(2));
        let share = 1.0 / (SAMPLES as f32 * (d / 4.0).max(1e-6));
        let level = (0.5 * (share / texel).log2() + 1.0).clamp(0.0, (pyramid.len() - 1) as f32);
        let (u, v) = place_of(l);
        let lower = &pyramid[level.floor() as usize];
        let upper = &pyramid[(level.ceil() as usize).min(pyramid.len() - 1)];
        let (low, high) = (lower.at(u, v), upper.at(u, v));
        let blend = level - level.floor();
        for k in 0..3 {
            sum[k] += (low[k] + (high[k] - low[k]) * blend) * n_dot_l;
        }
        weight += n_dot_l;
    }
    sum.map(|channel| channel / weight.max(1e-6))
}

/// The studio's reflections for `LEVELS` roughnesses, 0 to 1, each level half the size of the
/// one before; level 0 is the studio itself.
pub fn prefiltered() -> Vec<Round> {
    let source = picture();
    let mut pyramid = vec![source.clone()];
    while pyramid.last().is_some_and(|last| last.height > 4) {
        let next = pyramid[pyramid.len() - 1].halved();
        pyramid.push(next);
    }
    let mut levels = vec![source];
    for level in 1..LEVELS {
        let roughness = level as f32 / (LEVELS - 1) as f32;
        let (width, height) = (WIDTH >> level, HEIGHT >> level);
        let pixel = |at: usize| {
            let n = direction_at(
                (at % width) as f32 / width as f32 + 0.5 / width as f32,
                (at / width) as f32 / height as f32 + 0.5 / height as f32,
            );
            prefiltered_at(&pyramid, n, roughness)
        };
        let rgb = across_threads(width * height, &pixel);
        levels.push(Round { width, height, rgb });
    }
    levels
}

/// `make(0) .. make(count - 1)`, worked out on as many threads as the machine has.
fn across_threads(count: usize, make: &(impl Fn(usize) -> [f32; 3] + Sync)) -> Vec<[f32; 3]> {
    let threads = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .max(1);
    let share = count.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..count)
            .step_by(share)
            .map(|start| {
                scope.spawn(move || {
                    (start..(start + share).min(count))
                        .map(make)
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap_or_default())
            .collect()
    })
}

/// The DFG table: for a roughness (across, 0 to 1) and the cosine between the normal and the
/// view (down, 0 to 1), the scale and bias of a surface's reflectance at its edge, read at
/// cell centres as three.js reads its own.
pub fn dfg() -> Vec<[f32; 2]> {
    let mut table = Vec::with_capacity(DFG_SIDE * DFG_SIDE);
    for row in 0..DFG_SIDE {
        let n_dot_v = ((row as f32 + 0.5) / DFG_SIDE as f32).max(1e-4);
        for column in 0..DFG_SIDE {
            let roughness = (column as f32 + 0.5) / DFG_SIDE as f32;
            table.push(dfg_cell(roughness, n_dot_v));
        }
    }
    table
}

fn dfg_cell(roughness: f32, n_dot_v: f32) -> [f32; 2] {
    let alpha = roughness * roughness;
    let view = [(1.0 - n_dot_v * n_dot_v).sqrt(), 0.0, n_dot_v];
    let (mut scale, mut bias) = (0.0, 0.0);
    for index in 0..DFG_SAMPLES {
        let (a, b) = hammersley(index, DFG_SAMPLES);
        let h = ggx_half(alpha, a, b);
        let v_dot_h = (0..3).map(|k| view[k] * h[k]).sum::<f32>();
        let l_z = 2.0 * v_dot_h * h[2] - view[2];
        if l_z <= 0.0 || v_dot_h <= 0.0 {
            continue;
        }
        let (n_dot_l, n_dot_h) = (l_z, h[2]);
        let a2 = alpha * alpha;
        let visibility_v = n_dot_l * (n_dot_v * n_dot_v * (1.0 - a2) + a2).sqrt();
        let visibility_l = n_dot_v * (n_dot_l * n_dot_l * (1.0 - a2) + a2).sqrt();
        let visibility = 0.5 / (visibility_v + visibility_l).max(1e-6);
        let weighted = visibility * 4.0 * n_dot_l * v_dot_h / n_dot_h;
        let edge = (1.0 - v_dot_h).powi(5);
        scale += (1.0 - edge) * weighted;
        bias += edge * weighted;
    }
    [scale / DFG_SAMPLES as f32, bias / DFG_SAMPLES as f32]
}

/// `value` as a half float's bits, rounded to the nearest.
pub fn half(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mantissa = bits & 0x7f_ffff;
    if value.is_nan() {
        return sign | 0x7e00;
    }
    if exponent >= 31 {
        return sign | 0x7c00;
    }
    if exponent <= 0 {
        if exponent < -10 {
            return sign;
        }
        let full = mantissa | 0x80_0000;
        let shift = (14 - exponent) as u32;
        let rounded = (full + (1 << (shift - 1))) >> shift;
        return sign | rounded as u16;
    }
    let rounded = (mantissa + 0x1000) >> 13;
    if rounded & 0x400 != 0 {
        return sign | (((exponent + 1) as u16) << 10);
    }
    sign | ((exponent as u16) << 10) | rounded as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_studio_is_bright_above_dark_below_and_averages_one() {
        let round = picture();
        let (mut sums, mut weight) = ([0.0f64; 3], 0.0f64);
        for row in 0..HEIGHT {
            let area = f64::from(((0.5 - (row as f32 + 0.5) / HEIGHT as f32) * PI).cos());
            for column in 0..WIDTH {
                for (sum, light) in sums.iter_mut().zip(round.rgb[row * WIDTH + column]) {
                    *sum += f64::from(light) * area;
                }
                weight += area;
            }
        }
        for sum in sums {
            assert!((sum / weight - 1.0).abs() < 1e-4);
        }
        let above = radiance(0.0, 1.0, 0.0)[0];
        let below = radiance(0.0, -1.0, 0.0)[0];
        assert!(above > 10.0 * below);
        // The key light, up and to the left in front: brightest of all.
        let key = radiance(
            KEY.azimuth.sin() * KEY.elevation.cos(),
            KEY.elevation.sin(),
            KEY.azimuth.cos() * KEY.elevation.cos(),
        );
        assert!(key[0] > 5.0);
    }

    #[test]
    fn a_direction_and_its_place_in_the_picture_agree() {
        for d in [
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.6, 0.8, 0.0],
            [-0.48, -0.6, 0.64],
        ] {
            let (u, v) = place_of(d);
            let back = direction_at(u, v);
            for k in 0..3 {
                assert!((back[k] - d[k]).abs() < 1e-5, "{d:?} {back:?}");
            }
        }
    }

    #[test]
    fn a_rougher_reflection_is_softer_and_keeps_the_light() {
        let pyramid: Vec<Round> = {
            let mut all = vec![picture()];
            while all.last().is_some_and(|last| last.height > 4) {
                let next = all[all.len() - 1].halved();
                all.push(next);
            }
            all
        };
        let toward_key = [
            KEY.azimuth.sin() * KEY.elevation.cos(),
            KEY.elevation.sin(),
            KEY.azimuth.cos() * KEY.elevation.cos(),
        ];
        let sharp = prefiltered_at(&pyramid, toward_key, 0.2)[0];
        let rough = prefiltered_at(&pyramid, toward_key, 1.0)[0];
        assert!(sharp > rough, "{sharp} {rough}");
        assert!(rough > 0.3 && rough < 3.0, "{rough}");
    }

    #[test]
    fn the_dfg_table_holds_what_a_smooth_and_a_rough_surface_reflect() {
        let table = dfg();
        // Smooth and seen straight on: all of the reflectance, no edge.
        let [scale, bias] = table[(DFG_SIDE - 1) * DFG_SIDE];
        assert!(scale > 0.95 && bias < 0.02, "{scale} {bias}");
        // Grazing: mostly edge.
        let [scale, bias] = table[0];
        assert!(bias > scale, "{scale} {bias}");
        // Rough loses energy to single scattering.
        let [scale, bias] = table[(DFG_SIDE - 1) * DFG_SIDE + DFG_SIDE - 1];
        assert!(scale + bias < 0.9, "{scale} {bias}");
    }

    #[test]
    fn a_half_float_holds_what_it_can() {
        assert_eq!(half(1.0), 0x3c00);
        assert_eq!(half(-2.0), 0xc000);
        assert_eq!(half(0.0), 0);
        assert_eq!(half(65504.0), 0x7bff);
        assert_eq!(half(1e9), 0x7c00);
        assert_eq!(half(0.5), 0x3800);
        assert_eq!(half(6.0e-5), 0x03ef);
    }
}
