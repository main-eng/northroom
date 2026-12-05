//! The app's one link for devices (ADR-0016): at launch it listens at this computer's own
//! socket, and devices dial it by key once a phone or another computer is paired, or Connect
//! Device asks, so a computer nobody paired listens to no network. With it, the app's links out
//! to the computers this one paired with (`reach`).

use crate::remote::devices::{parse_key_hex, Devices, Key, FILE};
use crate::remote::reach::{Events, Reach, Seen};
use crate::remote::run::Link;
use crate::terminal::{Palette, Terminal, ViewSize};
use crate::Relock;
use std::sync::{Arc, Mutex};

static LINK: Mutex<Option<Link>> = Mutex::new(None);
static REACH: Mutex<Option<Arc<Reach>>> = Mutex::new(None);

/// The links to the computers this one paired with, opened when first needed.
fn reach() -> Arc<Reach> {
    let mut reach = REACH.relock();
    Arc::clone(reach.get_or_insert_with(|| {
        let events = Events {
            changed: Box::new(crate::notify_changed),
            started: Box::new(crate::ffi::show_far_session),
            fetched: Box::new(crate::ffi::open_fetched),
        };
        let folder = crate::paths::get().support;
        Arc::new(Reach::open(
            &folder,
            crate::remote::run::computer_name(),
            events,
        ))
    }))
}

/// The links, if they were opened: a computer that paired with none has none to open.
fn reach_if_open() -> Option<Arc<Reach>> {
    REACH.relock().clone()
}

/// The computers this one paired with, and the sessions each lists.
pub fn computers() -> Vec<Seen> {
    reach_if_open().map_or_else(Vec::new, |reach| reach.computers())
}

/// Pairs with the computer that showed the pairing `link`. False when the text is not one.
pub fn pair_with(link: &str) -> bool {
    reach().pair(link)
}

/// Adds the machine `ssh` reaches at what was `typed`. False when that is no SSH target.
pub fn add_machine(typed: &str) -> bool {
    reach().add_machine(typed)
}

/// Ends `session` on the computer with `key`.
pub fn end_far(key: &str, session: &str) {
    if let Some(reach) = reach_if_open() {
        reach.end(key, session);
    }
}

/// Asks the computer with `key` to start a session, in `folder` of its drive or at the top,
/// which then opens here.
pub fn start_far(key: &str, folder: Option<&str>) {
    if let Some(reach) = reach_if_open() {
        reach.start(key, folder);
    }
}

/// Opens `folder` of the computer with `key` in the sidebar's rows, or closes it.
pub fn toggle_far_folder(key: &str, folder: &str) {
    if let Some(reach) = reach_if_open() {
        reach.toggle_folder(key, folder);
    }
}

/// Copies `file` of the computer with `key` into the drive, in a folder named after that
/// computer at the drive's top, and opens the copy once it is here. The copy replaces the one
/// made before: it is that computer's file as it is now, and changes made to it here stay
/// here.
pub fn fetch_far(key: &str, file: &str) {
    let Some(reach) = reach_if_open() else {
        return;
    };
    let named = reach
        .computers()
        .into_iter()
        .find(|seen| seen.key == key)
        .map(|seen| copies_folder(&seen.name));
    let root = crate::ffi::with_columns(|columns| columns.workspace().root().to_owned());
    if let Some((name, root)) = named.zip(root) {
        reach.fetch(key, file, &root.join(name));
    }
}

/// The name of the folder a computer's copies go in: its name, as one folder's name.
fn copies_folder(computer: &str) -> String {
    let name: String = computer
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '\0' => '-',
            other => other,
        })
        .collect();
    let name = name.trim_matches(|character: char| character == '.' || character.is_whitespace());
    if name.is_empty() {
        "Computer".to_owned()
    } else {
        name.to_owned()
    }
}

