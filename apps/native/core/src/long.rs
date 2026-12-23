//! Text too large to hold: a file read a piece at a time (ADR-0031). A counting thread reads
//! the file once from its start, a buffer at a time, and keeps where a row starts at every
//! `STRIDE` bytes (`Mark`), so any row is found by reading one stride however far down it is.
//! A reading thread reads the rows a view asks for and some on each side, and holds only those.
//! Memory is a few megabytes whatever the file's size. The window's own thread reads at most a
//! stride (`row_at`), and waits `PATIENCE` for rows, never for the count.
//!
//! What a row is belongs to a `Kind`: a line of text (`lines`) or a record of delimited text
//! (`records`). Both begin afresh at a row's start, which is what lets a mark be read from.
//!
//! A long file is only read. Changing one byte near its start would write all of it again.

pub mod ffi;
pub mod lines;
pub mod records;
pub mod words;

use crate::Relock;
use std::fs::File;
use std::io;
use std::ops::{ControlFlow, Range};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How many bytes apart the places kept are, and so the most read to find a row.
const STRIDE: u64 = 64 * 1024;
/// The bytes read at a time while the file is counted, and while a row is looked for.
const COUNTED_BYTES: usize = 1024 * 1024;
const SOUGHT_BYTES: usize = 64 * 1024;
/// The most bytes read of one row. A row with more (a quote never closed makes a row of the rest
/// of its file) shows what these say. It is more than a stride, so the next row has a mark.
const ROW_MOST: u64 = 1024 * 1024;
/// Rows read past the ones asked for on each side, so a scroll meets rows already read, and
/// the most bytes they may come to, for a file of very long rows.
const ROWS_AROUND: u64 = 400;
const BYTES_AROUND: u64 = 2 * 1024 * 1024;
/// How long the window waits for rows not read yet before it draws without them: long enough
/// for a disk of the computer's own, and less than a frame.
const PATIENCE: Duration = Duration::from_millis(4);
/// How often the count so far is told while the file is counted.
const TOLD_EVERY: Duration = Duration::from_millis(100);
/// The most bytes copied at once.
pub const COPIED_MOST: u64 = 64 * 1024 * 1024;
/// The bytes compared at each end of what was read, to tell a file that only grew.
const COMPARED_BYTES: usize = 4 * 1024;
const BYTE_ORDER_MARK: &[u8] = b"\xef\xbb\xbf";

/// What the rows of a file are.
pub trait Kind: Copy + PartialEq + Send + Sync + 'static {
    type Scan: Scan;
    type Row: Send + Sync + 'static;

    /// A scan that begins at the start of a row, adding to `tally`.
    fn scan(&self, tally: <Self::Scan as Scan>::Tally) -> Self::Scan;

    /// The row at `bytes` of the file, of which `held` are read: all of them, or the first
    /// `ROW_MOST`.
    fn row(&self, bytes: Range<u64>, held: &[u8]) -> Self::Row;
}

/// Finds where rows start in bytes read one after another.
pub trait Scan {
    /// What is counted of all rows.
    type Tally: Clone + Default + Send + 'static;

    /// Reads `bytes`, which stand at `at` in the file, and tells `found` where each row starts
    /// after the one the scan began in, until it breaks. Returns how many bytes were taken:
    /// all, but for a character `bytes` end inside of when they are not the file's `last`.
    fn take(
        &mut self,
        at: u64,
        bytes: &[u8],
        last: bool,
        found: impl FnMut(u64) -> ControlFlow<()>,
    ) -> usize;

    /// Ends the file's last row. False when there is none.
    fn finish(&mut self) -> bool;

    fn tally(&self) -> &Self::Tally;
}

/// Where a row starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mark {
    row: u64,
    at: u64,
}

/// What is counted of a file so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Count<Tally> {
    /// The rows known, all of which can be read.
    pub rows: u64,
    pub tally: Tally,
    /// The whole file is counted.
    pub whole: bool,
}

