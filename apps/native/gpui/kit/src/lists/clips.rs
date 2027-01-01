//! Films a conversation plays where they are drawn (`NrMarkKind::FilmAt`): without their sound,
//! from their start again at their end, and only while a frame draws them. Each plays on a
//! thread of its own, which reads its frames in order through the core's decoder (`Pictures`,
//! ADR-0004), holds the one due now and wakes the window when that changes. One no frame drew
//! for a moment has scrolled away or its window was hidden: it stops, and its thread ends.
//! Several play at once, so a film from before a change runs beside the one from after it.

use gpui::RenderImage;
use northroom_core::Relock;
use northroom_core::sessions::conversation::ffi::Pictures;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A film no frame asked for in this long is no longer drawn: it stops.
const LEFT_FOR: Duration = Duration::from_millis(500);
/// A film with no more frames to show asks for none itself, so it is given this long.
const STILL_FOR: Duration = Duration::from_secs(5);
/// The longest a film's thread waits before it looks again whether the film is drawn.
const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// The least a film's last frame shows before its first comes again, in seconds.
const FRAME_LEAST: f64 = 1.0 / 30.0;

/// One film playing: the frame due now, and when a frame last asked for it.
struct Playing {
    shown: Option<Arc<RenderImage>>,
    asked: Instant,
}

impl Playing {
    /// The frame due now, for a frame of the window that draws it: the film plays on.
    fn asked_for(&mut self) -> Option<Arc<RenderImage>> {
        self.asked = Instant::now();
        self.shown.clone()
    }
}

type Shared = Arc<Mutex<Playing>>;

/// The films playing, by their file and size.
static PLAYING: Mutex<Option<HashMap<String, Shared>>> = Mutex::new(None);

/// The frame of the film at `path` due now, at most `pixels` on a side; the film starts
/// playing when it was not. Until its first frame is read, the one due at the size it plays at
/// already, so it never blinks while its frame is resized; `None` while there is neither, and
/// when it can't be read.
pub fn frame(path: &str, pixels: u32) -> Option<Arc<RenderImage>> {
    let key = format!("{path}:{pixels}");
    let playing = {
        let mut all = PLAYING.relock();
        let all = all.get_or_insert_with(HashMap::new);
        match all.get(&key) {
            Some(playing) => Arc::clone(playing),
            None => {
                let playing = Arc::new(Mutex::new(Playing {
                    shown: None,
                    asked: Instant::now(),
                }));
                all.insert(key.clone(), Arc::clone(&playing));
                start(path.to_owned(), pixels, key, Arc::clone(&playing));
                playing
            }
        }
    };
    let shown = playing.relock().asked_for();
    shown.or_else(|| at_another_size(path))
}

/// The frame due now of the film at `path` at any size it plays at.
fn at_another_size(path: &str) -> Option<Arc<RenderImage>> {
    let all = PLAYING.relock();
    all.as_ref()?
        .iter()
        .filter(|(key, _)| key.rsplit_once(':').is_some_and(|(of, _)| of == path))
        .find_map(|(_, playing)| {
            let mut playing = playing.relock();
            playing.shown.is_some().then(|| playing.asked_for())?
        })
}

/// Plays the film at `path` on a thread of its own until no frame draws it, then lets go
/// of its last frame and takes it off the films playing, by `key`.
fn start(path: String, pixels: u32, key: String, playing: Shared) {
    let spawned = std::thread::Builder::new()
        .name("film".to_owned())
        .spawn(move || {
            if play(&path, pixels, &playing) == Ended::Still {
                stay(&playing);
            }
            let last = playing.relock().shown.take();
            super::thumbs::let_go(last);
            if let Some(all) = PLAYING.relock().as_mut() {
                // A film asked for again after it stopped plays anew, under the same key.
                if all
                    .get(&key)
                    .is_some_and(|kept| Arc::ptr_eq(kept, &playing))
                {
                    all.remove(&key);
                }
            }
        });
    if let Err(error) = spawned {
        eprintln!("a film could not be played: {error}");
    }
}

/// Why a film no longer plays.
#[derive(PartialEq)]
enum Ended {
    /// No frame draws it.
    Left,
    /// It has one frame, or can't be read, or no further.
    Still,
}

/// Shows the frames of the film at `path` as they come due, from its start again at its
/// end, while it is drawn.
fn play(path: &str, pixels: u32, playing: &Mutex<Playing>) -> Ended {
    let Ok(mut pictures) = Pictures::open(path, pixels) else {
        return Ended::Still;
    };
    let mut round = Round::begun(Instant::now());
    loop {
        let now = round.at(Instant::now());
        let next = super::thumbs::drained(|| crate::platform::film_frame(&mut pictures, now));
        let Some((frame, seconds)) = next else {
            if round.shown < 2 || pictures.rewind().is_err() {
                return Ended::Still;
            }
            round = round.next();
            continue;
        };
        let Some(image) = image_of(frame) else {
            return Ended::Still;
        };
        if !wait_until(round.due(seconds), playing) {
            return Ended::Left;
        }
        let was = playing.relock().shown.replace(image);
        super::thumbs::let_go(was);
        crate::wake::wake();
        round.showed(seconds);
    }
}

