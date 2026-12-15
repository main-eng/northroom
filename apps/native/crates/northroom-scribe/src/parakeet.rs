//! Hearing with the model (`model`): sound into the words said in it.
//!
//! Three networks run one after another. The first turns the samples into features, a
//! picture of the sound a hundredth of a second a column. The encoder turns those into what
//! was said, one step for each eight columns. The decoder then goes along the steps and at
//! each says a piece of a word, or that nothing new was said there; a piece it says is given
//! back to it, so that it knows what came before. The pieces spell the words (`words`).
//!
//! The steps follow the model's own reference decoding, greedy: the likeliest piece each
//! time, and with it the likeliest length, how many steps on the next piece is said. The
//! model is taught to skip the steps between, so the decoder moves on by that length and
//! does not ask them: asked there, it says the piece it has just said again ("uh uh uh",
//! "hhh"). So NVIDIA's NeMo and istupakov's `onnx-asr` decode this model.
//!
//! Written after the Parakeet engine of `transcribe-rs` 0.3.12 (MIT; its notice is in
//! `core/assets/licenses/transcribe-rs.txt` and goes in the bundle), which reads no lengths.

use crate::model;
use crate::words::Vocabulary;
use ort::environment::Environment;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;
use std::fmt::Display;
use std::path::Path;

/// Silence put before what is heard, in samples: a quarter of a second, without which the
/// model can miss the first word.
const LEAD: usize = 4_000;
/// The most pieces said at one step before the decoder moves on, so it can't stay at one.
const PIECES_A_STEP: usize = 10;

pub struct Parakeet {
    features: Session,
    encoder: Session,
    decoder: Session,
    vocabulary: Vocabulary,
    /// The decoder's two memories: how many layers and how wide each is.
    memories: [(usize, usize); 2],
    /// Sessions are of this, which is kept as long as they are.
    _runtime: Environment,
}

/// What went wrong, in words.
fn told(wrong: impl Display) -> String {
    wrong.to_string()
}

/// The network in the file `name` of `folder`.
fn network(runtime: &Environment, folder: &Path, name: &str) -> Result<Session, String> {
    Session::builder(runtime)
        .map_err(told)?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(told)?
        .commit_from_file(folder.join(name))
        .map_err(|wrong| format!("{name}: {wrong}"))
}

/// The layers and width of the decoder's memory named `name`, which is layers × 1 × width.
fn memory(decoder: &Session, name: &str) -> Result<(usize, usize), String> {
    let shape = decoder
        .inputs()
        .iter()
        .find(|input| input.name() == name)
        .and_then(|input| input.dtype().tensor_shape())
        .ok_or_else(|| format!("the decoder has no {name}"))?;
    match (shape.first(), shape.get(2)) {
        (Some(&layers), Some(&wide)) if layers > 0 && wide > 0 => {
            Ok((layers as usize, wide as usize))
        }
        _ => Err(format!("the decoder's {name} has no size")),
    }
}

impl Parakeet {
    /// The model whose files are in `folder`, loaded.
    pub fn load(folder: &Path) -> Result<Self, String> {
        let listed = std::fs::read_to_string(folder.join(model::VOCABULARY)).map_err(told)?;
        let vocabulary = Vocabulary::read(&listed).ok_or("the model's vocabulary has no blank")?;
        let runtime = ort::init()
            .with_name(crate::PROGRAM)
            .build()
            .map_err(told)?;
        let decoder = network(&runtime, folder, model::DECODER)?;
        Ok(Self {
            features: network(&runtime, folder, model::FEATURES)?,
            encoder: network(&runtime, folder, model::ENCODER)?,
            memories: [
                memory(&decoder, "input_states_1")?,
                memory(&decoder, "input_states_2")?,
            ],
            decoder,
            vocabulary,
            _runtime: runtime,
        })
    }

