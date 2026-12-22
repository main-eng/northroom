//! `ev:record:<name>:<seconds>`: the window as a film, `<name>.mp4` in the run's pictures
//! folder, recorded while the steps after it run, for the clip of a receipt. The window is drawn
//! and taken as a picture `FRAMES` times a second, over the skin's scene, then halved to its
//! size in points, and a thread of its own hands each picture to the system's encoder
//! (`Recording`, ADR-0004), which writes the film once the time is up. A run that ends first
//! leaves no film: let the steps after it last as long.

use super::{Answer, Pointer, Route, Step, Table};
use gpui::{App, Window};
use kit::nr::NrScriptEvent;

/// How many pictures a second the film is made of.
#[cfg(all(target_os = "macos", feature = "pictures"))]
const FRAMES: f64 = 15.0;

pub fn register(table: &mut Table) {
    table.answer(Route::Event(NrScriptEvent::Record), record);
}

/// Begins the film `step` asks for; the steps after it run while it is recorded.
fn record(step: &Step, _: &mut Pointer, window: &mut Window, cx: &mut App) -> Answer {
    #[cfg(all(target_os = "macos", feature = "pictures"))]
    {
        let (path, seconds) = (step.text.clone(), step.dx);
        window
            .spawn(cx, async move |cx| film(path, seconds, cx).await)
            .detach();
    }
    #[cfg(not(all(target_os = "macos", feature = "pictures")))]
    {
        let _ = (window, cx);
        eprintln!(
            "gpui\tno film on this system yet: {} was not recorded",
            step.text
        );
    }
    Answer::Done
}

/// Takes the window as a picture `FRAMES` times a second for `seconds`, and has the pictures
/// written as the film at `path`.
#[cfg(all(target_os = "macos", feature = "pictures"))]
async fn film(path: String, seconds: f64, cx: &mut gpui::AsyncWindowContext) {
    use std::time::{Duration, Instant};
    let (pictures, taken) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("film writer".to_owned())
        .spawn(move || write(&path, &taken));
    if let Err(error) = spawned {
        eprintln!("gpui\tthe film was not recorded: {error}");
        return;
    }
    let began = Instant::now();
    loop {
        let at = began.elapsed().as_secs_f64();
        if at > seconds {
            break;
        }
        let picture = cx.update(|window, cx| {
            // A check's window draws only when made to.
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            window.render_to_image().ok().map(|mut image| {
                kit::hosted::lay_scene_under(&mut image, scale);
                (image, scale)
            })
        });
        let Ok(picture) = picture else {
            break;
        };
        if let Some((image, scale)) = picture
            && pictures.send((image, scale, at)).is_err()
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_secs_f64(1.0 / FRAMES))
            .await;
    }
}

/// Writes the pictures `taken`, each with the window's scale and its time, as the film at
/// `path`, once the last has come.
#[cfg(all(target_os = "macos", feature = "pictures"))]
fn write(path: &str, taken: &std::sync::mpsc::Receiver<(image::RgbaImage, f32, f64)>) {
    let mut film = None;
    let mut last = 0.0;
    for (image, scale, at) in taken {
        let (rgba, size) = in_points(&image, scale);
        let Some(writing) = begun(&mut film, path, size) else {
            return;
        };
        if let Err(error) = writing.picture(&rgba, at) {
            eprintln!("gpui\ta picture of the film {path} was left out: {error}");
        }
        last = at;
    }
    let Some(film) = film else {
        eprintln!("gpui\tthe film {path} has no picture");
        return;
    };
    match film.finish(last + 1.0 / FRAMES) {
        Ok(written) => eprintln!("gpui\trecorded {}", written.display()),
        Err(error) => eprintln!("gpui\tthe film {path} was not written: {error}"),
    }
}

/// The film at `path` being written, begun with pictures of `size` when it was not.
#[cfg(all(target_os = "macos", feature = "pictures"))]
fn begun<'a>(
    film: &'a mut Option<northroom_core::script::ffi::Recording>,
    path: &str,
    size: (u32, u32),
) -> Option<&'a mut northroom_core::script::ffi::Recording> {
    use northroom_core::script::ffi::Recording;
    if film.is_none() {
        match Recording::create(std::path::Path::new(path), size) {
            Ok(made) => *film = Some(made),
            Err(error) => eprintln!("gpui\tthe film {path} was not begun: {error}"),
        }
    }
    film.as_mut()
}

/// The window's picture `image`, taken at its `scale`, at its size in points: each square of
/// `scale` by `scale` pixels made one, as their mean. Its RGBA bytes and its size, made even,
/// as the encoder takes it.
#[cfg(all(target_os = "macos", feature = "pictures"))]
fn in_points(image: &image::RgbaImage, scale: f32) -> (Vec<u8>, (u32, u32)) {
    let step = (scale.round() as u32).max(1);
    let (width, height) = ((image.width() / step) & !1, (image.height() / step) & !1);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    let count = step * step;
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0_u32; 4];
            for (dy, dx) in (0..step).flat_map(|dy| (0..step).map(move |dx| (dy, dx))) {
                let pixel = image.get_pixel(x * step + dx, y * step + dy).0;
                for (total, channel) in sum.iter_mut().zip(pixel) {
                    *total += u32::from(channel);
                }
            }
            rgba.extend(sum.map(|total| (total / count) as u8));
        }
    }
    (rgba, (width, height))
}

#[cfg(all(test, target_os = "macos", feature = "pictures"))]
mod tests {
    use super::in_points;

    #[test]
    fn a_picture_taken_at_twice_the_points_is_halved_to_their_mean() {
        let image = image::RgbaImage::from_fn(5, 4, |x, _| match x {
            0 => image::Rgba([0, 0, 0, 255]),
            1 => image::Rgba([200, 100, 50, 255]),
            _ => image::Rgba([10, 20, 30, 255]),
        });
        let (rgba, size) = in_points(&image, 2.0);
        // Five pixels across are two points, made even; four down are two.
        assert_eq!(size, (2, 2));
        assert_eq!(&rgba[..4], &[100, 50, 25, 255]);
        assert_eq!(&rgba[4..8], &[10, 20, 30, 255]);
        // At its own size, a picture stays itself, cut to an even size.
        let (same, size) = in_points(&image, 1.0);
        assert_eq!(size, (4, 4));
        assert_eq!(&same[4..8], &[200, 100, 50, 255]);
    }
}
