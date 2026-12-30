//! What the pages shown here of another computer's drive ask of its databases (ADR-0032). That
//! computer answers: a copy of a database would lack what its last writer still keeps beside it,
//! and what a page writes would go back as a whole file, over what was written there meanwhile.
//!
//! A page that asks runs there as a live page as well (`remote::live`), as one on a phone does, and
//! only its questions go there: its files are read here. That computer then says when a database it
//! asked changes. No question is sent twice, since it may have written something: one whose link
//! went is not answered, and the page is told to ask again once there is another.

use super::Linked;
use crate::remote::live::GONE;
use crate::remote::protocol::Ask;
use crate::Relock;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Weak;
use std::time::{Duration, Instant};

/// How long a question waits for its answer: longer than that computer waits for a database that
/// is in use. And how long a link that went, or is being opened, is waited for: once it has been
/// away this long, a question is not answered at once.
const PATIENCE: Duration = Duration::from_secs(15);

/// The pages of one computer's drive that asked something of its databases.
pub(super) struct Pages {
    pages: Vec<Page>,
    /// How many pages and questions there were: each is named by its number.
    count: u64,
    /// Since when there is no link to a computer that runs live pages; `None` while one is open.
    away_since: Option<Instant>,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            pages: Vec::new(),
            count: 0,
            away_since: Some(Instant::now()),
        }
    }
}

struct Page {
    id: u64,
    /// Its HTML file, by its path there.
    file: String,
    runs: Runs,
    questions: Vec<Question>,
    /// A question of it was answered, or given up on.
    asked_before: bool,
    /// It is to ask again.
    changed: bool,
}

/// Whether a page runs there.
#[derive(PartialEq, Eq)]
enum Runs {
    Not,
    /// It was asked to.
    Asked,
    /// By this name.
    As(String),
}

struct Question {
    request: u64,
    url: String,
    answer: Sender<Answer>,
    sent: bool,
    /// The page it was asked of ran there no more, and it was sent again.
    again: bool,
    /// What came of its answer.
    came: Vec<u8>,
}

type Answer = Result<Vec<u8>, NoAnswer>;

/// Why a question has no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoAnswer {
    /// That computer was not asked.
    NotAsked,
    /// It was asked, and may have done what it was asked to.
    NotHeard,
}

impl NoAnswer {
    /// What the page is told of the computer called `name`.
    fn says(self, name: &str) -> String {
        match self {
            NoAnswer::NotAsked => format!("{name} is out of reach"),
            NoAnswer::NotHeard => {
                format!("{name} did not answer. If this was a change, it may be saved there.")
            }
        }
    }
}

/// A piece of the answer to a question.
pub(super) struct Piece<'a> {
    pub live: &'a str,
    pub request: u64,
    pub status: Option<u16>,
    pub from: u64,
    pub size: u64,
    pub data: &'a str,
}

impl Page {
    /// What is to be said there for the questions that wait.
    fn asks(&mut self, linked: bool) -> Vec<Ask> {
        if !linked || self.questions.iter().all(|question| question.sent) {
            return Vec::new();
        }
        match &self.runs {
            Runs::Asked => Vec::new(),
            Runs::Not => {
                self.runs = Runs::Asked;
                vec![Ask::Live {
                    file: self.file.clone(),
                }]
            }
            Runs::As(live) => {
                let waiting = self.questions.iter_mut().filter(|one| !one.sent);
                let asks = waiting.map(|question| {
                    question.sent = true;
                    Ask::Fetch {
                        live: live.clone(),
                        request: question.request,
                        url: question.url.clone(),
                        range: None,
                    }
                });
                asks.collect()
            }
        }
    }

    /// Lets go of the questions that `are` so: who asked hears that no answer comes.
    fn give_up(&mut self, are: impl Fn(&Question) -> bool) {
        for question in self.questions.extract_if(.., |question| are(question)) {
            self.asked_before = true;
            let why = match question.sent {
                true => NoAnswer::NotHeard,
                false => NoAnswer::NotAsked,
            };
            // Who asked may have stopped waiting.
            let _ = question.answer.send(Err(why));
        }
    }
}

