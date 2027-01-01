//! Which version of its agent a session starts, and getting the one after it. A session never
//! waits for an update: it starts the newest version that is here, and the bridge then brings
//! the agent up to date behind it, for the session after. Only the first session ever started
//! for an agent waits, since there is nothing of it to start yet.
//!
//! The registry says how the version it lists is started, and by the time an older one is
//! started it may list another. So what the registry listed is kept beside each program
//! (`LISTING`), and an older version is started as it was listed.
//!
//! An agent that comes as a package is fetched by its runner as it starts, at the version
//! `settled` has chosen. Where there is no runner, the app's own is what is fetched first
//! (`node`).

use crate::registry::{self, How, Listed};
use crate::{node, settled, start, tidy};
use serde_json::{json, Value};
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::Path;
use std::time::SystemTime;

/// The registry's entry a version was fetched by, in the version's folder: a registry of that
/// one agent.
const LISTING: &str = "northroom-listing.json";
/// What follows an agent's id in the name of the file, in the programs' folder, that the
/// bridge bringing the agent up to date holds locked.
const UPDATING: &str = ".updating";
/// What follows a program's id in the name of the file there that the bridge fetching it holds.
const GETTING: &str = ".getting";
/// What the log says of an agent that is not brought up to date with what the registry lists.
const ELSEWHERE: &str = "The registry lists it from somewhere else, or started another way, than \
    this version of Northroom knows.";

/// The agent `agent` as a session starts it now, its program in `keeps_in`: at the version the
/// registry kept there lists, else at the newest one that is there. With neither, the listed
/// version is fetched first, which can take a while; `note` is given what the log is to say.
pub(crate) fn ready(
    agent: &str,
    keeps_in: &Path,
    note: impl FnMut(Value),
) -> Result<Listed, String> {
    let fetched = || start::fetched_registry(keeps_in);
    ready_by(agent, keeps_in, fetched, note)
}

/// As `ready`, with `fetched` to get the registry anew: when none is kept, and when no version
/// can be started by one that is no longer fresh, which may be only because it is old.
fn ready_by(
    agent: &str,
    keeps_in: &Path,
    fetched: impl Fn() -> Result<Value, String>,
    mut note: impl FnMut(Value),
) -> Result<Listed, String> {
    if let Some(kept) = start::kept_registry(keeps_in) {
        let started = started_by(&kept, agent, keeps_in, &mut note);
        if started.is_ok() || start::fresh_registry(keeps_in).is_some() {
            return started;
        }
    }
    match fetched() {
        Ok(registry) => started_by(&registry, agent, keeps_in, note),
        // What is here starts with no network and no registry kept.
        Err(why) => newest_here(agent, keeps_in).ok_or(why),
    }
}

fn started_by(
    registry: &Value,
    agent: &str,
    keeps_in: &Path,
    note: impl FnMut(Value),
) -> Result<Listed, String> {
    let listed = registry::listed(registry, agent, registry::platform());
    let listed = listed.map(|listed| settled::started(listed, keeps_in));
    if let Some(listed) = &listed {
        if is_here(listed, keeps_in)? {
            keep_listing(listed, registry, keeps_in);
            return Ok(listed.clone());
        }
    }
    if let Some(older) = newest_here(agent, keeps_in) {
        return Ok(older);
    }
    let listed = listed.ok_or_else(|| {
        format!("The agent {agent} is not one that can be started here. A newer Northroom may.")
    })?;
    get(&listed, registry, keeps_in, note)?;
    Ok(listed)
}

/// Brings `agent` up to date in `keeps_in`, for the sessions started after this: the registry
/// fetched again once it is no longer fresh, and the version it lists where that is not there.
/// One bridge does this for an agent at a time, and the others leave it to that one. Called
/// once this bridge's own agent runs, so the version it runs is seen to be in use and stays.
pub(crate) fn bring_up_to_date(agent: &str, keeps_in: &Path, mut note: impl FnMut(Value)) {
    if let Err(why) = brought_up_to_date(agent, keeps_in, &mut note) {
        note(json!({ "not-updated": why }));
    }
}

fn brought_up_to_date(agent: &str, keeps_in: &Path, note: impl FnMut(Value)) -> Result<(), String> {
    let Some(_alone) = alone(agent, keeps_in)? else {
        return Ok(());
    };
    let registry = match start::fresh_registry(keeps_in) {
        Some(fresh) => fresh,
        None => start::fetched_registry(keeps_in)?,
    };
    if let Some(listed) = registry::listed(&registry, agent, registry::platform()) {
        if !is_here(&listed, keeps_in)? {
            get(&listed, &registry, keeps_in, note)?;
        }
        settled::settle(&listed, keeps_in)?;
    }
    match registry::is_from_elsewhere(&registry, agent, registry::platform()) {
        true => Err(ELSEWHERE.to_owned()),
        false => Ok(()),
    }
}

