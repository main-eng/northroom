//! What an agent asks of the person, read from its requests: leave for something, with the
//! choices it gives, questions, from the form it sends for them (a JSON Schema whose
//! properties are the questions), and that they go to a page on the web.

use super::{agents, list_at, one_line, step_of, steps, text_at};
use crate::sessions::history::{
    said, Ask, Choice, Held, Part, Pick, Question, Takes, Typed, Wants,
};
use crate::sessions::shortened;
use crate::strings;
use northroom_bridge::client::{WENT, WILL_NOT_GO};
use serde_json::{Map, Value};

/// The request an agent asks questions by.
pub(super) const QUESTIONS: &str = "elicitation/create";
/// What ends the name of the field beside a question's that takes the person's own words,
/// as Claude's adapter names it.
const OWN_WORDS: &str = "_custom";
/// The kind of a choice that gives leave for one thing, once.
const ALLOWS_ONCE: &str = "allow_once";
/// The most of a question that is kept: it is asked whole, in the lines it takes.
const ASKED_MOST_CHARS: usize = 400;

/// The agent asks leave for something, with the choices it gives. What it asks leave for is
/// a step, which holds what the request says it would do; asked by an agent it started, it is
/// a step that agent takes, which its row says.
pub(super) fn leave(got: &Value, held: &mut Held) {
    let Some(request) = got.get("id") else {
        return;
    };
    let mut choices: Vec<Choice> = list_at(got, "/params/options")
        .filter_map(|choice| {
            let id = text_at(choice, "/optionId")?;
            Some(Choice {
                id: id.to_owned(),
                name: text_at(choice, "/name").unwrap_or(id).to_owned(),
                allows_once: text_at(choice, "/kind") == Some(ALLOWS_ONCE),
            })
        })
        .collect();
    // Leave for this once is listed first, wherever the agent puts it: the first choice is
    // the one lit as the list shows, which Return answers with. The rest keep their order.
    choices.sort_by_key(|choice| !choice.allows_once);
    let tool = &got["params"]["toolCall"];
    let by = agents::asker(got, held);
    let step = match &by {
        Some((id, _)) => {
            agents::stepped(id, tool, true, held);
            None
        }
        None => {
            steps::does(tool, &mut held.log);
            text_at(tool, "/toolCallId").and_then(|id| held.log.steps.get(id).copied())
        }
    };
    held.live.asks.push(Ask {
        request: request.clone(),
        title: step_of(text_at(tool, "/title").unwrap_or("")),
        wants: Wants::Leave(choices),
        step,
        by,
    });
    held.live.revision += 1;
}

/// The letters Markdown reads as marks within a line.
const MARKS: &str = "\\`*_~[]";

/// The page the agent sends the person to, as the bridge notes it (`page`): what the agent says of
/// it, such as a code to type there, over its address as a link, whole, so that they read where
/// it goes. It is what the agent says, so it shows on every device a conversation does, and the
/// link opens on the one it is pressed on.
pub(super) fn page(page: &Value, held: &mut Held) {
    let Some(url) = text_at(page, "/url") else {
        return;
    };
    // Markdown would end the link at one of these.
    let mut to = String::with_capacity(url.len());
    for letter in url.chars() {
        match letter {
            '(' | ')' | '[' | ']' | '<' | '>' | '\\' => {
                to.push_str(&format!("%{:02X}", letter as u32))
            }
            _ => to.push(letter),
        }
    }
    let about = as_written(&one_line(text_at(page, "/about").unwrap_or("")));
    let text = format!("{about}\n\n[{}]({to})", as_written(&to));
    held.log.parts.push(Part::Said {
        text: text.trim_start().to_owned(),
    });
    // What the agent says next is a part of its own.
    held.log.parted = true;
}

/// `text` as Markdown that shows it as it is.
fn as_written(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    for letter in text.chars() {
        if MARKS.contains(letter) {
            written.push('\\');
        }
        written.push(letter);
    }
    written
}

/// Whether the person will go to the page the agent sends them to (`page`), which it waits to
/// know. One it sends them to as they sign in is not asked about: they picked that way.
fn whether_they_go(request: &Value, got: &Value, held: &mut Held) {
    if text_at(got, "/params/sessionId").is_none() {
        return;
    }
    let language = crate::ffi::interface_language();
    let choice = |id: &str, key, allows_once| Choice {
        id: id.to_owned(),
        name: strings::text(language, key).to_owned(),
        allows_once,
    };
    let by = agents::asker(got, held);
    held.live.asks.push(Ask {
        request: request.clone(),
        title: step_of(text_at(got, "/params/message").unwrap_or("")),
        wants: Wants::Leave(vec![
            choice(WENT, strings::key::SESSIONS_AGENT_WENT_TO_PAGE, true),
            choice(WILL_NOT_GO, strings::key::ACCOUNT_CANCEL, false),
        ]),
        step: None,
        by,
    });
    held.live.revision += 1;
}

