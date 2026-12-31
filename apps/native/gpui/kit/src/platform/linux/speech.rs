//! The app's voice on Linux, as `mac::speech` is on a Mac: Speech Dispatcher's, which is the
//! voice the person's desktop and its screen reader speak with, as the person set it up. One
//! thing is read aloud at a time.
//!
//! Speech Dispatcher is a service of the person's own, reached through a socket and spoken with
//! in lines of text (SSIP). It is started by whoever asks for it first. All of that is done on a
//! thread of its own for each thing read, so the window never waits for it.
//!
//! A check hears nothing: with `NR_VOICE_MUTE` set the voice speaks at its lowest volume.

use std::io::{BufRead, BufReader, Error, Result, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

/// The name of the setting a check gives so that nothing is heard.
const MUTE: &str = "NR_VOICE_MUTE";
const PROGRAM: &str = "speech-dispatcher";
/// How often the service is looked for after it was started, and how many times.
const LOOK: Duration = Duration::from_millis(50);
const LOOKS: u32 = 60;

/// The events by which Speech Dispatcher says a message is over: said to its end, or cut off.
const ENDED: &str = "702";
const CANCELLED: &str = "703";

/// One thing being read aloud: its connection once the service has its words, and whether it is
/// to stop.
#[derive(Default)]
struct Reading {
    connection: Option<UnixStream>,
    stopped: bool,
}

type Shared = Arc<Mutex<Reading>>;

fn locked<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is being read aloud, if anything is.
static READS: Mutex<Option<Shared>> = Mutex::new(None);

/// Where Speech Dispatcher listens for this person's programs.
fn address() -> Option<PathBuf> {
    if let Some(named) = std::env::var("SPEECHD_ADDRESS")
        .ok()
        .filter(|it| !it.is_empty())
    {
        return named.strip_prefix("unix_socket:").map(PathBuf::from);
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|folder| !folder.is_empty())?;
    Some(Path::new(&runtime).join("speech-dispatcher/speechd.sock"))
}

/// Whether `program` is in one of the folders programs are started from.
fn is_installed(program: &str) -> bool {
    let folders = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&folders).any(|folder| folder.join(program).is_file())
}

/// A connection to Speech Dispatcher, started first where nobody has.
fn connect() -> Result<UnixStream> {
    let address = address().ok_or_else(|| Error::other("no folder for its socket"))?;
    if let Ok(connection) = UnixStream::connect(&address) {
        return Ok(connection);
    }
    // It goes on by itself, and ends by itself once nobody has spoken for a while.
    let quiet = Stdio::null;
    Command::new(PROGRAM)
        .arg("--spawn")
        .stdin(quiet())
        .stdout(quiet())
        .stderr(quiet())
        .status()?;
    let mut last = Error::other("it did not start");
    for _ in 0..LOOKS {
        match UnixStream::connect(&address) {
            Ok(connection) => return Ok(connection),
            Err(error) => last = error,
        }
        std::thread::sleep(LOOK);
    }
    Err(last)
}

/// The next line that ends an answer or an event: its three digits are followed by a space and
/// not by a hyphen, as those before it are.
fn answer(from: &mut impl BufRead) -> Result<String> {
    let mut line = String::new();
    loop {
        line.clear();
        if from.read_line(&mut line)? == 0 {
            return Err(Error::other("it closed the connection"));
        }
        if line.as_bytes().get(3) == Some(&b' ') {
            return Ok(line.trim_end().to_owned());
        }
    }
}

/// Gives the `order` and reads its answer, which begins with a 2 where it was taken.
fn order(to: &mut impl Write, from: &mut impl BufRead, order: &str) -> Result<()> {
    to.write_all(order.as_bytes())?;
    to.write_all(b"\r\n")?;
    taken(from, order)
}

/// Reads the answer to `what` was given: an error unless it was taken.
fn taken(from: &mut impl BufRead, what: &str) -> Result<()> {
    let answer = answer(from)?;
    if answer.starts_with('2') {
        Ok(())
    } else {
        Err(Error::other(format!("{answer} (to {what})")))
    }
}

/// `words` as the text of a message: a line that begins with a full stop has it doubled, since
/// one alone ends the message, as it does here.
fn message(words: &str) -> String {
    let mut text = String::with_capacity(words.len() + 8);
    for line in words.lines() {
        if line.starts_with('.') {
            text.push('.');
        }
        text.push_str(line);
        text.push_str("\r\n");
    }
    text.push_str(".\r\n");
    text
}

/// Gives the text of the message for `reading`, and lets it be cut off from here on. False when it
/// was stopped before: what is sent after `SPEAK` is read aloud, so nothing may cut in until now.
fn give(connection: &UnixStream, reading: &Mutex<Reading>, text: &str) -> Result<bool> {
    let mut reading = locked(reading);
    if reading.stopped {
        return Ok(false);
    }
    let mut to = connection;
    to.write_all(text.as_bytes())?;
    reading.connection = Some(connection.try_clone()?);
    Ok(true)
}

