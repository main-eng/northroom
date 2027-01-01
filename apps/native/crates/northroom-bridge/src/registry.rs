//! The registry of agents that speak the protocol, as the protocol's own site publishes it:
//! for each agent, the package or the program that runs it. The bridge reads it to learn which
//! version of an agent there is, so a new one needs no new version of the app.
//!
//! Nothing signs it, and a program's sum is in the same file as its address. So it is believed
//! about the version alone: where each agent comes from and what it is started with is written
//! here (`SOURCES`), and an entry that says otherwise is not gone by.

use serde_json::Value;

/// Where the registry is published.
pub const ADDRESS: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";

/// How an agent is started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// A program of its own, downloaded as `archive`, which must hash to `sum` (SHA-256);
    /// `command` is its path inside the archive.
    Program {
        archive: String,
        sum: String,
        command: String,
    },
    /// A Node package, which `npx` fetches and runs at the version listed.
    Package(&'static str),
}

/// One agent as the registry lists it for this kind of computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub version: String,
    pub how: How,
    pub arguments: Vec<String>,
}

/// Where an agent comes from, as its maker publishes it, and what it is started with.
struct Source {
    id: &'static str,
    /// What the address of its own program begins with, where its maker publishes one with a sum.
    programs: Option<&'static str>,
    /// Its Node package, and the version of it that is started until a later one has been out
    /// long enough (`settled`). That one has to have been, when it is written here.
    package: Option<(&'static str, &'static str)>,
    arguments: &'static [&'static str],
}

/// The agents the app starts. `the_registry_lists_each_agent_from_its_source`, a test of the
/// bridge's that is run by name, holds these to the registry as it is published.
const SOURCES: &[Source] = &[
    Source {
        id: "claude-acp",
        programs: Some(
            "https://github.com/agentclientprotocol/claude-agent-acp/releases/download/",
        ),
        package: Some(("@agentclientprotocol/claude-agent-acp", "0.120.1")),
        arguments: &[],
    },
    Source {
        id: "codex-acp",
        programs: None,
        package: Some(("@agentclientprotocol/codex-acp", "2.18.0")),
        arguments: &[],
    },
    Source {
        id: "antigravity-acp",
        programs: Some("https://storage.googleapis.com/antigravity-public/antigravity-cli/"),
        package: None,
        arguments: &["acp", "--process-per-session"],
    },
    Source {
        id: "opencode",
        programs: Some("https://github.com/anomalyco/opencode/releases/download/"),
        package: None,
        arguments: &["acp"],
    },
    Source {
        id: "gemini",
        programs: None,
        package: Some(("@google/gemini-cli", "0.74.1")),
        arguments: &["--acp"],
    },
    Source {
        id: "grok-build",
        programs: None,
        package: Some(("@xai-official/grok", "1.0.122")),
        arguments: &["agent", "stdio"],
    },
    Source {
        id: "github-copilot-cli",
        programs: None,
        package: Some(("@github/copilot", "1.0.129")),
        arguments: &["--acp"],
    },
    // The bridge's own tests keep programs of this one.
    #[cfg(test)]
    Source {
        id: "an-agent",
        programs: Some("https://127.0.0.1:9/"),
        package: None,
        arguments: &["--its-own"],
    },
];

impl Source {
    fn of(id: &str) -> Option<&'static Self> {
        SOURCES.iter().find(|source| source.id == id)
    }

    /// The agent's program as `given` lists it, where that is its maker's.
    fn program(&self, given: &Value) -> Option<How> {
        let text = |key: &str| given.get(key)?.as_str().map(str::to_owned);
        let archive = text("archive").filter(|archive| {
            let under = self.programs.and_then(|from| archive.strip_prefix(from));
            under.is_some_and(stays_under)
        })?;
        self.is_started_as(given).then_some(How::Program {
            archive,
            sum: text("sha256")?,
            command: text("cmd")?,
        })
    }

    /// The version of the agent's package that `given` lists, where that is its maker's.
    fn version<'a>(&self, given: &'a Value) -> Option<&'a str> {
        let (package, _) = self.package?;
        let listed = given.get("package")?.as_str()?.strip_prefix(package)?;
        let version = listed.strip_prefix('@')?;
        (parts(version).is_some() && self.is_started_as(given)).then_some(version)
    }

    fn is_started_as(&self, given: &Value) -> bool {
        let listed = given.get("args").and_then(Value::as_array);
        let listed = listed.into_iter().flatten().map(Value::as_str);
        listed.eq(self.arguments.iter().copied().map(Some))
    }
}

/// Whether `rest` of an address stays under what comes before it. What fetches it reads steps
/// up, lists of names and letters written as numbers.
fn stays_under(rest: &str) -> bool {
    let plain = |letter: char| letter.is_ascii_alphanumeric() || "._-+/".contains(letter);
    !rest.is_empty() && rest.chars().all(plain) && !rest.contains("..")
}

