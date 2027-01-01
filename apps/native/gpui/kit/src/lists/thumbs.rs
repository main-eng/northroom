//! Thumbnails for the tree's rows and a file's details: image and video pictures, system
//! thumbnails for files Northroom does not draw itself (`FileRead::shows_system_thumbnail`),
//! terminal program marks, and the themes' tiles. Pictures load off the UI thread (images one at
//! a time, video frames and tiles four, system thumbnails two) and the window redraws when one is
//! ready (`wake`).
//!
//! A picture is kept only while on screen. One a frame did not draw is released with its atlas
//! slot once that frame paints (`release_undrawn`), and one scrolled past before loading is
//! never read. One that fills a frame the window sets is drawn at the size it has until it is
//! read at a new one (`read_to_fill`), so it never blinks while that frame is resized.

use crate::core::{c, text};
use crate::svg_picture::Drawn;
use gpui::{
    App, Bounds, Corners, Hsla, Pixels, RenderImage, SharedString, TransformationMatrix, Window,
};
use northroom_core::ffi::nr_entry_path;
use northroom_core::{Relock, theme::Mode};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};

enum Slot {
    Loading,
    Ready(Option<Arc<RenderImage>>),
}

#[derive(Default)]
struct Kept {
    slots: HashMap<String, Slot>,
    /// Pictures drawn so far in the frame being painted.
    drawn: HashSet<String>,
    /// Pictures the last painted frame drew, which are still worth reading.
    shown: HashSet<String>,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn kept<T>(action: impl FnOnce(&mut Kept) -> T) -> T {
    let mut kept = KEPT.relock();
    action(kept.get_or_insert_with(Kept::default))
}

/// Where a file's picture is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// The image file itself.
    Image,
    /// A bundled scene. The job's path holds its stable skin id.
    Skin(Mode),
    /// What the job makes itself (`Job::make`).
    Made,
    /// A video frame at this many milliseconds; 0 is the first frame.
    VideoFrame { at_millis: u64 },
    /// The system thumbnail (Quick Look, the Windows shell), when the core says the file has
    /// one.
    System,
    /// A diagram the core drew from its source (`northroom_core::diagram`), its key in hex in
    /// place of a path, drawn so many pixels wide.
    Diagram,
}

impl Source {
    /// The source's name in a picture key. It has no colon, since colons separate key parts.
    fn tag(self) -> String {
        match self {
            Source::Image => "image".to_owned(),
            Source::Skin(mode) => format!("skin-{mode:?}"),
            Source::Made => "made".to_owned(),
            Source::VideoFrame { at_millis } => format!("video@{at_millis}"),
            Source::System => "system".to_owned(),
            Source::Diagram => "diagram".to_owned(),
        }
    }

    /// The reader queue for this source.
    fn queue(self) -> &'static Queue {
        match self {
            Source::Image => &PICTURES,
            Source::Skin(_) | Source::Made => &TILES,
            Source::VideoFrame { .. } => &VIDEOS,
            Source::System => &SYSTEM,
            Source::Diagram => &DIAGRAMS,
        }
    }
}

struct Job {
    key: String,
    path: String,
    pixels: u32,
    source: Source,
    make: Option<Make>,
}

/// Makes a picture in the window's colour space, off the UI thread.
type Make = Box<dyn Fn() -> Option<crate::platform::Pixels> + Send>;

/// Jobs waiting for a reader, and the number of running readers.
struct Queue {
    jobs: Mutex<(VecDeque<Job>, usize)>,
    ready: Condvar,
    readers: usize,
}

static PICTURES: Queue = Queue::new(1);
/// A screenful of themes is some twenty tiles, asked for at once.
static TILES: Queue = Queue::new(4);
static VIDEOS: Queue = Queue::new(4);
/// Two readers, so one slow document does not block the next. The system renders thumbnails
/// out of process.
static SYSTEM: Queue = Queue::new(2);
/// Two drawers, so a large diagram does not hold up the next.
static DIAGRAMS: Queue = Queue::new(2);

impl Queue {
    const fn new(readers: usize) -> Self {
        Self {
            jobs: Mutex::new((VecDeque::new(), 0)),
            ready: Condvar::new(),
            readers,
        }
    }

