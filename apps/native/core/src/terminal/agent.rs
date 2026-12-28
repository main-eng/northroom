//! Which agent a terminal is running (ADR-0005). The terminal is the person's shell and they
//! start whatever they like in it, so the agent is read from the foreground program and known
//! by the name it was started under, whatever its options, alias or path.

use std::time::{Duration, Instant};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{arguments_of, folder_of, foreground_group, list_again, runs};

/// A freshly forked program still shows its shell's arguments until it execs. A program that
/// is not an agent is re-checked for this long after taking the foreground, then left alone.
const SETTLE: Duration = Duration::from_secs(2);
/// How often it is re-checked meanwhile, however fast its output comes.
const ASK_EVERY: Duration = Duration::from_millis(100);

/// Interpreters whose script names the agent.
const INTERPRETERS: [&str; 7] = ["node", "bun", "deno", "python3", "python", "sh", "bash"];
/// Extensions a script name may add to the agent's name.
const SCRIPT_ENDINGS: [&str; 3] = [".js", ".mjs", ".cjs"];
/// Extensions Windows adds to a program's name.
const PROGRAM_ENDINGS: [&str; 2] = [".exe", ".cmd"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Agent {
    Claude,
    Codex,
    Cursor,
    Antigravity,
    OpenCode,
    Gemini,
    Grok,
    Copilot,
}

impl Agent {
    pub const ALL: [Agent; 8] = [
        Self::Claude,
        Self::Codex,
        Self::Cursor,
        Self::Antigravity,
        Self::OpenCode,
        Self::Gemini,
        Self::Grok,
        Self::Copilot,
    ];

    /// The agents a person picks from as they first open the app, the one it would have them use
    /// first. The bridge runs each with nothing for them to install (`northroom_bridge::prepare`),
    /// and they are the one of each company that a person with no account can start with, or with
    /// the account they have. Google's is Antigravity, which has a free plan; its Gemini program
    /// is not offered beside it.
    pub const PICKED_FROM: [Agent; 6] = [
        Self::Claude,
        Self::Codex,
        Self::Antigravity,
        Self::Grok,
        Self::Copilot,
        Self::OpenCode,
    ];

    /// The names the agent's program is started under.
    pub(crate) fn programs(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &["claude"],
            Self::Codex => &["codex"],
            Self::Cursor => &["agent", "cursor-agent"],
            Self::Antigravity => &["agy", "antigravity"],
            Self::OpenCode => &["opencode"],
            Self::Gemini => &["gemini"],
            Self::Grok => &["grok"],
            Self::Copilot => &["copilot"],
        }
    }

    /// The agent's own name, the same in every language.
    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::Antigravity => "Antigravity",
            Self::OpenCode => "OpenCode",
            Self::Gemini => "Gemini",
            Self::Grok => "Grok",
            Self::Copilot => "GitHub Copilot",
        }
    }

    /// The asset name of the agent's logo. `None` when the logo needs the vendor's written
    /// permission; the terminal glyph shows instead.
    pub fn logo(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("claude-code"),
            Self::Codex => Some("codex"),
            Self::Cursor => Some("cursor"),
            Self::Antigravity => Some("antigravity"),
            Self::OpenCode | Self::Gemini | Self::Grok | Self::Copilot => None,
        }
    }

    /// The agent's id in the registry of agents that speak the Agent Client Protocol, which
    /// is what the app's bridge starts it by (ADR-0021). `None` for an agent the bridge can't
    /// start, whose session is its own terminal program: the registry lists Cursor's program
    /// with no sum to check it against (2026-12-11), and the bridge runs none unchecked.
    pub fn bridged(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("claude-acp"),
            Self::Codex => Some("codex-acp"),
            Self::Cursor => None,
            Self::Antigravity => Some("antigravity-acp"),
            Self::OpenCode => Some("opencode"),
            Self::Gemini => Some("gemini"),
            Self::Grok => Some("grok-build"),
            Self::Copilot => Some("github-copilot-cli"),
        }
    }

    /// The agent a process with `arguments` is, by its program name, or by its script name when the
    /// program is an interpreter (`node /opt/bin/codex`); for the app's bridge, the agent it
    /// was started to run, which it names first.
    pub fn running(arguments: &[String]) -> Option<Self> {
        let name = started_name(arguments)?;
        if name == northroom_bridge::PROGRAM {
            let runs = arguments.get(1)?;
            let runs = Some(runs.as_str());
            return Self::ALL.into_iter().find(|agent| agent.bridged() == runs);
        }
        Self::ALL
            .into_iter()
            .find(|agent| agent.programs().contains(&name))
    }

    /// Whether a process with `arguments` is the app's bridge, running an agent.
    pub fn runs_bridge(arguments: &[String]) -> bool {
        started_name(arguments) == Some(northroom_bridge::PROGRAM)
    }

    /// The program name the agent was started under with `arguments`, of the names it answers
    /// to (`cursor-agent` or `agent`); its first name when they name none of them.
    pub fn started_as(self, arguments: &[String]) -> &'static str {
        let programs = self.programs();
        started_name(arguments)
            .and_then(|name| programs.iter().copied().find(|&program| program == name))
            .unwrap_or(programs[0])
    }
}