/// A terminal here that shows `session` of the paired computer with `key`.
pub fn show_far(key: &str, session: &str, view: ViewSize, palette: Palette) -> Option<Terminal> {
    reach_if_open()?.show(key, session, view, palette)
}

/// Opens the link unless it is open. Its error is in words for a notice.
fn opened(link: &mut Option<Link>) -> Result<&Link, String> {
    if link.is_none() {
        *link = Some(Link::open_for_app().map_err(|failed| failed.to_string())?);
    }
    link.as_ref().ok_or_else(String::new)
}

/// Opens the link unless it is open, and lets devices dial it by key.
fn started(link: &mut Option<Link>) -> Result<&Link, String> {
    let link = opened(link)?;
    link.listen_for_app().map_err(|failed| failed.to_string())?;
    Ok(link)
}

/// Whether a phone was ever paired with this computer.
fn has_devices() -> bool {
    let file = crate::paths::get().support.join(FILE);
    !Devices::open(&file, || [0; 32]).list().is_empty()
}

/// Everything paired with this computer, each its key and name: the phones and computers that
/// connect to it, then the computers it connects to. The link for the first runs whenever one
/// is paired.
pub fn devices() -> Vec<(Key, String)> {
    let connecting = LINK
        .relock()
        .as_ref()
        .map_or_else(Vec::new, Link::devices)
        .into_iter();
    let connected_to = computers()
        .into_iter()
        .map(|computer| (computer.key, computer.name));
    connecting
        .chain(connected_to)
        .filter_map(|(key, name)| Some((parse_key_hex(&key)?, name)))
        .collect()
}

/// Forgets what is paired under `key`, a device of this computer or a computer it connects
/// to, and ends its links. Its error is in words.
pub fn forget(key: &Key) -> Result<(), String> {
    if let Some(reach) = reach_if_open() {
        reach.forget(&crate::remote::devices::key_hex(key));
    }
    let link = LINK.relock();
    let Some(link) = link.as_ref() else {
        return Ok(());
    };
    link.forget_for_app(key)
        .map_err(|failed| failed.to_string())
}

/// Starts the links at launch: the one devices connect to when one is paired, so it can
/// reconnect, and the ones out to the computers this one paired with.
#[no_mangle]
pub extern "C" fn nr_phone_link_start() {
    if Reach::keeps_any(&crate::paths::get().support) {
        reach();
    }
    // This computer's own socket is listened at from the start, so another computer the
    // person signs in from reaches it (`remote::host`); devices dial it by key only once one
    // is paired.
    let mut link = LINK.relock();
    let started = if has_devices() {
        started(&mut link).map(|_| ())
    } else {
        opened(&mut link).map(|_| ())
    };
    if let Err(failed) = started {
        eprintln!("phone link\tdid not start: {failed}");
    }
}

/// Starts the link for the host with no window (`remote::host`): it listens at this
/// computer's own socket, and devices dial it by key when any is paired. False when the
/// socket can't be listened at, which leaves the host nothing to serve through.
#[cfg(unix)]
pub(crate) fn start_for_host() -> bool {
    nr_phone_link_start();
    LINK.relock().as_ref().is_some_and(Link::listens_here)
}

/// Ends the host's links, and with them its socket.
#[cfg(unix)]
pub(crate) fn stop_for_host() {
    *LINK.relock() = None;
}

/// A fresh pairing link to show, starting the link if it does not run.
pub fn invite() -> Result<String, String> {
    started(&mut LINK.relock())?
        .invite()
        .ok_or_else(String::new)
}

/// The share of its time the pairing link on screen still has. Nothing once a phone has used
/// it or it has gone stale.
pub fn invite_left() -> f64 {
    LINK.relock().as_ref().map_or(0.0, Link::invite_left)
}

/// Takes the pairing link off screen.
pub fn withdraw_invite() {
    if let Some(link) = LINK.relock().as_ref() {
        link.withdraw_invite();
    }
}
