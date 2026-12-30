//! The licence texts in a package's folder: which files hold them, which licence each holds, and
//! the Apache License's terms told apart from what a package wrote around them.

use std::fs;
use std::path::{Path, PathBuf};

/// A file of licence text found in a package's folder.
#[derive(Clone, Debug)]
pub struct Found {
    /// Its path from the package's folder, with `/` between the parts on every system.
    pub path: String,
    /// In the folder itself, not in a folder of code the package carries from elsewhere.
    pub at_root: bool,
    pub text: String,
}

/// Folders whose files never go into a program.
const SKIPPED_FOLDERS: [&str; 10] = [
    ".git", ".github", "benches", "doc", "docs", "examples", "fuzz", "target", "test", "tests",
];

/// Endings of source files, whose names may begin like a licence's (`copying.rs`).
const SOURCE_ENDINGS: [&str; 16] = [
    "c", "cc", "cpp", "go", "h", "hpp", "html", "js", "json", "py", "rs", "sh", "swift", "toml",
    "ts", "yml",
];

/// Whether a file of this name holds licence text: `LICENSE`, `LICENSE-MIT`, `COPYING`,
/// `NOTICE`, `COPYRIGHT`, `UNLICENSE`, `THIRD-PARTY-LICENSES.md` and the like.
pub fn names_licence(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let (stem, ending) = lower.rsplit_once('.').unwrap_or((&lower, ""));
    if SOURCE_ENDINGS.contains(&ending) {
        return false;
    }
    stem.contains("licen")
        || ["copying", "notice", "copyright"]
            .iter()
            .any(|start| stem.starts_with(start))
}

