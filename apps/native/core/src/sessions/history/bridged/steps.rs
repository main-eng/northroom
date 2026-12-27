//! What an agent does between its words, read from its updates: each thing it begins is a
//! step, by what the agent calls it, which holds what the agent gave the tool and what came
//! of it. Its thinking is a step too, which holds what it thought; so is a notice it gives the
//! person, which holds what more it says, and each time it compacts its context, which holds
//! the summary it kept.

use super::{list_at, step_of, text_at};
use crate::sessions::history::{did, HeldStep, Log, Part};
use crate::sessions::history::{CAME_MOST_CHARS, GIVEN_MOST_CHARS};
use crate::sessions::shortened;
use crate::strings;
use northroom_bridge::log::KEPT;
use serde_json::Value;

/// A step's place: its part, and where it is among the part's steps.
type Place = (usize, usize);

/// The agent begins something: a step, by what the agent calls it.
pub(super) fn does(update: &Value, log: &mut Log) {
    let Some(id) = text_at(update, "/toolCallId") else {
        return;
    };
    log.thinks = None;
    if log.steps.contains_key(id) {
        return does_more(update, log);
    }
    let title = step_of(text_at(update, "/title").unwrap_or(""));
    let at = step(log, title);
    log.steps.insert(id.to_owned(), at);
    holds_more(update, log, at);
    fails(update, log, at);
}

/// The agent says more of something it began: what it calls it now is its step, and what it
/// gives the tool and gets from it now is what the step holds.
pub(super) fn does_more(update: &Value, log: &mut Log) {
    let id = text_at(update, "/toolCallId");
    let Some(at) = id.and_then(|id| log.steps.get(id).copied()) else {
        return;
    };
    if let Some(title) = text_at(update, "/title") {
        call(log, at, step_of(title));
    }
    holds_more(update, log, at);
    fails(update, log, at);
}

/// The step at `at` failed, when `update` says it did: its line says so before what it is
/// called, where a long name can't push it out of sight. One that failed stays so.
fn fails(update: &Value, log: &mut Log, at: Place) {
    if text_at(update, "/status") != Some("failed") || log.failed.contains(&at) {
        return;
    }
    let called = match log.parts.get(at.0) {
        Some(Part::Did { steps }) => steps.get(at.1).cloned(),
        _ => None,
    };
    log.failed.insert(at);
    call(log, at, called.unwrap_or_default());
}

/// The agent thinks `more`: a step that holds what it thinks, as it comes.
pub(super) fn thinks(more: Option<&str>, log: &mut Log) {
    let Some(more) = more.filter(|more| !more.is_empty()) else {
        return;
    };
    // A thought goes on only while nothing else was said or done since it began.
    let goes_on = log.thinks.filter(|(part, _)| part + 1 == log.parts.len());
    let at = goes_on.unwrap_or_else(|| {
        let language = crate::ffi::interface_language();
        let thought = strings::text(language, strings::key::SESSIONS_AGENT_THOUGHT);
        step(log, thought.to_owned())
    });
    log.thinks = Some(at);
    let holds = log.holds.entry(at).or_default();
    if holds.came.len() < CAME_MOST_CHARS {
        holds.came.push_str(more);
    }
    log.changed(at.0);
}

/// A notice the agent gives the person (an MCP server that failed to start, a warning): a step
/// by its title, which holds what more it says. One with no title is passed over.
pub(super) fn noticed(update: &Value, log: &mut Log) {
    let Some(title) = text_at(update, "/title").map(step_of) else {
        return;
    };
    if title.is_empty() {
        return;
    }
    log.thinks = None;
    let at = step(log, title);
    let about = text_at(update, "/description").map(str::trim);
    if let Some(about) = about.filter(|about| !about.is_empty()) {
        let came = shortened(about, CAME_MOST_CHARS);
        log.holds.insert(at, HeldStep::holding(came));
        log.changed(at.0);
    }
}

