//! The command that opens an agent's conversation again after a relaunch, typed into the
//! terminal's first new shell: `claude --resume <id>`, `codex resume --last`, and so on, with
//! the flags the agent was started with. Every value that reaches the shell is checked or
//! quoted: the id comes from the agent's hook through the terminal's output.
//!
//! An agent whose hook reports its conversation (Claude Code) resumes that conversation. The
//! others resume the latest one in the folder they ran in, which each keeps per folder; two of
//! the same agent in one folder can't tell theirs apart, so neither resumes (`unclaimed`).

use crate::terminal::agent::Agent;
use crate::terminal::launch::{ShellKind, HOST_SHELL};
use std::path::Path;

/// A flag that carries over to the resumed agent.
#[derive(Clone, Copy)]
enum Flag {
    /// A flag on its own (`--yolo`).
    Switch(&'static str),
    /// A flag followed by its value, as the next argument or after `=` (`--model opus`).
    Valued(&'static str),
}

impl Flag {
    fn name(self) -> &'static str {
        match self {
            Self::Switch(name) | Self::Valued(name) => name,
        }
    }
}

/// How one agent resumes: the arguments that pick a conversation, followed by its id
/// (`by_id`), the arguments that take the folder's latest, and the flags that carry over.
/// Every other argument, the first prompt included, is left out: a resumed agent waits for the
/// person.
struct Way {
    by_id: &'static [&'static str],
    latest: &'static [&'static str],
    flags: &'static [Flag],
}

fn way(agent: Agent) -> Way {
    use Flag::{Switch, Valued};
    match agent {
        Agent::Claude => Way {
            by_id: &["--resume"],
            latest: &["--continue"],
            flags: &[
                Switch("--dangerously-skip-permissions"),
                Valued("--permission-mode"),
                Valued("--model"),
                Valued("--add-dir"),
            ],
        },
        Agent::Codex => Way {
            by_id: &["resume"],
            latest: &["resume", "--last"],
            flags: &[
                Valued("--model"),
                Valued("-m"),
                Valued("--sandbox"),
                Valued("-s"),
                Valued("--ask-for-approval"),
                Valued("-a"),
                Switch("--dangerously-bypass-approvals-and-sandbox"),
                Valued("--add-dir"),
                Valued("--profile"),
                Valued("-p"),
                Switch("--search"),
            ],
        },
        Agent::Gemini => Way {
            by_id: &["--resume"],
            latest: &["--resume", "latest"],
            flags: &[
                Valued("--model"),
                Valued("-m"),
                Switch("--yolo"),
                Switch("-y"),
                Valued("--approval-mode"),
                Valued("--include-directories"),
                Switch("--sandbox"),
                Switch("-s"),
            ],
        },
        Agent::Cursor => Way {
            by_id: &["--resume"],
            latest: &["--continue"],
            flags: &[
                Valued("--model"),
                Switch("--force"),
                Switch("-f"),
                Switch("--yolo"),
                Valued("--sandbox"),
                Valued("--mode"),
                Switch("--plan"),
                Switch("--approve-mcps"),
                Switch("--trust"),
            ],
        },
        Agent::OpenCode => Way {
            by_id: &["--session"],
            latest: &["--continue"],
            flags: &[Valued("--model"), Valued("-m"), Valued("--agent")],
        },
        Agent::Grok => Way {
            by_id: &["--resume"],
            latest: &["--continue"],
            flags: &[
                Valued("--model"),
                Valued("-m"),
                Switch("--always-approve"),
                Valued("--permission-mode"),
                Valued("--reasoning-effort"),
                Valued("--sandbox"),
            ],
        },
        Agent::Copilot => Way {
            by_id: &["--resume"],
            latest: &["--continue"],
            flags: &[
                Valued("--model"),
                Valued("--mode"),
                Valued("--reasoning-effort"),
                Valued("--agent"),
                Valued("--add-dir"),
                Switch("--plan"),
                Switch("--yolo"),
                Switch("--allow-all"),
                Switch("--allow-all-tools"),
            ],
        },
        Agent::Antigravity => Way {
            by_id: &["--conversation"],
            latest: &["--continue"],
            flags: &[
                Switch("--dangerously-skip-permissions"),
                Valued("--mode"),
                Valued("--model"),
                Valued("--add-dir"),
                Valued("--effort"),
                Switch("--sandbox"),
            ],
        },
    }
}