    fn push(&'static self, job: Job) {
        let mut jobs = self.jobs.relock();
        jobs.0.push_back(job);
        if jobs.1 < self.readers {
            jobs.1 += 1;
            std::thread::spawn(move || self.read());
        }
        self.ready.notify_one();
    }

    /// The next job in the queue, waited for while there is none.
    fn next(&self) -> Job {
        let mut jobs = self.jobs.relock();
        loop {
            if let Some(job) = jobs.0.pop_front() {
                return job;
            }
            jobs = self
                .ready
                .wait(jobs)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    /// A reader thread; takes jobs for as long as the app runs.
    fn read(&self) {
        loop {
            let job = self.next();
            // Scrolled away before its turn: skip it. It is requested again if it comes back.
            if !kept(|kept| kept.shown.contains(&job.key)) {
                kept(|kept| kept.slots.remove(&job.key));
                continue;
            }
            // Still on its way from another computer: the window draws again once it is here,
            // and asks for it again then.
            if job.is_awaited() {
                kept(|kept| kept.slots.remove(&job.key));
                continue;
            }
            // Already in the window's colour space (`platform::Pixels`).
            let image = read(&job).and_then(|(width, height, bgra)| {
                image::ImageBuffer::from_raw(width, height, bgra)
                    .map(|buffer| Arc::new(RenderImage::new([image::Frame::new(buffer)])))
            });
            // A picture forgotten while it was read (`forget`) is of the file as it was: it is
            // dropped, and read again when next drawn.
            kept(|kept| {
                if let Some(slot) = kept.slots.get_mut(&job.key) {
                    *slot = Slot::Ready(image);
                }
            });
            crate::wake::wake();
        }
    }
}

impl Job {
    /// Whether its file is another computer's and is not here yet.
    fn is_awaited(&self) -> bool {
        match self.source {
            Source::Image | Source::VideoFrame { .. } | Source::System => {
                northroom_core::remote::app::row_picture_awaited(Path::new(&self.path))
            }
            Source::Skin(_) | Source::Made | Source::Diagram => false,
        }
    }
}

/// Reads the job's picture as BGRA pixels through the platform.
fn read(job: &Job) -> Option<(u32, u32, Vec<u8>)> {
    let read_job = || match job.source {
        Source::Image => read_picture(&job.path, job.pixels, job.pixels),
        Source::Skin(mode) => read_skin(&job.path, mode, job.pixels),
        Source::Made => job.make.as_ref()?(),
        Source::VideoFrame { at_millis } => {
            crate::platform::video_still(&job.path, at_millis as f64 / 1000.0, job.pixels)
        }
        Source::System => northroom_core::workspace::shows_system_thumbnail(Path::new(&job.path))
            .then(|| crate::platform::system_thumbnail(&job.path, job.pixels))
            .flatten(),
        Source::Diagram => {
            let key = u64::from_str_radix(&job.path, 16).ok()?;
            let drawing = northroom_core::diagram::picture(key)?;
            let scale = job.pixels as f32 / drawing.width as f32;
            crate::svg_picture::diagram(&drawing.svg, Drawn::Scale(scale))
        }
    };
    drained(read_job).map(|pixels| (pixels.width, pixels.height, pixels.bgra))
}

/// Does `read` and drains the autorelease pool after it: readers never exit, and Image I/O,
/// AVFoundation and Quick Look objects would pile up.
pub(super) fn drained<T>(read: impl FnOnce() -> T) -> T {
    #[cfg(target_os = "macos")]
    return objc2::rc::autoreleasepool(|_| read());
    #[cfg(not(target_os = "macos"))]
    read()
}

/// The picture file at `path`, at most `pixels` on its long side; one made of shapes, which has
/// no size of its own, `drawn` pixels.
fn read_picture(path: &str, pixels: u32, drawn: u32) -> Option<crate::platform::Pixels> {
    if crate::svg_picture::is_svg(path) {
        return crate::svg_picture::svg_picture(path, drawn);
    }
    // A diagram's source, drawn by the core as an SVG file is drawn here.
    if northroom_core::diagram::is_diagram_file(Path::new(path)) {
        let drawing = northroom_core::diagram::file_picture(Path::new(path))?;
        return crate::svg_picture::diagram(&drawing.svg, Drawn::Long(drawn));
    }
    crate::platform::image_thumbnail(path, pixels)
}

/// The picture file at `path` at its own size, or 2048 pixels long when it is made of shapes.
/// Reads it on the thread it is called on.
pub(crate) fn whole_picture(path: &str) -> Option<crate::platform::Pixels> {
    // More than any camera's, so only a picture that would take gigabytes is made smaller.
    const MOST: u32 = 16_384;
    drained(|| read_picture(path, MOST, 2048))
}

/// Only built-in artwork takes this path, from the small copy of it the app carries
/// (`shipped::small`): each raster is upright sRGB. Match the display conversion used for
/// full-sized scenes.
pub(crate) fn read_skin(id: &str, mode: Mode, pixels: u32) -> Option<crate::platform::Pixels> {
    let mut picture =
        image::load_from_memory(northroom_core::skin::shipped::small(id, mode)?).ok()?;
    if picture.width() > pixels {
        picture = picture.thumbnail(pixels, pixels);
    }
    let rgba = picture.into_rgba8();
    let (width, height) = rgba.dimensions();
    let mut bgra = rgba.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let mut picture = crate::platform::Pixels {
        width,
        height,
        bgra,
    };
    crate::display::convert(
        &mut picture.bgra,
        picture.width,
        picture.height,
        4,
        [2, 1, 0],
    );
    Some(picture)
}

/// A thumbnail in the same queue and with the same lifetime as a personal picture.
pub fn skin_scene(id: &str, mode: Mode, pixels: u32) -> Option<Arc<RenderImage>> {
    read_to_fill(id, pixels, Source::Skin(mode))
}

/// The picture `make` makes, off the UI thread, for what is called `name`: made again when
/// `version` is another. Until it is ready, the one before it, so one that changes never blinks;
/// `None` while there is neither. Counts as drawn in the current frame.
pub fn made(name: &str, version: u64, make: impl FnOnce() -> Make) -> Option<Arc<RenderImage>> {
    let key = format!("{name}{MADE}{version:x}");
    let wanted = kept(|kept| {
        kept.shown.insert(key.clone());
        kept.drawn.insert(key.clone());
        match kept.slots.get(&key) {
            Some(Slot::Ready(image)) => return Err(image.clone()),
            Some(Slot::Loading) => {}
            None => {
                kept.slots.insert(key.clone(), Slot::Loading);
                return Ok(true);
            }
        }
        Ok(false)
    });
    match wanted {
        Err(image) => return image,
        Ok(true) => Source::Made.queue().push(Job {
            key,
            path: String::new(),
            pixels: 0,
            source: Source::Made,
            make: Some(make()),
        }),
        Ok(false) => {}
    }
    made_before(name)
}

/// Between a made picture's name and its version in its key.
const MADE: &str = ":made:";

/// A picture made for `name` (`made`) and still kept, whichever version it is.
pub fn made_before(name: &str) -> Option<Arc<RenderImage>> {
    let of_name = format!("{name}{MADE}");
    kept(|kept| {
        let (key, image) = kept.slots.iter().find_map(|(key, slot)| match slot {
            Slot::Ready(Some(image)) if key.starts_with(&of_name) => {
                Some((key.clone(), image.clone()))
            }
            _ => None,
        })?;
        kept.shown.insert(key.clone());
        kept.drawn.insert(key);
        Some(image)
    })
}

/// File `id`'s picture at most `pixels` (a video's first frame when `video`). `None` while
/// loading or when it has none. Counts as drawn in the current frame.
pub fn picture(id: &str, pixels: u32, video: bool) -> Option<Arc<RenderImage>> {
    let source = if video {
        Source::VideoFrame { at_millis: 0 }
    } else {
        Source::Image
    };
    picture_from(id, pixels, source)
}

/// Whether image file `id` at `pixels` was read and could not be decoded.
pub fn picture_unreadable(id: &str, pixels: u32) -> bool {
    let key = format!("{id}:{pixels}:{}", Source::Image.tag());
    kept(|kept| matches!(kept.slots.get(&key), Some(Slot::Ready(None))))
}

/// The frame at `seconds` of the video at `path`, at most `pixels`, for a scrub bar preview.
/// `None` while loading or when it has none. Once read, the caller owns the frame, drawn or
/// not, and must return it with `let_go` to free its atlas slot.
pub fn video_moment_at(path: &str, pixels: u32, seconds: f64) -> Option<Arc<RenderImage>> {
    let source = Source::VideoFrame {
        at_millis: (seconds.max(0.0) * 1000.0).round() as u64,
    };
    let key = format!("{path}:{pixels}:{}", source.tag());
    let image = read_into_slot(key.clone(), || Some(path.to_owned()), pixels, source)?;
    kept(|kept| {
        kept.slots.remove(&key);
        kept.drawn.remove(&key);
        kept.shown.remove(&key);
    });
    Some(image)
}

/// Frames from `video_moment_at` returned by their owner, to drop from the atlas after the
/// frame paints.
static LET_GO: Mutex<Vec<Arc<RenderImage>>> = Mutex::new(Vec::new());

/// Returns frames from `video_moment_at`, freeing their atlas slots once the current frame
/// paints. Needs no window, so an owner can call it from `Drop`.
pub fn let_go(images: impl IntoIterator<Item = Arc<RenderImage>>) {
    LET_GO.relock().extend(images);
}

/// Forgets the pictures read from file `id`, whatever their size: the file has changed, and
/// they are read again when next drawn.
pub fn forget(id: &str) {
    let of_file = format!("{id}:");
    let read = kept(|kept| {
        let keys: Vec<String> = kept
            .slots
            .keys()
            .filter(|key| key.starts_with(&of_file))
            .cloned()
            .collect();
        keys.into_iter()
            .filter_map(|key| match kept.slots.remove(&key) {
                Some(Slot::Ready(image)) => image,
                Some(Slot::Loading) | None => None,
            })
            .collect::<Vec<_>>()
    });
    let_go(read);
}

/// The picture file at `path` outside the drive (a 3D model's still,
/// `northroom_core::model_still`), at most `pixels`, or at the size it has until it is read at
/// that one. `None` while there is neither or when unreadable. Counts as drawn in the current
/// frame.
pub fn picture_file(path: &str, pixels: u32) -> Option<Arc<RenderImage>> {
    read_to_fill(path, pixels, Source::Image)
}

/// The first frame of the film at `path` outside the drive (a clip a conversation draws,
/// `clips`), at most `pixels`. `None` while loading or when unreadable. Counts as drawn in the
/// current frame.
pub fn film_file(path: &str, pixels: u32) -> Option<Arc<RenderImage>> {
    read_to_fill(path, pixels, Source::VideoFrame { at_millis: 0 })
}

/// The diagram the core drew by `key` (`northroom_core::diagram::picture`, the hex a
/// `NrMarkKind::Diagram` mark names), drawn `pixels` wide, or as wide as it was until it is drawn
/// at that width. `None` while there is neither, or when the core no longer keeps it. Counts as
/// drawn in the current frame.
pub fn diagram(key: &str, pixels: u32) -> Option<Arc<RenderImage>> {
    read_to_fill(key, pixels, Source::Diagram)
}

/// The picture at `path` from `source`, `pixels` large, for a frame the window sets whatever the
/// picture's own size: until it is read at that size, the one kept nearest to it, which is drawn
/// a little soft and not left out. A view that takes its layout from the picture's size asks
/// `picture` instead, which gives the size asked for or none.
fn read_to_fill(path: &str, pixels: u32, source: Source) -> Option<Arc<RenderImage>> {
    let key = format!("{path}:{pixels}:{}", source.tag());
    read_into_slot(key, || Some(path.to_owned()), pixels, source)
        .or_else(|| at_nearest_size(path, pixels, source))
}

/// The picture at `path` from `source` kept at the size nearest to `pixels`. Counts as drawn in
/// the current frame, so it is kept until the one it stands for is read.
fn at_nearest_size(path: &str, pixels: u32, source: Source) -> Option<Arc<RenderImage>> {
    let tag = source.tag();
    kept(|kept| {
        let sizes = kept.slots.iter().filter_map(|(key, slot)| {
            let (sized, of) = key.rsplit_once(':')?;
            let (owner, size) = sized.rsplit_once(':')?;
            match slot {
                Slot::Ready(Some(image)) if owner == path && of == tag => {
                    Some((size.parse::<u32>().ok()?, key, image))
                }
                _ => None,
            }
        });
        let (_, key, image) = sizes.min_by_key(|(size, ..)| size.abs_diff(pixels))?;
        let (key, image) = (key.clone(), image.clone());
        kept.shown.insert(key.clone());
        kept.drawn.insert(key);
        Some(image)
    })
}

/// The system thumbnail Finder or Explorer shows for file `id`, at most `pixels`. `None` while
/// loading, when the core draws the file itself (`FileRead::shows_system_thumbnail`), or when
/// the system has only an icon. Counts as drawn in the current frame.
pub fn system_picture(id: &str, pixels: u32) -> Option<Arc<RenderImage>> {
    picture_from(id, pixels, Source::System)
}

/// File `id`'s picture from `source`, at most `pixels`. `None` while loading or when it has
/// none. Counts as drawn in the current frame.
fn picture_from(id: &str, pixels: u32, source: Source) -> Option<Arc<RenderImage>> {
    let key = format!("{id}:{pixels}:{}", source.tag());
    read_into_slot(
        key,
        || {
            let named = c(id);
            // SAFETY: a NUL-terminated id.
            let path = text(&unsafe { nr_entry_path(named.as_ptr()) });
            (!path.is_empty()).then_some(path)
        },
        pixels,
        source,
    )
}

/// The picture cached as `key`, queued from `path` on first request. `None` while loading or
/// when it has none.
fn read_into_slot(
    key: String,
    path: impl FnOnce() -> Option<String>,
    pixels: u32,
    source: Source,
) -> Option<Arc<RenderImage>> {
    let asked = kept(|kept| {
        let slot = match kept.slots.get(&key) {
            Some(Slot::Ready(image)) => Some(image.clone()),
            Some(Slot::Loading) => Some(None),
            None => None,
        };
        // Mark it wanted now, so a reader that reaches it before the frame ends still reads it.
        kept.shown.insert(key.clone());
        kept.drawn.insert(key.clone());
        slot
    });
    if let Some(slot) = asked {
        return slot;
    }
    let path = path()?;
    kept(|kept| kept.slots.insert(key.clone(), Slot::Loading));
    source.queue().push(Job {
        key,
        path,
        pixels,
        source,
        make: None,
    });
    None
}

/// The largest cached picture of file `id` at any size, for a drag leaving the window
/// (`chip::carry_out`).
pub fn kept_picture(id: &str) -> Option<Arc<RenderImage>> {
    kept(|kept| {
        kept.slots
            .iter()
            .filter_map(|(key, slot)| {
                // Keys are `<id>:<pixels>:<source>`, and ids may contain colons.
                let (owner, _) = key.rsplit_once(':')?.0.rsplit_once(':')?;
                match slot {
                    Slot::Ready(Some(image)) if owner == id => Some(image.clone()),
                    _ => None,
                }
            })
            .max_by_key(|image| image.size(0).width.0)
    })
}

/// Releases, with their atlas slots, every picture the painted frame did not draw and every
/// one returned with `let_go`. Call once per painted frame.
pub fn release_undrawn(window: &mut Window) {
    let gone: Vec<Arc<RenderImage>> = kept(|kept| {
        kept.shown = std::mem::take(&mut kept.drawn);
        let shown = &kept.shown;
        let mut gone = Vec::new();
        kept.slots.retain(|key, slot| match slot {
            Slot::Ready(image) if !shown.contains(key) => {
                gone.extend(image.take());
                false
            }
            _ => true,
        });
        gone
    });
    let given_back = std::mem::take(&mut *LET_GO.relock());
    for image in gone.into_iter().chain(given_back) {
        let _ = window.drop_image(image);
    }
}

/// How many pictures are loading.
pub fn reading() -> usize {
    kept(|kept| {
        kept.slots
            .values()
            .filter(|slot| matches!(slot, Slot::Loading))
            .count()
    })
}

/// Bundled marks for the terminal programs the core names (`NrFileRow::terminal_logo`), in
/// their own sRGB colours, which read on a light ground and a dark one alike.
const LOGOS: [(&str, &[u8]); 3] = [
    (
        "antigravity",
        include_bytes!("../../assets/antigravity.svg"),
    ),
    (
        "claude-code",
        include_bytes!("../../assets/claude-code.svg"),
    ),
    ("codex", include_bytes!("../../assets/codex.svg")),
];

/// Bundled single-colour marks, by program name and drawing key, drawn in the theme's text
/// colour: Cursor ships its mark light grey, which vanishes on a light ground.
const PLAIN_LOGOS: [(&str, &str, &[u8]); 1] = [(
    "cursor",
    "logo/cursor.svg",
    include_bytes!("../../assets/cursor.svg"),
)];

/// Paints terminal program `name`'s mark filling `bounds`: a logo in its own colours, or a
/// single-colour one in `tint`, so it follows the theme. False for the plain shell (empty
/// name) or a program the app has no mark for.
pub fn paint_logo(
    window: &mut Window,
    cx: &App,
    name: &str,
    bounds: Bounds<Pixels>,
    tint: Hsla,
) -> bool {
    if let Some(&(_, key, svg)) = PLAIN_LOGOS.iter().find(|(plain, ..)| *plain == name) {
        let _ = window.paint_svg(
            bounds,
            SharedString::new_static(key),
            Some(svg),
            TransformationMatrix::unit(),
            tint,
            cx,
        );
        return true;
    }
    let pixels = f32::from(bounds.size.width) * window.scale_factor();
    let Some(drawn) = logo(name, pixels, cx) else {
        return false;
    };
    let _ = window.paint_image(bounds, bounds, Corners::default(), drawn, 0, false);
    true
}

/// A logo's viewBox side, in its own units.
const LOGO_BOX: f32 = 24.0;
/// Logo render scales, in pixels per viewBox unit. 2 covers a row's 16 pt slot at 2×; a larger
/// slot takes the first scale that covers it.
const LOGO_SCALES: [u32; 4] = [2, 4, 8, 16];

/// Rendered logos by program name and scale; `None` when the app has no mark for the name.
type DrawnLogos = HashMap<(String, u32), Option<Arc<RenderImage>>>;

thread_local! {
    static DRAWN_LOGOS: RefCell<DrawnLogos> = RefCell::new(HashMap::new());
}

/// The full-colour mark for terminal program `name` in a slot `pixels` wide. `None` for the
/// plain shell (empty name), a single-colour mark or an unknown program.
fn logo(name: &str, pixels: f32, cx: &App) -> Option<Arc<RenderImage>> {
    if name.is_empty() {
        return None;
    }
    let scale = LOGO_SCALES
        .into_iter()
        .find(|scale| *scale as f32 * LOGO_BOX >= pixels)
        .unwrap_or(LOGO_SCALES[LOGO_SCALES.len() - 1]);
    let key = (name.to_owned(), scale);
    if let Some(drawn) = DRAWN_LOGOS.with(|logos| logos.borrow().get(&key).cloned()) {
        return drawn;
    }
    let drawn = LOGOS
        .iter()
        .find(|(logo, _)| *logo == name)
        .and_then(|(_, svg)| {
            cx.svg_renderer()
                .render_single_frame(svg, scale as f32)
                .ok()
        })
        .and_then(|drawn| {
            // Convert to the window's colour space (`crate::display`). The size is unchanged.
            let size = drawn.size(0);
            let bgra = drawn.as_bytes(0)?.to_vec();
            crate::display::image(size.width.0 as u32, size.height.0 as u32, bgra)
        });
    DRAWN_LOGOS.with(|logos| logos.borrow_mut().insert(key, drawn.clone()));
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_modes_decode_directly_from_bundled_pictures() {
        for id in ["kingdom", "koi-pond"] {
            let read = |mode| {
                let picture = read_skin(id, mode, 164).expect("thumbnail");
                assert_eq!(picture.width, 164, "{id}");
                assert!(
                    (91..=93).contains(&picture.height),
                    "{id} height {}",
                    picture.height
                );
                assert_eq!(
                    picture.bgra.len(),
                    (picture.width * picture.height * 4) as usize
                );
                assert!(
                    picture
                        .bgra
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|pixel| pixel[3] > 0)
                );
                picture.bgra
            };
            assert!(read(Mode::Light) != read(Mode::Dark), "{id}");
        }
        assert!(read_skin("unknown", Mode::Light, 164).is_none());
    }

    /// Mean red, green and blue of `picture` in 16 × 9 cells.
    fn cells(picture: image::DynamicImage) -> Vec<u8> {
        picture.thumbnail_exact(16, 9).into_rgb8().into_raw()
    }

    #[test]
    fn every_small_painting_is_of_the_painting_the_window_shows() {
        let ids: Vec<&str> = northroom_core::skin::shipped::ids().collect();
        std::thread::scope(|scope| {
            for ids in ids.chunks(ids.len().div_ceil(6)) {
                scope.spawn(move || {
                    for (id, mode) in ids
                        .iter()
                        .flat_map(|id| [(id, Mode::Light), (id, Mode::Dark)])
                    {
                        let (_, whole) =
                            northroom_core::skin::shipped::scene(id, mode).expect("whole");
                        let small = northroom_core::skin::shipped::small(id, mode).expect("small");
                        let read = |bytes| image::load_from_memory(bytes).expect("a picture");
                        let (whole, small) = (cells(read(whole)), cells(read(small)));
                        let apart: u32 = (whole.iter().zip(&small))
                            .map(|(one, other)| u32::from(one.abs_diff(*other)))
                            .sum();
                        let mean = f64::from(apart) / whole.len() as f64;
                        assert!(
                            mean < 3.0,
                            "{id} {mode:?} is of another painting: {mean:.1}"
                        );
                    }
                });
            }
        });
    }

    #[test]
    fn a_picture_whose_frame_changes_size_shows_the_one_it_has_until_it_is_read_again() {
        use northroom_core::diagram::{Colours, Drawn, drawn_now};
        let colours = Colours::on([0xff; 3], [0; 3]);
        let Drawn::Whole(drawing) = drawn_now("flowchart LR\n  Wide --> Narrow", colours) else {
            panic!("the core draws it");
        };
        let key = format!("{:x}", drawing.key);
        let shown = |pixels: i32| diagram(&key, pixels as u32).map(|image| image.size(0).width.0);
        // Asked for in each frame until it is there, as a window does, and never blank meanwhile
        // once there is one to show.
        let ready = |pixels: i32, before: Option<i32>| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
            loop {
                let wide = shown(pixels);
                if wide == Some(pixels) {
                    return;
                }
                assert_eq!(wide, before, "while {pixels} is drawn");
                assert!(std::time::Instant::now() < until, "it was never drawn");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        ready(300, None);
        ready(340, Some(300));
        // The nearest of those there are.
        ready(330, Some(340));
    }

    #[test]
    fn a_made_picture_shows_the_one_before_it_until_it_is_ready() {
        let asked = Arc::new(std::sync::Barrier::new(2));
        let of = |shade: u8| -> Make {
            let asked = asked.clone();
            Box::new(move || {
                // The first is made only once it has been asked for and was not there.
                if shade == 10 {
                    asked.wait();
                }
                Some(crate::platform::Pixels {
                    width: 1,
                    height: 1,
                    bgra: vec![shade; 4],
                })
            })
        };
        let ask = |version, shade| made("test/made", version, || of(shade));
        let ready = |version, shade| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            loop {
                let shown =
                    ask(version, shade).and_then(|image| image.as_bytes(0).map(<[u8]>::to_vec));
                if shown.as_deref() == Some(&[shade; 4]) {
                    return;
                }
                // Never blank once there is one to show.
                assert!(
                    version == 1 || shown.as_deref() == Some(&[10; 4]),
                    "{shown:?}"
                );
                assert!(std::time::Instant::now() < until, "it was never made");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        assert!(ask(1, 10).is_none(), "nothing yet, and nothing before it");
        asked.wait();
        ready(1, 10);
        ready(2, 20);
    }
}
