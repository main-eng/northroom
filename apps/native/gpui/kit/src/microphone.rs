//! The microphone, for dictation (the core's `dictation`, ADR-0022): whether the app may use
//! it, and what it hears while a person speaks, as one channel at 16,000 samples a second,
//! with how loud they are for the bars that show it.
//!
//! It is the default input, which gives the sound at that rate whatever the microphone's own
//! is: an audio queue on a Mac (Audio Toolbox), and the system's sound elsewhere (`sound`).
//! A Mac asks the person once, in the words of the app's `NSMicrophoneUsageDescription`; an
//! app with no such words is ended by the system for asking, so there a build that is not the
//! bundle (one run from a terminal) has no microphone at all. Windows asks nothing and has a
//! setting that keeps programs from the microphone, found out by opening it. Linux has
//! neither.
//!
//! Each time more is heard the core is told what is held (`dictation_recorded`), from the
//! microphone's own thread: it has the scribe write down a piece meanwhile, which is then let
//! go of here, and says when listening ended by itself, after which no more is taken in. So
//! a person can talk on for minutes, with the window in view or not.
//!
//! A check hears a file in place of the microphone (`NR_MICROPHONE_HEARS`, raw samples as
//! 32-bit floats at that rate), played at the pace it was said, and asks the system nothing.

use northroom_core::dictation::ffi::{Recorded, dictation_loudness, dictation_recorded};
use northroom_core::dictation::{BARS, Unrecorded};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Samples a second, in one channel.
pub const RATE: u32 = 16_000;
/// Samples in one stretch the microphone gives: a fiftieth of a second, which is how often
/// the bars can change.
const STRETCH: usize = 320;
/// How far apart, in stretches, the loudness two neighbouring bars show is, so a word runs
/// along them; and how much of its height a bar keeps from one stretch to the next as it
/// falls, so it does not flicker.
const BARS_APART: usize = 2;
const FALLS_TO: f32 = 0.8;

/// The name of the file a check hears in place of the microphone.
const HEARS: &str = "NR_MICROPHONE_HEARS";

/// Whether the person lets the app use the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    Given,
    /// They have not been asked yet.
    Unasked,
    Refused,
}

/// What becomes of what is held, asked each time more is heard: given all the samples held
/// and how loud the newest stretch of them is.
type Judge = Box<dyn FnMut(&[f32], f32) -> Recorded + Send>;

/// When capture ends on the recording thread the window might be hidden.
/// Stop at the source, and ignore any remaining callbacks as the queue drains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Refill,
    Stop,
    Discard,
}

/// What has been heard and not let go of, filled from the microphone's own thread.
#[derive(Default)]
struct Heard {
    samples: Vec<f32>,
    /// How loud each of the last stretches was, the newest last.
    loud: Vec<f32>,
    /// Who says what becomes of what is held; nobody, and all of it is kept.
    judge: Option<Judge>,
    /// Listening is over: nothing more is taken in.
    over: bool,
}

impl Heard {
    /// Hears the next `stretch` of samples: takes it in, lets go of what the judge says
    /// the scribe was given, and takes nothing more once the judge says listening is over.
    fn hear(&mut self, stretch: &[f32]) -> Next {
        if self.over {
            return Next::Discard;
        }
        if stretch.is_empty() {
            return Next::Refill;
        }
        let loud = self.take(stretch);
        let Some(judge) = &mut self.judge else {
            return Next::Refill;
        };
        match judge(&self.samples, loud) {
            Recorded::Given(count) => {
                self.samples.drain(..count.min(self.samples.len()));
                Next::Refill
            }
            Recorded::Over => {
                self.over = true;
                Next::Stop
            }
        }
    }

    /// Takes in the next `stretch` of samples, and says how loud it is, from 0 to 1.
    fn take(&mut self, stretch: &[f32]) -> f32 {
        if stretch.is_empty() {
            return 0.0;
        }
        self.samples.extend_from_slice(stretch);
        let squares: f32 = stretch.iter().map(|sample| sample * sample).sum();
        let loud = dictation_loudness((squares / stretch.len() as f32).sqrt());
        let falling = self.loud.last().copied().unwrap_or(0.0) * FALLS_TO;
        self.loud.push(loud.max(falling));
        let kept = BARS * BARS_APART;
        if self.loud.len() > kept {
            self.loud.drain(..self.loud.len() - kept);
        }
        loud
    }

