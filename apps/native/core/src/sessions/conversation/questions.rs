//! Answering the questions an agent asks together (ADR-0021): one at a time in the list over
//! the message box, each under what it asks. A question is answered by picking one of the
//! answers it offers, or in the person's own words: what is typed in the message box is a
//! row of its own to pick. One that takes any number of answers ticks each as it is picked,
//! and is answered with its last row. The answers go to the agent together, once the last
//! question has one.

use super::commands::Listed;
use crate::sessions::history::{Question, Typed};
use crate::strings;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// The questions of one request, as far as they are answered.
#[derive(Debug, Default)]
pub struct Answering {
    /// The request whose questions these are.
    request: Option<Value>,
    /// The answers so far, each by the name the agent gave its field.
    answers: Map<String, Value>,
    /// How many of the questions are answered or passed over.
    answered: usize,
    /// The answers ticked of a question that takes any number, and whether the person's own
    /// words are among them.
    ticked: BTreeSet<usize>,
    own_ticked: bool,
    /// The answers were sent: nothing more is asked.
    sent: bool,
}

/// What picking a row did.
#[derive(Debug, PartialEq)]
pub enum Picked {
    Nothing,
    /// An answer was ticked, or its tick taken off: the same question is still asked.
    Ticked,
    /// The question is answered, and the next is asked; `in_words` when what was typed in
    /// the message box was the answer.
    Next {
        in_words: bool,
    },
    /// The last question is answered: these are the answers, by field.
    Done {
        answers: Value,
        in_words: bool,
    },
}

/// One row under a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// One of the answers the question offers, by its place among them.
    Offered(usize),
    /// The person's own words, as typed in the message box.
    Own,
    /// Ends a question that takes any number of answers, or one with nothing to ask.
    Done,
    /// Passes over a question that is answered in words only.
    Skip,
}

fn word(key: strings::Key) -> String {
    strings::text(crate::ffi::interface_language(), key).to_owned()
}

/// Whether `typed` answers a question that takes words as `takes` says.
fn answers_in_words(takes: Option<&Typed>, typed: &str) -> bool {
    takes.is_some_and(|takes| {
        !typed.is_empty() && (!takes.number || typed.parse::<f64>().is_ok_and(f64::is_finite))
    })
}

/// The rows under `question` while `typed` is in the message box; under no question, the
/// one row that sends the answers.
fn rows(question: Option<&Question>, typed: &str) -> Vec<Row> {
    let Some(question) = question else {
        return vec![Row::Done];
    };
    let own = answers_in_words(question.typed.as_ref(), typed).then_some(Row::Own);
    if question.picks.is_empty() {
        return own.into_iter().chain([Row::Skip]).collect();
    }
    let offered = (0..question.picks.len()).map(Row::Offered);
    let done = question.many.then_some(Row::Done);
    offered.chain(own).chain(done).collect()
}

/// `typed` as the answer it is to a question that takes words as `takes` says.
fn in_words(takes: &Typed, typed: &str) -> Value {
    let number = typed.parse::<f64>().ok().filter(|_| takes.number);
    number.map_or_else(|| Value::from(typed), Value::from)
}

impl Answering {
    /// Takes up the questions of `request`, from the first, unless they are the ones being
    /// answered.
    fn take_up(&mut self, request: &Value) {
        if self.request.as_ref() != Some(request) {
            *self = Self {
                request: Some(request.clone()),
                ..Self::default()
            };
        }
    }

    /// What the list shows of the `questions` of `request` while `typed` is in the message
    /// box: the question asked now, and its rows. `None` once the answers were sent.
    pub fn listed(
        &mut self,
        request: &Value,
        questions: &[Question],
        typed: &str,
    ) -> Option<(Option<String>, Vec<Listed>)> {
        self.take_up(request);
        if self.sent {
            return None;
        }
        let question = questions.get(self.answered);
        let listed = rows(question, typed)
            .into_iter()
            .map(|row| self.row(row, question, typed))
            .collect();
        Some((question.map(|question| question.text.clone()), listed))
    }

    fn row(&self, row: Row, question: Option<&Question>, typed: &str) -> Listed {
        let ticked = |name: &str, ticked: bool| {
            if !ticked {
                return name.to_owned();
            }
            let language = crate::ffi::interface_language();
            strings::format(
                language,
                strings::key::SESSIONS_AGENT_PICKED,
                &[("name", name)],
            )
        };
        let offered = |at: usize| question.and_then(|question| question.picks.get(at));
        let (name, about) = match row {
            Row::Offered(at) => {
                let pick = offered(at);
                let name = pick.map_or("", |pick| pick.name.as_str());
                let about = pick.map_or("", |pick| pick.about.as_str());
                (ticked(name, self.ticked.contains(&at)), about.to_owned())
            }
            Row::Own => (
                ticked(typed, self.own_ticked),
                word(strings::key::SESSIONS_AGENT_OWN),
            ),
            Row::Done => (word(strings::key::SESSIONS_AGENT_PICKS_DONE), String::new()),
            Row::Skip => (word(strings::key::SESSIONS_AGENT_SKIP), String::new()),
        };
        Listed {
            name,
            about,
            asks: false,
            calls: None,
        }
    }

