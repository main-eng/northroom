//! What a person does over a page in WebView2, as calls of the browser's own protocol (Chrome
//! DevTools' `Input`), which gives the page its events and touches no window. Posted to the
//! browser's window instead, a press made that window take the pointer and the keys, which it can
//! since it shares its input with the app's window that owns it: the app heard no move and no
//! release, so a widget that was picked up stayed where it was and in the hand.
//!
//! The browser may take calls out of order, so each is made once the one before it is done, and
//! what is done meanwhile waits here (`Pointer`). Something dragged that the page lets be dragged
//! (`draggable`) would be the system's to drag, by the pointer of a window nobody sees, so the
//! browser hands it over (`Input.dragIntercepted`) and is told where it is.

use super::{Button, Input, Modifiers};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Has the browser hand over what is dragged. Asked for once, before the page loads.
pub const HANDS_OVER_DRAGS: (&str, &str) = ("Input.setInterceptDrags", r#"{"enabled":true}"#);
/// Said by the browser when it hands over what is dragged, with its data.
pub const HANDED_OVER: &str = "Input.dragIntercepted";
/// How long a call is waited for. A page that shows a dialog, or is busy, answers late, and a
/// browser that failed never does.
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);

/// A call of the protocol: its name, and what it is told.
pub type Call = (&'static str, Value);

/// The pointer and the keys over one page: what is still to be told, and what the calls so far
/// have the browser believe.
#[derive(Default)]
pub struct Pointer {
    waiting: VecDeque<Input>,
    /// When the call that is not done yet was made.
    asked: Option<Instant>,
    /// How many calls were made: the number of the last.
    made: u64,
    at: (f64, f64),
    held: Option<Button>,
    clicks: u32,
    dragged: Option<Dragged>,
}

/// Something of the page's in the pointer's hand.
struct Dragged {
    data: Value,
    /// How often the page was told where it is. It says whether it takes it only once told that
    /// it goes on being over it, so twice at the least before it is let go.
    told: u32,
}

impl Pointer {
    /// Adds `input` to what the page is to be told. A move or a scroll that nobody was told of
    /// yet goes into the next.
    pub fn add(&mut self, input: &Input) {
        match (self.waiting.back_mut(), input) {
            (
                Some(Input::Move { x, y, held }),
                Input::Move {
                    x: a,
                    y: b,
                    held: c,
                },
            ) if held == c => {
                (*x, *y) = (*a, *b);
            }
            (
                Some(Input::Scroll { x, y, dx, dy }),
                Input::Scroll {
                    x: a,
                    y: b,
                    dx: c,
                    dy: d,
                },
            ) => {
                (*x, *y) = (*a, *b);
                (*dx, *dy) = (*dx + c, *dy + d);
            }
            _ => self.waiting.push_back(input.clone()),
        }
    }

    /// The call to make now, if there is one, and its number: `None` while the one before is not
    /// done.
    pub fn next(&mut self) -> Option<(Call, u64)> {
        let busy = |asked: Instant| asked.elapsed() < ANSWERS_WITHIN;
        if self.asked.is_some_and(busy) {
            return None;
        }
        let input = self.waiting.pop_front()?;
        self.asked = Some(Instant::now());
        self.made += 1;
        Some((self.call(&input), self.made))
    }

    /// Call `number` is done. One that was waited for no longer says nothing of the one after it.
    pub fn answered(&mut self, number: u64) {
        if number == self.made {
            self.asked = None;
        }
    }

    /// The browser handed over what is dragged, as `said` has it. Had it been let go already, it
    /// is let go now.
    pub fn handed_over(&mut self, said: &str) {
        let data = serde_json::from_str::<Value>(said)
            .ok()
            .and_then(|mut said| said.get_mut("data").map(Value::take));
        self.dragged = data.map(|data| Dragged { data, told: 0 });
        if self.dragged.is_some() && self.held.is_none() {
            let ((x, y), button) = (self.at, Button::Left);
            self.waiting.push_front(Input::Release { x, y, button });
        }
    }

    fn call(&mut self, input: &Input) -> Call {
        match input {
            Input::Press {
                x,
                y,
                button,
                clicks,
            } => {
                (self.held, self.clicks) = (Some(*button), *clicks);
                self.mouse("mousePressed", (*x, *y), Some(*button))
            }
            Input::Release { x, y, button } => self.let_go(input, (*x, *y), *button),
            Input::Move { x, y, held } => self.moved((*x, *y), *held),
            Input::Scroll { x, y, dx, dy } => {
                let wheel = json!({ "type": "mouseWheel", "x": x, "y": y,
                    "deltaX": dx, "deltaY": dy, "pointerType": "mouse" });
                ("Input.dispatchMouseEvent", wheel)
            }
            Input::Key {
                key,
                text,
                modifiers,
            } => key_down(key, text.as_deref(), *modifiers),
            Input::KeyUp { key, modifiers } => (
                "Input.dispatchKeyEvent",
                key_event("keyUp", key, "", *modifiers),
            ),
            Input::Text(text) => ("Input.insertText", json!({ "text": text })),
            Input::Focus(focused) => (
                "Emulation.setFocusEmulationEnabled",
                json!({ "enabled": focused }),
            ),
        }
    }

    fn moved(&mut self, at: (f64, f64), held: Option<Button>) -> Call {
        let Some(dragged) = &mut self.dragged else {
            return self.mouse("mouseMoved", at, held);
        };
        self.at = at;
        dragged.told += 1;
        let what = if dragged.told == 1 {
            "dragEnter"
        } else {
            "dragOver"
        };
        drag(what, at, &dragged.data)
    }

    /// The `release` of `button` at `at`, which waits until the page was told enough of what is
    /// dragged.
    fn let_go(&mut self, release: &Input, at: (f64, f64), button: Button) -> Call {
        if self
            .dragged
            .as_ref()
            .is_some_and(|dragged| dragged.told < 2)
        {
            self.waiting.push_front(release.clone());
            return self.moved(at, Some(button));
        }
        self.held = None;
        match self.dragged.take() {
            Some(dragged) => drag("drop", at, &dragged.data),
            None => self.mouse("mouseReleased", at, Some(button)),
        }
    }

    fn mouse(&mut self, what: &str, (x, y): (f64, f64), button: Option<Button>) -> Call {
        self.at = (x, y);
        let clicks = if what == "mouseMoved" { 0 } else { self.clicks };
        let still_held = button.filter(|_| what != "mouseReleased");
        let event = json!({ "type": what, "x": x, "y": y, "button": name(button),
            "buttons": still_held.map_or(0, bit), "clickCount": clicks, "pointerType": "mouse" });
        ("Input.dispatchMouseEvent", event)
    }
}

fn drag(what: &str, (x, y): (f64, f64), data: &Value) -> Call {
    let event = json!({ "type": what, "x": x, "y": y, "data": data });
    ("Input.dispatchDragEvent", event)
}

fn name(button: Option<Button>) -> &'static str {
    match button {
        Some(Button::Left) => "left",
        Some(Button::Middle) => "middle",
        Some(Button::Right) => "right",
        None => "none",
    }
}