    /// How loud the person is for each of the bars: the middle one now, and those either
    /// side of it a moment before. `None` until anything was heard.
    fn loud(&self) -> Option<[f32; BARS]> {
        let newest = self.loud.len().checked_sub(1)?;
        let middle = BARS / 2;
        Some(std::array::from_fn(|bar| {
            let ago = bar.abs_diff(middle) * BARS_APART;
            newest.checked_sub(ago).map_or(0.0, |at| self.loud[at])
        }))
    }
}

type Shared = Arc<Mutex<Heard>>;

fn locked(shared: &Shared) -> std::sync::MutexGuard<'_, Heard> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The microphone while it records. Dropped, it stops, and what it heard is gone.
pub struct Recording {
    heard: Shared,
    source: Source,
    /// Why there is no microphone to hear, once that is known.
    refused: Arc<OnceLock<Unrecorded>>,
}

enum Source {
    /// None could be started.
    None,
    /// A check's file, played by a thread until this is set.
    File(Arc<AtomicBool>),
    #[cfg(target_os = "macos")]
    Queue(mac::Queue),
    /// The system's sound, which stops by itself as this goes.
    #[cfg(not(target_os = "macos"))]
    Device { _running: crate::sound::Running },
}

impl Recording {
    /// Starts recording what is said for the message box of terminal `number`: the core is
    /// told what is held each time more is heard. `refused` says when there is no microphone
    /// to hear; the window is asked to draw again as that is found out (`wake`).
    pub fn start(number: u64) -> Recording {
        let judge: Judge =
            Box::new(move |recorded, loud| dictation_recorded(number, recorded, loud));
        Self::judged_by(Some(judge))
    }

    /// Starts recording, with `judge` to say what becomes of what is held.
    fn judged_by(judge: Option<Judge>) -> Recording {
        let heard = Shared::new(Mutex::new(Heard {
            judge,
            ..Heard::default()
        }));
        let refused = Arc::new(OnceLock::new());
        let source = match std::env::var_os(HEARS) {
            Some(file) => std::fs::read(file)
                .ok()
                .map(|said| Source::File(play(said, heard.clone()))),
            None => Self::of_the_microphone(heard.clone(), refused.clone()),
        };
        let source = source.unwrap_or_else(|| {
            let _ = refused.set(Unrecorded::Missing);
            Source::None
        });
        Recording {
            heard,
            source,
            refused,
        }
    }

    #[cfg(target_os = "macos")]
    fn of_the_microphone(heard: Shared, _: Arc<OnceLock<Unrecorded>>) -> Option<Source> {
        mac::Queue::start(heard).map(Source::Queue)
    }

    #[cfg(not(target_os = "macos"))]
    fn of_the_microphone(heard: Shared, refused: Arc<OnceLock<Unrecorded>>) -> Option<Source> {
        use crate::platform::sound::Microphone;
        let take = move |stretch: &[f32]| locked(&heard).hear(stretch) == Next::Refill;
        let tell = move |why| {
            let _ = refused.set(why);
            crate::wake::wake();
        };
        crate::sound::listen::<Microphone>(RATE, STRETCH, take, tell)
            .map(|_running| Source::Device { _running })
    }

    /// Why nothing is heard, when there is no microphone to hear or the person does not let the
    /// app use it. A wireless one takes a second or two to be found missing.
    pub fn refused(&self) -> Option<Unrecorded> {
        self.refused.get().copied()
    }

    /// How loud the person is now, for each of the bars, from 0 to 1. `None` while the
    /// microphone is being opened.
    pub fn loud(&self) -> Option<[f32; BARS]> {
        locked(&self.heard).loud()
    }

