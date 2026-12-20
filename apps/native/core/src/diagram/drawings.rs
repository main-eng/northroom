//! Diagrams made on a thread of their own, so laying out a page or a conversation never waits on
//! Merman. A block asks for its diagram as it is laid out (`drawn`) and shows its source until
//! it is made, a few milliseconds later; then whoever laid it out is drawn again (`redraw_with`)
//! and lays it out again as its diagram (`done` has grown). The newest asked for is made first.
//!
//! Drawings are kept by their source and colours for as long as they are among the last several
//! megabytes made, two generations as code's colours are (`highlight::blocks`), and the shell
//! asks for one's picture by its key (`picture`) when it draws it.

use super::draw::Kept;
use super::{Colours, Drawing, Drawn, SOURCE_MOST_BYTES};
use crate::Relock;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// How many bytes of sources and pictures the newer generation keeps before it becomes the
/// older.
const KEPT_BYTES: usize = 8 << 20;
/// How many diagrams wait to be made at most: past that, the one asked for longest ago is let
/// go, since it was scrolled past.
const WAITING_MOST: usize = 32;
/// Why a diagram past `SOURCE_MOST_BYTES` is not drawn.
pub(super) const TOO_LONG: &str = "Its source is over 256 KB.";
/// Why a diagram Merman stopped on is not drawn.
const STOPPED: &str = "Merman stopped while drawing it.";

/// A diagram by its colours and source.
type Key = (Colours, Arc<str>);
/// What a diagram came to: drawn, or why not.
type Made = Result<Arc<Drawing>, Arc<str>>;

/// How many diagrams have been made since the app started: a layout made with fewer has blocks
/// to lay out again.
pub fn done() -> u64 {
    DONE.load(Ordering::Acquire)
}

/// Has `wake` called, on the drawing thread, each time a diagram is made, so the window is drawn
/// again. Called once at launch.
pub fn redraw_with(wake: fn()) {
    let _ = WAKE.set(wake);
}

/// What `source` drawn in `colours` comes to, as far as it is made; asks for it when it is not.
pub fn drawn(source: &str, colours: Colours) -> Drawn {
    if source.len() > SOURCE_MOST_BYTES {
        return Drawn::Refused(Arc::from(TOO_LONG));
    }
    let key: Key = (colours, Arc::from(source));
    let mut drawings = DRAWINGS.relock();
    if let Some(made) = drawings.found(&key) {
        return match made {
            Ok(drawing) => Drawn::Whole(drawing),
            Err(why) => Drawn::Refused(why),
        };
    }
    drawings.want(key);
    drop(drawings);
    WANTED.notify_one();
    worker();
    Drawn::Waiting
}