/// Has the service at `connection` read `words` for `reading`, and waits until they are said or
/// cut off.
fn say(connection: &UnixStream, reading: &Mutex<Reading>, words: &str) -> Result<()> {
    let mut to = connection;
    let mut from = BufReader::new(connection);
    order(
        &mut to,
        &mut from,
        "SET self CLIENT_NAME user:northroom:voice",
    )?;
    order(&mut to, &mut from, "SET self NOTIFICATION END ON")?;
    order(&mut to, &mut from, "SET self NOTIFICATION CANCEL ON")?;
    if std::env::var_os(MUTE).is_some() {
        order(&mut to, &mut from, "SET self VOLUME -100")?;
    }
    // `SPEAK` is answered before the text is given, and the text once more.
    order(&mut to, &mut from, "SPEAK")?;
    if !give(connection, reading, &message(words))? {
        return Ok(());
    }
    taken(&mut from, "the text")?;
    loop {
        let event = answer(&mut from)?;
        if event.starts_with(ENDED) || event.starts_with(CANCELLED) {
            return Ok(());
        }
    }
}

/// Reads `words` aloud, interrupting any current speech.
pub fn start_speaking(words: &str) {
    stop_speaking();
    if words.trim().is_empty() {
        return;
    }
    let reading = Shared::default();
    *locked(&READS) = Some(reading.clone());
    let words = words.to_owned();
    let started = std::thread::Builder::new()
        .name("voice".to_owned())
        .spawn(move || {
            let read = connect().and_then(|service| say(&service, &reading, &words));
            if let Err(error) = read
                && !locked(&reading).stopped
            {
                eprintln!("speech\t{error}");
            }
            let mut reads = locked(&READS);
            if reads.as_ref().is_some_and(|now| Arc::ptr_eq(now, &reading)) {
                *reads = None;
            }
            drop(reads);
            crate::wake::wake();
        });
    if started.is_err() {
        *locked(&READS) = None;
    }
}

pub fn stop_speaking() {
    let Some(reading) = locked(&READS).take() else {
        return;
    };
    let mut reading = locked(&reading);
    reading.stopped = true;
    // Only what this connection said is cut off, never a screen reader's words.
    if let Some(mut connection) = reading.connection.take() {
        let _ = connection.write_all(b"CANCEL self\r\nQUIT\r\n");
    }
}

/// Whether the computer has Speech Dispatcher, which desktops come with and a bare system does
/// not.
pub fn has_voice() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    *HAS.get_or_init(|| address().is_some_and(|address| address.exists() || is_installed(PROGRAM)))
}

/// Whether the voice is reading something aloud. The window is asked to draw again when it
/// stops (`wake`).
pub fn speaks() -> bool {
    locked(&READS).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A service that answers as Speech Dispatcher does, and gives what it was told.
    fn service(connection: UnixStream, ends: &'static str) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            let mut to = &connection;
            let mut told = String::new();
            let mut lines = BufReader::new(&connection).lines().map_while(Result::ok);
            let mut in_text = false;
            for line in &mut lines {
                told.push_str(&line);
                told.push('\n');
                let answer = match (in_text, line.as_str()) {
                    (true, ".") => format!("225-21\r\n225 OK MESSAGE QUEUED\r\n{ends}"),
                    (true, _) => continue,
                    (false, "SPEAK") => "230 OK RECEIVING DATA\r\n".to_owned(),
                    (false, _) => "208 OK CLIENT NAME SET\r\n".to_owned(),
                };
                in_text = line == "SPEAK";
                to.write_all(answer.as_bytes()).expect("answered");
            }
            told
        })
    }

    #[test]
    fn words_are_said_until_the_service_says_they_are_over() {
        let ends = "701-21\r\n701-1\r\n701 BEGIN\r\n702-21\r\n702-1\r\n702 END\r\n";
        let (ours, its) = UnixStream::pair().expect("a pair");
        let service = service(its, ends);
        let reading = Shared::default();
        say(&ours, &reading, "The tests pass.\n.gitignore is new.").expect("said");
        assert!(locked(&reading).connection.is_some(), "it can be cut off");
        drop(reading);
        drop(ours);
        let told = service.join().expect("told");
        assert!(
            told.starts_with("SET self CLIENT_NAME user:northroom:voice\n"),
            "{told}"
        );
        assert!(
            told.ends_with("SPEAK\nThe tests pass.\n..gitignore is new.\n.\n"),
            "{told}"
        );
    }

    #[test]
    fn a_message_cut_off_is_over_and_a_refusal_is_told() {
        let (ours, its) = UnixStream::pair().expect("a pair");
        let cut = service(its, "703-21\r\n703-1\r\n703 CANCELED\r\n");
        say(&ours, &Shared::default(), "Cut off.").expect("over");
        drop(ours);
        cut.join().expect("told");

        let (ours, mut its) = UnixStream::pair().expect("a pair");
        its.write_all(b"300 ERR INTERNAL\r\n").expect("answered");
        let never = || say(&ours, &Shared::default(), "Never said.");
        let refused = never().expect_err("refused").to_string();
        assert_eq!(
            refused,
            "300 ERR INTERNAL (to SET self CLIENT_NAME user:northroom:voice)"
        );
        // One that goes away is told of too, and not waited for.
        drop(its);
        assert!(never().is_err());
    }

    #[test]
    fn what_is_stopped_before_its_words_are_given_says_none_of_them() {
        let (ours, its) = UnixStream::pair().expect("a pair");
        let service = service(its, "");
        let reading = Shared::default();
        locked(&reading).stopped = true;
        say(&ours, &reading, "Never said.").expect("over");
        assert!(locked(&reading).connection.is_none());
        drop((ours, reading));
        let told = service.join().expect("told");
        assert!(told.ends_with("SPEAK\n"), "{told}");
    }
}
