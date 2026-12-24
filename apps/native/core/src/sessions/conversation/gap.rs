//! The gap check (ADR-0020): one quiet line over a conversation's message box that offers to
//! say how the agent will know its change is done. It shows for an ask to change code that
//! names no way to check it, in a folder that has tests or a benchmark, once the person stops
//! typing; a press on it, or Tab, adds one sentence to the end of what is typed, and nothing
//! else of what is typed changes.
//!
//! It is plain rules on the words in the box (`asks`) and a look at a few files of the
//! session's folder (`find`): no model, no network, no index and nothing kept (ADR-0002,
//! ADR-0025). The look is made on the conversations' reading thread, never the one that draws
//! (`screen`), with at most `FOLDERS_MOST` folders listed and `FILES_MOST` small files read.

use super::commands;
use crate::strings::{self, key};
use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long the person stops typing before the line shows.
pub const PAUSE: Duration = Duration::from_millis(600);
/// The fewest words an ask has: "make it faster".
const WORDS_LEAST: usize = 3;
/// How many times in a row something is said while the line shows before it stays away for
/// the conversation.
const IGNORED_MOST: usize = 3;
/// The most folders listed, from the session's up, and of the entries of each that are read.
const FOLDERS_MOST: usize = 6;
const ENTRIES_MOST: usize = 10_000;
/// The most files read in one look, and of each.
const FILES_MOST: usize = 4;
const FILE_BYTES_MOST: u64 = 64 * 1024;
/// The longest command a repository's own guide may offer, in letters.
const COMMAND_LONGEST: usize = 60;

// MARK: What an ask asks

/// What an ask in the message box asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// A change to the code.
    Change,
    /// The code made faster, which a benchmark checks.
    Speed,
}

/// Words that ask for the code to change.
const CHANGES: &[&str] = &[
    "fix",
    "fixes",
    "fixed",
    "fixing",
    "implement",
    "refactor",
    "rewrite",
    "optimize",
    "optimise",
    "faster",
    "rename",
    "remove",
    "delete",
    "change",
    "update",
    "replace",
    "port",
    "migrate",
    "wire",
    "support",
    "handle",
    "cleanup",
    "simplify",
    "extract",
    "split",
    "bump",
    "upgrade",
    "convert",
    "debug",
    "patch",
    "add",
    "build",
    "make",
    "improve",
    "reduce",
];
/// Two words that ask for it together.
const CHANGES_TWO: &[(&str, &str)] = &[("speed", "up"), ("hook", "up"), ("clean", "up")];
/// Words that ask for the code to be faster.
const SPEEDS: &[&str] = &[
    "fast",
    "faster",
    "speed",
    "speedup",
    "slow",
    "slower",
    "slowness",
    "perf",
    "performance",
    "optimize",
    "optimise",
    "latency",
    "throughput",
    "fps",
    "lag",
    "laggy",
    "quicker",
];
/// Words a question begins with, and two that begin one together.
const QUESTIONS: &[&str] = &[
    "why",
    "what",
    "how",
    "where",
    "when",
    "who",
    "which",
    "is",
    "are",
    "was",
    "does",
    "do",
    "did",
    "should",
    "explain",
    "describe",
    "summarize",
    "summarise",
    "review",
    "research",
    "compare",
    "read",
    "investigate",
];
const QUESTIONS_TWO: &[(&str, &str)] = &[
    ("tell", "me"),
    ("show", "me"),
    ("look", "at"),
    ("look", "into"),
    ("find", "out"),
];
/// Words that ask for something to be done, which makes a question an ask.
const ASKING: &[(&str, &str)] = &[
    ("can", "you"),
    ("could", "you"),
    ("would", "you"),
    ("will", "you"),
];
const PLEASE: &str = "please";
/// Words that name a way to check the change.
const CHECKS: &[&str] = &[
    "test",
    "tests",
    "testing",
    "tested",
    "bench",
    "benches",
    "benchmark",
    "benchmarks",
    "pass",
    "passes",
    "passing",
    "passed",
    "verify",
    "verified",
    "measure",
    "measured",
    "assert",
    "pytest",
    "jest",
    "vitest",
    "clippy",
    "lint",
    "linter",
    "typecheck",
    "tsc",
    "ci",
];