/// The protocol's bit for a button that is down.
fn bit(button: Button) -> u32 {
    match button {
        Button::Left => 1,
        Button::Right => 2,
        Button::Middle => 4,
    }
}

/// A key goes down, and types its text where it types any: with Control or Alt it is a command.
fn key_down(key: &str, text: Option<&str>, modifiers: Modifiers) -> Call {
    let types = !modifiers.control && !modifiers.alt;
    let text = match key {
        "enter" => "\r",
        _ => text.unwrap_or_default(),
    };
    // What a key says that types nothing, such as Backspace, is no text.
    let typed = !text.starts_with(|letter: char| letter.is_control() && letter != '\r');
    let text = if types && typed { text } else { "" };
    let what = if text.is_empty() {
        "rawKeyDown"
    } else {
        "keyDown"
    };
    (
        "Input.dispatchKeyEvent",
        key_event(what, key, text, modifiers),
    )
}

fn key_event(what: &str, key: &str, text: &str, modifiers: Modifiers) -> Value {
    let (named, code, number) = key_names(key);
    // The key as the page's script reads it: the letter it types, else its name.
    let named = match text {
        "" | "\r" if key.chars().count() == 1 && modifiers.shift => key.to_uppercase(),
        "" | "\r" => named,
        text => text.to_owned(),
    };
    json!({ "type": what, "key": named, "code": code, "text": text, "unmodifiedText": text,
        "windowsVirtualKeyCode": number, "nativeVirtualKeyCode": number,
        "modifiers": held(modifiers) })
}

