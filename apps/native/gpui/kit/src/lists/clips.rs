//! Films a conversation plays where they are drawn (`NrMarkKind::FilmAt`): without their sound,
//! from their start again at their end, and only while a frame draws them. Each plays on a
//! thread of its own, which reads its frames in order through the core's decoder (`Pictures`,
//! ADR-0004), holds the one due now and wakes the window when that changes. One no frame drew
//! for a moment has scrolled away or its window was hidden: it stops, and its thread ends.
//! Several play at once, so a film from before a change runs beside the one from after it.
//!
//! Off a Mac nothing plays here yet, and the film's first frame stands for it
//! (`thumbs::film_file`).

use gpui::RenderImage;
use std::sync::Arc;

/// The frame of the film at `path` due now, at most `pixels` on a side; the film starts
/// playing when it was not. `None` until its first frame is read, when it can't be read, and
/// off a Mac.
pub fn frame(path: &str, pixels: u32) -> Option<Arc<RenderImage>> {
    #[cfg(target_os = "macos")]
    {
        mac::frame(path, pixels)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, pixels);
        None
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use gpui::RenderImage;
    use northroom_core::Relock;
    use northroom_core::sessions::conversation::ffi::Pictures;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// A film no frame asked for in this long is no longer drawn: it stops.
    const LEFT_FOR: Duration = Duration::from_millis(500);
    /// The longest a film's thread waits before it looks again whether the film is drawn.
    const LOOK_AGAIN: Duration = Duration::from_millis(100);
    /// The least a film's last frame shows before its first comes again, in seconds.
    const FRAME_LEAST: f64 = 1.0 / 30.0;

    /// One film playing: the frame due now, and when a frame last asked for it.
    struct Playing {
        shown: Option<Arc<RenderImage>>,
        asked: Instant,
    }

    type Shared = Arc<Mutex<Playing>>;

    /// The films playing, by their file and size.
    static PLAYING: Mutex<Option<HashMap<String, Shared>>> = Mutex::new(None);

    pub(super) fn frame(path: &str, pixels: u32) -> Option<Arc<RenderImage>> {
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
        let mut playing = playing.relock();
        playing.asked = Instant::now();
        playing.shown.clone()
    }

    /// Plays the film at `path` on a thread of its own until no frame draws it, then lets go
    /// of its last frame and takes it off the films playing, by `key`.
    fn start(path: String, pixels: u32, key: String, playing: Shared) {
        let spawned = std::thread::Builder::new()
            .name("film".to_owned())
            .spawn(move || {
                play(&path, pixels, &playing);
                let last = playing.relock().shown.take();
                super::super::thumbs::let_go(last);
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

    /// Shows the frames of the film at `path` as they come due, from its start again at its
    /// end, while it is drawn.
    fn play(path: &str, pixels: u32, playing: &Mutex<Playing>) {
        let Ok(mut pictures) = Pictures::open(path, pixels) else {
            return;
        };
        let mut round = Round::begun(Instant::now());
        loop {
            let next = objc2::rc::autoreleasepool(|_| crate::platform::film_frame(&mut pictures));
            let Some((frame, seconds)) = next else {
                // A film of one frame is still: its first frame stands for it.
                if round.shown < 2 || pictures.rewind().is_err() {
                    return;
                }
                round = round.next();
                continue;
            };
            let Some(image) = image_of(frame) else {
                return;
            };
            if !wait_until(round.due(seconds), playing) {
                return;
            }
            let was = playing.relock().shown.replace(image);
            super::super::thumbs::let_go(was);
            crate::wake::wake();
            round.showed(seconds);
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
        use super::{FRAME_LEAST, Round};
        use std::time::{Duration, Instant};

        #[test]
        fn a_film_comes_round_again_once_its_last_frame_has_shown_as_long_as_the_others() {
            let began = Instant::now();
            let mut round = Round::begun(began);
            for seconds in [0.0, 0.1, 0.2] {
                assert_eq!(round.due(seconds), began + Duration::from_secs_f64(seconds));
                round.showed(seconds);
            }
            assert_eq!(round.shown, 3);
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
}
