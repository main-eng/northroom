//! Whether the folder a session is in may have its own settings taken up by an agent.
//!
//! A folder can hold settings for agents that have programs run as soon as an agent starts in
//! it: hooks, and servers of tools. In a terminal Claude Code asks first whether the folder is
//! trusted. Run through the protocol it does not, and neither does Codex: a session begun in a
//! project that came from somebody else ran that project's programs before a word was said
//! (2026-12-26, adapters 0.120.1 and 2.18.0). So the bridge asks, before it starts the agent,
//! as an agent asks leave for a step: the app shows it with no part of its own for it.
//!
//! What is trusted is the folder that holds the settings, for every agent, and none under it: a
//! project put in a trusted folder is asked about itself. It is trusted as its settings were
//! then: one that says something else since, as a change fetched from others can have it, is
//! asked about again. What a setting runs is not looked into: a script it names can change.
//!
//! It is kept in `trusted`, a line for each of the settings with the sum of what they said,
//! `["/the/folder", "9f86…"]`. The file is only added to, so that two bridges lose neither's.
//! Until 2026-12-31 a line was the folder alone, which is asked about once more.

use crate::order::Order;
use crate::programs::resolved;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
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
/// Where Claude Code writes what the person lets it do for good, as they say so, and under what:
/// that would have a folder they trust asked about day after day. All else there is as anywhere.
const WRITTEN_BY_CLAUDE: &str = ".claude/settings.local.json";
const LETS: &str = "permissions";
const ALWAYS: &str = "allow";
/// The most of the settings that is gone by to tell whether they changed, in bytes: a plugin can
/// be a package. Past it a file counts by its name and how long it is.
const READ_MOST_BYTES: u64 = 16 * 1024 * 1024;
/// The file the folders trusted are kept in.
const TRUSTED: &str = "trusted";
/// Kept as the sum of a trusted folder that had no settings. It is no file's.
const NO_SETTINGS: &str = "";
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
    /// What is kept once it is trusted: the folder of each of the settings, and their sum.
    sums: Vec<(PathBuf, String)>,
}

/// Settings a folder has for agents.
struct Settings {
    sum: String,
    /// They are only what Claude Code wrote that the person lets it do.
    only_lets: bool,
    /// Each file of them, with what is shown of it.
    files: Vec<(PathBuf, String)>,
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

    /// What is trusted, as the files that say so have it now.
    fn read(&self) -> Yeses {
        let kept = fs::read_to_string(self.keeps_in.join(TRUSTED)).unwrap_or_default();
        let lines = kept.lines();
        let claude = self.claude.as_ref().and_then(|file| fs::read(file).ok());
        let claude = claude.and_then(|said| serde_json::from_slice::<Value>(&said).ok());
        Yeses {
            here: lines
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect(),
            claude: claude.unwrap_or_default(),
        }
    }

    /// The sums of the settings of `folder` itself that the person trusted, here or in Claude
    /// Code. That one keeps no more than that they trust the folder, so it is taken as it is
    /// when this first meets it, with no settings yet too: ones that come later are new.
    fn trusts(&self, folder: &Path, yeses: &Yeses) -> Vec<String> {
        let named = folder.to_string_lossy();
        let sums: Vec<String> = yeses.sums(&named).map(str::to_owned).collect();
        if !sums.is_empty() || !yeses.claude_trusts(&named).unwrap_or(false) {
            return sums;
        }
        let held = settings_of(folder, true);
        let mut sums: Vec<String> = held.into_iter().map(|held| held.sum).collect();
        if sums.is_empty() {
            sums.push(NO_SETTINGS.to_owned());
        }
        let met: Vec<(PathBuf, String)> = sums
            .iter()
            .map(|sum| (folder.to_owned(), sum.clone()))
            .collect();
        // Not kept, it is taken as it is the next time too.
        let _ = self.keep(&met);
        sums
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
            sums: Vec::new(),
        };
        let yeses = self.read();
        for at in folder.ancestors().filter(|at| Some(*at) != home.as_deref()) {
            let held = self.untrusted_of(at, at == folder, &yeses);
            if !held.is_empty() {
                found.add(at, held);
            }
        }
        (!found.folders.is_empty()).then_some(found)
    }

    /// What the folder `at` itself holds (`settings_of`) that nobody has trusted as it is now.
    fn untrusted_of(&self, at: &Path, here: bool, yeses: &Yeses) -> Vec<Settings> {
        let mut held = settings_of(at, here);
        let trusted = self.trusts(at, yeses);
        held.retain(|settings| {
            let only_lets = settings.only_lets && !trusted.is_empty();
            !only_lets && !trusted.contains(&settings.sum)
        });
        held
    }

    /// Keeps that the person trusts the folders of `asked`, as they were when they were asked.
    pub fn trust(&self, asked: &Untrusted) -> io::Result<()> {
        self.keep(&asked.sums)
    }

    fn keep(&self, sums: &[(PathBuf, String)]) -> io::Result<()> {
        let lines: String = sums
            .iter()
            .map(|(folder, sum)| format!("{}\n", json!([folder.to_string_lossy(), sum])))
            .collect();
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(self.keeps_in.join(TRUSTED))?;
        file.write_all(lines.as_bytes())
    }
}

