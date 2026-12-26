//! The colours of code blocks in pages and conversations, made on a thread of their own, so
//! that laying out a page or a conversation never waits on a grammar. A block is drawn plain
//! until its colours are made, a few milliseconds after it is first laid out; then whoever laid
//! it out is drawn again (`redraw_with`) and lays it out again in colour (`done` has grown).
//!
//! A block the agent is still writing changes with every piece that comes: its new text is
//! coloured anew, and meanwhile its lines that were whole before keep the colours they had, so
//! only its newest lines are plain for a moment and nothing flickers. Colours are kept by the
//! block's text for as long as they are among the last several megabytes coloured, two
//! generations as the shell keeps its set lines (`kit::text::kept_set`).

use super::{colour, Look, Run};
use crate::Relock;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// How many bytes of blocks' text the newer generation keeps before it becomes the older.
const KEPT_BYTES: usize = 4 << 20;
/// How many blocks wait to be coloured at most: past that, the one asked for longest ago is let
/// go, since it was scrolled past.
const WAITING_MOST: usize = 64;

/// A block by what colours it and its text.
type Key = (Look, &'static str, Arc<str>);

/// What a block's colours are, as far as they are made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Coloured {
    /// All of it, as runs.
    Whole(Arc<Vec<Run>>),
    /// Its lines before byte `until` of its text, which were whole in a text coloured before
    /// it; the rest waits.
    Begun { runs: Vec<Run>, until: usize },
    /// None of it yet.
    Waiting,
    /// It stays plain: it is too long, or its grammar failed.
    Plain,
}

/// How many blocks have been coloured since the app started: a layout made with fewer has
/// blocks to lay out again.
pub fn done() -> u64 {
    DONE.load(Ordering::Acquire)
}

/// Has `wake` called, on the colouring thread, each time a block's colours are made, so the
/// window is drawn again. Called once at launch.
pub fn redraw_with(wake: fn()) {
    let _ = WAKE.set(wake);
}

/// The colours of the block `text` in `language` and `look`, as far as they are made; asks for
/// them when they are not.
pub fn coloured(text: &str, language: &'static str, look: Look) -> Coloured {
    let mut blocks = BLOCKS.relock();
    if let Some(found) = blocks.found(look, language, text) {
        return match found {
            Some(runs) => Coloured::Whole(runs),
            None => Coloured::Plain,
        };
    }
    let begun = blocks.begun(look, language, text);
    blocks.want((look, language, Arc::from(text)));
    drop(blocks);
    WANTED.notify_one();
    worker();
    match begun {
        Some((runs, until)) => Coloured::Begun { runs, until },
        None => Coloured::Waiting,
    }
}

/// The colours of the block `text` in `language` and `look`, made now on this thread when they
/// are not kept, and kept for whoever asks next: for a paired device, which is sent a page's or
/// a conversation's blocks with their colours in one answer (`remote::colours`). `None` when it
/// stays plain.
pub fn now(text: &str, language: &'static str, look: Look) -> Option<Arc<Vec<Run>>> {
    if let Some(found) = BLOCKS.relock().found(look, language, text) {
        return found;
    }
    let runs = colour(text, language, look).map(Arc::new);
    BLOCKS
        .relock()
        .keep((look, language, Arc::from(text)), runs.clone());
    runs
}