/// The program `arguments` start, by its name, or by its script's name when the program is an
/// interpreter (`node /opt/bin/codex`).
fn started_name(arguments: &[String]) -> Option<&str> {
    let mut names = arguments.iter().map(|argument| program_name(argument));
    let first = names.next()?;
    if INTERPRETERS.contains(&first) {
        names.find(|name| !name.starts_with('-'))
    } else {
        Some(first)
    }
}

/// The name a program was started under: the last path component, minus any script extension,
/// however that is written: Windows' own are `PING.EXE`.
fn program_name(argument: &str) -> &str {
    let parts = |letter| letter == '/' || (cfg!(windows) && letter == '\\');
    let name = argument.rsplit(parts).next().unwrap_or(argument);
    let on_windows = PROGRAM_ENDINGS.iter().filter(|_| cfg!(windows));
    SCRIPT_ENDINGS
        .iter()
        .chain(on_windows)
        .find_map(|ending| {
            let (own, last) = name.split_at_checked(name.len().checked_sub(ending.len())?)?;
            last.eq_ignore_ascii_case(ending).then_some(own)
        })
        .unwrap_or(name)
}

/// Tracks the agent in one terminal's foreground, checked as the terminal's output is read.
/// A program taking or leaving the foreground always writes something.
pub struct Watch {
    /// The session's own process, the shell: no agent while it has the foreground.
    shell: i32,
    /// The process group in the foreground when last looked at, and since when.
    group: Option<i32>,
    since: Instant,
    /// When the foreground's program was last asked what it is.
    asked: Instant,
    /// The foreground program has been identified, or has had `SETTLE` to exec.
    settled: bool,
    agent: Option<Agent>,
    /// The arguments the agent was identified by; empty with no agent.
    arguments: Vec<String>,
}

impl Watch {
    pub fn new(shell: i32) -> Self {
        Self {
            shell,
            group: None,
            since: Instant::now(),
            asked: Instant::now(),
            settled: false,
            agent: None,
            arguments: Vec::new(),
        }
    }