/// Rows read, from row `first` on.
#[derive(Debug)]
pub struct Rows<Row> {
    pub first: u64,
    pub rows: Vec<Row>,
    /// The rows these were read for: more than they are where the rows around the ones asked for
    /// came to too many bytes.
    sought: Range<u64>,
}

impl<Row> Rows<Row> {
    fn range(&self) -> Range<u64> {
        self.first..self.first + self.rows.len() as u64
    }

    fn covers(&self, asked: &Range<u64>) -> bool {
        holds_all(&self.range(), asked)
    }

    /// Row `row`, when it is among these.
    pub fn get(&self, row: u64) -> Option<&Row> {
        let index = usize::try_from(row.checked_sub(self.first)?).ok()?;
        self.rows.get(index)
    }
}

fn holds_all(held: &Range<u64>, asked: &Range<u64>) -> bool {
    asked.is_empty() || (held.start <= asked.start && asked.end <= held.end)
}

/// The rows to read: the ones asked for, and more on each side of them.
struct Wanted {
    asked: Range<u64>,
    around: Range<u64>,
}

type TallyOf<K> = <<K as Kind>::Scan as Scan>::Tally;

/// What the two threads and the views share.
struct State<K: Kind> {
    marks: Vec<Mark>,
    count: Count<TallyOf<K>>,
    seen: Seen,
    /// The rows to read next.
    wanted: Option<Wanted>,
    /// The rows asked for that are being read.
    reading: Option<Range<u64>>,
    read: Arc<Rows<K::Row>>,
    /// No view has the file open: both threads end.
    closed: bool,
}

struct Shared<K: Kind> {
    file: File,
    kind: K,
    /// The bytes of the file read. What is written after them comes with the next version.
    length: u64,
    state: Mutex<State<K>>,
    changed: Condvar,
}

/// A file read a piece at a time. Its threads end when the last holder lets it go.
pub struct Long<K: Kind> {
    shared: Arc<Shared<K>>,
    /// The same for every reading of one file while it only grows.
    origin: Arc<()>,
}

impl<K: Kind> Drop for Long<K> {
    fn drop(&mut self) {
        self.shared.state.relock().closed = true;
        self.shared.changed.notify_all();
    }
}

/// Where a count begins: the marks it goes on from and what they counted.
struct Begun<K: Kind> {
    seen: Seen,
    marks: Vec<Mark>,
    tally: TallyOf<K>,
    /// The rows known before, which stay known while the count catches up.
    rows: u64,
    origin: Arc<()>,
}

impl<K: Kind> Long<K> {
    /// Opens the file at `path` and starts to count its rows.
    pub fn open(path: &Path, kind: K) -> io::Result<Self> {
        let file = File::open(path)?;
        let mut head = vec![0; COMPARED_BYTES];
        let read = read_at(&file, 0, &mut head)?;
        head.truncate(read);
        let at = if head.starts_with(BYTE_ORDER_MARK) {
            BYTE_ORDER_MARK.len() as u64
        } else {
            0
        };
        let begun = Begun {
            seen: Seen {
                head,
                ..Seen::default()
            },
            marks: vec![Mark { row: 0, at }],
            tally: TallyOf::<K>::default(),
            rows: 0,
            origin: Arc::new(()),
        };
        Self::begin(file, kind, begun)
    }

    /// The file at `path` opened again after it changed. When it only grew, as a log does, the
    /// count goes on from where this one is, and every row known stays known.
    pub fn followed(&self, path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        if !self.shared.grew_into(&file)? {
            return Self::open(path, self.shared.kind);
        }
        if file.metadata()?.len() == self.shared.length {
            // Written over in place: each byte is where it was, and any row may begin elsewhere.
            return self.by(path, self.shared.kind);
        }
        let state = self.shared.state.relock();
        let begun = Begun {
            seen: state.seen.clone(),
            marks: state.marks.clone(),
            tally: state.count.tally.clone(),
            // The last row may have gone on since.
            rows: state.count.rows.saturating_sub(1),
            origin: Arc::clone(&self.origin),
        };
        drop(state);
        Self::begin(file, self.shared.kind, begun)
    }

