//! What a link's messages go down, so that a large one never holds up what a person types.
//!
//! Every message used to share one line: a key's echo waited behind each file being copied. A
//! link between two computers now has four lanes. What a person does and sees goes down
//! `Live`, as it always did and in the same words, whole messages in order. What terminals
//! write, conversations' logs and files' contents go in pieces down lanes of their own
//! (`Piece`), in that order, and only as fast as they can without a line forming on the way
//! (`Room`): what waits in a home router is waited for by everything behind it, whichever lane
//! it came from.
//!
//! What waits here and not on the way can still be taken back: a terminal's output that has
//! waited too long is old, and the terminal as it is now goes in its place (`skip_output`).
//!
//! The dialling end opens the lanes, those it knows the other takes (`Client::open_lanes`).
//! With a device that opens none, everything goes down the one line as before.

use crate::MOST_MESSAGE_BYTES;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Which of a link's lanes a message goes down. The order within one is kept; nothing is said
/// of the order between two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    /// What a person does and sees, now.
    Live,
    /// What terminals write, for another computer that shows them.
    Output,
    /// What conversations' logs hold.
    Logs,
    /// What files hold: it takes what the others leave.
    Files,
}

impl Lane {
    /// The lanes that go in pieces, each at the number it has on a link.
    pub(crate) const PACED: [Self; 3] = [Self::Logs, Self::Files, Self::Output];

    /// Its place in `PACED`. `None` for the live one, which is not in it.
    pub(crate) fn paced(self) -> Option<usize> {
        Self::PACED.iter().position(|lane| *lane == self)
    }

    /// Which goes before which where they share a road: the higher first.
    pub(crate) fn priority(self) -> i32 {
        match self {
            Self::Live => 3,
            Self::Output => 2,
            Self::Logs => 1,
            Self::Files => 0,
        }
    }
}

/// The paced lanes' places, in the order they go down one connection.
const IN_TURN: [usize; Lane::PACED.len()] = [2, 0, 1];
const OUTPUT: usize = IN_TURN[0];

/// How long terminals' output may wait to leave before it counts as late: a person hardly sees
/// a delay under it.
const OUTPUT_WAITS_MOST: Duration = Duration::from_millis(60);

/// What waits to be sent on a link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    /// The bytes in the live lane.
    pub live: usize,
    /// The bytes of what terminals wrote: those in the live lane, on a link that has no lane
    /// for them.
    pub output: usize,
    /// Terminals' output has waited so long that it can be left out (`skip_output`). Never so
    /// on a link that has no lane for it.
    pub late: bool,
}

/// The most of a message one piece carries: at 20 megabits a second, 7 ms of the road.
pub(crate) const PIECE_BYTES: usize = 16 * 1024;

/// Set in the four bytes before a piece, where a whole message has its length, which is never
/// this large. Then come the lane (three bits), what it is (four) and how long (the rest).
const FRAMED: u32 = 1 << 31;
const LANE_AT: u32 = 28;
const KIND_AT: u32 = 24;
const LENGTH: u32 = (1 << KIND_AT) - 1;
const MORE: u32 = 0;
const LAST: u32 = 1;
const TAKEN: u32 = 2;

/// What the four bytes before something on a link say it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Head {
    /// A whole message of this many bytes.
    Whole(usize),
    /// A piece of the message now coming down the lane at this place, and whether it is the
    /// message's last.
    Piece {
        lane: usize,
        last: bool,
        length: usize,
    },
    /// The other end took this many more bytes of what was sent down the lane.
    Taken { lane: usize, bytes: usize },
}

