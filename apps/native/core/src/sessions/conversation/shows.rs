//! Which of its two faces a session shows: its conversation or its terminal (ADR-0020).
//!
//! A session shows its conversation once something was said in it, and its terminal by itself
//! while its agent asks the person something, since the agent's own dialog is where that is
//! answered. The person turns either over with the View menu's command, and what they chose
//! holds: for the terminal, until they turn it back; for the conversation under a question,
//! until the question is answered. A command of the agent's own that it answers in its
//! terminal, with a list to pick from or a page of its own (`commands::Answers`), has the
//! terminal show until the person next says something.

/// A session's face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Terminal,
    Conversation,
}

/// What is known of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    /// Something was said in a conversation of its agent's that is read on this computer, the
    /// one it is in or one it was in before (the agent began anew). It is not while no agent
    /// runs in it, or one that keeps no history that can be read, or the session runs on
    /// another computer.
    pub said: bool,
    /// Its agent asks the person for leave or an answer.
    pub asks: bool,
}

/// What the person chose for a session with the command that turns it over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    /// The terminal, while the agent asks nothing.
    terminal: bool,
    /// The conversation, under the question the agent asks now.
    reads_on: bool,
    /// The terminal, for a command of the agent's own the person began: the moment of the
    /// conversation it was begun at (`settled`).
    command: Option<u64>,
}

impl Chosen {
    /// The choice as it stands for a session that asks or not, at `moment` of its
    /// conversation, which is another once the person says something more or the agent is in
    /// another conversation: one made under a question ends with the question, and a command
    /// with its moment.
    pub fn settled(self, asks: bool, moment: u64) -> Self {
        Self {
            reads_on: self.reads_on && asks,
            command: self.command.filter(|begun| *begun == moment),
            ..self
        }
    }

    /// The choice once the person begins a command of the agent's own at `moment`.
    pub fn commanding(self, moment: u64) -> Self {
        Self {
            command: Some(moment),
            ..self
        }
    }

    /// The face a session shows.
    pub fn shows(self, known: Known) -> Face {
        let conversation = match known {
            Known { said: false, .. } => false,
            _ if self.command.is_some() => false,
            Known { asks: true, .. } => self.reads_on,
            Known { asks: false, .. } => !self.terminal,
        };
        if conversation {
            Face::Conversation
        } else {
            Face::Terminal
        }
    }

    /// The choice after the person turns the session over. `None` when it has only its
    /// terminal to show.
    pub fn turned(self, known: Known) -> Option<Self> {
        known.said.then_some(if self.command.is_some() {
            Self {
                command: None,
                ..self
            }
        } else if known.asks {
            Self {
                reads_on: !self.reads_on,
                ..self
            }
        } else {
            Self {
                terminal: !self.terminal,
                ..self
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNSAID: Known = Known {
        said: false,
        asks: false,
    };
    const SAID: Known = Known {
        said: true,
        asks: false,
    };
    const ASKS: Known = Known {
        said: true,
        asks: true,
    };

    #[test]
    fn a_session_shows_its_conversation_once_something_is_said_and_its_terminal_to_be_answered() {
        let nothing = Chosen::default();
        let table = [
            // No agent, no history that reads, another computer, or nothing said yet.
            (UNSAID, Face::Terminal),
            (
                Known {
                    said: false,
                    asks: true,
                },
                Face::Terminal,
            ),
            (SAID, Face::Conversation),
            // The agent's own dialog is where it is answered.
            (ASKS, Face::Terminal),
        ];
        for (known, face) in table {
            assert_eq!(nothing.shows(known), face, "{known:?}");
        }
    }

    #[test]
    fn a_session_turned_over_shows_the_other_face_until_it_is_turned_back() {
        let turned = Chosen::default().turned(SAID).expect("two faces");
        assert_eq!(turned.shows(SAID), Face::Terminal);
        // It asks and is answered: the terminal still, as the person chose.
        assert_eq!(turned.settled(true, 0).shows(ASKS), Face::Terminal);
        assert_eq!(turned.settled(false, 0).shows(SAID), Face::Terminal);
        let back = turned.turned(SAID).expect("two faces");
        assert_eq!(back, Chosen::default());
        assert_eq!(back.shows(SAID), Face::Conversation);
    }

    #[test]
    fn a_question_turned_over_is_read_on_until_it_is_answered() {
        let reads = Chosen::default().turned(ASKS).expect("two faces");
        assert_eq!(reads.shows(ASKS), Face::Conversation);
        // Turned back, to answer.
        assert_eq!(reads.turned(ASKS), Some(Chosen::default()));
        // Answered: the conversation, by itself; and the next question shows the terminal.
        let answered = reads.settled(false, 0);
        assert_eq!(answered, Chosen::default());
        assert_eq!(answered.shows(SAID), Face::Conversation);
        assert_eq!(answered.settled(true, 0).shows(ASKS), Face::Terminal);
    }

    #[test]
    fn a_question_turned_over_leaves_what_was_chosen_for_the_rest() {
        let terminal = Chosen::default().turned(SAID).expect("two faces");
        let reads = terminal.turned(ASKS).expect("two faces");
        assert_eq!(reads.shows(ASKS), Face::Conversation);
        assert_eq!(reads.settled(false, 0).shows(SAID), Face::Terminal);
    }

    #[test]
    fn a_command_of_the_agent_s_own_shows_the_terminal_until_something_more_is_said() {
        let commanding = Chosen::default().commanding(7);
        // While it is typed and picked from, and after it is done.
        assert_eq!(commanding.settled(false, 7).shows(SAID), Face::Terminal);
        assert_eq!(commanding.settled(true, 7).shows(ASKS), Face::Terminal);
        // The person says something more, or the command opened another conversation.
        let after = commanding.settled(false, 8);
        assert_eq!(after, Chosen::default());
        assert_eq!(after.shows(SAID), Face::Conversation);
        // Turned over, it is the conversation again at once.
        assert_eq!(commanding.turned(SAID), Some(Chosen::default()));
    }

    #[test]
    fn a_session_with_nothing_said_has_only_its_terminal() {
        assert_eq!(Chosen::default().turned(UNSAID), None);
    }
}