    /// The same bytes with their rows found by `kind` (text in a view of another width).
    pub fn by(&self, path: &Path, kind: K) -> io::Result<Self> {
        let mut long = Self::open(path, kind)?;
        long.origin = Arc::clone(&self.origin);
        Ok(long)
    }

    fn begin(file: File, kind: K, begun: Begun<K>) -> io::Result<Self> {
        let length = file.metadata()?.len();
        let shared = Arc::new(Shared {
            file,
            kind,
            length,
            state: Mutex::new(State {
                marks: begun.marks,
                seen: begun.seen,
                count: Count {
                    rows: begun.rows,
                    tally: begun.tally,
                    whole: false,
                },
                wanted: None,
                reading: None,
                read: Arc::new(Rows {
                    first: 0,
                    rows: Vec::new(),
                    sought: 0..0,
                }),
                closed: false,
            }),
            changed: Condvar::new(),
        });
        // Made before the threads start, so that they end if the second one does not start.
        let long = Self {
            shared: Arc::clone(&shared),
            origin: begun.origin,
        };
        let counted = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("long-count".to_owned())
            .spawn(move || counted.count_rows())?;
        std::thread::Builder::new()
            .name("long-read".to_owned())
            .spawn(move || shared.read_on())?;
        Ok(long)
    }

    pub fn kind(&self) -> K {
        self.shared.kind
    }

    /// The file's length in bytes.
    pub fn length(&self) -> u64 {
        self.shared.length
    }

    /// Whether a place in `other` is the same place here: they read one file, which has at most
    /// grown between the two.
    pub fn continues(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.origin, &other.origin)
    }

    /// What is counted so far. A view opens on the file's first rows: this waits a moment for
    /// them.
    pub fn count(&self) -> Count<TallyOf<K>> {
        let ready = |state: &State<K>| state.count.rows > 0 || state.count.whole;
        self.shared.wait_for(PATIENCE, ready).count.clone()
    }

    /// The row that holds byte `at` of the file; `None` until the count has passed it. It reads
    /// up to a stride of the file on the calling thread.
    pub fn row_at(&self, at: u64) -> Option<u64> {
        self.shared.row_at(at)
    }

    /// The rows read that hold `asked`, or as many of them as are read yet: this waits a moment
    /// and no longer. `is_reading` says whether to ask again.
    pub fn rows(&self, asked: Range<u64>) -> Arc<Rows<K::Row>> {
        let mut state = self.shared.state.relock();
        let known = state.count.rows;
        let asked = asked.start.min(known)..asked.end.min(known);
        let around = self.shared.rows_around(known);
        // Half the rows around are read again before the view reaches the last of them.
        let near = asked.start.saturating_sub(around / 2)..(asked.end + around / 2).min(known);
        let reading = state.reading.as_ref();
        let comes = reading.is_some_and(|reading| holds_all(reading, &asked));
        if !comes && !(state.read.covers(&asked) && holds_all(&state.read.sought, &near)) {
            let around = asked.start.saturating_sub(around)..(asked.end + around).min(known);
            state.wanted = Some(Wanted {
                asked: asked.clone(),
                around,
            });
            self.shared.changed.notify_all();
        }
        if !state.read.covers(&asked) {
            drop(state);
            let there = |state: &State<K>| state.read.covers(&asked);
            state = self.shared.wait_for(PATIENCE, there);
        }
        Arc::clone(&state.read)
    }

    /// The rows `asked`, read on the calling thread, however long that takes: for a paired
    /// device, which asks for each piece once.
    pub fn rows_now(&self, asked: Range<u64>) -> Vec<K::Row> {
        self.shared.read_rows(asked)
    }

    /// Whether rows asked for are still being read.
    pub fn is_reading(&self) -> bool {
        let state = self.shared.state.relock();
        state.reading.is_some() || state.wanted.is_some()
    }

    /// Row `row` read by itself, as `read` makes it of its bytes; `None` when there is none.
    /// It reads the file on the calling thread.
    pub fn row_by<T>(&self, row: u64, read: impl FnOnce(&K, &[u8]) -> T) -> Option<T> {
        let place = self.shared.places(row..row + 1).into_iter().next()?;
        let held = self.shared.bytes(&place);
        Some(read(&self.shared.kind, &held))
    }

    /// What the bytes `range` of the file say, `None` when they are more than `COPIED_MOST`. It
    /// reads the file on the calling thread.
    pub fn text(&self, range: Range<u64>) -> Option<String> {
        if range.end.saturating_sub(range.start) > COPIED_MOST {
            return None;
        }
        Some(words::text(&self.shared.bytes(&range)))
    }

    /// Waits until the whole file is counted, or `patience` has passed.
    pub fn wait_whole(&self, patience: Duration) -> Count<TallyOf<K>> {
        let whole = |state: &State<K>| state.count.whole;
        self.shared.wait_for(patience, whole).count.clone()
    }
}

