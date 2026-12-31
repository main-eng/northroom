//! Getting the model's files (`model`) the first time: each is downloaded over HTTPS from one
//! fixed revision and checked against the sum written beside its name before it is used.

use crate::model::{is_there, File, FILES};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Where the files are downloaded from: one revision of the model's repository, so the sums
/// below are of what is there.
const ADDRESS: &str = "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/d8d8c32cb2017c57e5307767343e97870f8a7f53";

/// Where `file` is downloaded to before it is checked.
fn partly(folder: &Path, file: &File) -> PathBuf {
    folder.join(format!("{}.part", file.name))
}

/// Has every file of the model in `folder`, downloading those that are missing from
/// `address`. `fetching` is told the bytes got of all there are to have, a few times a
/// second, only while something is downloaded, and answers whether to go on.
pub fn fetch(folder: &Path, fetching: impl FnMut(u64, u64) -> bool) -> Result<(), String> {
    fetch_from(ADDRESS, &FILES, folder, fetching)
}

fn fetch_from(
    address: &str,
    files: &[File],
    folder: &Path,
    mut fetching: impl FnMut(u64, u64) -> bool,
) -> Result<(), String> {
    if files.iter().all(|file| is_there(folder, file)) {
        return Ok(());
    }
    if !address.starts_with("https://") {
        return Err(format!("{address} is not an https address"));
    }
    fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let of: u64 = files.iter().map(|file| file.bytes).sum();
    let mut got = 0;
    for file in files {
        if !is_there(folder, file) {
            let part = partly(folder, file);
            download(&format!("{address}/{}", file.name), &part, |so_far| {
                fetching(got + so_far.min(file.bytes), of)
            })?;
            if let Err(wrong) = checked(&part, file) {
                // What came is not the file: it is not kept to be taken up again.
                let _ = fs::remove_file(&part);
                return Err(wrong);
            }
            fs::rename(&part, folder.join(file.name)).map_err(|error| error.to_string())?;
        }
        got += file.bytes;
        fetching(got, of);
    }
    Ok(())
}

/// Downloads `address` to `part` with `curl`, going on from what an earlier try left there,
/// and tells `so_far` the file's size as it grows, until that answers to stop.
fn download(address: &str, part: &Path, so_far: impl FnMut(u64) -> bool) -> Result<(), String> {
    let mut curl = Command::new("curl");
    curl.args(["--fail", "--silent", "--show-error", "--location"]);
    // A network that went away is not waited on for ever: the download is given up once
    // nothing has come for a minute, and the next try goes on from what is there.
    curl.args(["--connect-timeout", "30"]);
    curl.args(["--speed-time", "60", "--speed-limit", "1000"]);
    curl.args(["--proto", "=https", "--continue-at", "-", "--output"]);
    let curl = curl
        .arg(part)
        .arg(address)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    watched(curl, part, so_far)
}

/// Runs `curl`, which downloads to `part`, until it ends or `so_far` answers to stop.
fn watched(
    curl: &mut Command,
    part: &Path,
    mut so_far: impl FnMut(u64) -> bool,
) -> Result<(), String> {
    let mut running = curl
        .spawn()
        .map_err(|error| format!("curl could not be run ({error})"))?;
    let ended = loop {
        match running.try_wait() {
            Ok(Some(ended)) => break ended,
            Ok(None) => {}
            Err(error) => return Err(format!("curl could not be waited for ({error})")),
        }
        if !so_far(fs::metadata(part).map_or(0, |found| found.len())) {
            // The app is gone. What came is kept, and the next try goes on from there.
            let _ = running.kill();
            let _ = running.wait();
            return Err("the app is gone".to_owned());
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    if ended.success() {
        return Ok(());
    }
    let mut said = String::new();
    if let Some(mut errors) = running.stderr.take() {
        let _ = errors.read_to_string(&mut said);
    }
    let said = said.lines().last().unwrap_or("").trim();
    Err(format!("curl failed: {said}"))
}

/// Whether the file at `part` is `file`: as long, with its sum.
fn checked(part: &Path, file: &File) -> Result<(), String> {
    let mut read = fs::File::open(part).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut piece = vec![0u8; 1024 * 1024];
    loop {
        let count = read.read(&mut piece).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        hasher.update(&piece[..count]);
    }
    let found: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if found == file.sum {
        Ok(())
    } else {
        Err(format!(
            "{} is not the file the model was checked with",
            file.name
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "abc" and its sum, as a file of a model.
    const ABC: File = File {
        name: "abc.txt",
        bytes: 3,
        sum: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    };

    #[test]
    fn the_files_come_from_one_revision_over_https() {
        assert!(ADDRESS.starts_with("https://") && !ADDRESS.ends_with('/'));
        assert_eq!(ADDRESS.rsplit('/').next().map(str::len), Some(40));
    }

    #[test]
    fn files_that_are_there_are_not_fetched() {
        let folder = tempfile::tempdir().expect("a folder");
        fs::write(folder.path().join(ABC.name), "abc").expect("written");
        let mut told = 0;
        // No address is asked: this one could not be.
        fetch_from("http://example.com", &[ABC], folder.path(), |_, _| {
            told += 1;
            true
        })
        .expect("there");
        assert_eq!(told, 0);
    }

    #[test]
    fn only_an_https_address_is_fetched_and_a_short_file_is_missing() {
        let folder = tempfile::tempdir().expect("a folder");
        fs::write(folder.path().join(ABC.name), "ab").expect("written");
        assert!(!is_there(folder.path(), &ABC));
        let refused = fetch_from("http://example.com", &[ABC], folder.path(), |_, _| true);
        assert!(refused.expect_err("refused").contains("not an https"));
    }

    /// A program that would run for a minute, as a download on a slow network does.
    fn slow() -> Command {
        let mut slow = if cfg!(windows) {
            let mut ping = Command::new("ping");
            ping.args(["-n", "60", "127.0.0.1"]);
            ping
        } else {
            let mut sleep = Command::new("sleep");
            sleep.arg("60");
            sleep
        };
        slow.stdout(Stdio::null()).stderr(Stdio::piped());
        slow
    }

    #[test]
    fn a_download_is_given_up_when_the_app_is_gone() {
        let folder = tempfile::tempdir().expect("a folder");
        let part = partly(folder.path(), &ABC);
        fs::write(&part, "ab").expect("written");
        let began = std::time::Instant::now();
        let mut asked = Vec::new();
        let ended = watched(&mut slow(), &part, |so_far| {
            asked.push(so_far);
            asked.len() < 3
        });
        assert_eq!(ended, Err("the app is gone".to_owned()));
        assert_eq!(asked, [2, 2, 2]);
        assert!(began.elapsed() < Duration::from_secs(20));
        assert!(part.is_file(), "what came is kept");
    }

    #[test]
    fn a_file_is_checked_against_its_sum() {
        let folder = tempfile::tempdir().expect("a folder");
        let part = partly(folder.path(), &ABC);
        fs::write(&part, "abc").expect("written");
        assert_eq!(checked(&part, &ABC), Ok(()));
        fs::write(&part, "abd").expect("written");
        assert!(checked(&part, &ABC).is_err());
    }
}