impl Head {
    /// What `head` says. `None` for what no end sends: the link ends.
    pub(crate) fn read(head: [u8; 4]) -> Option<Self> {
        let word = u32::from_be_bytes(head);
        if word & FRAMED == 0 {
            let length = word as usize;
            return (length <= MOST_MESSAGE_BYTES).then_some(Self::Whole(length));
        }
        let lane = (word >> LANE_AT & 0b111) as usize;
        let length = (word & LENGTH) as usize;
        if lane >= Lane::PACED.len() {
            return None;
        }
        match word >> KIND_AT & 0b1111 {
            kind @ (MORE | LAST) if length <= PIECE_BYTES => Some(Self::Piece {
                lane,
                last: kind == LAST,
                length,
            }),
            TAKEN => Some(Self::Taken {
                lane,
                bytes: length,
            }),
            _ => None,
        }
    }

    /// How many bytes come after it.
    pub(crate) fn length(self) -> usize {
        match self {
            Self::Whole(length) | Self::Piece { length, .. } => length,
            Self::Taken { .. } => 0,
        }
    }

    fn written(self) -> [u8; 4] {
        let framed = |lane: usize, kind: u32, length: usize| {
            FRAMED | (lane as u32) << LANE_AT | kind << KIND_AT | length as u32 & LENGTH
        };
        match self {
            Self::Whole(length) => length as u32,
            Self::Piece { lane, last, length } => {
                framed(lane, if last { LAST } else { MORE }, length)
            }
            Self::Taken { lane, bytes } => framed(lane, TAKEN, bytes),
        }
        .to_be_bytes()
    }

    /// It and `bytes` after it, as they go on the link.
    fn before(self, bytes: &[u8]) -> Vec<u8> {
        [&self.written()[..], bytes].concat()
    }
}

/// What came down a link, put together again from its pieces.
#[derive(Default)]
pub(crate) struct Pieces {
    held: [Vec<u8>; Lane::PACED.len()],
}