impl<K: Kind> Shared<K> {
    /// The state once `ready` says so, or as it is when `patience` has passed.
    fn wait_for(
        &self,
        patience: Duration,
        ready: impl Fn(&State<K>) -> bool,
    ) -> MutexGuard<'_, State<K>> {
        self.changed
            .wait_timeout_while(self.state.relock(), patience, |state| !ready(state))
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }

    /// Whether `file` is this file, as it was or with more written after its end: the same file
    /// on the disk, no shorter, holding what was read of this one at its start and where the count is.
    fn grew_into(&self, file: &File) -> io::Result<bool> {
        if file.metadata()?.len() < self.length || !is_same_file(&self.file, file)? {
            return Ok(false);
        }
        let seen = self.state.relock().seen.clone();
        Ok(holds(file, 0, &seen.head)? && holds(file, seen.tail_at, &seen.tail)?)
    }

    // MARK: Counting

    /// The counting thread: reads the file from the last mark to its end.
    fn count_rows(&self) {
        let (from, tally) = {
            let state = self.state.relock();
            (
                state.marks[state.marks.len() - 1],
                state.count.tally.clone(),
            )
        };
        let mut scan = self.kind.scan(tally);
        let mut passed = Passed::from(from);
        let mut buffer = vec![0; COUNTED_BYTES];
        let mut at = from.at;
        let mut told: Option<Instant> = None;
        while at < self.length {
            let (held, last) = self.read_whole(at, &mut buffer);
            let taken = scan.take(at, &buffer[..held], last, |start| passed.pass(start));
            let tells = told.is_none_or(|told| told.elapsed() >= TOLD_EVERY);
            let tally = tells.then(|| scan.tally().clone());
            if self
                .keep(&mut passed, at, &buffer[..taken], tally)
                .is_break()
            {
                return;
            }
            if tells {
                self.tell();
                told = Some(Instant::now());
            }
            // The file was cut short since it was opened: its next version says how.
            if held == 0 {
                break;
            }
            at += taken as u64;
        }
        let rows = passed.row + u64::from(scan.finish());
        {
            let mut state = self.state.relock();
            state.count = Count {
                rows,
                tally: scan.tally().clone(),
                whole: true,
            };
        }
        self.tell();
    }

    /// Keeps what counting `bytes`, which stand at `at`, passed, and `tally` when the count is
    /// to be told. Breaks once the file is closed.
    fn keep(
        &self,
        passed: &mut Passed,
        at: u64,
        bytes: &[u8],
        tally: Option<TallyOf<K>>,
    ) -> ControlFlow<()> {
        let mut state = self.state.relock();
        if state.closed {
            return ControlFlow::Break(());
        }
        state.marks.append(&mut passed.marks);
        state.seen.take(at, bytes);
        if let Some(tally) = tally {
            state.count.rows = state.count.rows.max(passed.row);
            state.count.tally = tally;
        }
        ControlFlow::Continue(())
    }

    /// Tells whoever waits here, and the window, that the count went on.
    fn tell(&self) {
        self.changed.notify_all();
        crate::notify_changed();
    }

    /// Fills `buffer` with the bytes at `at`, no further than the file's length when it was
    /// opened. Returns how many were read, and whether nothing comes after them: the file ends
    /// there, or has been cut short since.
    fn read_whole(&self, at: u64, buffer: &mut [u8]) -> (usize, bool) {
        let left = usize::try_from(self.length.saturating_sub(at)).unwrap_or(usize::MAX);
        let most = buffer.len().min(left);
        let read = read_at(&self.file, at, &mut buffer[..most]).unwrap_or_else(|error| {
            eprintln!("a long file was not read at byte {at}: {error}");
            0
        });
        (read, read < buffer.len() || read == left)
    }

    // MARK: Reading rows

    /// How many rows are read past the ones asked for, on each side, in a file of `known` rows.
    fn rows_around(&self, known: u64) -> u64 {
        let row_bytes = (self.length / known.max(1)).max(1);
        ROWS_AROUND.min(BYTES_AROUND / row_bytes)
    }

    /// The reading thread: reads the rows last asked for, until no view has the file open.
    fn read_on(&self) {
        while let Some(wanted) = self.next_asked() {
            let rows = self.read_around(wanted);
            let mut state = self.state.relock();
            state.read = Arc::new(rows);
            state.reading = None;
            drop(state);
            // The window too: it may have drawn just before without them.
            self.tell();
        }
    }

    /// Reads the rows asked for, and of those around them the nearest that come to no more than
    /// `BYTES_AROUND` on each side.
    fn read_around(&self, Wanted { asked, around }: Wanted) -> Rows<K::Row> {
        let places = self.places(around.clone());
        let index = |row: u64| {
            let index = usize::try_from(row - around.start).unwrap_or(usize::MAX);
            index.min(places.len())
        };
        let (start, end) = (index(asked.start), index(asked.end));
        let above = near_enough(places[..start].iter().rev());
        let below = near_enough(places[end..].iter());
        let first = start - above;
        Rows {
            first: around.start + first as u64,
            rows: self.rows_at(&places[first..end + below]),
            sought: around,
        }
    }

    fn read_rows(&self, asked: Range<u64>) -> Vec<K::Row> {
        self.rows_at(&self.places(asked))
    }

    fn rows_at(&self, places: &[Range<u64>]) -> Vec<K::Row> {
        places
            .iter()
            .map(|place| self.kind.row(place.clone(), &self.bytes(place)))
            .collect()
    }

    /// Waits for rows to be asked for; `None` once the file is closed.
    fn next_asked(&self) -> Option<Wanted> {
        let idle = |state: &mut State<K>| state.wanted.is_none() && !state.closed;
        let mut state = self
            .changed
            .wait_while(self.state.relock(), idle)
            .unwrap_or_else(PoisonError::into_inner);
        if state.closed {
            return None;
        }
        let wanted = state.wanted.take();
        state.reading = wanted.as_ref().map(|wanted| wanted.asked.clone());
        wanted
    }

    /// The last mark at or before row `row`.
    fn mark_before(&self, row: u64) -> Mark {
        let state = self.state.relock();
        let after = state.marks.partition_point(|mark| mark.row <= row);
        state.marks[after.saturating_sub(1)]
    }

    fn row_at(&self, at: u64) -> Option<u64> {
        let mark = {
            let state = self.state.relock();
            if !state.count.whole && state.seen.end() <= at {
                return None;
            }
            let after = state.marks.partition_point(|mark| mark.at <= at);
            state.marks[after.saturating_sub(1)]
        };
        let mut row = mark.row;
        let mut scan = self.kind.scan(TallyOf::<K>::default());
        let mut buffer = vec![0; SOUGHT_BYTES];
        let mut read = mark.at;
        while read <= at {
            let (held, last) = self.read_whole(read, &mut buffer);
            read += scan.take(read, &buffer[..held], last, |start| {
                if start > at {
                    return ControlFlow::Break(());
                }
                row += 1;
                ControlFlow::Continue(())
            }) as u64;
            if last {
                break;
            }
        }
        Some(row)
    }

    /// The mark at row `row` itself.
    fn mark_at(&self, row: u64) -> Option<Mark> {
        Some(self.mark_before(row)).filter(|mark| mark.row == row)
    }

    /// The bytes of rows `asked`, from the first on: fewer where the file ends, and none past a
    /// row too long to read whole until the count has passed it.
    fn places(&self, asked: Range<u64>) -> Vec<Range<u64>> {
        let mut found = Found {
            places: Vec::new(),
            next: self.mark_before(asked.start),
            asked,
        };
        while !found.whole() {
            match self.find_from(&mut found) {
                Some(mark) => found.next = mark,
                None => break,
            }
        }
        found.places
    }

    /// Adds to `found` the rows that follow its next one, up to a row too long to read whole.
    /// Returns the mark after that row, when there is one and the count has passed it.
    fn find_from(&self, found: &mut Found) -> Option<Mark> {
        let mut scan = self.kind.scan(TallyOf::<K>::default());
        let mut buffer = vec![0; SOUGHT_BYTES];
        let mut at = found.next.at;
        while !found.whole() && at < self.length {
            let (held, last) = self.read_whole(at, &mut buffer);
            if held == 0 {
                return None;
            }
            at += scan.take(at, &buffer[..held], last, |next| {
                found.pass(next);
                found.flow()
            }) as u64;
            if !found.whole() && at - found.next.at > ROW_MOST {
                // What is read of the row stands for it, and the next is found by its mark.
                found.pass(at);
                return self.mark_at(found.next.row);
            }
        }
        if !found.whole() && scan.finish() {
            found.pass(self.length);
        }
        None
    }

    /// The bytes at `place`, no more than `ROW_MOST` of a row or `COPIED_MOST` of a copy.
    fn bytes(&self, place: &Range<u64>) -> Vec<u8> {
        let length = place.end - place.start;
        let mut held = vec![0; usize::try_from(length.min(COPIED_MOST)).unwrap_or(0)];
        let (read, _) = self.read_whole(place.start, &mut held);
        held.truncate(read);
        held
    }
}