/// The agent compacts its context, or says how a compaction stands: its step says so, and
/// holds the summary the agent kept (each `summary` it gives is all of it, and an empty one
/// none), or why it failed.
pub(super) fn compacted(update: &Value, log: &mut Log) {
    let Some(at) = text_at(update, "/compactionId").map(|id| compaction(id, log)) else {
        return;
    };
    if let Some(title) = text_at(update, "/status").and_then(compaction_called) {
        call(log, at, title);
    }
    let summary = update
        .get("summary")
        .map(|blocks| texts_of(blocks).join("\n\n"));
    if let Some(came) = text_at(update, "/error").map(str::to_owned).or(summary) {
        hold(log, at, shortened(came.trim(), CAME_MOST_CHARS));
    }
}

/// More of the summary a compaction keeps, as it comes. A compaction first told of this way
/// is under way.
pub(super) fn summed_up(update: &Value, log: &mut Log) {
    let Some(at) = text_at(update, "/compactionId").map(|id| compaction(id, log)) else {
        return;
    };
    let Some(more) = text_at(update, "/content/text").filter(|more| !more.is_empty()) else {
        return;
    };
    let mut came = log
        .holds
        .get(&at)
        .map(|held| held.came.clone())
        .unwrap_or_default();
    if came.len() < CAME_MOST_CHARS {
        came.push_str(more);
    }
    hold(log, at, came);
}

/// The step of the compaction the agent calls `id`: the one there is, else a new one, under way.
fn compaction(id: &str, log: &mut Log) -> Place {
    if let Some(at) = log.compactions.get(id) {
        return *at;
    }
    log.thinks = None;
    let language = crate::ffi::interface_language();
    let under_way = strings::text(language, strings::key::SESSIONS_AGENT_COMPACTING);
    let at = step(log, under_way.to_owned());
    log.compactions.insert(id.to_owned(), at);
    at
}

/// What a compaction's step says as it stands `status`. `None` for a status the protocol may
/// add later, which leaves the step as it was.
fn compaction_called(status: &str) -> Option<String> {
    let key = match status {
        "in_progress" => strings::key::SESSIONS_AGENT_COMPACTING,
        "completed" => strings::key::SESSIONS_AGENT_COMPACTED,
        "failed" => strings::key::SESSIONS_AGENT_COMPACTING_FAILED,
        "cancelled" => strings::key::SESSIONS_AGENT_COMPACTING_STOPPED,
        _ => return None,
    };
    Some(strings::text(crate::ffi::interface_language(), key).to_owned())
}

/// The words of the content blocks `blocks` holds.
fn texts_of(blocks: &Value) -> Vec<&str> {
    let texts = list_at(blocks, "").filter_map(|block| text_at(block, "/text"));
    texts.filter(|text| !text.trim().is_empty()).collect()
}

/// The step at `at` holds `came`, all of it; nothing, when it is empty.
fn hold(log: &mut Log, at: Place, came: String) {
    let was = log.holds.get(&at).map(|held| held.came.as_str());
    if was.unwrap_or("") == came {
        return;
    }
    if came.is_empty() {
        log.holds.remove(&at);
    } else {
        log.holds.insert(at, HeldStep::holding(came));
    }
    log.changed(at.0);
}

/// Adds `step` to what the agent is doing. Where it is.
fn step(log: &mut Log, step: String) -> Place {
    did(&mut log.parts, step);
    let steps = match log.parts.last() {
        Some(Part::Did { steps }) => steps.len(),
        _ => 0,
    };
    (log.parts.len().saturating_sub(1), steps.saturating_sub(1))
}

