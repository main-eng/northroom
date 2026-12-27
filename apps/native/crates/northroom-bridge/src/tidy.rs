//! Taking out of the bridge's folder what nothing uses any more (ADR-0021): the log of a
//! conversation no session reads again, with its pictures, and a version of an agent's program
//! that no running program came from and that the one the registry lists has taken the place of.
//! Each version is a few hundred MB, and a log of a long session tens of MB.
//!
//! A session outlives the app under its keeper (ADR-0017), and one started before an update
//! goes on with the bridge and the agent's program it started with, which know nothing of
//! this. So what is in use is asked of the system, not of the bridges (`uses`): a log any
//! running program holds open is kept, and so is a version any running program was started
//! from, works in or holds a file of. When the system can't say, nothing is taken out.
//!
//! The app tidies as it opens a drive (`tidy`), told which conversations its sessions will
//! read; a bridge tidies the versions of its agent as it fetches a new one (`before_fetching`),
//! so the one replaced goes before its successor comes, which a nearly full disk needs.

use crate::{log, node, registry, run, start};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

mod uses;

/// What a tidy took out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tidied {
    /// The conversations whose logs were taken out.
    pub logs: Vec<String>,
    /// The agents' programs taken out, each as `<agent>/<version>`.
    pub programs: Vec<String>,
    /// What that freed, in bytes.
    pub bytes: u64,
    /// What could not be taken out, and why.
    pub left: Vec<String>,
}

impl Tidied {
    /// Whether nothing was taken out or tried.
    pub fn is_empty(&self) -> bool {
        self.logs.is_empty() && self.programs.is_empty() && self.left.is_empty()
    }

    /// What was taken out, as the bridge notes it in a log (`{"tidied": …}`).
    pub fn noted(&self) -> Value {
        json!({ "tidied": {
            "logs": self.logs, "programs": self.programs, "bytes": self.bytes, "left": self.left,
        } })
    }
}

/// Why nothing was taken out.
#[derive(Debug)]
pub enum Untidied {
    /// The system could not say what the running programs use.
    UsesUnknown(io::Error),
}

impl std::fmt::Display for Untidied {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UsesUnknown(error) => {
                write!(
                    formatter,
                    "what the running programs use is not known: {error}"
                )
            }
        }
    }
}

impl std::error::Error for Untidied {}

/// Takes out of `keeps_in`, the folder the bridge keeps its files in, the log of every
/// conversation not `named` that no running program holds open, and every version of an
/// agent's program that its registry, as kept there, does not list and no running program
/// uses. With no registry to read, every version is kept, and so is every version of an agent
/// whose listed one is not there yet: the next session starts the newest (`ready`). `named` are the conversations the
/// app's sessions read or take up again.
pub fn tidy(keeps_in: &Path, named: &HashSet<String>) -> Result<Tidied, Untidied> {
    // A folder not made yet holds nothing.
    let Ok(keeps_in) = fs::canonicalize(keeps_in) else {
        return Ok(Tidied::default());
    };
    // Listed before the registry is read, and both before the running programs are asked: a
    // log begun or a version fetched after is not among them, and a version is fetched only
    // after the registry that lists it is kept.
    let logs = logs_in(&keeps_in);
    let mut programs = programs_in(&keeps_in, None);
    let listed = start::kept_registry(&keeps_in).map(|kept| {
        let mut listed = registry::versions(&kept);
        // The app's own Node is no agent of the registry's: this version of the app lists it.
        listed.push((node::ID.to_owned(), node::VERSION.to_owned()));
        listed
    });
    keep_until_replaced(&mut programs, listed.as_deref().unwrap_or_default());
    let found = Found {
        logs,
        programs,
        listed,
    };
    let used = uses::under(&keeps_in).map_err(Untidied::UsesUnknown)?;
    Ok(taken_out(&found.unused(named, &used, uses::is_running)))
}

/// Leaves out of `programs`, which a tidy may take out, the versions of each agent whose
/// version in `listed` is not among them: nothing has taken their place yet.
fn keep_until_replaced(programs: &mut Vec<Program>, listed: &[(String, String)]) {
    let is_there = |agent: &str, version: &str| {
        programs.iter().any(|program| {
            program.agent == agent && program.holds == Holds::Version(version.to_owned())
        })
    };
    let awaited: Vec<&str> = listed
        .iter()
        .filter(|(agent, version)| !is_there(agent, version))
        .map(|(agent, _)| agent.as_str())
        .collect();
    programs.retain(|program| {
        matches!(program.holds, Holds::Fetching(_)) || !awaited.contains(&program.agent.as_str())
    });
}

