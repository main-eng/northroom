//! The speech model's file: which it is, and whether it is there.
//!
//! The model is NVIDIA's Parakeet TDT 0.6B v3 (CC-BY-4.0), which hears 25 European languages
//! and tells them apart itself, in the form transcribe.cpp's makers publish for their engine
//! with 8-bit weights: one file, about 740 MB, the model's vocabulary in it. That is too
//! large to ship in the app, so the scribe downloads it the first time it is started
//! (`fetch`). A file that is there under its own name was checked against its sum here: it
//! is downloaded beside it and renamed only then.
//!
//! An earlier scribe heard with the same model as four files for another engine, in a folder
//! of their own. This one never reads them, and deletes that folder once its own file is
//! there (`forget_earlier`).

use std::fs;
use std::path::{Path, PathBuf};

/// The folder under the scribe's own that holds this model's file.
const FOLDER: &str = "parakeet-tdt-0.6b-v3-q8";

/// The folders earlier scribes kept their models in, which nothing reads any more.
const EARLIER_FOLDERS: [&str; 1] = ["parakeet-tdt-0.6b-v3-int8"];

/// One of the model's files: its name, its size in bytes and its SHA-256.
pub struct File {
    pub name: &'static str,
    pub bytes: u64,
    pub sum: &'static str,
}

/// What it hears with: the whole model, its vocabulary and what makes sound into features.
pub const WEIGHTS: &str = "parakeet-tdt-0.6b-v3-Q8_0.gguf";

pub const FILES: [File; 1] = [File {
    name: WEIGHTS,
    bytes: 739_508_576,
    sum: "5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7",
}];

/// The model's folder under `keeps_in`.
pub fn folder(keeps_in: &Path) -> PathBuf {
    keeps_in.join(FOLDER)
}

/// Whether `file` is in `folder`, whole.
pub(crate) fn is_there(folder: &Path, file: &File) -> bool {
    fs::metadata(folder.join(file.name)).is_ok_and(|found| found.len() == file.bytes)
}

/// How many bytes the model's files are together.
pub fn bytes() -> u64 {
    FILES.iter().map(|file| file.bytes).sum()
}

/// Whether every file of the model is in `folder`, so nothing is downloaded before it hears.
pub fn is_whole(folder: &Path) -> bool {
    FILES.iter().all(|file| is_there(folder, file))
}

/// Deletes what earlier scribes kept under `keeps_in`. A folder that is not there, or that
/// could not be deleted, is left: it costs room on the disk and nothing else, and the next
/// start tries again.
pub fn forget_earlier(keeps_in: &Path) {
    for earlier in EARLIER_FOLDERS {
        let _ = fs::remove_dir_all(keeps_in.join(earlier));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_is_one_file() {
        assert_eq!(bytes(), 739_508_576);
        for file in &FILES {
            assert_eq!(file.sum.len(), 64, "{}", file.name);
        }
    }

    #[test]
    fn the_model_is_whole_when_its_file_is_there_at_its_size() {
        let keeps_in = tempfile::tempdir().expect("a folder");
        let folder = folder(keeps_in.path());
        assert!(!is_whole(&folder));
        fs::create_dir_all(&folder).expect("made");
        let made = fs::File::create(folder.join(WEIGHTS)).expect("made");
        made.set_len(FILES[0].bytes).expect("sized");
        assert!(is_whole(&folder));
        // One a byte short is not there.
        made.set_len(FILES[0].bytes - 1).expect("sized");
        assert!(!is_whole(&folder));
    }

    #[test]
    fn what_an_earlier_scribe_kept_is_deleted_and_this_ones_is_not() {
        let keeps_in = tempfile::tempdir().expect("a folder");
        let ours = folder(keeps_in.path());
        let earlier = keeps_in.path().join(EARLIER_FOLDERS[0]);
        for made in [&ours, &earlier] {
            fs::create_dir_all(made).expect("made");
            fs::write(made.join("a file"), "kept").expect("written");
        }
        forget_earlier(keeps_in.path());
        assert!(!earlier.exists());
        assert!(ours.join("a file").exists());
        // With nothing left to delete it does nothing.
        forget_earlier(keeps_in.path());
        assert!(ours.join("a file").exists());
    }
}