/// Keeps what a film that is still shows, until it was not drawn for `STILL_FOR`. Were it to go
/// at once, each frame the window draws would read it again, and each reading ask for a frame.
fn stay(playing: &Mutex<Playing>) {
    while playing.relock().asked.elapsed() <= STILL_FOR {
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// One time through a film: when it began, how many frames it showed, the time of the last,
/// and how long that one was shown before the next.
struct Round {
    began: Instant,
    shown: usize,
    last: f64,
    gap: f64,
}

impl Round {
    fn begun(began: Instant) -> Self {
        Self {
            began,
            shown: 0,
            last: 0.0,
            gap: 0.0,
        }
    }

    /// How far into the film it is `now`: at its start until its first frame has shown, however
    /// long that one takes to come.
    fn at(&self, now: Instant) -> f64 {
        match self.shown {
            0 => 0.0,
            _ => now.saturating_duration_since(self.began).as_secs_f64(),
        }
    }

    /// When the frame `seconds` into the film is due.
    fn due(&self, seconds: f64) -> Instant {
        self.began + Duration::from_secs_f64(seconds.max(0.0))
    }

    fn showed(&mut self, seconds: f64) {
        if self.shown > 0 {
            self.gap = (seconds - self.last).max(0.0);
        }
        self.last = seconds;
        self.shown += 1;
    }

    /// The next time through, begun once the last frame has been shown as long as the one
    /// before it was, and at least `FRAME_LEAST`.
    fn next(&self) -> Self {
        Self::begun(self.due(self.last + self.gap.max(FRAME_LEAST)))
    }
}

/// Waits until `due`, while the film is drawn. False once it is not.
fn wait_until(due: Instant, playing: &Mutex<Playing>) -> bool {
    loop {
        if playing.relock().asked.elapsed() > LEFT_FOR {
            return false;
        }
        let now = Instant::now();
        if now >= due {
            return true;
        }
        std::thread::sleep((due - now).min(LOOK_AGAIN));
    }
}

/// `frame` as an image the window draws.
fn image_of(frame: crate::platform::Pixels) -> Option<Arc<RenderImage>> {
    image::ImageBuffer::from_raw(frame.width, frame.height, frame.bgra)
        .map(|buffer| Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::{FRAME_LEAST, PLAYING, Playing, Round, frame, image_of};
    use northroom_core::Relock;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    #[test]
    fn a_film_whose_frame_changes_size_shows_the_one_it_has_until_it_plays_at_that_size() {
        // No such file, so it never plays at the size asked for.
        let path = "test/no such film.mp4";
        let image = image_of(crate::platform::Pixels {
            width: 1,
            height: 1,
            bgra: vec![255; 4],
        })
        .expect("an image");
        let playing = Playing {
            shown: Some(Arc::clone(&image)),
            asked: Instant::now(),
        };
        PLAYING
            .relock()
            .get_or_insert_with(HashMap::new)
            .insert(format!("{path}:256"), Arc::new(Mutex::new(playing)));
        let shown = frame(path, 512).expect("the frame it has");
        assert!(Arc::ptr_eq(&shown, &image));
        assert!(frame("test/another film.mp4", 512).is_none());
    }

    #[test]
    fn a_film_comes_round_again_once_its_last_frame_has_shown_as_long_as_the_others() {
        let began = Instant::now();
        let mut round = Round::begun(began);
        let late = began + Duration::from_secs(2);
        assert_eq!(round.at(late), 0.0, "its first frame shows however late");
        for seconds in [0.0, 0.1, 0.2] {
            assert_eq!(round.due(seconds), began + Duration::from_secs_f64(seconds));
            round.showed(seconds);
        }
        assert_eq!(round.shown, 3);
        assert_eq!(round.at(late), 2.0);
        // The last frame, at 0.2 s, shows 0.1 s as each before it did.
        let again = round.next();
        assert_eq!(again.shown, 0);
        assert_eq!(again.due(0.0), began + Duration::from_secs_f64(0.3));
        // Frames at one time still give the last its least.
        let mut still = Round::begun(began);
        still.showed(0.5);
        still.showed(0.5);
        let next = still.next();
        assert_eq!(
            next.due(0.0),
            began + Duration::from_secs_f64(0.5 + FRAME_LEAST)
        );
    }
}