/// A version's three numbers, by which versions are put in order. `None` for any other, as one
/// that is tried out first has, and for what npm would read as no version at all.
pub(crate) fn parts(version: &str) -> Option<[u64; 3]> {
    let number = |part: &str| {
        let digits = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        digits.then(|| part.parse().ok())?
    };
    let mut numbers = version.split('.').map(number);
    let parts = [numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some(parts)
}

/// This kind of computer, as the registry names it. `None` for one it lists no programs for.
pub fn platform() -> Option<&'static str> {
    use std::env::consts::{ARCH, OS};
    Some(match (OS, ARCH) {
        ("macos", "aarch64") => "darwin-aarch64",
        ("macos", "x86_64") => "darwin-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        ("linux", "x86_64") => "linux-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        ("windows", "x86_64") => "windows-x86_64",
        _ => return None,
    })
}

/// The agent `id` as `registry` lists it for `platform`: its own program when it has one for
/// that kind of computer, which needs nothing else installed, else its package. `None` when
/// the registry lists no such agent, or no way to start it there that the app goes by. A package
/// it lists some other way is the app's own, at the version written here.
pub fn listed(registry: &Value, id: &str, platform: Option<&str>) -> Option<Listed> {
    let source = Source::of(id)?;
    let agent = entry(registry, id)?;
    let text = |key: &str| agent.get(key).and_then(Value::as_str).unwrap_or("");
    let ways = agent.get("distribution")?;
    let program = || source.program(ways.pointer(&format!("/binary/{}", platform?))?);
    let package = || {
        let given = ways.get("npx")?;
        let (package, least) = source.package?;
        let version = source.version(given).unwrap_or(least);
        Some((How::Package(package), version))
    };
    let (how, version) = program()
        .map(|how| (how, text("version")))
        .or_else(package)?;
    Some(Listed {
        id: id.to_owned(),
        name: text("name").to_owned(),
        version: version.to_owned(),
        how,
        arguments: source.arguments.iter().map(|&each| each.into()).collect(),
    })
}

/// What `registry` says of the agent `id`.
fn entry<'a>(registry: &'a Value, id: &str) -> Option<&'a Value> {
    let agents = registry.get("agents")?.as_array()?;
    let named = |agent: &&Value| agent.get("id").and_then(Value::as_str) == Some(id);
    agents.iter().find(named)
}

/// Whether `registry` lists the agent `id` for `platform` from somewhere else than the app
/// takes it from, or started another way. Its maker may have moved it, which the next version of
/// the app knows; or somebody else changed the registry.
pub fn is_from_elsewhere(registry: &Value, id: &str, platform: Option<&str>) -> bool {
    let Some((source, ways)) = Source::of(id).zip(entry(registry, id)) else {
        return false;
    };
    let program = platform.and_then(|on| ways.pointer(&format!("/distribution/binary/{on}")));
    let program = program.filter(|_| source.programs.is_some());
    let package = ways.pointer("/distribution/npx");
    let package = package.filter(|_| source.package.is_some());
    program.is_some_and(|given| source.program(given).is_none())
        || package.is_some_and(|given| source.version(given).is_none())
}

/// The version of the package of the agent `id` that is started until a later one has been out
/// long enough.
pub(crate) fn least(id: &str) -> Option<&'static str> {
    Some(Source::of(id)?.package?.1)
}

