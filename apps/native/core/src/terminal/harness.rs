//! How a terminal learns what its agent is doing (ADR-0005). The session's environment gives
//! Claude Code an app-owned plugin whose hooks report each event to the terminal. It applies
//! only to programs started in that session; a person's own settings files are never read or
//! edited.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const HARNESS_DIRECTORY: &str = "terminal-harness";
const PLUGIN_DIRECTORY: &str = "claude-plugin";
const PLUGIN_MANIFEST: &str = ".claude-plugin/plugin.json";
const PLUGIN_HOOKS: &str = "hooks/hooks.json";
const ACTIVITY_HOOK_FILE: &str = "activity-hook.sh";
/// The variable Claude Code reads the folders of a session's plugins from.
const CLAUDE_PLUGINS_VARIABLE: &str = "CLAUDE_CODE_PLUGIN_DIRS";
/// A hook that cannot reach its terminal within this many seconds gives up, so it never blocks
/// the agent.
const HOOK_TIMEOUT_SECONDS: u32 = 5;
/// Files removed from the harness folder whenever the plugin is written.
const SUPERSEDED_FILES: [&str; 2] = ["claude-settings.json", "activity-hook.sh"];

/// One shell word: single-quoted, with any single quote closed, escaped and reopened.
pub fn quote_shell_word(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// The hook Claude Code runs on each event. It writes the activity, what a waiting agent asks,
/// and what the agent said as its turn ended, to the agent's terminal as escape sequences the core reads and the screen ignores, so
/// no socket or port is needed, and does nothing outside a Northroom terminal. What it asks is
/// sent as the pieces Claude Code gave, which the core puts into words (`activity::Asked`). Claude Code runs hooks without a terminal, so
/// the hook uses the terminal of the agent that ran it (`CLAUDE_PID`, else its parent). An agent
/// with none was started by another agent, not by the person, and reports nothing: its
/// conversation and its turns are not the terminal's. It prints nothing for Claude to read.
///
/// As a turn ends it also says what the agent left running in the background (Claude Code's
/// `background_tasks`), as the JSON it was given, which the core reads (`activity::read_jobs`).
/// That is all it says for an agent the app's bridge runs, which the bridge marks with
/// `NORTHROOM_JOBS` in place of `NORTHROOM_TERMINAL`: the bridge reports the rest, and what it
/// speaks to the agent through does not say this.
///
/// A turn that ends on an error of Claude's service (a rate limit, a sign-in, an overload) runs
/// `StopFailure` and not `Stop`: it waits on the person, with the error Claude shows as what it
/// asks, so a session stopped by a limit does not pass for one at rest.
pub fn activity_hook_script() -> String {
    [
        "#!/bin/sh",
        "# Northroom terminal activity: tells this terminal's Board card what the agent is doing.",
        "[ -n \"$NORTHROOM_TERMINAL\" ] || [ -n \"$NORTHROOM_JOBS\" -a \"$1\" = Stop ] || exit 0",
        "input=$(cat)",
        "q='\"'",
        "# The text of the first JSON field named $1, read through the quotes it escapes.",
        "field() {",
        "  for sep in \":$q\" \": $q\"; do",
        "    case \"$input\" in",
        "      *\"$q$1$q$sep\"*)",
        "        rest=${input#*\"$q$1$q$sep\"}",
        "        text=",
        "        while :; do",
        "          piece=${rest%%\"$q\"*}",
        "          text=$text$piece",
        r"          case $piece in",
        r"            *\\\\) break ;;",
        r"            *\\) case $rest in *$q*) rest=${rest#*$q}; text=$text$q ;; *) break ;; esac ;;",
        "            *) break ;;",
        "          esac",
        "        done",
        "        printf '%s' \"$text\"; return ;;",
        "    esac",
        "  done",
        "}",
        "# One line of what was read: no control characters, and no longer than a row shows.",
        r"clean() { tr -d '\000-\037\177' | cut -b1-400; }",
        "# The start of what the agent said, enough to fill a glance at its session.",
        r"lead() { tr -d '\000-\037\177' | cut -b1-1200; }",
        "case \"$1\" in",
        "  SessionStart) activity=idle ;;",
        "  UserPromptSubmit) activity=working ;;",
        "  PostToolUse) activity=working ;;",
        "  PreToolUse) case \"$input\" in *AskUserQuestion*) activity=needs-you ;; *) activity=working ;; esac ;;",
        "  PermissionRequest) activity=needs-you ;;",
        "  Notification) case \"$input\" in *permission_prompt*|*agent_needs_input*) activity=needs-you ;; *) exit 0 ;; esac ;;",
        "  Stop) activity=finished ;;",
        "  StopFailure) activity=needs-you ;;",
        "  *) exit 0 ;;",
        "esac",
        "# Only the agent that sits in the terminal reports. One started by another agent has no",
        "# terminal of its own, and would report as the agent that started it.",
        "name=$(ps -o tty= -p \"${CLAUDE_PID:-$PPID}\" 2>/dev/null | tr -d ' ')",
        "case \"$name\" in ''|'?'|'??'|-) exit 0 ;; esac",
        "terminal=/dev/$name",
        "# What the agent left running in the background: as much of the list as a report holds.",
        "if [ \"$1\" = Stop ]; then",
        "  jobs=",
        "  case \"$input\" in",
        "    *\"${q}background_tasks$q:[\"*) jobs=${input#*\"${q}background_tasks$q:[\"} ;;",
        "  esac",
        r#"  jobs=$(printf '%s' "$jobs" | tr -d '\000-\037\177' | cut -b1-3600)"#,
        "  printf '\\033]6973;northroom;jobs=%s\\007' \"$jobs\" > \"$terminal\" 2>/dev/null",
        "fi",
        "[ -n \"$NORTHROOM_TERMINAL\" ] || exit 0",
        "printf '\\033]6973;northroom;activity=%s\\007' \"$activity\" > \"$terminal\" 2>/dev/null",
        "# What the agent asks: a tool and what it would run or touch, its question, or its notice.",
        "asked=",
        "case \"$1\" in",
        "  PermissionRequest)",
        "    tool=$(field tool_name | clean | tr -d ';')",
        "    for name in command file_path url; do",
        "      what=$(field \"$name\" | clean)",
        "      [ -z \"$what\" ] || break",
        "    done",
        "    case \"$tool\" in",
        "      '') ;;",
        "      AskUserQuestion) asked=\"question=$(field question | clean)\" ;;",
        "      *) asked=\"allow=$tool;$what\" ;;",
        "    esac ;;",
        "  Notification) asked=\"notice=$(field message | clean)\" ;;",
        "  StopFailure)",
        "    what=$(field last_assistant_message | clean)",
        "    [ -n \"$what\" ] || what=$(field error | clean)",
        "    asked=\"notice=$what\" ;;",
        "  PreToolUse) [ \"$activity\" != needs-you ] || asked=\"question=$(field question | clean)\" ;;",
        "esac",
        "[ -z \"$asked\" ] || printf '\\033]6973;northroom;%s\\007' \"$asked\" > \"$terminal\" 2>/dev/null",
        "# What the agent said as its turn ended.",
        "said=",
        "[ \"$1\" != Stop ] || said=$(field last_assistant_message | lead)",
        "[ -z \"$said\" ] || printf '\\033]6973;northroom;said=%s\\007' \"$said\" > \"$terminal\" 2>/dev/null",
        "# The conversation and its folder, so a relaunch can resume it (terminal::resume).",
        "session=$(field session_id | tr -d '\\007\\033')",
        "folder=$(field cwd | tr -d '\\007\\033')",
        "case \"$folder\" in *\\\\*) folder= ;; esac",
        "[ -z \"$session\" ] || printf '\\033]6973;northroom;session=%s\\007' \"$session\" > \"$terminal\" 2>/dev/null",
        "# The agent has just opened this conversation: one another session already holds is shown there.",
        "[ \"$1\" != SessionStart ] || [ -z \"$session\" ] || printf '\\033]6973;northroom;opened=%s\\007' \"$session\" > \"$terminal\" 2>/dev/null",
        "[ -z \"$folder\" ] || printf '\\033]6973;northroom;session-dir=%s\\007' \"$folder\" > \"$terminal\" 2>/dev/null",
        "exit 0",
        "",
    ]
    .join("\n")
}

/// The plugin manifest Claude Code reads.
fn claude_plugin_manifest() -> String {
    let manifest = serde_json::json!({
        "name": "northroom",
        "version": "1.0.0",
        "description": "Tells a Northroom terminal what Claude Code is doing in it.",
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&manifest).unwrap_or_default()
    )
}

/// The plugin's hooks: one per event it reports, each naming its event for the script.
pub fn claude_hooks(hook_path: &Path) -> String {
    let command = |event: &str| {
        serde_json::json!({
            "type": "command",
            "command": format!("{} {event}", quote_shell_word(&hook_path.to_string_lossy())),
            "timeout": HOOK_TIMEOUT_SECONDS,
        })
    };
    let on_event = |event: &str| serde_json::json!([{ "hooks": [command(event)] }]);
    let on_tool = |event: &str| serde_json::json!([{ "matcher": "*", "hooks": [command(event)] }]);
    let mut hooks = serde_json::Map::new();
    hooks.insert("SessionStart".into(), on_event("SessionStart"));
    hooks.insert("UserPromptSubmit".into(), on_event("UserPromptSubmit"));
    hooks.insert("PreToolUse".into(), on_tool("PreToolUse"));
    hooks.insert("PostToolUse".into(), on_tool("PostToolUse"));
    hooks.insert("PermissionRequest".into(), on_tool("PermissionRequest"));
    hooks.insert("Notification".into(), on_event("Notification"));
    hooks.insert("Stop".into(), on_event("Stop"));
    hooks.insert("StopFailure".into(), on_event("StopFailure"));
    let file = serde_json::json!({ "hooks": hooks });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&file).unwrap_or_default()
    )
}