/// What `source` drawn in `colours` comes to, waiting while it is made: for a thread that is
/// not the window's, such as the one that draws a file's picture (`super::file_picture`).
pub fn drawn_now(source: &str, colours: Colours) -> Drawn {
    let asked = drawn(source, colours);
    if asked != Drawn::Waiting {
        return asked;
    }
    let key: Key = (colours, Arc::from(source));
    let mut drawings = DRAWINGS.relock();
    loop {
        if let Some(made) = drawings.found(&key) {
            return match made {
                Ok(drawing) => Drawn::Whole(drawing),
                Err(why) => Drawn::Refused(why),
            };
        }
        // Let go while it waited behind newer ones: asked for again.
        let asked = drawings
            .asked
            .as_ref()
            .is_some_and(|asked| asked.contains(&key));
        if !asked && drawings.drawing == 0 {
            drawings.want(key.clone());
            WANTED.notify_one();
        }
        drawings = SETTLED
            .wait(drawings)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
}

/// The drawing named `key` (`Drawing::key`), while it is kept.
pub fn picture(key: u64) -> Option<Arc<Drawing>> {
    let drawings = DRAWINGS.relock();
    let kept = drawings.newer.iter().chain(drawings.older.iter()).flatten();
    kept.filter_map(|(_, made)| made.as_ref().ok())
        .find(|drawing| drawing.key == key)
        .cloned()
}

/// Waits on every diagram asked for to be made: for a check, or a timing, that lays out again
/// once they are.
pub fn settle() {
    let mut drawings = DRAWINGS.relock();
    while !drawings.wanted.is_empty() || drawings.drawing > 0 {
        drawings = SETTLED
            .wait(drawings)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
}

static DRAWINGS: Mutex<Drawings> = Mutex::new(Drawings {
    newer: None,
    older: None,
    newer_bytes: 0,
    wanted: Vec::new(),
    asked: None,
    drawing: 0,
});
static WANTED: Condvar = Condvar::new();
static SETTLED: Condvar = Condvar::new();
static DONE: AtomicU64 = AtomicU64::new(0);
static WAKE: OnceLock<fn()> = OnceLock::new();

/// Diagrams made, and those waiting.
struct Drawings {
    newer: Option<HashMap<Key, Made>>,
    older: Option<HashMap<Key, Made>>,
    newer_bytes: usize,
    /// The newest last.
    wanted: Vec<Key>,
    asked: Option<HashSet<Key>>,
    /// How many are being made this moment.
    drawing: usize,
}

impl Drawings {
    /// What the diagram `key` came to, when it is kept; one found in the older generation is
    /// kept in the newer.
    fn found(&mut self, key: &Key) -> Option<Made> {
        if let Some(made) = self.newer.as_ref().and_then(|newer| newer.get(key)) {
            return Some(made.clone());
        }
        let made = self.older.as_mut()?.remove(key)?;
        self.keep(key.clone(), made.clone());
        Some(made)
    }

    fn keep(&mut self, key: Key, made: Made) {
        let bytes = key.1.len() + made.as_ref().map_or(0, |drawing| drawing.svg.len());
        if self.newer_bytes + bytes > KEPT_BYTES {
            self.older = self.newer.take();
            self.newer_bytes = 0;
        }
        self.newer_bytes += bytes;
        self.newer
            .get_or_insert_with(HashMap::new)
            .insert(key, made);
    }

    fn want(&mut self, key: Key) {
        let asked = self.asked.get_or_insert_with(HashSet::new);
        if !asked.insert(key.clone()) {
            return;
        }
        self.wanted.push(key);
        if self.wanted.len() > WAITING_MOST {
            let let_go = self.wanted.remove(0);
            asked.remove(&let_go);
        }
    }

    /// The diagram asked for last: the one just brought into view, or just written.
    fn next(&mut self) -> Option<Key> {
        let key = self.wanted.pop()?;
        if let Some(asked) = self.asked.as_mut() {
            asked.remove(&key);
        }
        self.drawing += 1;
        Some(key)
    }
}

/// Starts the drawing thread the first time a diagram is wanted.
fn worker() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let spawned = std::thread::Builder::new()
            .name("diagrams".to_owned())
            .spawn(draw_on);
        if let Err(why) = spawned {
            eprintln!("diagram\tno thread draws diagrams: {why}");
        }
    });
}

/// Makes the diagrams asked for, the newest first, and waits for more.
fn draw_on() {
    let mut kept = Kept::new();
    loop {
        let key = {
            let mut drawings = DRAWINGS.relock();
            loop {
                if let Some(next) = drawings.next() {
                    break next;
                }
                drawings = WANTED
                    .wait(drawings)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };
        let made = made(&mut kept, &key);
        {
            let mut drawings = DRAWINGS.relock();
            drawings.keep(key, made);
            drawings.drawing -= 1;
        }
        DONE.fetch_add(1, Ordering::AcqRel);
        SETTLED.notify_all();
        if let Some(wake) = WAKE.get() {
            wake();
        }
    }
}

/// What the diagram `key` comes to. Merman stopping on one source refuses that diagram alone:
/// its drawer is made anew for the next.
fn made(kept: &mut Kept, (colours, source): &Key) -> Made {
    let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let drawer = kept.for_colours(*colours)?;
        drawer.draw(source).map(Arc::new).map_err(Arc::from)
    }));
    drawn.unwrap_or_else(|_| {
        *kept = Kept::new();
        Err(Arc::from(STOPPED))
    })
}
