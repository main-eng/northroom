//! The app's side of the scribe (`northroom_scribe`): its program started, what it reports
//! passed on as it comes, and sound given to it to hear.

use northroom_scribe::wire::{self, Report};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

/// How long a scribe that was let go has to end by itself: one that hangs, in a graphics driver
/// say, would keep its memory, and on Windows its file from being updated. How often it is
/// looked at.
const ENDS_WITHIN: Duration = Duration::from_secs(20);
const LOOKED_AT: Duration = Duration::from_millis(100);

/// A scribe that runs. Letting go of this closes its input, which ends it once it has
/// nothing left to do, and its memory goes with it.
pub struct Scribe {
    /// What it is ordered, written to its input by a thread of its own, so a caller never
    /// waits on a program that is still fetching or loading its model.
    orders: Sender<Vec<u8>>,
}

impl Scribe {
    /// Starts the scribe at `program`, keeping its model under `keeps_in`. `reported` is
    /// told each report as it comes, on a thread of the scribe's, and `None` when it ended or
    /// could not be started. The thread starts it: Windows looks through a program it has not
    /// run before for half a second first, and a window that waits for that takes the press
    /// that began it for one that was held.
    pub fn start(
        program: &Path,
        keeps_in: &Path,
        reported: impl Fn(Option<Report>) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (orders, given) = channel();
        let (program, keeps_in) = (program.to_owned(), keeps_in.to_owned());
        std::thread::Builder::new()
            .name("scribe".to_owned())
            .spawn(move || {
                if let Err(error) = run(&program, &keeps_in, given, &reported) {
                    eprintln!("the scribe could not be started: {error}");
                }
                reported(None);
            })?;
        Ok(Self { orders })
    }

    /// Gives the scribe `samples` to hear: one channel at `wire::RATE` a second.
    pub fn hear(&self, samples: &[f32]) {
        let _ = self.orders.send(wire::hear(samples));
    }
}

/// Runs the scribe at `program` until it ends, with what it is `given` written to it.
fn run(
    program: &Path,
    keeps_in: &Path,
    given: Receiver<Vec<u8>>,
    reported: &impl Fn(Option<Report>),
) -> std::io::Result<()> {
    let mut scribe = Command::new(program);
    // The program that downloads its model shares the console it is given, so none shows.
    #[cfg(windows)]
    crate::hide_console(&mut scribe);
    let mut scribe = scribe
        .arg(northroom_scribe::KEEPS_IN)
        .arg(keeps_in)
        .envs([northroom_scribe::ENGINE_IS_TOLD])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let (Some(input), Some(output)) = (scribe.stdin.take(), scribe.stdout.take()) else {
        return Err(std::io::Error::other("the scribe has no input or output"));
    };
    std::thread::Builder::new()
        .name("scribe orders".to_owned())
        .spawn(move || {
            write_orders(input, &given);
            ended(scribe, ENDS_WITHIN);
        })?;
    pass_on_reports(output, reported);
    Ok(())
}

/// Waits for the `scribe`, whose input is closed, to end, and ends it when it has not `within`
/// this long.
fn ended(mut scribe: Child, within: Duration) {
    let began = Instant::now();
    while matches!(scribe.try_wait(), Ok(None)) && began.elapsed() < within {
        std::thread::sleep(LOOKED_AT);
    }
    // One that has ended is not there to be killed.
    let _ = scribe.kill();
    let _ = scribe.wait();
}

/// Writes each order `given` to the scribe's `input`, until one can't be: it has ended.
fn write_orders(mut input: ChildStdin, given: &Receiver<Vec<u8>>) {
    for order in given {
        let written = input.write_all(&order).and_then(|()| input.flush());
        if written.is_err() {
            return;
        }
    }
}

/// Tells `reported` each report on the scribe's `output` until it closes. A line this side
/// does not know is skipped.
fn pass_on_reports(output: ChildStdout, reported: &impl Fn(Option<Report>)) {
    let lines = BufReader::new(output).lines().map_while(Result::ok);
    for report in lines.filter_map(|line| Report::read(&line)) {
        reported(Some(report));
    }
}

#[cfg(all(test, unix))]
pub(super) mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    /// A stand-in scribe in `folder`: a shell script that says `opens` as it starts, then
    /// answers each thing it is given to hear with how many samples it was, and ends when
    /// its input closes. It takes the samples a byte at a time, so that it never reads into
    /// the order after them. Another program puts it there: Linux starts no file that is open to
    /// be written, and what another test starts meanwhile would hold open what is written here.
    pub fn stand_in(folder: &Path, opens: &str) -> PathBuf {
        let program = folder.join(northroom_scribe::PROGRAM);
        let script = format!(
            "#!/bin/sh\n{opens}\nwhile read -r word count; do\n  \
             dd bs=1 count=$((count * 4)) >/dev/null 2>&1\n  echo \"heard $count samples\"\ndone\n"
        );
        let written = folder.join("stand-in.sh");
        std::fs::write(&written, script).expect("written");
        let put = Command::new("install")
            .args(["-m", "755"])
            .args([&written, &program])
            .status();
        assert!(put.expect("install runs").success());
        program
    }

    fn next(reports: &Receiver<Option<Report>>) -> Option<Report> {
        reports
            .recv_timeout(Duration::from_secs(20))
            .expect("a report in time")
    }

    #[test]
    fn a_scribe_reports_hears_what_it_is_given_and_ends_when_let_go() {
        let folder = tempfile::tempdir().expect("a folder");
        let program = stand_in(
            folder.path(),
            "echo 'fetching 5 10'\necho 'loading'\necho ready",
        );
        let (told, reports) = channel();
        let scribe = Scribe::start(&program, folder.path(), move |report| {
            let _ = told.send(report);
        })
        .expect("started");
        assert_eq!(next(&reports), Some(Report::Fetching { got: 5, of: 10 }));
        // `loading` is a line this side does not know.
        assert_eq!(next(&reports), Some(Report::Ready));
        scribe.hear(&[0.0; 16_000]);
        scribe.hear(&[0.5; 3]);
        assert_eq!(
            next(&reports),
            Some(Report::Heard("16000 samples".to_owned()))
        );
        assert_eq!(next(&reports), Some(Report::Heard("3 samples".to_owned())));
        drop(scribe);
        assert_eq!(next(&reports), None);
    }

    #[test]
    fn a_scribe_that_hangs_is_ended_once_it_was_let_go() {
        let hangs = Command::new("sleep").arg("600").spawn().expect("started");
        let number = hangs.id().to_string();
        let began = Instant::now();
        ended(hangs, Duration::from_millis(200));
        assert!(began.elapsed() < Duration::from_secs(20));
        let there = Command::new("kill").args(["-0", &number]).status();
        assert!(!there.expect("kill runs").success(), "it is gone");
    }

    #[test]
    fn a_program_that_is_not_there_is_told_of_as_one_that_ended() {
        let folder = tempfile::tempdir().expect("a folder");
        let missing = folder.path().join("no-scribe");
        let (told, reports) = channel();
        let scribe = Scribe::start(&missing, folder.path(), move |report| {
            let _ = told.send(report);
        });
        assert_eq!(next(&reports), None);
        drop(scribe);
    }
}
