//! The microphone of a message box (ADR-0022): a conversation's (`terminal::conversation`) and
//! the start box's (`begin`). The core says what each press does and what shows (`Dictating`);
//! this records, with the kit's microphone, and draws. A box dictates as a number: its
//! terminal's, or `begin::NUMBER`.

use gpui::{App, Bounds, Context, Keystroke, MouseDownEvent, Pixels, Window, point, px, size};
use kit::controls::input::{Field, Placeholder};
use kit::microphone::{self, Leave, Recording};
use kit::nr::NrRect;
use kit::theme::{CONTROL_RADIUS, Token, color};
use northroom_core::dictation::ffi::{
    dictation_cancelled, dictation_given, dictation_placed, dictation_pressed,
    dictation_pressed_again, dictation_refused, dictation_released,
};
use northroom_core::dictation::{BARS, Heard, Hears, Unrecorded};
use northroom_core::glyph::Glyph;
use northroom_core::sessions::conversation::ffi::Dictating;

/// `rect`, which the core gives from the top left corner of the view at `frame`, in the window.
pub fn placed(rect: &NrRect, frame: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds {
        origin: frame.origin + point(px(rect.x as f32), px(rect.y as f32)),
        size: size(px(rect.width as f32), px(rect.height as f32)),
    }
}

/// Whether `keystroke` is the microphone's key: ⌥Space on a Mac, Control-Shift-Space elsewhere
/// (the core's `dictation::KEY` names it for the person).
pub fn is_key(keystroke: &Keystroke) -> bool {
    let held = keystroke.modifiers;
    let chord = if cfg!(target_os = "macos") {
        held.alt && !held.platform && !held.shift
    } else {
        held.platform && held.shift && !held.alt
    };
    keystroke.key == "space" && chord && !held.control
}

/// The pointer pressed the microphone of box `number`.
pub fn press(number: u64, press: &MouseDownEvent) {
    match press.click_count {
        0 | 1 => dictation_pressed(number),
        _ => dictation_pressed_again(number),
    }
}

/// Puts the `words` heard in `field` at the caret.
pub fn put_in(field: &mut Field, words: &str, window: &mut Window, cx: &mut Context<Field>) {
    if words.is_empty() {
        return;
    }
    let caret = field.editing.selected.start;
    let before = field.editing.content[..caret].chars().next_back();
    field.insert(&dictation_placed(before, words), window, cx);
}

/// Has `field` say it `asks` for something while it is empty.
pub fn ask(field: &mut Field, asks: &str, cx: &mut Context<Field>) {
    if !matches!(&field.placeholder, Placeholder::Words(was) if was == asks) {
        field.placeholder = Placeholder::Words(asks.to_owned());
        cx.notify();
    }
}

#[derive(Default)]
pub struct Microphone {
    /// The microphone while it records what is said for this box.
    recording: Option<Recording>,
    /// What the core last gave, none where the app does not dictate.
    pub shows: Option<Dictating>,
    /// The microphone's key is down, so letting it go is the microphone's too.
    key_down: bool,
    /// The last press found the person has not let the app use the microphone: the next one
    /// that finds the same opens the system's settings for it.
    refused: bool,
}

impl Microphone {
    /// Asks the core, by `asked`, what the microphone of box `number` shows while the person is
    /// as loud as they are now, and starts or stops the microphone as it says. Gives what was
    /// heard and is to be put in the box. `None` where the app does not dictate.
    pub fn listen(
        &mut self,
        number: u64,
        asked: impl Fn(Option<[f32; BARS]>) -> Option<Dictating>,
        cx: &mut App,
    ) -> Option<Option<Heard>> {
        let mut shows = asked(self.loud())?;
        // What the core says changes with what the microphone answers: it is asked again.
        if self.follow(number, shows.hears, cx) {
            shows = asked(self.loud())?;
        }
        let heard = shows.heard.take();
        self.shows = Some(shows);
        Some(heard)
    }

    fn loud(&self) -> Option<[f32; BARS]> {
        self.recording.as_ref().and_then(Recording::loud)
    }