impl Pieces {
    /// Takes `bytes`, the next piece of the message coming down `lane`. The message, once this
    /// was its `last`. An error for one longer than a message may be: the link ends.
    pub(crate) fn take(
        &mut self,
        lane: usize,
        last: bool,
        bytes: Vec<u8>,
    ) -> Result<Option<Vec<u8>>, TooLong> {
        let held = &mut self.held[lane];
        if held.len() + bytes.len() > MOST_MESSAGE_BYTES {
            return Err(TooLong);
        }
        if held.is_empty() {
            *held = bytes;
        } else {
            held.extend_from_slice(&bytes);
        }
        Ok(last.then(|| std::mem::take(held)))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TooLong;

/// How much of a lane may be on its way at once: as much as the road takes with next to no
/// line forming on it. A piece that comes back later than the quickest did waited behind
/// others; when it waited longer than `WAITS_MOST`, less is sent, and more when it did not.
/// This is how a background download is kept from slowing everything else (LEDBAT, RFC 6817).
pub(crate) struct Room {
    most: f64,
    /// What is on its way, oldest first: when each piece left, and its bytes.
    out: VecDeque<(Instant, usize)>,
    out_bytes: usize,
    /// The quickest a piece came back, in this stretch of `QUICKEST_FOR` and the one before,
    /// so a road that became longer is known for one.
    quickest: Option<Duration>,
    quickest_before: Option<Duration>,
    since: Option<Instant>,
    /// Until the first line forms, the room doubles each time there and back.
    growing: bool,
}

/// The longest pieces should wait in line on the way.
const WAITS_MOST: Duration = Duration::from_millis(12);
/// The least and the most that may be on its way: two pieces, and what 1 gigabit a second
/// holds over a tenth of a second.
const ROOM_LEAST: f64 = 2.0 * PIECE_BYTES as f64;
const ROOM_MOST: f64 = 12.0 * 1024.0 * 1024.0;
const QUICKEST_FOR: Duration = Duration::from_secs(20);

impl Default for Room {
    fn default() -> Self {
        Self {
            most: 4.0 * PIECE_BYTES as f64,
            out: VecDeque::new(),
            out_bytes: 0,
            quickest: None,
            quickest_before: None,
            since: None,
            growing: true,
        }
    }
}

impl Room {
    fn holds(&self, bytes: usize) -> bool {
        self.out.is_empty() || (self.out_bytes + bytes) as f64 <= self.most
    }

    fn left(&mut self, bytes: usize, now: Instant) {
        self.out.push_back((now, bytes));
        self.out_bytes += bytes;
    }

    /// The other end took `bytes` more of what was on its way.
    fn came(&mut self, bytes: usize, now: Instant) {
        // A road that is not filled says nothing of how much more it would take.
        let filled = self.out_bytes as f64 * 2.0 >= self.most;
        let mut rest = bytes;
        while let Some((left, piece)) = self.out.front().copied().filter(|(_, p)| *p <= rest) {
            rest -= piece;
            self.out.pop_front();
            self.out_bytes -= piece;
            self.learn(now - left, piece, filled, now);
        }
    }

    /// A piece of `bytes` took `took` there and back, on a road that was `filled` or not.
    fn learn(&mut self, took: Duration, bytes: usize, filled: bool, now: Instant) {
        if self.since.is_none_or(|since| now - since >= QUICKEST_FOR) {
            self.since = Some(now);
            self.quickest_before = self.quickest.take();
        }
        let least = self.quickest.map_or(took, |quickest| quickest.min(took));
        self.quickest = Some(least);
        let least = self
            .quickest_before
            .map_or(least, |before| before.min(least));
        let waited = (took - least).as_secs_f64() / WAITS_MOST.as_secs_f64();
        let bytes = bytes as f64;
        self.growing &= waited < 0.75;
        self.most += if waited <= 1.0 && !filled {
            0.0
        } else if self.growing {
            bytes
        } else if waited <= 1.0 {
            // A piece more each time there and back, less as the line nears its most.
            (1.0 - waited) * bytes * PIECE_BYTES as f64 / self.most
        } else {
            // At worst, a third less each time there and back.
            -bytes * ((waited - 1.0) / 3.0).min(1.0 / 3.0)
        };
        self.most = self.most.clamp(ROOM_LEAST, ROOM_MOST);
    }
}

/// One of the lanes that go in pieces, as the end that sends holds it.
#[derive(Default)]
struct Paced {
    /// Whether the other end takes the lane.
    open: bool,
    /// What waits, oldest first, each since when.
    messages: VecDeque<(Instant, Vec<u8>)>,
    /// How many bytes of them have not gone.
    bytes: usize,
    /// How much of the first of them has gone.
    gone: usize,
    /// How much came down the lane from the other end that it has not been told was taken.
    /// Said once with nothing in it, when the lane opens: that is what opens it there.
    taken: Option<usize>,
    room: Room,
}

/// What waits to be sent on a link, in its lanes.
#[derive(Default)]
pub(crate) struct Queue {
    live: VecDeque<Vec<u8>>,
    live_bytes: usize,
    paced: [Paced; Lane::PACED.len()],
    /// Set when the link is to end: what waits in the live lane still goes.
    pub(crate) ending: bool,
}

impl Queue {
    /// Queues `bytes` for `lane`, or for the live one when the other end takes no other.
    pub(crate) fn put(&mut self, lane: Lane, bytes: Vec<u8>) {
        if self.ending {
            return;
        }
        // No end reads a longer one: the link ends rather than go on without it.
        if bytes.len() > MOST_MESSAGE_BYTES {
            self.ending = true;
            return;
        }
        match lane.paced().map(|lane| &mut self.paced[lane]) {
            Some(paced) if paced.open => {
                paced.bytes += bytes.len();
                paced.messages.push_back((Instant::now(), bytes));
            }
            _ => {
                self.live_bytes += bytes.len();
                self.live.push_back(bytes);
            }
        }
    }

    /// The other end takes `lane` (its place in `Lane::PACED`). False when it was open.
    pub(crate) fn open(&mut self, lane: usize) -> bool {
        let paced = &mut self.paced[lane];
        let opens = !std::mem::replace(&mut paced.open, true);
        if opens {
            paced.taken.get_or_insert(0);
        }
        opens
    }

    /// The places of the lanes that are open.
    pub(crate) fn lanes_open(&self) -> Vec<usize> {
        let open = |lane: &usize| self.paced[*lane].open;
        (0..Lane::PACED.len()).filter(open).collect()
    }

    /// `bytes` more came down `lane`, which the other end is to be told.
    pub(crate) fn took(&mut self, lane: usize, bytes: usize) {
        *self.paced[lane].taken.get_or_insert(0) += bytes;
    }

    /// The other end took `bytes` more of what was sent down `lane`.
    pub(crate) fn came(&mut self, lane: usize, bytes: usize, now: Instant) {
        self.paced[lane].room.came(bytes, now);
    }

    /// What waits to be sent.
    pub(crate) fn waiting(&self, now: Instant) -> Waiting {
        let (live, output) = (self.live_bytes, &self.paced[OUTPUT]);
        if !output.open {
            return Waiting {
                live,
                output: live,
                late: false,
            };
        }
        // One that is partly gone has to go on, however long it takes.
        let oldest = output.messages.get(usize::from(output.gone > 0));
        Waiting {
            live,
            output: output.bytes,
            late: oldest.is_some_and(|(since, _)| now - *since > OUTPUT_WAITS_MOST),
        }
    }

    /// Takes back what terminals wrote that has not begun to leave. Nothing on a link that has
    /// no lane for it.
    pub(crate) fn skip_output(&mut self) {
        let output = &mut self.paced[OUTPUT];
        output.messages.truncate(usize::from(output.gone > 0));
        let left = output.messages.front();
        output.bytes = left.map_or(0, |(_, bytes)| bytes.len() - output.gone);
    }

    /// The next message of the live lane, as it goes on the link.
    pub(crate) fn next_live(&mut self) -> Option<Vec<u8>> {
        let bytes = self.live.pop_front()?;
        self.live_bytes -= bytes.len();
        Some(Head::Whole(bytes.len()).before(&bytes))
    }

    /// What goes next down `lane`, as it goes on the link: that what came was taken, else the
    /// next piece when there is room for it.
    pub(crate) fn next_paced(&mut self, lane: usize, now: Instant) -> Option<Vec<u8>> {
        if self.ending {
            return None;
        }
        let paced = &mut self.paced[lane];
        if let Some(bytes) = paced.taken.take() {
            return Some(Head::Taken { lane, bytes }.before(&[]));
        }
        let (_, message) = paced.messages.front()?;
        let left = &message[paced.gone..];
        let length = left.len().min(PIECE_BYTES);
        if !paced.room.holds(length) {
            return None;
        }
        let last = length == left.len();
        let piece = Head::Piece { lane, last, length }.before(&left[..length]);
        paced.room.left(length, now);
        paced.gone += length;
        paced.bytes -= length;
        if last {
            paced.gone = 0;
            paced.messages.pop_front();
        }
        Some(piece)
    }

    /// What goes next on a link whose lanes share one connection.
    pub(crate) fn next(&mut self, now: Instant) -> Option<Vec<u8>> {
        self.next_live()
            .or_else(|| IN_TURN.iter().find_map(|lane| self.next_paced(*lane, now)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8]) -> (Head, &[u8]) {
        let head = Head::read(bytes[..4].try_into().unwrap()).expect("a head");
        (head, &bytes[4..])
    }

    #[test]
    fn a_head_reads_back_and_a_whole_message_is_written_as_it_always_was() {
        for head in [
            Head::Whole(MOST_MESSAGE_BYTES),
            Head::Piece {
                lane: 1,
                last: true,
                length: PIECE_BYTES,
            },
            Head::Piece {
                lane: 0,
                last: false,
                length: 3,
            },
            Head::Taken {
                lane: 1,
                bytes: 700_000,
            },
        ] {
            assert_eq!(Head::read(head.written()), Some(head));
        }
        assert_eq!(Head::Whole(5).before(b"hello"), b"\0\0\0\x05hello");
        assert_eq!(
            Head::read((MOST_MESSAGE_BYTES as u32 + 1).to_be_bytes()),
            None
        );
        // A lane there is none of, a piece too long, and a kind nobody sends.
        assert_eq!(Head::read((FRAMED | 3 << LANE_AT).to_be_bytes()), None);
        assert_eq!(
            Head::read((FRAMED | (PIECE_BYTES as u32 + 1)).to_be_bytes()),
            None
        );
        assert_eq!(Head::read((FRAMED | 9 << KIND_AT).to_be_bytes()), None);
    }

    #[test]
    fn what_a_person_types_goes_before_a_file_that_waited_longer() {
        let mut queue = Queue::default();
        queue.open(0);
        queue.open(1);
        let file: Vec<u8> = (0..PIECE_BYTES * 2 + 5).map(|n| n as u8).collect();
        queue.put(Lane::Files, file.clone());
        queue.put(Lane::Logs, b"log".to_vec());
        queue.put(Lane::Live, b"key".to_vec());
        let now = Instant::now();
        let mut pieces = Pieces::default();
        let mut came = Vec::new();
        while let Some(bytes) = queue.next(now) {
            match read(&bytes) {
                (Head::Whole(_), message) => came.push(message.to_vec()),
                (Head::Piece { lane, last, .. }, piece) => {
                    came.extend(pieces.take(lane, last, piece.to_vec()).unwrap());
                }
                (Head::Taken { bytes, .. }, _) => assert_eq!(bytes, 0, "nothing came"),
            }
        }
        assert_eq!(came, [b"key".to_vec(), b"log".to_vec(), file]);
    }

    #[test]
    fn everything_takes_the_one_line_with_a_device_that_opens_no_lanes() {
        let mut queue = Queue::default();
        queue.put(Lane::Files, b"file".to_vec());
        queue.put(Lane::Live, b"key".to_vec());
        let now = Instant::now();
        assert_eq!(queue.waiting(now).live, 7);
        assert_eq!(queue.next(now), Some(b"\0\0\0\x04file".to_vec()));
        assert_eq!(queue.next(now), Some(b"\0\0\0\x03key".to_vec()));
        assert_eq!((queue.next(now), queue.waiting(now).live), (None, 0));
    }

    #[test]
    fn output_that_waited_too_long_is_taken_back_but_for_what_began_to_leave() {
        let mut queue = Queue::default();
        queue.open(OUTPUT);
        let long = PIECE_BYTES * 6;
        queue.put(Lane::Output, vec![1; long]);
        queue.put(Lane::Output, vec![2; 9]);
        let now = Instant::now();
        // The road takes four pieces, and nothing is heard yet of the first.
        while queue.next(now).is_some() {}
        let left = long - PIECE_BYTES * 4;
        let waiting = |late| Waiting {
            live: 0,
            output: left + 9,
            late,
        };
        assert_eq!(queue.waiting(now), waiting(false));
        let later = now + OUTPUT_WAITS_MOST * 2;
        assert_eq!(queue.waiting(later), waiting(true));

        queue.skip_output();
        queue.put(Lane::Output, b"as it is now".to_vec());
        queue.came(OUTPUT, PIECE_BYTES * 4, later);
        let mut pieces = Pieces::default();
        // What left before came to the other end.
        assert_eq!(pieces.take(OUTPUT, false, vec![1; long - left]), Ok(None));
        let mut came = Vec::new();
        while let Some(bytes) = queue.next(later) {
            if let (Head::Piece { lane, last, .. }, piece) = read(&bytes) {
                came.extend(pieces.take(lane, last, piece.to_vec()).unwrap());
            }
        }
        assert_eq!(came, [vec![1; long], b"as it is now".to_vec()]);
        assert_eq!(queue.waiting(later), Waiting::default());
    }

    #[test]
    fn output_with_no_lane_of_its_own_waits_with_all_else_and_is_never_taken_back() {
        let mut queue = Queue::default();
        queue.put(Lane::Output, b"written".to_vec());
        queue.skip_output();
        let waiting = Waiting {
            live: 7,
            output: 7,
            late: false,
        };
        let later = Instant::now() + OUTPUT_WAITS_MOST * 2;
        assert_eq!(queue.waiting(later), waiting);
    }

    /// Each small message that came back had widened the road, so after an hour of a quiet
    /// terminal all of the next long output was let through at once, to wait in the router.
    #[test]
    fn a_road_that_is_not_filled_is_not_taken_to_be_wider() {
        let mut room = Room::default();
        let before = room.most;
        let mut now = Instant::now();
        for _ in 0..10_000 {
            room.left(100, now);
            now += Duration::from_millis(20);
            room.came(100, now);
        }
        assert_eq!(room.most, before);
    }

    #[test]
    fn a_message_put_together_is_held_to_the_longest_a_message_may_be() {
        let mut pieces = Pieces::default();
        for _ in 0..MOST_MESSAGE_BYTES / PIECE_BYTES {
            assert_eq!(pieces.take(0, false, vec![0; PIECE_BYTES]), Ok(None));
        }
        assert_eq!(pieces.take(0, false, vec![0]), Err(TooLong));
    }

    #[test]
    fn a_link_that_is_ending_sends_what_was_said_and_no_more_of_a_file() {
        let mut queue = Queue::default();
        queue.open(1);
        queue.put(Lane::Files, vec![0; PIECE_BYTES]);
        queue.put(Lane::Live, b"no".to_vec());
        queue.ending = true;
        queue.put(Lane::Live, b"late".to_vec());
        let now = Instant::now();
        assert_eq!(queue.next(now), Some(b"\0\0\0\x02no".to_vec()));
        assert_eq!(queue.next(now), None);
    }

    /// Sends pieces for `seconds` of made-up time over a road `far` long there and back that
    /// carries `rate` bytes a second; how full it was kept, and the longest line at the end.
    fn driven(far: Duration, rate: f64, seconds: u64) -> (f64, Duration) {
        let start = Instant::now();
        let mut room = Room::default();
        let mut free = start;
        let mut back: VecDeque<Instant> = VecDeque::new();
        let (mut now, mut carried, mut line) = (start, 0usize, Duration::ZERO);
        let end = start + Duration::from_secs(seconds);
        while now < end {
            while back.front().is_some_and(|at| *at <= now) {
                back.pop_front();
                room.came(PIECE_BYTES, now);
            }
            while room.holds(PIECE_BYTES) {
                room.left(PIECE_BYTES, now);
                free = free.max(now) + Duration::from_secs_f64(PIECE_BYTES as f64 / rate);
                back.push_back(free + far);
                carried += PIECE_BYTES;
                if now > start + Duration::from_secs(seconds / 2) {
                    line = line.max(free - now);
                }
            }
            now += Duration::from_millis(1);
        }
        (carried as f64 / (rate * seconds as f64), line)
    }

    #[test]
    fn a_file_fills_the_road_and_leaves_no_line_on_it() {
        for (far, megabits) in [(5, 20.0), (20, 20.0), (60, 20.0), (120, 20.0), (60, 200.0)] {
            let (full, line) = driven(Duration::from_millis(far), megabits * 1e6 / 8.0, 20);
            assert!(full > 0.75, "{far} ms, {megabits} Mbit/s: {full:.2} full");
            let most = Duration::from_millis(30);
            assert!(
                line < most,
                "{far} ms, {megabits} Mbit/s: a line of {line:?}"
            );
        }
    }
}
