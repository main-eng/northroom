//! What whoever runs this computer allows its links (ADR-0037): a file that only an
//! administrator can put in place, so the person the rules are for can't change them.
//!
//! Every way a link begins takes a `Permit`, and only `permit` gives one, after reading the file
//! anew. Code that forgets to ask does not compile, and nothing is remembered that could be old.

use crate::Error;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The file, in each of `folders`.
pub const FILE: &str = "rules.json";
/// Whether this computer may link with any other device, in either direction.
const OTHER_DEVICES: &str = "other_devices";
/// Names a folder whose rules hold as well as the system's, for a check. It can only forbid more:
/// the person can set it too.
const CHECKS: &str = "NR_RULES";

/// Leave to begin one link with another device. Ask for another for the next one.
#[derive(Debug)]
#[must_use]
pub struct Permit(());

/// Why no link may begin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Closed {
    /// The rules say so.
    ByRule,
    /// A file is there and can't be read or understood, so what it forbids is not known.
    Broken(String),
}

impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ByRule => f.write_str("the rules of this computer turn links off"),
            Self::Broken(why) => write!(f, "the rules of this computer can't be read: {why}"),
        }
    }
}

impl From<Closed> for Error {
    fn from(closed: Closed) -> Self {
        Self(closed.to_string())
    }
}

/// Leave to begin a link, by what the rules say now.
pub fn permit() -> Result<Permit, Closed> {
    permit_by(&folders().map_err(Closed::Broken)?)
}

fn permit_by(folders: &[PathBuf]) -> Result<Permit, Closed> {
    for folder in folders {
        let rules = Rules::read(&folder.join(FILE)).map_err(Closed::Broken)?;
        if rules.is_some_and(|rules| !rules.other_devices) {
            return Err(Closed::ByRule);
        }
    }
    Ok(Permit(()))
}

/// What the rules say that this version does not know, which it passes over: a later one's.
pub fn unknown() -> Vec<String> {
    let files = folders().unwrap_or_default().into_iter();
    let rules = files.filter_map(|folder| Rules::read(&folder.join(FILE)).ok().flatten());
    rules.flat_map(|rules| rules.unknown).collect()
}

/// The folders the rules are read from, there or not: the system's, and a check's beside it.
pub fn folders() -> Result<Vec<PathBuf>, String> {
    let named = std::env::var_os(CHECKS).filter(|named| !named.is_empty());
    let system = system_folder()?;
    Ok([system].into_iter().chain(named.map(Into::into)).collect())
}

/// The system's folder for them, where only an administrator can make or change anything.
#[cfg(not(windows))]
fn system_folder() -> Result<PathBuf, String> {
    Ok(PathBuf::from(if cfg!(target_os = "macos") {
        "/Library/Application Support/Northroom"
    } else {
        "/etc/northroom"
    }))
}

/// As above, asked of Windows and not read from the environment, which the person can change. Not
/// in `ProgramData`, where anyone may make a folder.
#[cfg(windows)]
fn system_folder() -> Result<PathBuf, String> {
    use std::sync::OnceLock;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    static PROGRAMS: OnceLock<PathBuf> = OnceLock::new();
    if let Some(programs) = PROGRAMS.get() {
        return Ok(programs.join("Northroom"));
    }
    // SAFETY: Windows gives a string of its own, read once and then given back.
    let programs = unsafe {
        let given = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None)
            .map_err(|failed| format!("Windows did not say where they are: {failed}"))?;
        let read = given.to_string();
        CoTaskMemFree(Some(given.as_ptr().cast()));
        read.map_err(|failed| failed.to_string())?
    };
    Ok(PROGRAMS.get_or_init(|| programs.into()).join("Northroom"))
}

/// What one file says.
#[derive(Debug, PartialEq, Eq)]
struct Rules {
    other_devices: bool,
    /// What it says besides.
    unknown: Vec<String>,
}

impl Rules {
    /// What `file` says, or `None` without one. An error says why that is not known.
    fn read(file: &Path) -> Result<Option<Self>, String> {
        let of_file = |why: String| format!("{}: {why}", file.display());
        match std::fs::read(file) {
            Ok(said) => Self::parse(&said).map(Some).map_err(of_file),
            Err(failed) if failed.kind() == std::io::ErrorKind::NotFound && !is_named(file) => {
                Ok(None)
            }
            Err(failed) => Err(of_file(failed.to_string())),
        }
    }

