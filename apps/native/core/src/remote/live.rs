//! HTML files of the drive running as live pages on a device (`docs/phone-link.md`, Live
//! pages). The device's web view is one more shell of the page host (`page::host`): it passes
//! each request it makes over the link, and the host answers as it answers this computer's own
//! web views, from the page's folder and nothing outside it, with no request leaving either
//! machine. A page reads its folder's files, the pinned libraries and fonts, and asks its
//! databases, exactly as here. The device holds none of the rules: the scripts it runs first, the
//! block list it compiles, the navigations it allows and what may play come with the page.
//!
//! A request is answered apart from the link's thread and its lock (`Fetch`): reading a long
//! file or waiting on a database, for up to its 10 s, holds up none of the link's other answers.

use crate::page::host::{self, Body, Host, Line, Reply};
use crate::page::watch::Reads;
use crate::remote::protocol::{LiveRules, LiveWeb, Tell};
use crate::Relock;
use std::collections::{BTreeMap, VecDeque};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The most live pages one device runs at once: opening one more closes the oldest. Set past what
/// another computer shows of this one's drive: a Home full of widgets, and tabs.
const PAGES_MOST: usize = 64;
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

/// One live page: what answers its web view, and what it has read.
struct Page {
    live: String,
    answering: Arc<Answering>,
    reads: Reads,
}

/// What a page's requests are answered from, shared with the threads that answer them: its
/// host, and the bodies longer than one piece, by request, oldest first, kept for `fetch-more`.
struct Answering {
    host: Host,
    held: Mutex<VecDeque<(u64, Arc<Body>)>>,
}

/// A request of a live page, to answer apart from the link's lock (`Fetch::answer`), with what
/// it needs of its page.
#[derive(Clone)]
pub struct Fetch {
    live: String,
    request: u64,
    asked: Asked,
    /// What answers it: `None` when this computer no longer runs its page.
    page: Option<Arc<Answering>>,
}

/// What a request asks of its page.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    /// The answer to `url`, with its `Range` header: its status, headers and first piece.
    First { url: String, range: Option<String> },
    /// The piece from byte `from` of the body the first piece began.
    More { from: u64 },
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
            answering: Arc::new(Answering {
                host,
                held: Mutex::new(VecDeque::new()),
            }),
            reads: Reads::new(path),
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
            web: LiveWeb::of(host::PAGE_WEB),
            told: host::DATA_CHANGED_CALL,
        }
    }

    /// Stops running live page `live`.
    pub fn close(&mut self, live: &str) {
        self.pages.retain(|page| page.live != live);
    }

    fn page(&self, live: &str) -> Option<&Page> {
        self.pages.iter().find(|page| page.live == live)
    }

    /// Request `request` of live page `live`, for `url` with its `Range` header, to answer with
    /// the status, headers and first piece of the body the host answers it with.
    pub fn fetch(&self, live: &str, request: u64, url: String, range: Option<String>) -> Fetch {
        self.asking(live, request, Asked::First { url, range })
    }

    /// The ask for the piece from byte `from` of the body request `request` of live page `live`
    /// was answered with.
    pub fn more(&self, live: &str, request: u64, from: u64) -> Fetch {
        self.asking(live, request, Asked::More { from })
    }

    fn asking(&self, live: &str, request: u64, asked: Asked) -> Fetch {
        Fetch {
            live: live.to_owned(),
            request,
            asked,
            page: self.page(live).map(|page| Arc::clone(&page.answering)),
        }
    }

    /// What changed for each page since the last look: a file it read, so it loads again, or
    /// a database it asked. Each change is told once.
    pub fn changes(&mut self) -> Vec<Tell> {
        self.pages
            .iter_mut()
            .filter_map(|page| {
                page.log();
                let host = &page.answering.host;
                page.reads.track(&host.served());
                let reload = page.reads.changed();
                // Looked at even when the page loads again, so the load is not told of it after.
                let asked = host.data_changed();
                (reload || asked).then(|| Tell::LiveChanged {
                    live: page.live.clone(),
                    reload,
                })
            })
            .collect()
    }
}

