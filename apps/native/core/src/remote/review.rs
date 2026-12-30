//! What a paired device is shown of what a session's agent asks the person, and how its answer
//! is taken (ADR-0016, ADR-0021). An answer belongs to exactly what the person saw: an agent may
//! number a request as it numbered one before, so each offer is named by a token made of the
//! session, its conversation's log, the log's revision, the request and everything shown.
//!
//! A device is shown what the list over the message box shows (ADR-0020): every choice the
//! agent gives with a request for leave, in the order listed there, or its questions with the
//! answers each offers (`asked`); and its answer becomes the order a press there gives, so the
//! agent is answered as if the person had pressed it on this computer. Of the ways of signing in
//! to an agent it is shown those that can be finished on it, as a question. A device from before
//! is shown a grant for this once and a rejection alone (`review`, answered with `decide`).

use crate::remote::protocol::Given;
use crate::sessions::conversation::{commands, questions};
use crate::sessions::history::{Ask, Choice, Question, Reading, Takes, Wants, Way};
use crate::strings;
use crate::Relock;
use northroom_bridge::order::Order;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The most of what a step holds, and of what is asked leave for, that a device is asked to
/// approve: past these it is cut, and what would be done is not all shown.
const DETAIL_MOST_BYTES: usize = 32 * 1024;
const TITLE_MOST_BYTES: usize = 2048;
const TITLE_MOST_CHARS: usize = 2048;
/// What a device shows in place of what a step holds when not all of it can be shown.
const ON_THE_COMPUTER: &str = "Review this request on your computer.";

/// A request for leave as a device from before is shown it: a grant for this once, when it may
/// be given from there, and a rejection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Review {
    pub token: String,
    pub title: String,
    pub detail: String,
    pub allow: bool,
}

/// What the agent asks, as a device is shown it on the session's row (`asked`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Asked {
    /// Names this offer: an answer that names another is not taken.
    pub token: String,
    /// What leave is asked for, or what the questions are about.
    pub title: String,
    /// What the step asked leave for would do: the command it would run, or the change it
    /// would make to a file.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(flatten)]
    pub wants: Shown,
}

/// The ways a device is shown to answer what the agent asks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shown {
    /// Leave is answered by one of these, listed as the list over the message box lists them:
    /// leave for this once first, after a choice that makes none when the agent gives no such
    /// leave. Where what the step would do can't all be shown, that choice alone.
    Choices(Vec<ShownChoice>),
    /// The questions, answered together, each as the list asks it.
    Questions(Vec<ShownQuestion>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShownChoice {
    pub name: String,
}

/// A question as a device asks it: what it asks, the answers it offers, whether any number of
/// them may be picked, and what the person's own words answer it with, when they may.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShownQuestion {
    pub text: String,
    pub picks: Vec<ShownPick>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub many: bool,
    /// `words`, `number` or `whole`; absent when it takes no words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShownPick {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub about: String,
}

/// The word a device reads for what a question's own words take.
fn takes_word(takes: Takes) -> &'static str {
    match takes {
        Takes::Words => "words",
        Takes::Number => "number",
        Takes::Whole => "whole",
    }
}

/// The token that names an offer: a hash of all it is made of.
fn token_of(made_of: &impl Serialize) -> Option<String> {
    let bytes = serde_json::to_vec(made_of).ok()?;
    Some(format!("{:x}", Sha256::digest(bytes)))
}

/// Whether all `ask` would do shows in `detail` and its title. Never ask a person to approve a
/// cut operation, nor one asked by an agent another started: its step is only counted on its
/// row, so what it would do is unknown.
fn complete(ask: &Ask, detail: &str) -> bool {
    ask.by.is_none()
        && detail.len() <= DETAIL_MOST_BYTES
        && ask.title.len() <= TITLE_MOST_BYTES
        && !detail.contains("…")
        && !ask.title.ends_with("…")
}

/// A request for leave as a device from before is shown it, with what its answers order.
struct Pending {
    shown: Review,
    request: Value,
    once: Option<String>,
}

