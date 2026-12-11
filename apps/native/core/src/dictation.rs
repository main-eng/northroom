//! Dictation (ADR-0022): a person says what they would have typed. A microphone at the end of
//! a conversation's message box starts it; while they speak it shows how loud they are, and
//! when they stop their words are put in the box, to read and send themselves.
//!
//! This is the rules: what a press, letting go, Return and Escape do, and what the box shows
//! meanwhile. The shell records (the microphone is the platform's) and draws. The words come
//! from the scribe, a program of its own that runs the speech model on this computer
//! (`scribe`, `northroom_scribe`); nothing said leaves the computer. `ffi` is the one
//! dictation the app has, which the shell calls.

pub mod ffi;
mod scribe;

use crate::board::Frame;
use northroom_scribe::wire::Report;

/// A press held this long, in seconds, is held to talk: letting go ends it. A shorter one is
/// a tap, and listening goes on until the next.
pub const HOLD: f64 = 0.4;
/// Listening that ends sooner than this, in seconds, heard nothing worth writing down: a
/// press by mistake.
pub const SHORT: f64 = 0.5;
/// The most that is heard at once, in seconds: the model's memory grows with what it is
/// given, so listening ends by itself here and what was said is written down.
pub const MOST: f64 = 120.0;

/// What a `failed` report that ends nothing begins with: one thing could not be heard.
const UNHEARD: &str = "hear ";

/// What the dictation is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Idle,
    /// The model's files are being downloaded, the first time: bytes got, of how many.
    Fetching {
        got: u64,
        of: u64,
    },
    /// The microphone is heard, since `since`; `held` while the press that began it is down.
    Listening {
        since: f64,
        held: bool,
    },
    /// What was heard is being written down. `given` once the scribe has the sound.
    Working {
        given: bool,
    },
    /// The person has not let the app use the microphone.
    Blocked,
    /// The computer has no microphone to hear.
    Missing,
    /// The model could not be fetched or loaded.
    Failed,
}

/// Why the shell could not record what the person says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unrecorded {
    /// The person has not let the app use the microphone.
    Blocked,
    /// The computer has no microphone.
    Missing,
}

/// What the shell does with the microphone for a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hears {
    /// Nothing: it is not recording, and anything recorded is dropped.
    Nothing,
    /// It records.
    Now,
    /// It stops and gives what it recorded (`Dictation::given`).
    Done,
}

/// The one dictation: its state, the message box it is for, and words heard that the box
/// has not been given yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Dictation {
    state: State,
    /// The terminal whose message box it is for.
    number: u64,
    heard: Option<String>,
}

impl Default for Dictation {
    fn default() -> Self {
        Self {
            state: State::Idle,
            number: 0,
            heard: None,
        }
    }
}

impl Dictation {
    /// What it is doing for the box of terminal `number`: nothing, for any box but its own.
    pub fn state(&self, number: u64) -> State {
        if number == self.number {
            self.state
        } else {
            State::Idle
        }
    }

    /// Whether it is in the middle of something: listening, or writing down what it heard.
    fn is_busy(&self) -> bool {
        matches!(self.state, State::Listening { .. } | State::Working { .. })
    }

    /// Whether it does nothing the scribe is needed for.
    pub fn is_at_rest(&self) -> bool {
        !self.is_busy() && !matches!(self.state, State::Fetching { .. })
    }

    /// The microphone of box `number` was pressed at `now`, by the pointer or the key, while
    /// the model's files are `whole` or not. True when the scribe is needed from now.
    ///
    /// A press begins listening, and a press while listening ends it. The first press there
    /// ever is fetches the model instead, and nothing is heard until it is there. A press on
    /// another box's microphone drops what this one was hearing.
    pub fn pressed(&mut self, number: u64, now: f64, whole: bool) -> bool {
        if number != self.number
            && !matches!(self.state, State::Listening { .. })
            && !self.is_at_rest()
        {
            // Another box's words are being written down, or the model is on its way.
            return false;
        }
        match self.state(number) {
            State::Listening { .. } => {
                self.finish(now);
                false
            }
            State::Fetching { .. } | State::Working { .. } => false,
            State::Idle | State::Blocked | State::Missing | State::Failed => {
                self.number = number;
                self.heard = None;
                self.state = if whole {
                    State::Listening {
                        since: now,
                        held: true,
                    }
                } else {
                    State::Fetching {
                        got: 0,
                        of: northroom_scribe::model::bytes(),
                    }
                };
                true
            }
        }
    }

