//! A link through a program the dialling end starts, such as `ssh`: messages go to the
//! program's input and come from its output, framed as on any link. The program must carry
//! bytes unchanged and ask nothing; what it writes to its error output is kept as the reason
//! the link closed.

use crate::client::Client;
use crate::{error, wire, Error};
use std::io::{BufReader, BufWriter, Read};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, WeakUnboundedSender};

/// The most of a program's error output that is kept: its last words.
const SAID_MOST_BYTES: usize = 4096;

impl Client {
    /// Opens a link through the program `command` starts. The link is open once the program
    /// runs; when the program can't reach the other end it closes, and `said` has why.
    pub fn through(mut command: Command) -> Result<Self, Error> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(error)?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(input), Some(output), Some(errors)) = pipes else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error("the program's pipes did not open".to_owned()));
        };
        let (outgoing, queued) = unbounded_channel();
        let (received, incoming) = std::sync::mpsc::channel();
        let said = Arc::new(Mutex::new(Vec::new()));
        let (saying, waking) = (Arc::clone(&said), outgoing.downgrade());
        let thread = std::thread::Builder::new()
            .name("northroom-link-pipe".to_owned())
            .spawn(move || {
                let pipes = Pipes {
                    input,
                    output,
                    errors,
                };
                carry(child, pipes, queued, &received, &saying, waking);
            })
            .map_err(error)?;
        Ok(Self {
            outgoing: Some(outgoing),
            incoming,
            thread: Some(thread),
            said,
        })
    }
}

/// A started program's three pipes.
struct Pipes {
    input: ChildStdin,
    output: ChildStdout,
    errors: ChildStderr,
}

/// Sends what is queued and reports what arrives until either side ends the link, then ends
/// the program.
fn carry(
    mut child: Child,
    pipes: Pipes,
    mut queued: UnboundedReceiver<Vec<u8>>,
    received: &Sender<Vec<u8>>,
    said: &Arc<Mutex<Vec<u8>>>,
    waking: WeakUnboundedSender<Vec<u8>>,
) {
    let Pipes {
        input,
        output,
        errors,
    } = pipes;
    let saying = Arc::clone(said);
    let listener = std::thread::spawn(move || keep_said(errors, &saying));
    let received = received.clone();
    let over = Arc::new(AtomicBool::new(false));
    let ending = Arc::clone(&over);
    let reader = std::thread::spawn(move || {
        report(output, &received);
        // Nothing more will come: the writer is woken to end the link. Its hold on the queue
        // is weak, so a link nobody sends on any more still ends.
        ending.store(true, Ordering::Relaxed);
        if let Some(waking) = waking.upgrade() {
            let _ = waking.send(Vec::new());
        }
    });
    let mut input = BufWriter::new(input);
    while let Some(bytes) = queued.blocking_recv() {
        if over.load(Ordering::Relaxed) || !wire::write_to(&mut input, &bytes) {
            break;
        }
    }
    drop(input);
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
    let _ = listener.join();
}

/// Reports each message the program writes to its output, until it writes no more or nobody
/// takes them.
fn report(output: ChildStdout, received: &Sender<Vec<u8>>) {
    let mut output = BufReader::new(output);
    while let Some(bytes) = wire::read_from(&mut output) {
        if received.send(bytes).is_err() {
            break;
        }
    }
}

/// Keeps the last of what the program writes to its error output.
fn keep_said(mut errors: ChildStderr, said: &Mutex<Vec<u8>>) {
    let mut buffer = [0u8; 1024];
    loop {
        let read = match errors.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => read,
        };
        let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
        said.extend_from_slice(&buffer[..read]);
        let extra = said.len().saturating_sub(SAID_MOST_BYTES);
        said.drain(..extra);
    }
}
