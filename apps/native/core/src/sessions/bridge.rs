//! The app's side of starting an agent through its bridge (ADR-0021): a session that starts a
//! known agent by its plain command starts the bridge for that agent in its place, so the
//! session is a conversation the app draws. A command with anything added runs as it is
//! typed, in the terminal: the flags are the agent's terminal program's.

use crate::terminal::agent::Agent;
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
