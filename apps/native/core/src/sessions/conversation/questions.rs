//! Answering the questions an agent asks together (ADR-0021): one at a time in the list over
//! the message box, each under what it asks. A question is answered by picking one of the
//! answers it offers, or in the person's own words: what is typed in the message box is a
//! row of its own to pick. One that takes any number of answers ticks each as it is picked,
//! and is answered with its last row. The answers go to the agent together, once the last
//! question has one. A paired phone answers them all at once (`answers_given`), and the agent
//! is sent what this list sends for the same answers.

use super::commands::Listed;
use crate::sessions::history::{Question, Takes, Typed};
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

/// `typed` as the answer it is to a field that takes what `takes` says. `None` when it is
/// no answer to it: nothing, or words where a number is asked for.
fn in_words(takes: Takes, typed: &str) -> Option<Value> {
    match takes {
        _ if typed.is_empty() => None,
        Takes::Words => Some(Value::from(typed)),
        Takes::Number => {
            let number = typed
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite());
            number.map(Value::from)
        }
        Takes::Whole => typed.parse::<i64>().ok().map(Value::from),
    }
}

/// Whether `typed` answers a question that takes words as `takes` says.
fn answers_in_words(takes: Option<&Typed>, typed: &str) -> bool {
    takes.is_some_and(|typed_in| in_words(typed_in.takes, typed).is_some())
}

/// The fields of the agent's form that the answers at `picked` among those `question` offers,
/// and the person's own `words` (read as what their field takes), fill in: the answer, or the
/// list of them where it takes any number, and the words in a field of their own.
fn fields(
    question: &Question,
    picked: &BTreeSet<usize>,
    words: Option<Value>,
) -> Map<String, Value> {
    let offered: Vec<Value> = picked
        .iter()
        .filter_map(|at| question.picks.get(*at))
        .map(|pick| pick.value.clone())
        .collect();
    let answer = match question.many {
        _ if offered.is_empty() => None,
        true => Some(Value::Array(offered)),
        false => offered.into_iter().next(),
    };
    let mut fields = Map::new();
    fields.extend(answer.map(|answer| (question.field.clone(), answer)));
    if let (Some(typed), Some(words)) = (&question.typed, words) {
        fields.insert(typed.field.clone(), words);
    }
    fields
}

/// The answers given to `questions` somewhere other than this list (a paired phone, ADR-0016),
/// one to each in their order, as the answers picked, by their places among those offered, and
/// the person's own words: the form the agent is sent, as this list sends it for the same
/// answers. `None` when any of them is an answer the list could not give.
pub fn answers_given(questions: &[Question], given: &[(&[usize], Option<&str>)]) -> Option<Value> {
    if questions.len() != given.len() {
        return None;
    }
    let mut answers = Map::new();
    for (question, (picks, words)) in questions.iter().zip(given) {
        answers.extend(given_to(question, picks, *words)?);
    }
    Some(Value::Object(answers))
}

/// The fields that the answers at `picks` among those `question` offers, and the person's own
/// `words`, fill in. `None` for what the list could not give: a place it does not offer or
/// one place twice; words where the question takes none, or not a number where it asks for
/// one; or, where it takes one answer, more than one, or an answer and words, or nothing
/// where it offers answers, since it can be passed over only where it offers none.
fn given_to(
    question: &Question,
    picks: &[usize],
    words: Option<&str>,
) -> Option<Map<String, Value>> {
    let picked: BTreeSet<usize> = picks.iter().copied().collect();
    let offered = picked.len() == picks.len() && picked.iter().all(|at| *at < question.picks.len());
    let words = match words.map(str::trim).filter(|words| !words.is_empty()) {
        None => None,
        Some(words) => Some(in_words(question.typed.as_ref()?.takes, words)?),
    };
    let answered = match (question.many, picked.len(), &words) {
        (true, _, _) | (false, 1, None) | (false, 0, Some(_)) => true,
        (false, 0, None) => question.picks.is_empty(),
        (false, _, _) => false,
    };
    (offered && answered).then(|| fields(question, &picked, words))
}

/// The rows under `question` while `typed` is in the message box; under no question, the
/// one row that sends the answers.
fn rows(question: Option<&Question>, typed: &str) -> Vec<Row> {
    let Some(question) = question else {
        return vec![Row::Done];
    };
    let own = answers_in_words(question.typed.as_ref(), typed).then_some(Row::Own);
    let offered = (0..question.picks.len()).map(Row::Offered);
    // One answer in words is given by its row; any number of answers end with a row.
    let last = match (question.many, question.picks.is_empty()) {
        (true, _) => Some(Row::Done),
        (false, true) => Some(Row::Skip),
        (false, false) => None,
    };
    offered.chain(own).chain(last).collect()
}

impl Answering {
    /// Lets go of the answers kept unless they are to `request`, which the agent asks now:
    /// a request it took back or had answered may be numbered as its next one is.
    pub fn keep_only_for(&mut self, request: Option<&Value>) {
        if self.request.as_ref() != request {
            *self = Self::default();
        }
    }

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