/// Every licence file in `root` and the folders under it that can hold shipped code, in order
/// of path. A link to a file is read; a link to a folder is not followed.
pub fn find_licence_files(root: &Path) -> std::io::Result<Vec<Found>> {
    let mut found = Vec::new();
    let mut folders = vec![(root.to_path_buf(), String::new())];
    while let Some((folder, prefix)) = folders.pop() {
        for (path, name) in sorted_entries(&folder)? {
            let relative = format!("{prefix}{name}");
            match entry_of(&path, &name)? {
                Entry::Folder => folders.push((path, format!("{relative}/"))),
                Entry::Licence(text) => found.push(Found {
                    text,
                    at_root: prefix.is_empty(),
                    path: relative,
                }),
                Entry::Other => {}
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// What an entry of a package's folder is to the search.
enum Entry {
    /// A folder to look in.
    Folder,
    /// A licence file, with its text.
    Licence(String),
    Other,
}

fn entry_of(path: &Path, name: &str) -> std::io::Result<Entry> {
    if fs::symlink_metadata(path)?.is_dir() {
        let skipped = SKIPPED_FOLDERS.contains(&name);
        return Ok(if skipped { Entry::Other } else { Entry::Folder });
    }
    if !names_licence(name) || !path.is_file() {
        return Ok(Entry::Other);
    }
    let text = read_text(path)?;
    if !is_link_left_as_text(&text) {
        return Ok(Entry::Licence(text));
    }
    // Git on Windows writes a link so too, and there what it names is in the same checkout.
    let named = path.with_file_name(text);
    Ok(if named.is_file() {
        Entry::Licence(read_text(&named)?)
    } else {
        Entry::Other
    })
}

/// A link to a licence elsewhere in its repository that was packaged as a file holding only
/// the link's target (`../LICENSE`), which without that is no licence at all.
fn is_link_left_as_text(text: &str) -> bool {
    text.contains('/') && !text.contains(char::is_whitespace)
}

fn sorted_entries(folder: &Path) -> std::io::Result<Vec<(PathBuf, String)>> {
    let mut entries = fs::read_dir(folder)?
        .map(|entry| {
            let entry = entry?;
            Ok((
                entry.path(),
                entry.file_name().to_string_lossy().into_owned(),
            ))
        })
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.sort();
    Ok(entries)
}

/// A file's text with its lines' trailing spaces and its leading and trailing blank lines
/// taken off, and every line break a `\n`. A byte that is not UTF-8 becomes U+FFFD.
pub fn read_text(path: &Path) -> std::io::Result<String> {
    Ok(tidy(&String::from_utf8_lossy(&fs::read(path)?)))
}

pub fn tidy(text: &str) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = unified.lines().map(str::trim_end).collect();
    let first = lines.iter().position(|line| !line.is_empty());
    let last = lines.iter().rposition(|line| !line.is_empty());
    match (first, last) {
        (Some(first), Some(last)) => lines[first..=last].join("\n"),
        _ => String::new(),
    }
}

/// A family of licences that share their wording, with the words every text of it has, in
/// lower case with single spaces.
struct Family {
    name: &'static str,
    ids: &'static [&'static str],
    marks: &'static [&'static str],
}

const FAMILIES: [Family; 12] = [
    Family {
        name: "Apache License 2.0",
        ids: &["Apache-2.0"],
        marks: &["apache license", "version 2.0"],
    },
    Family {
        name: "MIT License",
        ids: &["MIT", "MIT-0"],
        marks: &["permission is hereby granted, free of charge, to any person obtaining a copy of this software"],
    },
    Family {
        name: "BSD License",
        ids: &["BSD-1-Clause", "BSD-2-Clause", "BSD-3-Clause"],
        marks: &["redistribution and use in source and binary forms"],
    },
    Family {
        name: "ISC License",
        ids: &["ISC", "0BSD"],
        marks: &["copy, modify, and/or distribute this software for any purpose"],
    },
    Family {
        name: "zlib License",
        ids: &["Zlib"],
        marks: &["provided 'as-is', without any express or implied warranty"],
    },
    Family {
        name: "The Unlicense",
        ids: &["Unlicense"],
        marks: &["this is free and unencumbered software released into the public domain"],
    },
    Family {
        name: "Unicode License",
        ids: &["Unicode-3.0", "Unicode-DFS-2016"],
        marks: &["unicode license"],
    },
    Family {
        name: "Mozilla Public License 2.0",
        ids: &["MPL-2.0"],
        marks: &["mozilla public license", "2.0"],
    },
    Family {
        name: "Boost Software License 1.0",
        ids: &["BSL-1.0"],
        marks: &["boost software license"],
    },
    Family {
        name: "CC0 1.0 Universal",
        ids: &["CC0-1.0"],
        marks: &["cc0 1.0"],
    },
    Family {
        name: "Community Data License Agreement Permissive 2.0",
        ids: &["CDLA-Permissive-2.0"],
        marks: &["community data license agreement"],
    },
    Family {
        name: "SIL Open Font License 1.1",
        ids: &["OFL-1.1"],
        marks: &["sil open font license"],
    },
];

/// Marks a licence kept as a source file's comment starts its lines with.
const COMMENT_MARKS: [&str; 4] = ["//", "#", "*", "--"];

/// `text` in lower case with every run of spaces and line breaks one space, and the comment
/// marks that start its lines taken off.
fn flattened(text: &str) -> String {
    text.lines()
        .map(|line| {
            let line = line.trim_start();
            COMMENT_MARKS
                .iter()
                .find_map(|mark| line.strip_prefix(mark))
                .unwrap_or(line)
        })
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The families whose wording `text` has, in `FAMILIES`' order.
fn families_in(text: &str) -> Vec<&'static Family> {
    let flat = flattened(text);
    FAMILIES
        .iter()
        .filter(|family| family.marks.iter().all(|mark| flat.contains(mark)))
        .collect()
}

/// Whether `text` holds the licence `id` (its exception aside).
pub fn holds(text: &str, id: &str) -> bool {
    families_in(text)
        .iter()
        .any(|family| family.ids.contains(&id))
}

/// Whether `text` holds a licence of any family known here.
pub fn holds_any(text: &str) -> bool {
    !families_in(text).is_empty()
}

/// What a text is called: the licences it holds, else `fallback`.
pub fn title_of(text: &str, fallback: &str) -> String {
    let names: Vec<&str> = families_in(text).iter().map(|family| family.name).collect();
    if names.is_empty() {
        fallback.to_owned()
    } else {
        names.join(", ")
    }
}

/// The Apache License's terms, from their heading to their end.
const TERMS_START: &str = "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION";
const TERMS_END: &str = "END OF TERMS AND CONDITIONS";
/// The appendix that tells authors how to apply the licence, and the line it ends on.
const APPENDIX_START: &str = "APPENDIX: How to apply the Apache License to your work";
const APPENDIX_END: &str = "limitations under the License.";
/// The appendix's blanks, which an author who fills it in replaces.
const BLANKS: [&str; 4] = [
    "[yyyy]",
    "{yyyy}",
    "[name of copyright owner]",
    "{name of copyright owner}",
];
/// Lines of the licence's own heading.
const HEADING: [&str; 4] = [
    "Apache License",
    "Version 2.0, January 2004",
    "http://www.apache.org/licenses/",
    "https://www.apache.org/licenses/",
];

/// The terms' words alone, in lower case, without numbering or `(a)` marks, so two copies
/// that differ only in layout read as one.
fn terms_words(text: &str) -> Option<String> {
    let start = text.find(TERMS_START)?;
    let end = text[start..].find(TERMS_END)? + start;
    let mut words = String::new();
    let mut letters = text[start..end].chars().peekable();
    while let Some(letter) = letters.next() {
        let marked = letter == '(' && letters.clone().nth(1) == Some(')');
        if marked {
            letters.nth(1);
        } else if letter.is_ascii_alphabetic() {
            words.push(letter.to_ascii_lowercase());
        }
    }
    Some(words)
}

/// What a package wrote around the Apache License's standard terms in `text`, or `None` when
/// its terms are not `standard`'s. The licence's heading and an appendix left blank are not
/// kept; a preamble, an appendix filled in and anything after it are.
pub fn beside_apache_terms(text: &str, standard: &str) -> Option<String> {
    if terms_words(text)? != terms_words(standard)? {
        return None;
    }
    let start = text.find(TERMS_START)?;
    let end = text[start..].find(TERMS_END)? + start + TERMS_END.len();
    let before: Vec<&str> = text[..start]
        .lines()
        .filter(|line| !HEADING.contains(&line.trim()))
        .collect();
    let after = without_blank_appendix(&text[end..]);
    Some(tidy(&format!("{}\n\n{after}", before.join("\n"))))
}

fn without_blank_appendix(after: &str) -> String {
    let Some(start) = after.find(APPENDIX_START) else {
        return after.to_owned();
    };
    let end = after[start..]
        .find(APPENDIX_END)
        .map_or(after.len(), |end| start + end + APPENDIX_END.len());
    let appendix = &after[start..end];
    if BLANKS.iter().any(|blank| appendix.contains(blank)) {
        format!("{}{}", &after[..start], &after[end..])
    } else {
        after.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STANDARD: &str = include_str!("../texts/Apache-2.0.txt");

    #[test]
    fn a_licence_file_is_known_by_its_name() {
        for name in [
            "LICENSE",
            "LICENSE-MIT",
            "license.txt",
            "LICENCE",
            "COPYING",
            "NOTICE",
            "UNLICENSE",
            "THIRD-PARTY-LICENSES.md",
        ] {
            assert!(names_licence(name), "{name}");
        }
        for name in ["copying.rs", "license.json", "README.md", "Cargo.toml"] {
            assert!(!names_licence(name), "{name}");
        }
    }

    #[test]
    fn a_link_written_as_text_is_the_licence_it_names_where_that_is_there() {
        let folder = format!("acknowledgements-texts-{}", std::process::id());
        let root = std::env::temp_dir().join(folder);
        for package in ["there", "gone"] {
            fs::create_dir_all(root.join(package)).unwrap();
        }
        fs::write(root.join("LICENSE-MIT"), "The terms").unwrap();
        fs::write(root.join("there/LICENSE-MIT"), "../LICENSE-MIT").unwrap();
        fs::write(root.join("gone/LICENSE-MIT"), "../../LICENSE-MIT").unwrap();
        let texts = |package: &str| {
            let found = find_licence_files(&root.join(package)).unwrap();
            found.into_iter().map(|one| one.text).collect::<Vec<_>>()
        };
        let (there, gone) = (texts("there"), texts("gone"));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(there, ["The terms"]);
        assert_eq!(gone.len(), 0);
    }

    #[test]
    fn a_text_is_known_by_its_wording() {
        let mit = "Permission is hereby granted, free of charge, to any person\nobtaining a copy of this software";
        assert!(holds(mit, "MIT"));
        assert!(holds(mit, "MIT-0"));
        assert!(!holds(mit, "Apache-2.0"));
        assert!(holds(STANDARD, "Apache-2.0"));
        let commented = "// Permission to use, copy, modify, and/or distribute this software for any\n// purpose";
        assert!(holds(commented, "ISC"));
        assert_eq!(title_of("Copyright 2024 Someone", "NOTICE"), "NOTICE");
    }

    #[test]
    fn the_standard_apache_text_has_nothing_beside_its_terms() {
        assert_eq!(beside_apache_terms(STANDARD, STANDARD).as_deref(), Some(""));
    }

    #[test]
    fn a_filled_appendix_and_a_preamble_are_kept() {
        let filled = STANDARD
            .replace("[yyyy]", "2024")
            .replace("[name of copyright owner]", "The Authors");
        let text = format!("Copyright 2024 The Authors\n\n{filled}");
        let beside = beside_apache_terms(&text, STANDARD).unwrap();
        assert!(beside.starts_with("Copyright 2024 The Authors"));
        assert!(beside.contains("Copyright 2024 The Authors\n\nLicensed under"));
    }

    #[test]
    fn terms_laid_out_differently_are_the_standard_terms() {
        let relaid = STANDARD
            .replace("   (a) You must", "You must")
            .replace("\n   ", "\n");
        assert_eq!(beside_apache_terms(&relaid, STANDARD).as_deref(), Some(""));
    }

    #[test]
    fn changed_terms_are_not_the_standard_terms() {
        let changed = STANDARD.replace("grants to You a perpetual,", "grants to You a yearly,");
        assert_eq!(beside_apache_terms(&changed, STANDARD), None);
    }

    #[test]
    fn text_after_the_appendix_is_kept() {
        let text = format!("{STANDARD}\n\n---- LLVM Exceptions to the Apache 2.0 License ----");
        let beside = beside_apache_terms(&text, STANDARD).unwrap();
        assert_eq!(
            beside,
            "---- LLVM Exceptions to the Apache 2.0 License ----"
        );
    }

    #[test]
    fn tidying_unifies_line_breaks_and_trims() {
        assert_eq!(tidy("\r\n\nA  \r\nB\n\n"), "A\nB");
    }

    #[test]
    fn licence_files_are_found_under_the_folder_but_not_in_its_tests() {
        let root = std::env::temp_dir().join(format!("acknowledgements-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("vendor/ggml")).unwrap();
        fs::create_dir_all(root.join("tests")).unwrap();
        fs::write(root.join("LICENSE-MIT"), "MIT\r\n").unwrap();
        fs::write(root.join("vendor/ggml/LICENSE"), "ggml").unwrap();
        fs::write(root.join("tests/LICENSE"), "fixture").unwrap();
        fs::write(root.join("copying.rs"), "code").unwrap();
        fs::write(root.join("LICENSE-APACHE"), "../LICENSE-APACHE").unwrap();
        let found = find_licence_files(&root).unwrap();
        fs::remove_dir_all(&root).unwrap();
        let paths: Vec<(&str, bool, &str)> = found
            .iter()
            .map(|file| (file.path.as_str(), file.at_root, file.text.as_str()))
            .collect();
        assert_eq!(
            paths,
            [
                ("LICENSE-MIT", true, "MIT"),
                ("vendor/ggml/LICENSE", false, "ggml")
            ]
        );
    }
}
