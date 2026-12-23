//! The app's side of starting an agent through its bridge (ADR-0021): a session that starts a
//! known agent by its plain command starts the bridge for that agent in its place, so the
//! session is a conversation the app draws. So does a command whose every flag chooses what
//! the agent's conversation has an option for (`chooses`: its mode, its model, its effort) or
//! names a folder the agent works in besides the session's (`adds`), and the conversation
//! starts with those options set, in those folders. A command with anything else added runs
//! as it is typed, in the terminal: those flags are the agent's terminal program's. So does
//! one a shell would do more with than pass its words on (`words`).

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

/// How an agent's terminal program is told of folders it works in besides the one it is
/// started in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Adds {
    /// Not in a way its conversation takes: its adapter was not seen to take folders.
    Nothing,
    /// One folder after each flag, as Codex's program reads it.
    One(&'static str),
    /// Every word after the flag up to the next flag, as Claude's program reads it.
    Several(&'static str),
}

impl Adds {
    /// The flag, for a program that has one.
    fn flag(self) -> Option<&'static str> {
        match self {
            Self::Nothing => None,
            Self::One(flag) | Self::Several(flag) => Some(flag),
        }
    }

    /// The folders the first of `words` name as written, when they begin with the flag: one
    /// at least, none of them a flag. `None` when they begin with something else.
    fn taken<'a>(self, words: &[&'a str]) -> Option<Vec<&'a str>> {
        let (flag, named) = words.split_first()?;
        let most = match self {
            Self::Nothing => return None,
            Self::One(_) => 1,
            Self::Several(_) => named.len(),
        };
        let named = named.iter().take(most);
        let folders: Vec<&str> = named
            .take_while(|word| !word.starts_with('-'))
            .copied()
            .collect();
        (self.flag() == Some(*flag) && !folders.is_empty()).then_some(folders)
    }
}

/// How `agent`'s terminal program is told of more folders. As with `chooses`, only an agent
/// whose adapter was seen to take them (`sessionCapabilities.additionalDirectories`: Claude's
/// 0.118.1 and Codex's 2.16.1, 2026-12-20) has a way.
fn adds(agent: Agent) -> Adds {
    match agent {
        Agent::Claude => Adds::Several("--add-dir"),
        Agent::Codex => Adds::One("--add-dir"),
        Agent::Cursor | Agent::Antigravity | Agent::OpenCode | Agent::Gemini | Agent::Grok => {
            Adds::Nothing
        }
    }
}

/// Where a session's command runs.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    /// The folder the session is started in: a folder named by part of its path is found
    /// from there.
    pub folder: &'a Path,
    /// The person's own folder, which a shell reads `~` as. `None` when the system names none.
    pub home: Option<&'a str>,
}

/// What a conversation starts with, as its command's flags say.
#[derive(Debug, Default, PartialEq, Eq)]
struct Starts {
    /// The agent's options that are set, in their order.
    sets: Vec<Set>,
    /// The folders the agent works in besides the session's, each by its whole path.
    adds: Vec<String>,
}

/// The folder `named` in a command run in `place`, by its whole path with nothing left in it
/// to follow. `None` when there is no such folder: the agent's own program says so, in the
/// terminal.
fn folder(named: &str, place: Place) -> Option<String> {
    let found = std::fs::canonicalize(place.folder.join(named)).ok()?;
    found.is_dir().then(|| found.to_string_lossy().into_owned())
}

/// What a shell reads as more than a letter outside quotes, and inside double quotes. A
/// command with one of them is the shell's to read.
const SHELL_READS: &str = "$`;|&<>*?()[]{}!#\n";
const SHELL_READS_QUOTED: &str = "$`\\!";
/// What a shell reads as the person's own folder when a word begins with it.
const HOME: char = '~';

/// The words of `command` as a shell passes them to the program it starts, when that is all
/// the shell would do with it: each run of letters, with quotes taken off what they hold, a
/// letter after `\` as that letter, and a word that begins with `~` begun with `home`. `None`
/// for a command the shell would do more with (a variable, a pattern, a second command), or
/// that it would not read to its end, or that names somebody else's folder.
fn words(command: &str, home: Option<&str>) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut letters = command.chars();
    while let Some(letter) = letters.next() {
        let read = match letter {
            ' ' | '\t' => {
                words.extend(word.take());
                continue;
            }
            '\'' => quoted_until('\'', "", &mut letters)?,
            '"' => quoted_until('"', SHELL_READS_QUOTED, &mut letters)?,
            '\\' => letters.next()?.to_string(),
            HOME if word.is_none() => own_folder(home, letters.clone().next())?,
            // A word that begins so is a program's path to zsh.
            '=' if word.is_none() => return None,
            letter if SHELL_READS.contains(letter) => return None,
            letter => letter.to_string(),
        };
        word.get_or_insert_default().push_str(&read);
    }
    words.extend(word);
    Some(words)
}