/// The file that says this bridge is the one bringing `agent` up to date, for as long as it is
/// held; `None` while another bridge holds it. The system lets go of it when its bridge ends,
/// however it does.
fn alone(agent: &str, keeps_in: &Path) -> Result<Option<File>, String> {
    if !start::is_name(agent) {
        return Ok(None);
    }
    let held = to_hold(&format!("{agent}{UPDATING}"), keeps_in)?;
    match held.try_lock() {
        Ok(()) => Ok(Some(held)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.to_string()),
    }
}

/// The file `name` in the programs' folder, for a bridge to hold locked while it does what one
/// does at a time.
fn to_hold(name: &str, keeps_in: &Path) -> Result<File, String> {
    let programs = start::programs(keeps_in);
    fs::create_dir_all(&programs)
        .and_then(|()| {
            // Only held, never written: whatever is there keeps what it says.
            let mut held = File::options();
            held.write(true).create(true).truncate(false);
            held.open(programs.join(name))
        })
        .map_err(|error| error.to_string())
}

/// The file that says this bridge is the one fetching the program `id`, waited for while another
/// is. A download that stands still is given up (`start::fetch`), so the wait has an end.
fn in_turn(id: &str, keeps_in: &Path) -> Result<Option<File>, String> {
    if !start::is_name(id) {
        return Ok(None);
    }
    let held = to_hold(&format!("{id}{GETTING}"), keeps_in)?;
    held.lock().map_err(|error| error.to_string())?;
    Ok(Some(held))
}

/// Whether nothing is to be fetched before `listed` is started: its program is in `keeps_in`,
/// or it is a package, which its runner fetches, and nothing more can be done for a runner that
/// is not there.
fn is_here(listed: &Listed, keeps_in: &Path) -> Result<bool, String> {
    match listed.how {
        How::Package(_) => Ok(fetches(listed, keeps_in).is_none()),
        How::Program { .. } => Ok(start::place(listed, keeps_in)?.program.is_file()),
    }
}

/// The program that is fetched for `listed` to be started: its own, or for a package with no
/// runner here the app's Node. `None` for a package that needs nothing this can fetch.
pub(crate) fn fetches(listed: &Listed, keeps_in: &Path) -> Option<Listed> {
    match listed.how {
        How::Program { .. } => Some(listed.clone()),
        How::Package(_) => {
            let lacks = !start::has_runner(keeps_in);
            lacks.then(|| node::listed(registry::platform()))?
        }
    }
}

/// The program that a session with `agent` waits for as things stand in `keeps_in`, by the
/// registry kept there: for how much of it has come (`start::has_come`).
pub(crate) fn to_come(agent: &str, keeps_in: &Path) -> Option<Listed> {
    let registry = start::kept_registry(keeps_in)?;
    fetches(
        &registry::listed(&registry, agent, registry::platform())?,
        keeps_in,
    )
}

/// Fetches the program of `listed`, an agent of `registry`, or the Node it is run by, into
/// `keeps_in` (`fetches`). The versions of it that this one replaces, which no running program
/// uses, are taken out first: a nearly full disk then holds the one fetched.
fn get(
    listed: &Listed,
    registry: &Value,
    keeps_in: &Path,
    mut note: impl FnMut(Value),
) -> Result<(), String> {
    note(json!({ "fetching": listed.name }));
    // Several sessions begin at once, and several agents are run by the one Node: the first
    // fetches it, and the others have it once that one is done.
    let Some(program) = fetches(listed, keeps_in) else {
        return Ok(());
    };
    let _alone = in_turn(&program.id, keeps_in)?;
    if is_here(listed, keeps_in)? {
        return Ok(());
    }
    match tidy::before_fetching(keeps_in, &program.id, &program.version) {
        Ok(tidied) if tidied.is_empty() => {}
        Ok(tidied) => note(tidied.noted()),
        Err(why) => note(json!({ "tidied": { "unknown": why.to_string() } })),
    }
    start::fetch_program(&program, keeps_in, |folder| {
        // Node is no agent, and which agent it was fetched for says nothing of it.
        if program.id != listed.id {
            return Ok(());
        }
        write_listing(folder, listed, registry).map_err(|error| error.to_string())
    })
}

/// Keeps what `registry` lists of `listed` beside its program, where a bridge from before
/// listings were kept fetched it. Without it that version could not be started once the
/// registry lists another, which costs the next session a wait and nothing else.
fn keep_listing(listed: &Listed, registry: &Value, keeps_in: &Path) {
    if let Ok(place) = start::place(listed, keeps_in) {
        if !place.home.join(LISTING).exists() {
            let _ = write_listing(&place.home, listed, registry);
        }
    }
}