impl Pages {
    fn is_linked(&self) -> bool {
        self.away_since.is_none()
    }

    /// How long a question asked at `now` waits to be sent and answered.
    fn patience(&self, now: Instant) -> Duration {
        let away = self.away_since.map(|since| now.duration_since(since));
        PATIENCE.saturating_sub(away.unwrap_or_default())
    }

    fn number(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    /// A page of the HTML file at `file` there is shown here. Returns its number.
    fn open(&mut self, file: String) -> u64 {
        let id = self.number();
        self.pages.push(Page {
            id,
            file,
            runs: Runs::Not,
            questions: Vec::new(),
            asked_before: false,
            changed: false,
        });
        id
    }

    fn page(&mut self, id: u64) -> Option<&mut Page> {
        self.pages.iter_mut().find(|page| page.id == id)
    }

    fn close(&mut self, id: u64) -> Option<Ask> {
        let at = self.pages.iter().position(|page| page.id == id)?;
        match self.pages.remove(at).runs {
            Runs::As(live) => Some(Ask::CloseLive { live }),
            // It is closed once it is known by which name it runs (`runs_as`).
            Runs::Not | Runs::Asked => None,
        }
    }

    /// Page `id` asks what `url` says. Returns the question's number, and what is to be said.
    fn ask(&mut self, id: u64, url: &str, answer: Sender<Answer>) -> (u64, Vec<Ask>) {
        let (request, linked) = (self.number(), self.is_linked());
        let Some(page) = self.page(id) else {
            return (request, Vec::new());
        };
        page.questions.push(Question {
            request,
            url: url.to_owned(),
            answer,
            sent: false,
            again: false,
            came: Vec::new(),
        });
        (request, page.asks(linked))
    }

    /// Nobody waits for the answer to question `request` of page `id` any more.
    fn give_up(&mut self, id: u64, request: u64) {
        if let Some(page) = self.page(id) {
            page.give_up(|question| question.request == request);
        }
    }

    /// How much longer question `request` of page `id` waits, which `waited` so long with no
    /// answer. Where the link came meanwhile it was sent then, and may do something: it has the
    /// time any other has. Where it did not, the question is given up on.
    fn waits_on(&mut self, id: u64, request: u64, waited: Duration) -> Option<Duration> {
        if !self.is_linked() {
            self.give_up(id, request);
            return None;
        }
        (waited < PATIENCE).then_some(PATIENCE)
    }

    /// The link opened. A page that asked before may have missed a change, or its answer.
    pub(super) fn link_came(&mut self) -> Vec<Ask> {
        self.away_since = None;
        for page in &mut self.pages {
            page.changed |= page.asked_before;
        }
        self.pages
            .iter_mut()
            .flat_map(|page| page.asks(true))
            .collect()
    }

    /// The link went, or a try to open one failed.
    pub(super) fn link_went(&mut self) {
        self.away_since.get_or_insert_with(Instant::now);
        for page in &mut self.pages {
            page.runs = Runs::Not;
            page.give_up(|question| question.sent);
        }
    }

    /// The HTML file at `file` runs there as `live`.
    pub(super) fn runs_as(&mut self, file: &str, live: String) -> Vec<Ask> {
        let linked = self.is_linked();
        let Some(page) = self.asked_to_run(file) else {
            return vec![Ask::CloseLive { live }];
        };
        page.runs = Runs::As(live);
        page.asks(linked)
    }

    /// There is no HTML file at `file` there.
    pub(super) fn does_not_run(&mut self, file: &str) {
        if let Some(page) = self.asked_to_run(file) {
            page.runs = Runs::Not;
            page.give_up(|_| true);
        }
    }

    fn asked_to_run(&mut self, file: &str) -> Option<&mut Page> {
        let mut pages = self.pages.iter_mut();
        pages.find(|page| page.runs == Runs::Asked && page.file == file)
    }

    /// Something a page that runs there as `live` read was changed. False when there is none.
    pub(super) fn changed(&mut self, live: &str) -> bool {
        let runs = |page: &&mut Page| matches!(&page.runs, Runs::As(name) if name == live);
        let page = self.pages.iter_mut().find(runs);
        page.map(|page| page.changed = true).is_some()
    }

    /// A piece of an answer came. Whether a page is to ask again for it, and what is to be said.
    pub(super) fn came(&mut self, piece: &Piece) -> (bool, Vec<Ask>) {
        let linked = self.is_linked();
        let asked = |page: &&mut Page| {
            let mut questions = page.questions.iter();
            questions.any(|question| question.request == piece.request)
        };
        let Some(page) = self.pages.iter_mut().find(asked) else {
            // Nobody waited for it so long. What it did there, the page has yet to see.
            return (self.changed(piece.live), Vec::new());
        };
        let asks = match piece.status {
            Some(GONE) => page.runs_no_more(piece, linked),
            _ => page.adds(piece).into_iter().collect(),
        };
        (false, asks)
    }
}

impl Page {
    /// That computer closed the page before it saw the question of `piece`: the page runs there
    /// anew, and the question is asked once more.
    fn runs_no_more(&mut self, piece: &Piece, linked: bool) -> Vec<Ask> {
        if matches!(&self.runs, Runs::As(live) if live == piece.live) {
            self.runs = Runs::Not;
        }
        let mut questions = self.questions.iter_mut();
        if let Some(question) = questions.find(|one| one.request == piece.request) {
            question.sent = false;
            if std::mem::replace(&mut question.again, true) {
                self.give_up(|question| question.request == piece.request);
            }
        }
        self.asks(linked)
    }

