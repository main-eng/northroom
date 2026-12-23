//! Whether the person is typing: what they write in does not turn from light to dark under their
//! hands (`Settings::look_up`), and the theme they look at is brought up to date only once they
//! rest.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    Typing,
    Resting,
}

#[derive(Debug, Default)]
pub struct Hands {
    /// When they last pressed a key.
    typed: Option<Instant>,
    /// Whether the theme in use has another version in the library and waits for them to rest.
    theme_waits: bool,
}

impl Hands {
    pub const fn new() -> Self {
        Self {
            typed: None,
            theme_waits: false,
        }
    }

    /// They pressed a key at `now`.
    pub fn press(&mut self, now: Instant) {
        self.typed = Some(now);
    }

    /// What they do at `now`: they rest once they pressed no key for `pause`.
    pub fn at(&self, now: Instant, pause: Duration) -> Rest {
        match self.typed {
            Some(typed) if now.saturating_duration_since(typed) < pause => Rest::Typing,
            _ => Rest::Resting,
        }
    }

    pub fn theme_waits(&self) -> bool {
        self.theme_waits
    }

    /// Whether the theme in use `waits` from now on. Whether it began to.
    pub fn let_theme_wait(&mut self, waits: bool) -> bool {
        !std::mem::replace(&mut self.theme_waits, waits) && waits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_rests_a_minute_after_the_last_key() {
        let minute = Duration::from_secs(60);
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut hands = Hands::new();
        assert_eq!(hands.at(start, minute), Rest::Resting, "no key yet");
        hands.press(start);
        assert_eq!(hands.at(after(59), minute), Rest::Typing);
        assert_eq!(hands.at(after(60), minute), Rest::Resting);
        hands.press(after(50));
        assert_eq!(hands.at(after(60), minute), Rest::Typing);
        assert_eq!(hands.at(after(110), minute), Rest::Resting);
    }

    #[test]
    fn a_theme_begins_to_wait_once() {
        let mut hands = Hands::new();
        assert!(!hands.let_theme_wait(false));
        assert!(hands.let_theme_wait(true) && hands.theme_waits());
        assert!(!hands.let_theme_wait(true), "it waits already");
        assert!(!hands.let_theme_wait(false) && !hands.theme_waits());
    }
}