    /// The press on box `number` was let go at `now`: listening ends if it was held to talk.
    pub fn released(&mut self, number: u64, now: f64) {
        let State::Listening { since, held: true } = self.state(number) else {
            return;
        };
        if now - since >= HOLD {
            self.finish(now);
        } else {
            self.state = State::Listening { since, held: false };
        }
    }

    /// Return in box `number` at `now`: listening ends and what was said is written down.
    /// False when it was not listening, and Return is the box's own.
    pub fn ended(&mut self, number: u64, now: f64) -> bool {
        let listening = matches!(self.state(number), State::Listening { .. });
        if listening {
            self.finish(now);
        }
        listening
    }

    /// Escape in box `number`, or the box going away: what was said is dropped. False when
    /// there was nothing to drop, and Escape is the box's own.
    pub fn cancelled(&mut self, number: u64) -> bool {
        let busy = number == self.number && self.is_busy();
        if busy {
            self.state = State::Idle;
        }
        busy
    }

    /// Time passed to `now`: listening that has gone on for the most there is ends.
    pub fn passed(&mut self, now: f64) {
        if let State::Listening { since, .. } = self.state {
            if now - since >= MOST {
                self.state = State::Working { given: false };
            }
        }
    }

    /// Listening ends at `now`: what was said is written down, unless it was too short to
    /// be anything.
    fn finish(&mut self, now: f64) {
        if let State::Listening { since, .. } = self.state {
            self.state = if now - since < SHORT {
                State::Idle
            } else {
                State::Working { given: false }
            };
        }
    }

    /// What the shell does with the microphone for box `number`.
    pub fn hears(&self, number: u64) -> Hears {
        match self.state(number) {
            State::Listening { .. } => Hears::Now,
            State::Working { given: false } => Hears::Done,
            _ => Hears::Nothing,
        }
    }

    /// The shell gave what it recorded, `samples` of it. True when the scribe is to hear it;
    /// with nothing recorded there is nothing to write down.
    pub fn given(&mut self, samples: usize) -> bool {
        if self.state != (State::Working { given: false }) {
            return false;
        }
        self.state = if samples == 0 {
            State::Idle
        } else {
            State::Working { given: true }
        };
        samples != 0
    }

    /// The shell could not record for box `number`, and `why`.
    pub fn refused(&mut self, number: u64, why: Unrecorded) {
        if number == self.number && self.is_busy() {
            self.state = match why {
                Unrecorded::Blocked => State::Blocked,
                Unrecorded::Missing => State::Missing,
            };
        }
    }

    /// The scribe reported `report`; `None` when it ended.
    pub fn reported(&mut self, report: Option<&Report>) {
        match (self.state, report) {
            (State::Fetching { .. }, Some(&Report::Fetching { got, of })) => {
                self.state = State::Fetching { got, of };
            }
            (State::Fetching { .. }, Some(Report::Ready)) => self.state = State::Idle,
            (State::Working { given: true }, Some(Report::Heard(words))) => {
                self.state = State::Idle;
                self.heard = (!words.trim().is_empty()).then(|| words.trim().to_owned());
            }
            // One thing could not be heard: the scribe goes on, and nothing is put in the box.
            (State::Working { .. }, Some(Report::Failed(why))) if why.starts_with(UNHEARD) => {
                self.state = State::Idle;
            }
            (_, Some(Report::Failed(_)) | None) if !self.is_at_rest() => {
                self.state = State::Failed;
            }
            _ => {}
        }
    }

    /// The words heard for box `number`, once: the box puts them in.
    pub fn take_heard(&mut self, number: u64) -> Option<String> {
        if number == self.number {
            self.heard.take()
        } else {
            None
        }
    }
}

/// `words` as they are put in a box after `before`, the character before the caret: with a
/// space first unless they begin the box or follow one.
pub fn placed(before: Option<char>, words: &str) -> String {
    match before {
        Some(before) if !before.is_whitespace() => format!(" {words}"),
        _ => words.to_owned(),
    }
}

/// How loud a stretch of sound is, from nothing (0) to as loud as speech gets (1), given the
/// root of the mean of its samples' squares: silence and a room's hum are 0, and it rises
/// evenly with the decibels between there and a raised voice.
pub fn loudness(root_mean_square: f32) -> f32 {
    /// A quiet room, and a voice close to the microphone, in decibels under full scale.
    const QUIET: f32 = -50.0;
    const LOUD: f32 = -12.0;
    if root_mean_square <= 0.0 {
        return 0.0;
    }
    let decibels = 20.0 * root_mean_square.log10();
    ((decibels - QUIET) / (LOUD - QUIET)).clamp(0.0, 1.0)
}

