//! The app's icon in the Dock (ADR-0027): the theme in use or a picture of the person's, read
//! with the system's decoders and drawn by the core (`skin::icon`). It is kept as a file, which
//! the Dock's own plug-in shows while the app is closed (`shell/dock/NorthroomDock.m`).

use crate::backdrop::{Picture as Shown, read_picture};
use crate::platform::Pixels as Read;
use crate::svg_picture::Drawn;
use northroom_core::settings::appearance::icon::MOST;
use northroom_core::skin::icon::{Icon, Paint, Picture, SIDE, drawn, subject};
use northroom_core::skin::picture::Pixels;
use std::path::Path;

/// A picture is looked over for its subject at this many pixels on its long side.
const LOOKED_OVER: u32 = 640;

/// What became of the icon's file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kept {
    /// Whether there is one: without it the icon is Northroom's own.
    pub there: bool,
    /// Whether it is another than before, or gone.
    pub changed: bool,
}

fn read(path: &Path, pixels: u32) -> Option<Read> {
    read_picture(&path.to_string_lossy(), Drawn::Long(pixels)).and_then(Shown::in_window)
}

fn seen(read: &Read) -> Pixels<'_> {
    Pixels {
        width: read.width as usize,
        height: read.height as usize,
        bgra: &read.bgra,
    }
}

/// Whether the file at `path` is a picture an icon can be made of. One too large to be kept is not
/// read to find out: taking it says so.
pub fn reads(path: &Path) -> bool {
    let large = std::fs::metadata(path).is_ok_and(|about| about.len() > MOST);
    large || read(path, 16).is_some()
}

/// `icon` drawn, in the window's colour space, or `None` when its picture can't be read.
fn made(icon: &Icon) -> Option<image::RgbaImage> {
    let side = SIDE as u32;
    let pixels = match *icon {
        Icon::Picture(ref picture) => cut(picture)?,
        Icon::Colours { background, ink } => {
            let mut pixels = drawn(Paint::Plain { background, ink });
            crate::display::convert(&mut pixels, side, side, 4, [0, 1, 2]);
            pixels
        }
    };
    image::RgbaImage::from_raw(side, side, pixels)
}

fn cut(picture: &Picture) -> Option<Vec<u8>> {
    let small = read(&picture.seen_in, LOOKED_OVER).or_else(|| read(&picture.path, LOOKED_OVER))?;
    let square = subject(&seen(&small), picture.share)?;
    let long = square.long_side(small.width as usize, small.height as usize);
    let whole = read(&picture.path, long)?;
    let whole = seen(&whole);
    let square = if picture.seen_in == picture.path {
        square
    } else {
        square.within(whole.width, whole.height)
    };
    Some(drawn(Paint::Picture(&whole, square)))
}

/// Keeps `icon` drawn in `file`, or no file for Northroom's own and for one that can't be drawn.
/// It takes a tenth of a second or so: for a thread of its own.
pub fn keep(icon: Option<&Icon>, file: &Path) -> Kept {
    let none = || Kept {
        there: false,
        changed: std::fs::remove_file(file).is_ok(),
    };
    let Some(image) = icon.and_then(made) else {
        return none();
    };
    // Written beside it and moved into place, so the Dock never reads half of one.
    let writing = file.with_extension("writing");
    let written = crate::display::save(&image, &writing.to_string_lossy());
    let same = || Some(std::fs::read(&writing).ok()? == std::fs::read(file).ok()?);
    if written.is_ok() && same() == Some(true) {
        let _ = std::fs::remove_file(&writing);
        return Kept {
            there: true,
            changed: false,
        };
    }
    let moved =
        written.and_then(|()| std::fs::rename(&writing, file).map_err(|error| error.to_string()));
    if let Err(error) = moved {
        eprintln!("the app's icon was not kept: {error}");
        let _ = std::fs::remove_file(&writing);
        return none();
    }
    Kept {
        there: true,
        changed: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Kept = Kept {
        there: false,
        changed: false,
    };
    const NEW: Kept = Kept {
        there: true,
        changed: true,
    };

    /// A folder of a test's own, gone with it.
    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = format!("nr-app-icon-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            std::fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn at(file: &Path, x: u32, y: u32) -> [u8; 4] {
        let icon = image::open(file).expect("a picture").to_rgba8();
        assert_eq!(icon.dimensions(), (SIDE as u32, SIDE as u32));
        icon.get_pixel(x, y).0
    }

    #[test]
    fn the_icon_is_kept_as_a_file_while_it_is_not_northroom_s_own() {
        let folder = Folder::new("kept");
        let file = folder.0.join("Dock icon.png");
        assert_eq!(keep(None, &file), NONE);
        let grey = |ink| Icon::Colours {
            background: [80; 3],
            ink: [ink; 3],
        };
        assert_eq!(keep(Some(&grey(200)), &file), NEW);
        let again = keep(Some(&grey(200)), &file);
        assert!(again.there && !again.changed);
        assert_eq!(at(&file, 512, 512), [80, 80, 80, 255], "grey is grey in P3");
        assert_eq!(keep(Some(&grey(120)), &file), NEW);
        let gone = keep(None, &file);
        assert!(!gone.there && gone.changed);
        let left = std::fs::read_dir(&folder.0).expect("the folder").count();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_picture_is_read_cut_and_kept_and_one_that_is_none_leaves_northroom_s_own() {
        let folder = Folder::new("cut");
        let (file, path) = (folder.0.join("i.png"), folder.0.join("p.png"));
        image::RgbaImage::from_pixel(300, 200, image::Rgba([120, 120, 120, 255]))
            .save(&path)
            .expect("saved");
        assert!(reads(&path));
        let icon = |path: &Path| Icon::Picture(Picture::own(path.to_path_buf()));
        assert_eq!(keep(Some(&icon(&path)), &file), NEW);
        let [red, .., alpha] = at(&file, 512, 512);
        assert!(red.abs_diff(120) < 3 && alpha == 255);
        assert_eq!(at(&file, 512, 40)[3], 0, "room round it");

        std::fs::write(&path, "no picture").expect("written");
        assert!(!reads(&path));
        assert!(!keep(Some(&icon(&path)), &file).there);
        assert!(!file.exists());
    }
}
