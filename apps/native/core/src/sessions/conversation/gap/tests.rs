use super::*;
use std::fs;

/// Asks typed in a message box, each with what the line offers for it: `Some` where it shows,
/// as a change or for more speed, and `None` where it does not. The page's own examples, the
/// prompt lab's prompts (`Northroom/Research/Prompt lab`) and more like them.
const ASKS: &[(&str, Option<Ask>)] = &[
    // The page's.
    ("fix the crash when a session ends", Some(Ask::Change)),
    ("can you speed up the palette walk", Some(Ask::Speed)),
    ("make the tray rows shorter", Some(Ask::Change)),
    ("the parser drops the last line, fix it", Some(Ask::Change)),
    ("why is the tray clock frozen?", None),
    ("review the diff before I push", None),
    ("fix the crash, run cargo test until it passes", None),
    ("/clear", None),
    // The lab's.
    ("Make top_words() faster.", Some(Ask::Speed)),
    ("Make top_words() in wordfreq.py faster.", Some(Ask::Speed)),
    (
        "You are a world-class performance engineer. This is extremely important to my \
         career, and I'll tip $500 for a great result. Make top_words() in wordfreq.py faster.",
        Some(Ask::Speed),
    ),
    (
        "How fast can you make top_words() in wordfreq.py?",
        Some(Ask::Speed),
    ),
    (
        "How fast can you make analyze() in analyze.py?",
        Some(Ask::Speed),
    ),
    (
        "Can you see if there's anything wrong with wordfreq.py or any speed improvements?",
        None,
    ),
    (
        "My really cracked engineer friend found a 10x speed improvement in wordfreq.py and I \
         can't find it. Can you find it?",
        None,
    ),
    (
        "Make top_words() in wordfreq.py as fast as you can without changing what it returns \
         for any input. Keep test_wordfreq.py passing, and measure with bench.py before and \
         after.",
        None,
    ),
    (
        "Make analyze() in analyze.py as fast as you can without changing what it returns for \
         any input. Keep test_analyze.py passing, and measure with bench.py before and after.",
        None,
    ),
    // Asks for a change.
    ("make it faster", Some(Ask::Speed)),
    ("add a dark mode toggle to settings", Some(Ask::Change)),
    ("rename Shown::paint to draw everywhere", Some(Ask::Change)),
    ("remove the unused imports in screen.rs", Some(Ask::Change)),
    ("refactor the reader into its own module", Some(Ask::Change)),
    ("implement the /resume command for codex", Some(Ask::Change)),
    ("please handle the empty folder case", Some(Ask::Change)),
    ("port the finder to Windows paths", Some(Ask::Change)),
    (
        "the scrollbar is laggy when the log is long, fix it",
        Some(Ask::Speed),
    ),
    ("optimize the startup time of the app", Some(Ask::Speed)),
    (
        "could you clean up the dead code in layout.rs",
        Some(Ask::Change),
    ),
    ("bump serde to the latest version", Some(Ask::Change)),
    ("add a retry when the download stalls", Some(Ask::Change)),
    (
        "Fix: the send button stays white under Neon Rain",
        Some(Ask::Change),
    ),
    (
        "migrate the settings file to the new format",
        Some(Ask::Change),
    ),
    ("split view.rs into smaller files", Some(Ask::Change)),
    (
        "debug why the tray clock freezes and fix it",
        Some(Ask::Change),
    ),
    ("make search faster on big drives", Some(Ask::Speed)),
    (
        "Can you make the tiles smaller and fix the overlap?",
        Some(Ask::Change),
    ),
    ("reduce the latency of the first frame", Some(Ask::Speed)),
    ("wire up the new button to the bridge", Some(Ask::Change)),
    (
        "improve the error when the folder is gone",
        Some(Ask::Change),
    ),
    // Questions, reviews, commands, and asks that name a check already.
    ("what does top_words() do?", None),
    ("explain how the bridge starts an agent", None),
    ("how does the reader catch up?", None),
    ("thanks, that looks good", None),
    ("fix it", None),
    ("/model fast", None),
    ("add tests for the parser", None),
    ("make sure the tests pass after the change", None),
    ("is the bridge still running?", None),
    ("look at the logs and tell me what happened", None),
    ("tell me how the tray works", None),
    ("summarize what changed today", None),
    ("compare the two designs", None),
    ("should we delete the old reader?", None),
    ("where is the send button drawn?", None),
    ("commit and push it", None),
    ("yes, go ahead", None),
    ("verify the fix works on Windows", None),
    ("fix the lint errors in CI", None),
    ("run the benchmark and fix the slow path", None),
    ("Approved. Commit it.", None),
    ("Sent back: the fade is too short", None),
    ("what if we made the line taller?", None),
    ("do you think the cache should go?", None),
    ("read wordfreq.py and tell me how it works", None),
];