/// Takes out of `keeps_in` the versions of `agent`'s program but `version`, the one about to be
/// fetched, that no running program uses.
pub(crate) fn before_fetching(
    keeps_in: &Path,
    agent: &str,
    version: &str,
) -> Result<Tidied, Untidied> {
    let Ok(keeps_in) = fs::canonicalize(keeps_in) else {
        return Ok(Tidied::default());
    };
    let found = Found {
        logs: Vec::new(),
        programs: programs_in(&keeps_in, Some(agent)),
        listed: Some(vec![(agent.to_owned(), version.to_owned())]),
    };
    let used = uses::under(&keeps_in).map_err(Untidied::UsesUnknown)?;
    Ok(taken_out(&found.unused(
        &HashSet::new(),
        &used,
        uses::is_running,
    )))
}

/// What the bridge's folder holds that a tidy may take out.
struct Found {
    /// Each conversation's log, by its id.
    logs: Vec<(String, PathBuf)>,
    programs: Vec<Program>,
    /// The version of each agent the registry lists, which a session started now runs; `None`
    /// with no registry to read.
    listed: Option<Vec<(String, String)>>,
}

/// A folder under an agent's in the programs' folder.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Program {
    agent: String,
    folder: PathBuf,
    holds: Holds,
}

/// What a folder under an agent's holds.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Holds {
    /// The agent's program at this version.
    Version(String),
    /// A version a bridge, by its process's id, is fetching and unpacking (`start::program`).
    Fetching(i32),
}

/// One thing a tidy takes out.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Unused {
    Log { id: String, file: PathBuf },
    Program { named: String, folder: PathBuf },
}

impl Found {
    /// What nothing uses: a log no conversation of `named` is, which no path of `used` is,
    /// and a program's folder no path of `used` is in, of a version the registry does not
    /// list or that a bridge no longer `running` was fetching.
    fn unused(
        &self,
        named: &HashSet<String>,
        used: &[PathBuf],
        running: impl Fn(i32) -> bool,
    ) -> Vec<Unused> {
        let logs = self
            .logs
            .iter()
            .filter(|(id, file)| !named.contains(id) && !used.iter().any(|path| path == file));
        let logs = logs.map(|(id, file)| Unused::Log {
            id: id.clone(),
            file: file.clone(),
        });
        let programs = self.programs.iter().filter(|program| {
            !used.iter().any(|path| path.starts_with(&program.folder))
                && self.replaced(program, &running)
        });
        let programs = programs.map(|program| Unused::Program {
            named: format!("{}/{}", program.agent, name_of(&program.folder)),
            folder: program.folder.clone(),
        });
        logs.chain(programs).collect()
    }

    /// Whether `program` is a version the registry no longer lists, or what a bridge no longer
    /// `running` was fetching.
    fn replaced(&self, program: &Program, running: &impl Fn(i32) -> bool) -> bool {
        match &program.holds {
            Holds::Version(version) => self.listed.as_ref().is_some_and(|listed| {
                !listed
                    .iter()
                    .any(|(agent, listed)| *agent == program.agent && listed == version)
            }),
            Holds::Fetching(process) => !running(*process),
        }
    }
}

/// The last part of `path`, as text.
fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The logs in `keeps_in`, by their conversations' ids. A file that is not one is left alone.
fn logs_in(keeps_in: &Path) -> Vec<(String, PathBuf)> {
    let folder = log::folder(keeps_in);
    plain_files(&folder)
        .into_iter()
        .filter_map(|file| {
            let id = file.to_str()?.strip_suffix(log::ENDING)?;
            run::is_id(id).then(|| (id.to_owned(), folder.join(&file)))
        })
        .collect()
}

/// The names of the plain files in `folder`; none when it can't be read.
fn plain_files(folder: &Path) -> Vec<std::ffi::OsString> {
    let Ok(listed) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let plain = listed
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
    plain.map(|entry| entry.file_name()).collect()
}

