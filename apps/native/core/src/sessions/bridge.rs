//! The app's side of starting an agent through its bridge (ADR-0021): a session that starts a
//! known agent by its plain command starts the bridge for that agent in its place, so the
//! session is a conversation the app draws. A command with anything added runs as it is
//! typed, in the terminal: the flags are the agent's terminal program's.

use crate::terminal::agent::Agent;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The bridge's program, when it is where the app's own is. Only macOS and Linux have one.
pub(crate) fn program() -> Option<PathBuf> {
    if cfg!(not(unix)) {
        return None;
    }
    let program = std::env::current_exe()
        .ok()?
        .parent()?
        .join(northroom_bridge::PROGRAM);
    program.is_file().then_some(program)
}

/// What a session started for `command` runs: the bridge for the known agent `command` starts
/// with nothing added, else `command` as it is.
pub fn through(command: &str) -> String {
    let keeps_in = crate::paths::get().bridge();
    let bridged = program().and_then(|program| bridged(command, &program, &keeps_in));
    bridged.unwrap_or_else(|| command.to_owned())
}

/// The command that has the bridge at `program`, keeping its files in `keeps_in`, run the
/// known agent that `command` starts with nothing added. `None` for any other command, and
/// for an agent the bridge can't start.
fn bridged(command: &str, program: &Path, keeps_in: &Path) -> Option<String> {
    let plain = command.trim();
    let agent = Agent::ALL
        .into_iter()
        .find(|agent| agent.programs()[0] == plain)?;
    Some(format!(
        "{} {} {} {}",
        quoted(&program.to_string_lossy()),
        agent.bridged()?,
        northroom_bridge::KEEPS_IN,
        quoted(&keeps_in.to_string_lossy()),
    ))
}

/// Deletes the log the bridge keeps of `conversation` in the folder it `keeps_in`, as the
/// conversation's session ends: nothing reads it after. A bridge still writing it writes
/// into a file that is gone when it stops. An id that is not one names no file.
pub fn forget(keeps_in: &Path, conversation: &str) {
    if crate::terminal::resume::is_conversation_id(conversation) {
        let _ = std::fs::remove_file(northroom_bridge::log::file(keeps_in, conversation));
    }
}

/// The conversations the app's sessions take up again at their next start: each named by the
/// command a session kept to resume its agent as the app quit (`transcript::keep_resume`), in
/// the app data of every drive under `support`, and in `metadata`, the open drive's, which a
/// check keeps elsewhere. Read before the sessions start, since each takes its command.
pub(crate) fn resumed(support: &Path, metadata: Option<&Path>) -> HashSet<String> {
    let drives = crate::drive::selection::metadata_directories(support);
    let commands = drives
        .iter()
        .map(PathBuf::as_path)
        .chain(metadata)
        .flat_map(crate::terminal::transcript::kept_resumes);
    commands.filter_map(|command| taken_up(&command)).collect()
}

/// The conversation a resume `command` has the bridge take up: the id after its last
/// `--resumes`, which the app puts at the command's end (`terminal::resume`). `None` for a
/// command of an agent's own program.
fn taken_up(command: &str) -> Option<String> {
    let words: Vec<&str> = command.split_whitespace().collect();
    let pair = words
        .windows(2)
        .rfind(|pair| pair[0] == northroom_bridge::RESUMES)?;
    crate::terminal::resume::is_conversation_id(pair[1]).then(|| pair[1].to_owned())
}

/// Takes out of the folder the bridge `keeps_in`, on a thread of its own, the logs of
/// conversations no session reads and the agents' programs nothing runs
/// (`northroom_bridge::tidy`). `named` are the conversations the app's sessions read or take
/// up again. What was taken out, or why nothing was, goes to the diagnostic log.
#[cfg(unix)]
pub(crate) fn tidy(keeps_in: PathBuf, named: HashSet<String>) {
    use crate::diagnostics::{write_with, Level};
    let tidying = std::thread::Builder::new()
        .name("tidy the agents' folder".to_owned())
        .spawn(
            move || match northroom_bridge::tidy::tidy(&keeps_in, &named) {
                Ok(tidied) if tidied.is_empty() => {}
                Ok(tidied) => write_with(
                    Level::Info,
                    "the agents' folder was tidied",
                    &tidied.noted(),
                ),
                Err(why) => write_with(
                    Level::Warn,
                    "the agents' folder was not tidied",
                    &serde_json::json!({ "why": why.to_string() }),
                ),
            },
        );
    if let Err(error) = tidying {
        eprintln!("the agents' folder was not tidied: {error}");
    }
}

