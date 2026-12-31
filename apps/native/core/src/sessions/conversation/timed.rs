//! Times reading and laying out a real conversation, the core's work only. It is not one of
//! the ordinary checks: it runs when asked for, on a log the bridge kept.
//!
//! `NR_TIMED_LOG=<…/agents/conversations/<id>.jsonl> cargo test --release --lib timed -- --ignored --nocapture`

use super::screen::opened;
use super::view::{Unfolded, View};
use crate::diagram::Colours;
use crate::highlight::{Look, Palette};
use crate::sessions::conversation::layout::{lay_out, Looks};
use crate::sessions::history::{Part, Reading};
use crate::terminal::files::Files;
use crate::text::typeset::measure;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The view timed: as wide and as tall as a conversation's column in an ordinary window.
const ROOM: (f64, f64) = (720.0, 700.0);
/// How many frames are scrolled, and how far each moves.
const FRAMES: usize = 400;
const MOVED: f64 = 160.0;

/// How many of the parts that took longest to lay out are named.
const SLOWEST: usize = 6;

/// Code coloured and diagrams drawn as the dark theme shows them, on their muted ground.
fn looks() -> Option<Looks> {
    let ground = [0x18, 0x1E, 0x1A];
    let diagrams = Colours {
        look: Look::Dark,
        ground,
        surface: [0x10, 0x14, 0x11],
        ink: [0xE6, 0xEA, 0xE7],
        muted: [0x9A, 0xA0, 0x9C],
        data: std::array::from_fn(|index| {
            crate::sheets::chart::data_colour(index, crate::theme::Mode::Dark, ground)
        }),
        faces: 0,
        narrow: false,
    };
    Some(Looks {
        palette: Palette {
            look: Look::Dark,
            ground,
        },
        diagrams,
    })
}

/// What kind of part `part` is and how much it holds.
fn sized(part: &Part) -> String {
    match part {
        Part::You { text, .. } => format!("you said {} letters", text.len()),
        Part::Said { text } => format!("it said {} letters", text.len()),
        Part::Did { steps } => format!("it did {} steps", steps.len()),
        Part::Agents { agents } => format!("it started {} agents", agents.len()),
    }
}

fn milliseconds(took: Duration) -> f64 {
    took.as_secs_f64() * 1000.0
}

/// How long `work` takes, with what it gives.
fn timed<T>(work: impl FnOnce() -> T) -> (f64, T) {
    let began = Instant::now();
    let done = work();
    (milliseconds(began.elapsed()), done)
}

#[test]
#[ignore = "times a real log; run with NR_TIMED_LOG set to a log the bridge kept"]
fn a_real_conversation_is_read_and_laid_out() {
    let log = PathBuf::from(std::env::var_os("NR_TIMED_LOG").expect("NR_TIMED_LOG"));
    let conversation = log.file_stem().expect("a name").to_string_lossy();
    let keeps_in = log.parent().and_then(|folder| folder.parent());
    let megabytes = log.metadata().expect("the log").len() as f64 / 1e6;
    let mut reading = Reading::bridged(keeps_in.expect("a folder"), &conversation).expect("it");

    let (read, ()) = timed(|| reading.catch_up());
    let (again, ()) = timed(|| reading.catch_up());
    let parts = reading.parts().len();
    let steps = |part: &Part| match part {
        Part::Did { steps } => steps.len(),
        _ => 0,
    };
    let stepped: usize = reading.parts().iter().map(steps).sum();
    let holding: Vec<(usize, usize)> = (0..parts)
        .flat_map(|part| reading.holding(part).map(move |step| (part, step)))
        .collect();
    let held: usize = holding
        .iter()
        .filter_map(|(part, step)| reading.held_by(*part, *step))
        .map(|held| held.len())
        .sum();
    println!(
        "log {megabytes:.1} MB: read in {read:.1} ms, read again with nothing new in {again:.3} ms"
    );
    println!(
        "{parts} parts, {stepped} steps, {} of them hold {:.1} MB",
        holding.len(),
        held as f64 / 1e6
    );

    let mut laid = 0_usize;
    let mut slowest: Vec<(f64, String)> = Vec::new();
    let mut lay = |at: usize, part: &Part, unfolded: Unfolded| {
        laid += 1;
        let opened = opened(
            reading.log(),
            at,
            unfolded,
            (None, None),
            (looks(), &BTreeSet::new(), &Files::default()),
        );
        let (took, laid) = timed(|| lay_out(part, &opened, ROOM.0, "en", &mut measure));
        slowest.push((took, format!("part {at}: {}", sized(part))));
        laid
    };
    let mut view = View::default();
    view.colour(looks(), crate::diagram::made());
    let (first, offset) = timed(|| view.show(reading.parts(), ROOM, 0.0, &mut lay).offset);
    let (settled, ()) = timed(crate::highlight::blocks::settle);
    // Scrolled through once as blocks come into view, plain until their colours are made, then
    // again with every block coloured.
    let (plainly, top) = scrolled(
        &mut view,
        &mut |view, wanted| view.show(reading.parts(), ROOM, wanted, &mut lay).offset,
        offset,
    );
    crate::highlight::blocks::settle();
    view.colour(looks(), crate::diagram::made());
    let (coloured, top) = scrolled(
        &mut view,
        &mut |view, wanted| view.show(reading.parts(), ROOM, wanted, &mut lay).offset,
        top,
    );
    let (still, _) = timed(|| view.show(reading.parts(), ROOM, top, &mut lay).offset);
    slowest.sort_by(|one, other| other.0.total_cmp(&one.0));
    for (took, what) in slowest.iter().take(SLOWEST) {
        println!("  {took:.2} ms to lay out {what}");
    }
    println!(
        "first shown in {first:.2} ms, the colours of the code it shows made {settled:.1} ms \
         later off the thread that draws; {FRAMES} frames scrolled up as code is coloured: \
         {plainly}; and down again in colour: {coloured}; a frame with nothing moved \
         {still:.4} ms; {laid} parts laid out"
    );
}

