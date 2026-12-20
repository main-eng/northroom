//! The app's side of starting an agent through its bridge (ADR-0021): a session that starts a
//! known agent by its plain command starts the bridge for that agent in its place, so the
//! session is a conversation the app draws. So does a command whose every flag chooses what
//! the agent's conversation has an option for (`chooses`: its mode, its model, its effort),
//! and the conversation starts with those options set. A command with anything else added
//! runs as it is typed, in the terminal: those flags are the agent's terminal program's.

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

/// A flag of an agent's terminal program that chooses what its conversation has an option
/// for.
struct Chooses {
    /// The flag, followed by its value when this is one value of a flag that takes several
    /// (`--permission-mode plan`).
    said: &'static [&'static str],
    /// The option, by the id the agent's adapter gives it.
    option: &'static str,
    /// What the option is set to. `None` for the word after the flag (`--model opus`).
    value: Option<&'static str>,
}

impl Chooses {
    const fn of(said: &'static [&'static str], option: &'static str, value: &'static str) -> Self {
        Self {
            said,
            option,
            value: Some(value),
        }
    }

    const fn named(flag: &'static [&'static str], option: &'static str) -> Self {
        Self {
            said: flag,
            option,
            value: None,
        }
    }

    /// The option the first of `words` set, and how many of them said so. `None` when they
    /// begin with something else.
    fn taken(&self, words: &[&str]) -> Option<(Set, usize)> {
        match (self.value, words) {
            (Some(value), _) if words.starts_with(self.said) => {
                Some(((self.option, value.to_owned()), self.said.len()))
            }
            (None, [flag, value, ..]) if self.said == [*flag] && is_value(value) => {
                Some(((self.option, (*value).to_owned()), 2))
            }
            _ => None,
        }
    }

    /// The words of the agent's own program that set `option` to `value`, when this flag
    /// does.
    fn says(&self, option: &str, value: &str) -> Option<Vec<String>> {
        let own = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        match self.value {
            _ if self.option != option => None,
            Some(sets) => (sets == value).then(|| own(self.said)),
            None => Some(own(&[self.said[0], value])),
        }
    }
}

/// An option of an agent's and the value it is set to.
type Set = (&'static str, String);

/// The flags of `agent`'s terminal program that choose what its conversation has an option
/// for, the one a person is likelier to type first. Each id and value is one the agent's
/// adapter was seen to take (Claude's 0.118.1 and Codex's 2.16.1, 2026-12-20); an agent
/// whose adapter was not run has none, and its command with flags stays a terminal.
fn chooses(agent: Agent) -> &'static [Chooses] {
    const CLAUDE: &[Chooses] = &[
        Chooses::of(
            &["--dangerously-skip-permissions"],
            "mode",
            "bypassPermissions",
        ),
        Chooses::of(
            &["--permission-mode", "bypassPermissions"],
            "mode",
            "bypassPermissions",
        ),
        Chooses::of(&["--permission-mode", "acceptEdits"], "mode", "acceptEdits"),
        Chooses::of(&["--permission-mode", "auto"], "mode", "auto"),
        Chooses::of(&["--permission-mode", "plan"], "mode", "plan"),
        Chooses::of(&["--permission-mode", "manual"], "mode", "default"),
        Chooses::named(&["--model"], "model"),
        Chooses::named(&["--effort"], "effort"),
    ];
    const CODEX: &[Chooses] = &[
        Chooses::of(
            &["--dangerously-bypass-approvals-and-sandbox"],
            "mode",
            "agent-full-access",
        ),
        Chooses::named(&["--model"], "model"),
        Chooses::named(&["-m"], "model"),
    ];
    match agent {
        Agent::Claude => CLAUDE,
        Agent::Codex => CODEX,
        Agent::Cursor | Agent::Antigravity | Agent::OpenCode | Agent::Gemini | Agent::Grok => &[],
    }
}

