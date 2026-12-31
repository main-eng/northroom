//! What a program says as it signs the person in, heard as somebody reads it in a terminal: what
//! comes in one go is one thing said, and a program that stops at a question waits for an answer.
//!
//! No agent is told apart here. Each says where to sign in, and some take a code typed back, in
//! words of its own.

use std::io::Read;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// How long a program says nothing more before what it said is taken as said, and how long that
/// is waited for at the most, by one that never rests.
const SETTLES: Duration = Duration::from_millis(300);
const SETTLES_BY: Duration = Duration::from_secs(1);
/// The most of what comes in one go that is one thing said.
const MOST_BYTES: usize = 16 * 1024;
/// What a line ends with that a program waits for an answer after.
const ASKS: [char; 3] = [':', '?', '>'];

/// What a program said in one go.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    /// Each line that says something, with nothing of what moves or colours a terminal.
    pub lines: Vec<String>,
    /// It waits for an answer to the last of them.
    pub asks: bool,
    /// It says nothing after them.
    pub ends: bool,
}

/// Tells `tells` each thing said `from` a program until it says no more, on threads of its own.
/// `passes_on` is given it all as it came, at once.
pub(crate) fn hear(
    mut from: impl Read + Send + 'static,
    mut passes_on: impl FnMut(&[u8]) + Send + 'static,
    tells: impl FnMut(Words) + Send + 'static,
) {
    let (pieces, said) = mpsc::sync_channel::<Vec<u8>>(64);
    thread::spawn(move || settled(&said, tells));
    thread::spawn(move || {
        let mut piece = [0; 4096];
        while let Ok(count @ 1..) = from.read(&mut piece) {
            passes_on(&piece[..count]);
            if pieces.send(piece[..count].to_vec()).is_err() {
                return;
            }
        }
    });
}

/// Tells `tells` what was `said` each time it settles.
fn settled(said: &Receiver<Vec<u8>>, mut tells: impl FnMut(Words)) {
    let mut last = Words::default();
    // Said again with nothing new but the marks round it, it is a program showing that it waits.
    let mut tell = |bytes: &[u8], open: bool| {
        let words = Words::read(bytes, open);
        if !words.lines.is_empty() && (words.asks || !words.is_as(&last)) {
            last = words.clone();
            tells(words);
        }
    };
    while let Ok(mut held) = said.recv() {
        let by = Instant::now() + SETTLES_BY;
        while held.len() < MOST_BYTES {
            let left = by.saturating_duration_since(Instant::now());
            match said.recv_timeout(SETTLES.min(left)) {
                Ok(piece) => held.extend(piece),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return tell(&held, false),
            }
        }
        tell(&held, true);
    }
}

impl Words {
    /// The words in `bytes`, by a program that is still `open` to an answer or has said its last.
    fn read(bytes: &[u8], open: bool) -> Self {
        let text = plain(&String::from_utf8_lossy(bytes));
        // A line written over is what it was last.
        let shown = |line: &str| {
            let line = line.trim_end_matches('\r');
            line.rsplit('\r').next().unwrap_or("").trim().to_owned()
        };
        let lines: Vec<String> = text
            .split('\n')
            .map(shown)
            .filter(|line| !line.is_empty())
            .collect();
        let unfinished = text
            .rsplit('\n')
            .next()
            .is_some_and(|rest| !shown(rest).is_empty());
        let asks = lines
            .last()
            .is_some_and(|line| unfinished || line.ends_with(ASKS));
        Self {
            asks: open && asks,
            ends: !open,
            lines,
        }
    }

    /// Whether it says what `other` does, but for marks.
    fn is_as(&self, other: &Self) -> bool {
        let letters = |words: &Self| -> String {
            let all = words.lines.iter().flat_map(|line| line.chars());
            all.filter(|letter| letter.is_alphanumeric()).collect()
        };
        letters(self) == letters(other)
    }

    /// What it says, but for what it asks.
    pub(crate) fn told(&self) -> &[String] {
        &self.lines[..self.lines.len() - usize::from(self.asked().is_some())]
    }

