//! The computer's sound off a Mac: the default microphone heard, and samples played on the
//! default output, each on a thread of its own. What a system's own sound does is behind
//! `Listens` and `Plays` (`platform::sound`: WASAPI on Windows, GStreamer on Linux); what is
//! the same on both is here.
//!
//! A device can go while it is used: a headset is unplugged, or the system's sound starts
//! again. What was heard is kept, what plays goes on in time with nobody hearing it, and the
//! device is asked for again twice a second until it is back or the sound is stopped.

use northroom_core::dictation::Unrecorded;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The device is gone, or stopped working.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lost;

/// A microphone that is open. It is made, used and let go of on one thread.
pub trait Listens: Sized {
    /// Opens the default microphone, giving one channel at `rate` samples a second.
    fn open(rate: u32) -> Result<Self, Unrecorded>;

    /// Puts what was heard since the last call after what `heard` holds. Waits for the next
    /// of it, though never much longer than a tenth of a second.
    fn read(&mut self, heard: &mut Vec<f32>) -> Result<(), Lost>;
}

/// Fills what it is given with the next samples, interleaved.
pub type Fill<'a> = &'a mut dyn FnMut(&mut [f32]);

/// An output that is open. It is made, used and let go of on one thread.
pub trait Plays: Sized {
    /// Opens the default output for `channels` interleaved at `rate` samples a second.
    fn open(rate: u32, channels: u32) -> Option<Self>;

    /// Has `fill` give what the output has room for. Waits for room, though never much longer
    /// than a tenth of a second.
    fn write(&mut self, fill: Fill) -> Result<(), Lost>;
}

/// How long what stands in for a device that is gone waits between two pieces, and after how
/// many of them the device is asked for again.
const BEAT: Duration = Duration::from_millis(20);
const ASKED_EVERY: u32 = 25;

/// What a thread that hears or plays shares with whoever stops it.
#[derive(Default)]
struct Signs {
    stopped: AtomicBool,
    /// It is opening a device, which takes a wireless headset a second or two.
    opening: AtomicBool,
}

impl Signs {
    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// What `open` opens, unless the sound was stopped.
    fn opened<Device>(&self, open: impl FnOnce() -> Option<Device>) -> Option<Device> {
        self.opening.store(true, Ordering::SeqCst);
        let device = if self.is_stopped() { None } else { open() };
        self.opening.store(false, Ordering::SeqCst);
        device
    }
}

/// Sound that is heard or played on its thread. Dropped, it stops: once this is gone, nothing
/// more is taken in or asked for. A thread that is opening a device is not waited for; it
/// takes and asks nothing once it has it, and ends.
pub struct Running {
    signs: Arc<Signs>,
    thread: Option<JoinHandle<()>>,
}

impl Running {
    fn on_a_thread(name: &str, work: impl FnOnce(&Signs) + Send + 'static) -> Option<Self> {
        let signs = Arc::new(Signs::default());
        let seen = signs.clone();
        let thread = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || work(&seen))
            .ok()?;
        Some(Self {
            signs,
            thread: Some(thread),
        })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.signs.stopped.store(true, Ordering::SeqCst);
        if self.signs.opening.load(Ordering::SeqCst) {
            return;
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Keeps the beat of a device that is gone.
struct Beat {
    due: Instant,
    beats: u32,
}

impl Beat {
    fn new() -> Self {
        Self {
            due: Instant::now(),
            beats: 0,
        }
    }

    /// Waits for the next beat. True when the device is to be asked for again.
    fn wait(&mut self) -> bool {
        self.due += BEAT;
        std::thread::sleep(self.due.saturating_duration_since(Instant::now()));
        self.beats += 1;
        self.beats.is_multiple_of(ASKED_EVERY)
    }
}

/// A device that is used on its thread, and what stands in for it while it is gone.
struct Kept<'a, Device, Open> {
    signs: &'a Signs,
    open: Open,
    device: Option<Device>,
    beat: Beat,
}

impl<'a, Device, Open: FnMut() -> Option<Device>> Kept<'a, Device, Open> {
    fn new(signs: &'a Signs, device: Option<Device>, open: Open) -> Self {
        Self {
            signs,
            open,
            device,
            beat: Beat::new(),
        }
    }

