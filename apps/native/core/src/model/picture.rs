//! A model's pictures (its textures) decoded through the system, as every picture is
//! (ADR-0004): Image I/O on a Mac, WIC on Windows, and on Linux the reader the shell draws
//! pictures with, which also reads what a Windows has no codec for (WebP). The pixels come out as stored, with no colour conversion, as a browser hands
//! them to WebGL for three.js: a normal map's numbers are not colours.

use super::gltf::Picture;

/// The most pixels a texture may have, so a picture claiming a huge size can't take all memory.
const PIXELS_MAX: usize = 1 << 26;

/// `bytes` decoded as 8-bit RGBA with straight alpha, rows top to bottom; `None` when the
/// system can't decode them.
#[cfg(target_os = "macos")]
pub fn decode(bytes: &[u8]) -> Option<Picture> {
    mac::decode(bytes)
}

#[cfg(target_os = "linux")]
pub fn decode(bytes: &[u8]) -> Option<Picture> {
    read(bytes)
}

#[cfg(target_os = "windows")]
pub fn decode(bytes: &[u8]) -> Option<Picture> {
    through_wic(bytes).or_else(|| read(bytes))
}

#[cfg(not(target_os = "macos"))]
fn read(bytes: &[u8]) -> Option<Picture> {
    use image::ImageDecoder as _;
    let decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let (width, height) = decoder.dimensions();
    if (width as usize).checked_mul(height as usize)? > PIXELS_MAX {
        return None;
    }
    let rgba = image::DynamicImage::from_decoder(decoder)
        .ok()?
        .into_rgba8();
    Some(Picture {
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

/// WIC reads pictures from files here, so the bytes are written to one first, in a folder of
/// the app's own, and read back through the reader every picture on Windows goes through.
#[cfg(target_os = "windows")]
fn through_wic(bytes: &[u8]) -> Option<Picture> {
    use std::io::Write as _;
    let folder = std::env::temp_dir().join("Northroom model pictures");
    std::fs::create_dir_all(&folder).ok()?;
    let file = folder.join(uuid::Uuid::new_v4().to_string());
    let mut temporary = std::fs::File::create_new(&file).ok()?;
    let written = temporary.write_all(bytes);
    drop(temporary);
    let still = written
        .ok()
        .and_then(|()| crate::media::texture(&file.to_string_lossy(), PIXELS_MAX));
    let _ = std::fs::remove_file(&file);
    let still = still?;
    let mut rgba = still.bgra;
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Picture {
        width: still.width,
        height: still.height,
        rgba,
    })
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Picture, PIXELS_MAX};
    use std::ffi::c_void;

    type CFTypeRef = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFDataCreate(allocator: CFTypeRef, bytes: *const u8, length: isize) -> CFTypeRef;
        fn CFRelease(object: CFTypeRef);
    }

    #[allow(non_upper_case_globals)]
    #[link(name = "ImageIO", kind = "framework")]
    extern "C" {
        fn CGImageSourceCreateWithData(data: CFTypeRef, options: CFTypeRef) -> CFTypeRef;
        fn CGImageSourceCreateImageAtIndex(
            source: CFTypeRef,
            index: usize,
            options: CFTypeRef,
        ) -> CFTypeRef;
    }

    #[allow(non_upper_case_globals)]
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        static kCGColorSpaceSRGB: CFTypeRef;
        fn CGImageGetWidth(image: CFTypeRef) -> usize;
        fn CGImageGetHeight(image: CFTypeRef) -> usize;
        fn CGImageGetColorSpace(image: CFTypeRef) -> CFTypeRef;
        fn CGColorSpaceGetModel(space: CFTypeRef) -> i32;
        fn CGColorSpaceCreateWithName(name: CFTypeRef) -> CFTypeRef;
        fn CGColorSpaceRetain(space: CFTypeRef) -> CFTypeRef;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: CFTypeRef,
            bitmap_info: u32,
        ) -> CFTypeRef;
        fn CGContextDrawImage(context: CFTypeRef, rect: Rect, image: CFTypeRef);
        fn CGContextSetBlendMode(context: CFTypeRef, mode: i32);
    }

    /// Core Graphics' RGB colour model.
    const RGB_MODEL: i32 = 1;
    /// Premultiplied alpha last, R, G, B, A in memory: what a bitmap context draws.
    const RGBA_PREMULTIPLIED: u32 = 1 | (4 << 12);
    /// `kCGBlendModeCopy`: the image's pixels replace the context's.
    const BLEND_COPY: i32 = 17;

    /// A Core Foundation object made here, released when dropped.
    struct Held(CFTypeRef);

    impl Drop for Held {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: owned here, from a Create or Retain call.
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn held(object: CFTypeRef) -> Option<Held> {
        (!object.is_null()).then_some(Held(object))
    }

    pub fn decode(bytes: &[u8]) -> Option<Picture> {
        // SAFETY: each object is made here and released by its `Held`; the context draws into
        // `rgba`, which is the size it was made for.
        unsafe {
            let data = held(CFDataCreate(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
            ))?;
            let source = held(CGImageSourceCreateWithData(data.0, std::ptr::null()))?;
            let image = held(CGImageSourceCreateImageAtIndex(
                source.0,
                0,
                std::ptr::null(),
            ))?;
            let (width, height) = (CGImageGetWidth(image.0), CGImageGetHeight(image.0));
            if width == 0 || height == 0 || width.checked_mul(height)? > PIXELS_MAX {
                return None;
            }
            // Drawn in the picture's own colour space, so no colour is converted; a grey or
            // indexed picture is spread to RGB in sRGB.
            let own = CGImageGetColorSpace(image.0);
            let space = if !own.is_null() && CGColorSpaceGetModel(own) == RGB_MODEL {
                held(CGColorSpaceRetain(own))?
            } else {
                held(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))?
            };
            let mut rgba = vec![0u8; width * height * 4];
            let context = held(CGBitmapContextCreate(
                rgba.as_mut_ptr().cast(),
                width,
                height,
                8,
                width * 4,
                space.0,
                RGBA_PREMULTIPLIED,
            ))?;
            CGContextSetBlendMode(context.0, BLEND_COPY);
            let all = Rect {
                x: 0.0,
                y: 0.0,
                width: width as f64,
                height: height as f64,
            };
            CGContextDrawImage(context.0, all, image.0);
            drop(context);
            unpremultiply(&mut rgba);
            Some(Picture {
                width: width as u32,
                height: height as u32,
                rgba,
            })
        }
    }

    /// Core Graphics only draws premultiplied; a texture's colour is straight.
    fn unpremultiply(rgba: &mut [u8]) {
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]);
            if alpha == 0 || alpha == 255 {
                continue;
            }
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_decodes_to_its_pixels_unconverted() {
        // A 2×1 PNG: a half-transparent red and an opaque blue-ish normal-map pixel.
        let png = crate::deck::picture::encode_png(2, 1, &[200, 0, 0, 128, 128, 128, 255, 255]);
        let picture = decode(&png).expect("decoded");
        assert_eq!((picture.width, picture.height), (2, 1));
        assert_eq!(
            &picture.rgba[4..],
            &[128, 128, 255, 255],
            "no colour conversion"
        );
        assert!(picture.rgba[0].abs_diff(200) <= 2 && picture.rgba[3] == 128);
        assert_eq!(decode(b"not a picture"), None);
    }
}
