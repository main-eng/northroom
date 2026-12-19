//! HTML files of the drive running as live pages on a device (`docs/phone-link.md`, Live
//! pages). The device's web view is one more shell of the page host (`page::host`): it passes
//! each request it makes over the link, and the host answers as it answers this computer's own
//! web views, from the page's folder and nothing outside it, with no request leaving either
//! machine. A page reads its folder's files, the pinned libraries and fonts, and asks its
//! databases, exactly as here. The device holds none of the rules: the scripts it runs first, the
//! block list it compiles, the navigations it allows and what may play come with the page.

use crate::page::host::{self, Body, Host, Kind, Line, Reply};
use crate::page::watch::Reads;
use crate::remote::protocol::{LiveRules, LiveWeb, Tell};
use std::collections::{BTreeMap, VecDeque};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;

/// The most live pages one device runs at once: opening one more closes the oldest.
const PAGES_MOST: usize = 8;
/// The most bytes of a body one `fetched` carries: as base64 it stays well inside the link's
/// longest message.
pub const PIECE_BYTES: u64 = 1024 * 1024;
/// The most answers of one page whose rest is kept for `fetch-more`, and the most bytes the
/// ones held in memory hold: past either the oldest are let go, though never the newest.
/// WebKit asks for every file of a page at once, each second piece after every first, so the
/// count is set well past what one page loads: a file's answer held costs only its path.
const HELD_MOST: usize = 256;
const HELD_BYTES_MOST: u64 = 64 * 1024 * 1024;
/// The most lines a page's host keeps to tell a repeated line from a new one; past it they are
/// let go, so a page that keeps asking for new files that are not there never grows them.
const LOG_KEPT: usize = 256;
/// The status of an answer to a page or a request this computer no longer runs.
pub const GONE: u16 = 410;

/// The live pages one device runs.
#[derive(Default)]
pub struct Live {
    pages: VecDeque<Page>,
}

/// One live page: the host that answers its web view, and what it has read.
struct Page {
    live: String,
    host: Host,
    reads: Reads,
    /// The bodies longer than one piece, by request, oldest first.
    held: VecDeque<(u64, Body)>,
}

impl Live {
    /// Runs the HTML file at `path`, the drive's file `file`, as a new live page, and says how
    /// the device's web view runs it.
    ///
    /// Each page's name is new to every link and to every run of this computer: the device keys
    /// the page's web view by it and closes the one it replaces, so a name used again would close
    /// the new page after the link came back.
    pub fn open(&mut self, file: String, path: &Path) -> Tell {
        let live = format!("l{}", uuid::Uuid::new_v4().simple());
        let host = Host::page(path, &host::resources());
        let entry = host.entry().to_owned();
        if self.pages.len() == PAGES_MOST {
            self.pages.pop_front();
        }
        self.pages.push_back(Page {
            live: live.clone(),
            host,
            reads: Reads::new(path),
            held: VecDeque::new(),
        });
        Tell::Live {
            file,
            live,
            entry,
            scripts: vec![host::NO_PEERS, host::PAGE_SCRIPT],
            rules: LiveRules {
                name: host::BLOCK_RULES_NAME,
                list: host::BLOCK_RULES,
            },
            schemes: host::PAGE_SCHEMES,
            web: LiveWeb::of(Kind::Page.web()),
            told: host::DATA_CHANGED_CALL,
        }
    }

    /// Stops running live page `live`.
    pub fn close(&mut self, live: &str) {
        self.pages.retain(|page| page.live != live);
    }

    fn page(&mut self, live: &str) -> Option<&mut Page> {
        self.pages.iter_mut().find(|page| page.live == live)
    }

    /// Answers request `request` of live page `live`, for `url` with its `Range` header: the
    /// status, headers and first piece of the body the host answers it with.
    pub fn fetch(&mut self, live: &str, request: u64, url: &str, range: Option<&str>) -> Tell {
        let Some(page) = self.page(live) else {
            return gone(live, request, 0);
        };
        let Reply {
            status,
            headers,
            body,
        } = page.host.answer(url, range);
        let size = body.length();
        let Some(first) = piece(&body, 0) else {
            // The file went between the host finding it and its bytes being read.
            return Tell::Fetched {
                live: live.to_owned(),
                request,
                status: Some(404),
                headers: BTreeMap::from([("Content-Length", "0".to_owned())]),
                from: 0,
                size: 0,
                data: String::new(),
            };
        };
        if (first.len() as u64) < size {
            page.hold(request, body);
        }
        Tell::Fetched {
            live: live.to_owned(),
            request,
            status: Some(status),
            headers: headers.into_iter().collect(),
            from: 0,
            size,
            data: crate::remote::bytes::written(&first),
        }
    }

