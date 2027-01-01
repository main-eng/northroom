//! Starting an agent at the version the registry says: its own program, downloaded once and
//! checked against the sum the registry gives, or its package, fetched and run by Node's
//! runner. The agent is a child of the bridge and speaks the protocol on its standard input
//! and output; what it logs goes to the session's terminal. Which version of it is started,
//! and when another is fetched, is `ready`'s to say.
//!
//! The registry and the programs are fetched with `curl` and unpacked with `unzip` or `tar`,
//! which macOS and Windows have and most Linux systems do (a new Ubuntu has no `curl`, and is
//! told so; Windows' `tar` opens a zip too): the
//! bridge links no network library of its own. On a computer with
//! no Node, a Node package is run by one the bridge fetches too (`node`).

use crate::client::Runs;
use crate::node;
use crate::programs::{of_the_system, on_path, on_path_whole};
use crate::registry::{self, How, Listed};
use crate::settled;
use crate::voice;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

/// The registry as last fetched, and how long it is used before it is fetched again.
const REGISTRY_FILE: &str = "registry.json";
const REGISTRY_FRESH: Duration = Duration::from_secs(6 * 60 * 60);
/// The longest the registry's fetch may take, in seconds.
const REGISTRY_PATIENCE: &str = "10";
/// How long an agent that is told no more has to end by itself, before it is ended.
const ENDS_WITHIN: Duration = Duration::from_millis(1500);
/// The folder the agents' own programs are kept in, inside the one the bridge keeps its files
/// in, each under its agent and version.
const PROGRAMS: &str = "programs";
/// What follows a version in the name of the folder a bridge fetches it into, before its
/// process's id.
pub(crate) const FETCHING: &str = ".fetching-";
/// Names the installed Claude Code to the Claude agent, which then runs that one, signed in
/// as the person is, in place of one of its own.
const CLAUDE_AGENT: &str = "claude-acp";
const CLAUDE_VARIABLE: &str = "CLAUDE_CODE_EXECUTABLE";
const CLAUDE_PROGRAM: &str = "claude";
/// What has the Claude agent run Claude Code to say whether the person is signed in.
const CLAUDE_STATUS: [&str; 3] = ["--cli", "auth", "status"];
/// How long it has to answer. A Mac looks a program over the first time it runs, which takes a while.
const STATUS_WITHIN: Duration = Duration::from_secs(30);

/// What the app sets in a session so that an agent's own terminal program reports its
/// activity and its conversation to the terminal (the app's hooks do nothing without it).
/// An agent the bridge runs must not: the bridge reports for it, and the conversation the app
/// reads is the bridge's, not the one the agent names.
const REPORTS_TO_TERMINAL: &str = "NORTHROOM_TERMINAL";

/// What has the app's hook say one thing for an agent the bridge runs: what the agent left
/// running in the background as its turn ended, which the agent does not tell the bridge.
const REPORTS_JOBS: &str = "NORTHROOM_JOBS";

/// The registry fetched and kept in `keeps_in`.
pub(crate) fn fetched_registry(keeps_in: &Path) -> Result<Value, String> {
    let kept = keeps_in.join(REGISTRY_FILE);
    // Several sessions can refresh at launch. A shared temporary file could be
    // renamed by one bridge while another curl was still writing through it.
    let fetched = keeps_in.join(format!("{REGISTRY_FILE}.{}.new", std::process::id()));
    let got = fetch(registry::ADDRESS, &fetched, Some(REGISTRY_PATIENCE))
        .and_then(|()| read(&fetched).ok_or_else(|| "it is not JSON".to_owned()));
    if got.is_err() || fs::rename(&fetched, &kept).is_err() {
        let _ = fs::remove_file(&fetched);
    }
    got.map_err(|why| format!("The list of agents could not be fetched: {why}."))
}

/// The registry as kept in `keeps_in` while it is fresh.
pub(crate) fn fresh_registry(keeps_in: &Path) -> Option<Value> {
    is_fresh(&keeps_in.join(REGISTRY_FILE)).then(|| kept_registry(keeps_in))?
}