impl Pending {
    fn new(session: &str, bridge: &str, revision: u64, ask: &Ask, detail: String) -> Option<Self> {
        if !matches!(ask.wants, Wants::Leave(_)) {
            return None;
        }
        let once = ask.allowing_once().map(|choice| choice.id.clone());
        let key = (
            session,
            bridge,
            revision,
            &ask.request,
            &once,
            &ask.title,
            &detail,
        );
        let token = token_of(&key)?;
        let complete = complete(ask, &detail);
        let allow = complete && once.is_some() && !ask.title.trim().is_empty();
        let shown = Review {
            token,
            allow,
            title: ask.title.chars().take(TITLE_MOST_CHARS).collect(),
            detail: if complete {
                detail
            } else {
                ON_THE_COMPUTER.into()
            },
        };
        Some(Self {
            shown,
            request: ask.request.clone(),
            once,
        })
    }

    fn answer(self, token: &str, allow: bool) -> Option<Order> {
        if token != self.shown.token || (allow && !self.shown.allow) {
            return None;
        }
        Some(Order::Answer {
            request: self.request,
            option: if allow { self.once } else { None },
        })
    }
}

/// What the agent asks as a device is shown it, with what each answer orders.
struct Offer {
    shown: Asked,
    request: Value,
    answers: Answers,
}

/// What an answer to an offer is turned into.
enum Answers {
    /// The option each choice shown picks, in the order shown; `None` picks none.
    Choices(Vec<Option<String>>),
    Questions(Vec<Question>),
    /// The way of signing in each answer to the one question is, in the order shown.
    SignIn(Vec<String>),
}

impl Offer {
    fn new(session: &str, bridge: &str, revision: u64, ask: &Ask, detail: String) -> Option<Self> {
        let complete = complete(ask, &detail);
        let (detail, wants, answers) = match &ask.wants {
            Wants::Leave(choices) => {
                let (names, options) = leave(choices, complete).into_iter().unzip();
                let detail = if complete {
                    detail
                } else {
                    ON_THE_COMPUTER.into()
                };
                (detail, Shown::Choices(names), Answers::Choices(options))
            }
            Wants::Answers(asked) => {
                let shown = Shown::Questions(asked.iter().map(shown_question).collect());
                (String::new(), shown, Answers::Questions(asked.clone()))
            }
            Wants::SignIn(ways) => {
                let (shown, ways) = signing_in(&ask.title, ways)?;
                let shown = Shown::Questions(vec![shown]);
                (String::new(), shown, Answers::SignIn(ways))
            }
        };
        let title: String = ask.title.chars().take(TITLE_MOST_CHARS).collect();
        let key = (
            session,
            bridge,
            revision,
            &ask.request,
            &title,
            &detail,
            &wants,
        );
        let shown = Asked {
            token: token_of(&key)?,
            title,
            detail,
            wants,
        };
        Some(Self {
            shown,
            request: ask.request.clone(),
            answers,
        })
    }

    /// The order that tells the bridge the answer `given`, when it answers this offer, named
    /// `token`, in one of the ways it was shown.
    fn answer(self, token: &str, given: &Given) -> Option<Order> {
        if token != self.shown.token {
            return None;
        }
        let request = self.request;
        match (self.answers, given) {
            (Answers::Choices(options), Given::Choice(at)) => Some(Order::Answer {
                request,
                option: options.into_iter().nth(*at)?,
            }),
            (Answers::Questions(asked), Given::Answers(answers)) => {
                let given: Vec<(&[usize], Option<&str>)> = answers
                    .iter()
                    .map(|answer| (answer.picks.as_slice(), answer.words.as_deref()))
                    .collect();
                let content = questions::answers_given(&asked, &given)?;
                Some(Order::Reply {
                    request,
                    content: Some(content),
                })
            }
            (Answers::SignIn(ways), Given::Answers(answers)) => {
                let [answer] = answers.as_slice() else {
                    return None;
                };
                let way = ways.into_iter().nth(*answer.picks.first()?)?;
                Some(Order::SignIn(way))
            }
            (Answers::Choices(_), Given::Answers(_))
            | (Answers::Questions(_) | Answers::SignIn(_), Given::Choice(_)) => None,
        }
    }
}

/// The choices a device is shown for leave asked with `choices`, each with the option it picks:
/// the rows of the list over the message box (`commands::choices`), or, where what would be
/// done can't all be shown, only the row that picks none.
fn leave(choices: &[Choice], complete: bool) -> Vec<(ShownChoice, Option<String>)> {
    let named = |name: String| ShownChoice { name };
    if !complete {
        let language = crate::ffi::interface_language();
        let cancel = strings::text(language, strings::key::ACCOUNT_CANCEL).to_owned();
        return vec![(named(cancel), None)];
    }
    let cancel = commands::needs_cancel(choices).then_some(None);
    let options = cancel
        .into_iter()
        .chain(choices.iter().map(|choice| Some(choice.id.clone())));
    let names = commands::choices(choices).into_iter().map(|row| row.name);
    names.map(named).zip(options).collect()
}

