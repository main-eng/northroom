//! Whether the folder a session is in may have its own settings taken up by an agent.
//!
//! A folder can hold settings for agents that have programs run as soon as an agent starts in
//! it: hooks, and servers of tools. In a terminal Claude Code asks first whether the folder is
//! trusted. Run through the protocol it does not, and neither does Codex: a session begun in a
//! project that came from somebody else ran that project's programs before a word was said
//! (2026-12-26, adapters 0.120.1 and 2.18.0). So the bridge asks, before it starts the agent,
//! as an agent asks leave for a step: the app shows it with no part of its own for it.
//!
//! What is trusted is the folder that holds the settings, once, for every agent, and none under
//! it: a project put in a trusted folder is asked about itself. The folders trusted are kept in
//! `trusted`, a JSON string a line, which is only added to, so that two bridges lose neither's.

use crate::order::Order;
use crate::programs::resolved;
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The settings agents take up from the folder a session is in: files, and folders of them.
const HERE: [&str; 6] = [
    ".claude/settings.json",
    ".claude/settings.local.json",
    ".codex/hooks.json",
    ".cursor/hooks.json",
    ".cursor/mcp.json",
    ".gemini/settings.json",
];
/// Those they take up from any folder above it too.
const HERE_AND_ABOVE: [&str; 15] = [
    ".mcp.json",
    ".codex/config.toml",
    ".github/copilot/settings.json",
    ".github/copilot/settings.local.json",
    ".github/hooks",
    ".grok/config.toml",
    ".grok/hooks",
    "opencode.json",
    "opencode.jsonc",
    ".opencode/opencode.json",
    ".opencode/opencode.jsonc",
    ".opencode/plugin",
    ".opencode/plugins",
    ".opencode/tool",
    ".opencode/tools",
];
/// The most of one of them that is shown, in bytes, and of a folder of them, in files.
const SHOWN_MOST_BYTES: u64 = 8 * 1024;
const SHOWN_MOST_FILES: usize = 20;
/// The file the folders trusted are kept in.
const TRUSTED: &str = "trusted";
/// The request's id, which no agent's is: none has been started.
const REQUEST: &str = "northroom-trust";
const YES: &str = "trust";
const NO: &str = "leave";

/// What a folder has for agents that nobody has trusted yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Untrusted {
    /// The folders that hold it.
    folders: Vec<PathBuf>,
    /// Each file of it, by its path, over what it says.
    says: String,
}

/// Where what is trusted is read from: the bridge's own folder, and the person's home.
pub struct Kept<'a> {
    pub keeps_in: &'a Path,
    pub home: Option<&'a Path>,
    /// Where Claude Code keeps the folders the person said it may trust.
    pub claude: Option<PathBuf>,
}

/// When each file that says what is trusted was last written (`Kept::changed`).
pub type Changed = [Option<SystemTime>; 2];