/// The agent asks questions, as a form, or sends the person to a page instead.
pub(super) fn questions(got: &Value, held: &mut Held) {
    let Some(request) = got.get("id") else {
        return;
    };
    if text_at(got, "/params/mode") == Some("url") {
        return whether_they_go(request, got, held);
    }
    let about = text_at(got, "/params/message").unwrap_or("");
    let fields = got.pointer("/params/requestedSchema/properties");
    let asked = fields.and_then(Value::as_object).map(|fields| {
        let asked: Vec<&String> = fields.keys().filter(|key| !is_own(key, fields)).collect();
        // One question alone is asked by what the form says it is about.
        let alone = (asked.len() == 1).then_some(about);
        asked
            .into_iter()
            .filter_map(|key| question(key, fields, alone))
            .collect()
    });
    let by = agents::asker(got, held);
    held.live.asks.push(Ask {
        request: request.clone(),
        title: step_of(about),
        wants: Wants::Answers(asked.unwrap_or_default()),
        step: None,
        by,
    });
    held.live.revision += 1;
}

/// Whether the field `key` of `fields` is the one beside a question's that takes the
/// person's own words.
fn is_own(key: &str, fields: &Map<String, Value>) -> bool {
    let beside = key.strip_suffix(OWN_WORDS);
    beside.is_some_and(|question| fields.contains_key(question))
}

/// The question that the field `key` of `fields` is, asked as `alone` says when it is the
/// only one. `None` for a field that can be answered neither by a choice nor in words.
fn question(key: &str, fields: &Map<String, Value>, alone: Option<&str>) -> Option<Question> {
    let field = &fields[key];
    let kind = text_at(field, "/type").unwrap_or("string");
    let picks = picks(field, kind);
    let own = format!("{key}{OWN_WORDS}");
    let typed = if fields.contains_key(&own) {
        Some((own, Takes::Words))
    } else if picks.is_empty() {
        match kind {
            "string" => Some((key.to_owned(), Takes::Words)),
            "number" => Some((key.to_owned(), Takes::Number)),
            "integer" => Some((key.to_owned(), Takes::Whole)),
            _ => None,
        }
    } else {
        None
    };
    if picks.is_empty() && typed.is_none() {
        return None;
    }
    let text = [
        text_at(field, "/description"),
        alone,
        text_at(field, "/title"),
    ]
    .into_iter()
    .flatten()
    .find(|text| !text.trim().is_empty());
    Some(Question {
        field: key.to_owned(),
        text: shortened(&one_line(text.unwrap_or(key)), ASKED_MOST_CHARS),
        picks,
        many: kind == "array",
        typed: typed.map(|(field, takes)| Typed { field, takes }),
    })
}

/// The answers the field `field` of kind `kind` offers: those it lists with their words or
/// bare, for one answer or for any number of them, and yes and no for one that is either.
fn picks(field: &Value, kind: &str) -> Vec<Pick> {
    let worded = |at: &'static str| {
        list_at(field, at).filter_map(|pick| {
            let value = pick.get("const")?.clone();
            let name = text_at(pick, "/title").map_or_else(|| plain(&value), str::to_owned);
            let about = text_at(pick, "/description").unwrap_or("").to_owned();
            Some(Pick { value, name, about })
        })
    };
    let bare = |at: &'static str| {
        list_at(field, at).map(|value| Pick {
            value: value.clone(),
            name: plain(value),
            about: String::new(),
        })
    };
    let mut picks: Vec<Pick> = worded("/oneOf")
        .chain(worded("/items/anyOf"))
        .chain(worded("/items/oneOf"))
        .chain(bare("/enum"))
        .chain(bare("/items/enum"))
        .collect();
    if kind == "boolean" {
        let language = crate::ffi::interface_language();
        let word = |key| strings::text(language, key).to_owned();
        picks = vec![
            Pick {
                value: Value::Bool(true),
                name: word(strings::key::SESSIONS_AGENT_YES),
                about: String::new(),
            },
            Pick {
                value: Value::Bool(false),
                name: word(strings::key::SESSIONS_AGENT_NO),
                about: String::new(),
            },
        ];
    }
    picks
}

/// `value` as words: text as it is, a list as its values with commas between, nothing as
/// nothing.
fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(all) => all.iter().map(plain).collect::<Vec<_>>().join(", "),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// What the person answered the agent's questions with in the answer `sent`, a line an
/// answer. `None` for an answer to anything else, or one that answers nothing.
pub(super) fn answered(sent: &Value) -> Option<String> {
    if text_at(sent, "/result/action") != Some("accept") {
        return None;
    }
    let answers = sent.pointer("/result/content")?.as_object()?;
    let lines: Vec<String> = answers
        .values()
        .map(plain)
        .filter(|line| !line.is_empty())
        .collect();
    said(&lines.join("\n"))
}