impl Page {
    /// Writes what the page's host logged since the last look to this computer's log, as its
    /// own pages' logs are passed on, and lets the host's lines go past `LOG_KEPT`.
    fn log(&self) {
        let host = &self.answering.host;
        while let Some((line, text)) = host.take_line() {
            eprintln!(
                "phone link\tlive page {}: {} {text}",
                self.live,
                line.name()
            );
        }
        let kept: usize = Line::ALL.iter().map(|line| host.lines(*line).len()).sum();
        if kept > LOG_KEPT {
            host.clear_log();
        }
    }
}

impl Fetch {
    /// The answer: a piece of the body, with the status and headers when it is the first, or
    /// status 410 when the page or the request is no longer run. It reads files and may wait on
    /// a database, so call it off the link's lock.
    pub fn answer(self) -> Tell {
        let Some(page) = &self.page else {
            return gone(&self.live, self.request, self.asked.begins_at());
        };
        match &self.asked {
            Asked::First { url, range } => {
                page.first(&self.live, self.request, url, range.as_deref())
            }
            Asked::More { from } => page.more(&self.live, self.request, *from),
        }
    }
}

impl Asked {
    /// The byte of the body its answer begins at.
    fn begins_at(&self) -> u64 {
        match self {
            Self::First { .. } => 0,
            Self::More { from } => *from,
        }
    }
}

impl std::fmt::Debug for Fetch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Fetch")
            .field("live", &self.live)
            .field("request", &self.request)
            .field("asked", &self.asked)
            .field("runs", &self.page.is_some())
            .finish()
    }
}

/// Two asks are the same when they ask the same of the same page.
impl PartialEq for Fetch {
    fn eq(&self, other: &Self) -> bool {
        let same_page = match (&self.page, &other.page) {
            (Some(one), Some(other)) => Arc::ptr_eq(one, other),
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        self.live == other.live
            && self.request == other.request
            && self.asked == other.asked
            && same_page
    }
}

impl Answering {
    /// Answers request `request` of live page `live`, for `url` with its `Range` header: the
    /// status, headers and first piece of the body the host answers it with. A longer body is
    /// held for the rest before the first piece is sent, so a `fetch-more` always finds it.
    fn first(&self, live: &str, request: u64, url: &str, range: Option<&str>) -> Tell {
        let Reply {
            status,
            headers,
            body,
        } = self.host.answer(url, range);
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
            self.hold(request, body);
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
    fn more(&self, live: &str, request: u64, from: u64) -> Tell {
        let Some(body) = self.held_body(request) else {
            return gone(live, request, from);
        };
        let size = body.length();
        let read = piece(&body, from).filter(|bytes| !bytes.is_empty());
        let ends = read
            .as_ref()
            .is_none_or(|bytes| from + bytes.len() as u64 >= size);
        if ends {
            self.held.relock().retain(|(held, _)| *held != request);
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

    /// The body held for request `request`, which is read with the hold let go.
    fn held_body(&self, request: u64) -> Option<Arc<Body>> {
        let held = self.held.relock();
        let (_, body) = held.iter().find(|(held, _)| *held == request)?;
        Some(Arc::clone(body))
    }

    /// Keeps `body` for the pieces after its first.
    fn hold(&self, request: u64, body: Body) {
        let mut held = self.held.relock();
        held.retain(|(held, _)| *held != request);
        held.push_back((request, Arc::new(body)));
        keep_within(&mut held, HELD_MOST, HELD_BYTES_MOST);
    }
}

/// Lets go of the oldest of `held` until there are no more than `most` and those in memory hold
/// no more than `most_bytes`. The newest stays, whatever it holds: it is the one being sent.
fn keep_within(held: &mut VecDeque<(u64, Arc<Body>)>, most: usize, most_bytes: u64) {
    let in_memory = |held: &VecDeque<(u64, Arc<Body>)>| -> u64 {
        held.iter()
            .map(|(_, body)| match body.as_ref() {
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
