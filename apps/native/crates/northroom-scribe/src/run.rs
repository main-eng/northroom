//! The scribe at work (`crate`): it has the model, loads it, and hears what it is given
//! until its input closes.

use crate::engine::Engine;
use crate::wire::{self, Report};
use crate::{fetch, model, said, terms};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The folder the scribe is told to keep its files in, when it is started as it must be.
pub fn asked(arguments: &[String]) -> Option<PathBuf> {
    match arguments {
        [keeps, folder] if keeps == crate::KEEPS_IN && !folder.is_empty() => {
            Some(PathBuf::from(folder))
        }
        _ => None,
    }
}

/// Reports to the app. False when the app is gone.
fn report(report: &Report) -> bool {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", report.line()).is_ok() && out.flush().is_ok()
}

/// The model in `folder`, fetched where it is not there, with how far that is reported, and
/// loaded. Else what failed, as the app is told it.
fn make_ready(folder: &Path) -> Result<Engine, String> {
    let fetching = |got, of| {
        report(&Report::Fetching { got, of });
    };
    fetch::fetch(folder, fetching).map_err(|why| format!("fetch {why}"))?;
    Engine::load(folder).map_err(|why| format!("model {why}"))
}

/// The next sound among the app's `orders`: `None` when the app is gone. A line that is no
/// order is skipped, as the app skips a report it does not know.
fn next_to_hear(orders: &mut impl BufRead) -> Option<Vec<f32>> {
    let mut line = String::new();
    loop {
        line.clear();
        if orders.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let Some(count) = wire::hears(&line) else {
            continue;
        };
        let mut bytes = vec![0u8; count.saturating_mul(4)];
        orders.read_exact(&mut bytes).ok()?;
        return Some(wire::samples(&bytes));
    }
}

/// What `hear` makes of `model`, with the model loaded afresh by `load` and `hear` asked once
/// more when it fails. On the graphics chip, a run the chip could not finish fails every run
/// after it until the engine is made again (ggml's Metal backend keeps the fault), so the
/// scribe would hear nothing more until the app started another.
fn heard_afresh_if_failed<Model>(
    model: &mut Model,
    load: impl FnOnce() -> Result<Model, String>,
    mut hear: impl FnMut(&mut Model) -> Result<String, String>,
) -> Result<String, String> {
    hear(model).or_else(|_| {
        *model = load()?;
        hear(model)
    })
}

/// Runs the scribe, keeping the model in `keeps_in`, and answers what it ends with.
pub fn run(keeps_in: &Path) -> i32 {
    // What an earlier scribe kept is never read by this one. It goes first, since on a disk
    // nearly full it is the room this one's model needs.
    model::forget_earlier(keeps_in);
    let folder = model::folder(keeps_in);
    let mut model = match make_ready(&folder) {
        Ok(model) => model,
        Err(why) => {
            report(&Report::Failed(why));
            return 1;
        }
    };
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut orders = std::io::stdin().lock();
    let mut told = report(&Report::Ready);
    let mut piece = 0;
    while told {
        let Some(samples) = next_to_hear(&mut orders) else {
            break;
        };
        piece += 1;
        let own = terms::read(keeps_in);
        let heard = match heard_afresh_if_failed(
            &mut model,
            || Engine::load(&folder).map_err(|why| format!("model {why}")),
            |model| model.hears(&samples, &own),
        ) {
            Ok(words) => {
                keep_said(keeps_in, &said::name(started, piece), &samples, &words);
                Report::Heard(words)
            }
            Err(why) => Report::Failed(format!("hear {why}")),
        };
        told = report(&heard);
    }
    0
}

/// Keeps what was said, where the person made the folder for it (`said`). That it could
/// not be kept is said where a person running the scribe by hand reads it, and loses none
/// of the words.
fn keep_said(keeps_in: &Path, name: &str, samples: &[f32], words: &str) {
    let Some(folder) = said::folder(keeps_in) else {
        return;
    };
    if let Err(why) = said::keep(&folder, name, samples, words) {
        eprintln!(
            "northroom-scribe: {name} was not kept in {}: {why}",
            folder.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scribe_is_started_with_the_folder_it_keeps_its_files_in() {
        let words = |words: &[&str]| -> Vec<String> {
            words.iter().map(|word| (*word).to_owned()).collect()
        };
        assert_eq!(
            asked(&words(&["--keeps-in", "/a folder/voice"])),
            Some(PathBuf::from("/a folder/voice"))
        );
        for wrong in [
            &["--keeps-in"][..],
            &["--keeps-in", ""],
            &["/a folder"],
            &["--keeps-in", "/a", "more"],
            &[],
        ] {
            assert_eq!(asked(&words(wrong)), None, "{wrong:?}");
        }
    }

    #[test]
    fn sound_is_taken_from_each_order_in_turn_and_other_lines_are_skipped() {
        let mut given = b"hello\n".to_vec();
        given.extend(wire::hear(&[0.5, -0.25]));
        given.extend(b"\n");
        given.extend(wire::hear(&[1.0]));
        // An order cut short is the app gone.
        given.extend(b"hear 3\n\0\0");
        let mut orders = std::io::Cursor::new(given);
        assert_eq!(next_to_hear(&mut orders), Some(vec![0.5, -0.25]));
        assert_eq!(next_to_hear(&mut orders), Some(vec![1.0]));
        assert_eq!(next_to_hear(&mut orders), None);
        assert_eq!(next_to_hear(&mut std::io::Cursor::new(Vec::new())), None);
    }

    /// A stand-in for the engine on the graphics chip: once a run has failed (`true`), every
    /// run after it fails too.
    fn chip(failed: &mut bool) -> Result<String, String> {
        if *failed {
            Err("the graphics chip's run failed".to_owned())
        } else {
            Ok("what was said".to_owned())
        }
    }

    #[test]
    fn a_hearing_that_fails_is_heard_again_by_the_model_loaded_afresh() {
        let mut loads = 0;
        let mut failed = true;
        let heard = heard_afresh_if_failed(
            &mut failed,
            || {
                loads += 1;
                Ok(false)
            },
            chip,
        );
        assert_eq!(heard, Ok("what was said".to_owned()));
        assert_eq!(loads, 1);
        assert!(!failed, "the fresh model is kept for the next piece");
        // One that hears is not loaded again.
        assert_eq!(
            heard_afresh_if_failed(&mut failed, || unreachable!(), chip),
            Ok("what was said".to_owned())
        );
        // One that can't be loaded again says why.
        let mut failed = true;
        assert_eq!(
            heard_afresh_if_failed(&mut failed, || Err("model gone".to_owned()), chip),
            Err("model gone".to_owned())
        );
    }
}