/// The words of `text`, in small letters: what is between anything that is not a letter or a
/// digit, so `top_words()` is two words and `bench.py` begins with `bench`.
fn words(text: &str) -> Vec<String> {
    text.split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether `words` hold one of `one`, or two of `two` side by side.
fn holds(words: &[String], one: &[&str], two: &[(&str, &str)]) -> bool {
    let alone = words.iter().any(|word| one.contains(&word.as_str()));
    alone
        || words
            .windows(2)
            .any(|pair| two.contains(&(pair[0].as_str(), pair[1].as_str())))
}

/// Whether `words` begin as a question does.
fn questions(words: &[String]) -> bool {
    let first = |count: usize| words.get(..count).unwrap_or_default();
    holds(first(1), QUESTIONS, &[]) || holds(first(2), &[], QUESTIONS_TWO)
}

/// What the ask `text` asks for: `None` for a command, a question that asks for nothing to be
/// done, words that ask for no change, and fewer than `WORDS_LEAST` words. A question with
/// "can you" or "please" in it asks for something to be done.
pub fn asks(text: &str) -> Option<Ask> {
    let text = text.trim();
    let short = text.split_whitespace().count() < WORDS_LEAST;
    if short || text.starts_with(commands::BEGINS) {
        return None;
    }
    let words = words(text);
    let asked = holds(&words, &[PLEASE], ASKING);
    if questions(&words) && !asked {
        return None;
    }
    if !holds(&words, CHANGES, CHANGES_TWO) {
        return None;
    }
    match holds(&words, SPEEDS, &[]) {
        true => Some(Ask::Speed),
        false => Some(Ask::Change),
    }
}

/// What the word rules read in what is typed in the box, as it last changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Read {
    ask: Option<Ask>,
    /// It names a way to check in words (`CHECKS`).
    names: bool,
    /// It in small letters, which a command the folder has is looked for in.
    small: String,
}

impl Read {
    fn of(text: &str) -> Self {
        Self {
            ask: asks(text),
            names: holds(&words(text), CHECKS, &[]),
            small: text.to_lowercase(),
        }
    }

    /// Whether it names a way to check: in words, or by a command of `checks`.
    fn names_check(&self, checks: &Checks) -> bool {
        let named = |command: &str| self.small.contains(&command.to_lowercase());
        self.names || checks.commands().any(named)
    }
}

// MARK: What the line offers

/// The line over the message box, and what a press on it adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The words the line begins with, the command after them in the code face, and the words
    /// that follow that, when any do.
    pub lead: String,
    pub command: String,
    pub tail: Option<String>,
    /// The sentence a press adds, on a line of its own after what is typed.
    pub adds: String,
}

/// What the line offers for `ask` in a folder with `checks`, in `language`: for a change, a
/// run of the tests until they pass; for more speed, the benchmark before and after, with the
/// tests kept passing when there are any. `None` where the folder has nothing for it: a
/// benchmark alone is no check of a change.
pub fn offer(ask: Ask, checks: &Checks, language: &str) -> Option<Offer> {
    let lead = strings::text(language, key::SESSIONS_GAP_LINE).to_owned();
    let (command, tail, adds) = match (ask, &checks.bench, &checks.tests) {
        (Ask::Speed, Some(bench), Some(tests)) => (
            bench,
            Some(strings::text(language, key::SESSIONS_GAP_AND_TESTS).to_owned()),
            strings::format(
                language,
                key::SESSIONS_GAP_SPEED,
                &[("bench", bench), ("tests", tests)],
            ),
        ),
        (Ask::Speed, Some(bench), None) => (
            bench,
            None,
            strings::format(language, key::SESSIONS_GAP_SPEED_ALONE, &[("bench", bench)]),
        ),
        (Ask::Change | Ask::Speed, _, Some(tests)) => (
            tests,
            None,
            strings::format(language, key::SESSIONS_GAP_TESTS, &[("tests", tests)]),
        ),
        (Ask::Change, Some(_), None) | (Ask::Change | Ask::Speed, None, None) => return None,
    };
    Some(Offer {
        lead,
        command: command.clone(),
        tail,
        adds,
    })
}