pub(crate) fn read(file: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

/// The registry as kept in `keeps_in`, however old; `None` when there is none to read.
pub(crate) fn kept_registry(keeps_in: &Path) -> Option<Value> {
    read(&keeps_in.join(REGISTRY_FILE))
}

/// The folder the agents' programs are kept in, in `keeps_in`.
pub(crate) fn programs(keeps_in: &Path) -> PathBuf {
    keeps_in.join(PROGRAMS)
}

fn is_fresh(file: &Path) -> bool {
    let written = fs::metadata(file).and_then(|details| details.modified());
    let age = written.map(|written| SystemTime::now().duration_since(written));
    matches!(age, Ok(Ok(age)) if age < REGISTRY_FRESH)
}

/// How long a download with no other limit may stand still before it is given up, in
/// seconds, and what counts as standing still, in bytes a second.
const STALLED_AFTER: &str = "60";
const STALLED_UNDER: &str = "1000";

/// Downloads `address` to `file` with `curl`, giving up after `patience` seconds when given,
/// else once nothing has come for a while: a network that went away is not waited on for
/// ever.
pub(crate) fn fetch(address: &str, file: &Path, patience: Option<&str>) -> Result<(), String> {
    if !address.starts_with("https://") {
        return Err(format!("{address} is not an https address"));
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let mut curl = Command::new(of_the_system("curl"));
    curl.args(["--fail", "--silent", "--show-error", "--location"]);
    curl.args(["--proto", "=https", "--output"]).arg(file);
    match patience {
        Some(patience) => curl.args(["--max-time", patience]),
        None => curl
            .args(["--speed-time", STALLED_AFTER])
            .args(["--speed-limit", STALLED_UNDER])
            .arg("--dump-header")
            .arg(file.with_file_name(HEADERS)),
    };
    ran(curl.arg(address), "curl")
}

/// Runs `command` to its end, named `name` in what went wrong.
fn ran(command: &mut Command, name: &str) -> Result<(), String> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|error| not_run(name, &error))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.lines().last().unwrap_or("").trim();
    Err(format!("{name} failed: {said}"))
}

/// Why the program `name` did not run. One that is missing is a thing the person can put right.
fn not_run(name: &str, error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        format!("this computer has no {name}. Install {name} (on Ubuntu: sudo apt install {name}), then try again")
    } else {
        format!("{name} could not be run ({error})")
    }
}