/// How many of the rows at `places`, in turn, come to no more than `BYTES_AROUND`.
fn near_enough<'a>(places: impl Iterator<Item = &'a Range<u64>>) -> usize {
    let mut bytes = 0;
    places
        .take_while(|place| {
            bytes += place.end - place.start;
            bytes <= BYTES_AROUND
        })
        .count()
}

/// The rows of a file found so far of those asked for.
struct Found {
    asked: Range<u64>,
    places: Vec<Range<u64>>,
    /// Where the row after the last one found starts.
    next: Mark,
}

impl Found {
    /// Whether every row asked for is found.
    fn whole(&self) -> bool {
        self.next.row >= self.asked.end
    }

    /// Whether to look on.
    fn flow(&self) -> ControlFlow<()> {
        if self.whole() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }

    /// Passes the row that ends at `end`.
    fn pass(&mut self, end: u64) {
        if self.next.row >= self.asked.start {
            self.places.push(self.next.at..end);
        }
        self.next = Mark {
            row: self.next.row + 1,
            at: end,
        };
    }
}

/// What the count passes: each row's start in turn.
struct Passed {
    row: u64,
    /// The stride the last mark is in.
    stride: u64,
    /// The marks not kept yet.
    marks: Vec<Mark>,
}

impl Passed {
    fn from(mark: Mark) -> Self {
        Self {
            row: mark.row,
            stride: mark.at / STRIDE,
            marks: Vec::new(),
        }
    }

