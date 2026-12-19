//! The Rust packages a program is built from, as `cargo metadata` reports them: the program's
//! package and every package it depends on to run, for one target. Packages that only build it
//! (build dependencies) or test it (dev dependencies) are left out; macros that write code into
//! it are kept.

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Resolve,
    workspace_members: Vec<String>,
}

/// A package as its manifest describes it.
#[derive(Clone, Debug, Deserialize)]
pub struct Package {
    id: String,
    pub name: String,
    pub version: String,
    pub license: Option<String>,
    pub license_file: Option<PathBuf>,
    pub manifest_path: PathBuf,
    /// Where it comes from: a registry or a git repository; `None` for a folder.
    pub source: Option<String>,
    pub repository: Option<String>,
    pub homepage: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
}

impl Package {
    /// The folder its manifest is in.
    pub fn folder(&self) -> &Path {
        self.manifest_path.parent().unwrap_or(Path::new("."))
    }

    /// One of Northroom's own crates: a folder that names no licence, as each of ours is under
    /// the repository's `LICENSE` (`deny.toml`, `[licenses.private]`). A folder that names one,
    /// such as GPUI's patched `gpui_wgpu`, is someone else's.
    pub fn is_ours(&self) -> bool {
        self.source.is_none() && self.license.is_none() && self.license_file.is_none()
    }

    /// Where a reader finds it: its repository, else its home page, else the git repository it
    /// was fetched from, else crates.io.
    pub fn address(&self) -> String {
        let fetched_from = self.source.as_deref().and_then(|source| {
            let address = source.strip_prefix("git+")?;
            Some(
                address
                    .split(['?', '#'])
                    .next()
                    .unwrap_or(address)
                    .to_owned(),
            )
        });
        self.repository
            .clone()
            .or_else(|| self.homepage.clone())
            .or(fetched_from)
            .unwrap_or_else(|| format!("https://crates.io/crates/{}", self.name))
    }
}

#[derive(Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    pkg: String,
    dep_kinds: Vec<Kind>,
}

#[derive(Deserialize)]
struct Kind {
    /// `None` for a normal dependency, `"dev"` or `"build"` otherwise.
    kind: Option<String>,
}

impl Dependency {
    fn runs_in_program(&self) -> bool {
        self.dep_kinds.iter().any(|kind| kind.kind.is_none())
    }
}

/// Runs `cargo metadata` for the workspace in `folder`, built for `target` with `features`.
pub fn read_metadata(
    folder: &Path,
    target: &str,
    features: &[&str],
) -> Result<serde_json::Value, String> {
    let mut command = Command::new("cargo");
    command
        .current_dir(folder)
        .args(["metadata", "--format-version", "1", "--locked"])
        .args(["--filter-platform", target]);
    if !features.is_empty() {
        command.args(["--features", &features.join(",")]);
    }
    let output = command
        .output()
        .map_err(|error| format!("cargo metadata in {}: {error}", folder.display()))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata in {} failed: {}",
            folder.display(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("cargo metadata in {}: {error}", folder.display()))
}

/// The packages `package` (a member of the workspace `metadata` describes) is built from: it
/// and everything it depends on to run, in no particular order.
pub fn packages_of(metadata: serde_json::Value, package: &str) -> Result<Vec<Package>, String> {
    let metadata: Metadata =
        serde_json::from_value(metadata).map_err(|error| format!("cargo metadata: {error}"))?;
    let root = metadata
        .packages
        .iter()
        .find(|found| found.name == package && metadata.workspace_members.contains(&found.id))
        .ok_or_else(|| format!("no package {package} in the workspace"))?
        .id
        .clone();
    let edges: BTreeMap<&str, Vec<&str>> = metadata
        .resolve
        .nodes
        .iter()
        .map(|node| {
            let runs = node
                .deps
                .iter()
                .filter(|dependency| dependency.runs_in_program());
            (
                node.id.as_str(),
                runs.map(|dependency| dependency.pkg.as_str()).collect(),
            )
        })
        .collect();
    let reached = reached_from(&root, &edges);
    Ok(metadata
        .packages
        .into_iter()
        .filter(|found| reached.contains(found.id.as_str()))
        .collect())
}

/// Every node `edges` reaches from `root`, `root` included.
fn reached_from<'a>(root: &'a str, edges: &BTreeMap<&'a str, Vec<&'a str>>) -> BTreeSet<&'a str> {
    let mut reached = BTreeSet::new();
    let mut waiting = vec![root];
    while let Some(id) = waiting.pop() {
        if reached.insert(id) {
            waiting.extend(edges.get(id).into_iter().flatten().copied());
        }
    }
    reached
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn package(id: &str) -> serde_json::Value {
        json!({
            "id": id,
            "name": id,
            "version": "1.0.0",
            "license": "MIT",
            "license_file": null,
            "manifest_path": format!("/registry/{id}/Cargo.toml"),
            "source": "registry+https://github.com/rust-lang/crates.io-index",
            "repository": null,
            "homepage": null,
            "authors": [],
        })
    }

    fn kind(kind: Option<&str>) -> serde_json::Value {
        json!({ "kind": kind, "target": null })
    }

    #[test]
    fn only_what_runs_in_the_program_is_taken() {
        let packages = ["app", "serde", "cc", "tempfile", "itoa", "tool"].map(package);
        let metadata = json!({
            "packages": packages,
            "workspace_members": ["app", "tool"],
            "resolve": { "nodes": [
                { "id": "app", "deps": [
                    { "pkg": "serde", "dep_kinds": [kind(None)] },
                    { "pkg": "cc", "dep_kinds": [kind(Some("build"))] },
                    { "pkg": "tempfile", "dep_kinds": [kind(Some("dev"))] },
                ]},
                { "id": "serde", "deps": [{ "pkg": "itoa", "dep_kinds": [kind(None)] }] },
                { "id": "cc", "deps": [] },
                { "id": "tempfile", "deps": [] },
                { "id": "itoa", "deps": [] },
                { "id": "tool", "deps": [{ "pkg": "cc", "dep_kinds": [kind(None)] }] },
            ]},
        });
        let mut names: Vec<String> = packages_of(metadata, "app")
            .unwrap()
            .into_iter()
            .map(|found| found.name)
            .collect();
        names.sort();
        assert_eq!(names, ["app", "itoa", "serde"]);
    }

    #[test]
    fn a_package_from_git_is_found_at_its_repository() {
        let mut fetched: Package = serde_json::from_value(package("gpui")).unwrap();
        assert_eq!(fetched.address(), "https://crates.io/crates/gpui");
        fetched.source = Some(
            "git+https://github.com/zed-industries/zed?rev=125ca86#125ca8672e928b19".to_owned(),
        );
        assert_eq!(fetched.address(), "https://github.com/zed-industries/zed");
    }

    #[test]
    fn a_folder_that_names_no_licence_is_ours() {
        let mut ours: Package = serde_json::from_value(package("kit")).unwrap();
        ours.source = None;
        assert!(!ours.is_ours());
        ours.license = None;
        assert!(ours.is_ours());
    }
}