/// Times `FRAMES` frames of `view` scrolled `MOVED` a frame from `from`, up the conversation
/// and, from its top, down it again (`show` gives where the view is): their worst and mean, and
/// where the view ended.
fn scrolled(
    view: &mut View,
    show: &mut dyn FnMut(&mut View, f64) -> f64,
    from: f64,
) -> (String, f64) {
    let down = from <= 0.0;
    let mut wanted = from;
    let mut frames = Vec::with_capacity(FRAMES);
    for _ in 0..FRAMES {
        wanted = if down {
            wanted + MOVED
        } else {
            (wanted - MOVED).max(0.0)
        };
        let (took, offset) = timed(|| show(view, wanted));
        wanted = offset;
        frames.push(took);
    }
    let worst = frames.iter().copied().fold(0.0, f64::max);
    let mean = frames.iter().sum::<f64>() / FRAMES as f64;
    (format!("worst {worst:.2} ms, mean {mean:.3} ms"), wanted)
}

/// Lays out every part of `reading` with every step open, and waits on the colours of the code
/// that asks for, so what is timed after is laid out in colour.
fn colour_all(reading: &Reading) {
    for (at, part) in reading.parts().iter().enumerate() {
        let steps: std::collections::BTreeSet<usize> = reading.holding(at).collect();
        let unfolded = Unfolded {
            listed: true,
            steps: &steps,
        };
        let opened = opened(
            reading.log(),
            at,
            unfolded,
            (None, None),
            (looks(), &BTreeSet::new(), &Files::default()),
        );
        lay_out(part, &opened, ROOM.0, "en", &mut measure);
    }
    crate::highlight::blocks::settle();
}

/// Sets every line of the words `marks` draw, as a shell sets them to draw them.
fn set_all(marks: &[(crate::board::card::Mark, crate::board::Frame)]) -> usize {
    use crate::board::card::Mark;
    use crate::text::typeset::{set, stretches};
    marks
        .iter()
        .filter_map(|(mark, _)| match mark {
            Mark::Words(words) | Mark::PageWords(words) => Some(words),
            _ => None,
        })
        .map(|words| set(&stretches(&words.runs), words.width, words.wraps, 0).len())
        .sum()
}

#[test]
#[ignore = "times a real log; run with NR_TIMED_LOG set to a log the bridge kept"]
fn every_step_of_a_real_conversation_is_opened() {
    let log = PathBuf::from(std::env::var_os("NR_TIMED_LOG").expect("NR_TIMED_LOG"));
    let conversation = log.file_stem().expect("a name").to_string_lossy();
    let keeps_in = log.parent().and_then(|folder| folder.parent());
    let mut reading = Reading::bridged(keeps_in.expect("a folder"), &conversation).expect("it");
    reading.catch_up();
    colour_all(&reading);
    // Each part as the person sees it once they open it and every step in it.
    let mut times: Vec<(f64, f64, usize, String)> = Vec::new();
    for (at, part) in reading.parts().iter().enumerate() {
        let steps: std::collections::BTreeSet<usize> = reading.holding(at).collect();
        let unfolded = Unfolded {
            listed: true,
            steps: &steps,
        };
        let opened = opened(
            reading.log(),
            at,
            unfolded,
            (None, None),
            (looks(), &BTreeSet::new(), &Files::default()),
        );
        let (laid_in, laid) = timed(|| lay_out(part, &opened, ROOM.0, "en", &mut measure));
        let (drawn_in, lines) = timed(|| set_all(&laid.marks));
        times.push((
            laid_in,
            drawn_in,
            lines,
            format!("part {at}: {}", sized(part)),
        ));
    }
    let laid: f64 = times.iter().map(|time| time.0).sum();
    let drawn: f64 = times.iter().map(|time| time.1).sum();
    times.sort_by(|one, other| (other.0 + other.1).total_cmp(&(one.0 + one.1)));
    for (laid_in, drawn_in, lines, what) in times.iter().take(SLOWEST) {
        println!("  {what} ({lines} lines): laid out in {laid_in:.2} ms, set to draw in {drawn_in:.2} ms");
    }
    println!(
        "{} parts with every step open: laid out in {laid:.1} ms, set to draw in {drawn:.1} ms",
        times.len()
    );
}