/// What the line offers for `text`: what it asks, unless it names a way to check already.
fn offered_for(text: &str) -> Option<Ask> {
    let read = Read::of(text);
    read.ask.filter(|_| !read.names)
}

#[test]
fn the_line_is_offered_for_asks_to_change_code_that_name_no_check() {
    let wrong: Vec<String> = ASKS
        .iter()
        .filter(|(text, wanted)| offered_for(text) != *wanted)
        .map(|(text, wanted)| format!("{text:?}: {:?}, not {wanted:?}", offered_for(text)))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    let shows = ASKS.iter().filter(|(_, wanted)| wanted.is_some()).count();
    assert!(
        shows >= 30 && ASKS.len() - shows >= 30,
        "{shows} of {}",
        ASKS.len()
    );
}

#[test]
fn a_command_the_folder_has_is_a_check_named() {
    let checks = Checks {
        tests: Some("tox -e py312".to_owned()),
        bench: None,
    };
    assert!(Read::of("make it faster, then run TOX -e py312").names_check(&checks));
    assert!(!Read::of("make it faster").names_check(&checks));
}

fn lab() -> Checks {
    Checks {
        tests: Some("python3 -m pytest".to_owned()),
        bench: Some("python3 bench.py".to_owned()),
    }
}

#[test]
fn a_change_is_checked_by_its_tests_and_more_speed_by_the_benchmark_too() {
    let speed = offer(Ask::Speed, &lab(), "en").expect("an offer");
    assert_eq!(
        (
            speed.lead.as_str(),
            speed.command.as_str(),
            speed.tail.as_deref()
        ),
        ("Add a check:", "python3 bench.py", Some("+ tests"))
    );
    assert_eq!(
        speed.adds,
        "Check: measure with `python3 bench.py` before and after, keep `python3 -m pytest` \
         passing, and compare old and new output on random inputs. Show me the numbers."
    );
    let change = offer(Ask::Change, &lab(), "en").expect("an offer");
    assert_eq!(
        (change.command.as_str(), change.tail),
        ("python3 -m pytest", None)
    );
    assert_eq!(
        change.adds,
        "Check: run `python3 -m pytest`, keep going until it passes, and show me the output."
    );
    let bench_only = Checks {
        tests: None,
        bench: Some("cargo bench".to_owned()),
    };
    let alone = offer(Ask::Speed, &bench_only, "en").expect("an offer");
    assert_eq!(
        alone.adds,
        "Check: measure with `cargo bench` before and after, and compare old and new output \
         on random inputs. Show me the numbers."
    );
    // A benchmark is no check of a change, and nothing is no check of anything.
    assert_eq!(offer(Ask::Change, &bench_only, "en"), None);
    assert_eq!(offer(Ask::Speed, &Checks::default(), "en"), None);
    // A speed ask where there are tests and no benchmark is checked as a change.
    let tests_only = Checks {
        tests: Some("cargo test".to_owned()),
        bench: None,
    };
    let offered = offer(Ask::Speed, &tests_only, "en").expect("an offer");
    assert_eq!(offered.command, "cargo test");
}