    /// What it asks, and waits for an answer to.
    pub(crate) fn asked(&self) -> Option<&str> {
        self.lines.last().filter(|_| self.asks).map(String::as_str)
    }

    /// The last thing said of it.
    pub(crate) fn last(&self) -> &str {
        self.lines.last().map_or("", String::as_str)
    }
}

/// `text` without what moves or colours a terminal, or does something to it.
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\u{1b}' => skip_escape(&mut letters),
            '\n' | '\r' => plain.push(letter),
            '\t' => plain.push(' '),
            _ if letter.is_control() => {}
            _ => plain.push(letter),
        }
    }
    plain
}

/// Passes over the rest of an escape sequence: one that begins with `[` ends at a letter or `~`,
/// one that begins with `]` at a bell or at its own end mark, and any other is one letter.
fn skip_escape(letters: &mut std::iter::Peekable<std::str::Chars>) {
    match letters.next() {
        Some('[') => {
            letters.find(|letter| ('@'..='~').contains(letter));
        }
        Some(']') => {
            while let Some(letter) = letters.next() {
                if letter == '\u{7}' {
                    return;
                }
                if letter == '\u{1b}' {
                    letters.next_if_eq(&'\\');
                    return;
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Words {
        Words::read(text.as_bytes(), true)
    }

    #[test]
    fn a_program_that_stops_at_a_question_waits_for_an_answer() {
        // As each agent's program says it (2026-12-30): Claude's, Antigravity's, Copilot's.
        let claude = read(
            "Opening browser to sign in…\nIf the browser didn't open, visit:\n\
             https://claude.example/authorize?code=true\nPaste code here if prompted > ",
        );
        assert!(claude.asks);
        assert_eq!(claude.lines.len(), 4);
        assert_eq!(claude.last(), "Paste code here if prompted >");
        assert!(
            read("Open this link:\n  https://a.example\n\nPaste the code, and press Enter:\n").asks
        );
        let copilot = "To authenticate, visit https://github.example/login/device and enter code \
                       AB12-CD34\r\nWaiting for authorization...\r\n";
        assert!(!read(copilot).asks);
        // One that has said its last waits for nothing.
        assert!(!Words::read(b"Login failed:", false).asks);
    }

    #[test]
    fn what_moves_or_colours_a_terminal_is_left_out() {
        let said = read(
            "\u{1b}]0;Sign in\u{7}\u{1b}[2J\u{1b}[1;32mOpen\u{1b}[0m this\u{8}\r\n\
             \u{1b}]8;;https://a.example\u{1b}\\link\n\nfirst\rsecond\r\n",
        );
        assert_eq!(said.lines, ["Open this", "link", "second"]);
        assert!(!said.asks);
        assert!(read("\u{1b}[2K\r\n \n").lines.is_empty());
    }

    #[test]
    fn what_comes_in_one_go_is_one_thing_said_and_a_sign_of_waiting_is_said_once() {
        let (says, said) = mpsc::sync_channel(64);
        let (tells, told) = mpsc::channel();
        let hears = thread::spawn(move || {
            settled(&said, move |words| {
                let _ = tells.send(words);
            });
        });
        let say = |text: &str| says.send(text.as_bytes().to_vec()).expect("heard");
        let next = || told.recv_timeout(Duration::from_secs(20)).expect("told");
        // A letter cut in two between two pieces is whole.
        says.send(b"Visit caf\xc3".to_vec()).expect("heard");
        says.send(b"\xa9\nCode: AB-12\n".to_vec()).expect("heard");
        assert_eq!(next().lines, ["Visit café", "Code: AB-12"]);
        say("| Waiting\n");
        assert_eq!(next().lines, ["| Waiting"]);
        thread::sleep(SETTLES * 2);
        say("/ Waiting\n");
        thread::sleep(SETTLES * 2);
        // Asked again after an answer it did not take, it is asked again.
        for _ in 0..2 {
            say("Code: ");
            assert!(next().asks);
        }
        drop(says);
        hears.join().expect("ended");
        assert!(told.recv().is_err());
    }
}