    /// Passes the row that ends where the next one starts, at `start`.
    fn pass(&mut self, start: u64) -> ControlFlow<()> {
        self.row += 1;
        if start / STRIDE > self.stride {
            self.stride = start / STRIDE;
            self.marks.push(Mark {
                row: self.row,
                at: start,
            });
        }
        ControlFlow::Continue(())
    }
}

/// What was read at the start of a file and where its count is, to tell one that only grew.
#[derive(Clone, Debug, Default)]
struct Seen {
    head: Vec<u8>,
    tail_at: u64,
    tail: Vec<u8>,
}

impl Seen {
    /// The byte the count has come to.
    fn end(&self) -> u64 {
        self.tail_at + self.tail.len() as u64
    }

    /// Takes `bytes`, the last read, which stand at `at`.
    fn take(&mut self, at: u64, bytes: &[u8]) {
        let cut = bytes.len().saturating_sub(COMPARED_BYTES);
        self.tail_at = at + cut as u64;
        self.tail = bytes[cut..].to_vec();
    }
}

/// Whether `file` holds `bytes` at `at`.
fn holds(file: &File, at: u64, bytes: &[u8]) -> io::Result<bool> {
    let mut held = vec![0; bytes.len()];
    let read = read_at(file, at, &mut held)?;
    Ok(held[..read] == *bytes)
}