    fn parse(said: &[u8]) -> Result<Self, String> {
        // Windows' own programs begin a file in UTF-8 with a mark.
        let said = said.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(said);
        let said: Map<String, Value> =
            serde_json::from_slice(said).map_err(|failed| failed.to_string())?;
        let other_devices = match said.get(OTHER_DEVICES) {
            None => true,
            Some(Value::Bool(allowed)) => *allowed,
            Some(_) => return Err(format!("{OTHER_DEVICES} is neither true nor false")),
        };
        let unknown = said.keys().filter(|key| *key != OTHER_DEVICES);
        Ok(Self {
            other_devices,
            unknown: unknown.cloned().collect(),
        })
    }
}

/// Whether someone put `file` there though it can't be found: a link that leads nowhere, or a
/// folder that is none.
fn is_named(file: &Path) -> bool {
    let folder = file.parent();
    let leads_nowhere = |folder: &Path| folder.symlink_metadata().is_ok() && !folder.is_dir();
    file.symlink_metadata().is_ok() || folder.is_some_and(leads_nowhere)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the rules in `folder` allow.
    fn of(folder: &Path) -> Result<(), Closed> {
        permit_by(&[folder.to_owned()]).map(|_| ())
    }

    /// What the rules allow when `said` is their file.
    fn said(said: &[u8]) -> Result<(), Closed> {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join(FILE), said).unwrap();
        of(folder.path())
    }

    fn is_broken(closed: Result<(), Closed>) -> bool {
        matches!(closed, Err(Closed::Broken(_)))
    }

    #[test]
    fn links_are_allowed_until_a_rule_forbids_them() {
        let folder = tempfile::tempdir().unwrap();
        let none = folder.path().join("none");
        assert!(of(folder.path()).is_ok(), "no file");
        assert!(of(&none).is_ok(), "no folder");
        assert_eq!(said(br#"{ "other_devices": true }"#), Ok(()));
        assert_eq!(said(b"{}"), Ok(()));
        let off = br#"{ "other_devices": false }"#;
        assert_eq!(said(off), Err(Closed::ByRule));
        let marked = [b"\xEF\xBB\xBF".as_slice(), off].concat();
        assert_eq!(
            said(&marked),
            Err(Closed::ByRule),
            "as PowerShell writes it"
        );
        // The folder comes later, and any of several forbids.
        std::fs::create_dir(&none).unwrap();
        std::fs::write(none.join(FILE), off).unwrap();
        let both = [folder.path().to_owned(), none];
        assert_eq!(permit_by(&both).map(|_| ()), Err(Closed::ByRule));
    }

    #[test]
    fn what_can_not_be_understood_forbids_them_too() {
        for broken in [
            b"".as_slice(),
            b"{",
            b"false",
            b"[]",
            br#"{ "other_devices": "false" }"#,
            br#"{ "other_devices": null }"#,
            br#"{ "other_devices": 0 }"#,
            br#"{ "other_devices": true } more"#,
            b"\xFF\xFE{\0}\0",
        ] {
            assert!(is_broken(said(broken)), "{}", broken.escape_ascii());
        }
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join(FILE)).unwrap();
        let there = of(folder.path());
        assert!(is_broken(there), "a folder in the file's place");
        let file = folder.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert!(is_broken(of(&file)), "a file in the folder's");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_nowhere_and_a_file_nobody_may_read_forbid_them() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let folder = tempfile::tempdir().unwrap();
        symlink("/nowhere/rules.json", folder.path().join(FILE)).unwrap();
        assert!(is_broken(of(folder.path())));
        let gone = folder.path().join("gone");
        symlink("/nowhere", &gone).unwrap();
        assert!(is_broken(of(&gone)));
        let shut = folder.path().join("shut");
        std::fs::create_dir(&shut).unwrap();
        std::fs::write(shut.join(FILE), "{}").unwrap();
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads anything.
        let read = std::fs::read(shut.join(FILE)).is_ok();
        assert!(read || is_broken(of(&shut)));
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn what_a_later_version_reads_is_passed_over_and_named() {
        let rules = Rules::parse(br#"{ "updates": false, "other_devices": false }"#).unwrap();
        assert!(!rules.other_devices);
        assert_eq!(rules.unknown, ["updates"]);
    }

    #[test]
    fn the_systems_folder_is_a_whole_path_and_read_first() {
        let system = system_folder().unwrap();
        assert!(system.is_absolute());
        assert_eq!(folders().unwrap()[0], system);
    }

    /// The person can set what Windows' own variables say.
    #[cfg(windows)]
    #[test]
    fn windows_folder_is_not_the_environments() {
        let system = system_folder().unwrap();
        assert!(system.ends_with(r"Program Files\Northroom"), "{system:?}");
    }
}