    /// Uses the device once. While it is gone this waits for a beat instead, asks for it again
    /// when that is due, and answers true.
    fn is_gone(&mut self, uses: impl FnOnce(&mut Device) -> Result<(), Lost>) -> bool {
        let Some(device) = &mut self.device else {
            if self.beat.wait() {
                self.device = self.signs.opened(&mut self.open);
            }
            return true;
        };
        if uses(device).is_err() {
            self.device = None;
            self.beat = Beat::new();
        }
        false
    }
}

/// How many samples a beat is, of one channel at `rate`.
fn beat_samples(rate: u32) -> usize {
    (BEAT.as_secs_f64() * f64::from(rate)) as usize
}

/// Gives `take` each whole `stretch` of what was heard, and keeps the rest for the next time.
/// False once it takes no more.
fn give(heard: &mut Vec<f32>, stretch: usize, take: impl FnMut(&[f32]) -> bool) -> bool {
    let whole = heard.len() - heard.len() % stretch;
    let is_wanted = heard[..whole].chunks(stretch).all(take);
    heard.drain(..whole);
    is_wanted
}

/// Hears the default microphone at `rate`: `take` is given each `stretch` of samples, on the
/// microphone's thread, until it says false or what this answers is dropped. One that does not
/// open is told of by `refused`, on that thread too: the window that asks waits for neither.
/// While a microphone that was open is gone, what is heard is silence, so that quiet is still
/// counted.
pub fn listen<Device: Listens>(
    rate: u32,
    stretch: usize,
    mut take: impl FnMut(&[f32]) -> bool + Send + 'static,
    refused: impl FnOnce(Unrecorded) + Send + 'static,
) -> Option<Running> {
    Running::on_a_thread("microphone", move |signs| {
        let device = signs.opened(|| Device::open(rate).map_err(refused).ok());
        if device.is_none() {
            return;
        }
        let mut microphone = Kept::new(signs, device, || Device::open(rate).ok());
        let mut heard = Vec::new();
        let mut is_wanted = true;
        while is_wanted && !signs.is_stopped() {
            if microphone.is_gone(|open| open.read(&mut heard)) {
                heard.resize(heard.len() + beat_samples(rate), 0.0);
            }
            is_wanted = give(&mut heard, stretch, |piece| {
                !signs.is_stopped() && take(piece)
            });
        }
    })
}

/// Plays on the default output what `fill` gives, `channels` interleaved at `rate`, until what
/// this answers is dropped. `fill` is called on the output's thread. On a computer with no
/// output it is called all the same, in time, so that a film goes on with nobody hearing it.
pub fn play<Device: Plays>(
    rate: u32,
    channels: u32,
    mut fill: impl FnMut(&mut [f32]) + Send + 'static,
) -> Option<Running> {
    Running::on_a_thread("sound output", move |signs| {
        let open = || Device::open(rate, channels);
        let mut output = Kept::new(signs, signs.opened(open), open);
        let mut unheard = vec![0.0; beat_samples(rate) * channels as usize];
        while !signs.is_stopped() {
            let is_gone = output.is_gone(|open| open.write(&mut fill));
            if is_gone && !signs.is_stopped() {
                fill(&mut unheard);
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicU32;
    use std::sync::mpsc::{Receiver, channel};

    const RATE: u32 = 16_000;
    const STRETCH: usize = 320;

    /// What comes within what a busy machine may need.
    fn next<T>(from: &Receiver<T>) -> T {
        from.recv_timeout(Duration::from_secs(20)).expect("in time")
    }

    /// Hears with `Device`, and gives the first sample and the length of each stretch.
    fn heard_from<Device: Listens>() -> (Running, Receiver<(f32, usize)>) {
        let (told, heard) = channel();
        let take = move |stretch: &[f32]| told.send((stretch[0], stretch.len())).is_ok();
        let running = listen::<Device>(RATE, STRETCH, take, |why| unreachable!("{why:?}"));
        (running.expect("a thread"), heard)
    }

    /// A microphone that gives samples in pieces of an odd size, and is lost after a few. Each
    /// one opened is a little louder than the one before.
    struct Unplugged {
        loud: f32,
        left: u32,
    }

    static OPENED: AtomicU32 = AtomicU32::new(0);

    impl Listens for Unplugged {
        fn open(rate: u32) -> Result<Self, Unrecorded> {
            assert_eq!(rate, RATE);
            Ok(Self {
                loud: (OPENED.fetch_add(1, Ordering::SeqCst) + 1) as f32,
                left: 4,
            })
        }

        fn read(&mut self, heard: &mut Vec<f32>) -> Result<(), Lost> {
            self.left = self.left.checked_sub(1).ok_or(Lost)?;
            heard.resize(heard.len() + 100, self.loud);
            Ok(())
        }
    }

    #[test]
    fn a_microphone_that_goes_is_silence_until_it_is_back() {
        let (_running, heard) = heard_from::<Unplugged>();
        assert_eq!(next(&heard), (1.0, STRETCH));
        // What was left of the first one's sound, then silence, in whole stretches.
        let mut quiet = 0;
        loop {
            let (loud, length) = next(&heard);
            assert_eq!(length, STRETCH);
            match loud {
                0.0 => quiet += 1,
                1.0 => {}
                _ => break,
            }
        }
        // About half a second of it, before the next was asked for.
        assert!(
            (ASKED_EVERY - 2..=ASKED_EVERY + 1).contains(&quiet),
            "{quiet}"
        );
    }

    struct Closed;

    impl Listens for Closed {
        fn open(_: u32) -> Result<Self, Unrecorded> {
            Err(Unrecorded::Blocked)
        }

        fn read(&mut self, _: &mut Vec<f32>) -> Result<(), Lost> {
            unreachable!("never opened")
        }
    }

    #[test]
    fn why_a_microphone_does_not_open_is_told() {
        let (told, refused) = channel();
        let take = |_: &[f32]| unreachable!("nothing is heard");
        let _running = listen::<Closed>(RATE, STRETCH, take, move |why| {
            told.send(why).expect("told");
        });
        assert_eq!(next(&refused), Unrecorded::Blocked);
    }

    /// A headset that takes as long to open as the test lets it.
    struct Slow;

    static OPENS: Mutex<()> = Mutex::new(());
    static ASKED: AtomicBool = AtomicBool::new(false);

    impl Listens for Slow {
        fn open(_: u32) -> Result<Self, Unrecorded> {
            ASKED.store(true, Ordering::SeqCst);
            drop(OPENS.lock());
            Ok(Self)
        }

        fn read(&mut self, _: &mut Vec<f32>) -> Result<(), Lost> {
            unreachable!("it was stopped before it opened")
        }
    }

    #[test]
    fn nobody_waits_for_a_microphone_that_is_slow_to_open() {
        let opens = OPENS.lock().expect("held");
        let (kept, let_go) = channel::<()>();
        let take = move |_: &[f32]| kept.send(()).is_ok();
        let running = listen::<Slow>(RATE, STRETCH, take, |why| unreachable!("{why:?}"));
        while !ASKED.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        // Neither beginning nor stopping waited, or this would never be reached.
        drop(running);
        drop(opens);
        // Its thread ends once it is open, having taken nothing.
        let ended = let_go.recv_timeout(Duration::from_secs(20));
        assert_eq!(ended, Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
    }

    struct Steady;

    impl Listens for Steady {
        fn open(_: u32) -> Result<Self, Unrecorded> {
            Ok(Self)
        }

        fn read(&mut self, heard: &mut Vec<f32>) -> Result<(), Lost> {
            std::thread::sleep(Duration::from_millis(1));
            heard.resize(heard.len() + STRETCH, 0.5);
            Ok(())
        }
    }

    #[test]
    fn nothing_is_taken_in_once_it_is_stopped_or_over() {
        let taken = Arc::new(AtomicU32::new(0));
        let count = taken.clone();
        let counts = move |_: &[f32]| {
            count.fetch_add(1, Ordering::SeqCst);
            true
        };
        let running = listen::<Steady>(RATE, STRETCH, counts, |why| unreachable!("{why:?}"));
        std::thread::sleep(Duration::from_millis(20));
        drop(running);
        let after = taken.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(taken.load(Ordering::SeqCst), after);

        // One that has heard enough lets the microphone go by itself.
        let (told, heard) = channel();
        let once = move |_: &[f32]| {
            told.send(()).expect("told");
            false
        };
        let _running = listen::<Steady>(RATE, STRETCH, once, |why| unreachable!("{why:?}"));
        next(&heard);
        assert!(heard.recv_timeout(Duration::from_secs(20)).is_err());
    }

    /// An output that takes ten samples at a time, and is lost after two.
    struct Brief(u32);

    static PLAYED: Mutex<Vec<f32>> = Mutex::new(Vec::new());

    impl Plays for Brief {
        fn open(rate: u32, channels: u32) -> Option<Self> {
            assert_eq!((rate, channels), (48_000, 2));
            PLAYED.lock().expect("played").is_empty().then_some(Self(2))
        }

        fn write(&mut self, fill: Fill) -> Result<(), Lost> {
            self.0 = self.0.checked_sub(1).ok_or(Lost)?;
            let mut room = [0.0; 10];
            fill(&mut room);
            PLAYED.lock().expect("played").extend(room);
            Ok(())
        }
    }

    #[test]
    fn what_plays_goes_on_in_time_when_its_output_goes() {
        let (told, asked) = channel();
        let mut at = 0.0;
        let running = play::<Brief>(48_000, 2, move |samples| {
            samples.fill(at);
            at += 1.0;
            let _ = told.send((samples.len(), Instant::now()));
        });
        assert_eq!((next(&asked).0, next(&asked).0), (10, 10));
        let (length, began) = next(&asked);
        // A fiftieth of a second of two channels.
        assert_eq!(length, 960 * 2);
        for _ in 0..4 {
            next(&asked);
        }
        assert!(next(&asked).1 - began >= BEAT * 4);
        drop(running);
        let played = PLAYED.lock().expect("played").clone();
        assert_eq!(played, [[0.0; 10], [1.0; 10]].concat());
    }
}