    /// Picks row `index` of those listed for the `questions` of `request` while `typed` is
    /// in the message box.
    pub fn pick(
        &mut self,
        request: &Value,
        questions: &[Question],
        index: usize,
        typed: &str,
    ) -> Picked {
        self.take_up(request);
        if self.sent {
            return Picked::Nothing;
        }
        let question = questions.get(self.answered);
        let Some(row) = rows(question, typed).get(index).copied() else {
            return Picked::Nothing;
        };
        let in_words = match (row, question) {
            (Row::Offered(_) | Row::Own, Some(question)) if question.many => {
                return self.tick(row);
            }
            (_, Some(question)) => self.answer(question, row, typed),
            (_, None) => false,
        };
        self.go_on(questions.len(), in_words)
    }

    /// Ticks `row` of a question that takes any number of answers, or takes its tick off.
    fn tick(&mut self, row: Row) -> Picked {
        match row {
            Row::Offered(at) if !self.ticked.remove(&at) => {
                self.ticked.insert(at);
            }
            Row::Own => self.own_ticked = !self.own_ticked,
            _ => {}
        }
        Picked::Ticked
    }

    /// Keeps the answer that `row` gives `question` while `typed` is in the message box.
    /// True when what was typed is in the answer.
    fn answer(&mut self, question: &Question, row: Row, typed: &str) -> bool {
        let offered = |at: &usize| question.picks.get(*at).map(|pick| pick.value.clone());
        let own = match row {
            Row::Offered(at) => {
                self.answers
                    .extend(offered(&at).map(|value| (question.field.clone(), value)));
                false
            }
            Row::Own => true,
            Row::Done => {
                let ticked: Vec<Value> = self.ticked.iter().filter_map(offered).collect();
                if !ticked.is_empty() {
                    self.answers.insert(question.field.clone(), ticked.into());
                }
                self.own_ticked
            }
            Row::Skip => false,
        };
        let takes = question
            .typed
            .as_ref()
            .filter(|takes| own && answers_in_words(Some(takes), typed));
        if let Some(takes) = takes {
            self.answers
                .insert(takes.field.clone(), in_words(takes, typed));
        }
        takes.is_some()
    }