/// The folders of the agents' programs in `keeps_in`, of `agent` alone when it is named.
fn programs_in(keeps_in: &Path, agent: Option<&str>) -> Vec<Program> {
    let programs = start::programs(keeps_in);
    let agents = folders(&programs)
        .into_iter()
        .filter(|name| agent.is_none_or(|agent| agent == name));
    agents
        .flat_map(|agent| {
            let within = programs.join(&agent);
            folders(&within).into_iter().filter_map(move |name| {
                let holds = holds(&name)?;
                Some(Program {
                    agent: agent.clone(),
                    folder: within.join(&name),
                    holds,
                })
            })
        })
        .collect()
}

/// What a folder named `name` under an agent's holds; `None` for a name the bridge never gives.
fn holds(name: &str) -> Option<Holds> {
    if let Some((version, process)) = name.split_once(start::FETCHING) {
        let process = process.parse().ok()?;
        return start::is_name(version).then_some(Holds::Fetching(process));
    }
    start::is_name(name).then(|| Holds::Version(name.to_owned()))
}

/// The names of the folders in `folder` that the bridge could have named; none when it can't
/// be read. A link is not a folder.
fn folders(folder: &Path) -> Vec<String> {
    let Ok(listed) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let folders = listed
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    let names = folders.filter_map(|entry| entry.file_name().into_string().ok());
    names.filter(|name| start::is_name(name)).collect()
}

/// Takes out each of `unused`, saying what was and what could not be.
fn taken_out(unused: &[Unused]) -> Tidied {
    let mut tidied = Tidied::default();
    for each in unused {
        let (path, named) = match each {
            Unused::Log { id, file } => (file, id),
            Unused::Program { named, folder } => (folder, named),
        };
        let bytes = match each {
            Unused::Log { .. } => size_of(path) + size_of(&log::pictures(path)),
            Unused::Program { .. } => size_of(path),
        };
        let removed = match each {
            Unused::Log { .. } => log::remove(path),
            Unused::Program { .. } => fs::remove_dir_all(path),
        };
        match (removed, each) {
            (Ok(()), Unused::Log { .. }) => tidied.logs.push(named.clone()),
            (Ok(()), Unused::Program { .. }) => tidied.programs.push(named.clone()),
            (Err(error), _) if error.kind() == io::ErrorKind::NotFound => continue,
            (Err(error), _) => {
                tidied.left.push(format!("{}: {error}", path.display()));
                continue;
            }
        }
        tidied.bytes += bytes;
    }
    tidied
}