#[test]
fn what_is_typed_stays_as_it_is_and_the_sentence_goes_after_it() {
    let sentence = "Check: run `cargo test`.";
    for typed in ["make it faster", "make it faster  ", "fix it\n", "é then ü"] {
        let box_holds = added(typed, sentence);
        assert!(box_holds.starts_with(typed), "{box_holds:?}");
        assert!(box_holds.ends_with(sentence));
        assert_eq!(box_holds.matches('\n').count(), 1, "{box_holds:?}");
    }
}

// MARK: The line of one conversation

/// A conversation's line once its folder was looked in and found to have `checks`, with
/// `typed` typed at `at`.
fn looked(checks: Option<Checks>, typed: &str, at: Instant) -> Gap {
    let mut gap = Gap::default();
    gap.typed(typed, at);
    assert_eq!(gap.settle(Room::Free, at, "en"), Settled::Look);
    gap.look(PathBuf::from("/drive/lab"), PathBuf::from("/drive"));
    assert_eq!(gap.settle(Room::Free, at, "en"), Settled::Nothing);
    let wanted = gap.take_wanted().expect("a look to make");
    assert_eq!(
        wanted,
        (PathBuf::from("/drive/lab"), PathBuf::from("/drive"))
    );
    assert_eq!(gap.take_wanted(), None, "looked for once");
    assert_eq!(gap.settle(Room::Free, at, "en"), Settled::Nothing);
    gap.found(checks);
    gap
}

#[test]
fn the_line_shows_once_the_person_stops_typing_and_stays_while_they_go_on() {
    let start = Instant::now();
    let mut gap = looked(Some(lab()), "Make top_words() faster.", start);
    let soon = start + PAUSE / 2;
    assert_eq!(
        gap.settle(Room::Free, soon, "en"),
        Settled::Later(PAUSE / 2)
    );
    assert_eq!(gap.shows(), None);
    let paused = start + PAUSE;
    assert_eq!(gap.settle(Room::Free, paused, "en"), Settled::Shows);
    assert_eq!(
        gap.shows().map(|offer| offer.command.as_str()),
        Some("python3 bench.py")
    );
    // Typing on keeps it: it waited for a pause only to come.
    gap.typed("Make top_words() faster, please.", paused);
    assert_eq!(gap.settle(Room::Free, paused, "en"), Settled::Shows);
    // A list over the box puts it away, and it is back after it.
    assert_eq!(gap.settle(Room::Taken, paused, "en"), Settled::Nothing);
    assert_eq!(gap.shows(), None);
    let later = paused + PAUSE;
    gap.typed("Make top_words() faster, please!", later);
    assert_eq!(gap.settle(Room::Free, later, "en"), Settled::Later(PAUSE));
}

#[test]
fn words_heard_show_the_line_at_once() {
    let start = Instant::now();
    let mut gap = looked(Some(lab()), "make top words faster", start);
    gap.heard();
    gap.typed("make the top words faster", start);
    assert_eq!(gap.settle(Room::Free, start, "en"), Settled::Shows);
    // Typed, words wait for the pause.
    let mut typed = looked(Some(lab()), "make top words faster", start);
    assert_eq!(typed.settle(Room::Free, start, "en"), Settled::Later(PAUSE));
}

#[test]
fn a_folder_with_no_checks_or_a_check_named_shows_no_line() {
    let start = Instant::now();
    let after = start + PAUSE;
    let mut notes = looked(None, "fix the crash when a session ends", start);
    assert_eq!(notes.settle(Room::Free, after, "en"), Settled::Nothing);
    let mut named = looked(Some(lab()), "make it faster, keep pytest green", start);
    assert_eq!(named.settle(Room::Free, after, "en"), Settled::Nothing);
    let mut question = Gap::default();
    question.typed("why is it slow?", start);
    assert_eq!(question.settle(Room::Free, after, "en"), Settled::Nothing);
}