/// Windows has no bridge (ADR-0021), so nothing of it to tidy.
#[cfg(not(unix))]
pub(crate) fn tidy(_: PathBuf, _: HashSet<String>) {}

/// `text` as one shell word: in single quotes, each quote in it closed and escaped.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_agent_s_plain_command_runs_the_bridge_for_it() {
        let program = Path::new("/Applications/Northroom.app/Contents/MacOS/northroom-bridge");
        let keeps_in = Path::new("/Users/some one/Library/Application Support/Northroom/agents");
        let through = |command: &str| bridged(command, program, keeps_in);
        assert_eq!(
            through("claude").as_deref(),
            Some(
                "'/Applications/Northroom.app/Contents/MacOS/northroom-bridge' claude-acp \
                 --keeps-in '/Users/some one/Library/Application Support/Northroom/agents'"
            )
        );
        assert!(through(" grok ").expect("grok").contains(" grok-build "));
        // What the bridge is started as names the agent it runs.
        let words: Vec<String> = ["northroom-bridge", "codex-acp", "--keeps-in", "/x"]
            .iter()
            .map(|word| (*word).to_owned())
            .collect();
        assert_eq!(Agent::running(&words), Some(Agent::Codex));
        assert!(Agent::runs_bridge(&words));
        // Anything added is the terminal program's, and so is a command the app does not know.
        for command in ["claude --model opus", "aider", "", "cursor-agent"] {
            assert_eq!(through(command), None, "{command}");
        }
        // Cursor's own program is not one the bridge can start: its session is a terminal.
        assert_eq!(through("agent"), None);
    }

    #[test]
    fn the_conversations_every_drive_s_sessions_take_up_again_are_named() {
        let support = tempfile::tempdir().expect("the app's folder");
        let drive = |path: &str| {
            crate::drive::selection::metadata_directory(support.path(), Path::new(path))
        };
        let (one, other) = (drive("/Drive"), drive("/Other drive"));
        let check = tempfile::tempdir().expect("a check's app data");
        let keep = |metadata: &Path, id: &str, command: &str| {
            crate::terminal::transcript::keep_resume(metadata, id, Some(command)).expect("kept");
        };
        let bridge = "'/A/northroom-bridge' claude-acp --keeps-in '/k'";
        keep(
            &one,
            "session-1",
            &format!("cd '/Drive' && {bridge} --resumes 3f2a-c91"),
        );
        keep(&other, "session-4", &format!("{bridge} --resumes 77b0-e12"));
        keep(
            check.path(),
            "session-0",
            &format!("{bridge} --resumes c4ec-k01"),
        );
        // An agent's own program's command names no log, nor does a folder's name.
        keep(&one, "session-2", "cd '/Drive' && codex resume --last");
        keep(
            &one,
            "session-3",
            "cd '/a --resumes b' && claude --resume 6fd3",
        );
        let named = resumed(support.path(), Some(check.path()));
        let mut named: Vec<String> = named.into_iter().collect();
        named.sort();
        assert_eq!(named, ["3f2a-c91", "77b0-e12", "c4ec-k01"]);
        // A session that took its command names it no more.
        crate::terminal::transcript::take_resume(&other, "session-4");
        assert!(!resumed(support.path(), None).contains("77b0-e12"));
    }

    #[test]
    fn a_conversation_s_log_goes_with_its_session_and_nothing_else_does() {
        let keeps_in = tempfile::tempdir().expect("folder");
        let log = |id: &str| northroom_bridge::log::file(keeps_in.path(), id);
        for id in ["3f2a-c91", "another"] {
            northroom_bridge::log::Log::open(&log(id)).expect("a log");
        }
        let beside = keeps_in.path().join("registry.json");
        std::fs::write(&beside, "{}").expect("a file");

        forget(keeps_in.path(), "3f2a-c91");
        assert!(!log("3f2a-c91").exists());
        assert!(log("another").exists());
        // No id, and no id that reaches out of the folder, deletes anything.
        forget(keeps_in.path(), "../registry");
        forget(keeps_in.path(), "");
        forget(keeps_in.path(), "gone");
        assert!(beside.exists() && log("another").exists());
    }
}