    /// Adds `piece` to the answer it is of, and answers with the whole once it is. Returns what is
    /// asked for the rest.
    fn adds(&mut self, piece: &Piece) -> Option<Ask> {
        let mut questions = self.questions.iter_mut();
        let question = questions.find(|one| one.request == piece.request)?;
        let read = crate::remote::bytes::read(piece.data);
        let goes_on = piece.status.is_none_or(|status| status == 200)
            && piece.from == question.came.len() as u64;
        let more = read.filter(|bytes| goes_on && (!bytes.is_empty() || piece.size == 0));
        let Some(more) = more else {
            self.give_up(|question| question.request == piece.request);
            return None;
        };
        question.came.extend(more);
        let held = question.came.len() as u64;
        if held < piece.size {
            return Some(Ask::FetchMore {
                live: piece.live.to_owned(),
                request: piece.request,
                from: held,
            });
        }
        // Who asked may have stopped waiting.
        let _ = question.answer.send(Ok(std::mem::take(&mut question.came)));
        self.questions.retain(|one| one.request != piece.request);
        self.asked_before = true;
        None
    }
}

/// A page shown here of another computer's drive, as what it asks of its databases goes there.
pub struct FarPage {
    linked: Weak<Linked>,
    id: u64,
}

impl FarPage {
    /// The page of the HTML file `here`, when it is of the drive `linked` keeps.
    pub(super) fn of(linked: &std::sync::Arc<Linked>, here: &std::path::Path) -> Option<Self> {
        let file = linked.drive.there(here)?;
        Some(Self {
            linked: std::sync::Arc::downgrade(linked),
            id: linked.pages.relock().open(file),
        })
    }

    /// What that computer answers to the page's request for `url`. It waits for that, so not for
    /// the window's thread.
    pub fn ask(&self, url: &str) -> Result<String, String> {
        let unpaired = || "the page's computer is not paired with any more".to_owned();
        let linked = self.linked.upgrade().ok_or_else(unpaired)?;
        let (answer, answered) = channel();
        let patience = linked.pages.relock().patience(Instant::now());
        let request = linked.say_of_pages(|pages| pages.ask(self.id, url, answer));
        let mut came = answered.recv_timeout(patience);
        if came == Err(RecvTimeoutError::Timeout) {
            let more = linked.pages.relock().waits_on(self.id, request, patience);
            came = more.map_or(came, |more| answered.recv_timeout(more));
            linked.pages.relock().give_up(self.id, request);
            // What came as it was given up on, or why nothing did.
            came = came.or_else(|_| answered.recv_timeout(Duration::ZERO));
        }
        let answer = came.unwrap_or(Err(NoAnswer::NotAsked));
        let text = answer.and_then(|it| String::from_utf8(it).map_err(|_| NoAnswer::NotHeard));
        text.map_err(|why| why.says(&linked.computer.relock().name))
    }