/// The longest conversation id accepted.
const ID_MAX_CHARS: usize = 128;

/// Whether `id` can be a conversation id: letters, digits, '-' and '_', and not too long.
pub fn is_conversation_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= ID_MAX_CHARS
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// What resumes one terminal's agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resume {
    /// The command typed into the terminal's first new shell.
    pub command: String,
    /// For a resume of the folder's latest conversation: the agent and folder, which no other
    /// terminal may share (`unclaimed`). `None` for a conversation named by its id.
    latest_in: Option<(Agent, String)>,
}

/// How `agent`, started as `launched` in `folder`, resumes: its `conversation` when its hook
/// reported one, else the latest in `folder`. `None` without a folder for the latest, or with
/// a conversation id that is not one.
pub fn command(
    agent: Agent,
    conversation: Option<&str>,
    folder: Option<&str>,
    launched: &[String],
) -> Option<Resume> {
    command_in(HOST_SHELL, agent, conversation, folder, launched)
}

/// `command`, for a `shell` of either kind.
fn command_in(
    shell: ShellKind,
    agent: Agent,
    conversation: Option<&str>,
    folder: Option<&str>,
    launched: &[String],
) -> Option<Resume> {
    if Agent::runs_bridge(launched) {
        return bridged(shell, conversation?, folder, launched);
    }
    let way = way(agent);
    let (picked, latest_in): (Vec<String>, _) = match conversation {
        Some(id) if is_conversation_id(id) => (
            way.by_id
                .iter()
                .copied()
                .chain(std::iter::once(id))
                .map(str::to_owned)
                .collect(),
            None,
        ),
        Some(_) => return None,
        None => (
            way.latest.iter().map(|&word| word.to_owned()).collect(),
            Some((agent, folder?.to_owned())),
        ),
    };
    let mut words = vec![agent.started_as(launched).to_owned()];
    words.extend(picked);
    words.extend(carried(shell, &way, launched));
    let run = words.join(" ");
    Some(Resume {
        command: match folder {
            Some(folder) => shell.running_in(folder, &run),
            None => run,
        },
        latest_in,
    })
}

/// How the app's bridge, started as `launched`, takes `conversation` up again: as it was
/// started, each word quoted, told which conversation. `None` for an id that is not one.
fn bridged(
    shell: ShellKind,
    conversation: &str,
    folder: Option<&str>,
    launched: &[String],
) -> Option<Resume> {
    if !is_conversation_id(conversation) {
        return None;
    }
    // One that was itself taken up says which conversation, and is told again here.
    let resumed = launched
        .iter()
        .position(|word| word == northroom_bridge::RESUMES);
    // The bridge is the one beside the app as it runs now, where there is one: the app may be
    // somewhere else than when the session started (an AppImage is, at every launch).
    let own = crate::sessions::bridge::program().map(|own| own.to_string_lossy().into_owned());
    let mut words: Vec<String> = launched
        .iter()
        .enumerate()
        .filter(|(at, _)| resumed.is_none_or(|resumed| *at != resumed && *at != resumed + 1))
        .map(|(at, word)| shell.quoted(own.as_ref().filter(|_| at == 0).unwrap_or(word)))
        .collect();
    words.extend([
        northroom_bridge::RESUMES.to_owned(),
        conversation.to_owned(),
    ]);
    let run = shell.starting(&words.join(" "));
    Some(Resume {
        command: match folder {
            Some(folder) => shell.running_in(folder, &run),
            None => run,
        },
        latest_in: None,
    })
}