/// How many bars show how loud the person is.
pub const BARS: usize = 5;
/// A bar's width, the room between two, and its height in silence and at the loudest.
const BAR: f64 = 2.0;
const BAR_APART: f64 = 2.0;
const BAR_LOW: f64 = 3.0;
const BAR_HIGH: f64 = 16.0;
/// How much of the loudness each bar shows, so the middle stands tallest.
const BAR_SHARE: [f64; BARS] = [0.5, 0.8, 1.0, 0.75, 0.45];
/// The microphone's drawing, a square of this side in the middle of its own.
const GLYPH: f64 = 16.0;

/// The bars in the middle of the microphone's `square`, each as tall as its `loud` says,
/// from 0 to 1: the newest loudness first.
pub fn bars(square: Frame, loud: [f32; BARS]) -> [Frame; BARS] {
    let across = BARS as f64 * BAR + (BARS - 1) as f64 * BAR_APART;
    let left = square.x + ((square.width - across) / 2.0).round();
    let middle = square.y + square.height / 2.0;
    std::array::from_fn(|bar| {
        let loud = f64::from(loud[bar].clamp(0.0, 1.0));
        let tall = (BAR_LOW + (BAR_HIGH - BAR_LOW) * loud * BAR_SHARE[bar]).round();
        Frame {
            x: left + bar as f64 * (BAR + BAR_APART),
            y: middle - tall / 2.0,
            width: BAR,
            height: tall,
        }
    })
}

/// Where the microphone is drawn in its `square`.
pub fn glyph(square: Frame) -> Frame {
    Frame {
        x: square.x + (square.width - GLYPH) / 2.0,
        y: square.y + (square.height - GLYPH) / 2.0,
        width: GLYPH,
        height: GLYPH,
    }
}

/// The line along the bottom of the message box at `frame` that says how much of the model
/// has come, `got` of `of`: inside the box's round corners, and 2 tall.
pub fn fetched(frame: Frame, got: u64, of: u64) -> Frame {
    /// The box's corners, which the line stays inside.
    const CORNER: f64 = 14.0;
    let share = if of == 0 {
        0.0
    } else {
        (got as f64 / of as f64).clamp(0.0, 1.0)
    };
    Frame {
        x: frame.x + CORNER,
        y: frame.y + frame.height - 2.0,
        width: ((frame.width - CORNER * 2.0).max(0.0) * share).round(),
        height: 2.0,
    }
}