    /// Whether the page is to ask again: something else changed a database it asked, or may have.
    /// Each change is told once.
    pub fn changed(&self) -> bool {
        let Some(linked) = self.linked.upgrade() else {
            return false;
        };
        let mut pages = linked.pages.relock();
        let page = pages.page(self.id);
        page.is_some_and(|page| std::mem::take(&mut page.changed))
    }
}

impl Drop for FarPage {
    fn drop(&mut self) {
        if let Some(linked) = self.linked.upgrade() {
            linked.say_of_pages(|pages| ((), pages.close(self.id).into_iter().collect()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, TryRecvError};

    const FILE: &str = "/Work/Tasks.html";

    /// One page, which asked one question, once the link came.
    fn asked() -> (Pages, u64, Receiver<Answer>) {
        let mut pages = Pages::default();
        let id = pages.open(FILE.to_owned());
        let (answer, answered) = channel();
        let (_, asks) = pages.ask(id, "nr://files/__nr/sql?q=1", answer);
        assert!(asks.is_empty(), "there is no link yet");
        let live = Ask::Live {
            file: FILE.to_owned(),
        };
        assert_eq!(pages.link_came(), [live]);
        (pages, id, answered)
    }

    fn fetch(live: &str, request: u64) -> Ask {
        Ask::Fetch {
            live: live.to_owned(),
            request,
            url: "nr://files/__nr/sql?q=1".to_owned(),
            range: None,
        }
    }

    fn piece<'a>(live: &'a str, status: Option<u16>, from: u64, data: &'a str) -> Piece<'a> {
        Piece {
            live,
            request: 2,
            status,
            from,
            size: 6,
            data,
        }
    }

    #[test]
    fn an_answer_in_pieces_is_whole_and_the_page_hears_of_changes() {
        let (mut pages, id, answered) = asked();
        assert_eq!(pages.runs_as(FILE, "l1".to_owned()), [fetch("l1", 2)]);
        let written = crate::remote::bytes::written;
        let more = pages.came(&piece("l1", Some(200), 0, &written(b"one")));
        let rest = Ask::FetchMore {
            live: "l1".to_owned(),
            request: 2,
            from: 3,
        };
        assert_eq!(more, (false, vec![rest]));
        let more = pages.came(&piece("l1", None, 3, &written(b"two")));
        assert_eq!(more, (false, Vec::new()));
        assert_eq!(answered.try_recv(), Ok(Ok(b"onetwo".to_vec())));

        assert!(!pages.page(id).unwrap().changed);
        assert!(pages.changed("l1") && !pages.changed("l2"));
        assert!(std::mem::take(&mut pages.page(id).unwrap().changed));
        let closed = Ask::CloseLive {
            live: "l1".to_owned(),
        };
        assert_eq!(pages.close(id), Some(closed));
    }

    /// It may have written something, so it is not asked twice.
    #[test]
    fn a_question_whose_link_went_is_let_go_and_the_page_asks_again_on_the_next() {
        let (mut pages, id, answered) = asked();
        pages.runs_as(FILE, "l1".to_owned());
        pages.link_went();
        assert_eq!(answered.try_recv(), Ok(Err(NoAnswer::NotHeard)));
        assert!(pages.link_came().is_empty());
        assert!(pages.page(id).unwrap().changed);
    }

    /// The other computer was busy for longer than the page waited, and then wrote what it was
    /// asked to.
    #[test]
    fn a_page_hears_that_a_late_answer_may_have_changed_something() {
        let (mut pages, id, answered) = asked();
        pages.runs_as(FILE, "l1".to_owned());
        assert_eq!(pages.waits_on(id, 2, PATIENCE), None);
        pages.give_up(id, 2);
        assert_eq!(answered.try_recv(), Ok(Err(NoAnswer::NotHeard)));
        let says = NoAnswer::NotHeard.says("Desktop");
        assert!(says.starts_with("Desktop did not answer") && says.contains("may be saved"));

        assert!(!pages.page(id).unwrap().changed);
        let late = piece("l1", Some(200), 0, "");
        assert_eq!(pages.came(&late), (true, Vec::new()));
        assert!(std::mem::take(&mut pages.page(id).unwrap().changed));
        // Not once the page is shown no more.
        pages.close(id);
        assert_eq!(pages.came(&late), (false, Vec::new()));
    }

    /// A page may ask again and again of a computer that is off all day.
    #[test]
    fn a_question_waits_only_as_long_as_a_link_that_went_is_waited_for() {
        let mut pages = Pages::default();
        let id = pages.open(FILE.to_owned());
        let away = |pages: &Pages| pages.away_since.expect("there is no link");
        let since = away(&pages);
        assert_eq!(pages.patience(since), PATIENCE);
        assert_eq!(pages.patience(since + PATIENCE / 3), PATIENCE * 2 / 3);
        pages.link_went();
        assert_eq!(away(&pages), since, "a try that failed is no new wait");
        assert_eq!(pages.patience(since + PATIENCE * 2), Duration::ZERO);

        // One that is given up on is asked again once the link comes, and none is while it is open.
        let (answer, answered) = channel();
        let (request, _) = pages.ask(id, "nr://files/__nr/sql?q=1", answer);
        assert_eq!(pages.waits_on(id, request, PATIENCE / 3), None);
        assert_eq!(answered.try_recv(), Ok(Err(NoAnswer::NotAsked)));
        pages.link_came();
        assert!(pages.page(id).unwrap().changed);
        let (answer, answered) = channel();
        let (request, _) = pages.ask(id, "nr://files/__nr/sql?q=1", answer);
        // Sent just now, however long it had waited for the link.
        assert_eq!(pages.waits_on(id, request, PATIENCE / 3), Some(PATIENCE));
        assert_eq!(pages.waits_on(id, request, PATIENCE), None);
        assert_eq!(answered.try_recv(), Err(TryRecvError::Empty));
        assert_eq!(pages.patience(Instant::now()), PATIENCE);
    }

    /// A computer runs so many pages for a device at once, and says nothing as it closes one.
    #[test]
    fn a_page_closed_there_runs_anew_and_its_question_is_asked_once_more() {
        let (mut pages, _, answered) = asked();
        pages.runs_as(FILE, "l1".to_owned());
        let live = Ask::Live {
            file: FILE.to_owned(),
        };
        assert_eq!(pages.came(&piece("l1", Some(GONE), 0, "")).1, [live]);
        assert_eq!(pages.runs_as(FILE, "l2".to_owned()), [fetch("l2", 2)]);
        assert_eq!(answered.try_recv(), Err(TryRecvError::Empty));
        assert!(pages.came(&piece("l2", Some(GONE), 0, "")).1.is_empty());
        assert_eq!(answered.try_recv(), Ok(Err(NoAnswer::NotAsked)));
    }

    #[test]
    fn a_page_closed_here_before_it_ran_there_is_closed_there_too() {
        let (mut pages, id, _answered) = asked();
        assert_eq!(pages.close(id), None);
        let closed = Ask::CloseLive {
            live: "l1".to_owned(),
        };
        assert_eq!(pages.runs_as(FILE, "l1".to_owned()), [closed]);
    }

    #[test]
    fn a_page_whose_file_is_not_there_hears_so_at_once() {
        let (mut pages, _, answered) = asked();
        pages.does_not_run(FILE);
        assert_eq!(answered.try_recv(), Ok(Err(NoAnswer::NotAsked)));
    }
}
