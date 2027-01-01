//! Maps GPUI keystrokes to the core's `NrKeyPress`: the key, what it types and the modifiers
//! held.
//!
//! The app is written in a Mac's keys: `platform` is ⌘, and `cmd-c` copies. On Windows and Linux
//! Control does what ⌘ does on a Mac, so the two change places as input comes into the window
//! (`taken_in`), and every view, binding and menu hears the same on each system. What has to
//! hear the keyboard itself, a terminal's program and a live page, puts them back (`as_is`).
//! The keys that move by words and to a line's ends differ by more than that (`ELSEWHERE`).

use gpui::{Action, KeyBinding, Keystroke, Modifiers, PlatformInput};
use northroom_core::ffi::{
    NR_HELD_COMMAND, NR_HELD_CONTROL, NR_HELD_OPTION, NR_HELD_SHIFT, NrKey, NrKeyPress,
};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

const MAC: bool = cfg!(target_os = "macos");

/// Control and ⌘, or the Windows key, in each other's place off a Mac.
fn turned(held: Modifiers) -> Modifiers {
    if MAC {
        return held;
    }
    Modifiers {
        platform: held.control,
        control: held.platform,
        ..held
    }
}

/// The keys the app says are `held`, as they are on the keyboard.
pub fn as_is(held: &Modifiers) -> Modifiers {
    turned(*held)
}

thread_local! {
    static REPEATS: Cell<bool> = const { Cell::new(false) };
    /// The key let go last, and when.
    static LET_GO: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
}

/// No finger lets a key go and presses it again in this time. X11 says so of one held down.
const AT_ONCE: Duration = Duration::from_millis(20);

/// Whether the key heard last is one held down that comes again, and not one pressed anew. GPUI
/// says so only to the focused view (`KeyDownEvent::is_held`).
pub fn repeats() -> bool {
    REPEATS.get()
}

/// Says whether the next key heard `repeats`, where no system does: in a check's script.
pub fn set_repeats(repeats: bool) {
    REPEATS.set(repeats);
}

/// Takes note of a key that goes down or is let go at `now` (`repeats`).
fn note(input: &PlatformInput, now: Instant) {
    match input {
        PlatformInput::KeyDown(event) => {
            let again = LET_GO.take().is_some_and(|(key, at)| {
                key == event.keystroke.key && now.saturating_duration_since(at) < AT_ONCE
            });
            set_repeats(event.is_held || again);
        }
        PlatformInput::KeyUp(event) => LET_GO.set(Some((event.keystroke.key.clone(), now))),
        _ => {}
    }
}

/// `input` from the system, in a Mac's keys.
pub(crate) fn taken_in(mut input: PlatformInput) -> PlatformInput {
    note(&input, Instant::now());
    let held = match &mut input {
        PlatformInput::KeyDown(event) => {
            let held = &mut event.keystroke.modifiers;
            // AltGr is Control with Alt on Windows, and what it types is typed, not a shortcut.
            if event.prefer_character_input && held.control && held.alt {
                (held.control, held.alt) = (false, false);
            }
            held
        }
        PlatformInput::KeyUp(event) => &mut event.keystroke.modifiers,
        PlatformInput::ModifiersChanged(event) => &mut event.modifiers,
        PlatformInput::MouseDown(event) => &mut event.modifiers,
        PlatformInput::MouseUp(event) => &mut event.modifiers,
        PlatformInput::MousePressure(event) => &mut event.modifiers,
        PlatformInput::MouseMove(event) => &mut event.modifiers,
        PlatformInput::MouseExited(event) => &mut event.modifiers,
        PlatformInput::Scroll(event) => &mut event.modifiers,
        PlatformInput::Pinch(event) => &mut event.modifiers,
        PlatformInput::FileDrop(_)
        | PlatformInput::Touch(_)
        | PlatformInput::LongPress(_)
        | PlatformInput::TouchDrag(_)
        | PlatformInput::BackGesture(_) => return input,
    };
    *held = turned(*held);
    input
}

/// The keys that move and delete in text on a Mac, and those that do the same on Windows and
/// Linux, where `cmd` is Control as everywhere here. Of two for one, a press is the first.
const ELSEWHERE: [(&str, &str); 14] = [
    ("alt-left", "cmd-left"),
    ("alt-right", "cmd-right"),
    ("alt-shift-left", "cmd-shift-left"),
    ("alt-shift-right", "cmd-shift-right"),
    ("alt-backspace", "cmd-backspace"),
    ("alt-delete", "cmd-delete"),
    ("cmd-left", "home"),
    ("cmd-right", "end"),
    ("cmd-shift-left", "shift-home"),
    ("cmd-shift-right", "shift-end"),
    ("cmd-up", "cmd-home"),
    ("cmd-down", "cmd-end"),
    ("home", "cmd-home"),
    ("end", "cmd-end"),
];

/// Binds a text field's `keys`, a Mac's, to `action`, or the keys that do the same here.
pub fn bind<A: Action>(keys: &'static str, action: A, context: Option<&str>) -> KeyBinding {
    KeyBinding::new(here(MAC, keys), action, context)
}

