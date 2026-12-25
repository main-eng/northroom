//! Signing in by the agent's own program: a way of signing in that an agent would have the
//! person run in a terminal (the protocol's `terminal` way, which is all Claude's adapter
//! has) is run by the bridge instead, so the person signs in from the conversation. The
//! program opens their browser as it would from a terminal, and ends when they have signed
//! in there, or could not.

use crate::client::Runs;
use crate::registry::Listed;
use crate::start;
use std::io::{BufRead, BufReader, PipeReader, Read};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How often the program is looked at for having ended.
const LOOKS_EVERY: Duration = Duration::from_millis(100);
/// How long its last words are waited for at the most, once it has ended.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// What went wrong when the program says nothing of what did, and when the person stopped it.
const UNFINISHED: &str = "The sign-in did not finish.";
const STOPPED: &str = "The sign-in was stopped.";
/// The most letters of what it said last that are passed on.
const SAID_MOST_CHARS: usize = 300;
/// The most of a line that is read as one: a longer one, as of a program that ends none, is
/// heard in parts.
const LINE_MOST_BYTES: u64 = 4096;
/// How long a program asked to end is given to, before it is ended without being asked.
const ENDS_WITHIN: Duration = Duration::from_secs(3);

/// The agent's own program, as it is run to sign the person in.
pub(crate) struct Program {
    listed: Listed,
    keeps_in: PathBuf,
    folder: PathBuf,
    /// The one running, when one is.
    running: Option<Running>,
}

/// A program signing the person in, shared with the thread that waits for it to end.
#[derive(Clone)]
struct Running {
    child: Arc<Mutex<Child>>,
    /// The person stopped it: that, and nothing it said, is why it ended.
    stopped: Arc<AtomicBool>,
}

impl Program {
    /// The program of the agent `listed`, kept in `keeps_in`, run in `folder`.
    pub(crate) fn of(listed: &Listed, keeps_in: &Path, folder: &Path) -> Self {
        Self {
            listed: listed.clone(),
            keeps_in: keeps_in.to_owned(),
            folder: folder.to_owned(),
            running: None,
        }
    }

    /// Runs the program as `runs` has it run. `ended` is told how it ended, once: `None`
    /// when it ended well, which is the person signed in, else what went wrong, in the
    /// program's own last words when it said any. One still running is ended first.
    pub(crate) fn start(
        &mut self,
        runs: &Runs,
        ended: impl FnOnce(Option<String>) + Send + 'static,
    ) {
        self.start_heard(runs, |_| (), ended);
    }

    /// `start`, with `hears` told each line the program says while it runs, such as a code the
    /// person is to type in their browser.
    pub(crate) fn start_heard(
        &mut self,
        runs: &Runs,
        hears: impl Fn(&str) + Send + 'static,
        ended: impl FnOnce(Option<String>) + Send + 'static,
    ) {
        self.end();
        let (child, output) = match start::sign_in(&self.listed, &self.keeps_in, &self.folder, runs)
        {
            Ok(started) => started,
            Err(why) => return ended(Some(why)),
        };
        let (lines, said) = mpsc::channel();
        hear(output, lines);
        let running = Running {
            child: Arc::new(Mutex::new(child)),
            stopped: Arc::default(),
        };
        self.running = Some(running.clone());
        thread::spawn(move || ended(running.wait(&said, &hears)));
    }

    /// Ends the program, when it is running, as a terminal's Control-C would: it is asked
    /// to end, so that it ends what it started too.
    pub(crate) fn end(&mut self) {
        if let Some(running) = self.running.take() {
            running.end();
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        self.end();
    }
}

impl Running {
    /// Waits for the program to end, keeping what it `said` last. What went wrong when it
    /// did not end well.
    fn wait(&self, said: &Receiver<String>, hears: &impl Fn(&str)) -> Option<String> {
        let mut last = String::new();
        let ended_well = self.ended_well(said, hears, &mut last);
        // What it said as it ended may arrive a moment after it has, and later while a program
        // it left still holds what it speaks through.
        let until = Instant::now() + LAST_WORDS;
        while let Ok(line) = said.recv_timeout(until.saturating_duration_since(Instant::now())) {
            last = line;
        }
        match (ended_well, self.stopped.load(Ordering::SeqCst)) {
            (true, _) => None,
            (false, true) => Some(STOPPED.to_owned()),
            (false, false) if last.is_empty() => Some(UNFINISHED.to_owned()),
            (false, false) => Some(last),
        }
    }