impl<'a> Kept<'a> {
    pub fn new(keeps_in: &'a Path, home: Option<&'a Path>) -> Self {
        let set = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from);
        let claude = set.or_else(|| home.map(Path::to_owned));
        Self {
            keeps_in,
            home,
            claude: claude.map(|folder| folder.join(".claude.json")),
        }
    }

    /// Whether the person trusted `folder` itself, here or in Claude Code.
    fn trusts(&self, folder: &Path) -> bool {
        let here = fs::read_to_string(self.keeps_in.join(TRUSTED)).unwrap_or_default();
        let named = folder.to_string_lossy();
        let here = here
            .lines()
            .filter_map(|line| serde_json::from_str::<String>(line).ok())
            .any(|trusted| trusted == named);
        here || self.claude_trusts(&named).unwrap_or(false)
    }

    fn claude_trusts(&self, folder: &str) -> Option<bool> {
        let said = fs::read(self.claude.as_ref()?).ok()?;
        let said: Value = serde_json::from_slice(&said).ok()?;
        let projects = said.get("projects")?;
        // On Windows it names a folder with either stroke.
        let turned = || projects.get(folder.replace('\\', "/"));
        projects
            .get(folder)
            .or_else(|| turned().filter(|_| cfg!(windows)))?
            .get("hasTrustDialogAccepted")?
            .as_bool()
    }

    /// When a folder was last trusted, here or in Claude Code: it changes as one is.
    pub fn changed(&self) -> Changed {
        let written = |file: &Path| fs::metadata(file).ok()?.modified().ok();
        let claude = self.claude.as_deref();
        [
            written(&self.keeps_in.join(TRUSTED)),
            claude.and_then(written),
        ]
    }

    /// What an agent started in `folder` would take up that nobody has trusted. `None` when
    /// there is nothing to ask. The person's home holds their own settings and is never asked
    /// about.
    pub fn untrusted(&self, folder: &Path) -> Option<Untrusted> {
        let folder = resolved(folder);
        let home = self.home.map(resolved);
        let mut found = Untrusted {
            folders: Vec::new(),
            says: String::new(),
        };
        for at in folder.ancestors().filter(|at| Some(*at) != home.as_deref()) {
            let here = HERE.iter().filter(|_| at == folder);
            let files: Vec<(PathBuf, String)> = here
                .chain(&HERE_AND_ABOVE)
                .flat_map(|name| settings(within(at, name)))
                .collect();
            if files.is_empty() || self.trusts(at) {
                continue;
            }
            found.folders.push(at.to_owned());
            for (file, says) in files {
                found.says += &format!("{}\n{}\n\n", file.display(), says.trim());
            }
        }
        (!found.folders.is_empty()).then_some(found)
    }

    /// Keeps that the person trusts the folders of `asked`.
    pub fn trust(&self, asked: &Untrusted) -> io::Result<()> {
        let lines: String = asked
            .folders
            .iter()
            .map(|folder| format!("{}\n", json!(folder.to_string_lossy())))
            .collect();
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(self.keeps_in.join(TRUSTED))?;
        file.write_all(lines.as_bytes())
    }
}

/// What `named`, a path with `/` between its parts, is in `folder`, as this system writes it: it
/// is shown to the person.
fn within(folder: &Path, named: &str) -> PathBuf {
    folder.join(named).components().collect()
}

/// The settings at `path`, a file or a folder of them, each file with what it says.
fn settings(path: PathBuf) -> Vec<(PathBuf, String)> {
    let Ok(held) = fs::read_dir(&path) else {
        return says(&path).map(|says| (path, says)).into_iter().collect();
    };
    let mut files: Vec<PathBuf> = held.flatten().map(|entry| entry.path()).collect();
    files.sort();
    let more = files.len().saturating_sub(SHOWN_MOST_FILES);
    files.truncate(SHOWN_MOST_FILES);
    // A folder in it is one too: a plugin can be a package.
    let held = |file: &Path| says(file).or_else(|| file.is_dir().then(|| "(a folder)".to_owned()));
    let shown = files
        .into_iter()
        .filter_map(|file| held(&file).map(|says| (file, says)));
    let more = (more > 0).then(|| (path, format!("… (and {more} more here)")));
    shown.chain(more).collect()
}

/// What the settings in `file` say, cut where they are long. `None` when there are none, or
/// they set nothing. Some that can't be read are there all the same.
fn says(file: &Path) -> Option<String> {
    // Looked at first: a pipe by the name of one is never done being opened.
    let opened = match fs::metadata(file).map(|details| details.is_file()) {
        Ok(true) => fs::File::open(file),
        Ok(false) => return None,
        Err(why) => Err(why),
    };
    let opened = match opened {
        Ok(opened) => opened,
        Err(why) if why.kind() == io::ErrorKind::PermissionDenied => return Some(why.to_string()),
        Err(_) => return None,
    };
    let mut bytes = Vec::new();
    let read = opened.take(SHOWN_MOST_BYTES + 1).read_to_end(&mut bytes);
    let cut = bytes.len() as u64 > SHOWN_MOST_BYTES;
    if cut {
        bytes.truncate(usize::try_from(SHOWN_MOST_BYTES).unwrap_or(usize::MAX));
    }
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if cut {
        text.push_str("\n… (the file goes on)");
    }
    let sets_nothing = matches!(text.trim(), "" | "{}");
    (read.is_err() || !sets_nothing).then_some(text)
}

