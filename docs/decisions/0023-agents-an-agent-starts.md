# ADR-0023: The agents an agent starts show where it started them, and each opens to its own log

- **Replaced in part by ADR-0026 (2026-12-18):** no agent's log opens any more, and the agents at
  work show in a tray over the message box. What stays of this record: the protocol's subagents and
  the bridge that counts them, a row where they were started, what an agent asks under its name,
  Stop for one or all, and the phone's rows. The rest is kept below as it was decided, for the
  reasons it was given up.

- When a conversation's agent starts agents of its own (Claude Code's Agent tool, Codex's
  `spawn_agent`: the protocol's subagents, stable in its version 1 since 2026-11-20), each shows as
  a row where it was started. Those started together share one part, under a line that counts them
  and how they stand ("3 agents · 1 needs you · 2 working") with "Stop all" at its right while one
  of them can be stopped. A row is the agent's sign (a turning ring at work, an amber dot when it
  needs the person, a tick once done, a square once stopped, a cross once failed), its title, and
  what it is doing ("48 steps · Fetch ftc.gov…") or did ("96 steps · 3 files changed"). Past eight,
  the first eight show over a line, "Show all 23", that shows the rest, and then "Show less". The
  working line over the message box names the agents at work while none of their rows is in view ("2
  agents working: …"), and a press on it brings their part into view.
- A press on a row shows that agent's log in the same tab, in place of the conversation, under a bar
  that stays at the top: back to the log it was opened from, which Escape and ⌘[ (Back) do too; its
  title; "2 of 7" with arrows to the agents started with it; Stop while it works and its agent lets
  it be stopped alone; and how it stands, what kind it is and who started it. The log is drawn as a
  conversation is (ADR-0020): what the agent that started it told it is at the right under that
  agent's name, where what the person says goes; its words, thinking and steps follow; and the last
  of its words, what it sent back, is under "Sent to Claude Code · the only part Claude Code sees",
  since that is all the agent that started it gets of the log. A working agent's log opens at its
  end and follows it, a finished one's at its start. An agent that starts its own shows them as rows
  in its log, and the bar's back names it.
- The message box under an agent's log goes to the conversation's agent, and says so: the first tile
  over it, before any file attached, reads "To Claude Code · About: <title>", and what is said is
  sent under a line that names the agent ("About your agent “…”:"), so the conversation's agent can
  pass it on. The tile's cross takes it off, as a file's does. Saying something shows the
  conversation again, where the answer comes.
- What an agent asks shows in the message box as any question does, under the agent's title ("Read
  the app log asks: Run ls"), over the conversation and over its log alike; answered in either, it
  is answered. A turn's end takes away what the conversation's agent asked, and leaves what its
  agents ask, who may work on after it.
- The bridge says the app shows subagents (`clientCapabilities.subagents`). The agent then runs each
  in a session of its own, announced before anything of it (`subagent_update`: title, kind, how it
  stands, whether it can be stopped alone), and the two speak by messages between sessions
  (`session_message`): what it was told to do, and what it sent back. The core reads each session's
  messages into that agent's own log (`sessions::history::bridged::agents`), and nothing of an agent
  goes in the conversation's own log but its row. The bridge counts the agents: a session works
  while its agent's turn does or any agent it started is at work or waits, so a turn that ends with
  background agents running leaves it working until the last of them ends. Stop stops the turn and
  every agent at work that can be stopped; one agent is stopped by an order of its own
  (`stop-agent`), and what it asked is answered with no choice made. Clearing the conversation, or
  taking up an earlier one, stops its agents the same way, and none of them counts after, whatever
  it says. One said again as a conversation is taken up went with the agent that ran it, and is not
  counted.
- The phone shows the rows under what was said, with the same signs and words (`agents` parts,
  docs/phone-link.md). A tap on a row opens that agent's log, which it asks for by the agent's id
  (`history` with `agent`) and reads again every 2 s while the agent works; it is read there, not
  written to.
- **Why:** the owner's ask, 2026-12-17: "there's really no way to view sub agents". Before this the
  steps of an agent's agents were poured into the conversation's own with no name on any line: in
  one of the owner's research sessions, 752 of the 769 steps listed were seven agents' interleaved,
  folded into lines of "200 steps · Fetch …", and their own words were not shown at all. What others
  shipped was read first (`Northroom/Plans/2026-12-17-subagents.html`): Zed, this protocol's
  reference client, shipped the same on 2026-12-02 as cards in the conversation that open to the
  agent's whole thread in place; Codex, OpenCode, Claude Code, Cursor, Copilot and Antigravity all
  open an agent's own log; Zed, Claude Code and Copilot keep agents out of the sidebar, and Codex's
  users complain that its sidebar floods with them.
- **Checked** (2026-12-17) in a scratch copy of the app (`NR_SUPPORT`, `NR_WORKSPACE`,
  `NR_METADATA`, `NR_KEEPERS`) with Claude's adapter 0.118.1 and the owner's own Claude Code: two
  agents started together showed as one part, counted, a row each; a row opened that agent's log
  under its bar with the task Claude gave it, its step and its report under "Sent to Claude Code";
  the bar's arrow showed the other; Escape and the bar's back showed the conversation as it was
  left; Claude's separate messages after its agents reported stayed apart. With two background
  agents sleeping 60 and 90 s, their rows turned after Claude's turn had ended while the session
  stayed under Working in the sidebar; Stop on the 90 s agent's bar sent `session/cancel` for that
  agent's session alone, its row said Stopped, and Claude said it was stopped. Before building, the
  adapter was run alone with the capability on: an agent's words, its steps, its question (carrying
  its session) and its report arrived as described, and a conversation taken up again replayed each
  agent's log. Codex's adapter (2.14.1) sends the same messages by its code; it was not run.
- **Known limits:**
  - A log kept before this has its agents' steps in the conversation's own, as it was read then.
  - Codex keeps what it tells its agents to itself by default, so the bar of a Codex agent says the
    task was not shared.
  - The sidebar's rows say nothing of a session's agents beyond Working and Needs you: the plan had
    its agents in a preview beside the row, but the sidebar shows no such preview.
  - An agent's row hidden behind "Show all" is not named by the working line while the part is in
    view.
  - The phone's link to an agent's log was checked by its tests and the core's, not on a phone.
- **Rejected:**
  - A row for each agent under its session in the sidebar (the owner's first idea; Herdr, OpenCode's
    desktop app and Devin do it): rows that look like sessions but can't be typed into, resumed or
    ended, as the protocol allows none of those for an agent; they push the person's own sessions
    down and go minutes later. The sidebar's Recent group was removed on 2026-12-06 partly for
    holding "each agent started by another agent".
  - Typing to an agent itself: the protocol has no way to, and Codex and OpenCode removed it in 2026
    as "a second, conflicting source of work". The box names who it goes to instead, as a Codex user
    asked (openai/codex issue 34377).
  - Zed's preview of an agent's last entries in the conversation before it opens: a row already says
    what its agent is doing, and two ways to see one log is one more than needed.
  - Grouping the steps by Claude's own `_meta.claudeCode.parentToolUseId`, as a bridge that does not
    say it shows subagents gets them: one agent's fields, where the protocol's messages serve every
    agent that sends them.
  - A panel over the message box listing the agents at work (Codex's IDE): the working line names
    them while their rows are out of view.
