//! A piece is heard twice (`crate`). The model sometimes leaves out a run of words, most
//! often after a pause or where the person's voice drops, and what it leaves out differs
//! with where the piece begins and ends. So a piece is heard whole, and again as the two
//! halves either side of its longest pause, each of them heard the same way; where the
//! halves have more words by more than a few, something was left out of the whole and the
//! halves are kept. Otherwise the whole is, since its sentences are whole.

use crate::sound;

/// A piece shorter than this, in seconds, is heard once. Each hearing costs about a tenth
/// of a second however short it is, and the model left nothing out of pieces this short
/// when it was measured.
const LEAST: f64 = 16.0;
/// The halves are kept when they have more words than the whole by this share, and by at
/// least this many.
const FULLER: (usize, usize) = (11, 10);
const FULLER_BY: usize = 3;

/// Where `samples` are halved: the middle of the longest pause in their middle half.
/// `None` when they are too short or the person did not pause there.
fn halved_at(samples: &[f32]) -> Option<usize> {
    if samples.len() < sound::samples_in(LEAST) {
        return None;
    }
    let quarter = samples.len() / 4;
    sound::longest_pause(samples, quarter..samples.len() - quarter)
}

/// The words kept of a piece heard as `whole` and as two `halves`.
fn kept(whole: String, halves: [String; 2]) -> String {
    let halves = halves
        .into_iter()
        .filter(|half| !half.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let (in_whole, in_halves) = (
        whole.split_whitespace().count(),
        halves.split_whitespace().count(),
    );
    let fuller = in_halves * FULLER.1 >= in_whole * FULLER.0 && in_halves >= in_whole + FULLER_BY;
    if fuller {
        halves
    } else {
        whole
    }
}

/// The words of `samples`, as `hear` writes them down: heard whole and in halves, and the
/// fuller kept.
pub fn heard<Wrong>(
    samples: &[f32],
    hear: &mut impl FnMut(&[f32]) -> Result<String, Wrong>,
) -> Result<String, Wrong> {
    let whole = hear(samples)?;
    let Some(at) = halved_at(samples) else {
        return Ok(whole);
    };
    // The halves are a second hearing the whole may do without: one that fails leaves the
    // words of the whole, already heard.
    let Ok(first) = heard(&samples[..at], hear) else {
        return Ok(whole);
    };
    let Ok(second) = heard(&samples[at..], hear) else {
        return Ok(whole);
    };
    Ok(kept(whole, [first, second]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::tests::then;

    /// `word` said `times` over.
    fn said_times(word: &str, times: usize) -> String {
        [word].repeat(times).join(" ")
    }

    /// A stand-in for the model: a word for each second it is given, and half of them for
    /// anything longer than `loses_over` seconds.
    fn model(loses_over: usize) -> impl FnMut(&[f32]) -> Result<String, String> {
        move |samples: &[f32]| {
            let seconds = samples.len() / sound::samples_in(1.0);
            let said = if seconds > loses_over {
                seconds / 2
            } else {
                seconds
            };
            Ok(said_times(&format!("{seconds}s"), said))
        }
    }

    /// Ten seconds said, a pause of one, and nine more.
    fn two_sentences() -> Vec<f32> {
        then(then(then(Vec::new(), 10.0, 0.1), 1.0, 0.0), 9.0, 0.1)
    }

    #[test]
    fn a_piece_that_lost_words_is_kept_as_its_halves() {
        let words = heard(&two_sentences(), &mut model(15)).expect("heard");
        // The whole lost half of its twenty; the halves either side of the pause lost none.
        let halves = [said_times("10s", 10), said_times("9s", 9)].join(" ");
        assert_eq!(words, halves);
    }

    #[test]
    fn a_piece_heard_the_same_both_ways_is_kept_whole() {
        let mut heard_times = 0;
        let mut counted = |samples: &[f32]| {
            heard_times += 1;
            model(60)(samples)
        };
        let words = heard(&two_sentences(), &mut counted).expect("heard");
        assert_eq!(words, said_times("20s", 20));
        // The whole, and each half once: neither half is long enough to halve again.
        assert_eq!(heard_times, 3);
    }

    #[test]
    fn a_short_piece_or_one_with_no_pause_is_heard_once() {
        let mut heard_times = 0;
        let mut counted = |samples: &[f32]| {
            heard_times += 1;
            model(60)(samples)
        };
        let short = then(then(then(Vec::new(), 3.0, 0.1), 1.0, 0.0), 3.0, 0.1);
        assert_eq!(
            heard(&short, &mut counted).expect("heard"),
            said_times("7s", 7)
        );
        let unbroken = then(Vec::new(), 30.0, 0.1);
        assert_eq!(
            heard(&unbroken, &mut counted).expect("heard"),
            said_times("30s", 30)
        );
        assert_eq!(heard_times, 2);
    }

    #[test]
    fn a_few_more_words_in_the_halves_are_not_enough() {
        let whole = said_times("word", 40);
        let halves = [said_times("word", 21), said_times("word", 21)];
        assert_eq!(kept(whole.clone(), halves), whole);
        // And nothing heard either way is nothing.
        assert_eq!(kept(String::new(), [String::new(), String::new()]), "");
    }

    #[test]
    fn a_half_the_model_could_not_hear_leaves_the_whole_as_it_was_heard() {
        for failing in [2, 3] {
            let mut heard_times = 0;
            let mut fails_then = |samples: &[f32]| {
                heard_times += 1;
                if heard_times == failing {
                    return Err("no outputs".to_owned());
                }
                model(15)(samples)
            };
            let words = heard(&two_sentences(), &mut fails_then).expect("heard");
            assert_eq!(words, said_times("20s", 10), "hearing {failing} failed");
        }
    }

    #[test]
    fn what_the_model_could_not_hear_is_passed_on() {
        let mut fails = |_: &[f32]| -> Result<String, String> { Err("no outputs".to_owned()) };
        assert_eq!(
            heard(&two_sentences(), &mut fails),
            Err("no outputs".to_owned())
        );
    }
}