/// What the files that say what is trusted said as they were read.
struct Yeses {
    /// Each folder trusted here with the sum of settings it had, one pair for each.
    here: Vec<(String, String)>,
    /// What Claude Code keeps of its projects, among much else.
    claude: Value,
}

impl Yeses {
    fn sums<'a>(&'a self, folder: &'a str) -> impl Iterator<Item = &'a str> {
        let of_it = self.here.iter().filter(move |(at, _)| at == folder);
        of_it.map(|(_, sum)| &**sum)
    }

    fn claude_trusts(&self, folder: &str) -> Option<bool> {
        let projects = self.claude.get("projects")?;
        // On Windows it names a folder with either stroke.
        let turned = || projects.get(folder.replace('\\', "/"));
        projects
            .get(folder)
            .or_else(|| turned().filter(|_| cfg!(windows)))?
            .get("hasTrustDialogAccepted")?
            .as_bool()
    }
}

/// What `named`, a path with `/` between its parts, is in `folder`, as this system writes it: it
/// is shown to the person.
fn within(folder: &Path, named: &str) -> PathBuf {
    folder.join(named).components().collect()
}

/// What the folder `at` holds for agents: for one started in it (`here`), or in one below it.
fn settings_of(at: &Path, here: bool) -> Vec<Settings> {
    let names = HERE.iter().filter(|_| here).chain(&HERE_AND_ABOVE);
    let held = names.filter_map(|name| {
        let path = within(at, name);
        let files = settings(path.clone());
        if files.is_empty() {
            return None;
        }
        let others = (*name == WRITTEN_BY_CLAUDE).then(|| besides_lets(&path));
        let others = others.flatten();
        Some(Settings {
            sum: sum_of(name, &path, others.as_ref()),
            only_lets: others.is_some_and(|others| others == json!({})),
            files,
        })
    });
    held.collect()
}

