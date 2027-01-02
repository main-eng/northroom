# ADR-0026: The agents an agent starts work in a tray over the message box, and none of them opens

- While agents the conversation's agent started work, wait on the person, or ended less than 3 s
  ago, a tray shows over the message box and over the tiles of what is attached, as wide as the box:
  a row each with its sign (as ADR-0023's), its title, what it is doing now and a clock of how long
  it has been at it. The pointer on the row of one that can be stopped alone turns its clock to a
  cross that stops it; the box's ■ stops the conversation's agent and all of them, as before. Four
  show a row each; past four, three do (those that wait on the person first, then those at work,
  each in the order started) over "+N more", which shows them all, and then "Show less". A row that
  ended shows how for 3 s, then goes; with none left, the tray goes. The conversation ends over the
  tray, and what lists something over the box lists over it.
- What an agent is doing is its last step in the words its agent gave for what the step is for
  (Claude's `rawInput.description`, "Find notify_changed definition"), else as the agent names the
  step. A later word of a step that names it by its command again does not take the words' place.
- Where they were started, the conversation has one line in the steps' type: "Started 3 agents"
  while any works or waits, then "Ran 3 agents · 3 min", from the first beginning to the last end. A
  press lists them under it, a line each: its sign, its title, and what it is doing, or how it ended
  ("Stopped · 12 steps · 2 min", "52 steps · 2 files changed · 3 min"); another press folds them
  again. An agent that agents start has its row in the conversation too, where it was started.
- Nothing of an agent opens. Its log is not kept: the app reads only what its row says (its steps
  counted, the last in words, the files they changed, how it stands, and when it began and ended).
  The log page and its bar, Back and ⌘[ out of it, the arrows to the agents started with it, the "To
  Claude Code · About" tile and the line it put over what was said, and "Sent to Claude Code" are
  gone, and so are the boxed part with "Show all" and "Stop all" and the working line that named the
  agents at work: the tray stands for them. What the conversation's agent writes to an agent again
  shows as "Wrote to <title>", as before.
- The bridge's log says when each line was written (`"at"`, milliseconds since 1970:
  `northroom_bridge::log::AT`), so the clocks and durations are true after the app starts again and
  the log is read from its start. A log kept before has no `at`: its agents show no clock or
  duration, and one that ended leaves the tray at once. An agent its agent tells of again as it
  takes up an earlier conversation happened then: it has no times, and one told of as at work went
  with the agent that ran it, so it reads as stopped.
- The phone shows the same lines under what was said, and opens nothing. A phone that opened an
  agent's log before this asks for it with `history`'s `agent` field, and is told `no-history`,
  never the session's own conversation in its place.
- **Why:** the owner's verdict on ADR-0023, 2026-12-18: "I like being able to see the sub agents",
  but opening one "doesn't really give me much information", and the status could be "in the chat
  bar" or the rows not pressable. His own logs agreed: in the 15 agents of his sessions that day, 13
  wrote no words of their own; each took 11 to 111 steps (49 on average), most of them shell
  commands; so a log showed the task Claude wrote for the agent, a list of commands, and a report
  Claude retells in its next message. The rows showed the raw command
  (`cd "/Users/…" && git show …`) while Claude's plain words for it were in the log, unread. What
  others shipped by then (`Northroom/Plans/2026-12-18-subagents-in-the-chat-bar.html`): Claude Code
  a panel under the prompt, a row each with its last activity and a clock, gone once the agent ends;
  Codex's IDE a panel above the composer with "stop all"; T3 Code a panel of each agent's task and
  how long it has run; GitHub Copilot's agent sessions folded by default with one live line of what
  it is doing; Cursor and Zed open a transcript, and Cursor's forum has people stuck in it ("Loading
  Chat" forever, no way back, the reply box gone). The owner chose the tray and no opening ("build
  that out").
- **Checked** (2026-12-18) in a scratch copy of the app with the stand-in agent, whose ten agents
  now take a step a second, each with the words Claude gives: the tray showed three rows over "+7
  more", each with what it was doing in those words and a running clock, under the question the
  second asked; the pointer on the first turned its clock to a cross, and a press stopped it
  ("Stopped", its clock still); answered, the second finished; rows that ended showed it a moment
  and went; with all done the tray went, and the conversation said "Ran 10 agents · 11 s", which a
  press listed with each one's steps and time, as the stand-in took them. Unit tests cover the rest:
  the tray's rows, cross and line; its place over the box; the reader's words, times, a log kept
  before and one said again. A review of the change found that once the tray went, where its line
  had been still took a press meant for the conversation; that, and an agent said again by its name
  alone reading as at work, were fixed, each with a test shown to fail without the fix.
- **Known limits:**
  - Claude Code has its agents write their findings to Claude, not to the person: what an agent
    found is what Claude says of it. Nothing shows the report itself.
  - A clock moves only while the window draws, which it does frame by frame while the tray shows.
  - The tray's rows are shown in the order the agents started, and one that started later can take
    the place of one that ended in the same spot.
  - The phone's rows do not move while the phone shows them: they are as last read.
- **Rejected:**
  - Opening an agent's log, in place or in a panel (ADR-0023, Zed, Cursor): see Why. Should agents
    come to write to the person as they work, a press could show what they wrote, under the row.
  - The report under its row in the conversation: Claude says what it makes of it, in its next
    words.
  - Keeping the boxed rows in the conversation, unpressable (the owner's option B): the rows scroll
    away while Claude goes on and agents work, which is why ADR-0023 needed a second line over the
    box naming them. Status in two places is one too many.
  - Token counts and costs on the rows (Claude Code, Copilot's setting): numbers the person would
    not miss.
  - A row for each agent in the sidebar: as ADR-0023 rejected it.
  - The time an agent began as the app first read it, without the bridge saying when: every agent
    would seem to begin again each time the app starts and reads the log from its start.