    /// The piece from byte `from` of the body request `request` of live page `live` was
    /// answered with. The body is let go once its last piece is sent.
    pub fn more(&mut self, live: &str, request: u64, from: u64) -> Tell {
        let Some(page) = self.page(live) else {
            return gone(live, request, from);
        };
        let Some(index) = page.held.iter().position(|(held, _)| *held == request) else {
            return gone(live, request, from);
        };
        let body = &page.held[index].1;
        let size = body.length();
        let read = piece(body, from).filter(|bytes| !bytes.is_empty());
        let ends = read
            .as_ref()
            .is_none_or(|bytes| from + bytes.len() as u64 >= size);
        if ends {
            page.held.remove(index);
        }
        match read {
            Some(bytes) => Tell::Fetched {
                live: live.to_owned(),
                request,
                status: None,
                headers: BTreeMap::new(),
                from,
                size,
                data: crate::remote::bytes::written(&bytes),
            },
            None => gone(live, request, from),
        }
    }

    /// What changed for each page since the last look: a file it read, so it loads again, or
    /// a database it asked. Each change is told once.
    pub fn changes(&mut self) -> Vec<Tell> {
        self.pages
            .iter_mut()
            .filter_map(|page| {
                page.log();
                page.reads.track(&page.host.served());
                let reload = page.reads.changed();
                // Looked at even when the page loads again, so the load is not told of it after.
                let asked = page.host.data_changed();
                (reload || asked).then(|| Tell::LiveChanged {
                    live: page.live.clone(),
                    reload,
                })
            })
            .collect()
    }
}

impl Page {
    /// Keeps `body` for the pieces after its first.
    fn hold(&mut self, request: u64, body: Body) {
        self.held.retain(|(held, _)| *held != request);
        self.held.push_back((request, body));
        keep_within(&mut self.held, HELD_MOST, HELD_BYTES_MOST);
    }

    /// Writes what the page's host logged since the last look to this computer's log, as its
    /// own pages' logs are passed on, and lets the host's lines go past `LOG_KEPT`.
    fn log(&mut self) {
        while let Some((line, text)) = self.host.take_line() {
            eprintln!(
                "phone link\tlive page {}: {} {text}",
                self.live,
                line.name()
            );
        }
        let kept: usize = Line::ALL
            .iter()
            .map(|line| self.host.lines(*line).len())
            .sum();
        if kept > LOG_KEPT {
            self.host.clear_log();
        }
    }
}

/// Lets go of the oldest of `held` until there are no more than `most` and those in memory hold
/// no more than `most_bytes`. The newest stays, whatever it holds: it is the one being sent.
fn keep_within(held: &mut VecDeque<(u64, Body)>, most: usize, most_bytes: u64) {
    let in_memory = |held: &VecDeque<(u64, Body)>| -> u64 {
        held.iter()
            .map(|(_, body)| match body {
                Body::Bytes(bytes) => bytes.len() as u64,
                Body::File { .. } => 0,
            })
            .sum()
    };
    while held.len() > 1 && (held.len() > most || in_memory(held) > most_bytes) {
        held.pop_front();
    }
}

/// The answer to a page or a request this computer no longer runs.
fn gone(live: &str, request: u64, from: u64) -> Tell {
    Tell::Fetched {
        live: live.to_owned(),
        request,
        status: Some(GONE),
        headers: BTreeMap::from([("Content-Length", "0".to_owned())]),
        from,
        size: 0,
        data: String::new(),
    }
}

/// Up to `PIECE_BYTES` of `body` from byte `from`: empty past its end, `None` when its file
/// can't be read.
fn piece(body: &Body, from: u64) -> Option<Vec<u8>> {
    let size = body.length();
    let length = size.saturating_sub(from).min(PIECE_BYTES);
    match body {
        Body::Bytes(bytes) => {
            let start = usize::try_from(from.min(size)).ok()?;
            let end = usize::try_from(from.min(size) + length).ok()?;
            Some(bytes[start..end].to_vec())
        }
        Body::File { path, offset, .. } => {
            let mut file = std::fs::File::open(path).ok()?;
            file.seek(SeekFrom::Start(offset.saturating_add(from)))
                .ok()?;
            let mut bytes = Vec::with_capacity(usize::try_from(length).ok()?);
            file.take(length).read_to_end(&mut bytes).ok()?;
            Some(bytes)
        }
    }
}

#[cfg(test)]
mod tests;
