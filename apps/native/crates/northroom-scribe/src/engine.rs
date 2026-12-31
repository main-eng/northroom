//! Hearing with the model (`model`): sound into the words said in it.
//!
//! The model is run by transcribe.cpp, on the computer's graphics chip where it has one the
//! engine can use and on its processor where not. The engine reads the model's file from the
//! disk as it needs it and does not copy it into memory, turns the samples into features,
//! runs the model's encoder over them, and then goes along what the encoder made saying the
//! likeliest piece of a word at each step, as NVIDIA's own decoding of this model does.

use crate::{model, twice};
use std::path::Path;
use transcribe_cpp::{
    Backend, DeviceType, Model, ModelOptions, RunOptions, Session, SessionOptions, TimestampKind,
};

/// Silence put before what is heard, in samples: a quarter of a second, without which the
/// model leaves out words at the start of a piece that was cut from longer speech.
const LEAD_SAMPLES: usize = 4_000;

/// The processor's threads the engine may use beside the graphics chip. With all of them, as
/// the engine would by itself, a sentence said after a pause takes half as long again on a
/// computer that is busy, and now and then three times as long; two keep it even.
const THREADS: i32 = 2;

/// The most of the processor's threads the engine uses where there is no chip for it. Eight
/// write a sentence of ten seconds down in three quarters of one, and sixteen in little less.
const MOST_THREADS: usize = 8;

/// How many seconds of silence the model hears before the person's words, on a graphics chip
/// off a Mac. Its driver compiles each of the engine's programs when it is first used and keeps
/// them for the next start; which are used differs with how long the sound is. Unheard, the first
/// sentence ever said took six seconds on an RTX 3070, and the first long one after it two more.
const WARMED_BY: [f64; 3] = [1.5, 4.0, 11.0];

pub struct Engine {
    session: Session,
    /// Only the words are asked for: when each was said is never used.
    asked: RunOptions,
}

impl Engine {
    /// The model whose file is in `folder`, loaded. The engine says nothing of its own on
    /// the scribe's output, which is the app's to read, or anywhere else.
    pub fn load(folder: &Path) -> Result<Self, String> {
        transcribe_cpp::disable_logging();
        let weights = folder.join(model::WEIGHTS);
        #[cfg(not(target_os = "macos"))]
        if !crate::vulkan::is_here() {
            return Self::run_by(Backend::Cpu, &weights);
        }
        // A chip whose memory a game or another model has filled is no reason to hear nothing.
        Self::run_by(Backend::Auto, &weights).or_else(|_| Self::run_by(Backend::Cpu, &weights))
    }

    /// The model in the file `weights`, run by `backend`, ready to hear.
    fn run_by(backend: Backend, weights: &Path) -> Result<Self, String> {
        let (session, on_a_chip) = opened(weights, backend).map_err(told)?;
        let mut engine = Self {
            session,
            asked: RunOptions {
                timestamps: TimestampKind::None,
                ..RunOptions::default()
            },
        };
        if on_a_chip && !cfg!(target_os = "macos") {
            for seconds in WARMED_BY {
                engine.writes(&vec![0.0; crate::sound::samples_in(seconds)])?;
            }
        }
        Ok(engine)
    }

    /// The words said in `samples`, one channel at `wire::RATE` a second. Empty when nothing
    /// was. They are heard whole and in halves, and the fuller is kept (`twice`). The model
    /// leans towards `own`, the person's own words (`terms`).
    pub fn hears(&mut self, samples: &[f32], own: &[String]) -> Result<String, String> {
        if self.asked.vocabulary != own {
            self.asked.vocabulary = own.to_vec();
        }
        twice::heard(samples, &mut |piece| self.writes(piece))
    }

    /// The words of `samples` as the model writes them, given once.
    fn writes(&mut self, samples: &[f32]) -> Result<String, String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        let mut sound = vec![0.0; LEAD_SAMPLES];
        sound.extend_from_slice(samples);
        let heard = self.session.run(&sound, &self.asked).map_err(told)?;
        Ok(heard.text.trim().to_owned())
    }
}

/// A session of the model in the file `weights`, run by `backend`, and whether that is a graphics
/// chip.
fn opened(weights: &Path, backend: Backend) -> transcribe_cpp::Result<(Session, bool)> {
    let model = Model::load_with(
        weights,
        &ModelOptions {
            backend,
            ..ModelOptions::default()
        },
    )?;
    let on_a_chip = matches!(
        model.device()?.device_type,
        DeviceType::Gpu | DeviceType::Igpu
    );
    let n_threads = if on_a_chip {
        THREADS
    } else {
        without_a_chip(std::thread::available_parallelism().map_or(1, usize::from))
    };
    let session = model.session_with(&SessionOptions {
        n_threads,
        ..SessionOptions::default()
    })?;
    Ok((session, on_a_chip))
}

/// How many threads the engine uses on a processor that has `threads` and no chip beside it:
/// one for each core, where a core has two, so the rest of the computer still answers.
fn without_a_chip(threads: usize) -> i32 {
    let cores = (threads / 2).clamp(1, MOST_THREADS);
    i32::try_from(cores).unwrap_or(THREADS)
}

/// What went wrong, in words.
fn told(wrong: transcribe_cpp::Error) -> String {
    wrong.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_processor_alone_is_given_a_thread_for_each_core_up_to_eight() {
        let given = [1, 2, 4, 8, 12, 16, 24, 64].map(without_a_chip);
        assert_eq!(given, [1, 1, 2, 4, 6, 8, 8, 8]);
    }
}