    /// Stops recording and gives what was heard and not let go of.
    pub fn finish(self) -> Vec<f32> {
        let heard = self.heard.clone();
        drop(self);
        let mut heard = locked(&heard);
        std::mem::take(&mut heard.samples)
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        match &mut self.source {
            Source::None => {}
            Source::File(stopped) => stopped.store(true, Ordering::SeqCst),
            #[cfg(target_os = "macos")]
            Source::Queue(queue) => queue.stop(),
            #[cfg(not(target_os = "macos"))]
            Source::Device { .. } => {}
        }
    }
}

/// Plays the samples in `bytes` into `heard` at the pace they were said, then silence, until
/// the flag it answers is set.
fn play(bytes: Vec<u8>, heard: Shared) -> Arc<AtomicBool> {
    let stopped = Arc::new(AtomicBool::new(false));
    let seen = stopped.clone();
    let (fours, _) = bytes.as_chunks::<4>();
    let samples: Vec<f32> = fours.iter().map(|four| f32::from_le_bytes(*four)).collect();
    std::thread::spawn(move || {
        let every = Duration::from_secs_f64(STRETCH as f64 / f64::from(RATE));
        let mut due = Instant::now() + every;
        let mut stretches = samples.chunks(STRETCH);
        while !seen.load(Ordering::SeqCst) {
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            due += every;
            let stretch = stretches.next().unwrap_or(&[0.0; STRETCH]);
            if seen.load(Ordering::SeqCst) || locked(&heard).hear(stretch) != Next::Refill {
                break;
            }
        }
    });
    stopped
}

/// Whether this build can record at all: on a Mac, only as the bundle, whose words the
/// system asks the person with, unless a check gives a file to hear.
pub fn records() -> bool {
    if std::env::var_os(HEARS).is_some() {
        return true;
    }
    #[cfg(target_os = "macos")]
    return mac::can_ask();
    #[cfg(not(target_os = "macos"))]
    true
}

/// Whether the person lets the app use the microphone, where that can be told without opening
/// it: on a Mac. A check's file needs no leave.
pub fn leave() -> Leave {
    if std::env::var_os(HEARS).is_some() {
        return Leave::Given;
    }
    #[cfg(target_os = "macos")]
    return mac::leave();
    #[cfg(not(target_os = "macos"))]
    Leave::Given
}

/// Has the system ask the person, once, whether the app may use the microphone. `answered`
/// is called when they have, from a thread of the system's.
pub fn ask(answered: fn()) {
    #[cfg(target_os = "macos")]
    mac::ask(answered);
    #[cfg(not(target_os = "macos"))]
    let _ = answered;
}

/// The address of the system's settings for which apps may use the microphone. Linux has no
/// such setting, and never keeps the app from it.
pub const SETTINGS: &str = if cfg!(target_os = "macos") {
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
} else {
    "ms-settings:privacy-microphone"
};

#[cfg(target_os = "macos")]
mod mac {
    //! The default input, heard through an audio queue, and the person's leave to hear it.

    use super::{Leave, Next, RATE, STRETCH, Shared};
    use block2::RcBlock;
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    use std::ffi::c_void;
    use std::sync::Arc;

    type OsStatus = i32;
    type AudioQueue = *mut c_void;

    const LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
    const FLOAT: u32 = 1;
    const PACKED: u32 = 8;
    /// How many buffers the queue fills in turn.
    const BUFFERS: usize = 4;

    #[repr(C)]
    struct StreamDescription {
        rate: f64,
        format: u32,
        flags: u32,
        bytes_per_packet: u32,
        frames_per_packet: u32,
        bytes_per_frame: u32,
        channels: u32,
        bits: u32,
        reserved: u32,
    }

    /// `AudioQueueBuffer`, as far as its filled bytes.
    #[repr(C)]
    struct Buffer {
        capacity: u32,
        data: *mut c_void,
        bytes: u32,
    }

    type Filled = extern "C" fn(
        context: *mut c_void,
        queue: AudioQueue,
        buffer: *mut Buffer,
        start: *const c_void,
        packets: u32,
        descriptions: *const c_void,
    );

