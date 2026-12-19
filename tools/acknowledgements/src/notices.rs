//! One release's acknowledgements: every package and work it ships, grouped under the licence
//! texts they are used under, each text once.

use crate::expression::{choose, parse_expression, Licence};
use crate::metadata::Package;
use crate::shipped::{Platform, Work};
use crate::texts::{self, Found};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

/// The Apache License's identifier, the one licence whose standard terms are printed once for
/// every package that ships them (`texts::beside_apache_terms`).
const APACHE: &str = "Apache-2.0";
/// What a package wrote beside the Apache License's standard terms is called.
const BESIDE_APACHE: &str = "Apache License 2.0: what the package adds to it";
/// Northroom's own licence and source.
const NORTHROOM: &str = "https://github.com/main-eng/northroom";
const RULE: &str =
    "================================================================================";
const THIN_RULE: &str =
    "--------------------------------------------------------------------------------";

/// A package or work named under a licence text.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct User {
    name: String,
    version: String,
    address: String,
    /// Why it is here when that is not plain: the file of its that holds the text, or that it
    /// ships no licence file and who its authors are.
    note: String,
}

impl User {
    fn of(package: &Package, note: String) -> Self {
        Self {
            name: package.name.clone(),
            version: package.version.clone(),
            address: package.address(),
            note,
        }
    }

    fn named(&self) -> String {
        if self.version.is_empty() {
            self.name.clone()
        } else {
            format!("{} {}", self.name, self.version)
        }
    }
}

#[derive(Debug)]
struct Group {
    title: String,
    users: BTreeSet<User>,
}

/// Licence texts with who uses each, and each package or work's licences.
#[derive(Default)]
pub struct Acknowledgements {
    /// By the text itself, so a text is printed once however many use it.
    groups: BTreeMap<String, Group>,
    /// Licence, and how many packages and works are used under it.
    licences: BTreeMap<String, usize>,
    packages: usize,
    works: usize,
    /// Packages that name a licence and ship no text of it, as `name version: licence`.
    pub without_text: Vec<String>,
    /// Licences such a package names that have no standard text in `Standard`'s folder.
    pub missing_texts: BTreeSet<String>,
}

/// The standard texts of licences, for the packages that ship none (`tools/acknowledgements/texts`).
pub struct Standard<'a> {
    pub folder: &'a Path,
    pub apache: String,
}

impl Standard<'_> {
    /// `licence`'s standard text, or `None` when this folder has none.
    fn text(&self, licence: &Licence) -> Option<String> {
        if licence.id == APACHE && licence.exception.is_none() {
            return Some(self.apache.clone());
        }
        texts::read_text(&self.folder.join(format!("{licence}.txt"))).ok()
    }
}

impl Acknowledgements {
    /// Adds `user` under `text`, called by the licences it holds, else by `fallback`.
    fn add(&mut self, text: &str, fallback: &str, user: User) {
        self.add_titled(text, &texts::title_of(text, fallback), user);
    }

    fn add_titled(&mut self, text: &str, title: &str, user: User) {
        let group = self.groups.entry(text.to_owned()).or_insert_with(|| Group {
            title: title.to_owned(),
            users: BTreeSet::new(),
        });
        group.users.insert(user);
    }

    fn count(&mut self, licence: String) {
        *self.licences.entry(licence).or_default() += 1;
    }

    /// Adds `package` under the licences it is used under, with the texts it ships of them,
    /// any notice it ships, and the licences of code it carries from elsewhere.
    pub fn add_package(&mut self, package: &Package, standard: &Standard) -> Result<(), String> {
        let found = texts::find_licence_files(package.folder())
            .map_err(|error| format!("{}: {error}", package.folder().display()))?;
        let found = with_licence_file(package, found)?;
        let chosen = chosen_licences(package, &found)?;
        self.packages += 1;
        for licence in &chosen {
            self.count(licence.to_string());
        }
        if chosen.is_empty() {
            self.count("named in its files".to_owned());
        }
        let kept: Vec<&Found> = found.iter().filter(|file| keeps(file, &chosen)).collect();
        for file in &kept {
            self.add_file(package, file, &chosen, standard);
        }
        for licence in chosen.iter().filter(|licence| {
            !kept
                .iter()
                .any(|file| texts::holds(&file.text, &licence.id))
        }) {
            self.add_standard(package, licence, standard);
        }
        Ok(())
    }