/// What the box holds once `sentence` is added to `typed`: all of `typed` as it is, then the
/// sentence on a line of its own.
fn added(typed: &str, sentence: &str) -> String {
    let apart = match typed.is_empty() || typed.ends_with('\n') {
        true => "",
        false => "\n",
    };
    format!("{typed}{apart}{sentence}")
}

// MARK: The line of one conversation

/// What the shell shows over the message box that the core does not decide: the list the
/// button at the box's left opens (`commands`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    Nothing,
    List,
}

/// What else is over the message box, which the line gives way to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// Nothing: the line may show.
    Free,
    /// A list over the box (commands, files, what the agent asks), or a receipt being sent
    /// back: the line does not show.
    Taken,
}

/// What the line does now (`Gap::settle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    /// It does not show.
    Nothing,
    /// It does not show yet: the session's folder is to be looked in for its checks
    /// (`Gap::look`).
    Look,
    /// It does not show yet: it shows after this long, once the person has stopped typing.
    Later(Duration),
    /// It shows (`Gap::shows`).
    Shows,
}

/// Where the checks of the session's folder are, for what is typed now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Looked {
    /// Not looked for.
    #[default]
    Not,
    /// For the reading thread to look for: from the session's folder, never above the folder
    /// that holds the drive.
    Wanted { folder: PathBuf, ceiling: PathBuf },
    /// Being looked for.
    Looking,
    /// Looked for: what was found, if anything.
    Found(Option<Checks>),
}

/// The line of one conversation, kept in memory only.
#[derive(Clone, Debug, Default)]
pub struct Gap {
    read: Read,
    /// Looked for once for each thing said: again for the next, so tests added meanwhile count.
    looked: Looked,
    /// When the line may first show for what is typed: a pause after it last changed.
    ready_at: Option<Instant>,
    /// Words heard are on their way into the box (ADR-0022): the line shows for them at once.
    heard: bool,
    /// How many times in a row something was said while the line showed.
    ignored: usize,
    /// The line, as last settled, while it shows.
    shows: Option<Offer>,
}

impl Gap {
    /// What is typed in the box changed to `typed` at `now`. The line first shows a pause
    /// after it last changed, or at once for words heard; once showing, typing keeps it.
    pub fn typed(&mut self, typed: &str, now: Instant) {
        self.read = Read::of(typed);
        let wait = match std::mem::take(&mut self.heard) {
            true => Duration::ZERO,
            false => PAUSE,
        };
        if self.shows.is_none() {
            self.ready_at = Some(now + wait);
        }
    }

    /// Words heard are about to be put in the box.
    pub fn heard(&mut self) {
        self.heard = true;
    }

    /// Settles what the line does at `now`, with `room` over the box, in `language`.
    pub fn settle(&mut self, room: Room, now: Instant, language: &str) -> Settled {
        self.shows = None;
        let ask = self.read.ask.filter(|_| room == Room::Free);
        let Some(ask) = ask.filter(|_| self.ignored < IGNORED_MOST) else {
            return Settled::Nothing;
        };
        let checks = match &self.looked {
            Looked::Not => return Settled::Look,
            Looked::Found(Some(checks)) => checks,
            Looked::Wanted { .. } | Looked::Looking | Looked::Found(None) => {
                return Settled::Nothing
            }
        };
        if self.read.names_check(checks) {
            return Settled::Nothing;
        }
        let Some(offer) = offer(ask, checks, language) else {
            return Settled::Nothing;
        };
        let wait = self
            .ready_at
            .map(|ready| ready.saturating_duration_since(now));
        if let Some(wait) = wait.filter(|wait| !wait.is_zero()) {
            return Settled::Later(wait);
        }
        self.shows = Some(offer);
        Settled::Shows
    }