/// The question a device is asked for the `ways` of signing in to an agent, with the way each
/// answer is: those that can be finished on it. Any other opens its page on this computer, so with
/// no way but those the device is shown nothing to press, and says to answer here.
fn signing_in(title: &str, ways: &[Way]) -> Option<(ShownQuestion, Vec<String>)> {
    let anywhere = || ways.iter().filter(|way| way.anywhere);
    let picks: Vec<ShownPick> = anywhere()
        .map(|way| ShownPick {
            name: way.name.clone(),
            about: way.about.clone(),
        })
        .collect();
    let question = ShownQuestion {
        text: title.to_owned(),
        picks,
        many: false,
        words: None,
    };
    let ways: Vec<String> = anywhere().map(|way| way.id.clone()).collect();
    (!ways.is_empty()).then_some((question, ways))
}

fn shown_question(question: &Question) -> ShownQuestion {
    let picks = question.picks.iter().map(|pick| ShownPick {
        name: pick.name.clone(),
        about: pick.about.clone(),
    });
    ShownQuestion {
        text: question.text.clone(),
        picks: picks.collect(),
        many: question.many,
        words: question.typed.as_ref().map(|typed| takes_word(typed.takes)),
    }
}

/// What the agent of the conversation `bridge` logs asks now, as a device from before and a
/// device now are shown it.
fn asked_now(session: &str, bridge: &str, reading: &Reading) -> Option<(Option<Pending>, Offer)> {
    let live = reading.live();
    let ask = live.asks.first()?;
    let detail = ask
        .step
        .and_then(|(part, step)| reading.held_by(part, step))
        .unwrap_or_default();
    let review = Pending::new(session, bridge, live.revision, ask, detail.clone());
    Some((
        review,
        Offer::new(session, bridge, live.revision, ask, detail)?,
    ))
}

/// What `session`'s agent, whose conversation `bridge` logs, asks now.
fn offered(session: &str, bridge: &str) -> Option<(Option<Pending>, Offer)> {
    let log = crate::app()
        .conversations
        .bridged(&crate::paths::get().bridge(), bridge)?;
    let mut reading = log.relock();
    reading.catch_up();
    asked_now(session, bridge, &reading)
}

pub(super) fn describe(row: &mut super::protocol::Session) {
    let Some(bridge) = current(&row.id) else {
        return;
    };
    if row.activity == "needs-you" {
        if let Some((review, offer)) = offered(&row.id, &bridge) {
            row.review = review.map(|review| review.shown);
            row.asked = Some(offer.shown);
        }
    }
    row.bridge = Some(bridge);
}

fn current(session: &str) -> Option<String> {
    let sessions = crate::app().sessions.relock();
    let terminal = sessions.get(session)?;
    terminal
        .bridged()
        .then(|| terminal.logged().unwrap_or_default())
}

pub(super) fn decide(session: &str, token: &str, allow: bool) -> bool {
    let Some(bridge) = current(session) else {
        return false;
    };
    let pending = offered(session, &bridge).and_then(|(review, _)| review);
    let Some(order) = pending.and_then(|pending| pending.answer(token, allow)) else {
        return false;
    };
    submit(session, &bridge, &order)
}

/// Answers what `session`'s agent asks with `given`, when it asks what the offer named `token`
/// showed.
pub(super) fn answer(session: &str, token: &str, given: &Given) -> bool {
    let Some(bridge) = current(session) else {
        return false;
    };
    let offer = offered(session, &bridge).map(|(_, offer)| offer);
    let Some(order) = offer.and_then(|offer| offer.answer(token, given)) else {
        return false;
    };
    submit(session, &bridge, &order)
}

pub(super) fn submit(session: &str, bridge: &str, order: &Order) -> bool {
    let sessions = crate::app().sessions.relock();
    let Some(terminal) = sessions.get(session) else {
        return false;
    };
    if !terminal.bridged() || terminal.logged().as_deref() != Some(bridge) {
        return false;
    }
    terminal.order(order)
}

#[cfg(test)]
mod tests;