/// How many bytes the files at and under `path` hold, links not followed.
fn size_of(path: &Path) -> u64 {
    let Ok(details) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !details.is_dir() {
        return details.len();
    }
    let Ok(listed) = fs::read_dir(path) else {
        return 0;
    };
    listed.flatten().map(|entry| size_of(&entry.path())).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(agent: &str, name: &str) -> Program {
        Program {
            agent: agent.to_owned(),
            folder: PathBuf::from(format!("/k/programs/{agent}/{name}")),
            holds: holds(name).expect("a name the bridge gives"),
        }
    }

    fn found(listed: Option<&[(&str, &str)]>) -> Found {
        let log = |id: &str| {
            (
                id.to_owned(),
                PathBuf::from(format!("/k/conversations/{id}.jsonl")),
            )
        };
        Found {
            logs: vec![log("ended"), log("resumed"), log("live")],
            programs: vec![
                program("claude-acp", "0.117.0"),
                program("claude-acp", "0.117.1"),
                program("claude-acp", "0.118.1"),
                program("claude-acp", "0.118.1.fetching-41"),
                program("claude-acp", "0.118.1.fetching-42"),
                program("codex-acp", "2.16.1"),
            ],
            listed: listed.map(|listed| {
                listed
                    .iter()
                    .map(|(agent, version)| ((*agent).to_owned(), (*version).to_owned()))
                    .collect()
            }),
        }
    }

    fn names(unused: &[Unused]) -> Vec<&str> {
        unused
            .iter()
            .map(|each| match each {
                Unused::Log { id, .. } => id.as_str(),
                Unused::Program { named, .. } => named.as_str(),
            })
            .collect()
    }

    #[test]
    fn what_a_running_program_uses_and_what_a_session_reads_are_kept() {
        let listed = [("claude-acp", "0.118.1"), ("codex-acp", "2.16.1")];
        let found = found(Some(&listed));
        let named = HashSet::from(["resumed".to_owned()]);
        // A session started before the update runs 0.117.0 still, under its old bridge, which
        // holds its log open; bridge 41 is still fetching.
        let used = [
            PathBuf::from("/k/programs/claude-acp/0.117.0/claude-agent-acp"),
            PathBuf::from("/k/conversations/live.jsonl"),
        ];
        let unused = found.unused(&named, &used, |process| process == 41);
        assert_eq!(
            names(&unused),
            [
                "ended",
                "claude-acp/0.117.1",
                "claude-acp/0.118.1.fetching-42"
            ]
        );
        // With nothing running, the old version and the log no session reads go too.
        let unused = found.unused(&named, &[], |_| false);
        assert_eq!(
            names(&unused),
            [
                "ended",
                "live",
                "claude-acp/0.117.0",
                "claude-acp/0.117.1",
                "claude-acp/0.118.1.fetching-41",
                "claude-acp/0.118.1.fetching-42",
            ]
        );
    }

    #[test]
    fn with_no_registry_to_read_every_version_is_kept() {
        let unused = found(None).unused(&HashSet::new(), &[], |_| true);
        assert_eq!(names(&unused), ["ended", "resumed", "live"]);
    }

    #[test]
    fn only_folders_the_bridge_names_are_its_own() {
        assert_eq!(holds("0.118.1"), Some(Holds::Version("0.118.1".to_owned())));
        assert_eq!(holds("0.118.1.fetching-42"), Some(Holds::Fetching(42)));
        for other in [".hidden", "0.1.fetching-", "0.1.fetching-x", "a b", ".."] {
            assert_eq!(holds(other), None, "{other}");
        }
    }

    #[test]
    fn a_tidy_takes_out_what_nothing_uses_and_says_what_it_freed() {
        let folder = tempfile::tempdir().expect("folder");
        let keeps_in = folder.path();
        let registry = json!({ "agents": [{ "id": "an-agent", "version": "2.0.0" }] });
        fs::write(keeps_in.join("registry.json"), registry.to_string()).expect("registry");
        let versions = keeps_in.join("programs").join("an-agent");
        for version in ["1.0.0", "2.0.0"] {
            fs::create_dir_all(versions.join(version)).expect("a version");
            fs::write(versions.join(version).join("agent"), "1234").expect("its program");
        }
        let logs = keeps_in.join("conversations");
        fs::create_dir_all(&logs).expect("logs");
        for id in ["3f2a-c91", "kept-one"] {
            fs::write(logs.join(format!("{id}.jsonl")), "{}\n").expect("a log");
        }
        for id in ["3f2a-c91", "kept-one"] {
            fs::create_dir(logs.join(id)).expect("pictures");
            fs::write(logs.join(id).join("a.png"), "12345").expect("a picture");
        }
        // What is not the bridge's is left alone.
        fs::write(logs.join("notes.txt"), "mine").expect("a file");
        fs::write(versions.join("README"), "mine").expect("a file");
        let held = fs::File::open(logs.join("kept-one.jsonl")).expect("held open");

        // 2.0.0 is listed before it is fetched: 1.0.0 is what the next session starts.
        fs::rename(versions.join("2.0.0"), keeps_in.join("apart")).expect("not fetched yet");
        let early = HashSet::from(["3f2a-c91".to_owned()]);
        assert!(tidy(keeps_in, &early).expect("tidied").is_empty());
        fs::rename(keeps_in.join("apart"), versions.join("2.0.0")).expect("fetched");

        let tidied = tidy(keeps_in, &HashSet::new()).expect("tidied");
        assert_eq!(tidied.logs, ["3f2a-c91"]);
        assert_eq!(tidied.programs, ["an-agent/1.0.0"]);
        assert_eq!(tidied.bytes, 3 + 5 + 4);
        // A log's pictures go with it, and stay with one that stays.
        assert!(!logs.join("3f2a-c91").exists() && logs.join("kept-one/a.png").exists());
        assert!(tidied.left.is_empty());
        assert!(versions.join("2.0.0/agent").exists() && logs.join("kept-one.jsonl").exists());
        assert!(logs.join("notes.txt").exists() && versions.join("README").exists());
        drop(held);
        // Named, a log no program holds is kept too; and a folder not made yet holds nothing.
        let named = HashSet::from(["kept-one".to_owned()]);
        assert!(tidy(keeps_in, &named).expect("tidied").is_empty());
        let nowhere = keeps_in.join("not-made");
        assert_eq!(tidy(&nowhere, &named).expect("nothing"), Tidied::default());
    }
}
