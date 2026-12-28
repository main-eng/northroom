//! This program started as Codex's own by Codex's adapter: it runs the real one, and passes on
//! what each says to the other as it came.

use super::{program, DOOR, OURS, PROGRAM, TAKES, TELLS, THEIRS};
use crate::door::{self, Stream};
use crate::node;
use serde_json::Value;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

/// What the adapter has Codex do to speak with it. Anything else it is run for is a question with
/// one answer.
const SPEAKS: &str = "app-server";
/// What the bridge is told that Codex said, besides the answers to its own requests.
const TOLD: [&str; 9] = [
    "account/updated",
    "turn/started",
    "turn/completed",
    "thread/realtime/sdp",
    "thread/realtime/item/started",
    "thread/realtime/itemAdded",
    "thread/realtime/transcript/done",
    "thread/realtime/error",
    "thread/realtime/closed",
];

/// Goes on as Codex with `arguments`, when this program was started as that one, and returns its
/// status. `None` when it was not.
pub fn as_codex(arguments: &[String]) -> Option<i32> {
    let door = std::env::var_os(DOOR)?;
    let Some(program) = program() else {
        eprintln!("Codex's own program was not found.");
        return Some(127);
    };
    let mut codex = node::running(program);
    codex.args(arguments);
    // Nothing Codex starts is to take itself for Codex.
    codex.env_remove(DOOR).env_remove(PROGRAM);
    if let Some(theirs) = std::env::var_os(THEIRS) {
        codex.env_remove(THEIRS).env(PROGRAM, theirs);
    }
    let ran = match arguments.first().is_some_and(|first| first == SPEAKS) {
        true => relayed(codex, &door),
        false => codex.status().map(|status| status.code()),
    };
    Some(match ran {
        Ok(status) => status.unwrap_or(1),
        Err(why) => {
            eprintln!("Codex could not be started: {why}.");
            126
        }
    })
}

/// Runs `codex`, passing its lines on both ways and the bridge's between them, until it ends.
fn relayed(mut codex: Command, door: &OsString) -> io::Result<Option<i32>> {
    let mut child = codex.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (Some(to_codex), Some(from_codex)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::ErrorKind::BrokenPipe.into());
    };
    let to_codex = Arc::new(Mutex::new(Some(to_codex)));
    let adapter = Arc::clone(&to_codex);
    thread::spawn(move || {
        pass(io::stdin().lock(), &adapter);
        // The adapter has gone: Codex ends as its input does.
        drop(lock(&adapter).take());
    });
    // With no bridge to reach, the conversation goes on without a voice.
    let door = Path::new(door);
    if let Ok(takes) = comes_in(door, TAKES) {
        let bridge = Arc::clone(&to_codex);
        thread::spawn(move || pass(BufReader::new(takes), &bridge));
    }
    let mut tells = comes_in(door, TELLS).ok();
    let mut adapter = io::stdout().lock();
    for line in BufReader::new(from_codex).split(b'\n') {
        let mut line = line?;
        let whose = whose(&line);
        line.push(b'\n');
        if whose != Whose::Adapter {
            tells = tells.filter(|mut bridge| {
                let told = bridge.write_all(&line).and_then(|()| bridge.flush());
                told.is_ok()
            });
        }
        if whose != Whose::Bridge {
            adapter.write_all(&line)?;
            adapter.flush()?;
        }
    }
    Ok(child.wait()?.code())
}

/// Comes in through the bridge's `door`, saying what for.
fn comes_in(door: &Path, what_for: &str) -> io::Result<Stream> {
    let mut stream = door::enter(door)?;
    writeln!(stream, "{what_for}")?;
    stream.flush()?;
    Ok(stream)
}

type ToCodex = Mutex<Option<ChildStdin>>;

fn lock(codex: &ToCodex) -> std::sync::MutexGuard<'_, Option<ChildStdin>> {
    codex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Passes on `from` to Codex a whole line at a time, so that no line of the adapter's and none of
/// the bridge's end up in one another.
fn pass(from: impl BufRead, codex: &ToCodex) {
    for line in from.split(b'\n').map_while(Result::ok) {
        let mut line = line;
        line.push(b'\n');
        let mut to = lock(codex);
        let Some(to) = to.as_mut() else {
            return;
        };
        if to.write_all(&line).and_then(|()| to.flush()).is_err() {
            return;
        }
    }
}

/// Who a line of Codex's is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    Adapter,
    Bridge,
    Both,
}

/// Who `line` is for. Most are neither read nor held up: only one that has the words of what the
/// bridge is told is looked into.
fn whose(line: &[u8]) -> Whose {
    let Ok(text) = std::str::from_utf8(line) else {
        return Whose::Adapter;
    };
    let may_be = text.contains(OURS) || TOLD.iter().any(|told| text.contains(told));
    let Some(said) = may_be
        .then(|| serde_json::from_str::<Value>(text).ok())
        .flatten()
    else {
        return Whose::Adapter;
    };
    match said.get("method").and_then(Value::as_str) {
        Some(method) if said.get("id").is_none() && TOLD.contains(&method) => Whose::Both,
        Some(_) => Whose::Adapter,
        None => {
            let id = said.get("id").and_then(Value::as_str);
            match id.is_some_and(|id| id.starts_with(OURS)) {
                true => Whose::Bridge,
                false => Whose::Adapter,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bridge_is_told_what_is_its_own_and_the_adapter_everything_else() {
        let whose = |line: &str| whose(line.as_bytes());
        // The answer to a request of the bridge's would answer none of the adapter's.
        let ours = r#"{"id":"northroom-voice-3","result":{}}"#;
        assert_eq!(whose(ours), Whose::Bridge);
        assert_eq!(whose(r#"{"id":3,"result":{}}"#), Whose::Adapter);
        for told in TOLD {
            let line = format!(r#"{{"method":"{told}","params":{{}}}}"#);
            assert_eq!(whose(&line), Whose::Both, "{told}");
        }
        // Words an agent says are no message, whatever they are.
        let says = r#"{"method":"item/agentMessage/delta","params":{"delta":"turn/started northroom-voice-3"}}"#;
        assert_eq!(whose(says), Whose::Adapter);
        assert_eq!(whose("not JSON: turn/started"), Whose::Adapter);
    }
}