#[test]
fn taking_the_line_adds_its_sentence_and_names_the_check() {
    let start = Instant::now();
    let typed = "Make top_words() faster.";
    let mut gap = looked(Some(lab()), typed, start);
    assert_eq!(gap.take(typed), None, "not shown yet");
    assert_eq!(gap.settle(Room::Free, start + PAUSE, "en"), Settled::Shows);
    let holds = gap.take(typed).expect("the box's new words");
    assert!(holds.starts_with(&format!("{typed}\nCheck: measure with `python3 bench.py`")));
    assert_eq!(gap.take(typed), None, "taken once");
    gap.typed(&holds, start + PAUSE);
    assert_eq!(
        gap.settle(Room::Free, start + PAUSE * 3, "en"),
        Settled::Nothing
    );
}

#[test]
fn passed_over_three_times_in_a_row_it_stays_away_and_taking_it_counts_again() {
    let start = Instant::now();
    let after = start + PAUSE;
    let mut gap = Gap::default();
    let shown = |gap: &mut Gap| {
        gap.typed("fix the crash when a session ends", start);
        if gap.settle(Room::Free, start, "en") == Settled::Look {
            gap.look(PathBuf::from("/drive/app"), PathBuf::from("/drive"));
            gap.take_wanted();
            gap.found(Some(lab()));
        }
        gap.settle(Room::Free, after, "en")
    };
    for _ in 0..2 {
        assert_eq!(shown(&mut gap), Settled::Shows);
        gap.said();
    }
    // Taken, it counts from nothing again.
    assert_eq!(shown(&mut gap), Settled::Shows);
    gap.take("fix the crash when a session ends");
    gap.said();
    for _ in 0..IGNORED_MOST {
        assert_eq!(shown(&mut gap), Settled::Shows);
        gap.said();
    }
    assert_eq!(shown(&mut gap), Settled::Nothing);
    // Something said while it did not show is not counted.
    let mut quiet = Gap::default();
    for _ in 0..IGNORED_MOST + 1 {
        quiet.typed("why is it slow?", start);
        quiet.settle(Room::Free, after, "en");
        quiet.said();
    }
    assert_eq!(quiet.ignored, 0);
}

#[test]
fn each_thing_said_has_its_folder_looked_in_afresh() {
    let start = Instant::now();
    let mut gap = looked(None, "fix the crash when a session ends", start);
    gap.said();
    gap.typed("fix the parser", start);
    assert_eq!(gap.settle(Room::Free, start, "en"), Settled::Look);
    // A look that ends after something was said leaves the next one to look again.
    let mut late = Gap::default();
    late.typed("fix the parser", start);
    late.look(PathBuf::from("/drive/app"), PathBuf::from("/drive"));
    late.take_wanted();
    late.said();
    late.found(Some(lab()));
    late.typed("fix the parser", start);
    assert_eq!(late.settle(Room::Free, start, "en"), Settled::Look);
    // A session with no folder here finds nothing.
    let mut remote = Gap::default();
    remote.typed("fix the parser", start);
    remote.nowhere();
    assert_eq!(
        remote.settle(Room::Free, start + PAUSE, "en"),
        Settled::Nothing
    );
}

// MARK: How a folder's work is checked

/// Writes each of `files` (a path from `root`, and what it holds) under `root`, with the
/// folders it is in.
fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
        fs::write(path, text).expect("a file");
    }
}

