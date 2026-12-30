//! What one link has to send, held where any thread can add to it and whatever carries the
//! link takes from it: a thread that waits (`next`), or tasks that wake (`next_live`,
//! `next_paced`).

use crate::lanes::{Head, Lane, Pieces, Queue, TooLong, Waiting};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

/// How long what was said last on a link has to arrive, once the link is to end. An end that
/// reads nothing more can't hold it open.
pub(crate) const LAST_WORDS: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct Line {
    queue: Mutex<Queue>,
    /// Wakes the thread that sends, for a link one thread carries.
    changed: Condvar,
    /// Wake the tasks that send, for a link with a stream for each lane.
    live: Notify,
    paced: [Notify; Lane::PACED.len()],
    ending: Notify,
    /// The dialling end opened its lanes.
    lanes: Notify,
}

impl Line {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Does `change` to what waits, and wakes whoever sends it.
    fn with<T>(&self, change: impl FnOnce(&mut Queue) -> T) -> T {
        let done = change(&mut self.queue());
        self.changed.notify_all();
        self.live.notify_one();
        for lane in &self.paced {
            lane.notify_one();
        }
        done
    }

    pub(crate) fn put(&self, lane: Lane, bytes: Vec<u8>) {
        self.with(|queue| queue.put(lane, bytes));
    }

    /// Ends the link once what waits in its live lane is sent.
    pub(crate) fn end(&self) {
        self.with(|queue| queue.ending = true);
        self.ending.notify_one();
    }

    /// The other end takes the lane at this place. False when it was open.
    pub(crate) fn open(&self, lane: usize) -> bool {
        self.with(|queue| queue.open(lane))
    }

    /// Opens `lanes`, for a link this end dialled.
    pub(crate) fn open_lanes(&self, lanes: &[Lane]) {
        for lane in lanes.iter().filter_map(|lane| lane.paced()) {
            self.open(lane);
        }
        self.lanes.notify_one();
    }

    /// The places of the lanes this end opens, once it does.
    pub(crate) async fn lanes_open(&self) -> Vec<usize> {
        self.lanes.notified().await;
        self.queue().lanes_open()
    }

    pub(crate) fn waiting(&self) -> Waiting {
        self.queue().waiting(Instant::now())
    }

    /// Takes in what came down the link, `bytes` after `head`: the message it makes whole, if
    /// any. An error when the link must end.
    pub(crate) fn came(
        &self,
        pieces: &mut Pieces,
        head: Head,
        bytes: Vec<u8>,
    ) -> Result<Option<Vec<u8>>, TooLong> {
        match head {
            Head::Whole(_) => Ok(Some(bytes)),
            Head::Taken { lane, bytes } => {
                self.with(|queue| queue.came(lane, bytes, Instant::now()));
                Ok(None)
            }
            Head::Piece { lane, last, length } => {
                self.with(|queue| queue.took(lane, length));
                pieces.take(lane, last, bytes)
            }
        }
    }

    /// What goes next on a link one thread carries, waiting for it. `None` once the link is to
    /// end.
    pub(crate) fn next(&self) -> Option<Vec<u8>> {
        let mut queue = self.queue();
        loop {
            if let Some(bytes) = queue.next(Instant::now()) {
                return Some(bytes);
            }
            if queue.ending {
                return None;
            }
            queue = self
                .changed
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The next message of the live lane, waiting for it. `None` once the link is to end.
    pub(crate) async fn next_live(&self) -> Option<Vec<u8>> {
        self.next_of(&self.live, Queue::next_live).await
    }

    /// What goes next down the lane at this place, waiting for it. `None` once the link is to
    /// end.
    pub(crate) async fn next_paced(&self, lane: usize) -> Option<Vec<u8>> {
        self.next_of(&self.paced[lane], |queue| {
            queue.next_paced(lane, Instant::now())
        })
        .await
    }

    async fn next_of(
        &self,
        woken: &Notify,
        next: impl Fn(&mut Queue) -> Option<Vec<u8>>,
    ) -> Option<Vec<u8>> {
        loop {
            {
                let mut queue = self.queue();
                if let Some(bytes) = next(&mut queue) {
                    return Some(bytes);
                }
                if queue.ending {
                    return None;
                }
            }
            woken.notified().await;
        }
    }

    /// Resolves once the link was to end.
    pub(crate) async fn ended(&self) {
        while !self.queue().ending {
            self.ending.notified().await;
        }
    }

    /// Resolves once the link was to end and what was said last had its time to arrive.
    pub(crate) async fn over(&self) {
        self.ended().await;
        tokio::time::sleep(LAST_WORDS).await;
    }
}

/// A host's open links by their numbers, each with what it has to send.
#[derive(Clone, Default)]
pub(crate) struct Lines(Arc<Mutex<HashMap<u64, Arc<Line>>>>);

impl Lines {
    fn held(&self) -> MutexGuard<'_, HashMap<u64, Arc<Line>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn add(&self, link: u64) -> Arc<Line> {
        let line = Arc::<Line>::default();
        self.held().insert(link, Arc::clone(&line));
        line
    }

    pub(crate) fn send(&self, link: u64, lane: Lane, bytes: Vec<u8>) {
        if let Some(line) = self.held().get(&link) {
            line.put(lane, bytes);
        }
    }

    pub(crate) fn waiting(&self, link: u64) -> Waiting {
        let held = self.held();
        held.get(&link)
            .map(|line| line.waiting())
            .unwrap_or_default()
    }

    pub(crate) fn skip_output(&self, link: u64) {
        if let Some(line) = self.held().get(&link) {
            line.with(Queue::skip_output);
        }
    }

    /// Ends `link` and forgets it. False when there was none.
    pub(crate) fn end(&self, link: u64) -> bool {
        let line = self.held().remove(&link);
        if let Some(line) = &line {
            line.end();
        }
        line.is_some()
    }
}
