//! A model's still: the model at its still's angle, framed to its square on nothing, drawn at
//! twice its size and halved so its edges are smooth, as a PNG. `model_still` keeps them.

use super::draw::{self, PICTURE};
use super::look::Look;
use super::Undrawn;
use std::path::Path;

/// A still's side, in pixels.
pub const SIDE: u32 = 640;
/// A still is drawn this many times larger each way, then shrunk.
const OVERSAMPLE: u32 = 2;

/// The still of the model at `path`, as a PNG.
pub fn draw(path: &Path) -> Result<Vec<u8>, Undrawn> {
    let scene = super::scene(path)?;
    let gpu = crate::gpu().map_err(|error| Undrawn(error.0))?;
    let renderer = draw::shared().map_err(Undrawn)?;
    let model = renderer.upload(&scene);
    let side = SIDE * OVERSAMPLE;
    let size = (side, side);
    let canvas = renderer.canvas(size, PICTURE);
    let target = draw::target(&gpu, size, PICTURE);
    let view = target.create_view(&Default::default());
    let commands = renderer.draw(
        &model,
        &Look::rest(),
        &canvas,
        &view,
        wgpu::Color::TRANSPARENT,
    );
    let drawn = draw::read_back(&gpu, &target, size, commands).map_err(Undrawn)?;
    let rgba = shrunk(&drawn, side, OVERSAMPLE);
    if rgba.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
        return Err(Undrawn("the model drew nothing to show".to_owned()));
    }
    Ok(crate::deck::picture::encode_png(SIDE, SIDE, &rgba))
}

/// `premultiplied` (a `side` × `side` picture whose colour is multiplied by its alpha) at a
/// `by`th of its size, each pixel the mean of `by` × `by`, with straight alpha.
fn shrunk(premultiplied: &[u8], side: u32, by: u32) -> Vec<u8> {
    let small = side / by;
    (0..small * small)
        .flat_map(|at| {
            straight(
                summed(premultiplied, side, by, at % small, at / small),
                by * by,
            )
        })
        .collect()
}

/// The sums of each channel over the `by` × `by` pixels that make pixel `x`, `y` of the
/// shrunk picture.
fn summed(premultiplied: &[u8], side: u32, by: u32, x: u32, y: u32) -> [u32; 4] {
    let mut sum = [0u32; 4];
    for (dx, dy) in (0..by * by).map(|at| (at % by, at / by)) {
        let at = (((y * by + dy) * side + x * by + dx) * 4) as usize;
        for (channel, total) in sum.iter_mut().enumerate() {
            *total += u32::from(premultiplied[at + channel]);
        }
    }
    sum
}

/// A pixel from the sums of `count` premultiplied pixels, with straight alpha.
fn straight(sum: [u32; 4], count: u32) -> [u8; 4] {
    let alpha = sum[3];
    let colour = |total: u32| {
        let straight = (total * 255 + alpha / 2).checked_div(alpha).unwrap_or(0);
        straight.min(255) as u8
    };
    [
        colour(sum[0]),
        colour(sum[1]),
        colour(sum[2]),
        ((alpha + count / 2) / count) as u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_is_shrunk_with_its_edges_kept_in_their_colour() {
        // Two by two: a red pixel fully covered, three uncovered.
        let premultiplied = [[200, 0, 0, 255], [0; 4], [0; 4], [0; 4]].concat();
        assert_eq!(shrunk(&premultiplied, 2, 2), [200, 0, 0, 64]);
        assert_eq!(shrunk(&[0; 16], 2, 2), [0; 4]);
    }

    /// A cube, drawn: its still is square, the cube covers its middle and nothing its corners.
    #[test]
    fn a_cube_draws_a_still_framed_in_its_square() {
        let folder = tempfile::tempdir().unwrap();
        let cube = folder.path().join("Cube.glb");
        let positions: Vec<[f32; 3]> = (0..8)
            .map(|at| {
                [
                    (at & 1) as f32,
                    ((at >> 1) & 1) as f32,
                    ((at >> 2) & 1) as f32,
                ]
            })
            .collect();
        let triangles = vec![
            [0, 2, 1],
            [1, 2, 3],
            [4, 5, 6],
            [5, 7, 6],
            [0, 1, 4],
            [1, 5, 4],
            [2, 6, 3],
            [3, 6, 7],
            [0, 4, 2],
            [2, 4, 6],
            [1, 3, 5],
            [3, 7, 5],
        ];
        let mesh = crate::mesh::Mesh {
            positions,
            colours: None,
            triangles,
        };
        std::fs::write(&cube, crate::mesh::write_glb(&mesh)).unwrap();
        let png = match draw(&cube) {
            Ok(png) => png,
            // A machine with no graphics adapter has nothing to draw with.
            Err(Undrawn(why)) if why.contains("adapter") => return eprintln!("not run: {why}"),
            Err(why) => panic!("{why}"),
        };
        let picture = super::super::picture::decode(&png).expect("a PNG");
        assert_eq!((picture.width, picture.height), (SIDE, SIDE));
        let pixel = |x: u32, y: u32| {
            let at = ((y * SIDE + x) * 4) as usize;
            &picture.rgba[at..at + 4]
        };
        assert_eq!(pixel(0, 0)[3], 0);
        assert_eq!(pixel(SIDE - 1, SIDE - 1)[3], 0);
        let middle = pixel(SIDE / 2, SIDE / 2);
        assert_eq!(middle[3], 255);
        // Clay grey, lit: neither black nor blown out.
        assert!(middle[0] > 40 && middle[0] < 250, "{middle:?}");
    }
}