/// Whether `word` can be the value of a flag: a name, of letters, digits and `-_.:`, that is
/// not itself a flag. Anything a shell would read differently than it is written is none.
fn is_value(word: &str) -> bool {
    let named = |letter: char| letter.is_ascii_alphanumeric() || "-_.:".contains(letter);
    !word.is_empty() && !word.starts_with('-') && word.chars().all(named)
}

/// A flag written with its value (`--model=opus`) as the two words that say the same; any
/// other word as it is.
fn apart(word: &str) -> Vec<&str> {
    match word.split_once('=') {
        Some((flag, value)) if flag.starts_with("--") => vec![flag, value],
        _ => vec![word],
    }
}

/// The options the `flags` typed after `agent`'s program choose, in their order. `None` when
/// one of them is anything else: a flag with no option to it, a prompt, a subcommand.
fn chosen(agent: Agent, flags: &[&str]) -> Option<Vec<Set>> {
    let words: Vec<&str> = flags.iter().flat_map(|flag| apart(flag)).collect();
    let mut rest = words.as_slice();
    let mut sets = Vec::new();
    while !rest.is_empty() {
        let (set, said) = chooses(agent)
            .iter()
            .find_map(|choice| choice.taken(rest))?;
        sets.push(set);
        rest = &rest[said..];
    }
    Some(sets)
}

/// The flags of `agent`'s own program that choose what the bridge started as `launched` was
/// told its conversation starts with: with the agent's name before them, the command that
/// starts the same conversation again (`terminal::resume::again`).
pub(crate) fn flags(agent: Agent, launched: &[String]) -> Vec<String> {
    let sets = launched
        .windows(2)
        .filter(|pair| pair[0] == northroom_bridge::SETS)
        .filter_map(|pair| pair[1].split_once('='));
    sets.filter_map(|(option, value)| {
        chooses(agent)
            .iter()
            .find_map(|choice| choice.says(option, value))
    })
    .flatten()
    .collect()
}

/// What a session started for `command` runs: the bridge for the known agent `command` starts
/// with nothing added but what its conversation has options for, else `command` as it is.
pub fn through(command: &str) -> String {
    let keeps_in = crate::paths::get().bridge();
    let bridged = program().and_then(|program| bridged(command, &program, &keeps_in));
    bridged.unwrap_or_else(|| command.to_owned())
}