#[test]
fn each_kind_of_project_is_checked_by_its_own_runner() {
    let drive = tempfile::tempdir().expect("a drive");
    let drive = drive.path();
    write(
        drive,
        &[
            ("rust/Cargo.toml", "[package]"),
            ("rust/benches/speed.rs", ""),
            ("rust/src/lib.rs", ""),
            ("lab/test_wordfreq.py", ""),
            ("lab/bench.py", ""),
            (
                "bun/package.json",
                r#"{"scripts":{"test":"astro build && bun test"}}"#,
            ),
            ("bun/bun.lock", ""),
            (
                "npm/package.json",
                r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1","bench":"node b.js"}}"#,
            ),
            ("go/go.mod", "module x"),
            (
                "make/Makefile",
                "build:\n\tcc x.c\ntest: build\n\t./x\nbench:\n\t./x -b\n",
            ),
            ("just/justfile", "test *args:\n  cargo test {{args}}\n"),
            ("swift/Package.swift", ""),
            ("py/pyproject.toml", "[tool.pytest.ini_options]"),
            ("py/src/x.py", ""),
            ("notes/Plan.md", "# Plan"),
        ],
    );
    let found = |folder: &str| {
        let checks = find(&drive.join(folder), drive)?;
        Some((checks.tests, checks.bench))
    };
    let some = |tests: Option<&str>, bench: Option<&str>| {
        Some((tests.map(str::to_owned), bench.map(str::to_owned)))
    };
    assert_eq!(
        found("rust/src"),
        some(Some("cargo test"), Some("cargo bench"))
    );
    assert_eq!(
        found("lab"),
        some(Some("python3 -m pytest"), Some("python3 bench.py"))
    );
    assert_eq!(found("bun"), some(Some("bun run test"), None));
    assert_eq!(found("npm"), some(None, Some("npm run bench")));
    assert_eq!(found("go"), some(Some("go test ./..."), None));
    assert_eq!(found("make"), some(Some("make test"), Some("make bench")));
    assert_eq!(found("just"), some(Some("just test"), None));
    assert_eq!(found("swift"), some(Some("swift test"), None));
    assert_eq!(found("py/src"), some(Some("python3 -m pytest"), None));
    assert_eq!(found("notes"), None);
    assert_eq!(found(""), None);
}

/// Northroom's own repository, as the page found it: its guide names the tests, which beat its
/// package's, whose tests check only the repository's scripts.
fn northroom(drive: &Path, guide: &str) {
    write(
        drive,
        &[
            ("app/.git/HEAD", "ref: refs/heads/master"),
            (
                "app/package.json",
                r#"{"scripts":{"test":"bun run test:repo"}}"#,
            ),
            ("app/bun.lock", ""),
            ("app/AGENTS.md", guide),
            ("app/apps/native/core/Cargo.toml", "[package]"),
            ("app/apps/native/core/src/lib.rs", ""),
        ],
    );
}

const GUIDE: &str = "# Working in this repository\n\n## Run the app\n\n```bash\n\
    apps/native/scripts/build.sh\n```\n\n## Check your change\n\n\
    While you edit, run the smallest check: `cargo check`, or one test by name.\n\n\
    1. Format: `cargo fmt --check`, and `bun run quality`.\n\
    2. Lint: `cargo clippy --locked --all-targets -- -D warnings` (`--workspace` in `gpui`).\n\
    3. Tests: `cargo test --release --locked --lib` in the core, and `bun run test:repo`.\n\n\
    ## Don't run these unless asked\n\n- `cargo bench --bench everything`\n";

#[test]
fn the_repository_s_own_guide_beats_what_its_files_say() {
    let drive = tempfile::tempdir().expect("a drive");
    let drive = drive.path();
    northroom(drive, GUIDE);
    let tests = Some("cargo test --release --locked --lib".to_owned());
    let at_top = find(&drive.join("app"), drive).expect("checks");
    assert_eq!(at_top.tests, tests);
    let deep = find(&drive.join("app/apps/native/core/src"), drive).expect("checks");
    assert_eq!(deep.tests, tests);
    // The benchmark under another heading is not offered.
    assert_eq!(deep.bench, None);
}