    /// Which of the rows listed gives what is `typed` in the message box as the answer to the
    /// question of `questions` asked now, when it takes that.
    pub fn in_words(&self, questions: &[Question], typed: &str) -> Option<usize> {
        let rows = rows(questions.get(self.answered), typed);
        rows.iter().position(|row| matches!(row, Row::Own))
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
        let own = |used: bool| {
            let takes = question.typed.as_ref().filter(|_| used)?;
            in_words(takes.takes, typed)
        };
        let (picked, words) = match row {
            Row::Offered(at) => (BTreeSet::from([at]), None),
            Row::Own => (BTreeSet::new(), own(true)),
            Row::Done => (std::mem::take(&mut self.ticked), own(self.own_ticked)),
            Row::Skip => (BTreeSet::new(), None),
        };
        let in_words = words.is_some();
        self.answers.extend(fields(question, &picked, words));
        in_words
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
            takes: Takes::Words,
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

    /// A paired phone answers every question at once; the agent is sent the same form as
    /// after the same answers pressed here, one question at a time.
    #[test]
    fn answers_given_on_a_phone_reach_the_agent_as_the_same_presses_here_do() {
        let (request, questions) = (json!(5), questions());
        let mut answering = Answering::default();
        answering.pick(&request, &questions, 2, "Green, like the door");
        answering.pick(&request, &questions, 0, "Attic");
        answering.pick(&request, &questions, 2, "Attic");
        answering.pick(&request, &questions, 3, "Attic");
        // The message box's words are trimmed before they are picked, as a phone's are.
        let Picked::Done { answers, .. } = answering.pick(&request, &questions, 4, "Attic") else {
            panic!("the answers are sent");
        };
        let given: [(&[usize], Option<&str>); 2] = [
            (&[], Some("Green, like the door")),
            (&[2, 0], Some(" Attic ")),
        ];
        assert_eq!(answers_given(&questions, &given), Some(answers));

        let mut answering = Answering::default();
        answering.pick(&request, &questions, 1, "");
        let Picked::Done { answers, .. } = answering.pick(&request, &questions, 3, "") else {
            panic!("the answers are sent");
        };
        let given: [(&[usize], Option<&str>); 2] = [(&[1], None), (&[], None)];
        assert_eq!(answers_given(&questions, &given), Some(answers));
        assert_eq!(
            answers_given(&questions, &given),
            Some(json!({ "question_0": "Ochre" }))
        );
    }

    #[test]
    fn a_phone_cannot_give_an_answer_the_list_does_not_offer() {
        let questions = questions();
        let refused: [[(&[usize], Option<&str>); 2]; 6] = [
            // An answer the question does not offer, or one answer twice.
            [(&[2], None), (&[], None)],
            [(&[1], None), (&[0, 0], None)],
            // Two answers, or an answer and words, where one is taken.
            [(&[0, 1], None), (&[], None)],
            [(&[0], Some("Green")), (&[], None)],
            // Nothing, where answers are offered and none can be passed over.
            [(&[], None), (&[], None)],
            [(&[], Some("  ")), (&[], None)],
        ];
        for given in refused {
            assert_eq!(answers_given(&questions, &given), None, "{given:?}");
        }
        // An answer to each question, no more and no fewer.
        assert_eq!(answers_given(&questions, &[(&[0], None)]), None);

        let asks = |takes: Option<Takes>| Question {
            field: "age".to_owned(),
            text: "Your age?".to_owned(),
            picks: Vec::new(),
            many: false,
            typed: takes.map(|takes| Typed {
                field: "age".to_owned(),
                takes,
            }),
        };
        let whole = [asks(Some(Takes::Whole))];
        // Words where a whole number is asked for; words where none are taken.
        assert_eq!(answers_given(&whole, &[(&[], Some("3.5"))]), None);
        assert_eq!(answers_given(&[asks(None)], &[(&[], Some("36"))]), None);
        // Passed over where nothing is offered, as the row that passes it over does.
        assert_eq!(answers_given(&whole, &[(&[], None)]), Some(json!({})));
        assert_eq!(
            answers_given(&whole, &[(&[], Some("36"))]),
            Some(json!({ "age": 36 }))
        );
    }

    #[test]
    fn a_question_with_no_answers_offered_is_answered_in_words_or_passed_over() {
        let asks = |field: &str, takes: Takes| Question {
            field: field.to_owned(),
            text: format!("Your {field}?"),
            picks: Vec::new(),
            many: false,
            typed: Some(Typed {
                field: field.to_owned(),
                takes,
            }),
        };
        let questions = [
            asks("name", Takes::Words),
            asks("age", Takes::Whole),
            asks("town", Takes::Words),
        ];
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
        // A whole number is asked for: words, and a number that is not whole, are no answer.
        for none in ["old", "3.5"] {
            assert_eq!(
                names(&answering.listed(&request, &questions, none)),
                ["Skip"]
            );
        }
        assert_eq!(
            answering.pick(&request, &questions, 0, "36"),
            Picked::Next { in_words: true }
        );
        assert_eq!(
            answering.pick(&request, &questions, 0, ""),
            Picked::Done {
                answers: json!({ "name": "Ada", "age": 36 }),
                in_words: false,
            }
        );

        // A number that need not be whole is sent as it was typed.
        let part = [asks("share", Takes::Number)];
        let mut answering = Answering::default();
        assert_eq!(
            answering.pick(&request, &part, 0, "0.5"),
            Picked::Done {
                answers: json!({ "share": 0.5 }),
                in_words: true,
            }
        );

        // Any number of answers with none offered: the person's own, ticked, then the row
        // that ends it.
        let many = [Question {
            many: true,
            ..asks("guests", Takes::Words)
        }];
        let mut answering = Answering::default();
        assert_eq!(names(&answering.listed(&request, &many, "")), ["Done"]);
        assert_eq!(answering.pick(&request, &many, 0, "Ada"), Picked::Ticked);
        assert_eq!(
            answering.pick(&request, &many, 1, "Ada"),
            Picked::Done {
                answers: json!({ "guests": "Ada" }),
                in_words: true,
            }
        );
        // Sent, they are asked no more; until the agent asks nothing, after which a request
        // of the same number is another.
        assert_eq!(answering.listed(&request, &many, ""), None);
        answering.keep_only_for(Some(&request));
        assert_eq!(answering.listed(&request, &many, ""), None);
        answering.keep_only_for(None);
        assert!(answering.listed(&request, &many, "").is_some());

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