    /// Looks at the program until it has ended, keeping the `last` thing it `said` meanwhile,
    /// each of which it `hears`. Whether it ended well.
    fn ended_well(
        &self,
        said: &Receiver<String>,
        hears: &impl Fn(&str),
        last: &mut String,
    ) -> bool {
        let mut asked = None;
        loop {
            match said.recv_timeout(LOOKS_EVERY) {
                Ok(line) => {
                    hears(&line);
                    *last = line;
                }
                Err(RecvTimeoutError::Timeout) => {}
                // It closed what it says and has not ended yet: nothing more comes.
                Err(RecvTimeoutError::Disconnected) => thread::sleep(LOOKS_EVERY),
            }
            let mut child = self.child();
            match child.try_wait() {
                Ok(None) => self.end_one_that_goes_on(&mut child, &mut asked),
                Ok(Some(status)) => return status.success(),
                Err(_) => return false,
            }
        }
    }

    /// Ends a program that goes on `ENDS_WITHIN` after it was first seen `asked` to end: the
    /// conversation waits on it, and the person stopped it.
    fn end_one_that_goes_on(&self, child: &mut Child, asked: &mut Option<Instant>) {
        if !self.stopped.load(Ordering::SeqCst) {
            return;
        }
        if asked.get_or_insert_with(Instant::now).elapsed() >= ENDS_WITHIN {
            let _ = child.kill();
        }
    }

