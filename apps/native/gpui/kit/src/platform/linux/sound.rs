//! Linux's sound, for `crate::sound`, through GStreamer, which the core already reads films
//! with: whichever sound server the person runs, PipeWire, PulseAudio or ALSA alone, its
//! automatic source and sink find it, and its default device.

use crate::sound::{Fill, Listens, Lost, Plays};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app::{AppSink, AppSrc};
use northroom_core::dictation::Unrecorded;
use std::time::{Duration, Instant};

/// How long opening the sound server may take, and then the device, which for a wireless headset is
/// a second or two; and how long a stream waits for its device before it looks whether it is to
/// stop.
const OPENS_WITHIN: gst::ClockTime = gst::ClockTime::from_seconds(10);
const WAIT: gst::ClockTime = gst::ClockTime::from_mseconds(100);
/// How much sound the sink holds and how much it takes at once, in microseconds: as little as
/// plays without a gap, since a film's sound is behind its picture by as much.
const PLAYED_HELD: i64 = 40_000;
const PLAYED_AT_ONCE: i64 = 10_000;
/// How often the sink is looked at for room.
const LOOK: Duration = Duration::from_millis(2);

/// A pipeline that runs, stopped as this goes.
struct Runs(gst::Pipeline);

impl Runs {
    /// The pipeline `words` describe, its sound server open. `None` when there is no server, or
    /// no device: the automatic elements then warn, and stand in for one with silence.
    fn new(words: &str) -> Option<Self> {
        gst::init().ok()?;
        let made = gst::parse::launch(words)
            .inspect_err(|error| eprintln!("sound\t{error}"))
            .ok()?;
        let runs = Self(made.downcast().ok()?);
        Some(runs)
    }

    fn start(&self) -> Option<()> {
        self.0.set_state(gst::State::Ready).ok()?;
        self.0.state(OPENS_WITHIN).0.ok()?;
        if self.said(&[gst::MessageType::Error, gst::MessageType::Warning]) {
            return None;
        }
        self.0.set_state(gst::State::Playing).ok()?;
        Some(())
    }

    /// Whether the pipeline has ended or failed. A warning is neither once it runs: a computer
    /// too busy to take every sample in time gets one.
    fn is_lost(&self) -> bool {
        self.said(&[gst::MessageType::Error, gst::MessageType::Eos])
    }

    /// Whether the pipeline has said one of `these`.
    fn said(&self, these: &[gst::MessageType]) -> bool {
        let said = self.0.bus().and_then(|bus| bus.pop_filtered(these));
        said.is_some()
    }
}

impl Drop for Runs {
    fn drop(&mut self) {
        let _ = self.0.set_state(gst::State::Null);
    }
}

/// The 32-bit floats of `channels` at `rate` that `crate::sound` takes and gives.
fn floats(rate: u32, channels: u32) -> gst::Caps {
    gst::Caps::builder("audio/x-raw")
        .field("format", "F32LE")
        .field("layout", "interleaved")
        .field("rate", rate as i32)
        .field("channels", channels as i32)
        .build()
}

pub struct Microphone {
    heard: AppSink,
    runs: Runs,
    /// What was heard while it opened.
    first: Vec<f32>,
}

impl Microphone {
    /// Hears `source`, a GStreamer element's words. It is open once it has given its first sound:
    /// the server alone is reached before that, and says only then that it has no microphone.
    fn of(source: &str, rate: u32) -> Option<Self> {
        let runs = Runs::new(&format!(
            "{source} ! audioconvert ! audioresample ! appsink name=heard sync=false"
        ))?;
        let heard: AppSink = runs.0.by_name("heard")?.downcast().ok()?;
        heard.set_caps(Some(&floats(rate, 1)));
        runs.start()?;
        let mut microphone = Self {
            heard,
            runs,
            first: Vec::new(),
        };
        let (began, mut first) = (Instant::now(), Vec::new());
        while first.is_empty() {
            microphone.read(&mut first).ok()?;
            if began.elapsed() >= Duration::from(OPENS_WITHIN) {
                return None;
            }
        }
        microphone.first = first;
        Some(microphone)
    }
}

impl Listens for Microphone {
    fn open(rate: u32) -> Result<Self, Unrecorded> {
        Self::of("autoaudiosrc", rate).ok_or(Unrecorded::Missing)
    }

    fn read(&mut self, heard: &mut Vec<f32>) -> Result<(), Lost> {
        if !self.first.is_empty() {
            heard.append(&mut self.first);
            return Ok(());
        }
        let Some(sample) = self.heard.try_pull_sample(WAIT) else {
            return if self.runs.is_lost() || self.heard.is_eos() {
                Err(Lost)
            } else {
                Ok(())
            };
        };
        let buffer = sample.buffer().ok_or(Lost)?;
        let bytes = buffer.map_readable().map_err(|_| Lost)?;
        let (fours, _) = bytes.as_chunks::<4>();
        heard.extend(fours.iter().map(|four| f32::from_le_bytes(*four)));
        Ok(())
    }
}

