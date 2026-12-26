//! Node of the app's own, for an agent the registry gives as a Node package on a computer with
//! no Node: the person picks an agent and it starts, with nothing for them to install first
//! (ADR-0021). One the person has is used in its place, as it was before there was this.
//!
//! It is kept as an agent's own program is (`start::fetch_program`): downloaded once from
//! nodejs.org, checked against the sum here, unpacked whole, and taken out by a tidy once this
//! names another version (`tidy`). The sums are those nodejs.org publishes beside the version
//! (`SHASUMS256.txt`), so what is run is what was looked at when the version was written here.

use crate::registry::{How, Listed};
use crate::start;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The runner of an agent's Node package.
pub(crate) const RUNNER: &str = "npx";
/// What it is kept under, beside the agents' programs. No agent of the registry's has the id.
pub(crate) const ID: &str = "node";
/// The newest version with long support as of 2026-12-24.
pub(crate) const VERSION: &str = "26.15.1";

/// How nodejs.org names this kind of computer, and the sum of the version for it. `None` for one
/// this has no Node for.
fn build(platform: Option<&str>) -> Option<(&'static str, &'static str)> {
    Some(match platform? {
        "darwin-aarch64" => (
            "darwin-arm64",
            "61736b6519adcc3142aba5a7cffe0763cd750f96b58a27ea4c95f109d9fe6515",
        ),
        "darwin-x86_64" => (
            "darwin-x64",
            "e03baed9ebdf74d98987bff133984d3546458ace517fe6669c6e995ff0c61a32",
        ),
        "linux-aarch64" => (
            "linux-arm64",
            "445cbe20f8dd106dabd470c81bcb0f7758684dac81dc2b68dffcb8af6de927b5",
        ),
        "linux-x86_64" => (
            "linux-x64",
            "1866b4e5a0116e006cdffd40c32980429760613406df18fa5e8900efd0a662cd",
        ),
        "windows-aarch64" => (
            "win-arm64",
            "41319cc1ed09ff2ec785fcc23343867d03e9479c5ebed3546a7fa50fb220729a",
        ),
        "windows-x86_64" => (
            "win-x64",
            "d2547f11d5f9b9d227c73ae32ce7c47ea9acfdf1fe77421268909c5e0c37de1e",
        ),
        _ => return None,
    })
}

/// It as a program to fetch, for `platform` as the registry names it.
pub(crate) fn listed(platform: Option<&str>) -> Option<Listed> {
    let (build, sum) = build(platform)?;
    let folder = format!("node-v{VERSION}-{build}");
    // Windows' is packed another way, with its programs beside each other.
    let (packed, runner) = if build.starts_with("win-") {
        ("zip", format!("{RUNNER}.cmd"))
    } else {
        ("tar.gz", format!("bin/{RUNNER}"))
    };
    Some(Listed {
        id: ID.to_owned(),
        name: "Node.js".to_owned(),
        version: VERSION.to_owned(),
        how: How::Program {
            archive: format!("https://nodejs.org/dist/v{VERSION}/{folder}.{packed}"),
            sum: sum.to_owned(),
            command: format!("{folder}/{runner}"),
        },
        arguments: Vec::new(),
        environment: Vec::new(),
    })
}

/// Its runner in `keeps_in`, once it is there.
pub(crate) fn runner(keeps_in: &Path) -> Option<PathBuf> {
    let listed = listed(crate::registry::platform())?;
    let program = start::place(&listed, keeps_in).ok()?.program;
    program.is_file().then_some(program)
}

/// What npm's runner is under its folder on Windows, where `npx.cmd` starts it.
const RUNNER_SCRIPT: &str = "node_modules/npm/bin/npx-cli.js";

/// The command that runs `program`. On Windows npm's runner is a script for a shell, which reads
/// some letters of what it is given as its own: Node is given what that script gives it, where it
/// is beside it.
pub(crate) fn running(program: PathBuf) -> Command {
    let is_script = program.extension().is_some_and(|ending| ending == "cmd");
    let is_runner = program.file_stem().is_some_and(|name| name == RUNNER);
    if let Some(folder) = program.parent().filter(|_| is_script && is_runner) {
        let (node, script) = (folder.join("node.exe"), folder.join(RUNNER_SCRIPT));
        if node.is_file() && script.is_file() {
            let mut command = Command::new(node);
            command.arg(script);
            return command;
        }
    }
    Command::new(program)
}

/// The search path a package run by the runner at `runner` has: the runner's folder before
/// `path`, since the runner and the package both ask the system for `node` by name.
pub(crate) fn search_path(runner: &Path, path: Option<OsString>) -> Option<OsString> {
    let folder = runner.parent()?.to_owned();
    let path = path.unwrap_or_default();
    let folders = std::env::split_paths(&path).filter(|folder| !folder.as_os_str().is_empty());
    std::env::join_paths(std::iter::once(folder).chain(folders)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_fetched_for_each_kind_of_computer_the_bridge_runs_on() {
        for platform in [
            "darwin-aarch64",
            "darwin-x86_64",
            "linux-aarch64",
            "linux-x86_64",
            "windows-aarch64",
            "windows-x86_64",
        ] {
            let listed = listed(Some(platform)).expect(platform);
            let How::Program {
                archive,
                sum,
                command,
            } = listed.how
            else {
                panic!("{platform} has no program");
            };
            assert!(
                archive.starts_with("https://nodejs.org/dist/v26."),
                "{archive}"
            );
            assert_eq!(sum.len(), 64, "{platform}");
            // Its folder in the archive is the archive's own name.
            let folder = command.split('/').next().expect("a folder");
            let (packed, runner) = match platform.starts_with("windows") {
                true => ("zip", "/npx.cmd"),
                false => ("tar.gz", "/bin/npx"),
            };
            assert!(
                archive.ends_with(&format!("/{folder}.{packed}")),
                "{archive}"
            );
            assert_eq!(command.strip_prefix(folder), Some(runner));
        }
        assert_eq!(listed(None), None);
    }

    #[test]
    fn a_package_finds_node_beside_the_runner_before_any_other() {
        let runner = Path::new("/kept/node/bin/npx");
        let joined = |folders: &[&str]| std::env::join_paths(folders).expect("a path");
        let path = |path| search_path(runner, Some(path)).expect("a path");
        assert_eq!(
            path(joined(&["/usr/bin", "/bin"])),
            joined(&["/kept/node/bin", "/usr/bin", "/bin"])
        );
        assert_eq!(path(OsString::new()), "/kept/node/bin");
        assert_eq!(search_path(runner, None).expect("a path"), "/kept/node/bin");
    }

    #[test]
    fn windows_runner_is_run_by_the_node_beside_it() {
        let folder = tempfile::tempdir().expect("folder");
        let runner = folder.path().join("npx.cmd");
        let runs = || {
            let command = running(runner.clone());
            let arguments: Vec<_> = command.get_args().map(PathBuf::from).collect();
            (PathBuf::from(command.get_program()), arguments)
        };
        // One a version manager made, with no Node beside it, is run as it is.
        assert_eq!(runs(), (runner.clone(), Vec::new()));
        let script = folder.path().join(RUNNER_SCRIPT);
        std::fs::create_dir_all(script.parent().expect("its folder")).expect("npm");
        std::fs::write(&script, "").expect("the runner");
        let node = folder.path().join("node.exe");
        std::fs::write(&node, "").expect("node");
        assert_eq!(runs(), (node, vec![script]));
        let other = folder.path().join("agent.cmd");
        assert_eq!(running(other.clone()).get_program(), other.as_os_str());
    }
}
