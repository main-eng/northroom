//! What crosses a link's connection: a head of four bytes, then the bytes it says come after
//! (`lanes::Head`).

use crate::lanes::{Head, Lane, Pieces};
use crate::line::Line;
use iroh::endpoint::{RecvStream, SendStream};
use std::io::{Read, Write};
use std::sync::Arc;

/// Reports each message that comes down `stream`, until it ends, sends what no end sends, or
/// `told` takes no more. The end that sends is told through `line` what was taken. `first` is
/// a head already read.
pub async fn hear(
    stream: &mut RecvStream,
    first: Option<Head>,
    line: &Line,
    told: impl Fn(Vec<u8>) -> bool,
) {
    let mut pieces = Pieces::default();
    let mut next = first;
    loop {
        let read = match next.take() {
            Some(first) => Some(first),
            None => head(stream).await,
        };
        let Some(head) = read else { return };
        let mut bytes = vec![0; head.length()];
        if stream.read_exact(&mut bytes).await.is_err() {
            return;
        }
        if !take_in(line, &mut pieces, (head, bytes), &told) {
            return;
        }
    }
}

/// Takes in what came down a link, reporting the message it makes whole. False when no more is
/// to be read.
fn take_in(
    line: &Line,
    pieces: &mut Pieces,
    (head, bytes): (Head, Vec<u8>),
    told: &impl Fn(Vec<u8>) -> bool,
) -> bool {
    match line.came(pieces, head, bytes) {
        Ok(Some(message)) => told(message),
        Ok(None) => true,
        Err(_) => false,
    }
}

/// The next head on `stream`. `None` when it ended, or sent what no end sends.
pub async fn head(stream: &mut RecvStream) -> Option<Head> {
    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await.ok()?;
    Head::read(head)
}

/// Sends the live lane down `stream` until the link is to end, and what was said last arrived.
pub async fn say(stream: &mut SendStream, line: &Line) {
    let _ = stream.set_priority(Lane::Live.priority());
    while let Some(bytes) = line.next_live().await {
        if stream.write_all(&bytes).await.is_err() {
            return;
        }
    }
    let _ = stream.finish();
    let _ = stream.stopped().await;
}

/// Carries the lane at this place over a stream of its own, both ways, for as long as the link
/// is open. A link that lost one of its lanes is over: what was put in it would be lost.
pub async fn carry_lane(
    lane: usize,
    (mut send, mut receive): (SendStream, RecvStream),
    first: Option<Head>,
    line: Arc<Line>,
    told: impl Fn(Vec<u8>) -> bool,
) {
    let _ = send.set_priority(Lane::PACED[lane].priority());
    let says = async {
        while let Some(bytes) = line.next_paced(lane).await {
            if send.write_all(&bytes).await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = says => {}
        () = hear(&mut receive, first, &line, told) => {}
    }
    line.end();
}

/// The next head from a pipe or a socket and the bytes after it.
fn read_from(stream: &mut impl Read) -> Option<(Head, Vec<u8>)> {
    let mut head = [0u8; 4];
    stream.read_exact(&mut head).ok()?;
    let head = Head::read(head)?;
    let mut bytes = vec![0; head.length()];
    stream.read_exact(&mut bytes).ok()?;
    Some((head, bytes))
}

/// Reports each message a pipe or a socket brings, as `hear` does. All the lanes share it: the
/// first thing that comes in one says the other end takes it.
pub fn hear_from(stream: &mut impl Read, line: &Line, told: impl Fn(Vec<u8>) -> bool) {
    let mut pieces = Pieces::default();
    while let Some((head, bytes)) = read_from(stream) {
        if let Head::Taken { lane, .. } | Head::Piece { lane, .. } = head {
            line.open(lane);
        }
        if !take_in(line, &mut pieces, (head, bytes), &told) {
            return;
        }
    }
}

/// Writes what `line` has to send down a pipe or a socket, until the link is to end or a write
/// fails.
pub fn write_to(stream: &mut impl Write, line: &Line) {
    while let Some(bytes) = line.next() {
        if stream.write_all(&bytes).is_err() || stream.flush().is_err() {
            return;
        }
    }
}