    /// The words said in `samples`, one channel at `wire::RATE` a second. Empty when nothing
    /// was.
    pub fn hears(&mut self, samples: &[f32]) -> Result<String, String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        let mut sound = vec![0.0; LEAD];
        sound.extend_from_slice(samples);
        let (steps, wide, said) = self.encoded(sound)?;
        let pieces = self.decoded(steps, wide, &said)?;
        Ok(self.vocabulary.spells(&pieces))
    }

    /// What was said in `sound`, from the encoder: how many steps, how wide each is, and the
    /// numbers, which the encoder gives a row for each of its `wide` and a column a step.
    fn encoded(&mut self, sound: Vec<f32>) -> Result<(usize, usize, Vec<f32>), String> {
        let count = sound.len();
        let waveforms = Tensor::from_array(([1, count], sound)).map_err(told)?;
        let lengths = Tensor::from_array(([1_usize], vec![count as i64])).map_err(told)?;
        let pictured = self
            .features
            .run(ort::inputs!["waveforms" => waveforms, "waveforms_lens" => lengths])
            .map_err(told)?;
        let (shape, features) = part::<f32>(&pictured, "features")?;
        let (_, columns) = part::<i64>(&pictured, "features_lens")?;
        let signal = Tensor::from_array((shape.to_vec(), features.to_vec())).map_err(told)?;
        let length = Tensor::from_array(([1_usize], columns.to_vec())).map_err(told)?;
        drop(pictured);
        let encoded = self
            .encoder
            .run(ort::inputs!["audio_signal" => signal, "length" => length])
            .map_err(told)?;
        let (shape, said) = part::<f32>(&encoded, "outputs")?;
        let (_, steps) = part::<i64>(&encoded, "encoded_lengths")?;
        let (Some(&wide), Some(&across)) = (shape.get(1), shape.get(2)) else {
            return Err("the encoder's answer has no shape".to_owned());
        };
        let steps = steps.first().copied().unwrap_or(0).clamp(0, across) as usize;
        Ok((steps, wide as usize, said.to_vec()))
    }

    /// The pieces said over `steps` steps of `said`, each `wide` numbers.
    fn decoded(&mut self, steps: usize, wide: usize, said: &[f32]) -> Result<Vec<usize>, String> {
        let across = said.len().checked_div(wide).unwrap_or(0);
        let mut memories: [Vec<f32>; 2] =
            self.memories.map(|(layers, wide)| vec![0.0; layers * wide]);
        let mut pieces: Vec<usize> = Vec::new();
        let (mut step, mut at_this_step) = (0, 0);
        while step < steps.min(across) {
            let here: Vec<f32> = (0..wide).map(|row| said[row * across + step]).collect();
            let last = pieces.last().copied().unwrap_or(self.vocabulary.blank);
            let [(first_layers, first_wide), (second_layers, second_wide)] = self.memories;
            let answered = self
                .decoder
                .run(ort::inputs![
                    "encoder_outputs" => Tensor::from_array(([1, wide, 1], here)).map_err(told)?,
                    "targets" => Tensor::from_array(([1_usize, 1], vec![last as i32])).map_err(told)?,
                    "target_length" => Tensor::from_array(([1_usize], vec![1_i32])).map_err(told)?,
                    "input_states_1" => Tensor::from_array(([first_layers, 1, first_wide], memories[0].clone())).map_err(told)?,
                    "input_states_2" => Tensor::from_array(([second_layers, 1, second_wide], memories[1].clone())).map_err(told)?,
                ])
                .map_err(told)?;
            let (_, likely) = part::<f32>(&answered, "outputs")?;
            // After the pieces come the lengths: 0 to 4 steps, each at its own place.
            let (pieces_likely, lengths_likely) =
                likely.split_at(likely.len().min(self.vocabulary.len()));
            let piece = likeliest(pieces_likely).unwrap_or(self.vocabulary.blank);
            let length = likeliest(lengths_likely).unwrap_or(0);
            if piece != self.vocabulary.blank {
                memories = [
                    part::<f32>(&answered, "output_states_1")?.1.to_vec(),
                    part::<f32>(&answered, "output_states_2")?.1.to_vec(),
                ];
                pieces.push(piece);
                at_this_step += 1;
            }
            // A piece said with no length is followed by another at the same step, unless
            // the step has had all it may; nothing said always moves on.
            let stays = piece != self.vocabulary.blank && at_this_step < PIECES_A_STEP;
            let moves = if stays { length } else { length.max(1) };
            if moves > 0 {
                step += moves;
                at_this_step = 0;
            }
        }
        Ok(pieces)
    }
}

/// The place of the highest of `scores`. `None` when there are none.
fn likeliest(scores: &[f32]) -> Option<usize> {
    scores
        .iter()
        .enumerate()
        .max_by(|one, other| one.1.total_cmp(other.1))
        .map(|(place, _)| place)
}

/// The part named `name` of what a network answered: its shape and its numbers.
fn part<'answer, T: ort::value::PrimitiveTensorElementType>(
    answered: &'answer ort::session::SessionOutputs<'_>,
    name: &str,
) -> Result<(&'answer [i64], &'answer [T]), String> {
    let (shape, numbers) = answered
        .get(name)
        .ok_or_else(|| format!("the model gave no {name}"))?
        .try_extract_tensor::<T>()
        .map_err(told)?;
    Ok((shape, numbers))
}