/// `bytes` in megabytes, as a whole number, for what the box says while the model comes.
pub fn megabytes(bytes: u64) -> u64 {
    (bytes + 500_000) / 1_000_000
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listening(number: u64, at: f64) -> Dictation {
        let mut dictation = Dictation::default();
        assert!(dictation.pressed(number, at, true));
        dictation
    }

    #[test]
    fn a_tap_listens_until_the_next_tap() {
        let mut dictation = listening(3, 10.0);
        assert_eq!(dictation.hears(3), Hears::Now);
        // Let go at once: a tap, so it goes on.
        dictation.released(3, 10.1);
        assert_eq!(
            dictation.state(3),
            State::Listening {
                since: 10.0,
                held: false
            }
        );
        // The next tap ends it, and letting that one go does nothing more.
        assert!(!dictation.pressed(3, 14.0, true));
        assert_eq!(dictation.hears(3), Hears::Done);
        dictation.released(3, 14.1);
        assert_eq!(dictation.state(3), State::Working { given: false });
    }

    #[test]
    fn a_press_held_listens_until_it_is_let_go() {
        let mut dictation = listening(3, 10.0);
        dictation.released(3, 13.0);
        assert_eq!(dictation.state(3), State::Working { given: false });
    }

    #[test]
    fn listening_too_short_to_be_anything_is_dropped() {
        // A hold let go between a tap's length and anything said, and two quick taps.
        let mut held = listening(3, 10.0);
        held.released(3, 10.45);
        assert_eq!(
            (held.state(3), held.hears(3)),
            (State::Idle, Hears::Nothing)
        );
        let mut tapped = listening(3, 10.0);
        tapped.released(3, 10.1);
        tapped.pressed(3, 10.3, true);
        assert_eq!(tapped.state(3), State::Idle);
    }

    #[test]
    fn return_ends_listening_and_escape_drops_it() {
        let mut dictation = listening(3, 10.0);
        assert!(!dictation.ended(4, 12.0), "another box's Return is its own");
        assert!(dictation.ended(3, 12.0));
        assert_eq!(dictation.state(3), State::Working { given: false });
        assert!(!dictation.ended(3, 12.5), "Return says what is typed again");
        // Escape drops what is being written down too.
        assert!(dictation.cancelled(3));
        assert_eq!(dictation.state(3), State::Idle);
        assert!(!dictation.cancelled(3), "Escape is the box's own again");
        let mut dictation = listening(3, 10.0);
        assert!(!dictation.cancelled(4));
        assert!(dictation.cancelled(3));
        assert_eq!(dictation.hears(3), Hears::Nothing);
    }

    #[test]
    fn what_was_heard_is_given_to_its_box_once() {
        let mut dictation = listening(3, 10.0);
        dictation.ended(3, 13.0);
        assert!(dictation.given(48_000));
        assert_eq!(dictation.hears(3), Hears::Nothing);
        assert!(!dictation.given(48_000), "it is given once");
        dictation.reported(Some(&Report::Heard(" Open the sidebar. ".to_owned())));
        assert_eq!(dictation.state(3), State::Idle);
        assert_eq!(dictation.take_heard(4), None);
        assert_eq!(
            dictation.take_heard(3).as_deref(),
            Some("Open the sidebar.")
        );
        assert_eq!(dictation.take_heard(3), None);
    }

    #[test]
    fn nothing_recorded_and_nothing_said_put_nothing_in_the_box() {
        let mut dictation = listening(3, 10.0);
        dictation.ended(3, 13.0);
        assert!(!dictation.given(0));
        assert_eq!(dictation.state(3), State::Idle);
        let mut dictation = listening(3, 10.0);
        dictation.ended(3, 13.0);
        dictation.given(48_000);
        dictation.reported(Some(&Report::Heard("  ".to_owned())));
        assert_eq!(
            (dictation.state(3), dictation.take_heard(3)),
            (State::Idle, None)
        );
        // Words that come after Escape are not put in.
        let mut dictation = listening(3, 10.0);
        dictation.ended(3, 13.0);
        dictation.given(48_000);
        dictation.cancelled(3);
        dictation.reported(Some(&Report::Heard("late".to_owned())));
        assert_eq!(dictation.take_heard(3), None);
    }

    #[test]
    fn the_first_press_fetches_the_model_and_hears_nothing() {
        let mut dictation = Dictation::default();
        assert!(dictation.pressed(3, 10.0, false));
        assert_eq!(
            dictation.state(3),
            State::Fetching {
                got: 0,
                of: 670_619_706
            }
        );
        assert_eq!(dictation.hears(3), Hears::Nothing);
        // More presses do nothing while it comes, in this box or another.
        assert!(!dictation.pressed(3, 11.0, false));
        assert!(!dictation.pressed(4, 11.0, true));
        dictation.reported(Some(&Report::Fetching { got: 5, of: 10 }));
        assert_eq!(dictation.state(3), State::Fetching { got: 5, of: 10 });
        assert_eq!(dictation.state(4), State::Idle);
        dictation.reported(Some(&Report::Ready));
        assert_eq!(dictation.state(3), State::Idle);
        assert!(dictation.is_at_rest());
    }

    #[test]
    fn a_scribe_that_fails_or_ends_at_work_is_said_and_one_at_rest_is_not() {
        let mut fetching = Dictation::default();
        fetching.pressed(3, 10.0, false);
        fetching.reported(Some(&Report::Failed("fetch curl failed".to_owned())));
        assert_eq!(fetching.state(3), State::Failed);
        // The scribe ending after it said why changes nothing, and the next press tries again.
        fetching.reported(None);
        assert_eq!(fetching.state(3), State::Failed);
        assert!(fetching.pressed(3, 20.0, false));
        let mut hearing = listening(3, 10.0);
        hearing.reported(None);
        assert_eq!(
            (hearing.state(3), hearing.hears(3)),
            (State::Failed, Hears::Nothing)
        );
        // One thing that could not be heard ends nothing.
        let mut working = listening(3, 10.0);
        working.ended(3, 13.0);
        working.given(48_000);
        working.reported(Some(&Report::Failed(
            "hear the model gave no outputs".to_owned(),
        )));
        assert_eq!(working.state(3), State::Idle);
        // A scribe let go at rest is not a failure.
        let mut resting = Dictation::default();
        resting.reported(None);
        assert_eq!(resting.state(3), State::Idle);
    }

    #[test]
    fn a_microphone_that_can_t_be_used_is_said_until_the_next_press() {
        let mut dictation = listening(3, 10.0);
        dictation.refused(4, Unrecorded::Blocked);
        assert_eq!(
            dictation.hears(3),
            Hears::Now,
            "another box's is not this one's"
        );
        dictation.refused(3, Unrecorded::Blocked);
        assert_eq!(
            (dictation.state(3), dictation.hears(3)),
            (State::Blocked, Hears::Nothing)
        );
        assert!(
            dictation.pressed(3, 20.0, true),
            "the next press tries again"
        );
        dictation.refused(3, Unrecorded::Missing);
        assert_eq!(dictation.state(3), State::Missing);
    }

    #[test]
    fn a_press_on_another_box_drops_what_this_one_heard() {
        let mut dictation = listening(3, 10.0);
        assert!(dictation.pressed(4, 12.0, true));
        assert_eq!(dictation.hears(3), Hears::Nothing);
        assert_eq!(dictation.hears(4), Hears::Now);
        // But not while another box's words are being written down.
        dictation.ended(4, 15.0);
        assert!(!dictation.pressed(3, 15.5, true));
        assert_eq!(dictation.state(4), State::Working { given: false });
    }

    #[test]
    fn listening_ends_by_itself_at_the_most_there_is() {
        let mut dictation = listening(3, 10.0);
        dictation.passed(10.0 + MOST - 0.1);
        assert_eq!(dictation.hears(3), Hears::Now);
        dictation.passed(10.0 + MOST);
        assert_eq!(dictation.hears(3), Hears::Done);
    }

    #[test]
    fn words_are_put_in_with_a_space_after_what_is_there() {
        assert_eq!(placed(None, "Open it."), "Open it.");
        assert_eq!(placed(Some('.'), "Open it."), " Open it.");
        assert_eq!(placed(Some(' '), "Open it."), "Open it.");
        assert_eq!(placed(Some('\n'), "Open it."), "Open it.");
    }

    #[test]
    fn loudness_runs_from_a_quiet_room_to_a_raised_voice() {
        assert_eq!(loudness(0.0), 0.0);
        assert_eq!(loudness(0.001), 0.0);
        assert_eq!(loudness(1.0), 1.0);
        let (soft, loud) = (loudness(0.02), loudness(0.1));
        assert!(0.0 < soft && soft < loud && loud < 1.0, "{soft} {loud}");
    }

    #[test]
    fn the_bars_stand_in_the_middle_of_the_square_and_rise_with_the_voice() {
        let square = Frame {
            x: 100.0,
            y: 50.0,
            width: 28.0,
            height: 28.0,
        };
        let silent = bars(square, [0.0; BARS]);
        // Five bars 2 wide and 2 apart are 18 across, so 5 in from either side.
        assert_eq!((silent[0].x, silent[4].x + silent[4].width), (105.0, 123.0));
        for bar in silent {
            assert_eq!((bar.width, bar.height, bar.y), (2.0, 3.0, 62.5));
        }
        let loud = bars(square, [1.0; BARS]);
        assert_eq!(loud[2].height, 16.0);
        assert!(loud[0].height < loud[1].height && loud[4].height < loud[3].height);
        for bar in loud {
            assert_eq!(bar.y + bar.height / 2.0, 64.0);
        }
        assert_eq!(
            bars(square, [7.0; BARS]),
            loud,
            "no louder than the loudest"
        );
        assert_eq!(
            glyph(square),
            Frame {
                x: 106.0,
                y: 56.0,
                width: 16.0,
                height: 16.0
            }
        );
    }

    #[test]
    fn the_line_says_how_much_of_the_model_has_come() {
        let frame = Frame {
            x: 100.0,
            y: 500.0,
            width: 720.0,
            height: 44.0,
        };
        let half = fetched(frame, 5, 10);
        assert_eq!(
            (half.x, half.y, half.width, half.height),
            (114.0, 542.0, 346.0, 2.0)
        );
        assert_eq!(fetched(frame, 0, 10).width, 0.0);
        assert_eq!(fetched(frame, 20, 10).width, 692.0);
        assert_eq!(fetched(frame, 0, 0).width, 0.0);
        assert_eq!((megabytes(212_400_000), megabytes(670_619_706)), (212, 671));
    }
}