/// The step at `at` is called `title` now, which it says after that it failed when it did.
fn call(log: &mut Log, at: Place, title: String) {
    let title = match log.failed.contains(&at) {
        true => strings::format(
            crate::ffi::interface_language(),
            strings::key::SESSIONS_AGENT_STEP_FAILED,
            &[("step", &title)],
        ),
        false => title,
    };
    let Some(Part::Did { steps }) = log.parts.get_mut(at.0) else {
        return;
    };
    let Some(called) = steps.get_mut(at.1).filter(|called| **called != title) else {
        return;
    };
    *called = title;
    log.changed(at.0);
}

/// Takes in what `update` says the step at `at` was given, and what came of it. Each is all
/// of it as it stands, not more to add.
fn holds_more(update: &Value, log: &mut Log, at: Place) {
    let given = update.get("rawInput").and_then(given);
    let came = update.get("content").filter(|came| came.is_array());
    if given.is_none() && came.is_none() {
        return;
    }
    let was = log.holds.get(&at).cloned().unwrap_or_default();
    let now = HeldStep {
        given: given.unwrap_or_else(|| was.given.clone()),
        came: came.map_or_else(|| was.came.clone(), came_of),
    };
    if now == was {
        return;
    }
    if now == HeldStep::default() {
        log.holds.remove(&at);
    } else {
        log.holds.insert(at, now);
    }
    log.changed(at.0);
}

/// What a tool was given, as a block of Markdown: the command for one that runs commands,
/// else everything it was given as the agent wrote it. `None` when it was given nothing.
fn given(raw: &Value) -> Option<String> {
    let fields = raw.as_object().filter(|fields| !fields.is_empty())?;
    let (kind, written) = match fields.get("command").and_then(Value::as_str) {
        Some(command) => ("", command.to_owned()),
        None => ("json", serde_json::to_string_pretty(raw).ok()?),
    };
    Some(fenced(kind, &shortened(&written, GIVEN_MOST_CHARS)))
}

/// What came of a tool, as Markdown: the words it answered with as they are, each picture it
/// gave as the file the bridge kept of it, and each file it changed as the lines taken out and
/// put in, all of it within `CAME_MOST_CHARS`. A change to a file is given at least
/// `CHANGE_LEAST_CHARS` of it, so one that comes after long words still shows what it changed.
fn came_of(content: &Value) -> String {
    let mut blocks = Vec::new();
    let mut room = CAME_MOST_CHARS;
    for item in list_at(content, "") {
        let Some(block) = block(item, room) else {
            continue;
        };
        room = room.saturating_sub(block.chars().count() + BETWEEN_BLOCKS.len());
        blocks.push(block);
    }
    blocks.join(BETWEEN_BLOCKS).trim().to_owned()
}

/// What goes between two blocks of what came of a tool.
const BETWEEN_BLOCKS: &str = "\n\n";

/// One block of what came of a tool, in `room` letters.
fn block(item: &Value, room: usize) -> Option<String> {
    match text_at(item, "/type") {
        Some("content") if room > 0 => match text_at(item, &format!("/content/{KEPT}")) {
            Some(picture) => Some(pictured(picture)),
            None => text_at(item, "/content/text").map(|text| shortened(text, room)),
        },
        Some("diff") => Some(change(item, room.max(CHANGE_LEAST_CHARS))),
        _ => None,
    }
}

/// The picture at `path` as a paragraph of Markdown, which shows as the picture: its path
/// written as an address is, so no letter of it is read as a mark.
fn pictured(path: &str) -> String {
    let mut written = String::from("![](");
    for byte in path.bytes() {
        match byte.is_ascii_alphanumeric() || b"/-_.:".contains(&byte) {
            true => written.push(char::from(byte)),
            false => written.push_str(&format!("%{byte:02X}")),
        }
    }
    written.push(')');
    written
}