/// The command that has the bridge at `program`, keeping its files in `keeps_in`, run the
/// known agent that `command` starts, its conversation starting with what the command's
/// flags choose (`chosen`). `None` for any other command, and for an agent the bridge can't
/// start.
fn bridged(command: &str, program: &Path, keeps_in: &Path) -> Option<String> {
    let mut words = command.split_whitespace();
    let name = words.next()?;
    let agent = Agent::ALL
        .into_iter()
        .find(|agent| agent.programs()[0] == name)?;
    let flags: Vec<&str> = words.collect();
    let sets = chosen(agent, &flags)?;
    let mut run = format!(
        "{} {} {} {}",
        quoted(&program.to_string_lossy()),
        agent.bridged()?,
        northroom_bridge::KEEPS_IN,
        quoted(&keeps_in.to_string_lossy()),
    );
    for (option, value) in sets {
        let set = quoted(&format!("{option}={value}"));
        run.push_str(&format!(" {} {set}", northroom_bridge::SETS));
    }
    Some(run)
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
        // A command the app does not know is its own program's.
        for command in ["aider", "", "cursor-agent"] {
            assert_eq!(through(command), None, "{command}");
        }
        // Cursor's own program is not one the bridge can start: its session is a terminal.
        assert_eq!(through("agent"), None);
    }

    /// The words a bridge started for `command` runs with, as its shell passes them.
    fn launched(command: &str) -> Option<Vec<String>> {
        let run = bridged(command, Path::new("/A/northroom-bridge"), Path::new("/k"))?;
        Some(run.split(' ').map(|word| word.replace('\'', "")).collect())
    }

    #[test]
    fn flags_that_choose_an_option_start_the_conversation_with_it() {
        let sets = |command: &str| {
            let words = launched(command)?;
            assert_eq!(
                words[..4],
                ["/A/northroom-bridge", words[1].as_str(), "--keeps-in", "/k"]
            );
            let sets: Vec<String> = words[4..]
                .chunks(2)
                .map(|set| {
                    assert_eq!(set[0], "--sets", "{command}");
                    set[1].clone()
                })
                .collect();
            Some(sets.join(" "))
        };
        let starts = |command: &str| sets(command).unwrap_or_else(|| panic!("{command}"));
        // The owner's own command, 2026-12-20: a conversation, with nothing asked.
        assert_eq!(
            starts("claude --dangerously-skip-permissions"),
            "mode=bypassPermissions"
        );
        assert_eq!(starts("claude --permission-mode plan"), "mode=plan");
        // Claude's program calls "manual" the mode its adapter calls "default".
        assert_eq!(starts("claude --permission-mode=manual"), "mode=default");
        assert_eq!(
            starts("claude --model opus --effort=high --permission-mode auto"),
            "model=opus effort=high mode=auto"
        );
        assert_eq!(
            starts("codex -m gpt-6.2-sol --dangerously-bypass-approvals-and-sandbox"),
            "model=gpt-6.2-sol mode=agent-full-access"
        );
        assert_eq!(starts(" claude "), "");
        // Each word reaches the shell quoted.
        let run = bridged("claude --model opus", Path::new("/A/b"), Path::new("/k"));
        assert_eq!(
            run.as_deref(),
            Some("'/A/b' claude-acp --keeps-in '/k' --sets 'model=opus'")
        );

        // A flag with no option to it, a mode the adapter has not, a value a shell would
        // read, a prompt, a subcommand, a flag without its value: the agent's own program
        // runs, in the terminal, as typed.
        for command in [
            "claude --add-dir /tmp",
            "claude --dangerously-skip-permissions --verbose",
            "claude --permission-mode dontAsk",
            "claude --permission-mode",
            "claude --model",
            "claude --model $(id)",
            "claude --model 'opus'",
            "claude --model --effort",
            "claude fix-the-build",
            "claude --resume 3f2a-c91",
            "codex --sandbox read-only",
            "codex resume --last",
            // A flag of another agent's, and an agent whose adapter was never run.
            "codex --dangerously-skip-permissions",
            "claude -m opus",
            "gemini --yolo",
            "grok --model grok-4",
        ] {
            assert_eq!(sets(command), None, "{command}");
        }
    }

    #[test]
    fn the_command_that_starts_a_conversation_again_has_the_flags_it_started_with() {
        let again = |command: &str, agent: Agent| {
            let words = launched(command).unwrap_or_else(|| panic!("{command}"));
            assert_eq!(Agent::running(&words), Some(agent), "{command}");
            crate::terminal::resume::again(agent, &words)
        };
        for command in [
            "claude",
            "claude --dangerously-skip-permissions",
            "claude --permission-mode plan --model opus --effort high",
            "claude --permission-mode manual",
        ] {
            assert_eq!(again(command, Agent::Claude), command);
        }
        let codex = "codex --model gpt-6.2-sol --dangerously-bypass-approvals-and-sandbox";
        assert_eq!(again(codex, Agent::Codex), codex);
        // Said another way, it is the same conversation: the shorter flag starts it again.
        assert_eq!(
            again("claude --permission-mode=bypassPermissions", Agent::Claude),
            "claude --dangerously-skip-permissions"
        );
        assert_eq!(
            again("codex -m gpt-6.2-sol", Agent::Codex),
            "codex --model gpt-6.2-sol"
        );
        // An option no flag of the agent's sets is left out.
        let words: Vec<String> = ["northroom-bridge", "claude-acp", "--sets", "fast=on"]
            .iter()
            .map(|word| (*word).to_owned())
            .collect();
        assert_eq!(
            crate::terminal::resume::again(Agent::Claude, &words),
            "claude"
        );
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
