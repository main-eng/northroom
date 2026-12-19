//! What the scribe and the app both ask of recorded sound (`crate`): how much of it there
//! is, and what a pause in it is. The app cuts what is said at length in a pause, and the
//! scribe halves a piece in its longest one to hear it a second time (`twice`).

use crate::wire::RATE;
use std::ops::Range;

/// A pause: a stretch this long, in seconds, at most this share as loud as the sound it is
/// in. It is listened for in this many parts.
pub const PAUSE: f64 = 0.4;
pub const PAUSE_SHARE: f64 = 0.25;
pub const PAUSE_PARTS: usize = 4;

/// How many samples `seconds` of sound are.
pub fn samples_in(seconds: f64) -> usize {
    (seconds * f64::from(RATE)).round() as usize
}

/// The mean of the squares of `samples`: how much sound is in them.
pub fn power(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let squares: f64 = samples
        .iter()
        .map(|sample| f64::from(*sample) * f64::from(*sample))
        .sum();
    squares / samples.len() as f64
}

/// A run of quiet: where it starts, in samples, and how many parts of a pause long it is.
#[derive(Clone, Copy, Default)]
struct Quiet {
    starts: usize,
    parts: usize,
}

/// The middle of the longest pause in `samples` that lies `within` them, and the first of
/// them when two are as long. `None` when there is no pause there.
pub fn longest_pause(samples: &[f32], within: Range<usize>) -> Option<usize> {
    let part = samples_in(PAUSE) / PAUSE_PARTS;
    let quiet = power(samples) * PAUSE_SHARE * PAUSE_SHARE;
    let within = within.start.min(samples.len())..within.end.min(samples.len());
    let mut longest = Quiet::default();
    let mut run = Quiet {
        starts: within.start,
        parts: 0,
    };
    for (index, heard) in samples[within.clone()].chunks_exact(part).enumerate() {
        if power(heard) > quiet {
            run = Quiet {
                starts: within.start + (index + 1) * part,
                parts: 0,
            };
            continue;
        }
        run.parts += 1;
        if run.parts > longest.parts {
            longest = run;
        }
    }
    (longest.parts >= PAUSE_PARTS).then(|| longest.starts + longest.parts * part / 2)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Sound of `seconds` as loud as `loud`, after `before`.
    pub fn then(mut before: Vec<f32>, seconds: f64, loud: f32) -> Vec<f32> {
        let from = before.len();
        let sound =
            (from..from + samples_in(seconds)).map(|at| if at % 2 == 0 { loud } else { -loud });
        before.extend(sound);
        before
    }

    #[test]
    fn the_longest_pause_is_found_within_the_stretch_asked_about() {
        // Half a second of quiet at 4 s, a whole one at 10 s, two at 20 s.
        let sound = then(then(then(Vec::new(), 4.0, 0.1), 0.5, 0.0), 5.5, 0.1);
        let sound = then(
            then(then(then(sound, 1.0, 0.001), 9.0, 0.1), 2.0, 0.0),
            3.0,
            0.1,
        );
        let all = 0..sound.len();
        assert_eq!(longest_pause(&sound, all), Some(samples_in(21.0)));
        let early = 0..samples_in(15.0);
        assert_eq!(longest_pause(&sound, early), Some(samples_in(10.5)));
        // A stretch that ends inside a pause has what of it lies within.
        let inside = 0..samples_in(20.5);
        assert_eq!(longest_pause(&sound, inside), Some(samples_in(10.5)));
        // A breath is not a pause, and no sound at all has no pause to find.
        let breath = then(then(then(Vec::new(), 4.0, 0.1), 0.3, 0.0), 4.0, 0.1);
        assert_eq!(longest_pause(&breath, 0..breath.len()), None);
        assert_eq!(longest_pause(&[], 0..10), None);
    }

    #[test]
    fn a_pause_is_quiet_beside_what_was_said_however_loud_the_room() {
        let noisy = then(then(then(Vec::new(), 5.0, 0.4), 0.4, 0.05), 5.0, 0.4);
        assert_eq!(longest_pause(&noisy, 0..noisy.len()), Some(samples_in(5.2)));
        assert_eq!(power(&[0.5, -0.5]), 0.25);
        assert_eq!(power(&[]), 0.0);
    }
}