    /// The line as last settled, while it shows.
    pub fn shows(&self) -> Option<&Offer> {
        self.shows.as_ref()
    }

    /// The person took the line: what the box holds then, `typed` with its sentence added.
    /// `None` while it does not show.
    pub fn take(&mut self, typed: &str) -> Option<String> {
        let offer = self.shows.take()?;
        self.ignored = 0;
        Some(added(typed, &offer.adds))
    }

    /// What was typed was said. When the line showed, it was passed over once more; the next
    /// thing typed is read, and its folder looked in, afresh.
    pub fn said(&mut self) {
        let passed_over = usize::from(self.shows.is_some());
        *self = Self {
            ignored: self.ignored + passed_over,
            ..Self::default()
        };
    }

    /// The checks are to be looked for from `folder`, never above `ceiling`.
    pub fn look(&mut self, folder: PathBuf, ceiling: PathBuf) {
        if self.looked == Looked::Not {
            self.looked = Looked::Wanted { folder, ceiling };
        }
    }

    /// The session has no folder on this computer to look in: nothing is found.
    pub fn nowhere(&mut self) {
        self.looked = Looked::Found(None);
    }

    /// Where the reading thread is to look, once: the folder and the one it never climbs
    /// above.
    pub fn take_wanted(&mut self) -> Option<(PathBuf, PathBuf)> {
        let Looked::Wanted { folder, ceiling } = &self.looked else {
            return None;
        };
        let wanted = (folder.clone(), ceiling.clone());
        self.looked = Looked::Looking;
        Some(wanted)
    }

    /// The reading thread found `checks`, unless something was said since it began to look:
    /// the next thing typed is looked for afresh.
    pub fn found(&mut self, checks: Option<Checks>) {
        if self.looked == Looked::Looking {
            self.looked = Looked::Found(checks);
        }
    }
}

// MARK: How a folder's work is checked

/// The commands that check a folder's work: what runs its tests, and its benchmark. A look
/// finds one of them at least.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Checks {
    pub tests: Option<String>,
    pub bench: Option<String>,
}

impl Checks {
    /// These, unless there are none.
    pub fn any(self) -> Option<Self> {
        (self.tests.is_some() || self.bench.is_some()).then_some(self)
    }

    /// These, with what `other` has where these have nothing.
    fn or(self, other: Checks) -> Checks {
        Checks {
            tests: self.tests.or(other.tests),
            bench: self.bench.or(other.bench),
        }
    }

    fn whole(&self) -> bool {
        self.tests.is_some() && self.bench.is_some()
    }

    fn commands(&self) -> impl Iterator<Item = &str> {
        self.tests.iter().chain(&self.bench).map(String::as_str)
    }
}

/// The files that make a folder a project's: what builds it or runs its tests.
const MARKERS: &[&str] = &[
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "setup.py",
    "pytest.ini",
    "go.mod",
    "Makefile",
    "makefile",
    "justfile",
    "Justfile",
    "Package.swift",
    GIT,
];
/// Git's folder: no guide above it is the repository's.
const GIT: &str = ".git";
/// A repository's own guide for agents.
const GUIDES: &[&str] = &["AGENTS.md", "CLAUDE.md"];
/// A benchmark's file, and the command that runs it.
const BENCHES: &[(&str, &str)] = &[
    ("bench.py", "python3 bench.py"),
    ("benchmark.py", "python3 benchmark.py"),
    ("bench.js", "node bench.js"),
    ("bench.mjs", "node bench.mjs"),
];
/// The endings of a script a JavaScript test is in.
const SCRIPTS: &[&str] = &[".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx"];
/// What npm writes as the test of a package with none.
const NO_TEST: &str = "no test specified";