    #[link(name = "AudioToolbox", kind = "framework")]
    unsafe extern "C" {
        fn AudioQueueNewInput(
            format: *const StreamDescription,
            filled: Filled,
            context: *mut c_void,
            run_loop: *const c_void,
            run_loop_mode: *const c_void,
            flags: u32,
            queue: *mut AudioQueue,
        ) -> OsStatus;
        fn AudioQueueAllocateBuffer(
            queue: AudioQueue,
            bytes: u32,
            buffer: *mut *mut Buffer,
        ) -> OsStatus;
        fn AudioQueueEnqueueBuffer(
            queue: AudioQueue,
            buffer: *mut Buffer,
            descriptions: u32,
            description: *const c_void,
        ) -> OsStatus;
        fn AudioQueueStart(queue: AudioQueue, start: *const c_void) -> OsStatus;
        fn AudioQueueStop(queue: AudioQueue, immediately: u8) -> OsStatus;
        fn AudioQueueDispose(queue: AudioQueue, immediately: u8) -> OsStatus;
    }

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        /// `AVMediaTypeAudio`, an `NSString`.
        static AVMediaTypeAudio: *mut AnyObject;
    }

    /// A running input queue and what it fills.
    pub struct Queue {
        queue: AudioQueue,
        /// The queue's context: a count of `heard` that is given back when it is disposed of.
        context: *const std::sync::Mutex<super::Heard>,
    }

    // SAFETY: an audio queue is used from any thread, and the context is an `Arc`'s pointer.
    unsafe impl Send for Queue {}

    /// The queue filled `buffer`: its samples are taken in, and it is given back to be
    /// filled again. Called on the queue's own thread.
    extern "C" fn filled(
        context: *mut c_void,
        queue: AudioQueue,
        buffer: *mut Buffer,
        _: *const c_void,
        _: u32,
        _: *const c_void,
    ) {
        // SAFETY: `context` is the `Arc`'s pointer `Queue::start` gave, alive until the queue
        // is disposed of, which waits for this callback to return; the buffer is the queue's,
        // holding `bytes` bytes of 32-bit floats.
        unsafe {
            let heard = &*context.cast::<std::sync::Mutex<super::Heard>>();
            let count = (*buffer).bytes as usize / size_of::<f32>();
            let samples = std::slice::from_raw_parts((*buffer).data.cast::<f32>(), count);
            let next = heard
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .hear(samples);
            // Release the lock before calling the queue. The asynchronous stop can
            // deliver more buffers. Queue::stop still owns disposal and the context.
            match next {
                Next::Refill => {
                    AudioQueueEnqueueBuffer(queue, buffer, 0, std::ptr::null());
                }
                Next::Stop => {
                    AudioQueueStop(queue, 0);
                }
                Next::Discard => {}
            }
        }
    }

    impl Queue {
        /// Starts hearing the default input into `heard`. `None` when there is none, or the
        /// system will not start it.
        pub fn start(heard: Shared) -> Option<Queue> {
            let format = StreamDescription {
                rate: f64::from(RATE),
                format: LINEAR_PCM,
                flags: FLOAT | PACKED,
                bytes_per_packet: 4,
                frames_per_packet: 1,
                bytes_per_frame: 4,
                channels: 1,
                bits: 32,
                reserved: 0,
            };
            let context = Arc::into_raw(heard);
            let mut queue: AudioQueue = std::ptr::null_mut();
            // SAFETY: a format and storage for the queue; the context outlives the queue,
            // which `stop` disposes of before giving the count back.
            let made = unsafe {
                AudioQueueNewInput(
                    &format,
                    filled,
                    context.cast_mut().cast(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    &mut queue,
                )
            };
            let mut started = Queue { queue, context };
            if made != 0 || queue.is_null() {
                started.queue = std::ptr::null_mut();
                started.stop();
                return None;
            }
            for _ in 0..BUFFERS {
                let mut buffer: *mut Buffer = std::ptr::null_mut();
                let bytes = (STRETCH * size_of::<f32>()) as u32;
                // SAFETY: the queue made above, and storage for one of its buffers.
                let given = unsafe {
                    AudioQueueAllocateBuffer(queue, bytes, &mut buffer) == 0
                        && AudioQueueEnqueueBuffer(queue, buffer, 0, std::ptr::null()) == 0
                };
                if !given {
                    started.stop();
                    return None;
                }
            }
            // SAFETY: the queue made above.
            if unsafe { AudioQueueStart(queue, std::ptr::null()) } != 0 {
                started.stop();
                return None;
            }
            Some(started)
        }

        /// Stops the queue, once: nothing more is taken in after this returns.
        pub fn stop(&mut self) {
            if !self.queue.is_null() {
                // SAFETY: the queue this made. Stopping and disposing at once wait for a
                // callback that is running, and no other is made after.
                unsafe {
                    AudioQueueStop(self.queue, 1);
                    AudioQueueDispose(self.queue, 1);
                }
                self.queue = std::ptr::null_mut();
            }
            if !self.context.is_null() {
                // SAFETY: the pointer `Arc::into_raw` gave in `start`, given back once.
                drop(unsafe { Arc::from_raw(self.context) });
                self.context = std::ptr::null();
            }
        }
    }

    impl Drop for Queue {
        fn drop(&mut self) {
            self.stop();
        }
    }

    /// Whether the app has the words the system asks the person with. Without them the
    /// system ends an app that asks.
    pub fn can_ask() -> bool {
        // SAFETY: the main bundle and a key's name; the answer is an object or nil.
        unsafe {
            let bundle: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
            let key: *mut AnyObject = msg_send![
                class!(NSString),
                stringWithUTF8String: c"NSMicrophoneUsageDescription".as_ptr()
            ];
            let words: *mut AnyObject = msg_send![bundle, objectForInfoDictionaryKey: key];
            !words.is_null()
        }
    }

    pub fn leave() -> Leave {
        // SAFETY: a class method that takes the media's kind and answers a number:
        // not determined 0, restricted 1, denied 2, authorized 3.
        let status: isize = unsafe {
            msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio]
        };
        match status {
            3 => Leave::Given,
            0 => Leave::Unasked,
            _ => Leave::Refused,
        }
    }

    pub fn ask(answered: fn()) {
        if !can_ask() {
            return;
        }
        let done = RcBlock::new(move |_: Bool| answered());
        // SAFETY: the media's kind and a block the system copies and calls once.
        unsafe {
            let _: () = msg_send![
                class!(AVCaptureDevice),
                requestAccessForMediaType: AVMediaTypeAudio,
                completionHandler: &*done
            ];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stretch as loud as `sample` throughout.
    fn stretch(sample: f32) -> [f32; STRETCH] {
        [sample; STRETCH]
    }

    #[test]
    fn what_is_heard_is_kept_and_the_bars_follow_how_loud_it_is() {
        let mut heard = Heard::default();
        assert_eq!(heard.loud(), None, "it hears nothing yet");
        heard.take(&stretch(0.5));
        assert_eq!(heard.samples.len(), STRETCH);
        // The newest loudness is the middle bar's; the others have not had it yet.
        let loud = heard.loud().expect("heard");
        assert!(loud[2] > 0.9, "{loud:?}");
        assert_eq!((loud[0], loud[1], loud[3], loud[4]), (0.0, 0.0, 0.0, 0.0));
        // Two stretches on it has reached the bars either side, and four on, the outer two.
        heard.take(&stretch(0.5));
        heard.take(&stretch(0.5));
        let loud = heard.loud().expect("heard");
        assert!(loud[1] > 0.9 && loud[3] > 0.9 && loud[0] == 0.0, "{loud:?}");
        heard.take(&stretch(0.5));
        heard.take(&stretch(0.5));
        let loud = heard.loud().expect("heard");
        assert!(loud.iter().all(|bar| *bar > 0.9));
        assert_eq!(heard.samples.len(), STRETCH * 5);
        // Nothing given takes nothing in.
        heard.take(&[]);
        assert_eq!(heard.samples.len(), STRETCH * 5);
    }

    #[test]
    fn what_the_scribe_was_given_is_let_go_and_nothing_is_taken_in_once_it_is_over() {
        // The judge is given all that is held; it takes a piece at four stretches, and ends
        // listening at the seventh it is asked about.
        let mut asked = 0;
        let judge: Judge = Box::new(move |held, loud| {
            asked += 1;
            assert!(loud > 0.9, "{loud}");
            match (asked, held.len() / STRETCH) {
                (7, _) => Recorded::Over,
                (_, 4) => Recorded::Given(STRETCH * 3),
                _ => Recorded::Given(0),
            }
        });
        let mut heard = Heard {
            judge: Some(judge),
            ..Heard::default()
        };
        for _ in 0..4 {
            heard.hear(&stretch(0.5));
        }
        assert_eq!(heard.samples.len(), STRETCH);
        heard.hear(&stretch(0.5));
        heard.hear(&stretch(0.5));
        assert_eq!(heard.samples.len(), STRETCH * 3);
        // Stop once, then discard every late callback, including empty ones.
        assert_eq!(heard.hear(&stretch(0.5)), Next::Stop);
        assert_eq!(heard.hear(&stretch(0.5)), Next::Discard);
        assert_eq!(heard.hear(&[]), Next::Discard);
        assert_eq!(heard.samples.len(), STRETCH * 4);
        assert!(heard.over);
    }

    #[test]
    fn a_bar_falls_a_little_at_a_time_in_silence() {
        let mut heard = Heard::default();
        heard.take(&stretch(0.5));
        let middle = |heard: &Heard| heard.loud().expect("heard")[BARS / 2];
        let spoke = middle(&heard);
        heard.take(&stretch(0.0));
        let after = middle(&heard);
        assert!((after - spoke * FALLS_TO).abs() < 1e-6, "{spoke} {after}");
        for _ in 0..60 {
            heard.take(&stretch(0.0));
        }
        assert!(middle(&heard) < 0.001);
        // Only what the bars need of the loudness is kept, however long it goes on.
        assert_eq!(heard.loud.len(), BARS * BARS_APART);
    }

    #[test]
    fn the_recorder_stops_on_its_own_without_waiting_for_another_frame() {
        let heard = Shared::new(Mutex::new(Heard {
            judge: Some(Box::new(|_, _| Recorded::Over)),
            ..Heard::default()
        }));
        let stopped = play(Vec::new(), heard.clone());
        let deadline = Instant::now() + Duration::from_secs(3);
        while Arc::strong_count(&heard) > 1 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        stopped.store(true, Ordering::SeqCst);
        assert_eq!(Arc::strong_count(&heard), 1);
        assert_eq!(locked(&heard).samples.len(), STRETCH);
    }

    #[test]
    fn a_file_is_heard_at_the_pace_it_was_said() {
        // Ten seconds of it, so a test that is kept waiting never hears its end.
        let said: Vec<u8> = (0..STRETCH * 500)
            .flat_map(|_| 0.25_f32.to_le_bytes())
            .collect();
        let heard = Shared::default();
        let began = Instant::now();
        let stopped = play(said, heard.clone());
        // A busy runner can delay the worker's first time slice. Wait for six
        // stretches, still checking that they did not arrive ahead of schedule.
        let target = STRETCH * 6;
        let taken = loop {
            let count = locked(&heard).samples.len();
            if count >= target || began.elapsed() >= Duration::from_secs(3) {
                break count;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let waited = began.elapsed();
        stopped.store(true, Ordering::SeqCst);
        let most = (waited.as_millis() as usize / 20 + 1) * STRETCH;
        assert!((target..=most).contains(&taken), "{taken} in {waited:?}");
        assert!(locked(&heard).samples.iter().all(|sample| *sample == 0.25));
    }

    /// The real microphone, run by hand where the system already lets this program use one
    /// (`cargo test -p kit --lib microphone -- --ignored --nocapture`). It asks the system
    /// nothing: without leave it checks nothing.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs a microphone the system already lets this program use"]
    fn the_real_microphone_is_heard() {
        if std::env::var_os(HEARS).is_some() || leave() != Leave::Given {
            eprintln!(
                "no leave to use the microphone ({:?}): nothing checked",
                leave()
            );
            return;
        }
        let recording = Recording::judged_by(None);
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(recording.refused(), None);
        let heard = recording.finish();
        // About a second of sound, at the rate the scribe hears.
        let second = RATE as usize;
        assert!(
            (second / 2..=second * 3 / 2).contains(&heard.len()),
            "{}",
            heard.len()
        );
        let peak = heard
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        eprintln!("heard {} samples, the loudest {peak}", heard.len());
    }
}