/// Writes what `registry` lists of `listed` in its version's `folder`, put in place whole: a
/// bridge started meanwhile reads all of it or none.
fn write_listing(folder: &Path, listed: &Listed, registry: &Value) -> io::Result<()> {
    let agents = registry.get("agents").and_then(Value::as_array);
    let entry = agents
        .into_iter()
        .flatten()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(&listed.id));
    let apart = folder.join(format!("{LISTING}.{}", std::process::id()));
    fs::write(&apart, json!({ "agents": [entry] }).to_string())?;
    fs::rename(&apart, folder.join(LISTING))
}

/// The version of `agent`'s program in `keeps_in` that was fetched last, as the registry
/// listed it then.
fn newest_here(agent: &str, keeps_in: &Path) -> Option<Listed> {
    if !start::is_name(agent) {
        return None;
    }
    let versions = fs::read_dir(start::programs(keeps_in).join(agent)).ok()?;
    let here = versions.flatten().filter_map(|version| {
        let listing = version.path().join(LISTING);
        let kept: SystemTime = fs::metadata(&listing).ok()?.modified().ok()?;
        let listed = registry::listed(&start::read(&listing)?, agent, registry::platform())?;
        // Not one a bridge is still unpacking, whose folder has another name.
        let whole = *listed.version == *version.file_name() && is_here(&listed, keeps_in).ok()?;
        whole.then_some((kept, listed))
    });
    here.max_by_key(|(kept, _)| *kept).map(|(_, listed)| listed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A registry whose agent of `version` the app's tests know, and no address of which answers.
    fn registry(version: &str) -> Value {
        let platform = registry::platform().expect("a platform the registry lists");
        json!({ "agents": [
            { "id": "other", "name": "Other", "version": "9", "distribution": {} },
            { "id": "an-agent", "name": "An Agent", "version": version,
              "distribution": { "binary": { platform: {
                "archive": format!("https://127.0.0.1:9/{version}.zip"), "cmd": "./agent",
                "sha256": "00", "args": ["--its-own"] } } } },
        ] })
    }

    fn list(keeps_in: &Path, version: &str) {
        let registry = registry(version).to_string();
        fs::write(keeps_in.join("registry.json"), registry).expect("registry");
    }

    fn put(keeps_in: &Path, version: &str) -> std::path::PathBuf {
        let home = keeps_in.join("programs/an-agent").join(version);
        fs::create_dir_all(&home).expect("folder");
        fs::write(home.join("agent"), "").expect("program");
        home
    }

    fn archive(listed: &Listed) -> &str {
        match &listed.how {
            How::Program { archive, .. } => archive,
            How::Package(package) => package,
        }
    }

    /// What `ready` starts, and what it noted.
    fn started(keeps_in: &Path) -> (Result<Listed, String>, Vec<Value>) {
        let mut notes = Vec::new();
        let listed = ready("an-agent", keeps_in, |note| notes.push(note));
        (listed, notes)
    }

    #[test]
    fn an_update_is_not_waited_for_and_the_older_version_starts_as_it_was_listed() {
        let folder = tempfile::tempdir().expect("folder");
        let keeps_in = folder.path();
        list(keeps_in, "1.0.0");
        put(keeps_in, "1.0.0");
        assert_eq!(started(keeps_in).0.expect("first").version, "1.0.0");
        // The registry lists another, which is not here: nothing is fetched first.
        list(keeps_in, "2.0.0");
        let (older, notes) = started(keeps_in);
        let older = older.expect("older");
        assert_eq!((older.version.as_str(), &notes[..]), ("1.0.0", &[][..]));
        assert_eq!(archive(&older), "https://127.0.0.1:9/1.0.0.zip");
        // Once it is here, it is the one started.
        put(keeps_in, "2.0.0");
        let newer = started(keeps_in).0.expect("newer");
        assert_eq!(newer.version, "2.0.0");
        assert_eq!(archive(&newer), "https://127.0.0.1:9/2.0.0.zip");
        // Of the two that are here, the one that came last goes on being it.
        let first = File::options()
            .write(true)
            .open(keeps_in.join("programs/an-agent/1.0.0").join(LISTING))
            .expect("listing");
        let before = SystemTime::now() - Duration::from_secs(60);
        first.set_modified(before).expect("made older");
        list(keeps_in, "3.0.0");
        assert_eq!(started(keeps_in).0.expect("newest").version, "2.0.0");
    }

    #[test]
    fn with_no_version_that_can_be_started_the_listed_one_is_fetched_first() {
        let folder = tempfile::tempdir().expect("folder");
        let keeps_in = folder.path();
        list(keeps_in, "2.0.0");
        // One with nothing kept of how it is started, one without its program, and one that
        // is still being unpacked.
        put(keeps_in, "0.9.0");
        for (name, version) in [("1.0.0", "1.0.0"), ("1.1.0.fetching-7", "1.1.0")] {
            let home = put(keeps_in, name);
            let listing = registry(version).to_string();
            fs::write(home.join(LISTING), listing).expect("listing");
        }
        fs::remove_file(keeps_in.join("programs/an-agent/1.0.0/agent")).expect("removed");
        let (listed, notes) = started(keeps_in);
        let why = listed.expect_err("nothing is there to fetch");
        assert!(why.contains("could not be fetched"), "{why}");
        assert_eq!(notes[0], json!({ "fetching": "An Agent" }));
    }

    #[test]
    fn an_agent_that_is_here_starts_with_no_network_and_no_registry() {
        let folder = tempfile::tempdir().expect("folder");
        let fetched = || Err("no network".to_owned());
        let started = || ready_by("an-agent", folder.path(), fetched, |_| ());
        assert_eq!(started().err().as_deref(), Some("no network"));
        let home = put(folder.path(), "1.0.0");
        let listing = registry("1.0.0").to_string();
        fs::write(home.join(LISTING), listing).expect("listing");
        assert_eq!(started().expect("started").version, "1.0.0");
    }

    #[test]
    fn saying_which_bridge_updates_an_agent_empties_no_file() {
        let folder = tempfile::tempdir().expect("folder");
        let programs = start::programs(folder.path());
        fs::create_dir_all(&programs).expect("a folder");
        let there = programs.join(format!("an-agent{UPDATING}"));
        fs::write(&there, "words").expect("a file");
        let held = alone("an-agent", folder.path()).expect("held");
        assert!(held.is_some());
        // Windows lets nobody read a file that is held.
        drop(held);
        assert_eq!(fs::read_to_string(&there).expect("read"), "words");
    }

    /// A registry that is old may not list the agent yet, or list a program that is gone.
    #[test]
    fn an_old_registry_that_starts_nothing_is_fetched_again() {
        let folder = tempfile::tempdir().expect("folder");
        let keeps_in = folder.path();
        let kept = keeps_in.join("registry.json");
        fs::write(&kept, r#"{"agents":[]}"#).expect("registry");
        put(keeps_in, "2.0.0");
        let times = std::cell::Cell::new(0);
        let fetched = || {
            times.set(times.get() + 1);
            Ok(registry("2.0.0"))
        };
        let started = || ready_by("an-agent", keeps_in, fetched, |_| ());
        // A fresh one is believed.
        assert!(started().is_err() && times.get() == 0);
        let long_ago = SystemTime::now() - Duration::from_secs(7 * 60 * 60);
        let file = File::options().write(true).open(&kept).expect("registry");
        file.set_modified(long_ago).expect("made older");
        assert_eq!(started().expect("started").version, "2.0.0");
        assert_eq!(times.get(), 1);
        // One that starts it is not fetched again, however old it is.
        list(keeps_in, "2.0.0");
        let file = File::options().write(true).open(&kept).expect("registry");
        file.set_modified(long_ago).expect("made older");
        assert!(started().is_ok() && times.get() == 1);
    }

    #[test]
    fn one_bridge_at_a_time_brings_an_agent_up_to_date() {
        let folder = tempfile::tempdir().expect("folder");
        let keeps_in = folder.path();
        list(keeps_in, "2.0.0");
        let updated = || {
            let mut notes = Vec::new();
            bring_up_to_date("an-agent", keeps_in, |note| notes.push(note));
            notes
        };
        let held = alone("an-agent", keeps_in).expect("held").expect("alone");
        assert_eq!(updated(), Vec::<Value>::new());
        assert!(alone("../an-agent", keeps_in).expect("no such").is_none());
        drop(held);
        // It fails here, and the log says why. A program another test is just starting holds
        // the file too until it runs.
        let until = std::time::Instant::now() + Duration::from_secs(5);
        let mut notes = updated();
        while notes.is_empty() && std::time::Instant::now() < until {
            notes = updated();
        }
        let why = notes.last().and_then(|note| note["not-updated"].as_str());
        let why = why.expect("why");
        assert!(why.contains("could not be fetched"), "{notes:?}");
        // With the listed version here there is nothing to do.
        put(keeps_in, "2.0.0");
        assert_eq!(updated(), Vec::<Value>::new());
    }
}