    fn add_file(
        &mut self,
        package: &Package,
        file: &Found,
        chosen: &[Licence],
        standard: &Standard,
    ) {
        let note = if file.at_root && texts::holds_any(&file.text) {
            String::new()
        } else {
            format!("its {}", file.path)
        };
        let plain_apache = chosen
            .iter()
            .any(|licence| licence.id == APACHE && licence.exception.is_none());
        let beside = texts::beside_apache_terms(&file.text, &standard.apache)
            .filter(|_| plain_apache && texts::holds(&file.text, APACHE));
        let Some(beside) = beside else {
            self.add(&file.text, &file_title(&file.path), User::of(package, note));
            return;
        };
        self.add(&standard.apache, APACHE, User::of(package, String::new()));
        if !beside.is_empty() {
            let note = format!("with its {}", file.path);
            self.add_titled(&beside, BESIDE_APACHE, User::of(package, note));
        }
    }

    fn add_standard(&mut self, package: &Package, licence: &Licence, standard: &Standard) {
        let Some(text) = standard.text(licence) else {
            self.missing_texts.insert(licence.to_string());
            return;
        };
        let authors = if package.authors.is_empty() {
            "its authors".to_owned()
        } else {
            package.authors.join(", ")
        };
        let note = format!("ships no license file; copyright {authors}");
        self.add(&text, &licence.id, User::of(package, note));
        self.without_text
            .push(format!("{} {}: {licence}", package.name, package.version));
    }