/// The protocol's bits for the modifiers held.
fn held(modifiers: Modifiers) -> u32 {
    let bits = [
        (modifiers.alt, 1),
        (modifiers.control, 2),
        (modifiers.platform, 4),
        (modifiers.shift, 8),
    ];
    bits.into_iter()
        .filter(|(held, _)| *held)
        .map(|(_, bit)| bit)
        .sum()
}

/// A GPUI key name as a page's script knows the key: its name, its place on the keyboard, and
/// the number Windows has for it. One that is neither named nor a letter or digit has none of
/// the last two.
fn key_names(key: &str) -> (String, String, u32) {
    let named = |name: &str, number| (name.to_owned(), name.to_owned(), number);
    match key {
        "enter" => named("Enter", 0x0D),
        "backspace" => named("Backspace", 0x08),
        "tab" => named("Tab", 0x09),
        "escape" => named("Escape", 0x1B),
        "space" => (" ".to_owned(), "Space".to_owned(), 0x20),
        "left" => named("ArrowLeft", 0x25),
        "up" => named("ArrowUp", 0x26),
        "right" => named("ArrowRight", 0x27),
        "down" => named("ArrowDown", 0x28),
        "pageup" => named("PageUp", 0x21),
        "pagedown" => named("PageDown", 0x22),
        "end" => named("End", 0x23),
        "home" => named("Home", 0x24),
        "insert" => named("Insert", 0x2D),
        "delete" => named("Delete", 0x2E),
        _ => plain_key(key),
    }
}