    /// The question asked is answered: the next of `count` is asked, or the answers are sent.
    fn go_on(&mut self, count: usize, in_words: bool) -> Picked {
        self.answered += 1;
        self.ticked.clear();
        self.own_ticked = false;
        if self.answered < count {
            return Picked::Next { in_words };
        }
        self.sent = true;
        Picked::Done {
            answers: Value::Object(std::mem::take(&mut self.answers)),
            in_words,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::history::Pick;
    use serde_json::json;

    fn pick(name: &str, about: &str) -> Pick {
        Pick {
            value: json!(name),
            name: name.to_owned(),
            about: about.to_owned(),
        }
    }

    fn own(field: &str) -> Option<Typed> {
        Some(Typed {
            field: field.to_owned(),
            number: false,
        })
    }

    /// Two questions as Claude's adapter asks them: one answered with one of two colours,
    /// one with any of three rooms, each also in the person's own words.
    fn questions() -> Vec<Question> {
        vec![
            Question {
                field: "question_0".to_owned(),
                text: "Which colour?".to_owned(),
                picks: vec![pick("Blue", "Calm"), pick("Ochre", "Warm")],
                many: false,
                typed: own("question_0_custom"),
            },
            Question {
                field: "question_1".to_owned(),
                text: "Which rooms?".to_owned(),
                picks: vec![pick("Hall", ""), pick("Kitchen", ""), pick("Study", "")],
                many: true,
                typed: own("question_1_custom"),
            },
        ]
    }

    fn names(listed: &Option<(Option<String>, Vec<Listed>)>) -> Vec<&str> {
        let (_, rows) = listed.as_ref().expect("a list");
        rows.iter().map(|row| row.name.as_str()).collect()
    }

    #[test]
    fn questions_are_asked_one_at_a_time_and_answered_together() {
        let (request, questions) = (json!(901), questions());
        let mut answering = Answering::default();
        let first = answering.listed(&request, &questions, "");
        assert_eq!(
            first.as_ref().expect("a list").0.as_deref(),
            Some("Which colour?")
        );
        assert_eq!(names(&first), ["Blue", "Ochre"]);
        assert_eq!(first.expect("a list").1[1].about, "Warm");
        assert_eq!(
            answering.pick(&request, &questions, 1, ""),
            Picked::Next { in_words: false }
        );

        // Any number of rooms: each pick ticks, and the last row answers.
        let second = answering.listed(&request, &questions, "");
        assert_eq!(names(&second), ["Hall", "Kitchen", "Study", "Done"]);
        assert_eq!(answering.pick(&request, &questions, 0, ""), Picked::Ticked);
        assert_eq!(answering.pick(&request, &questions, 2, ""), Picked::Ticked);
        assert_eq!(answering.pick(&request, &questions, 0, ""), Picked::Ticked);
        let ticked = answering.listed(&request, &questions, "");
        assert_eq!(names(&ticked), ["Hall", "Kitchen", "✓ Study", "Done"]);
        let done = answering.pick(&request, &questions, 3, "");
        assert_eq!(
            done,
            Picked::Done {
                answers: json!({ "question_0": "Ochre", "question_1": ["Study"] }),
                in_words: false,
            }
        );
        // Sent, they are asked no more, however long the agent takes to say so.
        assert_eq!(answering.listed(&request, &questions, ""), None);
        assert_eq!(answering.pick(&request, &questions, 0, ""), Picked::Nothing);
        // Another request's questions start from the first.
        let again = answering.listed(&json!(902), &questions, "");
        assert_eq!(names(&again), ["Blue", "Ochre"]);
    }

    #[test]
    fn what_is_typed_is_a_row_of_its_own_and_goes_in_the_field_for_words() {
        let (request, questions) = (json!(1), questions());
        let mut answering = Answering::default();
        let first = answering.listed(&request, &questions, "Green, like the door");
        assert_eq!(names(&first), ["Blue", "Ochre", "Green, like the door"]);
        assert_eq!(first.expect("a list").1[2].about, "Your own answer");
        assert_eq!(
            answering.pick(&request, &questions, 2, "Green, like the door"),
            Picked::Next { in_words: true }
        );
        // With rooms ticked, the person's own words are one more of them.
        assert_eq!(
            answering.pick(&request, &questions, 1, "Attic"),
            Picked::Ticked
        );
        assert_eq!(
            answering.pick(&request, &questions, 3, "Attic"),
            Picked::Ticked
        );
        let ticked = answering.listed(&request, &questions, "Attic");
        assert_eq!(
            names(&ticked),
            ["Hall", "✓ Kitchen", "Study", "✓ Attic", "Done"]
        );
        assert_eq!(
            answering.pick(&request, &questions, 4, "Attic"),
            Picked::Done {
                answers: json!({
                    "question_0_custom": "Green, like the door",
                    "question_1": ["Kitchen"],
                    "question_1_custom": "Attic",
                }),
                in_words: true,
            }
        );
    }

    #[test]
    fn a_question_with_no_answers_offered_is_answered_in_words_or_passed_over() {
        let asks = |field: &str, number: bool| Question {
            field: field.to_owned(),
            text: format!("Your {field}?"),
            picks: Vec::new(),
            many: false,
            typed: Some(Typed {
                field: field.to_owned(),
                number,
            }),
        };
        let questions = [asks("name", false), asks("age", true), asks("town", false)];
        let request = json!("r");
        let mut answering = Answering::default();
        assert_eq!(names(&answering.listed(&request, &questions, "")), ["Skip"]);
        assert_eq!(
            names(&answering.listed(&request, &questions, "Ada")),
            ["Ada", "Skip"]
        );
        assert_eq!(
            answering.pick(&request, &questions, 0, "Ada"),
            Picked::Next { in_words: true }
        );
        // A number is asked for: words that are none are no answer.
        assert_eq!(
            names(&answering.listed(&request, &questions, "old")),
            ["Skip"]
        );
        assert_eq!(
            answering.pick(&request, &questions, 0, "36"),
            Picked::Next { in_words: true }
        );
        assert_eq!(
            answering.pick(&request, &questions, 0, ""),
            Picked::Done {
                answers: json!({ "name": "Ada", "age": 36.0 }),
                in_words: false,
            }
        );

        // Nothing to ask is one row that sends no answers.
        let mut answering = Answering::default();
        let none = answering.listed(&request, &[], "");
        assert_eq!(none.as_ref().expect("a list").0, None);
        assert_eq!(names(&none), ["Done"]);
        assert_eq!(
            answering.pick(&request, &[], 0, ""),
            Picked::Done {
                answers: json!({}),
                in_words: false,
            }
        );
    }
}