/// The least room a change to a file is given: enough for its path, the lines kept before
/// its first change and that change, each line no longer than `CHANGE_LINE_MOST_CHARS`.
const CHANGE_LEAST_CHARS: usize = 2_500;
/// The most of one line of a change that is shown. A file of one long line (minified code, a
/// lock file's) is a few hundred letters of it, not all.
const CHANGE_LINE_MOST_CHARS: usize = 500;
/// How many unchanged lines are kept on each side of what a change changes, as git, GitHub
/// and Claude Code's own terminal show: the rest of a stretch of them is one row that says how
/// many there are.
const AROUND_LINES: usize = 3;
/// The room kept for the row that says how many lines did not fit.
const MORE_ROW_CHARS: usize = 40;

/// One row of a change as it is shown: a line both texts have, one taken out, one put in, or
/// a stretch of unchanged lines folded into how many there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row<'a> {
    Kept(&'a str),
    TakenOut(&'a str),
    PutIn(&'a str),
    Folded(usize),
}

impl Row<'_> {
    /// Whether the row is a line the change takes out or puts in.
    fn changes(self) -> bool {
        matches!(self, Row::TakenOut(_) | Row::PutIn(_))
    }

    /// How many of the file's lines the row stands for.
    fn lines(self) -> usize {
        match self {
            Row::Folded(lines) => lines,
            Row::Kept(_) | Row::TakenOut(_) | Row::PutIn(_) => 1,
        }
    }

    /// The row as a line of a diff in `language`: its mark, then its line, shortened. A folded
    /// stretch is a line of the change's own, set apart as a diff's hunk header is.
    fn written(self, language: &str) -> String {
        let line =
            |mark: char, line: &str| format!("{mark}{}", shortened(line, CHANGE_LINE_MOST_CHARS));
        match self {
            Row::Kept(kept) => line(' ', kept),
            Row::TakenOut(taken) => line('-', taken),
            Row::PutIn(put) => line('+', put),
            Row::Folded(lines) => {
                let count = lines.to_string();
                let key = strings::key::SESSIONS_AGENT_UNCHANGED_LINES;
                own_line(&strings::format(language, key, &[("count", &count)]))
            }
        }
    }
}

/// A line of a change's own, not one of the file's, written as a diff writes its hunk header
/// (`@@ … @@`), which draws apart from the file's lines (`page::layout`).
fn own_line(words: &str) -> String {
    format!("@@ {words} @@")
}

/// A change to a file in `room` letters: its path, then its lines, those taken out and those
/// put in each marked, with `AROUND_LINES` of the unchanged ones around each change and the
/// rest folded. However big the file and wherever in it the change, what it changed shows.
fn change(item: &Value, room: usize) -> String {
    let lines = |at: &str| -> Vec<&str> { text_at(item, at).unwrap_or("").lines().collect() };
    let (old, new) = (lines("/oldText"), lines("/newText"));
    let path = format!("`{}`\n\n", text_at(item, "/path").unwrap_or(""));
    let language = crate::ffi::interface_language();
    let rows = folded(&compared(&old, &new));
    // The fence and its kind take a line each side.
    let room = room.saturating_sub(path.chars().count() + "```diff\n\n```".len());
    let shown = fitted(&rows, room, language);
    format!("{path}{}", fenced("diff", &shown.join("\n")))
}

/// The rows of `old` and `new` in one run, as git compares them (imara-diff's Histogram, with
/// its placing of a change among lines alike): a line both have where it is the same before
/// and after, else the lines taken out before those put in their place.
fn compared<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<Row<'a>> {
    use imara_diff::{Algorithm, Diff, InternedInput};
    let mut input = InternedInput::default();
    input.update_before(old.iter().copied());
    input.update_after(new.iter().copied());
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    let mut rows = Vec::with_capacity(old.len() + new.len());
    let mut at = 0;
    for hunk in diff.hunks() {
        let taken = hunk.before.start as usize..hunk.before.end as usize;
        let put = hunk.after.start as usize..hunk.after.end as usize;
        rows.extend(old[at..taken.start].iter().copied().map(Row::Kept));
        rows.extend(old[taken.clone()].iter().copied().map(Row::TakenOut));
        rows.extend(new[put].iter().copied().map(Row::PutIn));
        at = taken.end;
    }
    rows.extend(old[at..].iter().copied().map(Row::Kept));
    rows
}

