//! Writes the acknowledgements each Northroom release carries as `Acknowledgements.txt`
//! (ADR-0011): for every package and other work its programs are built from, the licence it is
//! used under and that licence's text, each text once.
//!
//! ```sh
//! cd apps/native   # its rust-toolchain.toml
//! scripts/with-build-lock.sh cargo run --release --locked \
//!     --manifest-path ../../tools/acknowledgements/Cargo.toml            # write every file
//! scripts/with-build-lock.sh cargo run --release --locked \
//!     --manifest-path ../../tools/acknowledgements/Cargo.toml -- --check # fail if one is stale
//! ```
//!
//! What ships is in `src/shipped.rs`: each system's programs, built for its target from their
//! Cargo workspaces (`cargo metadata`, which builds nothing), and the works that are not Rust
//! packages. The iPhone's needs iroh's Swift package checked out at the revision
//! `apps/ios/Package.resolved` pins (`swift package resolve` in `apps/ios`).

mod expression;
mod metadata;
mod notices;
mod shipped;
mod texts;

use notices::{Acknowledgements, Standard};
use serde::Deserialize;
use shipped::{Platform, Program, Workspace, SHIPPED_FOLDERS, WORKS};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// How the tool is run.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Write,
    Check,
}

/// The repository's root.
fn root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.canonicalize().unwrap_or(root)
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let mode = match arguments.as_slice() {
        [] => Mode::Write,
        [flag] if flag == "--check" => Mode::Check,
        _ => {
            eprintln!("usage: acknowledgements [--check]");
            return ExitCode::from(2);
        }
    };
    match run(mode) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("acknowledgements: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Writes or checks every system's file; false when a checked one is stale.
fn run(mode: Mode) -> Result<bool, String> {
    let root = root();
    check_covered(&root)?;
    let texts = root.join("tools/acknowledgements/texts");
    let apache = texts::read_text(&texts.join("Apache-2.0.txt"))
        .map_err(|error| format!("the Apache License's standard text: {error}"))?;
    let standard = Standard {
        folder: &texts,
        apache,
    };
    let mut current = true;
    for platform in Platform::ALL {
        let acknowledgements = acknowledgements_of(platform, &root, &standard)?;
        report(platform, &acknowledgements);
        if !acknowledgements.missing_texts.is_empty() {
            return Err(format!(
                "packages name these licences and ship no text of them, and tools/acknowledgements/texts has no standard text for them; add each from https://spdx.org/licenses: {}",
                acknowledgements.missing_texts.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        let written = acknowledgements.write(platform);
        let path = root.join(platform.file());
        match mode {
            Mode::Write => std::fs::write(&path, written)
                .map_err(|error| format!("{}: {error}", path.display()))?,
            Mode::Check => current &= is_current(platform, &path, &written),
        }
    }
    Ok(current)
}

fn acknowledgements_of(
    platform: Platform,
    root: &Path,
    standard: &Standard,
) -> Result<Acknowledgements, String> {
    let mut packages = BTreeMap::new();
    for program in platform.programs() {
        for package in packages_of(program, platform, root)? {
            let key = (
                package.name.clone(),
                package.version.clone(),
                package.source.clone(),
            );
            packages.entry(key).or_insert(package);
        }
    }
    let mut acknowledgements = Acknowledgements::default();
    for package in packages.values().filter(|package| !package.is_ours()) {
        acknowledgements.add_package(package, standard)?;
    }
    for work in WORKS.iter().filter(|work| work.on.contains(&platform)) {
        acknowledgements.add_work(work, root)?;
    }
    Ok(acknowledgements)
}

fn packages_of(
    program: &Program,
    platform: Platform,
    root: &Path,
) -> Result<Vec<metadata::Package>, String> {
    let folder = match program.workspace {
        Workspace::Here(folder) => root.join(folder),
        Workspace::SwiftPackage(identity) => swift_package(root, identity)?,
    };
    let read = metadata::read_metadata(&folder, platform.target(), program.features)?;
    metadata::packages_of(read, program.package)
}

#[derive(Deserialize)]
struct Resolved {
    pins: Vec<Pin>,
}

#[derive(Deserialize)]
struct Pin {
    identity: String,
    location: String,
    state: PinState,
}

#[derive(Deserialize)]
struct PinState {
    revision: String,
}

/// The checkout of the Swift package `identity` at the revision the iPhone app pins.
fn swift_package(root: &Path, identity: &str) -> Result<PathBuf, String> {
    let resolved_path = root.join("apps/ios/Package.resolved");
    let resolved: Resolved = std::fs::read(&resolved_path)
        .map_err(|error| error.to_string())
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))
        .map_err(|error| format!("{}: {error}", resolved_path.display()))?;
    let pin = resolved
        .pins
        .iter()
        .find(|pin| pin.identity == identity)
        .ok_or_else(|| format!("{} pins no {identity}", resolved_path.display()))?;
    let folder = root.join("apps/ios/.build/checkouts").join(identity);
    let head = Command::new("git")
        .arg("-C")
        .arg(&folder)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    if head.as_deref() == Some(pin.state.revision.as_str()) {
        return Ok(folder);
    }
    Err(format!(
        "{} is not {identity} at {}: run `swift package resolve` in apps/ios, or `git clone {} {}` and check out that revision",
        folder.display(),
        pin.state.revision,
        pin.location,
        folder.display()
    ))
}

/// Every file in `SHIPPED_FOLDERS` must be a work's or a work's licence, so a script, font or
/// model added there cannot ship without its acknowledgement.
fn check_covered(root: &Path) -> Result<(), String> {
    let mut uncovered = Vec::new();
    for folder in SHIPPED_FOLDERS {
        for file in files_under(&root.join(folder)).map_err(|error| format!("{folder}: {error}"))? {
            let relative = file.strip_prefix(root).unwrap_or(&file);
            let relative = relative.to_string_lossy().replace('\\', "/");
            if !is_covered(&relative) {
                uncovered.push(relative);
            }
        }
    }
    if uncovered.is_empty() {
        return Ok(());
    }
    Err(format!(
        "these ship with no acknowledgement; add each to WORKS in tools/acknowledgements/src/shipped.rs: {}",
        uncovered.join(", ")
    ))
}

fn is_covered(relative: &str) -> bool {
    WORKS.iter().any(|work| {
        work.text == relative
            || work
                .covers
                .iter()
                .any(|covered| relative == *covered || relative.starts_with(&format!("{covered}/")))
    })
}

fn files_under(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder)? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.file_name().is_some_and(|name| name != ".DS_Store") {
                files.push(path);
            }
        }
    }
    Ok(files)
}