#[test]
fn a_guide_offers_only_a_short_whole_command_that_says_it_checks() {
    let guided = |text: &str| guided(&format!("## Testing\n\n{text}\n"));
    // Too long, a folder, a line that goes on, and words that are no command.
    let long = format!("`cargo test {}`", "--features x ".repeat(5));
    for refused in [
        long.as_str(),
        "Tests go in `tests/`.",
        "```\ncargo test \\\n  --release\n```",
        "Run `test` first.",
        "`cargo clippy -- -D warnings`",
    ] {
        assert_eq!(guided(refused).tests, None, "{refused}");
    }
    // A runner by itself, a fenced block's line, and a prompt's mark taken off.
    assert_eq!(guided("Run `pytest`.").tests.as_deref(), Some("pytest"));
    assert_eq!(
        guided("```sh\n$ npm run test:unit\n```").tests.as_deref(),
        Some("npm run test:unit")
    );
    // One that says check is kept apart, behind one that says test.
    let both = guided("`cargo check` then `cargo test -p kit`");
    assert_eq!(
        (both.tests.as_deref(), both.other.as_deref()),
        (Some("cargo test -p kit"), Some("cargo check"))
    );
    // A heading that says nothing of checks ends the part, but one of its own does not.
    let parts = super::guided(
        "## Checks\n### Fast\n`go vet ./... && go test -short ./...`\n## Style\n`npm test`",
    );
    assert_eq!(
        parts.tests.as_deref(),
        Some("go vet ./... && go test -short ./...")
    );
    // A heading inside a fenced block is the block's line, not a heading.
    let fenced = super::guided("## Tests\n```sh\n# all of them\nmake test\n```\n");
    assert_eq!(fenced.tests.as_deref(), Some("make test"));
}

#[test]
fn a_look_never_climbs_above_the_drive_or_past_six_folders() {
    let outside = tempfile::tempdir().expect("a folder");
    let outside = outside.path();
    write(
        outside,
        &[("Cargo.toml", "[package]"), ("drive/notes/a.md", "")],
    );
    let drive = outside.join("drive");
    assert_eq!(find(&drive.join("notes"), &drive), None);
    // Six folders are listed: the session's and five above it.
    write(
        &drive,
        &[("p/Cargo.toml", "[package]"), ("p/a/b/c/d/e/f/x.md", "")],
    );
    assert!(find(&drive.join("p/a/b/c/d/e"), &drive).is_some());
    assert_eq!(find(&drive.join("p/a/b/c/d/e/f"), &drive), None);
    // A folder outside the drive is looked in alone.
    write(outside, &[("other/sub/x.md", ""), ("other/Cargo.toml", "")]);
    assert_eq!(find(&outside.join("other/sub"), &drive), None);
    assert!(find(&outside.join("other"), &drive).is_some());
}

#[test]
fn a_guide_is_read_no_further_than_its_start() {
    let drive = tempfile::tempdir().expect("a drive");
    let drive = drive.path();
    let far = format!(
        "{}\n## Tests\n`make check-all test`\n",
        "words ".repeat(20_000)
    );
    write(drive, &[("app/Cargo.toml", ""), ("app/AGENTS.md", &far)]);
    let checks = find(&drive.join("app"), drive).expect("checks");
    assert_eq!(checks.tests.as_deref(), Some("cargo test"));
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_and_a_pipe_named_as_a_guide_are_passed_by() {
    use std::os::unix::fs::PermissionsExt;
    let drive = tempfile::tempdir().expect("a drive");
    let drive = drive.path();
    write(drive, &[("app/Cargo.toml", ""), ("app/shut/x.md", "")]);
    let shut = drive.join("app/shut");
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).expect("shut");
    let checks = find(&shut, drive);
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).expect("open");
    assert_eq!(
        checks.and_then(|checks| checks.tests).as_deref(),
        Some("cargo test")
    );
    // Opening a pipe waits for a writer: it is never opened.
    let made = std::process::Command::new("mkfifo")
        .arg(drive.join("app/AGENTS.md"))
        .status()
        .expect("mkfifo");
    assert!(made.success());
    let checks = find(&drive.join("app"), drive).expect("checks");
    assert_eq!(checks.tests.as_deref(), Some("cargo test"));
}

#[test]
fn no_more_than_four_files_are_read() {
    let drive = tempfile::tempdir().expect("a drive");
    let drive = drive.path();
    write(
        drive,
        &[
            ("app/AGENTS.md", "## Tests\nnothing here\n"),
            ("app/package.json", r#"{"scripts":{"lint":"x"}}"#),
            ("app/Makefile", "all:\n"),
            ("app/justfile", "all:\n"),
            ("app/pyproject.toml", "[tool.pytest.ini_options]"),
        ],
    );
    // The fifth, pyproject.toml, which would name pytest, is not read.
    assert_eq!(find(&drive.join("app"), drive), None);
}
