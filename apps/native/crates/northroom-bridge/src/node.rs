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
        _ => return None,
    })
}

/// It as a program to fetch, for `platform` as the registry names it.
pub(crate) fn listed(platform: Option<&str>) -> Option<Listed> {
    let (build, sum) = build(platform)?;
    let folder = format!("node-v{VERSION}-{build}");
    Some(Listed {
        id: ID.to_owned(),
        name: "Node.js".to_owned(),
        version: VERSION.to_owned(),
        how: How::Program {
            archive: format!("https://nodejs.org/dist/v{VERSION}/{folder}.tar.gz"),
            sum: sum.to_owned(),
            command: format!("{folder}/bin/{RUNNER}"),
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
            assert!(archive.ends_with(&format!("/{folder}.tar.gz")), "{archive}");
            assert!(command.ends_with("/bin/npx"), "{command}");
        }
        assert_eq!(listed(Some("windows-x86_64")), None);
        assert_eq!(listed(None), None);
    }

    #[test]
    fn a_package_finds_node_beside_the_runner_before_any_other() {
        let runner = Path::new("/kept/node/bin/npx");
        let path = |path: &str| search_path(runner, Some(path.into())).expect("a path");
        assert_eq!(path("/usr/bin:/bin"), "/kept/node/bin:/usr/bin:/bin");
        assert_eq!(path(""), "/kept/node/bin");
        assert_eq!(search_path(runner, None).expect("a path"), "/kept/node/bin");
    }
}
