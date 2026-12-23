//! A table the agent said, opened as a sheet: it is saved as delimited text in its session's
//! folder, a plain file the person owns and changes like any other (ADR-0002, ADR-0020).

use super::new_file::{self, Name};
use crate::sheets::delimited;
use crate::strings::{self, key};
use std::io;
use std::path::{Path, PathBuf};

/// Saves the table that copies as `cells` (`page::layout::cells_copied`) in `folder`, and
/// returns where it is. It is called by its first heading that has a letter or a number in it:
/// "#" over a column of numbers says nothing of a table.
pub fn save(folder: &Path, cells: &str, language: &str) -> io::Result<PathBuf> {
    let rows: Vec<Vec<&str>> = cells
        .split('\n')
        .map(|row| row.split('\t').collect())
        .collect();
    let says = |heading: &&&str| heading.chars().any(char::is_alphanumeric);
    let headings = rows.first().map_or(&[][..], Vec::as_slice);
    let name = Name {
        title: headings.iter().find(says).copied().unwrap_or_default(),
        otherwise: strings::text(language, key::SESSIONS_SHEET_NAME),
        after: "",
        extension: "csv",
    };
    new_file::write(folder, &name, delimited::csv(&rows).as_bytes())
}

/// Says that the session has no folder to save the table in.
pub fn no_folder(language: &str) -> &'static str {
    strings::text(language, key::SESSIONS_SHEET_NO_FOLDER)
}

/// Why the table was not saved in `folder`, as the person is told: the folder is gone, or takes
/// no files, or what the system said.
pub fn why(error: &io::Error, folder: &Path, language: &str) -> String {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => no_folder(language).to_owned(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => strings::format(
            language,
            key::SESSIONS_SHEET_NOT_ALLOWED,
            &[("folder", &folder.to_string_lossy())],
        ),
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(folder: &Path, cells: &str) -> (String, String) {
        let path = save(folder, cells, "en").expect("saved");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        (name, std::fs::read_to_string(&path).expect("read"))
    }

    #[test]
    fn a_table_is_saved_as_delimited_text_that_reads_back_as_its_cells() {
        let folder = tempfile::tempdir().expect("a folder");
        let cells = "Plan\tPrice, a month\tNote\nTeam\t$1,499.00\tsays \"hi\"\nFree\t\t";
        let (name, text) = saved(folder.path(), cells);
        assert_eq!(name, "Plan.csv");
        assert_eq!(
            text,
            "Plan,\"Price, a month\",Note\nTeam,\"$1,499.00\",\"says \"\"hi\"\"\"\nFree,,\n"
        );
        let read = delimited::parse_delimited(&text, delimited::delimiter_of(&name, &text));
        let rows: Vec<String> = read.iter().map(|row| row.join("\t")).collect();
        assert_eq!(rows.join("\n"), cells);
    }

    #[test]
    fn a_table_is_called_by_its_first_heading_that_says_something() {
        let folder = tempfile::tempdir().expect("a folder");
        for (cells, name) in [
            ("#\tFile / line\n1\tmain.rs", "File line.csv"),
            ("\t\n1\t2", "Table.csv"),
            ("\t\n1\t2", "Table 2.csv"),
            ("\u{20AC}\tPrix\n1\t2", "Prix.csv"),
            ("2026\tQ1\n1\t2", "2026.csv"),
        ] {
            assert_eq!(saved(folder.path(), cells).0, name);
        }
    }

    #[test]
    fn a_folder_that_is_gone_or_takes_no_files_is_said_so() {
        let folder = Path::new("/work/shop");
        let told = |kind: io::ErrorKind| why(&io::Error::from(kind), folder, "en");
        assert_eq!(
            told(io::ErrorKind::NotFound),
            "The session\u{2019}s folder is no longer there."
        );
        for refused in [
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::ReadOnlyFilesystem,
        ] {
            assert_eq!(told(refused), "Files can\u{2019}t be saved in /work/shop.");
        }
        assert!(!told(io::ErrorKind::StorageFull).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_may_not_be_written_in_refuses_the_table() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().expect("a folder");
        let set = |mode: u32| {
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(folder.path(), mode).expect("set");
        };
        set(0o500);
        let refused = save(folder.path(), "Plan\nTeam", "en");
        set(0o700);
        assert_eq!(
            refused.expect_err("refused").kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
