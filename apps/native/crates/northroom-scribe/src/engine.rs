//! Hearing with the model (`model`): sound into the words said in it.
//!
//! The model is run by transcribe.cpp, on the computer's graphics chip where it has one the
//! engine can use and on its processor where not. The engine reads the model's file from the
//! disk as it needs it and does not copy it into memory, turns the samples into features,
//! runs the model's encoder over them, and then goes along what the encoder made saying the
//! likeliest piece of a word at each step, as NVIDIA's own decoding of this model does.

use crate::{model, twice};
use std::path::Path;
use transcribe_cpp::{Model, RunOptions, Session, SessionOptions, TimestampKind};

/// Silence put before what is heard, in samples: a quarter of a second, without which the
/// model leaves out words at the start of a piece that was cut from longer speech.
const LEAD_SAMPLES: usize = 4_000;

/// The processor's threads the engine may use beside the graphics chip. With all of them, as
/// the engine would by itself, a sentence said after a pause takes half as long again on a
/// computer that is busy, and now and then three times as long; two keep it even.
const THREADS: i32 = 2;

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
        let model = Model::load(folder.join(model::WEIGHTS)).map_err(told)?;
        let session = model
            .session_with(&SessionOptions {
                n_threads: THREADS,
                ..SessionOptions::default()
            })
            .map_err(told)?;
        Ok(Self {
            session,
            asked: RunOptions {
                timestamps: TimestampKind::None,
                ..RunOptions::default()
            },
        })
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

/// What went wrong, in words.
fn told(wrong: transcribe_cpp::Error) -> String {
    wrong.to_string()
}