/// What a quote holds, read from `letters` up to the quote `closes` it. `None` when it is not
/// closed, or holds a letter the shell `reads` as more than a letter there.
fn quoted_until(closes: char, reads: &str, letters: &mut std::str::Chars) -> Option<String> {
    let mut held = String::new();
    loop {
        match letters.next()? {
            letter if letter == closes => return Some(held),
            letter if reads.contains(letter) => return None,
            letter => held.push(letter),
        }
    }
}

/// The person's own folder, `home`, for a `~` that begins a word with `next` after it: alone,
/// or before a `/`. `None` for any other, which names another person's folder.
fn own_folder(home: Option<&str>, next: Option<char>) -> Option<String> {
    matches!(next, None | Some('/' | ' ' | '\t')).then(|| home.map(str::to_owned))?
}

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

/// What the `flags` typed after `agent`'s program, in a session started in `place`, have its
/// conversation start with: the options they choose and the folders they add, in their order.
/// `None` when one of them is anything else: a flag with no option to it, a prompt, a
/// subcommand, a folder that is not there.
fn chosen(agent: Agent, flags: &[String], place: Place) -> Option<Starts> {
    let words: Vec<&str> = flags.iter().flat_map(|flag| apart(flag)).collect();
    let mut rest = words.as_slice();
    let mut starts = Starts::default();
    while !rest.is_empty() {
        let set = chooses(agent).iter().find_map(|choice| choice.taken(rest));
        let said = match (set, adds(agent).taken(rest)) {
            (Some((set, said)), _) => {
                starts.sets.push(set);
                said
            }
            (None, Some(named)) => {
                for named in &named {
                    starts.adds.push(folder(named, place)?);
                }
                named.len() + 1
            }
            (None, None) => return None,
        };
        rest = &rest[said..];
    }
    Some(starts)
}

/// The flags of `agent`'s own program that say what the bridge started as `launched` was told
/// its conversation starts with, in the order it was told: with the agent's name before them,
/// the command that starts the same conversation again (`terminal::resume::again`). Each is a
/// word as a shell reads it.
pub(crate) fn flags(agent: Agent, launched: &[String]) -> Vec<String> {
    let told = launched.windows(2);
    told.filter_map(|pair| said_again(agent, &pair[0], &pair[1]))
        .flatten()
        .collect()
}

/// The words of `agent`'s own program that say what the bridge was told by `flag` and what
/// came `after` it: an option set, or a folder added. `None` for anything else, and for an
/// option no flag of the agent's sets.
fn said_again(agent: Agent, flag: &str, after: &str) -> Option<Vec<String>> {
    if flag == northroom_bridge::ADDS {
        let adds = adds(agent).flag()?;
        return Some(vec![adds.to_owned(), shell_word(after)]);
    }
    let (option, value) = after.split_once('=')?;
    let mut sets = chooses(agent).iter();
    (flag == northroom_bridge::SETS).then(|| sets.find_map(|choice| choice.says(option, value)))?
}

/// What a session started for `command` in `folder` runs: the bridge for the known agent
/// `command` starts with nothing added but what its conversation starts with (`chosen`), else
/// `command` as it is.
pub fn through(command: &str, folder: &Path) -> String {
    let keeps_in = crate::paths::get().bridge();
    let home = std::env::var("HOME").ok();
    let place = Place {
        folder,
        home: home.as_deref(),
    };
    let bridged = program().and_then(|program| bridged(command, (&program, &keeps_in), place));
    bridged.unwrap_or_else(|| command.to_owned())
}

