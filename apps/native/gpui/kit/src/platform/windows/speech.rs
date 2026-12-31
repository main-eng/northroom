//! The app's voice on Windows (SAPI), as `mac::speech` is on a Mac: the voice the person chose
//! for the system (Settings ▸ Time & language ▸ Speech), one thing read aloud at a time.
//!
//! A voice is made for each thing read, so it is the one chosen by then, on the output that is
//! the default by then. All of it is the main thread's, where GPUI has COM and passes on the
//! message by which a voice says it is done.
//!
//! A check hears nothing: with `NR_VOICE_MUTE` set the voice speaks at no volume.

use std::cell::RefCell;
use std::sync::OnceLock;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Media::Speech::{
    ISpObjectToken, ISpObjectTokenCategory, ISpVoice, SPEI_END_INPUT_STREAM, SPEVENT, SPF_ASYNC,
    SPF_IS_NOT_XML, SPRS_DONE, SPVOICESTATUS, SpObjectToken, SpObjectTokenCategory, SpVoice,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::core::{HSTRING, PCWSTR, PWSTR, Result, w};

/// The name of the setting a check gives so that nothing is heard.
const MUTE: &str = "NR_VOICE_MUTE";

/// Where Windows keeps the voices its Settings offer, and which of them was chosen. SAPI by
/// itself looks at the voices of the old Control Panel, which nobody chooses any more.
const VOICES: PCWSTR = w!("HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech_OneCore\\Voices");

/// A voice's interest in one kind of event, with the two marks SAPI looks for (`SPFEI`).
const fn interest(event: i32) -> u64 {
    1 << event | 1 << 30 | 1 << 33
}

/// The voice the person chose in Windows' settings.
fn chosen() -> Result<ISpObjectToken> {
    // SAFETY: ids of SAPI's own objects and constant names; the chosen voice's name is Windows'
    // to give and is let go of once it was read.
    unsafe {
        let voices: ISpObjectTokenCategory =
            CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)?;
        voices.SetId(VOICES, false)?;
        let name: PWSTR = voices.GetDefaultTokenId()?;
        let voice: Result<ISpObjectToken> = CoCreateInstance(&SpObjectToken, None, CLSCTX_ALL);
        let set = voice.and_then(|voice| {
            voice.SetId(PCWSTR::null(), PCWSTR(name.0), false)?;
            Ok(voice)
        });
        CoTaskMemFree(Some(name.0.cast()));
        set
    }
}

/// A voice reading something aloud. Dropped, it stops.
struct Voice(ISpVoice);

impl Voice {
    /// The chosen voice, or the one SAPI has by itself where none was chosen.
    fn new() -> Result<Self> {
        // SAFETY: SAPI's own voice.
        let voice: ISpVoice = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL)? };
        if let Ok(chosen) = chosen() {
            // SAFETY: a voice of Windows'. One that can't be used leaves SAPI's own.
            let _ = unsafe { voice.SetVoice(&chosen) };
        }
        Ok(Self(voice))
    }

    fn read(words: &str) -> Result<Self> {
        let voice = Self::new()?;
        let ends = interest(SPEI_END_INPUT_STREAM.0);
        let flags = (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32;
        // SAFETY: the words are SAPI's own copy once it is asked. It takes the address of a
        // function, which the metadata calls a pointer to one, and calls it on this thread.
        unsafe {
            if std::env::var_os(MUTE).is_some() {
                voice.0.SetVolume(0)?;
            }
            voice.0.SetInterest(ends, ends)?;
            let ended = ended as unsafe extern "system" fn(WPARAM, LPARAM);
            voice
                .0
                .SetNotifyCallbackFunction(ended as *mut _, WPARAM(0), LPARAM(0))?;
            voice.0.Speak(&HSTRING::from(words), flags, None)?;
        }
        Ok(voice)
    }

    /// Whether it has something left to say. One that was just asked has not begun, and is not
    /// done either.
    fn speaks(&self) -> bool {
        let mut status = SPVOICESTATUS::default();
        let mut bookmark = PWSTR::null();
        // SAFETY: storage for both; the bookmark is let go of below.
        let told = unsafe { self.0.GetStatus(&mut status, &mut bookmark) };
        // SAFETY: SAPI's to give, or null.
        unsafe { CoTaskMemFree(Some(bookmark.0.cast())) };
        told.is_ok() && status.dwRunningState & SPRS_DONE.0 as u32 == 0
    }
}

/// The voice said all it was given: the window draws again, so what showed that the voice speaks
/// shows that it is done.
unsafe extern "system" fn ended(_: WPARAM, _: LPARAM) {
    VOICE.with_borrow(|voice| {
        if let Some(voice) = voice {
            let mut event = SPEVENT::default();
            // SAFETY: room for one event. It is taken so that the next one is told of.
            let _ = unsafe { voice.0.GetEvents(1, &mut event, std::ptr::null_mut()) };
        }
    });
    crate::wake::wake();
}

thread_local! {
    static VOICE: RefCell<Option<Voice>> = const { RefCell::new(None) };
}

/// Reads `words` aloud, interrupting any current speech.
pub fn start_speaking(words: &str) {
    stop_speaking();
    match Voice::read(words) {
        Ok(voice) => VOICE.set(Some(voice)),
        Err(error) => eprintln!("speech\t{error}"),
    }
}

pub fn stop_speaking() {
    drop(VOICE.take());
}

/// Whether Windows has a voice for the app. An edition with no media features has none.
pub fn has_voice() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    // SAFETY: asks the voice made here which voice it speaks with.
    *HAS.get_or_init(|| Voice::new().is_ok_and(|voice| unsafe { voice.0.GetVoice() }.is_ok()))
}

/// Whether the voice is reading something aloud. The window is asked to draw again when it
/// stops (`wake`).
pub fn speaks() -> bool {
    VOICE.with_borrow(|voice| voice.as_ref().is_some_and(Voice::speaks))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

    /// Passes on this thread's messages, as the app does, until `done`.
    fn until(done: impl Fn() -> bool) -> Duration {
        let began = Instant::now();
        while !done() && began.elapsed() < Duration::from_secs(20) {
            let mut message = MSG::default();
            // SAFETY: storage for one of this thread's messages.
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                // SAFETY: the message just taken.
                unsafe { DispatchMessageW(&message) };
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        began.elapsed()
    }

    /// The person's chosen voice reads a sentence at no volume, says when it is done, and stops
    /// when it is told to. Run by hand with `NR_VOICE_MUTE=1`, on a computer with an output.
    #[test]
    #[ignore = "needs a voice and an output"]
    fn the_chosen_voice_reads_to_its_end_and_stops_when_told() {
        assert!(std::env::var_os(MUTE).is_some(), "{MUTE} is not set");
        // SAFETY: this test's own thread, for as long as it runs.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .expect("COM");
        static WOKEN: OnceLock<Instant> = OnceLock::new();
        crate::wake::install(|| {
            let _ = WOKEN.set(Instant::now());
        });
        assert!(has_voice() && !speaks());
        start_speaking("Version 1 point 27 is ready, and <every> test passes.");
        assert!(speaks(), "one just asked is not done");
        let took = until(|| WOKEN.get().is_some());
        assert!(!speaks(), "it said it was done");
        assert!((1..15).contains(&took.as_secs()), "{took:?}");
        start_speaking("This sentence is far too long to be read before it is told to stop.");
        until(speaks);
        stop_speaking();
        assert!(!speaks());
    }
}