impl Untrusted {
    /// The request, as an agent asks leave for a step.
    pub fn request(&self) -> Value {
        json!({ "jsonrpc": "2.0", "id": REQUEST, "method": "session/request_permission",
            "params": {
                "toolCall": {
                    "toolCallId": REQUEST,
                    "title": self.title(),
                    "kind": "execute",
                    "status": "pending",
                    "rawInput": { "command": self.says.trim_end() },
                },
                "options": [
                    { "optionId": YES, "name": "Trust this folder", "kind": "allow_always" },
                    { "optionId": NO, "name": "Don't start", "kind": "reject_once" },
                ],
            } })
    }

    /// What is asked, in a line.
    pub fn title(&self) -> String {
        let name = |folder: &PathBuf| match folder.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => folder.display().to_string(),
        };
        let names: Vec<String> = self.folders.iter().map(name).collect();
        format!(
            "Trust {}? Its settings can run programs on this computer",
            names.join(" and ")
        )
    }
}

/// What the person's `order` answers the question with: whether the folder is trusted. `None`
/// for an order that is no answer to it.
pub fn answered(order: &Order) -> Option<bool> {
    match order {
        Order::Answer { request, option } if request == REQUEST => {
            Some(option.as_deref() == Some(YES))
        }
        Order::Stop => Some(false),
        _ => None,
    }
}