/// `command`, a resume command kept until the app started again, with the app's bridge in it, if it
/// starts one, as the one at `program` now. The one it names may be gone since: an AppImage is
/// somewhere else at every launch, and on Windows each version has a copy of its own.
pub fn with_bridge(shell: ShellKind, command: &str, program: &Path) -> String {
    // Its word is the one that ends with its name and has another in quotes after it, which no
    // folder the command goes to first has.
    let ending = format!(
        "{}{}' '",
        northroom_bridge::PROGRAM,
        std::env::consts::EXE_SUFFIX
    );
    let Some(ends) = command.find(&ending).map(|at| at + ending.len() - 2) else {
        return command.to_owned();
    };
    let begins = command[..ends].rfind("& '").map_or(0, |at| at + 2);
    let program = shell.quoted(&program.to_string_lossy());
    format!("{}{program}{}", &command[..begins], &command[ends..])
}

/// The conversation a resume `command` (`command`) names by its id, if it names one.
pub fn conversation_of(command: &str) -> Option<&str> {
    let words: Vec<&str> = command.split_whitespace().collect();
    let picks = |word: &str| {
        word == northroom_bridge::RESUMES
            || Agent::ALL.iter().any(|&agent| way(agent).by_id == [word])
    };
    words
        .windows(2)
        .find(|pair| picks(pair[0]) && is_conversation_id(pair[1]))
        .map(|pair| pair[1])
}

/// Which of `resumes` may run: all but those resuming the latest conversation of an agent in a
/// folder another of them shares, since each would take the same one.
pub fn unclaimed<T>(resumes: Vec<(T, Resume)>) -> Vec<(T, Resume)> {
    let shared = |key: &(Agent, String)| {
        resumes
            .iter()
            .filter(|(_, other)| other.latest_in.as_ref() == Some(key))
            .count()
            > 1
    };
    let keep: Vec<bool> = resumes
        .iter()
        .map(|(_, resume)| !resume.latest_in.as_ref().is_some_and(shared))
        .collect();
    resumes
        .into_iter()
        .zip(keep)
        .filter_map(|(each, kept)| kept.then_some(each))
        .collect()
}

/// The command that starts `agent` afresh as it was `launched`: the name it was started under
/// and the flags that carry over, without its first prompt or the conversation it opened. For
/// one the app's bridge runs, the flags that choose what its conversation started with.
pub fn again(agent: Agent, launched: &[String]) -> String {
    let mut words = vec![agent.started_as(launched).to_owned()];
    if Agent::runs_bridge(launched) {
        words.extend(crate::sessions::bridge::flags(agent, launched));
    } else {
        words.extend(carried(HOST_SHELL, &way(agent), launched));
    }
    words.join(" ")
}

/// The command (`again`) of the agent started most lately in any terminal since the app
/// started.
static STARTED_LAST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Records that `agent` took a terminal's foreground, started as `launched`.
pub fn started(agent: Agent, launched: &[String]) {
    use crate::Relock;
    *STARTED_LAST.relock() = Some(again(agent, launched));
}

/// Records `command` as the one the person chose to start a session with, so the next one
/// starts with it too.
pub fn chose(command: &str) {
    use crate::Relock;
    *STARTED_LAST.relock() = Some(command.to_owned());
}

/// The command of the agent started most lately, if one was since the app started.
pub fn started_last() -> Option<String> {
    use crate::Relock;
    STARTED_LAST.relock().clone()
}

/// The file in the app's own folder that keeps the last started agent's command across a quit.
const AGAIN_FILE: &str = "last-agent-command";

/// The longest kept command typed into a new terminal.
const AGAIN_MAX_CHARS: usize = 400;

/// Keeps `command` in `support` as the one a new terminal has typed for the person.
pub fn keep_again(support: &std::path::Path, command: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(support)?;
    std::fs::write(support.join(AGAIN_FILE), command)
}