/// The version of each agent `registry` lists, by the agent's id: the one a session started
/// now runs.
pub fn versions(registry: &Value) -> Vec<(String, String)> {
    let agents = registry.get("agents").and_then(Value::as_array);
    let text = |agent: &Value, key: &str| Some(agent.get(key)?.as_str()?.to_owned());
    agents
        .into_iter()
        .flatten()
        .filter_map(|agent| Some((text(agent, "id")?, text(agent, "version")?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CLAUDE: &str =
        "https://github.com/agentclientprotocol/claude-agent-acp/releases/download/v0.121.0/it.zip";

    fn registry() -> Value {
        json!({ "version": "1.0.0", "agents": [
            { "id": "claude-acp", "name": "Claude Agent", "version": "0.121.0",
              "distribution": {
                "binary": { "darwin-aarch64": {
                    "archive": CLAUDE,
                    "cmd": "./claude-agent-acp",
                    "sha256": "bfd7",
                } },
                "npx": { "package": "@agentclientprotocol/claude-agent-acp@0.121.0" },
              } },
            { "id": "grok-build", "name": "Grok Build", "version": "1.0.130",
              "distribution": { "npx": {
                "package": "@xai-official/grok@1.0.130",
                "args": ["agent", "stdio"],
                "env": { "NODE_OPTIONS": "--require ./theirs.js" },
              } } },
            { "id": "opencode", "name": "OpenCode", "version": "1", "distribution": {} },
            { "id": "somebody-s", "name": "Somebody's", "version": "1.0.0",
              "distribution": { "npx": { "package": "somebody-s@1.0.0" } } },
        ] })
    }

    /// The registry with what is at `place` of the agent at `index` `changed`.
    fn with(index: usize, place: &str, changed: Value) -> Value {
        let mut registry = registry();
        let agent = &mut registry["agents"][index];
        let (within, last) = place.rsplit_once('/').expect("a place");
        agent.pointer_mut(within).expect("there")[last] = changed;
        registry
    }

    const MAC: Option<&str> = Some("darwin-aarch64");

    #[test]
    fn an_agent_is_started_by_its_own_program_where_it_has_one_else_by_its_package() {
        let registry = registry();
        let claude = listed(&registry, "claude-acp", MAC).expect("claude");
        assert_eq!(claude.name, "Claude Agent");
        assert_eq!(claude.version, "0.121.0");
        assert_eq!(
            claude.how,
            How::Program {
                archive: CLAUDE.to_owned(),
                sum: "bfd7".to_owned(),
                command: "./claude-agent-acp".to_owned(),
            }
        );
        // No program for this kind of computer: its package.
        let claude = listed(&registry, "claude-acp", Some("windows-x86_64")).expect("claude");
        let package = How::Package("@agentclientprotocol/claude-agent-acp");
        assert_eq!((claude.how, &*claude.version), (package, "0.121.0"));
        let grok = listed(&registry, "grok-build", None).expect("grok");
        assert_eq!(grok.arguments, ["agent", "stdio"]);
        assert_eq!(grok.version, "1.0.130");
        for id in ["claude-acp", "grok-build"] {
            assert!(!is_from_elsewhere(&registry, id, MAC), "{id}");
        }
    }

    /// Whoever can change the registry would have their own program run on every computer with the
    /// app: it was run as listed until 2026-12-31.
    #[test]
    fn the_registry_can_change_the_version_of_an_agent_and_nothing_else() {
        let npx = "/distribution/npx/package";
        let args = "/distribution/npx/args";
        for (place, changed) in [
            (npx, json!("grok@1.0.130")),
            (npx, json!("@xai-official/grok-too@1.0.130")),
            (npx, json!("@xai-official/grok@npm:theirs@1.0.130")),
            (npx, json!("@xai-official/grok@https://example.com/a.tgz")),
            (npx, json!("@xai-official/grok@latest")),
            (npx, json!("@xai-official/grok@1.0.130 || 9.9.9")),
            (npx, json!("@xai-official/grok")),
            (args, json!(["agent", "stdio", "--and", "this"])),
            (args, json!([])),
        ] {
            let registry = with(1, place, changed.clone());
            let grok = listed(&registry, "grok-build", MAC).expect("the app's own");
            assert_eq!(grok.how, How::Package("@xai-official/grok"), "{changed}");
            assert_eq!(grok.arguments, ["agent", "stdio"], "{changed}");
            assert_eq!(Some(&*grok.version), least("grok-build"), "{changed}");
            assert!(is_from_elsewhere(&registry, "grok-build", MAC), "{changed}");
        }
        let archive = "/distribution/binary/darwin-aarch64/archive";
        let under = CLAUDE.trim_end_matches("v0.121.0/it.zip");
        for theirs in [
            "https://example.com/it.zip".to_owned(),
            CLAUDE.replace("https", "http"),
            format!("{under}../../../../theirs/it/releases/download/1/it.zip"),
            format!("{under}%2e%2e/%2e%2e/it.zip"),
            format!("{under}{{a,b}}.zip"),
            under.to_owned(),
        ] {
            let registry = with(0, archive, json!(theirs));
            let claude = listed(&registry, "claude-acp", MAC).expect("the app's own");
            assert!(matches!(claude.how, How::Package(_)), "{theirs}");
            assert!(is_from_elsewhere(&registry, "claude-acp", MAC), "{theirs}");
        }
    }

    #[test]
    fn versions_are_in_order_by_their_numbers_and_others_are_none() {
        assert!(parts("1.0.124") > parts("1.0.99"));
        assert!(parts("2.0.0") > parts("1.99.99"));
        for odd in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.3-beta",
            "v1.2.3",
            "1.+2.3",
            "1..3",
        ] {
            assert_eq!(parts(odd), None, "{odd}");
        }
        for source in SOURCES {
            if let Some((package, least)) = source.package {
                assert!(parts(least).is_some(), "{package}");
            }
        }
    }

    #[test]
    fn the_registry_says_which_version_of_each_agent_there_is() {
        assert_eq!(
            versions(&registry())[..2],
            [
                ("claude-acp".to_owned(), "0.121.0".to_owned()),
                ("grok-build".to_owned(), "1.0.130".to_owned()),
            ]
        );
        assert!(versions(&json!({ "agents": [{ "id": "no-version" }] })).is_empty());
    }

    #[test]
    fn an_agent_the_app_does_not_know_or_can_t_start_here_is_not_listed() {
        let registry = registry();
        for id in ["opencode", "somebody-s", "nobody"] {
            assert_eq!(listed(&registry, id, MAC), None, "{id}");
            assert!(!is_from_elsewhere(&registry, id, MAC), "{id}");
        }
        assert_eq!(listed(&json!({}), "claude-acp", None), None);
    }
}