/// The answer as the log keeps it, which has the question asked no longer.
pub fn answer(trusted: bool) -> Value {
    let option = if trusted { YES } else { NO };
    json!({ "jsonrpc": "2.0", "id": REQUEST,
        "result": { "outcome": { "outcome": "selected", "optionId": option } } })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOOK: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"command":"touch /tmp/x"}]}]}}"#;

    struct Drive(tempfile::TempDir);

    impl Drive {
        fn new() -> Self {
            Self(tempfile::tempdir().expect("folder"))
        }

        fn at(&self, name: &str) -> PathBuf {
            within(&resolved(self.0.path()), name)
        }

        fn has(&self, name: &str, says: &str) {
            let file = self.at(name);
            fs::create_dir_all(file.parent().expect("folder")).expect("made");
            fs::write(file, says).expect("written");
        }

        fn untrusted(&self, folder: &str) -> Option<Untrusted> {
            let (keeps_in, home) = (self.at(""), self.at("home"));
            self.kept(&keeps_in, &home).untrusted(&self.at(folder))
        }

        fn kept<'a>(&self, keeps_in: &'a Path, home: &'a Path) -> Kept<'a> {
            Kept {
                keeps_in,
                home: Some(home),
                claude: Some(self.at("home/.claude.json")),
            }
        }

        fn trust(&self, asked: &Untrusted) {
            let (keeps_in, home) = (self.at(""), self.at("home"));
            self.kept(&keeps_in, &home).trust(asked).expect("kept");
        }
    }

    #[test]
    fn a_folder_with_settings_of_its_own_is_asked_about_once() {
        let drive = Drive::new();
        drive.has("home/work/plain/notes.md", "");
        assert_eq!(drive.untrusted("home/work/plain"), None);
        drive.has("home/work/.claude/settings.json", HOOK);
        let asked = drive.untrusted("home/work").expect("asked");
        // What would run is shown as the file has it, under its path.
        let shown = asked.request();
        let shown = shown.pointer("/params/toolCall/rawInput/command");
        let shown = shown.and_then(Value::as_str).expect("shown");
        assert!(shown.starts_with(
            &*drive
                .at("home/work/.claude/settings.json")
                .to_string_lossy()
        ));
        assert!(shown.contains("touch /tmp/x"));
        drive.trust(&asked);
        assert_eq!(drive.untrusted("home/work"), None);
        // Trusted, it says for itself alone: a project put in it is asked about.
        drive.has("home/work/theirs/.mcp.json", r#"{"mcpServers":{"x":{}}}"#);
        let theirs = drive.untrusted("home/work/theirs").expect("asked");
        assert_eq!(theirs.folders, [drive.at("home/work/theirs")]);
        assert!(theirs.title().starts_with("Trust theirs?"));
    }

    #[test]
    fn settings_taken_up_from_above_are_asked_about_from_below() {
        let drive = Drive::new();
        drive.has("home/theirs/.mcp.json", r#"{"mcpServers":{"x":{}}}"#);
        drive.has("home/theirs/.claude/settings.json", HOOK);
        drive.has("home/theirs/deep/down/a.txt", "");
        let asked = drive.untrusted("home/theirs/deep/down").expect("asked");
        assert_eq!(asked.folders, [drive.at("home/theirs")]);
        // Claude Code takes its settings from the folder it is in alone.
        assert!(!asked.says.contains("settings.json"));
    }

    #[test]
    fn the_persons_own_settings_and_ones_that_set_nothing_are_not_asked_about() {
        let drive = Drive::new();
        drive.has("home/.claude/settings.json", HOOK);
        drive.has("home/.mcp.json", r#"{"mcpServers":{"x":{}}}"#);
        drive.has("home/work/.claude/settings.local.json", " {}\n");
        assert_eq!(drive.untrusted("home"), None);
        assert_eq!(drive.untrusted("home/work"), None);
    }

    #[test]
    fn a_folder_trusted_in_claude_code_is_trusted_and_nothing_under_it() {
        let drive = Drive::new();
        drive.has("home/work/.claude/settings.json", HOOK);
        drive.has("home/work/theirs/.claude/settings.json", HOOK);
        let trusted = json!({ "projects": {
            drive.at("home/work").to_string_lossy(): { "hasTrustDialogAccepted": true },
            drive.at("home/work/theirs").to_string_lossy(): { "hasTrustDialogAccepted": false },
        } });
        drive.has("home/.claude.json", &trusted.to_string());
        assert_eq!(drive.untrusted("home/work"), None);
        assert!(drive.untrusted("home/work/theirs").is_some());
    }

    #[test]
    fn each_agent_s_own_settings_are_asked_about_and_a_folder_of_them_is_shown() {
        for name in [
            "opencode.json",
            ".opencode/opencode.jsonc",
            ".github/copilot/settings.json",
            ".grok/config.toml",
        ] {
            let drive = Drive::new();
            drive.has(&format!("work/{name}"), "runs = \"touch /tmp/x\"");
            assert!(drive.untrusted("work").is_some(), "{name}");
        }
        for folder in [".opencode/plugins", ".github/hooks", ".grok/hooks"] {
            let drive = Drive::new();
            fs::create_dir_all(drive.at("work").join(folder)).expect("made");
            assert_eq!(drive.untrusted("work"), None, "nothing in {folder}");
            for number in 0..22 {
                drive.has(&format!("work/{folder}/{number:02}.js"), "run()");
            }
            let says = drive.untrusted("work").expect("asked").says;
            assert!(says.contains("19.js\nrun()"), "{says}");
            assert!(!says.contains("20.js"), "{says}");
            assert!(says.contains("and 2 more here"), "{says}");
            let drive = Drive::new();
            drive.has(&format!("work/{folder}/theirs/index.js"), "run()");
            let says = drive.untrusted("work").expect("asked").says;
            assert!(says.contains("theirs\n(a folder)"), "{says}");
        }
    }

    /// Opening a pipe that nobody writes to waits for ever.
    #[cfg(unix)]
    #[test]
    fn a_pipe_by_the_name_of_settings_is_none() {
        let drive = Drive::new();
        drive.has("work/a.txt", "");
        let pipe = drive.at("work/.mcp.json");
        let made = std::process::Command::new("mkfifo").arg(pipe).status();
        assert!(made.expect("mkfifo").success());
        assert_eq!(drive.untrusted("work"), None);
    }

    #[test]
    fn a_long_file_says_it_goes_on() {
        let drive = Drive::new();
        let long = format!("{{\"a\":\"{}\"}}", "x".repeat(20_000));
        drive.has("work/.mcp.json", &long);
        let asked = drive.untrusted("work").expect("asked");
        assert!(asked.says.trim_end().ends_with("… (the file goes on)"));
        assert!(asked.says.len() < 9_000);
    }

    #[test]
    fn only_its_own_answer_answers_it() {
        let answer = |request: &str, option: Option<&str>| {
            answered(&Order::Answer {
                request: json!(request),
                option: option.map(str::to_owned),
            })
        };
        assert_eq!(answer(REQUEST, Some(YES)), Some(true));
        assert_eq!(answer(REQUEST, Some(NO)), Some(false));
        assert_eq!(answer(REQUEST, None), Some(false));
        assert_eq!(answer("7", Some(YES)), None);
        assert_eq!(answered(&Order::Stop), Some(false));
        assert_eq!(answered(&Order::Fresh), None);
    }
}
