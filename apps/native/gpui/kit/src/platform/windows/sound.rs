//! Windows' own sound (WASAPI), for `crate::sound`. Each stream is opened on what Windows calls
//! the default device, not on the device that is the default now, so it moves with the person's
//! choice while it runs. Windows turns the device's rate and channels into those asked for.

use crate::sound::{Fill, Listens, Lost, Plays};
use northroom_core::dictation::Unrecorded;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
    ActivateAudioInterfaceAsync, DEVINTERFACE_AUDIO_CAPTURE, DEVINTERFACE_AUDIO_RENDER,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
    IAudioRenderClient, WAVEFORMATEX,
};
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW,
    WaitForSingleObject,
};
use windows::core::{Error, GUID, HRESULT, HSTRING, Interface, Ref, Result, implement, w};

/// How much sound Windows holds for a stream, in its unit of 100 ns: of what is heard, enough
/// that none is lost while the thread is kept waiting; of what plays, as little as plays
/// without a gap, since a film's sound is behind its picture by as much.
const HEARD_HELD: i64 = 2_000_000;
const PLAYED_HELD: i64 = 300_000;
/// How long a stream waits for its device before it looks whether it is to stop.
const WAIT_MS: u32 = 100;
/// How long Windows may take to open a device. A wireless headset takes a second or two.
const OPENS_WITHIN: Duration = Duration::from_secs(10);

/// COM on this thread, as long as this is held.
struct Com(bool);

impl Com {
    fn new() -> Self {
        // SAFETY: let go of on the same thread, below, where it was given.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: given to this thread in `new`, and what was made with it is gone: it is
            // the last field of what holds it.
            unsafe { CoUninitialize() };
        }
    }
}

/// The event Windows sets when a stream has more to read, or room for more.
struct Ready(HANDLE);

impl Ready {
    fn new() -> Result<Self> {
        // SAFETY: an event with no name, closed below.
        unsafe { CreateEventW(None, false, false, None) }.map(Self)
    }

    fn wait(&self) {
        // SAFETY: the event this made.
        unsafe { WaitForSingleObject(self.0, WAIT_MS) };
    }
}

impl Drop for Ready {
    fn drop(&mut self) {
        // SAFETY: the event this made, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Told by Windows, on a thread of its own, that a device was opened or could not be.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// The path of the default device of a `kind`, whichever device that is.
fn default_of(kind: GUID) -> HSTRING {
    HSTRING::from(format!("{{{kind:?}}}"))
}

/// The device at `path`, not yet set up.
fn client(path: &HSTRING) -> Result<IAudioClient> {
    let (told, activated) = channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Activated(told).into();
    // SAFETY: a path and an interface's id that outlive the call, and a handler Windows counts.
    let asked = unsafe { ActivateAudioInterfaceAsync(path, &IAudioClient::IID, None, &handler)? };
    if activated.recv_timeout(OPENS_WITHIN).is_err() {
        return Err(Error::from_hresult(HRESULT::from_win32(
            windows::Win32::Foundation::WAIT_TIMEOUT.0,
        )));
    }
    let mut came = HRESULT(0);
    let mut device = None;
    // SAFETY: storage for both answers; Windows has said it is done.
    unsafe { asked.GetActivateResult(&mut came, &mut device)? };
    came.ok()?;
    device.ok_or_else(Error::empty)?.cast()
}

/// A stream of the device at `path`, started: `channels` of 32-bit floats at `rate`, `held` of
/// them kept by Windows, with `more` of its flags.
struct Stream {
    client: IAudioClient,
    ready: Ready,
}

impl Stream {
    fn new(path: &HSTRING, rate: u32, channels: u32, held: i64, more: u32) -> Result<Self> {
        let client = client(path)?;
        let ready = Ready::new()?;
        let frame = channels as u16 * size_of::<f32>() as u16;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: channels as u16,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * u32::from(frame),
            nBlockAlign: frame,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
            | more;
        // SAFETY: the format outlives the call, and the event the stream.
        unsafe {
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, held, 0, &format, None)?;
            client.SetEventHandle(ready.0)?;
        }
        Ok(Self { client, ready })
    }

    fn start(&self) -> Result<()> {
        // SAFETY: set up in `new`.
        unsafe { self.client.Start() }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: set up in `new`. One that never started is no worse for it.
        let _ = unsafe { self.client.Stop() };
    }
}

/// The default microphone. What is made with COM is let go of before COM is.
pub struct Microphone {
    heard: IAudioCaptureClient,
    stream: Stream,
    _com: Com,
}

impl Microphone {
    /// Opens the device at `path` to be heard, with `more` of a stream's flags.
    fn at(path: &HSTRING, rate: u32, more: u32) -> Result<Self> {
        let com = Com::new();
        let stream = Stream::new(path, rate, 1, HEARD_HELD, more)?;
        // SAFETY: a stream set up to be heard has this.
        let heard = unsafe { stream.client.GetService()? };
        stream.start()?;
        Ok(Self {
            heard,
            stream,
            _com: com,
        })
    }