/// Waits on every block asked for to be coloured: for a check, or a timing, that lays out again
/// once colours are made.
pub fn settle() {
    let mut blocks = BLOCKS.relock();
    while !blocks.wanted.is_empty() || blocks.colouring > 0 {
        blocks = SETTLED
            .wait(blocks)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
}

static BLOCKS: Mutex<Blocks> = Mutex::new(Blocks {
    newer: None,
    older: None,
    newer_bytes: 0,
    wanted: Vec::new(),
    asked: None,
    colouring: 0,
});
static WANTED: Condvar = Condvar::new();
static SETTLED: Condvar = Condvar::new();
static DONE: AtomicU64 = AtomicU64::new(0);
static WAKE: OnceLock<fn()> = OnceLock::new();

/// Blocks coloured, and those waiting.
struct Blocks {
    newer: Option<HashMap<Key, Option<Arc<Vec<Run>>>>>,
    older: Option<HashMap<Key, Option<Arc<Vec<Run>>>>>,
    newer_bytes: usize,
    /// The newest last.
    wanted: Vec<Key>,
    asked: Option<HashSet<Key>>,
    /// How many are being coloured this moment.
    colouring: usize,
}

impl Blocks {
    /// The colours kept for a block, `Some(None)` for one that stays plain; a block found in the
    /// older generation is kept in the newer.
    fn found(
        &mut self,
        look: Look,
        language: &'static str,
        text: &str,
    ) -> Option<Option<Arc<Vec<Run>>>> {
        let key: Key = (look, language, Arc::from(text));
        if let Some(found) = self.newer.as_ref().and_then(|newer| newer.get(&key)) {
            return Some(found.clone());
        }
        let found = self.older.as_mut()?.remove(&key)?;
        self.keep(key, found.clone());
        Some(found)
    }

    fn keep(&mut self, key: Key, runs: Option<Arc<Vec<Run>>>) {
        if self.newer_bytes + key.2.len() > KEPT_BYTES {
            self.older = self.newer.take();
            self.newer_bytes = 0;
        }
        self.newer_bytes += key.2.len();
        self.newer
            .get_or_insert_with(HashMap::new)
            .insert(key, runs);
    }

    /// The colours of the whole lines `text` begins with that a block coloured before began with
    /// too, in the same language and look: the longest such, and where it ends.
    fn begun(&self, look: Look, language: &'static str, text: &str) -> Option<(Vec<Run>, usize)> {
        let kept = self.newer.iter().chain(self.older.iter()).flatten();
        let alike = kept.filter(|((own_look, own_language, _), runs)| {
            *own_look == look && *own_language == language && runs.is_some()
        });
        let (until, runs) = alike
            .filter_map(|((_, _, before), runs)| {
                Some((whole_lines_shared(before, text), runs.as_ref()?))
            })
            .max_by_key(|(until, _)| *until)?;
        (until > 0).then(|| (runs_until(runs, until), until))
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

    /// The block asked for last: the one just brought into view, or just written.
    fn next(&mut self) -> Option<Key> {
        let key = self.wanted.pop()?;
        if let Some(asked) = self.asked.as_mut() {
            asked.remove(&key);
        }
        self.colouring += 1;
        Some(key)
    }
}

/// How many bytes of whole lines `before` and `now` begin with alike: up to and with the last
/// line break they share.
fn whole_lines_shared(before: &str, now: &str) -> usize {
    let shared = before
        .bytes()
        .zip(now.bytes())
        .take_while(|(one, other)| one == other)
        .count();
    now.as_bytes()[..shared]
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |at| at + 1)
}

/// The runs of the first `until` bytes of the text they colour, `until` at the end of a line.
fn runs_until(runs: &[Run], until: usize) -> Vec<Run> {
    let mut taken = Vec::new();
    let mut length = 0;
    for run in runs {
        if length >= until {
            break;
        }
        taken.push(run.clone());
        length += run.text.len();
    }
    taken
}

/// Starts the colouring thread the first time a block is wanted.
fn worker() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let spawned = std::thread::Builder::new()
            .name("code colours".to_owned())
            .spawn(colour_on);
        if let Err(why) = spawned {
            eprintln!("highlight\tno thread colours code blocks: {why}");
        }
    });
}

/// Colours the blocks asked for, the newest first, and waits for more.
fn colour_on() {
    loop {
        let (look, language, text) = {
            let mut blocks = BLOCKS.relock();
            loop {
                if let Some(next) = blocks.next() {
                    break next;
                }
                blocks = WANTED
                    .wait(blocks)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };
        let runs = crate::contained::contained(|| colour(&text, language, look));
        let runs = runs.flatten().map(Arc::new);
        {
            let mut blocks = BLOCKS.relock();
            blocks.keep((look, language, text), runs);
            blocks.colouring -= 1;
        }
        DONE.fetch_add(1, Ordering::AcqRel);
        SETTLED.notify_all();
        if let Some(wake) = WAKE.get() {
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Run {
        Run {
            text: text.to_owned(),
            color: Some([1, 2, 3, 255]),
            italic: false,
            bold: false,
            underline: false,
            strikethrough: false,
        }
    }

    #[test]
    fn a_block_written_further_keeps_the_colours_of_its_whole_lines() {
        assert_eq!(whole_lines_shared("x\né", "x\nê"), 2);
        assert_eq!(whole_lines_shared("let a;\nlet b", "let a;\nlet bc;\n"), 7);
        assert_eq!(whole_lines_shared("let a", "let ab"), 0);
        assert_eq!(whole_lines_shared("x\ny\n", "x\nz\n"), 2);
        let runs = [run("let a;"), run("\n"), run("let"), run(" b")];
        let texts: Vec<String> = runs_until(&runs, 7)
            .into_iter()
            .map(|run| run.text)
            .collect();
        assert_eq!(texts, ["let a;", "\n"]);
    }

    #[test]
    fn a_block_is_coloured_on_its_own_thread_and_kept_by_its_text() {
        let text = "fn kept_by_its_text() {}\n";
        let before = done();
        assert_eq!(coloured(text, "rust", Look::Dark), Coloured::Waiting);
        settle();
        assert!(done() > before);
        let whole = coloured(text, "rust", Look::Dark);
        let Coloured::Whole(runs) = whole else {
            panic!("coloured: {whole:?}");
        };
        assert_eq!(runs.first().map(|run| run.text.as_str()), Some("fn"));
        // Written further, its first line keeps its colours while the rest waits.
        let further = coloured("fn kept_by_its_text() {}\nfn more", "rust", Look::Dark);
        let Coloured::Begun { runs, until } = further else {
            panic!("begun: {further:?}");
        };
        assert_eq!(until, text.len());
        assert_eq!(runs.first().map(|run| run.text.as_str()), Some("fn"));
    }
}