/// `rows` with each stretch of unchanged lines kept to `AROUND_LINES` beside each change and
/// the rest one row that says how many (`fold`).
fn folded<'a>(rows: &[Row<'a>]) -> Vec<Row<'a>> {
    let kept = |row: &Row<'_>| matches!(row, Row::Kept(_));
    let stretches: Vec<&[Row<'a>]> = rows.chunk_by(|one, next| kept(one) == kept(next)).collect();
    let last = stretches.len().saturating_sub(1);
    let mut shown = Vec::with_capacity(rows.len());
    for (at, stretch) in stretches.into_iter().enumerate() {
        let head = if at > 0 { AROUND_LINES } else { 0 };
        let tail = if at < last { AROUND_LINES } else { 0 };
        match stretch.first() {
            Some(Row::Kept(_)) => shown.extend(fold(stretch, head, tail)),
            _ => shown.extend_from_slice(stretch),
        }
    }
    shown
}

/// A stretch of unchanged lines with `head` of them kept at its start, `tail` at its end and
/// the rest one row that says how many; all of it where that would fold fewer than two lines,
/// since the row would take their room.
fn fold<'a>(stretch: &[Row<'a>], head: usize, tail: usize) -> Vec<Row<'a>> {
    if stretch.len() < head + tail + 2 {
        return stretch.to_vec();
    }
    let mut shown = stretch[..head].to_vec();
    shown.push(Row::Folded(stretch.len() - head - tail));
    shown.extend_from_slice(&stretch[stretch.len() - tail..]);
    shown
}