fn here(mac: bool, keys: &'static str) -> &'static str {
    ELSEWHERE
        .iter()
        .find(|(on_a_mac, _)| !mac && *on_a_mac == keys)
        .map_or(keys, |(_, elsewhere)| elsewhere)
}

/// `keystroke` as a Mac's text field would be given it, for a view that edits text and reads its
/// keys itself.
pub fn editing(keystroke: &Keystroke) -> Keystroke {
    edits(MAC, keystroke)
}

fn edits(mac: bool, keystroke: &Keystroke) -> Keystroke {
    let read = |keys| Keystroke::parse(keys).expect("the table's keys are keystrokes");
    ELSEWHERE
        .iter()
        .filter(|_| !mac)
        .find(|(_, elsewhere)| {
            let elsewhere = read(elsewhere);
            (elsewhere.key, elsewhere.modifiers) == (keystroke.key.clone(), keystroke.modifiers)
        })
        .map_or_else(|| keystroke.clone(), |(on_a_mac, _)| read(on_a_mac))
}

/// The keys held, as the core numbers them (`NR_HELD_*`).
pub fn held(modifiers: &Modifiers) -> u32 {
    let mut held = 0;
    for (down, bit) in [
        (modifiers.platform, NR_HELD_COMMAND),
        (modifiers.control, NR_HELD_CONTROL),
        (modifiers.alt, NR_HELD_OPTION),
        (modifiers.shift, NR_HELD_SHIFT),
    ] {
        if down {
            held |= bit;
        }
    }
    held
}

/// GPUI's names for keys that type no character, with the core's key for each. Used in both
/// directions. Function keys `f1` to `f12` are handled by `NrKey::FUNCTIONS`.
const NAMED: [(&str, NrKey); 15] = [
    ("enter", NrKey::Return),
    ("tab", NrKey::Tab),
    ("space", NrKey::Space),
    ("escape", NrKey::Escape),
    ("backspace", NrKey::Backspace),
    ("delete", NrKey::Delete),
    ("up", NrKey::Up),
    ("down", NrKey::Down),
    ("left", NrKey::Left),
    ("right", NrKey::Right),
    ("home", NrKey::Home),
    ("end", NrKey::End),
    ("pageup", NrKey::PageUp),
    ("pagedown", NrKey::PageDown),
    ("insert", NrKey::Insert),
];

/// The core's key for a GPUI key name that types no character.
fn named(key: &str) -> NrKey {
    if let Some((_, named)) = NAMED.iter().find(|(name, _)| *name == key) {
        return *named;
    }
    key.strip_prefix('f')
        .and_then(|number| number.parse::<usize>().ok())
        .and_then(|number| NrKey::FUNCTIONS.get(number.wrapping_sub(1)).copied())
        .unwrap_or(NrKey::Other)
}

/// The core's key as GPUI names it; `None` for `Other`, which is named by what it types.
pub fn gpui_name(key: NrKey) -> Option<String> {
    if let Some((name, _)) = NAMED.iter().find(|(_, named)| *named == key) {
        return Some((*name).to_owned());
    }
    key.function().map(|number| format!("f{number}"))
}

/// The press for `keystroke`: what it types unless ⌘ or Control is held, and the letter or digit
/// it is on the US layout.
pub fn press(keystroke: &Keystroke) -> NrKeyPress {
    let key = named(&keystroke.key);
    let held = held(&keystroke.modifiers);
    let single = |text: &str| {
        let mut characters = text.chars();
        match (characters.next(), characters.next()) {
            (Some(one), None) => Some(one),
            _ => None,
        }
    };
    let typed = (key == NrKey::Other && held & (NR_HELD_COMMAND | NR_HELD_CONTROL) == 0)
        .then(|| keystroke.key_char.as_deref().and_then(single))
        .flatten();
    let letter = (key == NrKey::Other)
        .then(|| single(&keystroke.key))
        .flatten()
        .filter(char::is_ascii_alphanumeric);
    NrKeyPress {
        key,
        character: typed.map_or(0, u32::from),
        letter: letter.map_or(0, |letter| u32::from(letter.to_ascii_lowercase())),
        held,
    }
}

/// The characters a press types, in the form the core's fields take.
pub fn characters(keystroke: &Keystroke) -> String {
    keystroke.key_char.clone().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyDownEvent, KeyUpEvent, MouseDownEvent};

    fn key(mut keystroke: Keystroke, types: bool) -> Keystroke {
        keystroke.key_char = types.then(|| "@".to_owned());
        let input = taken_in(PlatformInput::KeyDown(KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: types,
        }));
        match input {
            PlatformInput::KeyDown(event) => event.keystroke,
            _ => unreachable!("a key stays a key"),
        }
    }

    /// The key this system's shortcuts are held with.
    fn shortcut(keys: &str) -> Keystroke {
        let mut keystroke = Keystroke::parse(match keys {
            "c" => "c",
            _ => "q",
        })
        .expect("a letter is a keystroke");
        keystroke.modifiers.platform = MAC;
        keystroke.modifiers.control = !MAC;
        keystroke
    }

    #[test]
    fn a_shortcut_is_held_with_control_off_a_mac_and_a_program_still_hears_control() {
        let copied = key(shortcut("c"), false);
        assert_eq!(copied, Keystroke::parse("cmd-c").expect("a keystroke"));
        assert_eq!(press(&copied).held, NR_HELD_COMMAND);
        // A terminal's program is told the key that was pressed.
        assert_eq!(as_is(&copied.modifiers), shortcut("c").modifiers);
        // A press with it adds to a selection, as with ⌘ on a Mac, and opens no menu.
        let pressed = taken_in(PlatformInput::MouseDown(MouseDownEvent {
            modifiers: shortcut("c").modifiers,
            ..MouseDownEvent::default()
        }));
        let PlatformInput::MouseDown(pressed) = pressed else {
            unreachable!("a press stays a press");
        };
        assert!(pressed.modifiers.platform && !pressed.modifiers.control);
    }

    #[test]
    fn a_key_held_down_repeats_and_one_pressed_again_does_not() {
        let start = Instant::now();
        let keystroke = |key: &'static str| Keystroke::parse(key).expect("a keystroke");
        let down = |key: &'static str, is_held, after: u64| {
            let event = KeyDownEvent {
                keystroke: keystroke(key),
                is_held,
                prefer_character_input: false,
            };
            let at = start + Duration::from_millis(after);
            note(&PlatformInput::KeyDown(event), at);
            repeats()
        };
        let up = |key: &'static str, after: u64| {
            let event = KeyUpEvent {
                keystroke: keystroke(key),
            };
            let at = start + Duration::from_millis(after);
            note(&PlatformInput::KeyUp(event), at);
        };
        assert!(!down("k", false, 0));
        assert!(down("k", true, 400), "the system says so");
        // X11 lets it go and presses it again instead.
        up("k", 430);
        assert!(down("k", false, 430));
        up("k", 460);
        assert!(!down("j", false, 461), "another key");
        up("j", 500);
        assert!(!down("j", false, 590), "pressed again by a quick finger");
    }

    #[test]
    fn what_alt_gr_types_is_typed_and_no_shortcut() {
        let mut at = Keystroke::parse("q").expect("a keystroke");
        at.modifiers.control = true;
        at.modifiers.alt = true;
        let typed = press(&key(at.clone(), true));
        assert_eq!((typed.character, typed.held), (u32::from('@'), 0));
        // With Control and Alt and nothing typed it is one.
        assert!(press(&key(at, false)).held != 0);
    }

    #[test]
    fn words_and_a_line_s_ends_have_the_keys_text_has_on_each_system() {
        for (keys, elsewhere) in [
            ("alt-left", "cmd-left"),
            ("cmd-left", "home"),
            ("cmd-shift-right", "shift-end"),
            ("cmd-down", "cmd-end"),
            ("alt-backspace", "cmd-backspace"),
            ("cmd-c", "cmd-c"),
            ("left", "left"),
        ] {
            assert_eq!(here(true, keys), keys);
            assert_eq!(here(false, keys), elsewhere);
            let pressed = Keystroke::parse(elsewhere).expect("a keystroke");
            assert_eq!(edits(true, &pressed), pressed);
            assert_eq!(
                edits(false, &pressed),
                Keystroke::parse(keys).expect("a keystroke")
            );
        }
    }

    fn stroke(key: &str, typed: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.to_owned(),
            key_char: typed.map(str::to_owned),
        }
    }

    #[test]
    fn named_keys_typed_characters_and_held_keys_reach_the_core_as_it_numbers_them() {
        let escape = press(&stroke("escape", None, Modifiers::default()));
        assert_eq!(escape, NrKeyPress::named(NrKey::Escape));
        let shift_tab = press(&stroke("tab", None, Modifiers::shift()));
        assert_eq!(shift_tab.key, NrKey::Tab);
        assert!(shift_tab.shift());
        assert_eq!(
            press(&stroke("f2", None, Modifiers::default())).key,
            NrKey::F2
        );
        // Each named key goes back to the name it came from.
        for key in [NrKey::Escape, NrKey::PageDown, NrKey::F12] {
            let name = gpui_name(key).expect("a named key");
            assert_eq!(press(&stroke(&name, None, Modifiers::default())).key, key);
        }
        assert_eq!(gpui_name(NrKey::Other), None);
        let typed = press(&stroke("a", Some("A"), Modifiers::shift()));
        assert_eq!(
            (typed.key, typed.character, typed.letter),
            (NrKey::Other, u32::from('A'), u32::from('a'))
        );
        // ⌘ changes what a key types, so it types nothing.
        let command = press(&stroke("a", Some("a"), Modifiers::command()));
        assert_eq!((command.character, command.held), (0, NR_HELD_COMMAND));
    }
}