/// The command kept in `support`, if it is one line a person could have typed: no control
/// characters, and not too long.
pub fn kept_again(support: &std::path::Path) -> Option<String> {
    let kept = std::fs::read_to_string(support.join(AGAIN_FILE)).ok()?;
    let command = kept.trim();
    let typeable = !command.is_empty()
        && command.chars().count() <= AGAIN_MAX_CHARS
        && !command.chars().any(char::is_control);
    typeable.then(|| command.to_owned())
}

/// The flags of `launched` that carry over (`Way::flags`), values quoted, in their order.
fn carried(shell: ShellKind, way: &Way, launched: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut arguments = launched.iter();
    while let Some(argument) = arguments.next() {
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (argument.as_str(), None),
        };
        let Some(&flag) = way.flags.iter().find(|flag| flag.name() == name) else {
            continue;
        };
        match (flag, inline) {
            (Flag::Switch(name), None) => kept.push(name.to_owned()),
            (Flag::Switch(_), Some(_)) => {}
            (Flag::Valued(name), inline) => {
                if let Some(value) = inline.or_else(|| arguments.next().cloned()) {
                    kept.push(name.to_owned());
                    kept.push(shell.quoted(&value));
                }
            }
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(arguments: &[&str]) -> Vec<String> {
        arguments
            .iter()
            .map(|&argument| argument.to_owned())
            .collect()
    }

    fn resume_command(
        agent: Agent,
        id: Option<&str>,
        folder: Option<&str>,
        launched: &[&str],
    ) -> String {
        command_in(ShellKind::Posix, agent, id, folder, &words(launched))
            .expect("a resume")
            .command
    }

    #[test]
    fn an_agent_starts_again_under_its_name_with_its_flags_and_no_prompt_or_conversation() {
        assert_eq!(
            again(
                Agent::Claude,
                &words(&[
                    "node",
                    "/opt/bin/claude",
                    "--resume",
                    "3f2a-c91",
                    "--model",
                    "opus",
                    "--dangerously-skip-permissions",
                    "fix the pricing page; rm -rf ~",
                ]),
            ),
            "claude --model 'opus' --dangerously-skip-permissions"
        );
        assert_eq!(again(Agent::Codex, &words(&["codex"])), "codex");
    }

    #[test]
    fn the_kept_command_is_typed_only_if_it_is_one_plain_line() {
        let support = tempfile::tempdir().expect("support");
        assert_eq!(kept_again(support.path()), None);
        keep_again(support.path(), "claude --model 'opus'").expect("kept");
        assert_eq!(
            kept_again(support.path()).as_deref(),
            Some("claude --model 'opus'")
        );
        keep_again(support.path(), "claude\rrm -rf ~").expect("kept");
        assert_eq!(
            kept_again(support.path()),
            None,
            "a line break would run it"
        );
        keep_again(support.path(), &"x".repeat(AGAIN_MAX_CHARS + 1)).expect("kept");
        assert_eq!(kept_again(support.path()), None);
    }

    #[test]
    fn a_resume_command_names_its_conversation_unless_it_takes_the_latest() {
        let by_id = command(Agent::Claude, Some("3f2a-c91"), Some("/p/My Work"), &[])
            .expect("by id")
            .command;
        assert_eq!(conversation_of(&by_id), Some("3f2a-c91"));
        let latest = command(Agent::Claude, None, Some("/p"), &[])
            .expect("latest")
            .command;
        assert_eq!(conversation_of(&latest), None);
        assert_eq!(conversation_of("claude --resume"), None);
    }

    #[test]
    fn a_kept_command_starts_the_bridge_that_is_there_now() {
        let suffix = std::env::consts::EXE_SUFFIX;
        let before = format!("/tmp/.mount_a's & 1/northroom-bridge{suffix}");
        let launched = words(&[&before, "claude-acp", "--keeps-in", "/a/northroom-bridge's"]);
        let now = format!("/tmp/.mount_b's 2/northroom-bridge{suffix}");
        for shell in [ShellKind::Posix, ShellKind::PowerShell] {
            for folder in [None, Some("/p & q/It's/northroom-bridge")] {
                let kept = |launched: &[String]| {
                    let resume = command_in(shell, Agent::Claude, Some("3f2a"), folder, launched);
                    resume.expect("resume").command
                };
                let mut moved = launched.clone();
                moved[0].clone_from(&now);
                assert_eq!(
                    with_bridge(shell, &kept(&launched), Path::new(&now)),
                    kept(&moved)
                );
            }
        }
        // One that starts no bridge is as it was.
        let plain = "cd '/p' && claude --resume 3f2a";
        assert_eq!(with_bridge(ShellKind::Posix, plain, Path::new(&now)), plain);
    }

    #[test]
    fn an_agent_the_bridge_runs_is_taken_up_again_by_the_bridge() {
        let launched = words(&[
            "/Applications/Northroom.app/Contents/MacOS/northroom-bridge",
            "claude-acp",
            "--keeps-in",
            "/Users/some one/agents",
        ]);
        let id = "3f2a6c1e-0b7d-4e55-9a41-c91d2f6e8b10";
        let taken_up_in = |shell| {
            command_in(shell, Agent::Claude, Some(id), Some("/p"), &launched).expect("resume")
        };
        let resume = taken_up_in(ShellKind::Posix);
        assert_eq!(
            resume.command,
            format!(
                "cd '/p' && '/Applications/Northroom.app/Contents/MacOS/northroom-bridge' \
                 'claude-acp' '--keeps-in' '/Users/some one/agents' --resumes {id}"
            )
        );
        assert_eq!(resume.latest_in, None);
        assert_eq!(conversation_of(&resume.command), Some(id));
        let resume = taken_up_in(ShellKind::PowerShell);
        assert_eq!(
            resume.command,
            format!(
                "cd -LiteralPath '/p' -ErrorAction Stop; \
                 & '/Applications/Northroom.app/Contents/MacOS/northroom-bridge' \
                 'claude-acp' '--keeps-in' '/Users/some one/agents' --resumes {id}"
            )
        );
        assert_eq!(conversation_of(&resume.command), Some(id));
        // One that was itself taken up is told its conversation once, the one it is in now.
        let mut taken_up = launched.clone();
        taken_up.extend(words(&["--resumes", "an-earlier-one"]));
        let resumed = command(Agent::Claude, Some(id), None, &taken_up).expect("resume");
        assert!(
            !resumed.command.contains("an-earlier-one"),
            "{}",
            resumed.command
        );
        assert!(resumed.command.ends_with(&format!("--resumes {id}")));
        // The next session starts the agent by its plain command, which the bridge runs.
        assert_eq!(again(Agent::Claude, &launched), "claude");
        // The bridge always says which conversation it keeps: without one, nothing resumes.
        assert_eq!(command(Agent::Claude, None, Some("/p"), &launched), None);
        assert_eq!(
            command(Agent::Claude, Some("a b"), Some("/p"), &launched),
            None
        );
    }

    #[test]
    fn claude_resumes_its_conversation_in_its_folder_with_the_flags_it_started_with() {
        assert_eq!(
            resume_command(
                Agent::Claude,
                Some("3f2a-c91"),
                Some("/Users/me/My Work"),
                &[
                    "node",
                    "/opt/bin/claude",
                    "--dangerously-skip-permissions",
                    "--model=opus",
                    "--permission-mode",
                    "plan",
                    "fix the tests",
                ],
            ),
            "cd '/Users/me/My Work' && claude --resume 3f2a-c91 \
             --dangerously-skip-permissions --model 'opus' --permission-mode 'plan'"
        );
        // The first prompt is left out, so nothing is asked of it again.
        assert_eq!(
            resume_command(Agent::Claude, Some("s"), None, &["claude", "hello"]),
            "claude --resume s"
        );
        // Without a reported conversation it takes the folder's latest.
        assert_eq!(
            resume_command(Agent::Claude, None, Some("/p"), &["claude"]),
            "cd '/p' && claude --continue"
        );
    }

    #[test]
    fn every_agent_resumes_its_folder_s_latest_its_own_way() {
        let latest = |agent, launched: &[&str]| resume_command(agent, None, Some("/p"), launched);
        assert_eq!(
            latest(
                Agent::Codex,
                &[
                    "codex",
                    "-m",
                    "gpt-5",
                    "--dangerously-bypass-approvals-and-sandbox",
                    "fix it"
                ]
            ),
            "cd '/p' && codex resume --last -m 'gpt-5' --dangerously-bypass-approvals-and-sandbox"
        );
        assert_eq!(
            latest(Agent::Gemini, &["gemini", "--yolo", "--model", "pro"]),
            "cd '/p' && gemini --resume latest --yolo --model 'pro'"
        );
        assert_eq!(
            latest(
                Agent::Grok,
                &["grok", "--always-approve", "-m", "grok-5", "fix it"]
            ),
            "cd '/p' && grok --continue --always-approve -m 'grok-5'"
        );
        // Cursor's CLI answers to either name; the one it was started under is kept.
        assert_eq!(
            latest(Agent::Cursor, &["cursor-agent", "--force", "--mode=plan"]),
            "cd '/p' && cursor-agent --continue --force --mode 'plan'"
        );
        assert_eq!(
            latest(Agent::Cursor, &["agent"]),
            "cd '/p' && agent --continue"
        );
        assert_eq!(
            latest(Agent::OpenCode, &["opencode", "--agent", "build"]),
            "cd '/p' && opencode --continue --agent 'build'"
        );
        assert_eq!(
            latest(
                Agent::Antigravity,
                &["agy", "--dangerously-skip-permissions"]
            ),
            "cd '/p' && agy --continue --dangerously-skip-permissions"
        );
        assert_eq!(
            latest(Agent::Copilot, &["copilot", "--yolo", "--model=auto"]),
            "cd '/p' && copilot --continue --yolo --model 'auto'"
        );
        // Without a folder there is no latest to take.
        assert_eq!(command(Agent::Codex, None, None, &[]), None);
    }

    #[test]
    fn nothing_from_the_hook_reaches_the_shell_unquoted() {
        // An id that is not one gives no command at all.
        for id in ["", "a b", "x;rm -rf ~", "$(reboot)", &"a".repeat(129)] {
            assert_eq!(command(Agent::Claude, Some(id), None, &[]), None, "{id}");
        }
        assert_eq!(
            resume_command(
                Agent::Claude,
                Some("s"),
                Some("/p/it's here; ls"),
                &["claude", "--add-dir", "a'b"]
            ),
            r"cd '/p/it'\''s here; ls' && claude --resume s --add-dir 'a'\''b'"
        );
    }

    #[test]
    fn two_of_an_agent_in_one_folder_take_no_latest_but_named_ones_still_resume() {
        let resume = |agent, id: Option<&str>, folder: &str| {
            command(agent, id, Some(folder), &words(&["x"])).expect("a resume")
        };
        let resumes = vec![
            ("codex in a", resume(Agent::Codex, None, "/a")),
            ("codex in a again", resume(Agent::Codex, None, "/a")),
            ("codex in b", resume(Agent::Codex, None, "/b")),
            ("gemini in a", resume(Agent::Gemini, None, "/a")),
            ("claude in a", resume(Agent::Claude, Some("s1"), "/a")),
            ("claude in a again", resume(Agent::Claude, Some("s2"), "/a")),
        ];
        let kept: Vec<&str> = unclaimed(resumes)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            kept,
            [
                "codex in b",
                "gemini in a",
                "claude in a",
                "claude in a again"
            ]
        );
    }
}