/// Writes the plugin under `directory`, replacing older copies, and returns its folder.
pub fn write_harness_files(directory: &Path) -> io::Result<PathBuf> {
    let harness = directory.join(HARNESS_DIRECTORY);
    let plugin = harness.join(PLUGIN_DIRECTORY);
    let (manifest, hooks) = (plugin.join(PLUGIN_MANIFEST), plugin.join(PLUGIN_HOOKS));
    let hook = plugin.join(ACTIVITY_HOOK_FILE);
    let replace = |path: &Path, text: &str| -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let staged = path.with_extension("writing");
        fs::write(&staged, text)?;
        fs::rename(staged, path)
    };
    replace(&hook, &activity_hook_script())?;
    // The hook runs as a program on a Mac and Linux; Windows reports no activity yet.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))?;
    }
    replace(&manifest, &claude_plugin_manifest())?;
    replace(&hooks, &claude_hooks(&hook))?;
    for name in SUPERSEDED_FILES {
        match fs::remove_file(harness.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(plugin)
}

/// The environment that makes agents started in a session report their activity: Claude Code
/// loads the plugin at `plugin` while it runs there.
pub fn session_environment(plugin: &Path) -> Vec<(String, String)> {
    vec![(
        CLAUDE_PLUGINS_VARIABLE.to_owned(),
        plugin.to_string_lossy().into_owned(),
    )]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::terminal::activity::{Activity, Signals};
    #[cfg(unix)]
    use std::process::{Command, Stdio};

    #[test]
    fn the_plugin_names_one_hook_per_event() {
        let text = claude_hooks(Path::new("/x/it's/activity-hook.sh"));
        let parsed: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(
            parsed["hooks"]["Stop"][0]["hooks"][0]["command"],
            "'/x/it'\\''s/activity-hook.sh' Stop"
        );
        assert_eq!(parsed["hooks"]["PreToolUse"][0]["matcher"], "*");
        assert_eq!(parsed["hooks"]["Stop"][0]["hooks"][0]["timeout"], 5);
        assert!(text.ends_with("}\n"));
        assert_eq!(
            parsed["hooks"]["StopFailure"][0]["hooks"][0]["command"],
            "'/x/it'\\''s/activity-hook.sh' StopFailure"
        );
        assert_eq!(
            parsed["hooks"].as_object().map(serde_json::Map::len),
            Some(8)
        );
    }

    #[test]
    fn the_plugin_is_written_whole_and_what_it_replaced_is_taken_away() {
        let directory = tempfile::tempdir().expect("directory");
        let harness = directory.path().join(HARNESS_DIRECTORY);
        fs::create_dir_all(&harness).expect("folder");
        fs::write(harness.join("claude-settings.json"), "{}").expect("an older file");
        let plugin = write_harness_files(directory.path()).expect("write");
        assert_eq!(plugin, harness.join(PLUGIN_DIRECTORY));
        let manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(plugin.join(PLUGIN_MANIFEST)).expect("read"))
                .expect("json");
        assert_eq!(manifest["name"], "northroom");
        let hooks = fs::read_to_string(plugin.join(PLUGIN_HOOKS)).expect("read");
        // Compared whole: JSON escapes a Windows path's backslashes.
        assert_eq!(hooks, claude_hooks(&plugin.join(ACTIVITY_HOOK_FILE)));
        assert!(!harness.join("claude-settings.json").exists());
        // Every new terminal rewrites the files over themselves.
        write_harness_files(directory.path()).expect("write again");
        assert_eq!(
            session_environment(&plugin),
            [(
                "CLAUDE_CODE_PLUGIN_DIRS".to_owned(),
                plugin.to_string_lossy().into_owned()
            )]
        );
    }

    #[cfg(unix)]
    #[derive(Clone, Copy)]
    enum TerminalContext {
        Northroom,
        OutsideNorthroom,
        /// The agent names itself (`CLAUDE_PID`) and runs the hook through a shell.
        ThroughShell,
        /// The hook's agent was started by the terminal's agent, and has no terminal.
        StartedByAgent,
        /// The app's bridge runs the agent, and reports for it.
        Bridge,
    }

    /// What `sh` runs as the agent: `perl` leaves the terminal's session, as Claude Code's
    /// hook runner does, and becomes the hook (`$0`) with its event (`$1`).
    #[cfg(unix)]
    const HOOK_WITH_NO_TERMINAL: &str =
        r#"perl -MPOSIX -e 'setsid() or die; exec @ARGV or die' "$0" "$1"; exit $?"#;

    /// The agent says which process it is, and a shell with no terminal runs the hook for it.
    #[cfg(unix)]
    const HOOK_THROUGH_A_SHELL: &str = r#"CLAUDE_PID=$$ perl -MPOSIX -e 'setsid() or die; exec @ARGV or die' /bin/sh -c '"$0" "$1"; exit $?' "$0" "$1"; exit $?"#;

    /// The terminal's agent starts another with no terminal, as Claude Code starts what its
    /// tools run, and that one runs the hook.
    #[cfg(unix)]
    const HOOK_OF_A_STARTED_AGENT: &str = r#"perl -MPOSIX -e 'setsid() or die; exec @ARGV or die' /bin/sh -c 'perl -MPOSIX -e "setsid() or die; exec @ARGV or die" "$0" "$1"; exit $?' "$0" "$1"; exit $?"#;

    /// A new pseudo-terminal: the non-blocking side the app reads, and the side a program uses as
    /// its terminal.
    #[cfg(unix)]
    fn open_terminal() -> (fs::File, std::os::fd::OwnedFd) {
        use std::os::fd::{FromRawFd, OwnedFd};
        let (mut reader, mut program) = (0, 0);
        // SAFETY: `openpty` fills the two descriptors it is given and takes nothing else;
        // `fcntl` then sets a flag on the first of them.
        let opened = unsafe {
            libc::openpty(
                &mut reader,
                &mut program,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) == 0
                && libc::fcntl(reader, libc::F_SETFL, libc::O_NONBLOCK) == 0
        };
        assert!(opened, "open a terminal");
        // SAFETY: both descriptors were opened just now and belong to nothing else.
        unsafe { (fs::File::from_raw_fd(reader), OwnedFd::from_raw_fd(program)) }
    }

    /// What reaches `terminal` until `agent` exits. It is read while the agent runs, as the app
    /// does, because macOS keeps an exiting session alive until its terminal output is drained.
    #[cfg(unix)]
    fn read_terminal(terminal: &mut fs::File, agent: &mut std::process::Child) -> String {
        use std::io::Read;
        let mut said = Vec::new();
        let mut piece = [0_u8; 256];
        let started = std::time::Instant::now();
        loop {
            assert!(started.elapsed().as_secs() < 30, "the hook did not end");
            // Check before reading, so output written before the agent exited is still read.
            let ended = agent.try_wait().expect("wait").is_some();
            while let Ok(count @ 1..) = terminal.read(&mut piece) {
                said.extend_from_slice(&piece[..count]);
            }
            if ended {
                return String::from_utf8_lossy(&said).into_owned();
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Runs the written hook as Claude Code does, without a terminal, under an agent with a fresh
    /// terminal, and reads what reaches that terminal. Unix only; Windows reports no activity yet.
    #[cfg(unix)]
    fn report(
        directory: &Path,
        event: &str,
        input: &str,
        context: TerminalContext,
    ) -> Option<Activity> {
        report_changes(directory, event, input, context).activity
    }

    /// Everything the hook reported, as `report` runs it.
    #[cfg(unix)]
    fn report_changes(
        directory: &Path,
        event: &str,
        input: &str,
        context: TerminalContext,
    ) -> crate::terminal::activity::Changes {
        use std::io::Write;
        use std::os::fd::AsRawFd;
        use std::os::unix::process::CommandExt;
        let hook = write_harness_files(directory)
            .expect("write")
            .join(ACTIVITY_HOOK_FILE);
        let (mut terminal, agent_terminal) = open_terminal();
        let agent_terminal_fd = agent_terminal.as_raw_fd();
        let mut command = Command::new("/bin/sh");
        let run = match context {
            TerminalContext::Northroom
            | TerminalContext::OutsideNorthroom
            | TerminalContext::Bridge => HOOK_WITH_NO_TERMINAL,
            TerminalContext::ThroughShell => HOOK_THROUGH_A_SHELL,
            TerminalContext::StartedByAgent => HOOK_OF_A_STARTED_AGENT,
        };
        command
            .args(["-c", run])
            .arg(&hook)
            .arg(event)
            // The tests may themselves be run by an agent, which is not this one.
            .env_remove("CLAUDE_PID")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match context {
            TerminalContext::Northroom
            | TerminalContext::ThroughShell
            | TerminalContext::StartedByAgent => {
                command.env("NORTHROOM_TERMINAL", "1").stdin(Stdio::piped());
            }
            TerminalContext::Bridge => {
                command
                    .env_remove("NORTHROOM_TERMINAL")
                    .env("NORTHROOM_JOBS", "1")
                    .stdin(Stdio::piped());
            }
            // The hook ends before it reads: input piped to it here would race its exit.
            TerminalContext::OutsideNorthroom => {
                command
                    .env_remove("NORTHROOM_TERMINAL")
                    .env_remove("NORTHROOM_JOBS")
                    .stdin(Stdio::null());
            }
        }
        // SAFETY: between fork and exec the child only starts a session and takes the new
        // terminal as its own, two system calls on a descriptor the parent keeps open.
        unsafe {
            command.pre_exec(move || {
                let taken = libc::setsid() >= 0
                    && libc::ioctl(agent_terminal_fd, libc::TIOCSCTTY as _, 0) >= 0;
                if !taken {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut agent = command.spawn().expect("run the agent");
        if let Some(mut stream) = agent.stdin.take() {
            stream.write_all(input.as_bytes()).expect("input");
        }
        let said = read_terminal(&mut terminal, &mut agent);
        assert!(agent.wait().expect("wait").success());
        Signals::default().observe(&said)
    }

    #[test]
    #[cfg(unix)]
    fn every_event_says_which_conversation_it_is_and_where() {
        let directory = tempfile::tempdir().expect("directory");
        let used = report_changes(
            directory.path(),
            "PostToolUse",
            r#"{"session_id":"s","cwd":"/p","tool_name":"Edit","tool_input":{"file_path":"/p/my file.rs"}}"#,
            TerminalContext::Northroom,
        );
        assert_eq!(used.activity, Some(Activity::Working));
        // To resume it later (`terminal::resume`).
        assert_eq!(
            (
                used.conversation.as_deref(),
                used.conversation_folder.as_deref()
            ),
            (Some("s"), Some("/p"))
        );
    }

    #[test]
    #[cfg(unix)]
    fn only_an_agent_that_starts_says_it_has_opened_its_conversation() {
        let directory = tempfile::tempdir().expect("directory");
        let input = r#"{"session_id":"s","cwd":"/p","source":"resume"}"#;
        let said =
            |event| report_changes(directory.path(), event, input, TerminalContext::Northroom);
        // As it starts, resumes or clears: what another session may already be in.
        let started = said("SessionStart");
        assert_eq!(
            (started.opened.as_deref(), started.conversation.as_deref()),
            (Some("s"), Some("s"))
        );
        // A turn in it opens nothing, so a session at work is never taken for one just opened.
        assert_eq!(said("UserPromptSubmit").opened, None);
        assert_eq!(said("Stop").opened, None);
    }

    #[test]
    #[cfg(unix)]
    fn only_the_terminal_s_own_agent_reports() {
        let directory = tempfile::tempdir().expect("directory");
        let input = r#"{"session_id":"s","cwd":"/p"}"#;
        let said = |context| report_changes(directory.path(), "Stop", input, context);
        // The agent is the process Claude Code names, whatever runs the hook for it.
        let own = said(TerminalContext::ThroughShell);
        assert_eq!(
            (own.activity, own.conversation.as_deref()),
            (Some(Activity::Finished), Some("s"))
        );
        // An agent the terminal's agent started is not the terminal's: its turn that ends and
        // its conversation would otherwise be taken for the ones the person sees.
        assert_eq!(said(TerminalContext::StartedByAgent), Default::default());
    }

    #[test]
    #[cfg(unix)]
    fn a_turn_that_ends_says_what_the_agent_left_running() {
        use crate::terminal::activity::Changes;
        let directory = tempfile::tempdir().expect("directory");
        let said =
            |event, input: &str, context| report_changes(directory.path(), event, input, context);
        // As Claude Code 2.1.355 writes it. What the agent said is not taken for the list.
        let input = r#"{"session_id":"s","last_assistant_message":"\"background_tasks\":[{\"description\":\"no\"}]","background_tasks":[{"id":"b0","type":"shell","status":"running","description":"Release \"mac\" build","command":"sleep 12"},{"id":"b1","type":"subagent","status":"running","description":"Look"},{"id":"b2","type":"shell","status":"running","command":"npm start"}],"session_crons":[]}"#;
        let jobs = || {
            Some(vec![
                "Release \"mac\" build".to_owned(),
                "npm start".to_owned(),
            ])
        };
        let own = said("Stop", input, TerminalContext::Northroom);
        assert_eq!((own.activity, own.jobs), (Some(Activity::Finished), jobs()));
        // The bridge reports the turn and the conversation itself: the hook says nothing else.
        assert_eq!(
            said("Stop", input, TerminalContext::Bridge),
            Changes {
                jobs: jobs(),
                ..Changes::default()
            }
        );
        // Nothing left running, or a version that does not say, takes back what was said.
        for none in [r#"{"background_tasks":[]}"#, "{}"] {
            let ended = said("Stop", none, TerminalContext::Northroom);
            assert_eq!(ended.jobs, Some(Vec::new()), "{none}");
        }
        assert_eq!(
            said("PostToolUse", input, TerminalContext::Northroom).jobs,
            None
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_waiting_agent_s_hook_says_what_it_asks() {
        use crate::terminal::activity::Asked;
        let directory = tempfile::tempdir().expect("directory");
        let asked = |event: &str, input: &str| {
            let said = report_changes(directory.path(), event, input, TerminalContext::Northroom);
            assert_eq!(said.activity, Some(Activity::NeedsYou), "{event} {input}");
            said.asked
        };
        let permission = |tool: &str, what: &str| {
            Some(Asked::Permission {
                tool: tool.to_owned(),
                what: what.to_owned(),
            })
        };
        // A command, with the quotes and line end its JSON escapes, as Claude Code writes it.
        assert_eq!(
            asked(
                "PermissionRequest",
                r#"{"session_id":"s","cwd":"/p","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"rm -rf \"build dir\"\nls","description":"Clean"},"permission_suggestions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"rm"}]}]}"#
            ),
            permission("Bash", r#"rm -rf "build dir" ls"#)
        );
        // A file, from JSON set out over lines.
        assert_eq!(
            asked(
                "PermissionRequest",
                "{\n  \"tool_name\": \"Write\",\n  \"tool_input\": {\n    \"file_path\": \"/p/notes.md\",\n    \"content\": \"a\"\n  }\n}"
            ),
            permission("Write", "/p/notes.md")
        );
        assert_eq!(
            asked(
                "PermissionRequest",
                r#"{"tool_name":"WebFetch","tool_input":{"url":"https://example.com/a","prompt":"Read"}}"#
            ),
            permission("WebFetch", "https://example.com/a")
        );
        // A tool that names none of the three.
        assert_eq!(
            asked(
                "PermissionRequest",
                r#"{"tool_name":"mcp__mail__send","tool_input":{"to":"a@b.c"}}"#
            ),
            permission("mcp__mail__send", "")
        );
        // Escape sequences in what it would run reach the terminal as plain text.
        assert_eq!(
            asked(
                "PermissionRequest",
                "{\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"echo \u{1b}]0;x\u{7}hi\"}}"
            ),
            permission("Bash", "echo ]0;xhi")
        );
        // A long command is cut before it is sent, and again to what a row shows.
        let long = format!(
            r#"{{"tool_name":"Bash","tool_input":{{"command":"{}"}}}}"#,
            "y".repeat(5000)
        );
        let Some(Asked::Permission { what, .. }) = asked("PermissionRequest", &long) else {
            panic!("a permission");
        };
        assert_eq!(what.chars().count(), 160);
        // Its own question: the first one.
        let question = r#"{"tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Which framework?","header":"Framework","options":[{"label":"React","description":"x"}],"multiSelect":false},{"question":"Second?","header":"S","options":[]}]}}"#;
        assert_eq!(
            asked("PreToolUse", question),
            Some(Asked::Question("Which framework?".to_owned()))
        );
        assert_eq!(
            asked("PermissionRequest", question),
            Some(Asked::Question("Which framework?".to_owned()))
        );
        // A notification's message.
        assert_eq!(
            asked(
                "Notification",
                r#"{"hook_event_name":"Notification","message":"Claude needs your permission to use Bash","notification_type":"permission_prompt"}"#
            ),
            Some(Asked::Notice(
                "Claude needs your permission to use Bash".to_owned()
            ))
        );
        // An event that is not waiting says no question.
        let working = report_changes(
            directory.path(),
            "PreToolUse",
            r#"{"tool_name":"Bash","tool_input":{"command":"ls"}}"#,
            TerminalContext::Northroom,
        );
        assert_eq!(
            (working.activity, working.asked),
            (Some(Activity::Working), None)
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_turn_that_ends_says_what_the_agent_said() {
        let directory = tempfile::tempdir().expect("directory");
        let ended = |input: &str| {
            let said = report_changes(directory.path(), "Stop", input, TerminalContext::Northroom);
            assert_eq!(said.activity, Some(Activity::Finished), "{input}");
            said.said
        };
        assert_eq!(
            ended(
                r###"{"session_id":"s","last_assistant_message":"## Done\n\nThe \"login\" form is fixed.\n- 2 tests added","stop_hook_active":false}"###
            )
            .as_deref(),
            Some("## Done\nThe \"login\" form is fixed.\n- 2 tests added")
        );
        // Only the start of a long message is sent.
        let long = format!(r#"{{"last_assistant_message":"{}"}}"#, "word ".repeat(2000));
        assert_eq!(ended(&long).map(|said| said.len()), Some(1199));
        // A turn that ended without words says nothing, and so does any other event.
        assert_eq!(ended(r#"{"session_id":"s"}"#), None);
        let working = report_changes(
            directory.path(),
            "PostToolUse",
            r#"{"tool_name":"Bash","last_assistant_message":"x"}"#,
            TerminalContext::Northroom,
        );
        assert_eq!(working.said, None);
    }

    #[test]
    #[cfg(unix)]
    fn a_turn_that_ends_on_an_error_waits_on_the_person_with_the_error() {
        use crate::terminal::activity::Asked;
        let directory = tempfile::tempdir().expect("directory");
        let failed = |input: &str| {
            let said = report_changes(
                directory.path(),
                "StopFailure",
                input,
                TerminalContext::Northroom,
            );
            (said.activity, said.asked, said.said)
        };
        // As Claude Code's documentation gives a rate limit's input.
        assert_eq!(
            failed(
                r#"{"session_id":"s","hook_event_name":"StopFailure","error":"rate_limit","error_details":"429 Too Many Requests","last_assistant_message":"API Error: Rate limit reached"}"#
            ),
            (
                Some(Activity::NeedsYou),
                Some(Asked::Notice("API Error: Rate limit reached".to_owned())),
                None
            )
        );
        // With no message shown, the kind of error is what it asks.
        assert_eq!(
            failed(r#"{"session_id":"s","error":"server_error"}"#).1,
            Some(Asked::Notice("server_error".to_owned()))
        );
    }

    #[test]
    #[cfg(unix)]
    fn the_hook_reports_each_event_and_stays_quiet_outside_northroom() {
        let directory = tempfile::tempdir().expect("directory");
        let at = directory.path();
        assert_eq!(
            report(at, "UserPromptSubmit", "{}", TerminalContext::Northroom),
            Some(Activity::Working)
        );
        assert_eq!(
            report(
                at,
                "PreToolUse",
                "{\"tool_name\":\"AskUserQuestion\"}",
                TerminalContext::Northroom
            ),
            Some(Activity::NeedsYou)
        );
        assert_eq!(
            report(
                at,
                "PreToolUse",
                "{\"tool_name\":\"Bash\"}",
                TerminalContext::Northroom
            ),
            Some(Activity::Working)
        );
        assert_eq!(
            report(at, "PermissionRequest", "{}", TerminalContext::Northroom),
            Some(Activity::NeedsYou)
        );
        assert_eq!(
            report(
                at,
                "Notification",
                "{\"type\":\"permission_prompt\"}",
                TerminalContext::Northroom
            ),
            Some(Activity::NeedsYou)
        );
        assert_eq!(
            report(
                at,
                "Notification",
                "{\"type\":\"other\"}",
                TerminalContext::Northroom
            ),
            None
        );
        assert_eq!(
            report(at, "Stop", "{}", TerminalContext::Northroom),
            Some(Activity::Finished)
        );
        assert_eq!(
            report(at, "SessionStart", "{}", TerminalContext::Northroom),
            Some(Activity::Idle)
        );
        assert_eq!(
            report(at, "Stop", "{}", TerminalContext::OutsideNorthroom),
            None,
            "outside a Northroom terminal it does nothing"
        );
    }
}