    /// Puts what Windows holds after what `heard` holds.
    fn take(&self, heard: &mut Vec<f32>) -> Result<()> {
        // SAFETY: each buffer is read before it is given back, within the frames it holds: one
        // sample each, since one channel was asked for.
        unsafe {
            while self.heard.GetNextPacketSize()? > 0 {
                let (mut samples, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.heard
                    .GetBuffer(&mut samples, &mut count, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                if silent || samples.is_null() {
                    heard.resize(heard.len() + count as usize, 0.0);
                } else {
                    let samples = samples.cast::<f32>();
                    heard.extend_from_slice(std::slice::from_raw_parts(samples, count as usize));
                }
                self.heard.ReleaseBuffer(count)?;
            }
        }
        Ok(())
    }
}

/// Why a microphone did not open: the person's settings for privacy do not let the app hear it,
/// or there is none that works.
fn why(error: &Error) -> Unrecorded {
    if error.code() == E_ACCESSDENIED {
        Unrecorded::Blocked
    } else {
        eprintln!("microphone\t{error}");
        Unrecorded::Missing
    }
}

impl Listens for Microphone {
    fn open(rate: u32) -> std::result::Result<Self, Unrecorded> {
        Self::at(&default_of(DEVINTERFACE_AUDIO_CAPTURE), rate, 0).map_err(|error| why(&error))
    }

    fn read(&mut self, heard: &mut Vec<f32>) -> std::result::Result<(), Lost> {
        self.stream.ready.wait();
        self.take(heard).map_err(|_| Lost)
    }
}

/// This thread among those Windows runs in time for sound, as long as this is held.
struct InTime(Option<HANDLE>);

impl InTime {
    fn new() -> Self {
        // SAFETY: a task Windows knows by this name, and storage for its number.
        Self(unsafe { AvSetMmThreadCharacteristicsW(w!("Audio"), &mut 0) }.ok())
    }
}

impl Drop for InTime {
    fn drop(&mut self) {
        if let Some(task) = self.0 {
            // SAFETY: what Windows gave this thread, given back once.
            let _ = unsafe { AvRevertMmThreadCharacteristics(task) };
        }
    }
}

/// The default output. What is made with COM is let go of before COM is.
pub struct Speaker {
    room: IAudioRenderClient,
    stream: Stream,
    /// How many frames Windows holds at most.
    frames: u32,
    channels: u32,
    _in_time: InTime,
    _com: Com,
}

impl Speaker {
    fn at(path: &HSTRING, rate: u32, channels: u32) -> Result<Self> {
        let com = Com::new();
        let stream = Stream::new(path, rate, channels, PLAYED_HELD, 0)?;
        // SAFETY: a stream set up to be played has both.
        let (room, frames) =
            unsafe { (stream.client.GetService()?, stream.client.GetBufferSize()?) };
        stream.start()?;
        Ok(Self {
            room,
            stream,
            frames,
            channels,
            _in_time: InTime::new(),
            _com: com,
        })
    }

    /// Has `fill` give what Windows has room for.
    fn give(&self, fill: Fill) -> Result<()> {
        // SAFETY: the buffer has room for the frames asked for, each of `channels` samples, all
        // of them made silence first, and it is given back filled.
        unsafe {
            let room = self.frames - self.stream.client.GetCurrentPadding()?;
            if room == 0 {
                return Ok(());
            }
            let samples = self.room.GetBuffer(room)?.cast::<f32>();
            let count = (room * self.channels) as usize;
            samples.write_bytes(0, count);
            fill(std::slice::from_raw_parts_mut(samples, count));
            self.room.ReleaseBuffer(room, 0)
        }
    }
}

impl Plays for Speaker {
    fn open(rate: u32, channels: u32) -> Option<Self> {
        Self::at(&default_of(DEVINTERFACE_AUDIO_RENDER), rate, channels)
            .inspect_err(|error| eprintln!("sound output\t{error}"))
            .ok()
    }

    fn write(&mut self, fill: Fill) -> std::result::Result<(), Lost> {
        self.stream.ready.wait();
        self.give(fill).map_err(|_| Lost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Media::Audio::AUDCLNT_STREAMFLAGS_LOOPBACK;

    /// The end of an output's path that names it, for the check below: a computer's outputs are
    /// listed by `Get-PnpDevice -Class AudioEndpoint` as `SWD\MMDEVAPI\<this>`.
    const OUTPUT: &str = "NR_CHECK_OUTPUT";

    /// A tone played on an output is heard back from it, at the rate and on the one channel the
    /// scribe hears. It is run by hand, where there is an output nobody listens to:
    /// `NR_CHECK_OUTPUT='{…}.{…}' cargo test -p kit --lib windows::sound -- --ignored`. The
    /// person's microphone is never opened.
    #[test]
    #[ignore = "needs an output nobody listens to"]
    fn what_plays_on_an_output_is_heard_from_it() {
        let Ok(name) = std::env::var(OUTPUT) else {
            eprintln!("no {OUTPUT}: nothing checked");
            return;
        };
        let kind = default_of(DEVINTERFACE_AUDIO_RENDER);
        let path = HSTRING::from(format!("\\\\?\\SWD#MMDEVAPI#{name}#{kind}"));
        let mut speaker = Speaker::at(&path, 48_000, 2).expect("an output");
        let mut microphone =
            Microphone::at(&path, 16_000, AUDCLNT_STREAMFLAGS_LOOPBACK).expect("the same, heard");
        let (mut at, mut heard) = (0_u32, Vec::new());
        while heard.len() < 16_000 {
            let written = speaker.write(&mut |samples| {
                for frame in samples.chunks_mut(2) {
                    let turn = f64::from(at) * 440.0 / 48_000.0;
                    frame.fill((turn * std::f64::consts::TAU).sin() as f32 * 0.25);
                    at += 1;
                }
            });
            assert_eq!(written, Ok(()));
            assert_eq!(microphone.read(&mut heard), Ok(()));
        }
        // The second half, past how it began.
        let tone = &heard[8_000..16_000];
        let peak = tone.iter().fold(0.0_f32, |peak, one| peak.max(one.abs()));
        let rises = tone.windows(2).filter(|two| two[0] <= 0.0 && two[1] > 0.0);
        let rises = rises.count();
        eprintln!("heard {rises} waves in half a second, the loudest {peak}");
        assert!((0.2..=0.3).contains(&peak), "{peak}");
        assert!((218..=222).contains(&rises), "{rises}");
    }

    #[test]
    fn a_device_that_is_not_there_does_not_open() {
        let nowhere = HSTRING::from("\\\\?\\SWD#MMDEVAPI#{0.0.1.00000000}.{none}#{none}");
        let error = Microphone::at(&nowhere, 16_000, 0).err().expect("none");
        assert_eq!(why(&error), Unrecorded::Missing);
        assert_eq!(
            why(&Error::from_hresult(E_ACCESSDENIED)),
            Unrecorded::Blocked
        );
    }
}
