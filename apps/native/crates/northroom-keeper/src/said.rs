//! What the app and a keeper say to each other on the control connection (the crate's own page
//! spells it), read the same way on every system.

use std::collections::VecDeque;
use std::time::Duration;

/// The first byte of a control connection.
pub(crate) const CONTROL: u8 = b'C';
/// The first byte of a data connection.
pub(crate) const DATA: u8 = b'D';

/// How much the shell writes before a joined app should write the keeper a new head, so what
/// the keeper holds stays well under what it keeps (`kept::TAIL_MOST`).
pub const HEAD_EVERY: u64 = 1024 * 1024;
/// The longest head an app may write. A longer one is not an app's.
const HEAD_MOST: usize = 64 * 1024 * 1024;

/// How long a keeper has to greet an app that connects.
pub(crate) const HELLO_WAIT: Duration = Duration::from_secs(2);
/// How long a keeper has to send what it kept.
pub(crate) const KEPT_WAIT: Duration = Duration::from_secs(10);
/// How long a keeper has to take what the app says.
pub(crate) const SAY_WAIT: Duration = Duration::from_secs(5);
/// How long a new connection has to say which it is.
pub(crate) const ROLE_WAIT: Duration = Duration::from_millis(500);
/// How long a shell told to end has before it is killed.
pub(crate) const END_WAIT: Duration = Duration::from_secs(3);
/// How long the app has to take the shell's last output and its exit.
pub(crate) const FAREWELL_WAIT: Duration = Duration::from_secs(2);
/// The most output held for a joined app that is not reading; past it the app is let go.
pub(crate) const OWED_MOST: usize = 64 * 1024 * 1024;

/// What one app told the keeper.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Said {
    Head {
        at: u64,
        bytes: Vec<u8>,
    },
    /// The terminal's size, as columns and lines. Only said on Windows.
    Size(u16, u16),
    End,
    /// Something no app says, which ends its connection.
    Nonsense,
}

/// Takes the next whole saying out of what was `heard`, skipping lines that say nothing known.
/// `None` until one is whole.
pub(crate) fn next(heard: &mut Vec<u8>) -> Option<Said> {
    loop {
        let end = heard.iter().position(|byte| *byte == b'\n')?;
        let Some((at, length)) = read_head(&heard[..end]) else {
            let line: Vec<u8> = heard.drain(..=end).collect();
            if let Some(said) = read_line(&line) {
                return Some(said);
            }
            continue;
        };
        if length > HEAD_MOST {
            return Some(Said::Nonsense);
        }
        let whole = end + 1 + length;
        if heard.len() < whole {
            return None;
        }
        let bytes = heard[end + 1..whole].to_vec();
        heard.drain(..whole);
        return Some(Said::Head { at, bytes });
    }
}

/// What `line` says by itself, if it is known.
fn read_line(line: &[u8]) -> Option<Said> {
    match *words(line)?.as_slice() {
        ["end"] => Some(Said::End),
        ["size", columns, lines] => Some(Said::Size(columns.parse().ok()?, lines.parse().ok()?)),
        _ => None,
    }
}

/// The byte a head stands in up to and its length, if `line` is `head <at> <length>`.
fn read_head(line: &[u8]) -> Option<(u64, usize)> {
    let words = words(line)?;
    let [said, at, length] = words.as_slice() else {
        return None;
    };
    (*said == "head").then_some(())?;
    Some((at.parse().ok()?, length.parse().ok()?))
}

/// What a keeper greets an app with.
pub(crate) struct Hello {
    /// The shell's process.
    pub shell: i32,
    /// How many bytes of earlier output the data connection starts with.
    pub kept: usize,
    /// How many bytes the shell had written in all when those were taken.
    pub end: u64,
    /// The terminal's size, which only a keeper on Windows says.
    pub size: Option<(u16, u16)>,
}

impl Hello {
    pub fn line(&self) -> String {
        let Self {
            shell, kept, end, ..
        } = self;
        let size = self
            .size
            .map(|(columns, lines)| format!(" {columns} {lines}"));
        let size = size.unwrap_or_default();
        format!("hello {} {shell} {kept} {end}{size}\n", crate::VERSION)
    }

    pub fn read(line: &[u8]) -> Option<Self> {
        let words = words(line)?;
        (*words.first()? == "hello").then_some(())?;
        let size = words.get(5).zip(words.get(6));
        Some(Self {
            shell: words.get(2)?.parse().ok()?,
            kept: words.get(3)?.parse().ok()?,
            end: words.get(4)?.parse().ok()?,
            size: size
                .and_then(|(columns, lines)| Some((columns.parse().ok()?, lines.parse().ok()?))),
        })
    }
}

/// How the shell ended, if `line` says so: the status as the system gives it.
pub(crate) fn read_exit<T: std::str::FromStr>(line: &[u8]) -> Option<T> {
    let words = words(line)?;
    (*words.first()? == "exit").then_some(())?;
    words.get(1)?.parse().ok()
}

/// The words of one line. `None` for a line that is not text.
fn words(line: &[u8]) -> Option<Vec<&str>> {
    let line = std::str::from_utf8(line).ok()?;
    Some(line.split_ascii_whitespace().collect())
}

/// Takes the first line out of `heard`, without the byte that ends it. `None` until a whole
/// line is there.
pub(crate) fn take_line(heard: &mut Vec<u8>) -> Option<Vec<u8>> {
    let end = heard.iter().position(|byte| *byte == b'\n')?;
    let mut line: Vec<u8> = heard.drain(..=end).collect();
    line.pop();
    Some(line)
}

/// Owes a joined app `bytes` more. False once it owes too much: that app does not read.
pub(crate) fn owe(owed: &mut VecDeque<u8>, bytes: &[u8]) -> bool {
    owed.extend(bytes);
    owed.len() <= OWED_MOST
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_is_read_with_the_bytes_after_its_line() {
        // An unknown line is skipped; the head waits for all of its bytes.
        let mut heard = b"what\nhead 7 5\nab".to_vec();
        assert_eq!(next(&mut heard), None);
        heard.extend_from_slice(b"cdesize 120 40\nsize wide\nend\n");
        let bytes = b"abcde".to_vec();
        assert_eq!(next(&mut heard), Some(Said::Head { at: 7, bytes }));
        assert_eq!(next(&mut heard), Some(Said::Size(120, 40)));
        assert_eq!(next(&mut heard), Some(Said::End));
        assert_eq!(next(&mut heard), None);
        heard = format!("head 0 {}\n", HEAD_MOST + 1).into_bytes();
        assert_eq!(next(&mut heard), Some(Said::Nonsense));
    }

    /// An outside contract: a keeper of one version is joined by the app of another.
    #[test]
    fn a_greeting_is_said_as_it_always_was() {
        let mut hello = Hello {
            shell: 42,
            kept: 7,
            end: 9,
            size: None,
        };
        assert_eq!(hello.line(), "hello 1 42 7 9\n");
        assert_eq!(
            Hello::read(b"hello 1 42 7 9").and_then(|said| said.size),
            None
        );
        hello.size = Some((80, 24));
        assert_eq!(hello.line(), "hello 1 42 7 9 80 24\n");
        let read = Hello::read(b"hello 1 42 7 9 80 24").expect("a greeting");
        assert_eq!((read.shell, read.kept, read.end), (42, 7, 9));
        assert_eq!(read.size, Some((80, 24)));
        assert!(Hello::read(b"exit 3").is_none());
        assert_eq!(read_exit::<i32>(b"exit 3"), Some(3));
    }
}
