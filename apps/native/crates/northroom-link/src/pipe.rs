//! A link through a program the dialling end starts, such as `ssh`: messages go to the
//! program's input and come from its output, framed as on any link. The program must carry
//! bytes unchanged and ask nothing; what it writes to its error output is kept as the reason
//! the link closed.

use crate::client::Client;
use crate::line::{Line, LAST_WORDS};
use crate::rules::Permit;
use crate::{error, wire, Error};
use std::io::{BufReader, Read};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The most of a program's error output that is kept: its last words.
const SAID_MOST_BYTES: usize = 4096;

impl Client {
    /// Opens a link through the program `command` starts. The link is open once the program
    /// runs; when the program can't reach the other end it closes, and `said` has why.
    pub fn through(_: Permit, mut command: Command) -> Result<Self, Error> {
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
        let line = Arc::<Line>::default();
        let (received, incoming) = std::sync::mpsc::channel();
        let said = Arc::new(Mutex::new(Vec::new()));
        let (sent, saying) = (Arc::clone(&line), Arc::clone(&said));
        let thread = std::thread::Builder::new()
            .name("northroom-link-pipe".to_owned())
            .spawn(move || {
                let pipes = Pipes {
                    input,
                    output,
                    errors,
                };
                carry(child, pipes, &sent, received, &saying);
            })
            .map_err(error)?;
        Ok(Self {
            line,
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

/// Sends what `line` has and reports what arrives until either side ends the link, then ends
/// the program.
fn carry(
    mut child: Child,
    pipes: Pipes,
    line: &Arc<Line>,
    received: Sender<Vec<u8>>,
    said: &Arc<Mutex<Vec<u8>>>,
) {
    let Pipes {
        mut input,
        output,
        errors,
    } = pipes;
    let saying = Arc::clone(said);
    let listener = std::thread::spawn(move || keep_said(errors, &saying));
    let heard = Arc::clone(line);
    // The other side hears that the link closed once nobody can send on this any more.
    let open = received.clone();
    let reader = std::thread::spawn(move || {
        let mut output = BufReader::new(output);
        wire::hear_from(&mut output, &heard, |bytes| received.send(bytes).is_ok());
        // Nothing more will come: this wakes the writer to end the link.
        heard.end();
    });
    wire::write_to(&mut input, line);
    line.end();
    // The program ends itself when its input does, with what was said last on its way.
    drop(input);
    let most = Instant::now() + LAST_WORDS;
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < most {
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = child.kill();
    let _ = child.wait();
    // Whoever hears that it closed asks why at once. What the program started may hold its error
    // output for longer than it runs, and is not waited for.
    let most = Instant::now() + LAST_WORDS;
    while !listener.is_finished() && Instant::now() < most {
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(open);
    let _ = reader.join();
    let _ = listener.join();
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
