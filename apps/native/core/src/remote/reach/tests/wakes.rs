//! How soon a computer that was asleep sees what the other writes. Asleep is stood in for by a
//! process that is stopped: this same test, run a second time as the laptop. Run by name
//! (`cargo test --release --lib wakes -- --ignored --nocapture`): it is a timing run.
//! A real sleep also stops the clock the link goes by, which is why the laptop looks at the wall's
//! (`Awake`), and may end on another network, which this can't show.

use super::*;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::Receiver;

/// The pairing link the laptop is given. Set only in the process that is the laptop.
const PAIRS_WITH: &str = "NR_TEST_PAIRS_WITH";
/// How long it is stopped: less than the link outlasts, and longer.
const ASLEEP: [Duration; 6] = [
    Duration::from_secs(5),
    Duration::from_secs(5),
    Duration::from_secs(5),
    Duration::from_secs(40),
    Duration::from_secs(40),
    Duration::from_secs(40),
];

/// Says each new number it sees written in the session's terminal, once.
fn laptop(link: &str) {
    let here = tempfile::tempdir().unwrap();
    let reach = Reach::open(here.path(), "Laptop".to_owned(), quiet());
    assert!(reach.pair(link));
    let seen = connected(&reach);
    let terminal = reach.show(&seen.key, "s1", view(), palette()).unwrap();
    let mut said = 0;
    while said < ASLEEP.len() {
        if terminal.transcript().contains(&format!("woke{said};")) {
            println!("saw {said}");
            std::io::stdout().flush().unwrap();
            said += 1;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn signal(name: &str, process: u32) {
    let sent = Command::new("/bin/kill")
        .args([name, &process.to_string()])
        .status();
    assert!(sent.unwrap().success());
}

#[ignore = "a timing run of two minutes, by name"]
#[test]
fn a_laptop_that_slept_is_back() {
    if let Ok(link) = std::env::var(PAIRS_WITH) {
        return laptop(&link);
    }
    let there = tempfile::tempdir().unwrap();
    let desk = OneTerminal::default();
    let named = "Desktop".to_owned();
    let link = Link::start(there.path(), Relays::None, named, desk.clone()).unwrap();
    let name = "remote::reach::tests::wakes::a_laptop_that_slept_is_back";
    let mut laptop = Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--ignored", "--nocapture"])
        .env(PAIRS_WITH, local(&link.invite().unwrap()))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    found("the laptop shows the session", || {
        (!desk.fitted.relock().is_empty()).then_some(())
    });
    let (tell, hears) = std::sync::mpsc::channel();
    let says = BufReader::new(laptop.stdout.take().unwrap());
    std::thread::spawn(move || {
        for line in says.lines().map_while(Result::ok) {
            if line.contains("saw ") {
                let _ = tell.send(Instant::now());
            }
        }
    });
    for (time, asleep) in ASLEEP.into_iter().enumerate() {
        std::thread::sleep(Duration::from_secs(1));
        signal("-STOP", laptop.id());
        std::thread::sleep(asleep);
        signal("-CONT", laptop.id());
        let took = back_in(&desk, &hears, &format!("woke{time};"));
        println!(
            "asleep {:2} s: back in {} ms",
            asleep.as_secs(),
            took.as_millis()
        );
    }
    assert!(laptop.wait().unwrap().success());
}

/// How long the laptop, awake from now on, takes to show `word`, which `desk` keeps writing.
fn back_in(desk: &OneTerminal, hears: &Receiver<Instant>, word: &str) -> Duration {
    let woke = Instant::now();
    loop {
        assert!(woke.elapsed() < WAIT, "it never came back");
        desk.writes(word.as_bytes());
        if let Ok(saw) = hears.recv_timeout(Duration::from_millis(2)) {
            return saw - woke;
        }
    }
}