/// Says what a system's file holds, and which packages ship no licence file.
fn report(platform: Platform, acknowledgements: &Acknowledgements) {
    eprintln!(
        "{}: {}",
        platform.file(),
        acknowledgements.summary().replace('\n', " ")
    );
    for package in &acknowledgements.without_text {
        eprintln!("  ships no licence file: {package}");
    }
}

/// Whether the file at `path` is `written`; says what differs when it is not.
fn is_current(platform: Platform, path: &Path, written: &str) -> bool {
    let kept = std::fs::read_to_string(path).unwrap_or_default();
    if kept == written {
        return true;
    }
    eprintln!(
        "{} is stale: the packages and works {} ships have changed. From apps/native, run\n  scripts/with-build-lock.sh cargo run --release --locked --manifest-path ../../tools/acknowledgements/Cargo.toml\nand commit what it writes.",
        platform.file(),
        platform.title()
    );
    let kept_lines: std::collections::BTreeSet<&str> = kept.lines().collect();
    let written_lines: std::collections::BTreeSet<&str> = written.lines().collect();
    for line in written_lines.difference(&kept_lines).take(20) {
        eprintln!("  + {line}");
    }
    for line in kept_lines.difference(&written_lines).take(20) {
        eprintln!("  - {line}");
    }
    false
}
