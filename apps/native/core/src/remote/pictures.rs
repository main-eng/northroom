//! The pictures a person sent, small enough to be sent to a device at once. A screenshot can be
//! five megabytes, and a conversation shows it no larger than a stamp until it is pressed.

use crate::model::picture::decode;
use std::path::Path;

/// How many pixels the longer side of a small picture keeps at least: what a phone draws in the
/// widest place it has for one, at three to a point.
const SMALL: u32 = 720;
/// A file no larger than this is sent as it is.
const LIGHT: usize = 256 * 1024;

/// Whether `bytes` are sent as they are: they are light, or a JPEG or a HEIC, which are small for
/// their pixels and say themselves which way up they are. `decode` does not turn a picture.
fn goes_whole(bytes: &[u8]) -> bool {
    bytes.len() <= LIGHT || bytes.starts_with(&[0xff, 0xd8]) || bytes.get(4..8) == Some(b"ftyp")
}

/// The picture at `path` to be drawn small, as a file a device reads: a PNG of it at a whole
/// share of its size, or the file itself when that goes whole or has few pixels.
pub fn small(path: &Path) -> Option<Vec<u8>> {
    crate::media::picture_size_once(path)?;
    let bytes = std::fs::read(path).ok()?;
    if goes_whole(&bytes) {
        return Some(bytes);
    }
    let shrunk = decode(&bytes).and_then(|picture| {
        let by = picture.width.max(picture.height) / SMALL;
        (by > 1).then(|| {
            let size = (picture.width, picture.height);
            let ((width, height), rgba) = shrunk(&picture.rgba, size, by);
            crate::deck::picture::encode_png(width, height, &rgba)
        })
    });
    Some(shrunk.unwrap_or(bytes))
}

/// `rgba` (`width` × `height` pixels with straight alpha) at a `by`th of its size, each pixel the
/// mean of the `by` × `by` it stands for, or of as many of them as there are at the edges.
fn shrunk(rgba: &[u8], (width, height): (u32, u32), by: u32) -> ((u32, u32), Vec<u8>) {
    let small = (width.div_ceil(by), height.div_ceil(by));
    let mut drawn = Vec::with_capacity(small.0 as usize * small.1 as usize * 4);
    for (y, x) in (0..small.1).flat_map(|y| (0..small.0).map(move |x| (y, x))) {
        // The colours weigh as much as they show, so a clear pixel's does not tint its neighbours.
        let (mut colour, mut alpha, mut count) = ([0_u64; 3], 0_u64, 0_u64);
        for row in y * by..((y + 1) * by).min(height) {
            let at = |x: u32| (row as usize * width as usize + x as usize) * 4;
            let across = &rgba[at(x * by)..at(((x + 1) * by).min(width))];
            for pixel in across.as_chunks::<4>().0 {
                let shows = u64::from(pixel[3]);
                for (sum, channel) in colour.iter_mut().zip(pixel) {
                    *sum += u64::from(*channel) * shows;
                }
                alpha += shows;
                count += 1;
            }
        }
        drawn.extend(colour.map(|sum| sum.checked_div(alpha).unwrap_or(0) as u8));
        drawn.push((alpha / count) as u8);
    }
    (small, drawn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::picture::encode_png;

    #[test]
    fn a_heavy_picture_is_sent_at_a_share_of_its_size_and_a_light_one_as_it_is() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("a.png");
        // Noise, which no compression makes light.
        let mut seed = 1_u32;
        let mut noise = |count: usize| -> Vec<u8> {
            std::iter::repeat_with(|| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            })
            .take(count)
            .collect()
        };
        let heavy = encode_png(1501, 200, &noise(1501 * 200 * 4));
        std::fs::write(&path, &heavy).expect("a picture");
        let sent = decode(&small(&path).expect("small")).expect("a picture");
        assert_eq!((sent.width, sent.height), (751, 100));
        let light = encode_png(1600, 20, &vec![255; 1600 * 20 * 4]);
        std::fs::write(&path, &light).expect("a picture");
        assert_eq!(small(&path), Some(light));
        // A photo from a phone held upright is upright there too.
        for says_its_turn in [&b"\0\0\0\x24ftypheic"[..], &[0xff, 0xd8, 0xff]] {
            let photo = [says_its_turn, &vec![0; LIGHT]].concat();
            assert!(goes_whole(&photo));
        }
        assert!(!goes_whole(&heavy));
        // One that is heavy with few pixels has nothing to lose.
        let square = encode_png(400, 400, &noise(400 * 400 * 4));
        std::fs::write(&path, &square).expect("a picture");
        assert!(square.len() > LIGHT);
        assert_eq!(small(&path), Some(square));
        std::fs::write(&path, "words").expect("no picture");
        assert_eq!(small(&path), None);
    }

    #[test]
    fn a_small_pixel_is_the_mean_of_what_shows_of_those_it_stands_for() {
        let (red, clear) = ([200, 0, 0, 255], [0, 250, 0, 0]);
        // Three across and one down, by two: the last stands for one alone.
        let row = [red, clear, red].concat();
        let (size, drawn) = shrunk(&row, (3, 1), 2);
        assert_eq!(size, (2, 1));
        assert_eq!(drawn, [200, 0, 0, 127, 200, 0, 0, 255]);
        assert_eq!(shrunk(&clear, (1, 1), 2).1, [0, 0, 0, 0]);
    }
}
