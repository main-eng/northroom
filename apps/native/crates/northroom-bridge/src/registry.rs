//! The registry of agents that speak the protocol, as the protocol's own site publishes it:
//! for each agent, the package or the program that runs it. The bridge reads it to learn how
//! an agent is started, so a new version of an agent needs no new version of the app.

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
    /// A package that `runner` fetches and runs: `npx` (Node) or `uvx` (Python).
    Package {
        runner: &'static str,
        package: String,
    },
}

/// One agent as the registry lists it for this kind of computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub version: String,
    pub how: How,
    pub arguments: Vec<String>,
    pub environment: Vec<(String, String)>,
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
/// the registry lists no such agent, or no way to start it there.
pub fn listed(registry: &Value, id: &str, platform: Option<&str>) -> Option<Listed> {
    let agents = registry.get("agents")?.as_array()?;
    let agent = agents
        .iter()
        .find(|agent| agent.get("id").and_then(Value::as_str) == Some(id))?;
    let ways = agent.get("distribution")?;
    let (how, given) = platform
        .and_then(|platform| program(ways.pointer(&format!("/binary/{platform}"))?))
        .or_else(|| package(ways, "npx"))
        .or_else(|| package(ways, "uvx"))?;
    let text = |key: &str| agent.get(key).and_then(Value::as_str).unwrap_or("");
    Some(Listed {
        id: id.to_owned(),
        name: text("name").to_owned(),
        version: text("version").to_owned(),
        how,
        arguments: arguments(given),
        environment: environment(given),
    })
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

fn program(given: &Value) -> Option<(How, &Value)> {
    let text = |key: &str| given.get(key).and_then(Value::as_str).map(str::to_owned);
    let how = How::Program {
        archive: text("archive")?,
        sum: text("sha256")?,
        command: text("cmd")?,
    };
    Some((how, given))
}

fn package<'a>(ways: &'a Value, runner: &'static str) -> Option<(How, &'a Value)> {
    let given = ways.get(runner)?;
    let package = given.get("package")?.as_str()?.to_owned();
    Some((How::Package { runner, package }, given))
}

fn arguments(given: &Value) -> Vec<String> {
    let listed = given.get("args").and_then(Value::as_array);
    listed
        .into_iter()
        .flatten()
        .filter_map(|argument| argument.as_str().map(str::to_owned))
        .collect()
}

fn environment(given: &Value) -> Vec<(String, String)> {
    let named = given.get("env").and_then(Value::as_object);
    named
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn registry() -> Value {
        json!({ "version": "1.0.0", "agents": [
            { "id": "claude-acp", "name": "Claude Agent", "version": "0.116.0",
              "distribution": {
                "binary": { "darwin-aarch64": {
                    "archive": "https://example.com/claude.zip",
                    "cmd": "./claude-agent-acp",
                    "sha256": "bfd7",
                } },
                "npx": { "package": "@agentclientprotocol/claude-agent-acp@0.116.0" },
              } },
            { "id": "grok-build", "name": "Grok Build", "version": "1.0.110",
              "distribution": { "npx": {
                "package": "@xai-official/grok@1.0.110",
                "args": ["agent", "stdio"],
                "env": { "GROK_QUIET": "1" },
              } } },
            { "id": "odd", "name": "Odd", "version": "1", "distribution": {} },
        ] })
    }

    #[test]
    fn an_agent_is_started_by_its_own_program_where_it_has_one_else_by_its_package() {
        let registry = registry();
        let claude = listed(&registry, "claude-acp", Some("darwin-aarch64")).expect("claude");
        assert_eq!(claude.name, "Claude Agent");
        assert_eq!(claude.version, "0.116.0");
        assert_eq!(
            claude.how,
            How::Program {
                archive: "https://example.com/claude.zip".to_owned(),
                sum: "bfd7".to_owned(),
                command: "./claude-agent-acp".to_owned(),
            }
        );
        // No program for this kind of computer: its package.
        let claude = listed(&registry, "claude-acp", Some("linux-x86_64")).expect("claude");
        assert_eq!(
            claude.how,
            How::Package {
                runner: "npx",
                package: "@agentclientprotocol/claude-agent-acp@0.116.0".to_owned(),
            }
        );
        let grok = listed(&registry, "grok-build", None).expect("grok");
        assert_eq!(grok.arguments, ["agent", "stdio"]);
        assert_eq!(
            grok.environment,
            [("GROK_QUIET".to_owned(), "1".to_owned())]
        );
    }

    #[test]
    fn the_registry_says_which_version_of_each_agent_a_session_runs() {
        assert_eq!(
            versions(&registry()),
            [
                ("claude-acp".to_owned(), "0.116.0".to_owned()),
                ("grok-build".to_owned(), "1.0.110".to_owned()),
                ("odd".to_owned(), "1".to_owned()),
            ]
        );
        assert!(versions(&json!({ "agents": [{ "id": "no-version" }] })).is_empty());
    }

    #[test]
    fn an_agent_the_registry_can_t_start_here_is_not_listed() {
        let registry = registry();
        assert_eq!(listed(&registry, "odd", Some("darwin-aarch64")), None);
        assert_eq!(listed(&registry, "nobody", Some("darwin-aarch64")), None);
        assert_eq!(listed(&json!({}), "claude-acp", None), None);
    }
}