/// `rows` written in `language`, as many as fit in `room` letters, then a row that says how
/// many lines are left when not all of them fit. Its first change always shows: where the
/// lines before it do not fit with it, they are folded too.
fn fitted(rows: &[Row<'_>], room: usize, language: &str) -> Vec<String> {
    let budget = room.saturating_sub(MORE_ROW_CHARS);
    let width = |line: &str| line.chars().count() + 1;
    let first = rows.iter().position(|row| row.changes()).unwrap_or(0);
    let lead: usize = rows
        .iter()
        .take(first + 1)
        .map(|row| width(&row.written(language)))
        .sum();
    let from = if lead <= budget { 0 } else { first };
    let before: usize = rows[..from].iter().map(|row| row.lines()).sum();
    let mut shown: Vec<String> = (before > 0)
        .then(|| Row::Folded(before).written(language))
        .into_iter()
        .collect();
    let mut used: usize = shown.iter().map(|line| width(line)).sum();
    let mut at = from;
    while let Some(row) = rows.get(at) {
        let line = row.written(language);
        // The first row from where it is shown goes in however long it is.
        if used + width(&line) > budget && at > from {
            break;
        }
        used += width(&line);
        shown.push(line);
        at += 1;
    }
    let left: usize = rows[at..].iter().map(|row| row.lines()).sum();
    shown.extend(more_lines(left, language));
    shown
}

/// The row that says `left` lines of a change did not fit, in `language`. None for none.
fn more_lines(left: usize, language: &str) -> Option<String> {
    let words = match left {
        0 => return None,
        1 => strings::text(language, strings::key::SESSIONS_AGENT_MORE_LINE).to_owned(),
        left => strings::format(
            language,
            strings::key::SESSIONS_AGENT_MORE_LINES,
            &[("count", &left.to_string())],
        ),
    };
    Some(own_line(&words))
}

/// `text` as a block of code of `kind`, in a fence longer than any run of its mark in it.
fn fenced(kind: &str, text: &str) -> String {
    let longest = text.split(|letter| letter != '`').map(str::len).max();
    let fence = "`".repeat(longest.unwrap_or(0).max(2) + 1);
    format!("{fence}{kind}\n{text}\n{fence}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn marked(old: &[&str], new: &[&str]) -> String {
        let language = crate::ffi::interface_language();
        let rows = compared(old, new);
        let lines: Vec<String> = rows.iter().map(|row| row.written(language)).collect();
        lines.join("|")
    }

    /// A file of `count` lines, `line 1` to `line <count>`.
    fn numbered(count: usize) -> String {
        (1..=count).map(|n| format!("line {n}\n")).collect()
    }

    /// The lines of the diff in what `change` wrote, between its fences.
    fn diff_lines(written: &str) -> Vec<&str> {
        let body = written.split_once("```diff\n").expect("a diff").1;
        let body = body.rsplit_once("\n```").expect("its end").0;
        body.lines().collect()
    }

    #[test]
    fn a_line_both_texts_have_is_neither_taken_out_nor_put_in() {
        // One taken out before, one put in after, and the line between is as it was.
        assert_eq!(
            marked(&["2019", "2020"], &["2020", "2021"]),
            "-2019| 2020|+2021"
        );
        // With nothing alike, all that was is taken out before what is put in.
        assert_eq!(marked(&["a", "b"], &["c", "d"]), "-a|-b|+c|+d");
        assert_eq!(marked(&[], &["c"]), "+c");
        assert_eq!(marked(&["a"], &[]), "-a");
        assert_eq!(marked(&[], &[]), "");
        // Lines moved apart keep what can be kept in order.
        assert_eq!(
            marked(&["a", "b", "c", "d"], &["a", "x", "c", "y", "d"]),
            " a|-b|+x| c|+y| d"
        );
        // However long the texts, only what changed is marked: the old way gave up past
        // 250,000 lines compared and marked every line of both.
        let old = vec!["same"; 2_000];
        let mut new = old.clone();
        new[1_500] = "changed";
        let rows = compared(&old, &new);
        assert_eq!(rows.len(), 2_001);
        assert_eq!(rows.iter().filter(|row| row.changes()).count(), 2);
    }

    #[test]
    fn a_change_is_its_path_over_its_lines_marked() {
        let item = json!({ "type": "diff", "path": "receipts/index.md",
            "oldText": "# Receipts\n- 2019\n- 2020\n\nEnd\n",
            "newText": "# Receipts\n- 2020\n- 2021\n\nEnd\n" });
        assert_eq!(
            change(&item, CAME_MOST_CHARS),
            "`receipts/index.md`\n\n```diff\n # Receipts\n-- 2019\n - 2020\n+- 2021\n \n End\n```"
        );
        // A file that is new has every line put in.
        let new = json!({ "type": "diff", "path": "a.md", "newText": "one\ntwo" });
        assert_eq!(
            change(&new, CAME_MOST_CHARS),
            "`a.md`\n\n```diff\n+one\n+two\n```"
        );
    }

    #[test]
    fn unchanged_lines_fold_to_three_around_each_change() {
        // A file of 400 lines with line 200 and line 390 changed: what is far from a change
        // folds, and two lines folded only where folding saves room.
        let old = numbered(400);
        let new = old
            .replace("line 200\n", "line two hundred\n")
            .replace("line 390\n", "line 390\nline 390 and a half\n");
        let item = json!({ "type": "diff", "path": "long.md", "oldText": old, "newText": new });
        let written = change(&item, CAME_MOST_CHARS);
        assert_eq!(
            diff_lines(&written),
            [
                "@@ 196 unchanged lines @@",
                " line 197",
                " line 198",
                " line 199",
                "-line 200",
                "+line two hundred",
                " line 201",
                " line 202",
                " line 203",
                "@@ 184 unchanged lines @@",
                " line 388",
                " line 389",
                " line 390",
                "+line 390 and a half",
                " line 391",
                " line 392",
                " line 393",
                "@@ 7 unchanged lines @@",
            ]
        );
        // A stretch only one longer than what is kept beside it is shown whole.
        let old = numbered(9);
        let new = old
            .replace("line 1\n", "first\n")
            .replace("line 9\n", "last\n");
        let item = json!({ "type": "diff", "path": "short.md", "oldText": old, "newText": new });
        let lines = diff_lines(&change(&item, CAME_MOST_CHARS)).len();
        assert_eq!(
            lines, 11,
            "nothing folds: seven kept lines between two changes"
        );
        // A file written again as it was says so, in one line.
        let same = json!({ "type": "diff", "path": "same.md", "oldText": numbered(50),
            "newText": numbered(50) });
        assert_eq!(
            diff_lines(&change(&same, CAME_MOST_CHARS)),
            ["@@ 50 unchanged lines @@"]
        );
    }

    #[test]
    fn a_change_far_into_a_long_file_shows_within_what_is_kept() {
        // Before, every unchanged line was kept and the step cut at 6,000 letters, so a change
        // after line 600 of a file showed as no change at all.
        let old: String = (1..=2_000)
            .map(|n| format!("a line of the file, number {n}\n"))
            .collect();
        let new = old.replace("number 1500\n", "number 1500, changed\n");
        let step = json!([{ "type": "diff", "path": "big.txt", "oldText": old, "newText": new }]);
        let came = came_of(&step);
        assert!(came.chars().count() <= CAME_MOST_CHARS, "{}", came.len());
        assert!(
            came.contains("\n-a line of the file, number 1500\n"),
            "{came}"
        );
        assert!(
            came.contains("\n+a line of the file, number 1500, changed\n"),
            "{came}"
        );
        // A new file too long for the step shows what fits, whole lines, and how many are left.
        let made = json!([{ "type": "diff", "path": "new.txt", "newText": old }]);
        let came = came_of(&made);
        assert!(came.chars().count() <= CAME_MOST_CHARS, "{}", came.len());
        let lines = diff_lines(&came);
        let (last, shown) = lines.split_last().expect("lines");
        assert!(shown
            .iter()
            .all(|line| line.starts_with("+a line of the file, number ")));
        assert_eq!(*last, format!("@@ {} more lines @@", 2_000 - shown.len()));
        assert!(came.ends_with("\n```"), "the block is closed");
    }

    #[test]
    fn the_first_change_shows_even_after_long_words_and_long_lines() {
        // Words that take the step's room leave a change its least, which still holds its
        // first change, past the lines before it that do not fit, which fold.
        let long_line = "x".repeat(3_000);
        let old = format!("{long_line}\n{long_line}\n{long_line}\nold\n");
        let new = format!("{long_line}\n{long_line}\n{long_line}\nnew\n");
        let step = json!([
            { "type": "content", "content": { "type": "text", "text": "w".repeat(10_000) } },
            { "type": "diff", "path": "wide.txt", "oldText": old, "newText": new },
        ]);
        let came = came_of(&step);
        assert!(came.contains("\n-old\n+new\n"), "{came}");
        // A line longer than is shown is cut, not dropped.
        let wide = json!({ "type": "diff", "path": "w.txt", "oldText": "", "newText": long_line });
        let written = change(&wide, CAME_MOST_CHARS);
        let shown = diff_lines(&written)
            .first()
            .expect("a line")
            .chars()
            .count();
        assert_eq!(shown, CHANGE_LINE_MOST_CHARS + 1);
        // With no room for the lines before it, the first change shows after them folded.
        let rows = [
            Row::Folded(10),
            Row::Kept("a"),
            Row::Kept("b"),
            Row::Kept("c"),
            Row::TakenOut("x"),
            Row::PutIn("y"),
        ];
        let language = crate::ffi::interface_language();
        assert_eq!(
            fitted(&rows, 20, language),
            ["@@ 13 unchanged lines @@", "-x", "@@ 1 more line @@"]
        );
    }
}