    /// The arguments the current agent was started with; empty with no agent.
    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }

    /// Whether process group `group` is the session's own shell, meaning the terminal is at its
    /// prompt with nothing running.
    pub fn is_shell(&self, group: i32) -> bool {
        group == self.shell
    }

    /// Takes the current foreground process group. `arguments_of` returns a process's arguments
    /// and is called only while the foreground program is unknown. Returns the agent when it
    /// changed (`Some(None)` when no agent runs now).
    pub fn look(
        &mut self,
        group: i32,
        now: Instant,
        arguments_of: impl Fn(i32) -> Option<Vec<String>>,
    ) -> Option<Option<Agent>> {
        if self.group != Some(group) {
            self.group = Some(group);
            self.since = now;
            self.settled = group == self.shell;
        } else if self.settled || now.duration_since(self.asked) < ASK_EVERY {
            return None;
        }
        let found = if self.settled {
            None
        } else {
            self.asked = now;
            arguments_of(group)
                .and_then(|arguments| Agent::running(&arguments).map(|agent| (agent, arguments)))
        };
        let agent = found.as_ref().map(|(agent, _)| *agent);
        if agent.is_some() || now.duration_since(self.since) >= SETTLE {
            self.settled = true;
        }
        (agent != self.agent).then(|| {
            self.agent = agent;
            self.arguments = found.map(|(_, arguments)| arguments).unwrap_or_default();
            agent
        })
    }

    /// Whether the agent runs on behind process group `group`, a program of its own that holds the
    /// terminal for a while. `runs` says whether a process runs: the one the agent's own group is
    /// named by, since what an agent that ended left there is none.
    pub fn runs_behind(&self, group: i32, runs: impl Fn(i32) -> bool) -> bool {
        let known = self.group.filter(|known| *known != group);
        self.agent.is_some() && !self.is_shell(group) && known.is_some_and(runs)
    }

    /// Finds an agent that runs in process group `group`, not the shell's, while none is known,
    /// however long the program was something else first. It never says that one has gone, and
    /// what it doesn't find is as if it had not looked. Returns the agent it found.
    pub fn find(
        &mut self,
        group: i32,
        arguments_of: impl Fn(i32) -> Option<Vec<String>>,
    ) -> Option<Agent> {
        if self.agent.is_some() {
            return None;
        }
        let arguments = arguments_of(group)?;
        let agent = Agent::running(&arguments)?;
        self.group = Some(group);
        self.settled = true;
        self.agent = Some(agent);
        self.arguments = arguments;
        Some(agent)
    }
}

/// The program the person started in a terminal, by the name it was started under, while it
/// holds the foreground: what a plain shell is named by meanwhile (`sessions::name_of`).
#[derive(Debug, Default)]
pub struct Program {
    /// The process group in the foreground, and when it took it.
    seen: Option<(i32, Instant)>,
    name: Option<String>,
}

/// Whether the process `id` runs.
#[cfg(unix)]
pub fn runs(id: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists; nothing is sent.
    unsafe { libc::kill(id, 0) == 0 }
}

impl Program {
    /// The process group in the foreground, `None` while the shell has it.
    pub fn group(&self) -> Option<i32> {
        self.seen.map(|(group, _)| group)
    }

    /// Takes the process group in the foreground at `now`, `None` while the shell has it. A
    /// program's arguments (`arguments_of`) are read as it takes the foreground, and again until
    /// it has had `SETTLE` to exec, since a fork shows its shell's arguments until then. Returns
    /// whether its name changed.
    pub fn look(
        &mut self,
        group: Option<i32>,
        now: Instant,
        arguments_of: impl Fn(i32) -> Option<Vec<String>>,
    ) -> bool {
        let Some(group) = group else {
            self.seen = None;
            return self.name.take().is_some();
        };
        let since = match self.seen {
            Some((seen, since)) if seen == group => since,
            Some(_) | None => now,
        };
        self.seen = Some((group, since));
        if self.name.is_some() && now.duration_since(since) > SETTLE {
            return false;
        }
        let name = arguments_of(group)
            .as_deref()
            .and_then(started_name)
            .map(str::to_owned);
        let changed = name != self.name;
        self.name = name;
        changed
    }

    /// The program's name, `None` while the shell has the foreground or none could be read.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

/// The process group in the foreground of the terminal whose app side is `terminal`.
#[cfg(unix)]
pub fn foreground_group(terminal: std::os::fd::RawFd) -> Option<i32> {
    // SAFETY: queries a descriptor the caller holds open and writes nothing.
    let group = unsafe { libc::tcgetpgrp(terminal) };
    (group > 0).then_some(group)
}

/// The folder a running process works in; `None` when it has exited, belongs to another user,
/// or its path is not text.
#[cfg(target_os = "macos")]
pub fn folder_of(process: i32) -> Option<String> {
    // SAFETY: an all-zero `proc_vnodepathinfo` is a valid value for the call to overwrite.
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(std::mem::size_of_val(&info)).ok()?;
    // SAFETY: the system writes at most `size` bytes into `info`, which holds that many.
    let written = unsafe {
        libc::proc_pidinfo(
            process,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            std::ptr::from_mut(&mut info).cast(),
            size,
        )
    };
    if written != size {
        return None;
    }
    let path: Vec<u8> = info
        .pvi_cdir
        .vip_path
        .iter()
        .flatten()
        .map(|&byte| byte as u8)
        .take_while(|&byte| byte != 0)
        .collect();
    String::from_utf8(path).ok().filter(|path| !path.is_empty())
}

/// The folder a running process works in; `None` when it has exited, belongs to another user,
/// or its path is not text.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn folder_of(process: i32) -> Option<String> {
    std::fs::read_link(format!("/proc/{process}/cwd"))
        .ok()?
        .into_os_string()
        .into_string()
        .ok()
}

