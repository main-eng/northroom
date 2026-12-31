//! The dialling end: what a phone does, and what one computer does to reach another. A client
//! holds one link to one host.

use crate::lanes::Lane;
use crate::line::Line;
use crate::rules::Permit;
use crate::{dialled, endpoint, error, runtime, wire, Address, Error, Relays, Secret, PROTOCOL};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::Endpoint;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

/// How long dialling a host may take before it counts as out of reach.
const DIAL_MOST: Duration = Duration::from_secs(15);
/// How often one that is dialling is asked whether it does so in vain (`Client::connect_unless`).
const ASKED_EVERY: Duration = Duration::from_millis(100);

/// What a wait for the host's next message ended with.
#[derive(Debug, PartialEq, Eq)]
pub enum Heard {
    Message(Vec<u8>),
    /// Nothing came in the time waited.
    Quiet,
    /// The link has closed; nothing more will come.
    Closed,
}

/// Sends messages over a client's link from any thread, for as long as the link is open.
#[derive(Clone)]
pub struct Sending(Arc<Line>);

impl Sending {
    /// Sends `bytes` as one message, in `lane` when the link has it (`Client::open_lanes`).
    /// Nothing happens once the link has closed.
    pub fn send(&self, lane: Lane, bytes: Vec<u8>) {
        self.0.put(lane, bytes);
    }
}

/// An open link to a host. Dropping it closes the link.
pub struct Client {
    pub(crate) line: Arc<Line>,
    pub(crate) incoming: Receiver<Vec<u8>>,
    pub(crate) thread: Option<std::thread::JoinHandle<()>>,
    /// What the program a link runs through wrote to its error output (`Client::through`).
    pub(crate) said: Arc<std::sync::Mutex<Vec<u8>>>,
}

impl Client {
    /// Dials the host at `address` as the device with `secret`.
    pub fn connect(
        permit: Permit,
        secret: Secret,
        relays: Relays,
        address: Address,
    ) -> Result<Self, Error> {
        Self::connect_unless(permit, secret, relays, address, || false)
    }

    /// As `connect`, but gives up as soon as the try is `in_vain`, which it asks now and then.
    pub fn connect_unless(
        permit: Permit,
        secret: Secret,
        relays: Relays,
        address: Address,
        in_vain: impl Fn() -> bool,
    ) -> Result<Self, Error> {
        let line = Arc::<Line>::default();
        let sent = Arc::clone(&line);
        let (received, incoming) = std::sync::mpsc::channel();
        let (started, start) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("northroom-link-client".to_owned())
            .spawn(move || {
                run(
                    &permit, &secret, &relays, &address, &sent, received, &started,
                );
            })
            .map_err(error)?;
        loop {
            match start.recv_timeout(ASKED_EVERY) {
                Ok(opened) => break opened?,
                Err(RecvTimeoutError::Timeout) if !in_vain() => {}
                Err(_) => {
                    line.end();
                    return Err(Error("the host was not reached".to_owned()));
                }
            }
        }
        Ok(Self {
            line,
            incoming,
            thread: Some(thread),
            said: Default::default(),
        })
    }

    /// Opens `lanes`, so that what goes down each holds up none of the rest. Called once, with
    /// those the host said it takes: one it does not know ends the link.
    pub fn open_lanes(&self, lanes: &[Lane]) {
        self.line.open_lanes(lanes);
    }

    /// What the program this link runs through has written to its error output, the last of
    /// it when it wrote much: why a link through `ssh` closed, in ssh's own words. Empty for a
    /// link dialled by key.
    pub fn said(&self) -> String {
        let said = self.said.lock().unwrap_or_else(|held| held.into_inner());
        String::from_utf8_lossy(&said).trim().to_owned()
    }

    /// Sends `bytes` as one message, in `lane` when the link has it.
    pub fn send(&self, lane: Lane, bytes: Vec<u8>) {
        self.line.put(lane, bytes);
    }

    /// The host's next message, waiting up to `most`. `None` when none came in time or the
    /// link has closed.
    pub fn receive(&self, most: Duration) -> Option<Vec<u8>> {
        self.incoming.recv_timeout(most).ok()
    }

    /// The host's next message, waiting up to `most`, or why there is none.
    pub fn hear(&self, most: Duration) -> Heard {
        match self.incoming.recv_timeout(most) {
            Ok(bytes) => Heard::Message(bytes),
            Err(RecvTimeoutError::Timeout) => Heard::Quiet,
            Err(RecvTimeoutError::Disconnected) => Heard::Closed,
        }
    }

    /// A way to send over this link from other threads.
    pub fn sending(&self) -> Sending {
        Sending(Arc::clone(&self.line))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.line.end();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(
    permit: &Permit,
    secret: &Secret,
    relays: &Relays,
    address: &Address,
    line: &Arc<Line>,
    received: Sender<Vec<u8>>,
    started: &Sender<Result<(), Error>>,
) {
    let runtime = match runtime() {
        Ok(runtime) => runtime,
        Err(failed) => {
            let _ = started.send(Err(failed));
            return;
        }
    };
    runtime.block_on(async {
        let opened = tokio::select! {
            opened = open(permit, secret, relays, address) => opened,
            () = line.ended() => return,
        };
        match opened {
            Ok((endpoint, connection, streams)) => {
                let _ = started.send(Ok(()));
                carry(&connection, streams, line, received).await;
                endpoint.close().await;
            }
            Err(failed) => {
                let _ = started.send(Err(failed));
            }
        }
    });
}

type Streams = (SendStream, RecvStream);

async fn open(
    permit: &Permit,
    secret: &Secret,
    relays: &Relays,
    address: &Address,
) -> Result<(Endpoint, Connection, Streams), Error> {
    let endpoint = endpoint(permit, secret, relays, false).await?;
    let dial = async {
        let connection = endpoint
            .connect(dialled(address)?, PROTOCOL)
            .await
            .map_err(error)?;
        let streams = connection.open_bi().await.map_err(error)?;
        Ok::<_, Error>((connection, streams))
    };
    let (connection, streams) = tokio::time::timeout(DIAL_MOST, dial)
        .await
        .map_err(|_| Error("the host did not answer".to_owned()))??;
    Ok((endpoint, connection, streams))
}

/// Sends what `line` has and reports what arrives until either side ends the link.
async fn carry(
    connection: &Connection,
    (mut send, mut receive): Streams,
    line: &Arc<Line>,
    received: Sender<Vec<u8>>,
) {
    let told = move |bytes| received.send(bytes).is_ok();
    tokio::select! {
        () = wire::hear(&mut receive, None, line, told.clone()) => {}
        () = wire::say(&mut send, line) => {}
        () = open_lanes(connection, line, told) => {}
        () = line.over() => {}
    }
    line.end();
}

/// Opens a stream for each lane this end is to have, once it is. Ends only with the link.
async fn open_lanes(
    connection: &Connection,
    line: &Arc<Line>,
    told: impl Fn(Vec<u8>) -> bool + Clone + Send + 'static,
) {
    for lane in line.lanes_open().await {
        let Ok(streams) = connection.open_bi().await else {
            return;
        };
        let carried = wire::carry_lane(lane, streams, None, Arc::clone(line), told.clone());
        tokio::spawn(carried);
    }
    connection.closed().await;
}