#[cfg(unix)]
fn is_same_file(one: &File, other: &File) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let (one, other) = (one.metadata()?, other.metadata()?);
    Ok(one.dev() == other.dev() && one.ino() == other.ino())
}

/// Windows names a file by a number only through its own API: what the two hold decides alone.
#[cfg(windows)]
fn is_same_file(_: &File, _: &File) -> io::Result<bool> {
    Ok(true)
}

/// Fills `buffer` with the bytes of `file` at `at`, wherever another thread reads it. Returns
/// how many there were.
fn read_at(file: &File, at: u64, buffer: &mut [u8]) -> io::Result<usize> {
    let mut read = 0;
    while read < buffer.len() {
        match read_some(file, at + read as u64, &mut buffer[read..]) {
            Ok(0) => break,
            Ok(more) => read += more,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(read)
}

#[cfg(unix)]
fn read_some(file: &File, at: u64, buffer: &mut [u8]) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buffer, at)
}

#[cfg(windows)]
fn read_some(file: &File, at: u64, buffer: &mut [u8]) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buffer, at)
}

/// Reads bytes as a long file's threads do, for the kinds' own tests.
#[cfg(test)]
pub(crate) mod test_reads {
    use super::{Kind, Scan, TallyOf};
    use std::ops::ControlFlow;

    /// Where each row of `text` is and what is counted, found a few bytes at a time, so that a
    /// read ends at every place it can.
    fn scanned<K: Kind>(kind: &K, text: &[u8]) -> (Vec<std::ops::Range<usize>>, TallyOf<K>) {
        let mut scan = kind.scan(TallyOf::<K>::default());
        let (mut rows, mut start, mut at, mut size) = (Vec::new(), 0, 0, 1);
        while at < text.len() {
            let end = (at + size).min(text.len());
            let taken = scan.take(at as u64, &text[at..end], end == text.len(), |next| {
                rows.push(start..next as usize);
                start = next as usize;
                ControlFlow::Continue(())
            });
            size = if taken == 0 { size + 1 } else { 1 };
            at += taken;
        }
        if scan.finish() {
            rows.push(start..text.len());
        }
        (rows, scan.tally().clone())
    }

    pub(crate) fn rows_of<K: Kind>(kind: &K, text: &[u8]) -> Vec<K::Row> {
        scanned(kind, text)
            .0
            .into_iter()
            .map(|row| kind.row(row.start as u64..row.end as u64, &text[row]))
            .collect()
    }

    pub(crate) fn tally_of<K: Kind>(kind: &K, text: &[u8]) -> TallyOf<K> {
        scanned(kind, text).1
    }
}

#[cfg(test)]
mod tests;