/// A running process's arguments as it was started; `None` when it has exited or belongs to
/// another user.
#[cfg(target_os = "macos")]
pub fn arguments_of(process: i32) -> Option<Vec<String>> {
    let mut size: libc::c_int = 0;
    let mut size_length = std::mem::size_of::<libc::c_int>();
    let mut longest = [libc::CTL_KERN, libc::KERN_ARGMAX];
    // SAFETY: the system writes one `c_int`, matching the length passed in `size`.
    let asked = unsafe {
        libc::sysctl(
            longest.as_mut_ptr(),
            2,
            std::ptr::from_mut(&mut size).cast(),
            &mut size_length,
            std::ptr::null_mut(),
            0,
        )
    };
    if asked != 0 || size <= 0 {
        return None;
    }
    let mut bytes = vec![0_u8; usize::try_from(size).ok()?];
    let mut length = bytes.len();
    let mut of_process = [libc::CTL_KERN, libc::KERN_PROCARGS2, process];
    // SAFETY: the system writes at most `length` bytes into `bytes`, which is that long, and
    // says how many it wrote.
    let read = unsafe {
        libc::sysctl(
            of_process.as_mut_ptr(),
            3,
            bytes.as_mut_ptr().cast(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    if read != 0 {
        return None;
    }
    read_process_arguments(bytes.get(..length)?)
}

/// Parses macOS's `KERN_PROCARGS2` layout: the argument count, the program path, nul padding
/// to a word boundary, then each argument nul-terminated, followed by the environment.
#[cfg(any(target_os = "macos", test))]
fn read_process_arguments(bytes: &[u8]) -> Option<Vec<String>> {
    let (count, rest) = bytes.split_first_chunk::<4>()?;
    let count = usize::try_from(i32::from_ne_bytes(*count)).ok()?;
    let path_end = rest.iter().position(|byte| *byte == 0)?;
    let after_path = &rest[path_end..];
    let first = after_path.iter().position(|byte| *byte != 0)?;
    let arguments: Vec<String> = after_path[first..]
        .split(|byte| *byte == 0)
        .take(count)
        .map(|argument| String::from_utf8_lossy(argument).into_owned())
        .collect();
    (arguments.len() == count).then_some(arguments)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn arguments_of(process: i32) -> Option<Vec<String>> {
    let bytes = std::fs::read(format!("/proc/{process}/cmdline")).ok()?;
    let arguments: Vec<String> = bytes
        .split(|byte| *byte == 0)
        .filter(|argument| !argument.is_empty())
        .map(|argument| String::from_utf8_lossy(argument).into_owned())
        .collect();
    (!arguments.is_empty()).then_some(arguments)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(arguments: &[&str]) -> Vec<String> {
        arguments.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn a_program_is_named_once_it_has_execed_and_forgotten_at_the_prompt() {
        let start = Instant::now();
        let later = |millis| start + Duration::from_millis(millis);
        let mut program = Program::default();
        // Just forked, it still shows its shell's arguments; once it has exec'd, its own.
        let fork = |_| Some(words(&["-zsh"]));
        assert!(program.look(Some(7), start, fork));
        assert_eq!(program.name(), Some("-zsh"));
        let execed = |_| Some(words(&["/usr/bin/vim", "notes.md"]));
        assert!(program.look(Some(7), later(100), execed));
        assert_eq!(program.name(), Some("vim"));
        // Settled, its arguments are no longer read.
        let unread = |_| -> Option<Vec<String>> { panic!("read after it settled") };
        assert!(!program.look(Some(7), later(2_500), unread));
        // A script is named by the script an interpreter runs.
        let npm = |_| Some(words(&["node", "/opt/homebrew/bin/npm", "run", "dev"]));
        assert!(program.look(Some(9), later(3_000), npm));
        assert_eq!(program.name(), Some("npm"));
        // Back at the prompt there is none.
        assert!(program.look(None, later(4_000), unread));
        assert_eq!(program.name(), None);
        assert!(!program.look(None, later(5_000), unread));
        // One whose arguments can't be read is asked again.
        let hidden = |_| None;
        assert!(!program.look(Some(11), later(6_000), hidden));
        assert!(program.look(Some(11), later(9_000), execed));
    }

    #[test]
    fn an_agent_is_known_by_its_programs_name_whatever_its_options_or_path() {
        assert_eq!(Agent::running(&words(&["claude"])), Some(Agent::Claude));
        assert_eq!(
            Agent::running(&words(&["claude", "--dangerously-skip-permissions"])),
            Some(Agent::Claude)
        );
        assert_eq!(
            Agent::running(&words(&["/Users/someone/.local/bin/claude", "--resume"])),
            Some(Agent::Claude)
        );
        assert_eq!(
            Agent::running(&words(&["node", "/opt/homebrew/bin/codex", "resume"])),
            Some(Agent::Codex)
        );
        assert_eq!(
            Agent::running(&words(&["node", "--no-warnings", "/x/bin/gemini.js"])),
            Some(Agent::Gemini)
        );
        assert_eq!(program_name("/x/bin/Serve.JS"), "Serve");
        let ping = r"C:\Windows\System32\PING.EXE";
        assert_eq!(
            program_name(ping),
            if cfg!(windows) { "PING" } else { ping }
        );
        assert_eq!(program_name("\u{65e5}\u{672c}"), "\u{65e5}\u{672c}");
        assert_eq!(Agent::running(&words(&["agent"])), Some(Agent::Cursor));
        assert_eq!(Agent::running(&words(&["agy"])), Some(Agent::Antigravity));
        assert_eq!(Agent::running(&words(&["opencode"])), Some(Agent::OpenCode));
        // The shell, another program, a program that only mentions an agent, and nothing.
        assert_eq!(Agent::running(&words(&["-zsh"])), None);
        assert_eq!(Agent::running(&words(&["vim", "claude"])), None);
        assert_eq!(Agent::running(&words(&["node", "server.js"])), None);
        assert_eq!(Agent::running(&words(&["node"])), None);
        assert_eq!(Agent::running(&[]), None);
    }

    #[test]
    fn agents_keep_their_own_names_and_only_some_have_a_mark() {
        let named: Vec<_> = Agent::ALL
            .iter()
            .map(|agent| (agent.label(), agent.logo()))
            .collect();
        assert_eq!(
            named,
            [
                ("Claude Code", Some("claude-code")),
                ("Codex", Some("codex")),
                ("Cursor", Some("cursor")),
                ("Antigravity", Some("antigravity")),
                ("OpenCode", None),
                ("Gemini", None),
                ("Grok", None),
                ("GitHub Copilot", None),
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_process_s_working_folder_is_read() {
        let here = std::env::current_dir().expect("the test's folder");
        let pid = i32::try_from(std::process::id()).expect("a pid");
        let read = folder_of(pid).expect("its folder");
        assert_eq!(
            std::fs::canonicalize(read).expect("read"),
            std::fs::canonicalize(here).expect("here")
        );
        assert_eq!(folder_of(i32::MAX), None, "no such process");
    }

    #[test]
    fn the_foregrounds_agent_is_followed_as_programs_come_and_go() {
        let now = Instant::now();
        let mut watch = Watch::new(10);
        let none = |_: i32| -> Option<Vec<String>> { panic!("nothing is asked about") };
        // The shell itself: no agent, and nothing changed.
        assert_eq!(watch.look(10, now, none), None);
        // Claude Code takes the foreground, and is asked about once.
        assert_eq!(
            watch.look(20, now, |process| {
                assert_eq!(process, 20);
                Some(words(&["claude", "--resume"]))
            }),
            Some(Some(Agent::Claude))
        );
        assert_eq!(watch.look(20, now, none), None);
        // Back to the shell: no agent any more.
        assert_eq!(watch.look(10, now, none), Some(None));
        // A program still showing its shell's arguments is re-checked until it execs.
        assert_eq!(watch.look(30, now, |_| Some(words(&["-zsh"]))), None);
        assert_eq!(watch.look(30, now + ASK_EVERY / 2, none), None);
        assert_eq!(
            watch.look(30, now + ASK_EVERY, |_| Some(words(&["codex"]))),
            Some(Some(Agent::Codex))
        );
        // One agent after another without the shell between them.
        assert_eq!(
            watch.look(40, now, |_| Some(words(&["agy"]))),
            Some(Some(Agent::Antigravity))
        );
        // A program that has exited reports nothing.
        assert_eq!(watch.look(50, now, |_| None), Some(None));
    }

    #[test]
    fn a_program_that_is_no_agent_is_left_alone_once_it_has_settled() {
        let mut watch = Watch::new(10);
        let started = Instant::now();
        assert_eq!(watch.look(20, started, |_| Some(words(&["vim"]))), None);
        assert_eq!(
            watch.look(20, started + SETTLE, |_| Some(words(&["vim"]))),
            None
        );
        let later = |_: i32| -> Option<Vec<String>> { panic!("a settled program is not asked") };
        assert_eq!(watch.look(20, started + SETTLE * 2, later), None);
        // Unless it becomes one: a script that worked for a while first.
        assert_eq!(watch.find(20, |_| Some(words(&["vim"]))), None);
        assert_eq!(watch.find(20, |_| None), None);
        assert_eq!(
            watch.find(20, |_| Some(words(&["claude", "--resume"]))),
            Some(Agent::Claude)
        );
        assert_eq!(watch.arguments(), words(&["claude", "--resume"]));
        // A program it runs that holds the terminal for a moment doesn't end it, and what was
        // found isn't found twice.
        assert_eq!(watch.find(30, later), None);
        assert_eq!(watch.look(20, started + SETTLE * 3, later), None);
        // Not even once it writes, for as long as the agent runs.
        assert!(watch.runs_behind(30, |group| group == 20));
        assert!(!watch.runs_behind(30, |_| false), "it has ended");
        assert!(
            !watch.runs_behind(20, |_| true),
            "it holds the terminal itself"
        );
        assert!(!watch.runs_behind(10, |_| true), "the shell has it back");
        assert_eq!(watch.look(10, started + SETTLE * 3, later), Some(None));
        assert!(!watch.runs_behind(30, |_| true), "there is none");
    }

    #[test]
    fn a_macs_record_of_a_process_is_read_into_its_arguments() {
        let mut record = 2_i32.to_ne_bytes().to_vec();
        record.extend_from_slice(b"/usr/local/bin/node\0\0\0\0node\0/opt/bin/codex\0HOME=/x\0");
        assert_eq!(
            read_process_arguments(&record),
            Some(words(&["node", "/opt/bin/codex"]))
        );
        // Fewer arguments than it says, or none of it at all.
        let mut short = 3_i32.to_ne_bytes().to_vec();
        short.extend_from_slice(b"/bin/sh\0sh\0");
        assert_eq!(read_process_arguments(&short), None);
        assert_eq!(read_process_arguments(&[]), None);
    }

    #[test]
    #[cfg(unix)]
    fn a_running_process_is_asked_for_its_arguments() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("start");
        let process = i32::try_from(child.id()).expect("a process id");
        let wanted = Some(words(&["/bin/sleep", "30"]));
        // On Linux the arguments appear once the new program has replaced the forked copy,
        // which can be a moment after the start returns; until then they are the parent's or
        // none. The app reads a running agent's again and again, so only the test waits.
        let started = std::time::Instant::now();
        let mut arguments = arguments_of(process);
        while arguments != wanted && started.elapsed() < std::time::Duration::from_secs(2) {
            std::thread::sleep(std::time::Duration::from_millis(10));
            arguments = arguments_of(process);
        }
        child.kill().expect("stop");
        child.wait().expect("wait");
        assert_eq!(arguments, wanted);
    }
}
