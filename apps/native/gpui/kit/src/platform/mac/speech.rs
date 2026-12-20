//! The app's voice: Start Speaking and Stop Speaking (Edit ▸ Speech), as in AppKit text views,
//! and an answer read aloud in a conversation. It is the voice the person chose for the
//! system (System Settings ▸ Accessibility ▸ Read & Speak), and it speaks one thing at a time.
//!
//! A check hears nothing: with `NR_VOICE_MUTE` set the voice speaks at no volume, at its own
//! pace, and asks the system nothing else.

use super::appkit::{Id, ns_string};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{MainThreadMarker, MainThreadOnly, class, define_class, msg_send};

/// The name of the setting a check gives so that nothing is heard.
const MUTE: &str = "NR_VOICE_MUTE";

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "NRVoiceEnded"]
    struct Ended;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for Ended {}

    impl Ended {
        /// The voice said all it was given, or was stopped (`NSSpeechSynthesizerDelegate`): the
        /// window draws again, so what showed that the voice speaks shows that it is done.
        #[unsafe(method(speechSynthesizer:didFinishSpeaking:))]
        fn ended(&self, _voice: *mut AnyObject, _said_all: bool) {
            crate::wake::wake();
        }
    }
);

/// The app's single `NSSpeechSynthesizer`, using the person's chosen voice, and what it tells
/// when it is done.
struct Voice {
    voice: Id,
    _ended: Retained<Ended>,
}

impl Voice {
    fn new() -> Self {
        let main_thread = MainThreadMarker::new().expect("the voice is made on the main thread");
        let ended = Ended::alloc(main_thread).set_ivars(());
        // SAFETY: NSObject's designated initialiser.
        let ended: Retained<Ended> = unsafe { msg_send![super(ended), init] };
        // SAFETY: made once on the main thread and kept for the life of the app, as is what
        // it tells, which it does not keep itself.
        let voice = unsafe {
            let voice: Id = msg_send![class!(NSSpeechSynthesizer), alloc];
            let voice: Id = msg_send![voice, initWithVoice: std::ptr::null_mut::<AnyObject>()];
            let _: () = msg_send![voice, setDelegate: &*ended];
            if std::env::var_os(MUTE).is_some() {
                let _: () = msg_send![voice, setVolume: 0.0f32];
            }
            voice
        };
        Self {
            voice,
            _ended: ended,
        }
    }
}

thread_local! {
    static VOICE: Voice = Voice::new();
}

/// Reads `words` aloud, interrupting any current speech.
pub fn start_speaking(words: &str) {
    VOICE.with(|voice| {
        // SAFETY: the app's voice, on the main thread.
        unsafe {
            let _: bool = msg_send![voice.voice, startSpeakingString: ns_string(words)];
        }
    });
}

pub fn stop_speaking() {
    VOICE.with(|voice| {
        // SAFETY: the app's voice, on the main thread.
        unsafe {
            let _: () = msg_send![voice.voice, stopSpeaking];
        }
    });
}

/// The system has a voice for the app here.
pub fn has_voice() -> bool {
    true
}

/// Whether the voice is reading something aloud. The window is asked to draw again when it
/// stops (`wake`).
pub fn speaks() -> bool {
    // SAFETY: the app's voice, on the main thread.
    VOICE.with(|voice| unsafe { msg_send![voice.voice, isSpeaking] })
}
