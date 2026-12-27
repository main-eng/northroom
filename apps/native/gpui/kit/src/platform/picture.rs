//! A picture's file as a PNG, which every program that takes a pasted picture reads.

use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use std::path::Path;

/// The first bytes of every PNG.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The picture file at `path` as a PNG at its own size: its own bytes when it is one, else drawn
/// upright, in the colours it has in the window. `None` when it can't be read as a picture.
pub fn png_of(path: &str) -> Option<Vec<u8>> {
    let file = std::fs::read(Path::new(path)).ok()?;
    if file.starts_with(PNG) {
        return Some(file);
    }
    drop(file);
    let mut picture = crate::lists::thumbs::whole_picture(path)?;
    for pixel in picture.bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let mut png = Vec::new();
    let encoder = PngEncoder::new(&mut png);
    // On a Mac the pixels are in the window's wide colours, which a PNG without their profile
    // would be read as duller ones.
    #[cfg(target_os = "macos")]
    let encoder = {
        let mut encoder = encoder;
        encoder.set_icc_profile(super::pixels_profile()?).ok()?;
        encoder
    };
    encoder
        .write_image(
            &picture.bgra,
            picture.width,
            picture.height,
            ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(png)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, RgbImage};

    #[test]
    fn a_png_is_copied_as_it_is_and_another_picture_as_one_of_its_size() {
        let folder = std::env::temp_dir().join(format!("nr-png-of-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let write = |name: &str, format| {
            let path = folder.join(name);
            let picture = RgbImage::from_fn(6, 3, |_, _| image::Rgb([200, 40, 40]));
            picture.save_with_format(&path, format).expect("a picture");
            path.to_string_lossy().into_owned()
        };
        let png = write("a.png", ImageFormat::Png);
        assert_eq!(png_of(&png), std::fs::read(&png).ok());

        let photo = png_of(&write("a.bmp", ImageFormat::Bmp)).expect("a PNG");
        let read = image::load_from_memory_with_format(&photo, ImageFormat::Png);
        let read = read.expect("a PNG that reads").into_rgba8();
        assert_eq!(read.dimensions(), (6, 3));
        assert_eq!(read.get_pixel(0, 0).0[3], 255);

        let words = folder.join("a.txt");
        std::fs::write(&words, "no picture").expect("a file");
        assert_eq!(png_of(&words.to_string_lossy()), None);
        std::fs::remove_dir_all(&folder).expect("the folder goes");
    }
}