    /// Adds a work that is not a Rust package, with the text kept for it in the repository.
    pub fn add_work(&mut self, work: &Work, root: &Path) -> Result<(), String> {
        let path = root.join(work.text);
        let text =
            texts::read_text(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        self.works += 1;
        self.count(work.licence.to_owned());
        let user = User {
            name: work.name.to_owned(),
            version: work.version.to_owned(),
            address: work.address.to_owned(),
            note: String::new(),
        };
        self.add(&text, work.licence, user);
        Ok(())
    }

    /// The file the release carries.
    pub fn write(&self, platform: Platform) -> String {
        let mut out = String::new();
        self.write_heading(platform, &mut out);
        let mut groups: Vec<(&String, &Group)> = self.groups.iter().collect();
        groups.sort_by(|(a_text, a), (b_text, b)| {
            (b.users.len(), &a.title, a_text).cmp(&(a.users.len(), &b.title, b_text))
        });
        for (text, group) in groups {
            write_group(text, group, &mut out);
        }
        out.push_str(RULE);
        out.push_str(
            "\n\nThis file is written by tools/acknowledgements in Northroom's repository, from the\npackages each program of this release is built from.\n",
        );
        out
    }

    /// How many packages, works and texts the file holds.
    pub fn summary(&self) -> String {
        format!(
            "{} works: {} Rust packages and {} others, under {} license texts.",
            self.packages + self.works,
            self.packages,
            self.works,
            self.groups.len()
        )
    }

    fn write_heading(&self, platform: Platform, out: &mut String) {
        let _ = write!(
            out,
            "Acknowledgments: {title}\n\n\
             Northroom is free and open source, under the Apache License 2.0:\n{NORTHROOM}\n\n\
             It is built on the work of the people and projects below. Each is named under the\n\
             license it is used under, and the license's text follows the names. Thank you.\n\n\
             {summary}\n\
             A package that ships no license file of its own is named under its license's\n\
             standard text, with the authors its manifest names.\n\n\
             Works by license:\n",
            title = platform.title(),
            summary = self.summary(),
        );
        let mut licences: Vec<(&String, &usize)> = self.licences.iter().collect();
        licences.sort_by(|(a, a_count), (b, b_count)| (b_count, a).cmp(&(a_count, b)));
        let wide = licences
            .iter()
            .map(|(name, _)| name.len())
            .max()
            .unwrap_or(0);
        for (licence, count) in licences {
            let _ = writeln!(out, "  {licence:<wide$}  {count}");
        }
        out.push('\n');
    }
}

/// The licence files `package` names in its manifest beside those found by name.
fn with_licence_file(package: &Package, mut found: Vec<Found>) -> Result<Vec<Found>, String> {
    let Some(named) = &package.license_file else {
        return Ok(found);
    };
    let path = package.folder().join(named);
    let shown = named.to_string_lossy().replace('\\', "/");
    if found.iter().any(|file| file.path == shown) {
        return Ok(found);
    }
    let text = texts::read_text(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    found.push(Found {
        path: shown,
        at_root: true,
        text,
    });
    Ok(found)
}

/// The licences `package` is used under, from its manifest's expression and the texts it ships.
fn chosen_licences(package: &Package, found: &[Found]) -> Result<Vec<Licence>, String> {
    let Some(stated) = &package.license else {
        return Ok(Vec::new());
    };
    let expression = parse_expression(stated).map_err(|error| {
        format!(
            "{} {}'s licence {stated:?}: {error}",
            package.name, package.version
        )
    })?;
    let licence_files: Vec<&Found> = found
        .iter()
        .filter(|file| file.at_root && !is_notice(&file.path))
        .collect();
    let ships_text = |licence: &Licence| {
        licence_files
            .iter()
            .any(|file| texts::holds(&file.text, &licence.id))
    };
    Ok(choose(&expression, &ships_text))
}

/// A notice or copyright file, which goes with every licence a package is used under.
fn is_notice(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name.starts_with("notice") || name.starts_with("copyright")
}

/// Whether a file found in a package goes in: a notice, the text of a licence it is used under,
/// a text of no licence known here, and every licence of code it carries from elsewhere. A
/// file at its root that holds only licences it is not used under stays out.
fn keeps(file: &Found, chosen: &[Licence]) -> bool {
    !file.at_root
        || chosen.is_empty()
        || is_notice(&file.path)
        || !texts::holds_any(&file.text)
        || chosen
            .iter()
            .any(|licence| texts::holds(&file.text, &licence.id))
}

/// A text's title when it holds no licence known here: its file's name, `NOTICE` and the like.
fn file_title(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.split('.').next().unwrap_or(name).to_owned()
}

fn write_group(text: &str, group: &Group, out: &mut String) {
    let _ = write!(out, "{RULE}\n{}\n\n", group.title);
    let wide = group
        .users
        .iter()
        .map(|user| user.named().chars().count())
        .max()
        .unwrap_or(0);
    for user in &group.users {
        let named = user.named();
        let line = format!("  {named:<wide$}  {}", user.address);
        let _ = if user.note.is_empty() {
            writeln!(out, "{line}")
        } else {
            writeln!(out, "{line} ({})", user.note)
        };
    }
    if group.title.contains("Mozilla Public License") {
        out.push_str("\n  The source of each is at the address beside its name.\n");
    }
    let _ = write!(out, "\n{THIN_RULE}\n{text}\n\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const STANDARD_APACHE: &str = include_str!("../texts/Apache-2.0.txt");
    const MIT: &str = "MIT License\n\nCopyright (c) 2024 Ada\n\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software";

    /// A package in a folder of its own holding `files`.
    struct Fixture {
        folder: PathBuf,
        package: Package,
    }

    impl Fixture {
        fn new(name: &str, license: &str, files: &[(&str, &str)]) -> Self {
            let folder = std::env::temp_dir().join(format!(
                "acknowledgements-notices-{}-{name}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            for (file, text) in files {
                let path = folder.join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            let package = serde_json::from_value(serde_json::json!({
                "id": name, "name": name, "version": "1.0.0", "license": license,
                "license_file": null, "manifest_path": folder.join("Cargo.toml"),
                "source": "registry+https://github.com/rust-lang/crates.io-index",
                "repository": format!("https://example.com/{name}"), "homepage": null,
                "authors": ["Ada <ada@example.com>"],
            }))
            .unwrap();
            Self { folder, package }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn standard(folder: &Path) -> Standard<'_> {
        Standard {
            folder,
            apache: texts::tidy(STANDARD_APACHE),
        }
    }

    fn texts_folder() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("texts")
    }

    #[test]
    fn dual_licensed_packages_share_one_apache_text() {
        let folder = texts_folder();
        let one = Fixture::new(
            "one",
            "MIT OR Apache-2.0",
            &[("LICENSE-APACHE", STANDARD_APACHE), ("LICENSE-MIT", MIT)],
        );
        let two = Fixture::new(
            "two",
            "Apache-2.0/MIT",
            &[("LICENSE-APACHE", STANDARD_APACHE)],
        );
        let mut acknowledgements = Acknowledgements::default();
        acknowledgements
            .add_package(&one.package, &standard(&folder))
            .unwrap();
        acknowledgements
            .add_package(&two.package, &standard(&folder))
            .unwrap();
        assert_eq!(acknowledgements.groups.len(), 1);
        let group = acknowledgements.groups.values().next().unwrap();
        assert_eq!(group.title, "Apache License 2.0");
        assert_eq!(group.users.len(), 2);
    }

    #[test]
    fn an_mit_package_keeps_its_own_copyright() {
        let folder = texts_folder();
        let fixture = Fixture::new("mit", "MIT", &[("LICENSE", MIT), ("NOTICE", "Made by Ada")]);
        let mut acknowledgements = Acknowledgements::default();
        acknowledgements
            .add_package(&fixture.package, &standard(&folder))
            .unwrap();
        let titles: Vec<&str> = acknowledgements
            .groups
            .values()
            .map(|group| group.title.as_str())
            .collect();
        assert_eq!(titles, ["MIT License", "NOTICE"]);
        assert!(acknowledgements.groups.contains_key(MIT));
    }

    #[test]
    fn code_carried_from_elsewhere_brings_its_licence() {
        let folder = texts_folder();
        let fixture = Fixture::new(
            "sys",
            "MIT",
            &[
                ("LICENSE", MIT),
                ("vendor/zlib/LICENSE", "zlib's own words"),
            ],
        );
        let mut acknowledgements = Acknowledgements::default();
        acknowledgements
            .add_package(&fixture.package, &standard(&folder))
            .unwrap();
        let group = &acknowledgements.groups["zlib's own words"];
        assert_eq!(
            group.users.iter().next().unwrap().note,
            "its vendor/zlib/LICENSE"
        );
    }

    #[test]
    fn a_package_with_no_licence_file_gets_the_standard_text_and_is_listed() {
        let folder = texts_folder();
        let fixture = Fixture::new("bare", "MIT OR Apache-2.0", &[]);
        let mut acknowledgements = Acknowledgements::default();
        acknowledgements
            .add_package(&fixture.package, &standard(&folder))
            .unwrap();
        assert_eq!(acknowledgements.without_text, ["bare 1.0.0: Apache-2.0"]);
        let group = acknowledgements.groups.values().next().unwrap();
        assert_eq!(
            group.users.iter().next().unwrap().note,
            "ships no license file; copyright Ada <ada@example.com>"
        );
    }

    #[test]
    fn a_licence_with_no_standard_text_here_is_named() {
        let folder = texts_folder();
        let fixture = Fixture::new("odd", "LicenseRef-Nowhere", &[]);
        let mut acknowledgements = Acknowledgements::default();
        acknowledgements
            .add_package(&fixture.package, &standard(&folder))
            .unwrap();
        assert!(acknowledgements
            .missing_texts
            .contains("LicenseRef-Nowhere"));
    }

    #[test]
    fn the_file_lists_every_user_under_its_text() {
        let folder = texts_folder();
        let fixture = Fixture::new("listed", "MIT", &[("LICENSE", MIT)]);
        let mut acknowledgements = Acknowledgements::default();
        acknowledgements
            .add_package(&fixture.package, &standard(&folder))
            .unwrap();
        let written = acknowledgements.write(Platform::Mac);
        assert!(written.starts_with("Acknowledgments: Northroom for macOS\n"));
        assert!(written.contains("1 works: 1 Rust packages and 0 others, under 1 license texts."));
        assert!(written.contains("MIT License\n\n  listed 1.0.0  https://example.com/listed\n"));
        assert!(written.contains(MIT));
    }
}
