//! What the agent plans, each a part of its own that it changes in place while its turn lasts:
//! a list of what it is to do, each thing a box that is ticked once done and the one it is at
//! in bold, or a plan it wrote out, as Markdown (Claude's plan mode's once approved, Codex's as
//! it writes it). An agent names each plan (the protocol's plan operations), or has one list
//! with no name (the protocol's first plans).

use super::{list_at, one_line, text_at};
use crate::sessions::history::{Log, Part};
use serde_json::Value;

/// The name the protocol's first kind of list stands under: an agent had one, unnamed.
const UNNAMED: &str = "";

/// A list of what to do as the protocol first had one, with no name.
pub(super) fn listed(update: &Value, log: &mut Log) {
    list(UNNAMED, update, log);
}

/// A plan the agent names, as it stands now: a list, or Markdown.
pub(super) fn updated(plan: &Value, log: &mut Log) {
    let Some(id) = text_at(plan, "/planId") else {
        return;
    };
    match text_at(plan, "/type") {
        Some("items") => list(id, plan, log),
        Some("markdown") => written(id, text_at(plan, "/content"), log),
        _ => {}
    }
}

/// The agent took plan `id` back. Its part stays where it was said, as the conversation does:
/// a plan the agent names that way again is a part of its own.
pub(super) fn removed(id: Option<&str>, log: &mut Log) {
    if let Some(id) = id {
        log.plans.remove(id);
    }
}

/// The list `from` gives as plan `id`. One with nothing on it is passed over.
fn list(id: &str, from: &Value, log: &mut Log) {
    let lines: Vec<String> = list_at(from, "/entries")
        .filter_map(|entry| {
            let what = one_line(text_at(entry, "/content")?);
            Some(match text_at(entry, "/status") {
                Some("completed") => format!("- [x] {what}"),
                Some("in_progress") => format!("- [ ] **{what}**"),
                _ => format!("- [ ] {what}"),
            })
        })
        .collect();
    if !lines.is_empty() {
        show(id, lines.join("\n"), log);
    }
}

/// The plan `id` written out as `content`, whole. An empty one is passed over.
fn written(id: &str, content: Option<&str>, log: &mut Log) {
    if let Some(text) = content.and_then(crate::sessions::history::said) {
        show(id, text, log);
    }
}

/// Shows `text` as the plan `id`: in place of what it was, else as a part of its own.
fn show(id: &str, text: String, log: &mut Log) {
    let shown = log.plans.get(id).copied();
    let Some((part, was)) = shown.and_then(|part| Some((part, log.parts.get_mut(part)?))) else {
        log.plans.insert(id.to_owned(), log.parts.len());
        log.parts.push(Part::Said { text });
        return;
    };
    let now = Part::Said { text };
    if *was != now {
        *was = now;
        log.changed(part);
    }
}