    fn child(&self) -> std::sync::MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks the program to end, when it has not: looked at and asked under one lock, so the
    /// number it is asked by is still its own.
    fn end(&self) {
        let mut child = self.child();
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        self.stopped.store(true, Ordering::SeqCst);
        let Ok(number) = libc::pid_t::try_from(child.id()) else {
            return;
        };
        // SAFETY: `kill` takes two numbers and touches no memory. The process is this one's
        // child and has not been waited for, so the number names it and nothing else.
        unsafe {
            libc::kill(number, libc::SIGTERM);
        }
    }
}

/// Sends each line `from` the program that says something, cut to a line's length, on a
/// thread of its own, until there is no more. What it says that is no text is passed on as
/// far as it can be read, so that it goes on being heard.
fn hear(from: PipeReader, lines: Sender<String>) {
    thread::spawn(move || {
        let mut from = BufReader::new(from);
        let mut line = Vec::new();
        while let Ok(1..) = from
            .by_ref()
            .take(LINE_MOST_BYTES)
            .read_until(b'\n', &mut line)
        {
            let said: String = String::from_utf8_lossy(&line)
                .trim()
                .chars()
                .take(SAID_MOST_CHARS)
                .collect();
            line.clear();
            if !said.is_empty() && lines.send(said).is_err() {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::How;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    /// An agent whose own program, kept in `keeps_in`, is the shell `script`.
    fn program(keeps_in: &Path, script: &str) -> Program {
        let listed = Listed {
            id: "an-agent".to_owned(),
            name: "An Agent".to_owned(),
            version: "1.0.0".to_owned(),
            how: How::Program {
                archive: "https://example.com/agent.zip".to_owned(),
                sum: String::new(),
                command: "./agent".to_owned(),
            },
            arguments: vec!["--its-own".to_owned()],
            environment: Vec::new(),
        };
        let home = start::programs(keeps_in).join("an-agent").join("1.0.0");
        fs::create_dir_all(&home).expect("its folder");
        let file = home.join("agent");
        // Written by a program of its own. Were it open here, what another test starts at that
        // moment would hold it too, and Linux runs no file that is held to be written.
        let written = Command::new("/bin/sh")
            .args([
                "-c",
                r#"printf '#!/bin/sh\n%s\n' "$1" > "$0" && chmod 755 "$0""#,
            ])
            .arg(&file)
            .arg(script)
            .status()
            .expect("a shell");
        assert!(written.success(), "its program");
        Program::of(&listed, keeps_in, keeps_in)
    }

    /// How the program ended, run as `runs` has it.
    fn ended(program: &mut Program, runs: &Runs) -> Receiver<Option<String>> {
        let (ended, how) = mpsc::channel();
        program.start(runs, move |wrong| {
            let _ = ended.send(wrong);
        });
        how
    }

    const PATIENCE: Duration = Duration::from_secs(20);

    #[test]
    fn the_program_is_run_with_the_way_s_arguments_after_the_agent_s_own_and_its_environment() {
        let kept = tempfile::tempdir().expect("folder");
        // It reads nothing: a program that waited to be typed to would wait for ever.
        let script = r#"read -r typed; echo "$* $WAY_SET typed=$typed" > said; exit 0"#;
        let mut program = program(kept.path(), script);
        let runs = Runs {
            program: None,
            arguments: vec!["auth".to_owned(), "login".to_owned()],
            environment: vec![("WAY_SET".to_owned(), "yes".to_owned())],
        };
        let how = ended(&mut program, &runs);
        assert_eq!(how.recv_timeout(PATIENCE), Ok(None));
        let said = fs::read_to_string(kept.path().join("said")).expect("it ran in the folder");
        assert_eq!(said.trim(), "--its-own auth login yes typed=");
    }

    #[test]
    fn a_way_that_names_its_program_is_run_as_that_with_nothing_of_the_agent_s_before_it() {
        let kept = tempfile::tempdir().expect("folder");
        let mut program = program(kept.path(), "exit 1");
        let named = kept.path().join("named");
        fs::write(&named, "#!/bin/sh\necho \"$*\" > said\n").expect("written");
        fs::set_permissions(&named, fs::Permissions::from_mode(0o755)).expect("allowed");
        let runs = Runs {
            program: Some(named.to_string_lossy().into_owned()),
            arguments: vec!["login".to_owned()],
            environment: Vec::new(),
        };
        let how = ended(&mut program, &runs);
        assert_eq!(how.recv_timeout(PATIENCE), Ok(None));
        let said = fs::read_to_string(kept.path().join("said")).expect("it ran in the folder");
        assert_eq!(said.trim(), "login");
    }

    #[test]
    fn a_program_that_fails_says_why_in_its_last_words() {
        let kept = tempfile::tempdir().expect("folder");
        let script = "echo 'Opening browser'; echo '  Login failed: no network  ' >&2; exit 3";
        let mut program = program(kept.path(), script);
        let how = ended(&mut program, &Runs::default());
        let wrong = how.recv_timeout(PATIENCE).expect("it ended");
        assert_eq!(wrong.as_deref(), Some("Login failed: no network"));
        // One that says nothing is said not to have finished.
        let mut silent = self::program(kept.path(), "exit 1");
        let how = ended(&mut silent, &Runs::default());
        assert_eq!(how.recv_timeout(PATIENCE), Ok(Some(UNFINISHED.to_owned())));
    }

    #[test]
    fn the_last_message_can_be_on_standard_output_after_a_diagnostic() {
        let kept = tempfile::tempdir().expect("folder");
        let script = "echo 'Opening browser' >&2; printf 'Login failed: cancelled'; exit 1";
        let mut program = program(kept.path(), script);
        let how = ended(&mut program, &Runs::default());
        let wrong = how.recv_timeout(PATIENCE).expect("it ended");
        assert_eq!(wrong.as_deref(), Some("Login failed: cancelled"));
    }

    #[test]
    fn a_program_that_waits_on_the_browser_is_ended_when_the_person_stops_it() {
        let kept = tempfile::tempdir().expect("folder");
        let script = "echo 'Opening browser to sign in'; exec sleep 600";
        let mut program = program(kept.path(), script);
        let how = ended(&mut program, &Runs::default());
        // It waits: nothing ends it by itself.
        let early = how.recv_timeout(Duration::from_millis(400));
        assert_eq!(early, Err(RecvTimeoutError::Timeout));
        program.end();
        assert_eq!(how.recv_timeout(PATIENCE), Ok(Some(STOPPED.to_owned())));
        // Ended, there is nothing more to end.
        program.end();
    }

    #[test]
    fn a_program_that_will_not_end_when_asked_is_ended_anyway() {
        let kept = tempfile::tempdir().expect("folder");
        // It ignores being asked to end, and so does the `sleep` it becomes.
        let script = "trap '' TERM; echo 'Opening browser to sign in'; exec sleep 600";
        let mut program = program(kept.path(), script);
        let how = ended(&mut program, &Runs::default());
        let early = how.recv_timeout(Duration::from_millis(400));
        assert_eq!(early, Err(RecvTimeoutError::Timeout));
        program.end();
        assert_eq!(how.recv_timeout(PATIENCE), Ok(Some(STOPPED.to_owned())));
    }

    #[test]
    fn what_a_program_says_that_is_not_text_does_not_hide_its_last_words() {
        let kept = tempfile::tempdir().expect("folder");
        // A byte that is no UTF-8, then a line with no end to it, then why it failed.
        let script = "printf 'caf\\351\\n'; head -c 70000 /dev/zero | tr '\\0' 'x'; \
            echo; sleep 0.2; echo 'Login failed: no network' >&2; exit 3";
        let mut program = program(kept.path(), script);
        let how = ended(&mut program, &Runs::default());
        let wrong = how.recv_timeout(PATIENCE).expect("it ended");
        assert_eq!(wrong.as_deref(), Some("Login failed: no network"));
    }

    #[test]
    fn a_program_that_cannot_be_started_says_so() {
        let kept = tempfile::tempdir().expect("folder");
        let mut program = program(kept.path(), "exit 0");
        let file = start::programs(kept.path()).join("an-agent/1.0.0/agent");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).expect("not runnable");
        let how = ended(&mut program, &Runs::default());
        let wrong = how
            .recv_timeout(PATIENCE)
            .expect("it ended")
            .expect("badly");
        assert!(
            wrong.starts_with("An Agent could not be started to sign in"),
            "{wrong}"
        );
    }
}
