//! What was said is kept, for a person who asks for it (`crate`, ADR-0022). Nothing said is
//! put in a file unless the person made the folder `said` beside the model's: while it is
//! there, each piece the scribe hears is kept in it as a sound file, with the words the
//! model wrote for it in a text file of the same name. It is how the speech of the person
//! who uses the app, and not a stranger's, comes to judge a model or a rule. Deleting the
//! folder ends it.

use crate::wire::RATE;
use std::path::{Path, PathBuf};

/// The folder a person makes, beside the model's, to have what they say kept.
pub const FOLDER: &str = "said";

/// The folder what is said is kept in, when the person made it under `keeps_in`.
pub fn folder(keeps_in: &Path) -> Option<PathBuf> {
    let folder = keeps_in.join(FOLDER);
    folder.is_dir().then_some(folder)
}

/// What the files of piece `piece` of a scribe started at `started`, in seconds since 1970,
/// are named, so that they sort in the order they were said.
pub fn name(started: u64, piece: usize) -> String {
    format!("{started}-{piece:04}")
}

/// `samples` as a sound file any program opens: one channel of 16-bit samples at `RATE`.
fn sound_file(samples: &[f32]) -> Vec<u8> {
    const HEAD: u32 = 36;
    const BYTES_A_SAMPLE: u32 = 2;
    let sound = samples.len() as u32 * BYTES_A_SAMPLE;
    let mut file = Vec::with_capacity((HEAD + 8 + sound) as usize);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(HEAD + sound).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    // A format of 16 bytes: plain samples, one channel.
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&RATE.to_le_bytes());
    file.extend_from_slice(&(RATE * BYTES_A_SAMPLE).to_le_bytes());
    file.extend_from_slice(&(BYTES_A_SAMPLE as u16).to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&sound.to_le_bytes());
    for sample in samples {
        let whole = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        file.extend_from_slice(&whole.to_le_bytes());
    }
    file
}

/// Keeps `samples` and the `words` written for them in `folder`, as `name` with `.wav` and
/// `.txt` after it.
pub fn keep(folder: &Path, name: &str, samples: &[f32], words: &str) -> std::io::Result<()> {
    std::fs::write(folder.join(format!("{name}.wav")), sound_file(samples))?;
    std::fs::write(folder.join(format!("{name}.txt")), words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_is_kept_only_where_the_person_made_the_folder() {
        let keeps_in = tempfile::tempdir().expect("a folder");
        assert_eq!(folder(keeps_in.path()), None);
        // A file of that name is not a folder to keep things in.
        std::fs::write(keeps_in.path().join(FOLDER), "").expect("written");
        assert_eq!(folder(keeps_in.path()), None);
        std::fs::remove_file(keeps_in.path().join(FOLDER)).expect("removed");
        std::fs::create_dir(keeps_in.path().join(FOLDER)).expect("made");
        assert_eq!(folder(keeps_in.path()), Some(keeps_in.path().join(FOLDER)));
    }

    #[test]
    fn a_piece_is_kept_as_its_sound_and_its_words() {
        let folder = tempfile::tempdir().expect("a folder");
        let name = name(1_797_552_000, 3);
        assert_eq!(name, "1797552000-0003");
        keep(
            folder.path(),
            &name,
            &[0.0, 0.5, -1.0, 2.0],
            "Run the tests.",
        )
        .expect("kept");
        let words = std::fs::read_to_string(folder.path().join("1797552000-0003.txt"));
        assert_eq!(words.expect("read"), "Run the tests.");
        let sound = std::fs::read(folder.path().join("1797552000-0003.wav")).expect("read");
        // Forty-four bytes that say what it is, then two for each sample.
        assert_eq!(sound.len(), 44 + 8);
        assert_eq!(&sound[..4], b"RIFF");
        assert_eq!(sound[4..8], 44u32.to_le_bytes());
        assert_eq!(&sound[8..16], b"WAVEfmt ");
        assert_eq!(sound[24..28], 16_000u32.to_le_bytes());
        assert_eq!(sound[40..44], 8u32.to_le_bytes());
        // Louder than a sample can be is as loud as one can be.
        let (twos, _) = sound[44..].as_chunks::<2>();
        let samples: Vec<i16> = twos.iter().map(|two| i16::from_le_bytes(*two)).collect();
        assert_eq!(samples, [0, 16_384, -32_767, 32_767]);
    }
}