/// The sum of the settings `named` at `path`: of their name, and all that they say, or of
/// `others` when that is what counts of them.
fn sum_of(named: &str, path: &Path, others: Option<&Value>) -> String {
    let mut sum = Sha256::new();
    sum.update(named);
    match others {
        Some(others) => sum.update(others.to_string()),
        None => add(&mut sum, path, &mut { READ_MOST_BYTES }),
    }
    let sum = sum.finalize();
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What the settings in `file` say besides what they always let an agent do. `None` when they
/// can't be read.
fn besides_lets(file: &Path) -> Option<Value> {
    let mut says: Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    let others = says.as_object_mut()?;
    if let Some(lets) = others.get_mut(LETS).and_then(Value::as_object_mut) {
        lets.remove(ALWAYS);
        if lets.is_empty() {
            others.remove(LETS);
        }
    }
    Some(says)
}

/// Adds to `sum` what the file at `path` says, or each in the folder there and in those within,
/// of which `left` bytes are still read. A folder in it that is a link is not gone into: it can
/// lead back.
fn add(sum: &mut Sha256, path: &Path, left: &mut u64) {
    if let Ok(held) = fs::read_dir(path) {
        let mut held: Vec<PathBuf> = held.flatten().map(|entry| entry.path()).collect();
        held.sort();
        for file in held {
            let name = file.file_name().unwrap_or_default();
            sum.update(name.as_encoded_bytes());
            sum.update([0]);
            match fs::read_link(&file) {
                Ok(leads) if file.is_dir() => sum.update(leads.as_os_str().as_encoded_bytes()),
                _ => add(sum, &file, left),
            }
        }
        return;
    }
    // A pipe by the name of one is never done being opened.
    let Some(about) = fs::metadata(path).ok().filter(|about| about.is_file()) else {
        return;
    };
    sum.update(about.len().to_le_bytes());
    let Ok(mut file) = fs::File::open(path) else {
        return;
    };
    let mut piece = [0; 16 * 1024];
    loop {
        let most = usize::try_from(*left).map_or(piece.len(), |left| left.min(piece.len()));
        let Ok(read @ 1..) = file.read(&mut piece[..most]) else {
            return;
        };
        sum.update(&piece[..read]);
        *left -= read as u64;
    }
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
    /// Adds what the folder `at` `held`.
    fn add(&mut self, at: &Path, held: Vec<Settings>) {
        self.folders.push(at.to_owned());
        for settings in held {
            for (file, says) in settings.files {
                self.says += &format!("{}\n{}\n\n", file.display(), says.trim());
            }
            self.sums.push((at.to_owned(), settings.sum));
        }
    }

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
        // Trusted, it is for itself alone: a project put in it is asked about.
        drive.has("home/work/theirs/.mcp.json", r#"{"mcpServers":{"x":{}}}"#);
        let theirs = drive.untrusted("home/work/theirs").expect("asked");
        assert_eq!(theirs.folders, [drive.at("home/work/theirs")]);
        assert!(theirs.title().starts_with("Trust theirs?"));
    }

    /// A change fetched from others had a trusted folder run whatever it said, unasked, until
    /// 2026-12-31: what was kept was the folder's path alone.
    #[test]
    fn a_trusted_folder_whose_settings_changed_is_asked_about_again() {
        let long = |last: &str| format!("{{\"a\":\"{}{last}\"}}", "x".repeat(20_000));
        for (name, before, after) in [
            (".claude/settings.json", HOOK, &*HOOK.replace("/x", "/y")),
            // Past what is shown of a file.
            (".mcp.json", &*long("1"), &*long("2")),
            // In a folder of them, and in a package there.
            (".opencode/plugins/one.js", "run(1)", "run(2)"),
            (".opencode/plugins/theirs/lib/index.js", "run(1)", "run(2)"),
        ] {
            let drive = Drive::new();
            drive.has("work/opencode.json", r#"{"mcp":{"kept":{}}}"#);
            drive.has(&format!("work/{name}"), before);
            drive.trust(&drive.untrusted("work").expect("asked"));
            assert_eq!(drive.untrusted("work"), None, "{name}");
            drive.has(&format!("work/{name}"), after);
            let asked = drive.untrusted("work").expect(name);
            // What did not change is not shown again.
            assert!(!asked.says.contains("kept"), "{}", asked.says);
            drive.trust(&asked);
            assert_eq!(drive.untrusted("work"), None, "{name}");
            // It was trusted as it was, too: another branch is not asked about each time.
            drive.has(&format!("work/{name}"), before);
            assert_eq!(drive.untrusted("work"), None, "{name}");
        }
        // Settings that come later are asked about, and ones that go are not.
        let drive = Drive::new();
        drive.has("work/.mcp.json", r#"{"mcpServers":{"x":{}}}"#);
        drive.trust(&drive.untrusted("work").expect("asked"));
        drive.has("work/.claude/settings.json", HOOK);
        drive.trust(&drive.untrusted("work").expect("asked"));
        fs::remove_file(drive.at("work/.mcp.json")).expect("removed");
        assert_eq!(drive.untrusted("work"), None);
    }

    #[test]
    fn a_folder_trusted_before_sums_were_kept_is_asked_about_once_more() {
        let drive = Drive::new();
        drive.has("work/.mcp.json", r#"{"mcpServers":{"x":{}}}"#);
        let folder = json!(drive.at("work").to_string_lossy());
        drive.has("trusted", &format!("{folder}\n"));
        drive.trust(&drive.untrusted("work").expect("asked"));
        assert_eq!(drive.untrusted("work"), None);
    }

    #[test]
    fn what_claude_code_lets_itself_do_is_no_change_and_a_hook_beside_it_is() {
        let drive = Drive::new();
        let local = "work/.claude/settings.local.json";
        drive.has(local, r#"{"permissions":{"allow":["Bash(ls)"]}}"#);
        drive.trust(&drive.untrusted("work").expect("asked"));
        drive.has(
            local,
            r#"{"permissions":{"allow":["Bash(ls)","Bash(pwd)"]}}"#,
        );
        assert_eq!(drive.untrusted("work"), None);
        for changed in [
            r#"{"permissions":{"allow":["Bash(ls)"],"defaultMode":"bypassPermissions"}}"#,
            HOOK,
        ] {
            drive.has(local, changed);
            assert!(drive.untrusted("work").is_some(), "{changed}");
        }
        // What it is let do is no change to a hook that is trusted either.
        drive.trust(&drive.untrusted("work").expect("asked"));
        let both = HOOK.replacen('{', r#"{"permissions":{"allow":["Bash(ls)"]},"#, 1);
        drive.has(local, &both);
        assert_eq!(drive.untrusted("work"), None);
        // In the settings a project shares, what it lets an agent do is somebody else's word.
        let shared = "work/.claude/settings.json";
        drive.has(shared, r#"{"permissions":{"allow":["Bash(ls)"]}}"#);
        drive.trust(&drive.untrusted("work").expect("asked"));
        drive.has(shared, r#"{"permissions":{"allow":["Bash"]}}"#);
        assert!(drive.untrusted("work").is_some());
        // The first thing allowed for good makes the file, in a folder trusted before it was there.
        let drive = Drive::new();
        drive.has("work/.mcp.json", r#"{"mcpServers":{"x":{}}}"#);
        drive.trust(&drive.untrusted("work").expect("asked"));
        drive.has(local, r#"{"permissions":{"allow":["Bash(ls)"]}}"#);
        assert_eq!(drive.untrusted("work"), None);
    }

    /// A folder of settings can be a link to where the project has them, and one in it can lead
    /// back to where it began.
    #[cfg(unix)]
    #[test]
    fn a_linked_folder_of_settings_is_gone_by_what_it_leads_to() {
        use std::os::unix::fs::symlink;
        let drive = Drive::new();
        drive.has("work/src/one.js", "run(1)");
        drive.has("work/.opencode/readme.md", "");
        symlink("../src", drive.at("work/.opencode/plugins")).expect("a link");
        symlink("..", drive.at("work/src/back")).expect("a link back");
        drive.trust(&drive.untrusted("work").expect("asked"));
        assert_eq!(drive.untrusted("work"), None);
        drive.has("work/src/one.js", "run(2)");
        assert!(drive.untrusted("work").is_some());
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
        // Not shown, they are not trusted with the rest.
        drive.trust(&asked);
        assert_eq!(drive.untrusted("home/theirs/deep/down"), None);
        let asked = drive.untrusted("home/theirs").expect("asked");
        assert!(asked.says.contains("settings.json") && !asked.says.contains(".mcp.json"));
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
        // Met from below first, all that it has for agents is trusted as it is now.
        drive.has("home/work/.mcp.json", r#"{"mcpServers":{"x":{}}}"#);
        drive.has("home/work/deep/a.txt", "");
        assert_eq!(drive.untrusted("home/work/deep"), None);
        assert_eq!(drive.untrusted("home/work"), None);
        assert!(drive.untrusted("home/work/theirs").is_some());
        // Trust given there is no way round being asked when it changes.
        drive.has("home/work/.claude/settings.json", &HOOK.replace("/x", "/y"));
        assert!(drive.untrusted("home/work").is_some());
    }

    #[test]
    fn settings_that_come_to_a_folder_trusted_in_claude_code_later_are_asked_about() {
        for (met, asked) in [("home/work", "home/work"), ("home/work/deep", "home/work")] {
            let drive = Drive::new();
            drive.has("home/work/deep/a.txt", "");
            let work = drive.at("home/work");
            let trusted = json!({ "projects": {
                work.to_string_lossy(): { "hasTrustDialogAccepted": true } } });
            drive.has("home/.claude.json", &trusted.to_string());
            assert_eq!(drive.untrusted(met), None);
            drive.has("home/work/.claude/settings.json", HOOK);
            drive.trust(&drive.untrusted(asked).expect("a change fetched since"));
            assert_eq!(drive.untrusted(asked), None);
        }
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