fn plain_key(key: &str) -> (String, String, u32) {
    let function = key
        .strip_prefix('f')
        .and_then(|number| number.parse::<u32>().ok());
    if let Some(number) = function.filter(|number| (1..=24).contains(number)) {
        return (key.to_uppercase(), key.to_uppercase(), 0x6F + number);
    }
    let mut letters = key.chars();
    let (code, number) = match (letters.next(), letters.next()) {
        (Some(letter), None) if letter.is_ascii_alphabetic() => {
            let letter = letter.to_ascii_uppercase();
            (format!("Key{letter}"), u32::from(letter))
        }
        (Some(digit), None) if digit.is_ascii_digit() => {
            (format!("Digit{digit}"), u32::from(digit))
        }
        _ => (String::new(), 0),
    };
    (key.to_owned(), code, number)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(x: f64) -> Input {
        let (y, button, clicks) = (5.0, Button::Left, 1);
        Input::Press {
            x,
            y,
            button,
            clicks,
        }
    }

    fn moves(x: f64) -> Input {
        let (y, held) = (5.0, Some(Button::Left));
        Input::Move { x, y, held }
    }

    fn release(x: f64) -> Input {
        let (y, button) = (5.0, Button::Left);
        Input::Release { x, y, button }
    }

    /// The kind and the place of each call made until nothing waits, each answered at once.
    fn told(pointer: &mut Pointer) -> Vec<(String, f64)> {
        std::iter::from_fn(|| {
            let ((_, event), number) = pointer.next()?;
            pointer.answered(number);
            let what = event["type"].as_str().expect("a kind").to_owned();
            Some((what, event["x"].as_f64().expect("a place")))
        })
        .collect()
    }

    fn all(calls: &[(&str, f64)]) -> Vec<(String, f64)> {
        let owned = |(what, x): &(&str, f64)| ((*what).to_owned(), *x);
        calls.iter().map(owned).collect()
    }

    #[test]
    fn a_call_waits_for_the_one_before_and_the_moves_made_meanwhile_are_one() {
        let mut pointer = Pointer::default();
        pointer.add(&press(1.0));
        assert!(pointer.next().is_some());
        for x in [2.0, 3.0, 4.0] {
            pointer.add(&moves(x));
        }
        pointer.add(&release(4.0));
        assert!(pointer.next().is_none(), "the press is not done");
        pointer.answered(0);
        assert!(pointer.next().is_none(), "an older call is no word of it");
        pointer.answered(1);
        let calls = all(&[("mouseMoved", 4.0), ("mouseReleased", 4.0)]);
        assert_eq!(told(&mut pointer), calls);
    }

    #[test]
    fn what_the_page_lets_be_dragged_goes_with_the_pointer_and_is_dropped() {
        let mut pointer = Pointer::default();
        pointer.add(&press(1.0));
        pointer.add(&moves(9.0));
        told(&mut pointer);
        pointer.handed_over(r#"{"data":{"items":[],"dragOperationsMask":1}}"#);
        pointer.add(&moves(20.0));
        pointer.add(&release(20.0));
        let calls = [("dragEnter", 20.0), ("dragOver", 20.0), ("drop", 20.0)];
        assert_eq!(told(&mut pointer), all(&calls));
        pointer.add(&moves(30.0));
        assert_eq!(told(&mut pointer), all(&[("mouseMoved", 30.0)]));
    }

    #[test]
    fn what_was_let_go_before_it_was_handed_over_is_dropped_where_it_was() {
        let mut pointer = Pointer::default();
        for input in [press(1.0), moves(9.0), release(9.0)] {
            pointer.add(&input);
        }
        told(&mut pointer);
        pointer.handed_over(r#"{"data":{"items":[]}}"#);
        let calls = [("dragEnter", 9.0), ("dragOver", 9.0), ("drop", 9.0)];
        assert_eq!(told(&mut pointer), all(&calls));
    }

    #[test]
    fn a_key_is_named_as_a_page_reads_it() {
        let none = Modifiers::default();
        let shift = Modifiers {
            shift: true,
            ..none
        };
        let control = Modifiers {
            control: true,
            ..none
        };
        let of = |key: &str, text: Option<&str>, modifiers| {
            let (_, event) = key_down(key, text, modifiers);
            let part = |name: &str| event[name].as_str().unwrap_or_default().to_owned();
            let number = event["windowsVirtualKeyCode"].as_u64().unwrap_or_default();
            (
                part("type"),
                part("key"),
                part("code"),
                part("text"),
                number,
            )
        };
        let is = |what: &str, key: &str, code: &str, text: &str, number: u64| {
            let owned = str::to_owned;
            (owned(what), owned(key), owned(code), owned(text), number)
        };
        assert_eq!(
            of("a", Some("a"), none),
            is("keyDown", "a", "KeyA", "a", 65)
        );
        assert_eq!(
            of("a", Some("A"), shift),
            is("keyDown", "A", "KeyA", "A", 65)
        );
        assert_eq!(
            of("a", Some("a"), control),
            is("rawKeyDown", "a", "KeyA", "", 65)
        );
        assert_eq!(
            of("7", Some("7"), none),
            is("keyDown", "7", "Digit7", "7", 55)
        );
        assert_eq!(
            of("enter", None, none),
            is("keyDown", "Enter", "Enter", "\r", 13)
        );
        assert_eq!(
            of("backspace", Some("\u{8}"), none),
            is("rawKeyDown", "Backspace", "Backspace", "", 8)
        );
        assert_eq!(
            of("left", None, none),
            is("rawKeyDown", "ArrowLeft", "ArrowLeft", "", 37)
        );
        assert_eq!(of("f5", None, none), is("rawKeyDown", "F5", "F5", "", 116));
        assert_eq!(of("é", Some("é"), none), is("keyDown", "é", "", "é", 0));
        assert_eq!(held(control) + held(shift), 10);
    }
}