    /// Does with the microphone what the core says for box `number`: records, gives what it
    /// recorded, or drops it. True when the core was told something.
    fn follow(&mut self, number: u64, hears: Hears, cx: &mut App) -> bool {
        if hears != Hears::Nothing && self.gives_up(number, cx) {
            return true;
        }
        match (hears, self.recording.is_some()) {
            (Hears::Now, false) => self.record(number, cx),
            (Hears::Done, _) => {
                self.refused = false;
                let said = self.recording.take().map(Recording::finish);
                dictation_given(number, said.as_deref().unwrap_or(&[]));
                true
            }
            (Hears::Nothing, true) => {
                self.recording = None;
                false
            }
            _ => false,
        }
    }

    /// Starts the microphone for box `number`, or tells the core why it can't. True when the
    /// core was told.
    fn record(&mut self, number: u64, cx: &mut App) -> bool {
        match microphone::leave() {
            Leave::Given => {
                self.recording = Some(Recording::start(number));
                self.gives_up(number, cx)
            }
            // The system asks, over the app; the person presses again once they have said.
            Leave::Unasked => {
                microphone::ask(kit::wake::wake);
                dictation_cancelled(number)
            }
            Leave::Refused => {
                self.refuse(number, Unrecorded::Blocked, cx);
                true
            }
        }
    }

    /// Lets go of a microphone that did not open, and tells the core why. False for one that is
    /// open, or that may still open.
    fn gives_up(&mut self, number: u64, cx: &mut App) -> bool {
        let Some(why) = self.recording.as_ref().and_then(Recording::refused) else {
            return false;
        };
        self.recording = None;
        self.refuse(number, why, cx);
        true
    }

    fn refuse(&mut self, number: u64, why: Unrecorded, cx: &mut App) {
        let blocked = why == Unrecorded::Blocked;
        if std::mem::replace(&mut self.refused, blocked) && blocked {
            kit::platform::open_address(microphone::SETTINGS, cx);
        }
        dictation_refused(number, why);
    }

    /// Draws the microphone, or the bars in its place, and the line that says how much of the
    /// speech model has come, for the view at `frame`; `lit` while the pointer is over it.
    /// Draws again each frame while the bars move.
    pub fn paint(&self, frame: Bounds<Pixels>, lit: bool, window: &mut Window, cx: &mut App) {
        let Some(shows) = &self.shows else {
            return;
        };
        if let Some((glyph, at)) = &shows.glyph {
            let square = lit.then(|| placed(&shows.square, frame));
            paint_quiet(*glyph, placed(at, frame), square, window, cx);
        }
        let ink = if shows.faint {
            Token::MutedForeground
        } else {
            Token::Foreground
        };
        for bar in shows.bars.iter().flatten() {
            kit::draw::rounded(window, placed(bar, frame), color(ink), 1.0);
        }
        if let Some(line) = &shows.line {
            kit::draw::rounded(window, placed(line, frame), color(Token::Foreground), 1.0);
        }
        if shows.hears == Hears::Now {
            window.request_animation_frame();
        }
    }

    /// The microphone's key went down in box `number`. Held, the system repeats it, which is
    /// no new press.
    pub fn key(&mut self, number: u64) {
        if !std::mem::replace(&mut self.key_down, true) {
            dictation_pressed(number);
        }
    }

    /// A key came up: when it is the microphone's, its press is let go. True when it was.
    pub fn key_up(&mut self, number: u64) -> bool {
        let was_down = std::mem::take(&mut self.key_down);
        if was_down {
            dictation_released(number);
        }
        was_down
    }

    /// Box `number` goes: what was being said for it is dropped.
    pub fn put_away(&mut self, number: u64) {
        dictation_cancelled(number);
        self.recording = None;
        self.key_down = false;
    }
}

/// Draws `glyph` at `at` as a button that is quiet until it is lit: brighter then, on a
/// ground that fills `lit`, its square.
pub fn paint_quiet(
    glyph: Glyph,
    at: Bounds<Pixels>,
    lit: Option<Bounds<Pixels>>,
    window: &mut Window,
    cx: &mut App,
) {
    let ink = match lit {
        Some(square) => {
            let ground = kit::theme::mixed(Token::Foreground, 0.08);
            kit::draw::rounded(window, square, ground, CONTROL_RADIUS);
            Token::Foreground
        }
        None => Token::MutedForeground,
    };
    kit::icons::draw(window, cx, glyph, at, color(ink));
}