/// Starts the agent `listed`, which is ready to be (`ready::ready`), in `folder`, with the voice
/// it has when the bridge listens for one.
pub(crate) fn start(
    listed: &Listed,
    keeps_in: &Path,
    folder: &Path,
    voice: Option<&voice::Listening>,
    errors: Stdio,
) -> Result<Child, String> {
    let failed = |error| format!("{} could not be started: {error}.", listed.name);
    let mut command = command(listed, keeps_in, folder)?;
    if let Some(voice) = voice {
        voice.stand_in(&mut command).map_err(failed)?;
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(errors)
        .spawn()
        .map_err(failed)
}

/// Ends `child`, an agent told by `to_agent`: it has a moment to end by itself, as one does when
/// nothing more can be said to it.
pub(crate) fn close(mut child: Child, to_agent: ChildStdin) {
    drop(to_agent);
    let looks = 15;
    for _ in 0..looks {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(ENDS_WITHIN / looks);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Starts the agent `listed` once more, in `folder`, to sign the person in: its own program
/// with the arguments and the environment one of its ways of signing in `runs` it with, after
/// the agent's own. It is what the agent would have the person run in a terminal, so it opens
/// their browser itself. A way that names the program is run as that. It reads what the person
/// types to it, where they can (`Runs::typed`), and nothing otherwise. What it says goes into one
/// pipe so the bridge reads output and errors in the order written.
pub fn sign_in(
    listed: &Listed,
    keeps_in: &Path,
    folder: &Path,
    runs: &Runs,
) -> Result<(Child, std::io::PipeReader), String> {
    let failed = |error| format!("{} could not be started to sign in: {error}.", listed.name);
    let (reader, output) = std::io::pipe().map_err(failed)?;
    let errors = output.try_clone().map_err(failed)?;
    let mut command = match &runs.program {
        Some(program) => {
            let found = on_path(program).unwrap_or_else(|| PathBuf::from(program));
            let mut command = node::running(found);
            surround(&mut command, listed);
            command.current_dir(folder);
            command
        }
        None => command(listed, keeps_in, folder)?,
    };
    let child = command
        .args(&runs.arguments)
        .envs(runs.environment.iter().cloned())
        .stdin(if runs.typed {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(output)
        .stderr(errors)
        .spawn()
        .map_err(failed)?;
    Ok((child, reader))
}

/// Whether the person is signed in to the agent `listed`, for one that opens a conversation
/// either way and says so only as something is said in it: Claude's own program is asked.
/// `None` for any other agent, and when the program does not say.
pub(crate) fn is_signed_in(listed: &Listed, keeps_in: &Path, folder: &Path) -> Option<bool> {
    if listed.id != CLAUDE_AGENT {
        return None;
    }
    let mut asked = command(listed, keeps_in, folder).ok()?;
    asked.args(CLAUDE_STATUS);
    asked.stdin(Stdio::null());
    account_said(&said_within(&mut asked, STATUS_WITHIN)?)
}

/// What `command` says before it ends, or `None` when it has not `within` that long: it is ended
/// then, and what it started that still holds its output is not waited on.
fn said_within(command: &mut Command, within: Duration) -> Option<Vec<u8>> {
    let mut child = command.stdout(Stdio::piped()).spawn().ok()?;
    let mut output = child.stdout.take()?;
    let (says, said) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if output.read_to_end(&mut bytes).is_ok() {
            let _ = says.send(bytes);
        }
    });
    let said = said.recv_timeout(within).ok();
    if said.is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    said
}

/// What Claude's program said of the account, as JSON: whether there is one signed in.
fn account_said(said: &[u8]) -> Option<bool> {
    let said: Value = serde_json::from_slice(said).ok()?;
    said.get("loggedIn")?.as_bool()
}

/// The command that starts the agent `listed` as the registry says, in `folder` and in the
/// environment the agent runs in (`surround`).
fn command(listed: &Listed, keeps_in: &Path, folder: &Path) -> Result<Command, String> {
    let mut command = match &listed.how {
        How::Package(package) => {
            let mut command = runner_of(&listed.name, keeps_in)?;
            command.current_dir(no_project(&listed.name, keeps_in)?);
            back_in(&mut command, folder);
            command.arg(format!("{package}@{}", listed.version));
            command
        }
        How::Program { .. } => {
            let mut command = Command::new(place(listed, keeps_in)?.program);
            command.current_dir(folder);
            command
        }
    };
    command.args(&listed.arguments);
    surround(&mut command, listed);
    Ok(command)
}

/// Gives `command`, which starts the agent `listed`, the environment the agent runs in: the
/// bridge's own, without what would have it report to the terminal itself but what it leaves
/// running, and for Claude with the person's own Claude Code named.
fn surround(command: &mut Command, listed: &Listed) {
    command.env_remove(REPORTS_TO_TERMINAL);
    command.env(REPORTS_JOBS, "1");
    if listed.id == CLAUDE_AGENT && std::env::var_os(CLAUDE_VARIABLE).is_none() {
        command.envs(on_path_whole(CLAUDE_PROGRAM).map(|claude| (CLAUDE_VARIABLE, claude)));
    }
}

/// Whether Node's runner is there to run a package: on the `PATH`, or the app's own in
/// `keeps_in`.
pub(crate) fn has_runner(keeps_in: &Path) -> bool {
    on_path(node::RUNNER).is_some() || node::runner(keeps_in).is_some()
}

/// The folder in `keeps_in` that packages are run from, which holds nothing but what tells npm it
/// is a project of its own, and the settings it has there.
const NO_PROJECT: &str = "no-project";
const PROJECT_FILE: (&str, &str) = ("package.json", "{\"private\":true}\n");
const SETTINGS_FILE: &str = ".npmrc";

/// The folder a package of the agent called `name` is run from. Its runner takes the folder it is
/// started in for its project. It reads that one's settings (`.npmrc`) and its copies of
/// packages, and puts its programs before the person's on the agent's `PATH`: a session's folder,
/// got from someone else, could name a registry of its own there, or hold a changed `node`, which
/// would run before anything was asked.
///
/// The settings there have npm take nothing, for the package and for all that one needs, that has
/// not been out long enough (`settled`). They are no part of what the agent runs in, whose own
/// npm takes what the person asks it for.
fn no_project(name: &str, keeps_in: &Path) -> Result<PathBuf, String> {
    let at = keeps_in.join(NO_PROJECT);
    let (file, says) = PROJECT_FILE;
    let made = fs::create_dir_all(&at)
        .and_then(|()| match at.join(file).exists() {
            true => Ok(()),
            false => fs::write(at.join(file), says),
        })
        .and_then(|()| {
            let settings = at.join(SETTINGS_FILE);
            let before = format!("before={}\n", settled::before(SystemTime::now()));
            // Another bridge may be writing it, or npm reading it: the one there is as good.
            put_whole(&settings, &before).or_else(|error| match settings.exists() {
                true => Ok(()),
                false => Err(error),
            })
        });
    made.map_err(|error| format!("{name} could not be started: {error}."))?;
    Ok(at)
}

/// Writes `says` as `file`, put in place whole: who reads it meanwhile reads all of it or what
/// was there before.
pub(crate) fn put_whole(file: &Path, says: &str) -> std::io::Result<()> {
    let mut apart = file.as_os_str().to_owned();
    apart.push(format!(".{}", std::process::id()));
    let written = fs::write(&apart, says).and_then(|()| fs::rename(&apart, file));
    written.inspect_err(|_| drop(fs::remove_file(&apart)))
}

/// Names the session's folder to this program, run as the shell npm starts programs through.
#[cfg(unix)]
const BACK_IN: &str = "NORTHROOM_BACK_IN";
/// Names npm the shell it is to start programs through, and says what it starts one for: a
/// package it was asked to run, or a script.
#[cfg(unix)]
const NPM_SHELL: &str = "npm_config_script_shell";
#[cfg(unix)]
const NPM_STARTS: (&str, &str) = ("npm_lifecycle_event", "npx");

/// Has npm, which `command` starts, run the package's program in the session's `folder`. By then
/// npm has found it and made its `PATH`. The protocol has an agent go by the folder it is told
/// and not the one it runs in, but Gemini starts the person's servers of tools in its own.
///
/// npm starts a program through a shell, and this program is given it as that one
/// (`as_npm_shell`). On Windows npm's shell looks for every program in the folder it is in first,
/// so the agent stays out of the session's there.
fn back_in(command: &mut Command, folder: &Path) {
    #[cfg(unix)]
    if let Ok(this) = std::env::current_exe() {
        command.env(NPM_SHELL, this).env(BACK_IN, folder);
    }
    #[cfg(not(unix))]
    let _ = (command, folder);
}

/// Goes on as the system's shell with what npm asked of its shell (`-c <command>`), when this
/// program was started as that one (`back_in`): for the agent, in the session's folder, and
/// nothing the agent starts is told of it. Any other npm that was told of it stays where it is:
/// one that a package runs as it is installed, or that an agent runs whose npm did not start it
/// through this (those before 8.18). Returns when it was not, or why it could not.
#[cfg(unix)]
pub fn as_npm_shell(arguments: &[String]) -> Option<std::io::Error> {
    use std::os::unix::process::CommandExt;
    let folder = std::env::var_os(BACK_IN)?;
    // npm 8.18 to 9.0 write `--` before the command.
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let (["-c", "--", command, rest @ ..] | ["-c", command, rest @ ..]) = &*arguments else {
        return None;
    };
    let mut shell = Command::new("/bin/sh");
    shell.env_remove(BACK_IN).env_remove(NPM_SHELL).arg("-c");
    let (event, runs) = NPM_STARTS;
    let is_agent = || std::env::current_dir().is_ok_and(|at| at.ends_with(NO_PROJECT));
    if std::env::var_os(event).is_some_and(|event| event == runs) && is_agent() {
        // The shell becomes the agent. Debian's and Ubuntu's would wait on it instead, and be all
        // that ends when npm is asked to end.
        shell.current_dir(folder).arg(format!("exec {command}"));
    } else {
        shell.arg(command);
    }
    Some(shell.args(rest).exec())
}

/// The command that has Node's runner fetch and run the package named after it: the person's own
/// runner, else the app's in `keeps_in` (`node`).
fn runner_of(name: &str, keeps_in: &Path) -> Result<Command, String> {
    let mut command = if let Some(program) = on_path(node::RUNNER) {
        node::running(program)
    } else if let Some(program) = node::runner(keeps_in) {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path = node::search_path(&program, &path);
        let mut command = node::running(program);
        command.env("PATH", path);
        command
    } else {
        return Err(format!(
            "{name} needs Node.js: `{}` was not found. Install Node.js, then start the session again.",
            node::RUNNER
        ));
    };
    command.arg("--yes");
    Ok(command)
}

/// Where a version of an agent's own program is kept.
pub(crate) struct Place {
    /// The version's folder.
    pub home: PathBuf,
    /// The program in it.
    pub program: PathBuf,
}

/// Where the program of the agent `listed`, at its version, is kept in `keeps_in`, whether or
/// not it is there yet.
pub(crate) fn place(listed: &Listed, keeps_in: &Path) -> Result<Place, String> {
    let How::Program { command, .. } = &listed.how else {
        return Err("The agent has no program of its own.".to_owned());
    };
    let inside = inside(command).filter(|_| is_name(&listed.id) && is_name(&listed.version));
    let inside = inside.ok_or_else(|| unusable(listed))?;
    let home = programs(keeps_in).join(&listed.id).join(&listed.version);
    Ok(Place {
        program: home.join(inside),
        home,
    })
}

fn unusable(listed: &Listed) -> String {
    format!("The registry's entry for {} can't be used.", listed.name)
}

/// Downloads the program of the agent `listed`, checks and unpacks it, and puts it in its
/// place in `keeps_in` with what `keep` writes beside it.
pub(crate) fn fetch_program(
    listed: &Listed,
    keeps_in: &Path,
    keep: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let place = place(listed, keeps_in)?;
    let How::Program { archive, sum, .. } = &listed.how else {
        return Err(unusable(listed));
    };
    // Fetched and unpacked in a folder of this bridge's own, then put in place whole: several
    // sessions start at once when the app opens, and none of them runs a program another is
    // still writing, or one a full disk cut short.
    let apart = apart(&place.home, &listed.version);
    let program = place.program.strip_prefix(&place.home);
    let program = program.map_err(|_| unusable(listed))?;
    let fetched = fetched(archive, sum, &apart, program)
        .and_then(|()| keep(&apart))
        .and_then(|()| placed(&apart, &place.home, &place.program));
    let _ = fs::remove_dir_all(&apart);
    fetched.map_err(|why| format!("{} could not be fetched: {why}.", listed.name))?;
    let there = place.program.is_file().then_some(());
    there.ok_or_else(|| unusable(listed))
}

/// The folder this bridge fetches the version whose folder is `home` into.
fn apart(home: &Path, version: &str) -> PathBuf {
    let own = format!("{version}{FETCHING}{}", std::process::id());
    home.with_file_name(own)
}

/// The name an `archive` has while it is fetched, by how it is packed.
fn packed_name(archive: &str) -> &'static str {
    if archive.ends_with(".zip") {
        "fetched.zip"
    } else {
        "fetched.tar.gz"
    }
}

/// What a server says of a download before it, kept beside it while it comes.
const HEADERS: &str = "headers";

/// How much of the program of `listed` has been downloaded into `keeps_in`, 0 to 1, by the size
/// the server said it has: by this bridge, or by the one it waits for (`ready::get`). `None` when
/// none is being fetched, or the size is not known.
pub(crate) fn has_come(listed: &Listed, keeps_in: &Path) -> Option<f32> {
    let How::Program { archive, .. } = &listed.how else {
        return None;
    };
    let home = place(listed, keeps_in).ok()?.home;
    let begins = format!("{}{FETCHING}", listed.version);
    let fetching = fs::read_dir(home.parent()?).ok()?.flatten();
    let fetching =
        fetching.filter(|entry| entry.file_name().to_string_lossy().starts_with(&begins));
    let come = fetching.filter_map(|entry| {
        let apart = entry.path();
        let come = fs::metadata(apart.join(packed_name(archive))).ok()?.len();
        let whole = size_said(&fs::read_to_string(apart.join(HEADERS)).ok()?)?;
        Some((come as f64 / whole as f64).min(1.0) as f32)
    });
    come.reduce(f32::max)
}

/// The size of a download as `headers` say it. An address that moved has those of each step on
/// the way before its own, so the last is the one.
fn size_said(headers: &str) -> Option<u64> {
    let mut sizes = headers.lines().rev().filter_map(|line| {
        let (name, value) = line.split_once(':')?;
        let size = name.trim().eq_ignore_ascii_case("content-length");
        size.then(|| value.trim().parse().ok())?
    });
    sizes.next().filter(|&size| size > 0)
}

/// Downloads `archive` into the folder `apart`, made anew, checks it against `sum` and
/// unpacks it there, with the agent's own at `program`.
fn fetched(archive: &str, sum: &str, apart: &Path, program: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(apart);
    let packed = apart.join(packed_name(archive));
    let unpacked = fetch(archive, &packed, None)
        .and_then(|()| checked(&packed, sum))
        .and_then(|()| match is_program(&packed) {
            true => put(&packed, &apart.join(program)).map_err(|error| error.to_string()),
            false => unpack(&packed, apart),
        });
    let _ = fs::remove_file(&packed);
    let _ = fs::remove_file(apart.join(HEADERS));
    unpacked
}

/// Puts what was unpacked in `apart` in place as `home`, at once. Where another bridge put
/// the same version there meanwhile, that one is used; a folder without the `program`,
/// which an earlier fetch left cut short, gives way.
fn placed(apart: &Path, home: &Path, program: &Path) -> Result<(), String> {
    if moved(apart, home).is_ok() || program.is_file() {
        return Ok(());
    }
    let _ = fs::remove_dir_all(home);
    moved(apart, home).map_err(|error| error.to_string())
}

/// How long a folder that can't be moved yet is tried for on Windows.
const MOVES_WITHIN: Duration = Duration::from_secs(10);

/// Moves the file or folder `from` to `to`. Windows moves none while a program has it, or a file
/// of it, open, as its virus scanner has each that is new, so there it is tried for a while.
fn moved(from: &Path, to: &Path) -> std::io::Result<()> {
    let until = Instant::now() + MOVES_WITHIN;
    loop {
        match fs::rename(from, to) {
            Err(error)
                if cfg!(windows)
                    && error.kind() == std::io::ErrorKind::PermissionDenied
                    && !to.exists()
                    && Instant::now() < until =>
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            moved => return moved,
        }
    }
}

/// `command` as a path that stays inside the folder its archive is unpacked in.
fn inside(command: &str) -> Option<&Path> {
    use std::path::Component;
    let path = Path::new(command.strip_prefix("./").unwrap_or(command));
    let stays = path
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    (stays && !command.is_empty()).then_some(path)
}

/// Whether `text` is safe as a folder's name: something of letters, digits, `.`, `-` and
/// `_`, and no step up.
pub(crate) fn is_name(text: &str) -> bool {
    let plain = |letter: char| letter.is_ascii_alphanumeric() || "._-".contains(letter);
    !text.is_empty() && !text.starts_with('.') && text.chars().all(plain)
}

/// Whether the file at `packed` hashes to `sum`, as the registry says it must.
fn checked(packed: &Path, sum: &str) -> Result<(), String> {
    use std::io::Read;
    let mut file = fs::File::open(packed).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut piece = vec![0u8; 1024 * 1024];
    loop {
        let read = file.read(&mut piece).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&piece[..read]);
    }
    let found: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if found.eq_ignore_ascii_case(sum) {
        Ok(())
    } else {
        Err("what was downloaded is not what the registry lists".to_owned())
    }
}

/// What a program's file begins with: one for Windows, for Linux, for a Mac (for one kind of
/// processor, and for two), and a script.
const PROGRAM_BEGINS: [&[u8]; 5] = [
    b"MZ",
    b"\x7fELF",
    b"\xcf\xfa\xed\xfe",
    b"\xca\xfe\xba\xbe",
    b"#!",
];

/// Whether what was downloaded to `file` is the program itself, in no archive, as the registry
/// lists some: Antigravity for Windows is one (2026-12-26).
fn is_program(file: &Path) -> bool {
    let mut begins = Vec::new();
    let read = fs::File::open(file).and_then(|file| file.take(4).read_to_end(&mut begins));
    read.is_ok() && PROGRAM_BEGINS.iter().any(|by| begins.starts_with(by))
}

/// Moves the program `from` to `to`, for the person to run.
fn put(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    moved(from, to)?;
    #[cfg(unix)]
    fs::set_permissions(to, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    Ok(())
}

fn unpack(packed: &Path, into: &Path) -> Result<(), String> {
    // The `tar` of Windows opens a zip too, and there is no `unzip` there.
    if !cfg!(windows) && packed.extension().is_some_and(|ending| ending == "zip") {
        let mut unzip = Command::new("unzip");
        ran(
            unzip.args(["-q", "-o"]).arg(packed).arg("-d").arg(into),
            "unzip",
        )
    } else {
        let mut tar = Command::new(of_the_system("tar"));
        ran(tar.arg("-xf").arg(packed).arg("-C").arg(into), "tar")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_not_told_to_report_to_the_terminal_itself() {
        // Claude Code inside its adapter loaded the app's hook and named its own conversation
        // to the terminal, so the app read a log that was not there (2026-12-10).
        let listed = Listed {
            id: "an-agent".to_owned(),
            name: "An Agent".to_owned(),
            version: "1.0.0".to_owned(),
            how: How::Package("an-agent"),
            arguments: Vec::new(),
        };
        let mut command = Command::new("true");
        surround(&mut command, &listed);
        let set: Vec<_> = command.get_envs().collect();
        let name = std::ffi::OsStr::new;
        assert!(set.contains(&(name(REPORTS_TO_TERMINAL), None)), "{set:?}");
        assert!(
            set.contains(&(name(REPORTS_JOBS), Some(name("1")))),
            "{set:?}"
        );
    }

    #[test]
    fn a_program_s_path_stays_inside_its_folder() {
        assert_eq!(
            inside("./agy_acp_server.par"),
            Some(Path::new("agy_acp_server.par"))
        );
        assert_eq!(inside("bin/agent"), Some(Path::new("bin/agent")));
        for outside in ["", "../agent", "/usr/bin/env", "bin/../../agent"] {
            assert_eq!(inside(outside), None, "{outside}");
        }
        assert!(is_name("claude-acp") && is_name("0.116.0"));
        for odd in ["", "..", ".hidden", "a/b", "a b"] {
            assert!(!is_name(odd), "{odd}");
        }
    }

    #[test]
    fn what_was_downloaded_must_hash_to_the_registry_s_sum() {
        let folder = tempfile::tempdir().expect("folder");
        let packed = folder.path().join("fetched.zip");
        fs::write(&packed, b"abc").expect("written");
        let sum = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        assert_eq!(checked(&packed, sum), Ok(()));
        assert!(checked(&packed, &sum.replace('B', "C")).is_err());
    }

    #[test]
    fn a_program_in_no_archive_is_put_where_the_registry_says_and_runs() {
        let folder = tempfile::tempdir().expect("folder");
        let packed = folder.path().join("fetched.tar.gz");
        for archive in [&b"PK\x03\x04"[..], b"\x1f\x8b\x08\x00", b"", b"M"] {
            fs::write(&packed, archive).expect("written");
            assert!(!is_program(&packed), "{archive:?}");
        }
        fs::write(&packed, "MZ\u{90}").expect("written");
        assert!(is_program(&packed));
        fs::write(&packed, "#!/bin/sh\nexit 7\n").expect("written");
        assert!(is_program(&packed));
        let program = folder.path().join("bin/agent");
        put(&packed, &program).expect("put");
        assert!(!packed.exists());
        #[cfg(unix)]
        assert!(Command::new("/bin/sh")
            .args(["-c", r#"[ -x "$0" ]"#])
            .arg(&program)
            .status()
            .expect("a shell")
            .success());
    }

    #[test]
    fn a_fetched_program_is_put_in_place_whole() {
        let folder = tempfile::tempdir().expect("folder");
        let home = folder.path().join("1.0.0");
        let program = home.join("agent");
        let unpacked = |name: &str, holds: &str| {
            let apart = folder.path().join(name);
            fs::create_dir_all(&apart).expect("folder");
            fs::write(apart.join("agent"), holds).expect("program");
            apart
        };
        // Nothing there yet: what was unpacked is the version's folder.
        let first = unpacked("1.0.0.fetching-1", "first");
        assert_eq!(placed(&first, &home, &program), Ok(()));
        assert_eq!(fs::read_to_string(&program).expect("program"), "first");
        assert!(!first.exists());
        // Another bridge put it there meanwhile: that one is used, as it is.
        let second = unpacked("1.0.0.fetching-2", "second");
        assert_eq!(placed(&second, &home, &program), Ok(()));
        assert_eq!(fs::read_to_string(&program).expect("program"), "first");
        // A folder an earlier fetch left without its program gives way.
        fs::remove_file(&program).expect("removed");
        fs::write(home.join("half"), "").expect("a leftover");
        assert_eq!(placed(&second, &home, &program), Ok(()));
        assert_eq!(fs::read_to_string(&program).expect("program"), "second");
        assert!(!home.join("half").exists());
    }

    #[test]
    fn how_much_has_come_goes_by_the_last_size_the_server_said() {
        let moved = "HTTP/2 302\r\ncontent-length: 9\r\nlocation: /b\r\n\r\n\
                     HTTP/2 200\r\nContent-Length: 400\r\n\r\n";
        assert_eq!(size_said(moved), Some(400));
        assert_eq!(size_said("HTTP/2 200\r\n\r\n"), None);
        assert_eq!(size_said("content-length: 0\r\n"), None);
        let folder = tempfile::tempdir().expect("folder");
        let listed = crate::node::listed(Some("darwin-aarch64")).expect("listed");
        assert_eq!(has_come(&listed, folder.path()), None);
        let place = place(&listed, folder.path()).expect("a place");
        let apart = apart(&place.home, &listed.version);
        fs::create_dir_all(&apart).expect("folder");
        fs::write(apart.join(HEADERS), moved).expect("headers");
        fs::write(apart.join("fetched.tar.gz"), [0; 100]).expect("a part");
        assert_eq!(has_come(&listed, folder.path()), Some(0.25));
    }

    #[test]
    fn only_an_https_address_is_fetched() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("x");
        assert!(fetch("http://example.com/x", &file, None).is_err());
        assert!(fetch("file:///etc/hosts", &file, None).is_err());
        assert!(!file.exists());
    }

    #[test]
    fn a_registry_is_fresh_for_a_while_and_kept_after() {
        let folder = tempfile::tempdir().expect("folder");
        let kept = folder.path().join(REGISTRY_FILE);
        assert_eq!(fresh_registry(folder.path()), None);
        fs::write(&kept, br#"{"agents":[]}"#).expect("kept");
        assert!(fresh_registry(folder.path()).is_some());
        let old = SystemTime::now() - REGISTRY_FRESH - Duration::from_secs(1);
        let file = fs::File::options().write(true).open(&kept).expect("open");
        file.set_modified(old).expect("made old");
        assert_eq!(fresh_registry(folder.path()), None);
        assert!(kept_registry(folder.path()).is_some());
    }

    #[test]
    fn claude_s_program_says_whether_the_person_is_signed_in() {
        let said = |text: &str| account_said(text.as_bytes());
        assert_eq!(said(r#"{"loggedIn": true, "email": "a@b.c"}"#), Some(true));
        assert_eq!(said("{\"loggedIn\": false}\n"), Some(false));
        for else_said in ["", "Not logged in", "{}", r#"{"loggedIn": "yes"}"#] {
            assert_eq!(said(else_said), None, "{else_said}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_never_answers_is_not_waited_on() {
        let shell = |script: &str| {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]);
            command
        };
        let long = Duration::from_secs(20);
        assert_eq!(
            said_within(&mut shell("echo yes"), long).as_deref(),
            Some(&b"yes\n"[..])
        );
        // One it started holds its output after it is ended.
        let began = std::time::Instant::now();
        let hangs = said_within(&mut shell("sleep 30 & wait"), Duration::from_millis(50));
        assert_eq!(hangs, None);
        assert!(began.elapsed() < long);
    }

    #[test]
    fn a_download_with_no_program_for_it_says_what_to_install() {
        let said = ran(&mut Command::new("no-such-program-here"), "curl").expect_err("none");
        assert!(said.contains("sudo apt install curl"), "{said}");
    }

    #[test]
    fn npm_fetches_nothing_for_an_agent_that_came_out_in_the_last_two_days() {
        let folder = tempfile::tempdir().expect("folder");
        let at = no_project("An Agent", folder.path()).expect("made");
        let settings = at.join(SETTINGS_FILE);
        let says = || fs::read_to_string(&settings).expect("its settings");
        let before = says();
        let day = settled::before(SystemTime::now());
        assert!(
            before.starts_with(&format!("before={}T", &day[..10])),
            "{before}"
        );
        // The time goes on with every start: the version one starts may have come out since.
        fs::write(&settings, "before=2020-01-01T00:00:00.000Z\n").expect("written");
        no_project("An Agent", folder.path()).expect("there");
        assert!(says() >= before, "{}", says());
        let held = fs::read_dir(&at).expect("the folder").flatten();
        assert_eq!(held.count(), 2, "nothing is left beside them");
    }
}
