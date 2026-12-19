//! The speech model's files: which they are, and whether they are there.
//!
//! The model is NVIDIA's Parakeet TDT 0.6B v3 (CC-BY-4.0), which hears 25 European languages
//! and tells them apart itself, in the ONNX form istupakov publishes with 8-bit weights. Its
//! four files, about 667 MB, are too large to ship in the app, so the scribe downloads them
//! the first time it is started (`fetch`). A file that is there under its own name was
//! checked against its sum here: it is downloaded beside it and renamed only then.
//!
//! The files are the export of 2026-12-17, which leaves out fewer words than the one the
//! scribe first shipped with (ADR-0022). They keep their names and their folder, so a copy of
//! the earlier export is found not whole, by its sizes, and is replaced a file at a time.

use std::fs;
use std::path::{Path, PathBuf};

/// The folder under the scribe's own that holds this model's files.
const FOLDER: &str = "parakeet-tdt-0.6b-v3-int8";

/// One of the model's files: its name, its size in bytes and its SHA-256.
pub struct File {
    pub name: &'static str,
    pub bytes: u64,
    pub sum: &'static str,
}

/// What it hears with: the pieces of words, sound into features, features into what was
/// said, and that into pieces.
pub const VOCABULARY: &str = "vocab.txt";
pub const FEATURES: &str = "nemo128.onnx";
pub const ENCODER: &str = "encoder-model.int8.onnx";
pub const DECODER: &str = "decoder_joint-model.int8.onnx";

pub const FILES: [File; 4] = [
    File {
        name: VOCABULARY,
        bytes: 93_939,
        sum: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
    },
    File {
        name: FEATURES,
        bytes: 138_778,
        sum: "52a876971ab68a567d3654ae5790234601146ca2808381204e00fdc5b99a3c07",
    },
    File {
        name: DECODER,
        bytes: 30_045_854,
        sum: "f47653b884df8e3ff8fb8153140398c2e3cbc76ef90d1265e2051041e6822c2c",
    },
    File {
        name: ENCODER,
        bytes: 636_386_400,
        sum: "e8d4ad9e39f32d3fa75d7b688bd125fb9e4e471f84ef633254d8407982c80642",
    },
];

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_is_four_files() {
        assert_eq!(bytes(), 666_664_971);
        for file in &FILES {
            assert_eq!(file.sum.len(), 64, "{}", file.name);
        }
    }

    #[test]
    fn the_model_is_whole_when_each_file_is_there_at_its_size() {
        let keeps_in = tempfile::tempdir().expect("a folder");
        let folder = folder(keeps_in.path());
        assert!(!is_whole(&folder));
        fs::create_dir_all(&folder).expect("made");
        for file in &FILES {
            let made = fs::File::create(folder.join(file.name)).expect("made");
            made.set_len(file.bytes).expect("sized");
        }
        assert!(is_whole(&folder));
        // One a byte short is not there.
        let short = fs::File::create(folder.join(VOCABULARY)).expect("made");
        short.set_len(FILES[0].bytes - 1).expect("sized");
        assert!(!is_whole(&folder));
    }
}
