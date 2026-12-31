//! The accepting end: a host takes links from any device that dials it and reports them. It
//! refuses nobody itself; the core closes the link of a device it has not paired.

use crate::lanes::{Head, Lane, Waiting};
use crate::line::{Line, Lines};
use crate::rules::Permit;
use crate::{address_of, endpoint, error, runtime, wire, Address, Error, Key, Relays, Secret};
use iroh::endpoint::{Connection, Incoming};
use iroh::Endpoint;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use tokio::sync::Notify;

/// What happened on a host's links, in order for each lane of a link.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// The device with key `peer` connected. Its identity is proven by the connection.
    Opened {
        link: u64,
        peer: Key,
    },
    /// A program of this computer's own person connected through its socket (`local`): no
    /// key names it, and it needs no pairing.
    OpenedHere {
        link: u64,
    },
    Message {
        link: u64,
        bytes: Vec<u8>,
    },
    /// The link ended, from either side. Nothing follows for it.
    Closed {
        link: u64,
    },
}

/// A running host. Dropping it ends every link.
pub struct Host {
    pub(crate) endpoint: Endpoint,
    lines: Lines,
    stop: Arc<Notify>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Host {
    /// Starts accepting links as the device with `secret`, reporting them to `events`.
    pub fn start(
        permit: Permit,
        secret: Secret,
        relays: Relays,
        events: Sender<Event>,
    ) -> Result<Self, Error> {
        let (lines, stop) = (Lines::default(), Arc::new(Notify::new()));
        let (serving, stopped) = (lines.clone(), Arc::clone(&stop));
        let (started, start) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("northroom-link-host".to_owned())
            .spawn(move || {
                run(
                    &permit, &secret, &relays, &events, &serving, &stopped, &started,
                );
            })
            .map_err(error)?;
        let endpoint = start.recv().map_err(error)??;
        Ok(Self {
            endpoint,
            lines,
            stop,
            thread: Some(thread),
        })
    }

    /// Where the host can be reached now. The relay is `None` until the host has connected to
    /// one, a moment after it starts.
    pub fn address(&self) -> Address {
        address_of(&self.endpoint)
    }

    /// Sends `bytes` as one message on `link`, in `lane` when the device opened it. Nothing
    /// happens when the link has closed.
    pub fn send(&self, link: u64, lane: Lane, bytes: Vec<u8>) {
        self.lines.send(link, lane, bytes);
    }

    /// What waits to be sent on `link`.
    pub fn waiting(&self, link: u64) -> Waiting {
        self.lines.waiting(link)
    }

    /// Takes back what terminals wrote that waits to be sent on `link`, but for what began to
    /// leave. Nothing on a link that has no lane for it.
    pub fn skip_output(&self, link: u64) {
        self.lines.skip_output(link);
    }

    /// Ends `link`, once what was said in its live lane is sent. Its `Closed` event follows.
    pub fn close(&self, link: u64) {
        self.lines.end(link);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The host's thread: binds, hands the endpoint back through `started`, then serves until told
/// to stop.
fn run(
    permit: &Permit,
    secret: &Secret,
    relays: &Relays,
    events: &Sender<Event>,
    lines: &Lines,
    stop: &Notify,
    started: &Sender<Result<Endpoint, Error>>,
) {
    let runtime = match runtime() {
        Ok(runtime) => runtime,
        Err(failed) => {
            let _ = started.send(Err(failed));
            return;
        }
    };
    runtime.block_on(async {
        match endpoint(permit, secret, relays, true).await {
            Ok(endpoint) => {
                let _ = started.send(Ok(endpoint.clone()));
                tokio::select! {
                    () = serve(&endpoint, events, lines) => {}
                    () = stop.notified() => {}
                }
                endpoint.close().await;
            }
            Err(failed) => {
                let _ = started.send(Err(failed));
            }
        }
    });
}

async fn serve(endpoint: &Endpoint, events: &Sender<Event>, lines: &Lines) {
    let mut next_link = 0u64;
    while let Some(incoming) = endpoint.accept().await {
        next_link += 1;
        tokio::spawn(carry(incoming, next_link, lines.clone(), events.clone()));
    }
}

/// One link from its handshake to its end.
async fn carry(incoming: Incoming, link: u64, lines: Lines, events: Sender<Event>) {
    let Ok(connection) = incoming.await else {
        return;
    };
    let Ok((mut send, mut receive)) = connection.accept_bi().await else {
        return;
    };
    let line = lines.add(link);
    let peer = *connection.remote_id().as_bytes();
    let _ = events.send(Event::Opened { link, peer });
    let told = {
        let events = events.clone();
        move |bytes| events.send(Event::Message { link, bytes }).is_ok()
    };
    tokio::select! {
        () = wire::hear(&mut receive, None, &line, told.clone()) => {}
        () = wire::say(&mut send, &line) => {}
        () = take_lanes(&connection, &line, told) => {}
        () = line.over() => {}
    }
    lines.end(link);
    connection.close(0u32.into(), b"closed");
    let _ = events.send(Event::Closed { link });
}

/// Takes the lanes the device opens, each a stream that says first which it is. Ends when the
/// device sends what no device does, or the link has ended.
async fn take_lanes(
    connection: &Connection,
    line: &Arc<Line>,
    told: impl Fn(Vec<u8>) -> bool + Clone + Send + 'static,
) {
    while let Ok((send, mut receive)) = connection.accept_bi().await {
        let Some(first @ Head::Taken { lane, .. }) = wire::head(&mut receive).await else {
            return;
        };
        if !line.open(lane) {
            return;
        }
        let streams = (send, receive);
        let carried = wire::carry_lane(lane, streams, Some(first), Arc::clone(line), told.clone());
        tokio::spawn(carried);
    }
}