/// The command that has the bridge at `program`, keeping its files in `keeps_in`, run the
/// known agent that `command` starts in `place`, its conversation starting with what the
/// command's flags say (`chosen`). `None` for any other command, for one a shell would do
/// more with than start a program (`words`), and for an agent the bridge can't start.
fn bridged(command: &str, (program, keeps_in): (&Path, &Path), place: Place) -> Option<String> {
    let words = words(command, place.home)?;
    let (name, flags) = words.split_first()?;
    let agent = Agent::ALL
        .into_iter()
        .find(|agent| agent.programs()[0] == name)?;
    let starts = chosen(agent, flags, place)?;
    // What was picked a moment ago may not be where the bridge reads it yet.
    let mut sets = northroom_bridge::next::unkept(keeps_in, agent.bridged()?);
    sets.retain(|(option, _)| starts.sets.iter().all(|(typed, _)| typed != option));
    let typed = starts.sets.into_iter();
    sets.extend(typed.map(|(option, value)| (option.to_owned(), value)));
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
    for folder in starts.adds {
        run.push_str(&format!(" {} {}", northroom_bridge::ADDS, quoted(&folder)));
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

/// `text` as one shell word a person reads: as it is when a shell reads every letter of it
/// as that letter, else in quotes (`quoted`).
fn shell_word(text: &str) -> String {
    let plain = |letter: char| letter.is_ascii_alphanumeric() || "-_.:/".contains(letter);
    if !text.is_empty() && text.chars().all(plain) {
        text.to_owned()
    } else {
        quoted(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session started in `/work` by a person whose own folder is `/Users/me`.
    fn at_work() -> Place<'static> {
        Place {
            folder: Path::new("/work"),
            home: Some("/Users/me"),
        }
    }

    #[test]
    fn a_known_agent_s_plain_command_runs_the_bridge_for_it() {
        let program = Path::new("/Applications/Northroom.app/Contents/MacOS/northroom-bridge");
        let keeps_in = Path::new("/Users/some one/Library/Application Support/Northroom/agents");
        let through = |command: &str| bridged(command, (program, keeps_in), at_work());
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

    /// The words a bridge started for `command` in `place` runs with, as its shell passes
    /// them.
    fn launched_in(command: &str, place: Place) -> Option<Vec<String>> {
        let bridge = (Path::new("/A/northroom-bridge"), Path::new("/k"));
        let run = bridged(command, bridge, place)?;
        Some(words(&run, None).expect("words a shell only passes on"))
    }

    fn launched(command: &str) -> Option<Vec<String>> {
        launched_in(command, at_work())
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
        // In quotes a shell takes off, it is the same command.
        assert_eq!(starts("claude --model 'opus'"), "model=opus");
        assert_eq!(starts("claude \"--effort\" hi\\gh"), "effort=high");
        // Each word reaches the shell quoted.
        let bridge = (Path::new("/A/b"), Path::new("/k"));
        let run = bridged("claude --model opus", bridge, at_work());
        assert_eq!(
            run.as_deref(),
            Some("'/A/b' claude-acp --keeps-in '/k' --sets 'model=opus'")
        );

        // A flag with no option to it, a mode the adapter has not, a value a shell would
        // read, a prompt, a subcommand, a flag without its value: the agent's own program
        // runs, in the terminal, as typed.
        for command in [
            "claude --dangerously-skip-permissions --verbose",
            "claude --permission-mode dontAsk",
            "claude --permission-mode",
            "claude --model",
            "claude --model $(id)",
            "claude --model \"$MODEL\"",
            "claude --model 'opus",
            "claude --model opus; rm -rf x",
            "claude --model opus > log",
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
    fn a_pick_the_bridge_can_t_read_yet_is_told_to_it_unless_the_command_says_another() {
        use northroom_bridge::next;
        let folder = tempfile::tempdir().expect("a folder");
        let said = serde_json::json!({ "configOptions": [{
            "id": "model", "category": "model", "currentValue": "opus",
            "options": [{ "value": "opus" }, { "value": "fable" }],
        }] });
        let change = next::opened(&said, &[]).expect("a change");
        next::keep(folder.path(), "claude-acp", &change).expect("kept");
        let locks = std::fs::read_dir(folder.path().join("next")).expect("the files");
        let mut locks = locks.map(|file| file.expect("a file").path());
        let lock = locks.find(|file| file.extension().is_some_and(|end| end == "lock"));
        let lock = std::fs::File::open(lock.expect("the lock")).expect("opened");
        lock.lock().expect("held, as by a bridge that was stopped");
        next::pick(folder.path(), "claude-acp", "model", "fable").expect("taken");
        let runs = |command: &str| {
            let bridge = (Path::new("/A/northroom-bridge"), folder.path());
            let run = bridged(command, bridge, at_work()).expect("bridged");
            let words = words(&run, None).expect("words a shell only passes on");
            words[4..].join(" ")
        };
        assert_eq!(runs("claude"), "--sets model=fable");
        assert_eq!(runs("claude --model opus"), "--sets model=opus");
    }

    #[test]
    fn a_command_s_words_are_read_as_a_shell_passes_them_or_not_at_all() {
        let read = |command: &str| words(command, Some("/Users/me"));
        let are = |words: &[&str]| Some(words.iter().map(|word| (*word).to_owned()).collect());
        assert_eq!(
            read("claude  --model\topus "),
            are(&["claude", "--model", "opus"])
        );
        assert_eq!(read(""), are(&[]));
        // Quotes are taken off what they hold, and a word goes on across them.
        assert_eq!(
            read("codex --add-dir '/a/My notes' \"/b c\"/d e\\ f ''"),
            are(&["codex", "--add-dir", "/a/My notes", "/b c/d", "e f", ""])
        );
        assert_eq!(read(r"x 'it'\''s' it\'s"), are(&["x", "it's", "it's"]));
        // The person's own folder, where a word begins with it and nowhere else.
        assert_eq!(
            read("x ~ ~/notes a~b '~/c' \"~\""),
            are(&["x", "/Users/me", "/Users/me/notes", "a~b", "~/c", "~"])
        );
        assert_eq!(words("x ~/notes", None), None);
        // What a shell would do more with, or not read to its end, is the shell's.
        for command in [
            "x $HOME",
            "x \"$HOME\"",
            "x `id`",
            "x \"`id`\"",
            "x a;b",
            "x a|b",
            "x a&",
            "x >a",
            "x <a",
            "x *.md",
            "x a?",
            "x (a)",
            "x [a]",
            "x {a,b}",
            "x !!",
            "x #a",
            "x a\nb",
            "x 'a",
            "x \"a",
            "x a\\",
            "x ~them/notes",
            "x =ls",
            "x \"a\\b\"",
            "x \"a!\"",
        ] {
            assert_eq!(read(command), None, "{command}");
        }
        // A word a person reads is in quotes only when a shell needs them.
        assert_eq!(shell_word("/Users/me/notes-2.d"), "/Users/me/notes-2.d");
        assert_eq!(shell_word("/Users/me/My notes"), "'/Users/me/My notes'");
        assert_eq!(shell_word("it's"), r"'it'\''s'");
        assert_eq!(shell_word(""), "''");
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_adds_folders_starts_a_conversation_in_them() {
        let drive = tempfile::tempdir().expect("a drive");
        let drive = drive.path().canonicalize().expect("its whole path");
        let (work, home) = (drive.join("work"), drive.join("me"));
        for folder in [&work, &home.join("My notes"), &drive.join("other")] {
            std::fs::create_dir_all(folder).expect("a folder");
        }
        std::fs::write(drive.join("file.md"), "").expect("a file");
        let place = Place {
            folder: &work,
            home: home.to_str(),
        };
        let whole = |path: &str| drive.join(path).to_string_lossy().into_owned();
        let adds = |command: &str| {
            let words = launched_in(command, place)?;
            let told = words[4..].chunks(2);
            Some(told.map(|pair| pair.join(" ")).collect::<Vec<String>>())
        };
        // Claude's flag takes every folder up to the next flag; each is told by its whole
        // path, from the session's folder or the person's own, a space in its name and all.
        // The bridge is told the options first, then the folders.
        assert_eq!(
            adds("claude --add-dir ../other ~/My\\ notes --model opus"),
            Some(vec![
                "--sets model=opus".to_owned(),
                format!("--adds {}", whole("other")),
                format!("--adds {}", whole("me/My notes")),
            ])
        );
        let other = whole("other");
        assert_eq!(
            adds(&format!("claude --add-dir={}", shell_word(&other))),
            Some(vec![format!("--adds {other}")])
        );
        // Codex's takes one, and is said once for each.
        assert_eq!(
            adds("codex --add-dir ../other --add-dir ."),
            Some(vec![
                format!("--adds {other}"),
                format!("--adds {}", whole("work")),
            ])
        );
        // The command that starts it again names the same folders.
        let again = |command: &str, agent: Agent| {
            let words = launched_in(command, place).unwrap_or_else(|| panic!("{command}"));
            crate::terminal::resume::again(agent, &words)
        };
        assert_eq!(
            again(
                "claude --model opus --add-dir ../other ~/My\\ notes",
                Agent::Claude
            ),
            format!(
                "claude --model opus --add-dir {} --add-dir {}",
                shell_word(&other),
                shell_word(&whole("me/My notes"))
            )
        );
        assert_eq!(
            again("codex --add-dir ../other", Agent::Codex),
            format!("codex --add-dir {}", shell_word(&other))
        );
        // And started again as that command, it is the same conversation.
        let first = launched_in("claude --add-dir ~/My\\ notes", place);
        let second = first
            .as_ref()
            .map(|words| crate::terminal::resume::again(Agent::Claude, words));
        assert_eq!(second.and_then(|again| launched_in(&again, place)), first);

        // A folder that is not there, a file, a flag with no folder, a second word after
        // Codex's flag (a prompt), a folder in quotes a shell does not look in for the
        // person's own, an agent whose adapter was never run: the agent's own program runs.
        for command in [
            "claude --add-dir ../nowhere",
            "claude --add-dir ../file.md",
            "claude --add-dir",
            "claude --add-dir --model opus",
            "codex --add-dir ../other .",
            "claude --add-dir '~/My notes'",
            "claude --add-dir ~them/notes",
            "grok --add-dir ../other",
        ] {
            assert_eq!(adds(command), None, "{command}");
        }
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
