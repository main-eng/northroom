//! When a file or a web address another program opens shows at once, and when it waits in its tab
//! (`Opening`).
//!
//! The person decides what the window shows. A file an agent opens while they work in the window
//! waits beside the tab in use, marked, and they go to it when they choose. A file they open
//! themselves from another app (a double-click in the Finder, a link in Mail) brings the window
//! forward, and that open shows at once. The two arrive the same way (`open -a Northroom <path>`),
//! so the window's coming forward tells them apart: an open within `BROUGHT_FORWARD` of it, on
//! either side, is the one that brought it. An agent that opens with `open -g` leaves the window
//! where it is, so its file waits whether the person is in the window or not.

use super::Opening;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How near an open and the window's coming forward must be, either way round, for the open to
/// be what brought the window forward. The system sends the two separately, and either may come
/// first.
const BROUGHT_FORWARD: Duration = Duration::from_secs(1);

/// What another program opened here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arrival {
    File(PathBuf),
    /// A web address.
    Page(String),
}

/// What the window knows of its coming forward and of what was opened while it was away.
#[derive(Debug, Default)]
pub struct Arrivals {
    /// When the window last came forward; `None` while another app is in use.
    forward_since: Option<Instant>,
    /// The last thing opened while the window was away, and when, so the window coming forward
    /// right after shows it.
    away_opened: Option<(Arrival, Instant)>,
}

impl Arrivals {
    pub const fn new() -> Self {
        Self {
            forward_since: None,
            away_opened: None,
        }
    }

    /// Where `arrival`, opened by another program at `now`, goes among the tabs: in front when the
    /// window has just come forward, behind otherwise. One opened while the window is away is
    /// kept, so the window coming forward right after can show it (`came_forward`).
    pub fn opening(&mut self, arrival: &Arrival, now: Instant) -> Opening {
        match self.forward_since {
            Some(since) if now.saturating_duration_since(since) <= BROUGHT_FORWARD => {
                Opening::Front
            }
            Some(_) => Opening::Behind,
            None => {
                self.away_opened = Some((arrival.clone(), now));
                Opening::Behind
            }
        }
    }

    /// The window came forward at `now`. Returns what was opened just before, which brought it
    /// forward and is to show now.
    pub fn came_forward(&mut self, now: Instant) -> Option<Arrival> {
        self.forward_since = Some(now);
        let (arrival, at) = self.away_opened.take()?;
        (now.saturating_duration_since(at) <= BROUGHT_FORWARD).then_some(arrival)
    }

    /// Another app is in use from now on.
    pub fn went_back(&mut self) {
        self.forward_since = None;
    }
}

/// How soon a file handed to its own application is back when that application is Northroom.
const COMES_BACK: Duration = Duration::from_secs(5);
/// Two presses on the same file this near are one double click.
const ONE_PRESS: Duration = Duration::from_millis(500);

/// The file last handed to its own application (`FileRead::External`), and when.
#[derive(Debug, Default)]
pub struct HandedOn(Option<(PathBuf, Instant)>);

impl HandedOn {
    pub const fn new() -> Self {
        Self(None)
    }

    /// Whether to hand `path` on at `now`. Not when it just was: a person used to a desktop
    /// presses a button twice as they do an icon, and that is one application to open.
    pub fn hand(&mut self, path: &Path, now: Instant) -> bool {
        let goes = !self.was(path, now, ONE_PRESS);
        if goes {
            self.0 = Some((path.to_owned(), now));
        }
        goes
    }

    /// Whether `path`, opened here by another program at `now`, is the file handed on coming
    /// straight back: the system has no application for it but Northroom, which shows nothing of
    /// it either.
    pub fn came_back(&mut self, path: &Path, now: Instant) -> bool {
        let back = self.was(path, now, COMES_BACK);
        if back {
            self.0 = None;
        }
        back
    }

    fn was(&self, path: &Path, now: Instant, within: Duration) -> bool {
        self.0.as_ref().is_some_and(|(handed, at)| {
            handed == path && now.saturating_duration_since(*at) <= within
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_handed_on_goes_once_a_double_click_and_is_known_when_it_comes_back() {
        let start = Instant::now();
        let after = |milliseconds| start + Duration::from_millis(milliseconds);
        let (book, disk) = (Path::new("/drive/Book.epub"), Path::new("/drive/App.dmg"));
        let mut handed = HandedOn::new();
        assert!(!handed.came_back(book, start), "nothing was handed on");
        assert!(handed.hand(book, start));
        assert!(!handed.hand(book, after(200)), "the second of two presses");
        assert!(!handed.came_back(disk, after(300)), "another file");
        assert!(handed.came_back(book, after(900)));
        assert!(!handed.came_back(book, after(901)), "said once");
        assert!(handed.hand(book, after(1000)));
        assert!(handed.hand(disk, after(1100)), "another file at once");
        assert!(handed.hand(book, after(1200)));
        assert!(
            !handed.came_back(book, after(60_000)),
            "opened from another program a minute on"
        );
    }

    fn plan() -> Arrival {
        Arrival::File(PathBuf::from("/drive/Plans/plan.html"))
    }

    #[test]
    fn a_file_opened_while_the_person_works_in_the_window_waits() {
        let start = Instant::now();
        let mut arrivals = Arrivals::new();
        assert_eq!(arrivals.came_forward(start), None);
        let later = start + Duration::from_secs(30);
        assert_eq!(arrivals.opening(&plan(), later), Opening::Behind);
    }

    #[test]
    fn a_file_that_brought_the_window_forward_shows_at_once() {
        let start = Instant::now();
        let mut arrivals = Arrivals::new();
        arrivals.came_forward(start);
        let just_after = start + Duration::from_millis(200);
        assert_eq!(arrivals.opening(&plan(), just_after), Opening::Front);
    }

    #[test]
    fn a_file_opened_just_before_the_window_comes_forward_shows_then() {
        let start = Instant::now();
        let mut arrivals = Arrivals::new();
        assert_eq!(arrivals.opening(&plan(), start), Opening::Behind);
        let just_after = start + Duration::from_millis(300);
        assert_eq!(arrivals.came_forward(just_after), Some(plan()));
    }

    #[test]
    fn a_file_opened_while_away_still_waits_when_the_person_comes_back_later() {
        let start = Instant::now();
        let mut arrivals = Arrivals::new();
        assert_eq!(arrivals.opening(&plan(), start), Opening::Behind);
        let much_later = start + Duration::from_secs(20);
        assert_eq!(arrivals.came_forward(much_later), None);
    }

    #[test]
    fn a_file_opened_after_the_window_went_back_waits() {
        let start = Instant::now();
        let mut arrivals = Arrivals::new();
        arrivals.came_forward(start);
        arrivals.went_back();
        let just_after = start + Duration::from_millis(200);
        assert_eq!(arrivals.opening(&plan(), just_after), Opening::Behind);
    }

    #[test]
    fn a_file_is_shown_by_coming_forward_once() {
        let start = Instant::now();
        let mut arrivals = Arrivals::new();
        arrivals.opening(&plan(), start);
        let just_after = start + Duration::from_millis(100);
        assert_eq!(arrivals.came_forward(just_after), Some(plan()));
        arrivals.went_back();
        assert_eq!(arrivals.came_forward(just_after), None);
    }
}
