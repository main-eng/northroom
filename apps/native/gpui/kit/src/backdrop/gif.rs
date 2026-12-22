//! A GIF advances only when an open area drew the previous frame. The reader owns the
//! compositing canvas and the compressed bytes. It prepares one frame ahead, then waits for
//! the window to ask again. Dropping the request sender also interrupts a long frame delay.

use gpui::RenderImage;
use image::{AnimationDecoder, Frame, ImageDecoder, Limits, codecs::gif::GifDecoder};
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

type Image = Arc<RenderImage>;

pub(super) struct Player {
    requests: SyncSender<Instant>,
    frames: Receiver<Image>,
    current: Option<Image>,
}

impl Player {
    pub fn start(path: String) -> Self {
        let (requests, requested) = mpsc::sync_channel(1);
        let (ready, frames) = mpsc::sync_channel(1);
        let _ = requests.try_send(Instant::now());
        std::thread::spawn(move || {
            if let Some(bytes) = northroom_core::skin::gif_bytes(Path::new(&path)) {
                play(&bytes, requested, ready);
            }
        });
        Self {
            requests,
            frames,
            current: None,
        }
    }

    pub fn advance(&mut self) -> Option<Image> {
        let next = self.frames.try_recv().ok()?;
        let _ = self.requests.try_send(Instant::now());
        self.current.replace(next)
    }

    pub fn image(&self) -> Option<Image> {
        self.current.clone()
    }
}

fn decode(bytes: &[u8]) -> Option<image::Frames<'_>> {
    let mut decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 4096 * 2160 {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(128 * 1024 * 1024);
    decoder.set_limits(limits).ok()?;
    Some(decoder.into_frames())
}

/// Frame zero is already on screen as the ordinary wallpaper. A one-frame file never
/// wakes the window. Start a new decoder at each loop so disposal resets too.
fn play(bytes: &[u8], requested: Receiver<Instant>, ready: SyncSender<Image>) -> Option<()> {
    let mut frames = decode(bytes)?;
    let mut delay = duration(&frames.next()?.ok()?);
    let mut next = frames.next()?.ok()?;
    loop {
        let shown = requested.recv().ok()?;
        let due = shown + delay;
        delay = duration(&next);
        let image = render(next)?;
        if requested.recv_timeout(due.saturating_duration_since(Instant::now()))
            != Err(RecvTimeoutError::Timeout)
        {
            return None;
        }
        ready.send(image).ok()?;
        crate::wake::wake();
        next = match frames.next() {
            Some(frame) => frame.ok()?,
            None => {
                frames = decode(bytes)?;
                frames.next()?.ok()?
            }
        };
    }
}

fn duration(frame: &Frame) -> Duration {
    let delay = Duration::from(frame.delay());
    if delay.is_zero() {
        Duration::from_millis(100)
    } else {
        delay.max(Duration::from_millis(33))
    }
}

fn render(frame: Frame) -> Option<Image> {
    let buffer = frame.into_buffer();
    let (width, height) = buffer.dimensions();
    let mut pixels = buffer.into_raw();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    crate::display::image(width, height, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Rgba, RgbaImage, codecs::gif::GifEncoder};

    fn animation(count: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        let frames = (0..count).map(|i| {
            Frame::from_parts(
                RgbaImage::from_pixel(2, 2, Rgba([i * 50, 0, 0, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(60, 1),
            )
        });
        GifEncoder::new(&mut bytes).encode_frames(frames).unwrap();
        bytes
    }

    #[test]
    fn the_reader_waits_for_visible_frames_and_rewinds_to_the_first() {
        let (ask, requested) = mpsc::sync_channel(1);
        let (ready, frames) = mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || play(&animation(2), requested, ready));
        for expected in [true, false, true] {
            assert!(frames.try_recv().is_err());
            ask.send(Instant::now() - Duration::from_secs(1)).unwrap();
            let picture = frames.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(picture.as_bytes(0).unwrap()[2] > 0, expected);
        }
        drop(ask);
        assert!(worker.join().unwrap().is_none());
    }

    #[test]
    fn static_invalid_and_oversize_files_do_not_start_a_loop() {
        let mut large = animation(2);
        large[6..10].fill(255);
        for data in [vec![], large, animation(1)] {
            let (_ask, requested) = mpsc::sync_channel(1);
            let (ready, frames) = mpsc::sync_channel(1);
            assert!(play(&data, requested, ready).is_none());
            assert!(frames.try_recv().is_err());
        }
    }

    #[test]
    fn delays_are_preserved_except_for_runaway_rates() {
        let bytes = animation(2);
        let first = decode(&bytes).unwrap().next().unwrap().unwrap();
        assert_eq!(duration(&first), Duration::from_millis(60));
        assert_eq!(
            duration(&Frame::new(RgbaImage::new(1, 1))),
            Duration::from_millis(100)
        );
    }
}