pub struct Speaker {
    given: AppSrc,
    runs: Runs,
    /// The samples given at once, and as bytes.
    samples: Vec<f32>,
}

impl Speaker {
    /// Plays on `sink`, a GStreamer element's words.
    fn on(sink: &str, rate: u32, channels: u32) -> Option<Self> {
        let runs = Runs::new(&format!(
            "appsrc name=given format=time ! audioconvert ! audioresample ! {sink}"
        ))?;
        // The sink that is found is made as the pipeline starts, and holds a fifth of a second
        // unless it is told otherwise.
        runs.0.connect_deep_element_added(|_, _, element| {
            if element.find_property("buffer-time").is_some() {
                element.set_property("buffer-time", PLAYED_HELD);
                element.set_property("latency-time", PLAYED_AT_ONCE);
            }
        });
        let given: AppSrc = runs.0.by_name("given")?.downcast().ok()?;
        given.set_caps(Some(&floats(rate, channels)));
        runs.start()?;
        let frames = u64::from(rate) * PLAYED_AT_ONCE as u64 / 1_000_000;
        let speaker = Self {
            given,
            runs,
            samples: vec![0.0; frames as usize * channels as usize],
        };
        speaker.begins()?;
        Some(speaker)
    }

    /// Plays a moment of silence. The device is opened for the first sound that reaches it, and
    /// the second waits until it has taken that one: once both are gone it is open.
    fn begins(&self) -> Option<()> {
        self.give().ok()?;
        self.give().ok()?;
        let began = Instant::now();
        while self.is_full() {
            if self.runs.is_lost() || began.elapsed() >= Duration::from(OPENS_WITHIN) {
                return None;
            }
        }
        (!self.runs.is_lost()).then_some(())
    }

    /// Gives the sink the samples held.
    fn give(&self) -> Result<(), Lost> {
        let bytes: Vec<u8> = self
            .samples
            .iter()
            .flat_map(|one| one.to_le_bytes())
            .collect();
        let pushed = self.given.push_buffer(gst::Buffer::from_slice(bytes));
        pushed.map(drop).map_err(|_| Lost)
    }

    /// Whether what was given last is still waiting for the sink to take it, after waiting a
    /// while for it to.
    fn is_full(&self) -> bool {
        let began = Instant::now();
        while self.given.current_level_bytes() > 0 {
            if began.elapsed() >= Duration::from(WAIT) {
                return true;
            }
            std::thread::sleep(LOOK);
        }
        false
    }
}

impl Plays for Speaker {
    fn open(rate: u32, channels: u32) -> Option<Self> {
        Self::on("autoaudiosink sync=false", rate, channels)
    }

    fn write(&mut self, fill: Fill) -> Result<(), Lost> {
        let full = self.is_full();
        if self.runs.is_lost() {
            return Err(Lost);
        }
        if full {
            return Ok(());
        }
        fill(&mut self.samples);
        self.give()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GStreamer's own test sound, in a microphone's place: another rate and two channels.
    #[test]
    fn what_a_source_gives_is_heard_at_the_rate_asked_for() {
        let source = "audiotestsrc is-live=true num-buffers=50 ! audio/x-raw,rate=48000,channels=2";
        let mut microphone = Microphone::of(source, 16_000).expect("opened");
        let mut heard = Vec::new();
        while microphone.read(&mut heard).is_ok() {}
        // Fifty buffers of 1024 frames at 48,000 a second, and what the converter held back.
        assert!((16_500..=17_100).contains(&heard.len()), "{}", heard.len());
        let peak = heard.iter().fold(0.0_f32, |peak, one| peak.max(one.abs()));
        assert!((0.5..=1.0).contains(&peak), "{peak}");
    }

    #[test]
    fn what_plays_is_asked_for_as_the_sink_takes_it() {
        // A sink that keeps time, as a sound card does.
        let mut speaker = Speaker::on("fakeaudiosink", 48_000, 2)
            .or_else(|| Speaker::on("fakesink sync=true", 48_000, 2))
            .expect("opened");
        let mut frames = 0;
        for _ in 0..20 {
            let written = speaker.write(&mut |samples| {
                assert_eq!(samples.len(), 480 * 2);
                frames += samples.len() / 2;
            });
            assert_eq!(written, Ok(()));
        }
        assert!(frames > 0);
    }

    #[test]
    fn a_source_that_fails_does_not_open() {
        assert!(Microphone::of("filesrc location=/no/such/sound ! decodebin", 16_000).is_none());
        assert!(Microphone::of("no-such-element", 16_000).is_none());
        // One whose server answers, and that is found missing only once it runs.
        let missing = "audiotestsrc is-live=true ! identity error-after=1";
        assert!(Microphone::of(missing, 16_000).is_none());
        let missing = "identity error-after=1 ! fakesink sync=true";
        assert!(Speaker::on(missing, 48_000, 2).is_none());
    }
}
