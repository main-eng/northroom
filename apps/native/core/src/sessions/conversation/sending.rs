//! The button at the right end of a message box: when the box has it, and what it does.
//!
//! It is there while there is something to say or an agent to stop, and at no other time: with an
//! empty box and an agent at rest it would do nothing, so the microphone is the last thing in the
//! box. While the person is heard the box keeps the buttons it had, so the microphone stays under
//! the pointer that will press it again, and that press never says the words by mistake.

use std::time::{Duration, Instant};

/// How long after something was said its agent is taken to work on it, though it has not said so
/// yet: the button stays, and does not go and come back.
const WAITS: Duration = Duration::from_secs(2);

/// What the button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sends {
    /// Says what is in the box to the agent, as Return does: something is typed or attached, or
    /// the person is heard, which a press ends.
    Says,
    /// Has the agent stop what it does, as Escape does: it works, and nothing is there to say.
    Stops,
}

/// What the button depends on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Now {
    /// Something is typed or attached.
    pub holds: bool,
    /// The agent works.
    pub works: bool,
    /// The person is heard, or what they said is being written down.
    pub heard: bool,
}

/// The button of one box, as last settled.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sending {
    does: Option<Sends>,
    /// When something was last said, until the agent works on it.
    said: Option<Instant>,
}

impl Sending {
    /// What the button does, or `None` while the box has none.
    pub fn does(&self) -> Option<Sends> {
        self.does
    }

    /// What was in the box was said at `at`.
    pub fn said(&mut self, at: Instant) {
        self.said = Some(at);
    }

    /// Settles the button for a box as it is `now`, at `at`. In how long it is to be settled again
    /// though nothing else changes: the agent did not work on what was said.
    pub fn settle(&mut self, now: Now, at: Instant) -> Option<Duration> {
        let waits = self
            .said
            .filter(|_| !now.works)
            .and_then(|said| (said + WAITS).checked_duration_since(at))
            .filter(|left| !left.is_zero());
        if waits.is_none() {
            self.said = None;
        }
        let stays = match now.heard {
            true => self.does.is_some(),
            false => now.works || waits.is_some(),
        };
        let says = now.holds || now.heard;
        self.does = (now.holds || stays).then_some(if says { Sends::Says } else { Sends::Stops });
        waits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: Now = Now {
        holds: false,
        works: false,
        heard: false,
    };
    const HOLDS: Now = Now {
        holds: true,
        ..REST
    };
    const WORKS: Now = Now {
        works: true,
        ..REST
    };
    const HEARD: Now = Now {
        heard: true,
        ..REST
    };

    /// What the button does after each of `each`, settled one after the other.
    fn settled(each: &[Now]) -> Vec<Option<Sends>> {
        let (mut sending, at) = (Sending::default(), Instant::now());
        let settle = |now: &Now| {
            sending.settle(*now, at);
            sending.does()
        };
        each.iter().map(settle).collect()
    }

    #[test]
    fn it_is_there_while_there_is_something_to_say_or_to_stop() {
        let (says, stops) = (Some(Sends::Says), Some(Sends::Stops));
        assert_eq!(settled(&[REST, HOLDS, REST]), [None, says, None]);
        // What is typed while the agent works is said, and not in its way.
        let both = Now {
            works: true,
            ..HOLDS
        };
        assert_eq!(
            settled(&[WORKS, both, WORKS, REST]),
            [stops, says, stops, None]
        );
    }

    #[test]
    fn it_neither_comes_nor_goes_under_the_pointer_while_the_person_is_heard() {
        let says = Some(Sends::Says);
        let heard_while = |now: Now| Now { heard: true, ..now };
        // From an empty box it does not come, though the agent begins to work, until there are
        // words.
        assert_eq!(
            settled(&[REST, HEARD, heard_while(WORKS), HOLDS]),
            [None, None, None, says]
        );
        // Beside an agent at work it stays, though that ends, and a press ends the listening.
        assert_eq!(
            settled(&[WORKS, heard_while(WORKS), HEARD, REST]),
            [Some(Sends::Stops), says, says, None]
        );
        // A second sentence, after words that are there.
        assert_eq!(settled(&[HOLDS, heard_while(HOLDS)]), [says, says]);
    }

    #[test]
    fn it_stays_between_what_was_said_and_the_agent_working_on_it() {
        let (mut sending, said) = (Sending::default(), Instant::now());
        let after = |millis| said + Duration::from_millis(millis);
        sending.settle(HOLDS, said);
        sending.said(said);
        let wait = sending.settle(REST, after(100));
        assert_eq!(sending.does(), Some(Sends::Stops));
        assert_eq!(wait, Some(Duration::from_millis(1900)));
        // Once it has worked, it is over as it ends.
        assert_eq!(sending.settle(WORKS, after(300)), None);
        assert_eq!(sending.does(), Some(Sends::Stops));
        sending.settle(REST, after(400));
        assert_eq!(sending.does(), None);
        // An agent that never does is not waited for.
        sending.said(said);
        assert_eq!(sending.settle(REST, after(2000)), None);
        assert_eq!(sending.does(), None);
    }
}