/// The names in a folder.
type Names = BTreeSet<String>;

/// Whether `name` is a file of tests or a benchmark, which makes its folder a project's.
fn tests_or_bench(name: &str) -> bool {
    let python = (name.starts_with("test_") && name.ends_with(".py")) || name.ends_with("_test.py");
    let script = [".test.", ".spec."].iter().any(|mark| name.contains(mark))
        && SCRIPTS.iter().any(|ending| name.ends_with(ending));
    python || script || name.ends_with("_test.go") || BENCHES.iter().any(|(file, _)| *file == name)
}

/// The names in `folder`: the first `ENTRIES_MOST`, and none of one that can't be read.
fn names_in(folder: &Path) -> Names {
    let Ok(read) = std::fs::read_dir(folder) else {
        return Names::new();
    };
    read.filter_map(Result::ok)
        .take(ENTRIES_MOST)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

/// What climbing from the session's folder found: the nearest project's folder with its names,
/// and the nearest guide.
#[derive(Default)]
struct Climbed {
    project: Option<(PathBuf, Names)>,
    guide: Option<PathBuf>,
}

impl Climbed {
    /// Takes in `folder`, which holds `names`. True when nothing above it is wanted: a project
    /// and a guide are found, or it is a repository's top.
    fn take(&mut self, folder: &Path, names: &Names) -> bool {
        let marked = MARKERS.iter().any(|marker| names.contains(*marker))
            || names.iter().any(|name| tests_or_bench(name));
        if self.project.is_none() && marked {
            self.project = Some((folder.to_path_buf(), names.clone()));
        }
        if self.guide.is_none() {
            let guide = GUIDES.iter().find(|guide| names.contains(**guide));
            self.guide = guide.map(|guide| folder.join(guide));
        }
        names.contains(GIT) || (self.project.is_some() && self.guide.is_some())
    }
}

/// Climbs from `folder` to the nearest project, and on to its repository's guide, listing at
/// most `FOLDERS_MOST` folders and never one above `ceiling`; from a folder outside `ceiling`,
/// only that folder.
fn climb(folder: &Path, ceiling: &Path) -> Climbed {
    let mut climbed = Climbed::default();
    let mut here = folder;
    for _ in 0..FOLDERS_MOST {
        let ends = climbed.take(here, &names_in(here));
        if ends || here == ceiling || !here.starts_with(ceiling) {
            break;
        }
        let Some(up) = here.parent() else {
            break;
        };
        here = up;
    }
    climbed
}

/// The files a look may still read.
struct Reads(usize);

impl Reads {
    /// The start of the plain file at `path` (`read_small`), while files may still be read.
    fn read(&mut self, path: &Path) -> Option<String> {
        self.0 = self.0.checked_sub(1)?;
        read_small(path)
    }
}

/// The first `FILE_BYTES_MOST` of the plain file at `path`, as text. A pipe, a device or a
/// folder is never opened: opening a pipe waits for a writer that may never come.
fn read_small(path: &Path) -> Option<String> {
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(FILE_BYTES_MOST).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The commands that check the work of the session's `folder`, never looking above `ceiling`
/// (`climb`): those the repository's own guide gives for its tests and benchmark, else those
/// the project's files say, else the guide's other checks. `None` where there are none, as in
/// a folder of notes.
pub fn find(folder: &Path, ceiling: &Path) -> Option<Checks> {
    let climbed = climb(folder, ceiling);
    let (root, names) = climbed.project?;
    let mut reads = Reads(FILES_MOST);
    let guided = climbed
        .guide
        .and_then(|guide| reads.read(&guide))
        .map_or_else(Guided::default, |text| guided(&text));
    let own = Checks {
        tests: guided.tests,
        bench: guided.bench,
    };
    let others = Checks {
        tests: guided.other,
        bench: None,
    };
    own.or(marked(&root, &names, &mut reads)).or(others).any()
}

/// What looks at a project's files for its checks.
type Finder = fn(&Path, &Names, &mut Reads) -> Checks;

/// The checks a project's files in `root`, which holds `names`, say, reading a file only
/// where it is wanted, the first kind of project first.
fn marked(root: &Path, names: &Names, reads: &mut Reads) -> Checks {
    let finders: [Finder; 7] = [cargo, node, make, just, python, go_or_swift, bench_file];
    finders.iter().fold(Checks::default(), |found, finder| {
        if found.whole() {
            return found;
        }
        found.or(finder(root, names, reads))
    })
}

fn cargo(_: &Path, names: &Names, _: &mut Reads) -> Checks {
    if !names.contains("Cargo.toml") {
        return Checks::default();
    }
    Checks {
        tests: Some("cargo test".to_owned()),
        bench: names.contains("benches").then(|| "cargo bench".to_owned()),
    }
}

/// A package's scripts, run by the runner its lockfile names: `bun run test` runs the script
/// where `bun test` would run bun's own runner instead.
fn node(root: &Path, names: &Names, reads: &mut Reads) -> Checks {
    if !names.contains("package.json") {
        return Checks::default();
    }
    let Some(text) = reads.read(&root.join("package.json")) else {
        return Checks::default();
    };
    let package: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let script = |name: &str| package["scripts"][name].as_str().map(str::to_owned);
    let locked = |lockfile: &str| names.contains(lockfile);
    let (test, run) = if locked("bun.lock") || locked("bun.lockb") {
        ("bun run test", "bun run")
    } else if locked("pnpm-lock.yaml") {
        ("pnpm test", "pnpm run")
    } else if locked("yarn.lock") {
        ("yarn test", "yarn run")
    } else {
        ("npm test", "npm run")
    };
    let tests = script("test").filter(|script| !script.contains(NO_TEST));
    Checks {
        tests: tests.map(|_| test.to_owned()),
        bench: script("bench").map(|_| format!("{run} bench")),
    }
}

/// The targets named `test` and `bench` in a Makefile.
fn make(root: &Path, names: &Names, reads: &mut Reads) -> Checks {
    let Some(file) = ["Makefile", "makefile"]
        .into_iter()
        .find(|file| names.contains(*file))
    else {
        return Checks::default();
    };
    let text = reads.read(&root.join(file)).unwrap_or_default();
    let has = |target: &str| {
        text.lines()
            .any(|line| line.starts_with(&format!("{target}:")))
    };
    Checks {
        tests: has("test").then(|| "make test".to_owned()),
        bench: has("bench").then(|| "make bench".to_owned()),
    }
}

/// The recipes named `test` and `bench` in a justfile.
fn just(root: &Path, names: &Names, reads: &mut Reads) -> Checks {
    let Some(file) = ["justfile", "Justfile"]
        .into_iter()
        .find(|file| names.contains(*file))
    else {
        return Checks::default();
    };
    let text = reads.read(&root.join(file)).unwrap_or_default();
    let has = |recipe: &str| {
        text.lines().any(|line| {
            let rest = line.strip_prefix(recipe);
            rest.is_some_and(|rest| rest.starts_with([':', ' ']))
        })
    };
    Checks {
        tests: has("test").then(|| "just test".to_owned()),
        bench: has("bench").then(|| "just bench".to_owned()),
    }
}

/// pytest, for a folder with test files, its settings, or a tests folder in a Python project.
fn python(root: &Path, names: &Names, reads: &mut Reads) -> Checks {
    let files = names
        .iter()
        .any(|name| tests_or_bench(name) && name.ends_with(".py") && name.contains("test"));
    let packaged = names.contains("pyproject.toml") || names.contains("setup.py");
    let set = |reads: &mut Reads| {
        names.contains("pytest.ini")
            || (names.contains("pyproject.toml")
                && reads
                    .read(&root.join("pyproject.toml"))
                    .is_some_and(|text| text.contains("pytest")))
    };
    // The settings are read only where nothing else said so.
    let tests = files || (names.contains("tests") && packaged) || set(reads);
    Checks {
        tests: tests.then(|| "python3 -m pytest".to_owned()),
        bench: None,
    }
}

fn go_or_swift(_: &Path, names: &Names, _: &mut Reads) -> Checks {
    let tests = if names.contains("go.mod") {
        Some("go test ./...")
    } else if names.contains("Package.swift") {
        Some("swift test")
    } else {
        None
    };
    Checks {
        tests: tests.map(str::to_owned),
        bench: None,
    }
}

fn bench_file(_: &Path, names: &Names, _: &mut Reads) -> Checks {
    let bench = BENCHES.iter().find(|(file, _)| names.contains(*file));
    Checks {
        tests: None,
        bench: bench.map(|(_, command)| (*command).to_owned()),
    }
}

// MARK: A repository's own guide

/// What a repository's guide offers to check its work with: a command that says test, one
/// that says bench, and one that says check or lint.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Guided {
    tests: Option<String>,
    bench: Option<String>,
    other: Option<String>,
}

impl Guided {
    /// Takes in `command`, when it is one to offer: one line of `COMMAND_LONGEST` letters or
    /// fewer that says test, check, lint or bench, and that is a program with what it is given
    /// or a test runner by itself. The first of each kind is kept.
    fn take(&mut self, command: &str) {
        let command = command.trim();
        let small = command.to_lowercase();
        let says = |word: &str| small.contains(word);
        let runner = ["pytest", "tox", "nox", "jest", "vitest"].contains(&small.as_str());
        // A line that ends with a backslash goes on in the next: it is no whole command.
        let shaped = command.chars().count() <= COMMAND_LONGEST
            && (command.contains(' ') || runner)
            && !command.ends_with(['/', '\\']);
        let slot = if !shaped {
            None
        } else if says("bench") {
            Some(&mut self.bench)
        } else if says("test") {
            Some(&mut self.tests)
        } else if says("check") || says("lint") {
            Some(&mut self.other)
        } else {
            None
        };
        if let Some(slot) = slot {
            slot.get_or_insert_with(|| command.to_owned());
        }
    }
}

/// The commands the guide `text` gives under its headings that say check, test or verify.
fn guided(text: &str) -> Guided {
    let mut section = Section::default();
    let mut guided = Guided::default();
    for line in text.lines() {
        for command in section.commands(line) {
            guided.take(command);
        }
    }
    guided
}

/// Where a guide is read: in a fenced block or not, and under a heading that says check, test
/// or verify, by the heading's level.
#[derive(Default)]
struct Section {
    fenced: bool,
    level: Option<usize>,
}

impl Section {
    /// The commands `line` gives, read here: each line of a fenced block, and each code span,
    /// under a heading that says check. A heading starts such a part, or ends it, unless it is
    /// one of the part's own.
    fn commands<'a>(&mut self, line: &'a str) -> Vec<&'a str> {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            self.fenced = !self.fenced;
            return Vec::new();
        }
        let checking = self.level.is_some();
        if self.fenced {
            let command = trimmed.strip_prefix("$ ").unwrap_or(trimmed);
            return checking.then_some(command).into_iter().collect();
        }
        if let Some((level, title)) = heading(trimmed) {
            let inside = self.level.is_some_and(|at| level > at);
            if !inside {
                self.level = says_check(title).then_some(level);
            }
            return Vec::new();
        }
        match checking {
            true => line.split('`').skip(1).step_by(2).collect(),
            false => Vec::new(),
        }
    }
}

/// The level and words of the Markdown heading `line` is, if it is one.
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|letter| *letter == '#').count();
    let title = line[level..].strip_prefix(' ')?;
    (1..=6).contains(&level).then_some((level, title))
}

fn says_check(title: &str) -> bool {
    let title = title.to_lowercase();
    ["check", "test", "verif"]
        .iter()
        .any(|word| title.contains(word))
}

#[cfg(test)]
mod tests;
