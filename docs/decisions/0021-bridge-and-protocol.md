# ADR-0021: The app runs a session's agent through a bridge that speaks the Agent Client Protocol

- A session started for a known agent by its plain command (`claude`, `codex`, `grok`, `gemini`,
  `opencode`, `agy`, `copilot`) does not start that agent's terminal program. (Cursor's `agent` was
  among them until 1.6.1: the registry lists Cursor's program with no sum to check it against, the
  bridge runs none unchecked, so every Cursor session ended with "not one that can be started here".
  Its session is its own terminal program again, as in 1.5.7, until the registry gives a sum.) It
  starts the app's bridge (`northroom-bridge`, `crates/northroom-bridge`) for that agent, as the
  session's first command in its own shell, under its keeper (ADR-0005, ADR-0017). The bridge starts
  the agent as its child and speaks the Agent Client Protocol with it (version 1; JSON-RPC, a
  message a line, over the child's input and output). The session shows as a conversation
  (ADR-0020).
- A command whose flags only choose what the agent's conversation has an option for is a
  conversation too, started with those options set (2026-12-20):
  `claude --dangerously-skip-permissions`,
  `claude --permission-mode plan --model opus --effort high`,
  `codex --model gpt-6.2-sol --dangerously-bypass-approvals-and-sandbox`. The app knows which flags
  those are (`sessions::bridge::chooses`): for Claude `--dangerously-skip-permissions` and
  `--permission-mode` with `bypassPermissions`, `acceptEdits`, `auto`, `plan` or `manual` (its mode;
  the adapter calls manual `default`), `--model` and `--effort`; for Codex
  `--dangerously-bypass-approvals-and-sandbox` (its mode `agent-full-access`) and `--model` or `-m`.
  It starts the bridge told what to set (`--sets <option>=<value>`, once for each, by the id and
  value the agent's adapter takes). The bridge sets them as a conversation opens
  (`session/set_config_option`) and gives the agent nothing the person said until every one is
  answered, so no turn begins in another mode than the one asked; it sets them again in a
  conversation begun by `/clear`, taken up by `/resume` or taken up at the next launch, since to the
  agent each is a new one in its usual mode, and the agent's own program keeps a flag across all
  three. An option the agent refuses fails the conversation, with what was asked and why in the
  agent's words, as the agent's own program does not start with a flag it does not take: going on
  would be a conversation in another mode, or with another model, than the one the command names.
  The command that starts the session again (`terminal::resume::again`, the one a new session is
  offered) is the agent's own flags, read back from what the bridge was told. Why: the owner,
  2026-12-20, whose own row is `claude --dangerously-skip-permissions` (approved in his settings
  file, and the last command he started): it opened a terminal, and he asked why it was not the
  conversation. A person types the flag they know, and the mode it chooses is one the conversation
  already lists. Copied: Zed, whose settings give each agent a `default_mode` and
  `default_config_options`, a map from an option's id to the value it starts with
  (`settings_content/src/agent.rs`, read 2026-12-20); here the command says it, so there is no
  setting (ADR-0018).
- A command that adds folders is a conversation too, opened in them (2026-12-20):
  `claude --add-dir ~/notes ../site`, `codex --add-dir ../site --add-dir ~/notes`, alone or with the
  flags above (`sessions::bridge::adds`). Claude's flag takes every word up to the next flag and
  Codex's takes one, as each program reads its own. Each folder is found as a shell would find it,
  from the session's folder or the person's own for a word that begins with `~`, and must be there:
  the app starts the bridge told its whole path (`--adds <folder>`, once for each), and the bridge
  names them in every conversation it opens (`additionalDirectories` in `session/new`,
  `session/load` and `session/resume`), so one begun by `/clear`, taken up by `/resume` or taken up
  at the next launch works in them too. An agent that does not say it takes them
  (`sessionCapabilities.additionalDirectories`) opens no conversation and says why, as with an
  option it refuses. The command is read as a shell passes its words on (`sessions::bridge::words`):
  quotes are taken off what they hold and a letter after `\` is that letter. A `~` in quotes is not
  the person's own folder, as it is not to a shell: `--add-dir ~/My\ notes` adds it, and
  `--add-dir "~/My notes"` names a folder that is not there. A command a shell would do more with (a
  variable, a pattern, a second command, a quote left open), a folder that is not there, and a flag
  of an agent whose adapter was not seen to take folders run in the terminal as typed, where the
  agent's own program says what is wrong. The command that starts the session again names the same
  folders by their whole paths. Why: the owner's approval of
  `Northroom/Plans/2026-12-20-agent-controls-audit.html`, card 4: his workspace has a space in its
  name, and a second folder is how one agent is shown two projects. Seen to take folders: Claude's
  adapter 0.118.1 and Codex's 2.16.1 (their `initialize` answers, 2026-12-20). Not checked: a real
  agent reading a file in an added folder; Antigravity and OpenCode say they take folders too and
  wait for a run of their adapters.
- A command with anything else added (`claude --add-dir ~/notes`, a prompt, a subcommand, a flag of
  an agent whose adapter was never run, the person's other commands in the settings file), a plain
  terminal the person types an agent's name into and a session on another computer are untouched:
  the agent's own terminal program runs in the terminal, as before. So the conversation is how a
  known agent starts, and the agent's own program is one row away (Terminal, then its name).
- The bridge finds how to start an agent in the protocol's public registry
  (`cdn.agentclientprotocol.com/registry/v1/latest/registry.json`), kept in the app's folder
  (`<app support>/agents`) and fetched again once it is 6 hours old. It starts the program the
  registry lists for this platform, downloaded over HTTPS, checked against the SHA-256 the registry
  gives and unpacked there, or else the package it lists, with `npx` from the person's own search
  path, or with the Node the app keeps for itself where the person has none (ADR-0034). The registry
  is believed about the version and nothing else (2026-12-31, `registry::SOURCES`): the start of
  each program's address, each package's name and what each agent is started with are written in the
  app. Nothing signs that file, and a program's sum is in it beside its address, so whoever could
  change it had a program of theirs run on every computer with the app. An entry that names another
  package, an address anywhere else or other arguments is not gone by, and the variables it gives
  are not read: the agent goes on at the version that is here, or a package at the one the app was
  made with, and the log says so (`not-updated`). A maker that moves needs a new version of the app,
  which `the_registry_lists_each_agent_from_its_source` tells us of as a release is made. Copied:
  Zed names each package itself and takes the version alone. Rejected: asking the person whether an
  agent may come from somewhere new, which nobody can judge and everybody answers yes; a list of our
  own, signed, which somebody has to keep up with seven makers every day. For Claude it names the
  `claude` on the person's search path as the program the agent runs, so their own Claude Code and
  its sign-in are used.
- The bridge is small on purpose. It passes on what the app orders and logs every message; it holds
  one conversation; it never answers the agent for the person (ADR-0005). It tells the agent it can
  do nothing for it (no reading or writing files, no terminals), so an agent acts through its own
  tools, as it does in a terminal; the things it says the app can do are ask the person an agent's
  questions (the protocol's form elicitation), which agents send only to an app that says so, and
  show the agents an agent starts each in a session of its own (the protocol's subagents, ADR-0023).
  It also says the app shows what the protocol has an agent send only to an app that asks
  (2026-12-19): plans (`plan`, a list or a plan written out, each by the agent's name for it),
  notices and compactions (`session.notices`, `session.compaction`, the latter with the summary
  kept) and options turned on and off (`session.configOptions.boolean`), which the app sets with
  `true` or `false`; Claude's adapter (0.118.1) and Codex's (2.16.1) send all four, and the log
  keeps them as they came. A plan's file (`path`), which Claude's adapter does not give yet, is not
  opened. What the person says while the agent works it gives the agent into that turn where the
  agent says it takes that (`_session/steering`, which Claude's adapter, 0.118.1, and Codex's,
  2.16.1, both serve and name in their answer to `initialize` as `_meta.steering.supported`), asking
  it to leave the words to the bridge should the turn have ended (`idleBehavior: promptRequired`);
  words it does not take are said as a turn of their own once the turn ends. The log holds them
  once, as the request that gave them, which the app reads as what the person said. The app and the
  bridge speak through the session's own terminal: the bridge reports with the escape sequence the
  activity hooks already use (the conversation's id, idle, working, needs the person, finished, what
  it asks, and what the agent said last), names the session by the terminal's own title sequence
  with what the agent calls the conversation, and the app writes it one JSON line an order (say,
  with files; answer; reply to questions; set an option; stop; stop one agent the agent started;
  take up an earlier conversation). So a session the bridge runs is listed, named, notified and kept
  through a quit exactly as any other, with no second channel to keep alive.
- The log (`<app support>/agents/conversations/<id>.jsonl`) is the conversation: every message sent
  and got, as passed, but for the bytes of pictures, each kept as a file in a folder beside the log
  named for the conversation (2026-12-26, `log::pictures`; one sent twice is kept once), and for
  what a step came to: agents send a tool's output twice, as content and as raw output, and the log
  keeps it once, with each long text of a step cut to 32 KB (`log::lean`). On the owner's longest
  log that output was 31 of 35 MB, and kept this way the same log is 9.5 MB. The log and its
  pictures are deleted when its session is ended (`sessions::bridge::forget`): the agent keeps its
  own record, which another session takes the conversation up from. One whose session ended any
  other way (a crash, a session an earlier version ended, an agent that ended by itself) is taken
  out once nothing uses it (below). The app reads it into the parts it draws
  (`sessions::history::bridged`) and into what the message box lists (the agent's commands, its
  options and what it asks). At the next launch a session's bridge is started again and told its
  conversation (`--resumes <id>`); it has the agent resume it, or load it where the agent can only
  do that, and says so in the conversation where the agent can do neither and a new one began.
- A session is at work while its agent goes on by itself (2026-12-26, `client::goes_on`). Claude
  starts again without being asked when something it left running ends, an agent it started finishes
  or another session writes to it, and before this the session said Finished while it did, for two
  stretches of over forty minutes on the owner's logs of 2026-12-26, and the button that stops it
  was not there. What it says, thinks or begins outside a turn puts its session at work; the cost
  its adapter tells at the end of every piece of work (`usage_update` with `cost`, 17 of 17 endings
  on those logs) ends it as a turn's end does; and a stop sends the same `session/cancel`, which
  Claude's adapter ends such work on. An agent that has never told a cost is not taken to be at work
  so, since nothing would say when it is over. Checked with the stand-in agent's `alone` in a
  scratch copy of the app: Working with the button that stops it, Finished after, and a press that
  ended it at its third step of eight. Not checked with Claude itself: when its work ends is read
  from the owner's logs, and what a stop does from its adapter's code. Rejected: a clock that ends
  it after a silence, which is wrong for each command that takes longer.
- A turn that ended because the agent refused, ran out of room for its answer or reached its most
  requests says so in the conversation and waits on the person (2026-12-26, `client::fell_short`).
  It said Finished, as a turn that was done.
- A session never waits for its agent to be updated (2026-12-22, `northroom_bridge::ready`). The
  bridge starts the version the kept registry lists where that is there, else the newest one that
  is, and once its agent runs it fetches the registry when that is due and the version it lists, for
  the sessions started after. What the registry listed is kept beside each program
  (`northroom-listing.json`), since an older version is started as it was listed and not as its
  successor is. One bridge does this for an agent at a time, by a file it holds locked, which the
  system lets go of however the bridge ends. The conversation says nothing of it: that a version was
  fetched, or could not be, is in its log only (`fetching`, `not-updated`). Only the first session
  ever started for an agent waits for a download, and what the person says meanwhile is said to the
  agent once it opens. Why: the owner's report, 2026-12-22, that a new session sometimes said
  "Getting Claude Agent…" and took long. The logs of his 19 starts say why: the two that met a new
  version of Claude's adapter (it had one on both of the last two days) were ready after 10.5 s and
  11.3 s, 8 to 9 of those the download; the others took 0.3 to 2.5 s. Copied: Chrome and VS Code,
  which fetch an update behind the running version and start it the next time. Rejected: a spare
  agent kept running so that one is always ready (each is an adapter and a Claude Code in memory,
  for the third of a second a start takes). Not covered: an agent that comes as a package (Codex,
  Gemini, Grok), whose runner fetches a new version as the session starts.
- A package is started at the newest version that has been out for two days, and npm fetches nothing
  newer for what the package needs (2026-12-31, `northroom_bridge::settled`). A version published in
  its maker's name by somebody else, or of something it depends on, is mostly found within hours,
  and the registry passes on a new one the same day (Grok's of 2026-12-31 was listed hours after it
  came out). The bridge asks npm behind its session, every 6 hours at the most, and keeps the
  version for the sessions after; until then it is the one the app was made with. What npm fetches
  is bound by `before` in the `.npmrc` of `no-project`, which the agent's own npm does not read.
  Rejected: a range for npm to choose in, which it asks the network about at every start (6.2 s in
  place of 5.0 s for Gemini's `--version`, npm 11.21 on the PC, 2026-12-31); `min-release-age`,
  which npm has only since 11.10. Known limits: a person whose own npm waits for longer than two
  days has it wait two for an agent; one who can't reach `registry.npmjs.org` stays at the version
  the app was made with; an agent with a program of its own is not held back, since its maker's page
  is the only one it comes from.
- What the bridge keeps that nothing uses any more is taken out (2026-12-19,
  `northroom_bridge::tidy`). As the app opens a drive: the log of each conversation that no session
  of any drive takes up again (by the command each kept to resume as the app quit,
  `transcript::keep_resume`) or reads now, and that no running program holds open; and each version
  of an agent's program that the registry kept in the folder no longer lists and that no running
  program was started from, works in or holds a file of, once the version it does list is there
  (2026-12-22: until then the older one is what the next session starts). As a bridge fetches a new
  version of its agent's program: the versions it replaces that nothing runs, first, so a nearly
  full disk holds the one fetched. A session outlives the app under its keeper (ADR-0017), and one
  started before an update runs on with the bridge and the program it began with, which know nothing
  of this, so what is in use is asked of the system (`proc_pidinfo` on a Mac, `/proc` on Linux), not
  of the bridges: a bridge of any version, and a program with no bridge around it, are seen alike.
  When the system can't say what one of the person's programs uses, nothing is taken out, and with
  no registry to read every version is kept. The folder is listed before the registry is read and
  both before the system is asked, so a log begun or a version fetched meanwhile is not taken. What
  was taken out goes to the diagnostic log, and what a bridge took out to its conversation's log
  (`tidied`). Why: logs of sessions that did not end by End Session, and every version of an
  adapter, were never removed; on 2026-12-19 the owner's folder held Claude's adapter at 0.117.0,
  0.117.1 and 0.118.1, about 400 MB each, two of them run by nothing, and six logs no session read
  (the owner's go-ahead of the open item, 2026-12-19). Copied: VS Code, which takes an updated
  extension's old folder out at a later start once no window runs it, and Homebrew's `cleanup`,
  which keeps the version in use. Rejected: a lock each bridge holds on its log and its program (a
  bridge started before this holds none, and a session can run one for weeks); deleting by age (a
  session left idle for a month is still read). Measured (2026-12-19, this Mac, 861 processes):
  asking the system takes 10 ms.
- An agent's earlier conversations in the same folder are offered where it lists them
  (`session/list`) and can take one up: the bridge asks for the list once, as the conversation
  opens, and the log holds the answer. The message box lists them under `/resume`, by title with how
  long ago each was added to, the newest first. It is the one row with a name the app gives: agents'
  own programs call this `/resume`, and their adapters offer no such command. Picking one has the
  agent take it up in place of the one open, between turns: by loading it where the agent can, so
  that it says the conversation again and the person reads it, alone, under a line that says it is
  an earlier conversation, else by resuming it unseen, with that line alone. The session, its log
  and its bridge stay the same; started again at the next launch, the bridge asks for the
  conversation last taken up. (The owner, 2026-12-10: typed `/resume` in his first real conversation
  and nothing was listed.)
- `/clear` is the app's to offer too, for an agent with no command of that name: agents' own
  programs have it, and their adapters offer none, since in the protocol a cleared conversation is a
  new one. Said between turns, it has the bridge begin a new conversation of the agent's in place of
  the one open (`session/new`), close the one left where the agent closes one (`session/close`), and
  ask for the earlier conversations again, so the one left is under `/resume`. The session, its log
  and its bridge stay the same; started again at the next launch, the bridge asks for the new one.
  The view shows the new conversation alone, from an empty screen, as Claude Code, ChatGPT and
  Claude's apps do; `/resume` likewise shows the earlier conversation alone (2026-12-18). The owner
  asked for it: seeing the conversation left after clearing made no sense. The log still only grows:
  the reader puts the conversation left by as the bridge notes it (`fresh`, `earlier`), and lets it
  go once the agent opens the other, or shows it again when the agent does not (an error, a new
  conversation the answer names none of, or a bridge that went before answering), since the agent is
  still in it; what the person said meanwhile then goes under it, as the bridge gives it there. Its
  agents are left with it, so nothing they say after shows, but for one the agent tells of again as
  it says an earlier conversation again, which has its row again: the one left may be the one taken
  up. Each such change is counted (`Reading::replaced`): the screen begins its view again on it, and
  the phone is told another conversation's name (`#` and the count), so it lets go of the parts it
  has. Rejected: keeping what was said before in view above a line saying a new conversation begins
  (the way of 2026-12-10), since the agent has none of it; and a log of its own for each
  conversation, since the session, its bridge and the phone know a bridged session by one log. (The
  owner, 2026-12-10: could not `/clear` a conversation. Checked with the stand-in only, by the
  bridge's, the reader's and the screen's tests; not run in the app or against a real agent.)
- What a review of the whole of 1.6.0 changed before it was released as 1.6.1 (2026-12-11; the owner
  asked for the review, 1.6.0 was tagged and never published):
  - An order's line is written so that a shell does nothing with it: every letter a shell acts on is
    written by its number (`\u0060` for a backtick), which reads back as the same JSON. The bridge
    shares its terminal with the shell that started it; when the bridge ended as the person sent
    something (a failed download, an agent that died), the shell read the line and ran what was in
    backticks or after a `$`. Shown with `sh` and `zsh` on the line as 1.6.0 wrote it; a test hands
    the line to the shells on the computer. The bridge also drops what it left unread as it puts the
    terminal back.
  - Typing a letter of more than one byte and then an unclosed `"` in the message box ended the app
    (`mentions::being_typed` cut the words inside the letter). The mark is now looked for as the
    letter before the quote.
  - What an agent asked and was never answered is asked no more once its bridge has ended or another
    has begun: it stayed over the message box after a restart, where an answer went to nobody, or to
    another request with the same number.
  - The choice that gives leave once is listed first, wherever the agent puts it: the first row is
    the one lit, which Return answers with, and it must never be "always".
  - An agent's own program is fetched and unpacked in a folder of the fetching bridge's own and put
    in place whole: a drive's sessions start together when the app opens, and one ran a program
    another was still writing. A download with no limit of its own is given up once nothing has come
    for a minute (the speech model's too).
  - A package is started in a folder of the app's own, `no-project`, and not in the session's
    (2026-12-26). In the session's folder, npm read that folder's `.npmrc` first, took the package
    from its `node_modules` and put that folder's programs before the person's on the agent's
    `PATH`: a cloned repository could name its own shell or registry, or hold a program called
    `node`, and it ran as the session began, before the agent asked for anything. On the Mac and
    Linux the agent itself still runs in the session's folder: npm starts a program through a shell,
    and the bridge gives it itself as that one (`start::as_npm_shell`), which steps back into the
    folder for the agent and for nothing else npm runs. The protocol has an agent go by the folder
    it is told, but Gemini starts the person's own servers of tools in the one it runs in. Codex's
    and Gemini's adapters were seen to start so in a project that held programs called `node`,
    `npx`, `sh` and theirs, and none of those ran. On Windows, where npm's shell looks for every
    program in the folder it is in first, the agent stays in `no-project`. Rejected: `npx --prefix`
    that folder, started in the session's, as it was for a day: a folder's `node` still ran, and all
    the agent ran took the prefix for npm's own, so `npm install -g` put programs there. A part of
    the `PATH` that is no whole path, as an empty one is, means the session's folder: the bridge
    takes it out of its own `PATH` as it starts, and so out of every agent's, since the first line
    of most asks for `node` by name. An npm before 8.18 does not start the agent through that shell,
    so with one the agent stays in `no-project`.
  - A conversation's log is its person's alone to read (mode 0600). A bridged session is taken up
    again with the bridge beside the app as it runs now, not at the path it started from (an
    AppImage is mounted somewhere else at each launch).
  - Known and left: with no `curl` (a new Ubuntu has none) no agent starts through the bridge; the
    session, or the agent's row in the first run, then says what to install, and the session shows a
    shell, where the agent's own command still runs it. Running the agent's own terminal program by
    itself in that case needs the app to notice that what a session runs changed without its agent
    changing (`terminal::Shared::foreground` records how an agent was launched only when the agent
    changes), and was not done unseen. A log is deleted by End Session while its bridge runs, and
    otherwise by the tidy once nothing uses it (2026-12-19).
- The protocol is read by hand as JSON (`serde_json`), with no crate for it: the bridge uses a dozen
  of its messages, tolerates fields it does not know, and a protocol crate at version 0 would be a
  dependency to keep in step for types the bridge would only pass through.
- A dictation timeout stops the audio queue on its own thread, even while the window is hidden. The
  next draw still picks up the last words. A Mac window capture now asks WebKit for the live page's
  pixels and discards the answer if the user switched pages. Only a scripted capture incurs this
  work.
- Follow-up checks on 2026-12-11 reproduced a lost draft when toggling the sidebar. A replacement
  view now takes the active draft, attachments and scroll position as it opens. The command list
  owns its drawing data through paint. A new request resets the selection to a one-time grant or
  Cancel. Only an answer to the displayed request can go out.
- The list accepts select options with usable IDs, including Claude's uncategorized agent picker and
  Codex's collaboration mode. An exact match comes first. Choosing a command with an input hint
  leaves it in the box for the person to finish. Loading an earlier conversation keeps the new
  commands and options even when skipping replayed text. The bridge records a change of conversation
  only once the agent accepts it.
- **Why:** the owner's ask, 2026-12-10, after a day with the first version (ADR-0020 as built
  2026-12-09, which read Claude Code's own history file and typed into its terminal program hidden
  underneath): changing the effort, using commands and dragging in a screenshot failed or half
  worked, and only Claude Code had a conversation at all. Every one of those was the app guessing at
  a terminal program from outside: a list of built-in commands kept by hand, a paste timed before a
  Return, a rule for when the hidden terminal had to show. The other desktop apps for agents get
  these right by speaking a protocol with the agent. One protocol that Claude Code, Codex, Gemini,
  Grok, Cursor, OpenCode and Antigravity all have an adapter for, in a registry, means one client in
  the app, not an SDK for each, and the next agent is a row in a table. Zed is the client copied: an
  agent is a child process spoken to over its input and output, and the agent's own options and
  commands are what the app lists.
- The first version was deleted and not kept beside this one (the owner, 2026-12-10: "Remove the
  fallback, we don't need it"): two ways for a session to be a conversation is two sets of rules for
  one screen. The phone link still reads Claude Code's own history for a session that runs its
  terminal program (ADR-0016).
- **Checked:** (2026-12-19) two more run it whole with a tidy: a session started before an update,
  on the old version under today's bridge and another under no bridge of today's, keeps its version
  and its log through a tidy and loses them once it ends, while the version no session runs and the
  log no session reads go; and a bridge fetching a new version takes out first the old version
  nothing runs, not the one a running session uses. Both fail when the system is not asked. Earlier:
  the bridge's own tests run the real program against the stand-in agent (36 unit tests, and 6 that
  run it whole: words said with a picture and a file, an option set, leave asked and answered, a
  turn stopped, the log, a conversation taken up again without logging it twice, an earlier
  conversation listed and taken up in the open one, questions asked and answered with the session
  named, an agent signed in to before its conversation opens, and an agent the registry does not
  list). In the app: ADR-0020's check.
- **Known limits:**
  - **Run against one real agent.** Claude Code (the owner, 2026-12-10, adapter 0.117.0): it signed
    in with his own Claude Code sign-in and answered three turns, and the log of that run reads as
    it should (three turns, 85 commands, five options). But the conversation showed blank: Claude
    Code inside its adapter inherited the session's environment, loaded the app's own activity hook
    (the one for an agent's terminal program) and named its own conversation to the terminal, so the
    app read a log that was not there. The bridge now starts its agent without `NORTHROOM_TERMINAL`,
    which that hook does nothing without, and the fault and its fix were both shown in a scratch
    copy with a stand-in that reports the same way. On the build with that fix the owner's next
    conversation (2026-12-10) ran as it should by its log: turns answered, 15 steps, a command of
    the agent's. Taking up an earlier conversation has not been run against a real agent: what
    Claude's adapter says again as it loads one was not seen. Codex, Grok and the others have not
    been run: what their adapters send was read from their sources, and the checks use a stand-in.
  - The first conversation with an agent downloads its adapter: a program or an `npx` package from
    the registry's publishers, run as the person. The registry is trusted for which version there is
    and for each program's checksum (2026-12-31); a package is trusted as `npx` trusts it, once it
    has been out for two days. Nothing is downloaded until a session is started for that agent, or
    the person picks it in the first run (ADR-0034).
  - An agent takes up the settings of the folder it is started in, and those have programs run at
    once: hooks, and servers of tools. Claude Code asks in a terminal whether a folder is trusted;
    through its adapter it does not, and nor does Codex. Each ran a scratch project's own program as
    the conversation opened, before a word was said (2026-12-26, adapters 0.120.1 and 2.18.0). So
    the bridge asks before it starts any agent (`trust.rs`), as an agent asks leave for a step, with
    the settings' own text shown. A folder is trusted for every agent, and no folder under it is;
    one trusted in Claude Code itself counts; the person's home, whose settings are their own, is
    not asked about. It is trusted as its settings were then (2026-12-31): the sum of each is kept,
    and one that says something else since is asked about again, alone. Until then a path was kept,
    so a change fetched from others ran whatever it said in a folder trusted before. Claude Code
    keeps only the path, so a folder trusted there is taken as it is when the bridge first meets it,
    and that is kept of one with no settings yet too: ones that come later are asked about
    (2027-01-01). What Claude Code may always do, which it writes to `settings.local.json` as the
    person allows it, is no change; in the settings a project shares it is. Copied: direnv, which
    keeps the sum of a folder's file and its path. Folders trusted before are asked about once more.
    Not covered: what a setting names, such as a script, which can change without it. Several
    conversations in one folder each ask, and one answer answers them all. Not covered: a program an
    agent finds some other way (a plugin that settings the person trusted name), and the folders a
    conversation adds with `--adds`. OpenCode 2.6.7 ran the server its project's `opencode.json`
    named, so its files are asked about too, and Copilot's and Grok's by what their makers write of
    them. Grok, Cursor, Gemini, Copilot and Antigravity were not run signed in, so whether they ask
    themselves isn't known: they are asked for all the same.
  - Claude's adapter is built on Anthropic's agent SDK, whose terms speak of signing in with an API
    key for products built on it. A person running their own Claude Code sign-in through it, as
    other apps that speak this protocol do, is the person's choice to make; the app does not read or
    pass on a credential either way (ADR-0005).
  - An agent that refuses to open a conversation until the person signs in (the protocol's error
    -32000) is signed in to by the bridge when it lists exactly one way of signing in: the bridge
    asks for that way (`authenticate`), the conversation says `Signing in with …`, and the
    conversation is opened again, once. What the sign-in then does (a browser, a credential it
    already holds) is the agent's. An agent that lists several ways has them listed over the message
    box for the person to pick one (2026-12-20; before, it said so as an error and the session fell
    back to a terminal): the bridge notes the ways as the agent names them (`sign-in`), the session
    needs the person, and the conversation asks "Sign in" with a row a way and what the agent says
    of each, the first lit, as it lists anything asked (`history::Wants::SignIn`,
    `bridged::account`). Picking one orders the bridge to sign in that way
    (`{"sign-in":"chat-gpt"}`), and the conversation opens as it was being opened; a way the agent
    refuses is said in its own words and the ways are listed again, with nothing failed. An agent
    that lists none is still signed in to in its own program in a terminal, which the error says. A
    way that is the agent's own program to run (the protocol's `terminal` way, with the arguments
    and environment the agent gives) is run by the bridge, not left to the person (2026-12-21): the
    bridge says it runs one (`auth.terminal`), without which Claude's adapter lists no way at all,
    so a person signed out of Claude Code was told to sign in "in a terminal, then reopen the
    session", and typing `claude` in a Northroom terminal only opened the same conversation again.
    Claude's adapter (0.119.0) opens a conversation for someone signed out and refuses what they say
    in it (-32000): the turn's refusal lists its two ways (Claude Subscription, Anthropic Console)
    as any ways are listed, the one picked runs `claude auth login` through the adapter
    (`Out::SignIn`, `sign_in::Program`: nothing to read, its last words kept for why it failed),
    which opens the browser, and what the person said is said again once it ends well, under a new
    number and logged once. A conversation nothing was answered in is opened anew for that and the
    first closed, since Claude Code went on as signed out in the open one for about half a minute
    after a sign-in and read it at once in a new one (seen with a made-up credential, 2026-12-21);
    one that holds something is kept. Stop ends the program and lists the ways again, and it ends
    with the bridge. Checked with the stand-in (`STAND_IN_SIGNS_IN=program`) in the bridge's tests
    and a scratch copy of the app, and with the real adapter signed out as far as its login program
    waiting on a browser that was not opened; no real sign-in was finished through it. The account
    the agent tells of (`auth/status_update`, which Claude's and Codex's adapters send) is a row of
    the `/` list while the agent signs out when asked: `/account`, with what the agent calls it and
    whose it is, which is given one thing, `sign-out` (`{"sign-out":true}`, the protocol's
    `logout`). Signed out, the conversation says so and the ways are listed again, one way too: a
    person who just signed out is not signed in unasked. An agent with a command of its own called
    `account` keeps it. Why: Codex signed out lists two ways and Antigravity four, so neither could
    be started in a conversation at all; the owner's approval of
    `Northroom/Plans/2026-12-20-agent-controls-audit.html`, card 2. Left out: a key typed into the
    box, which would be kept in the draft, the log and what Up recalls (the API key's way works when
    the agent finds its key in the environment, and is refused otherwise); a way that needs a
    terminal. A page the agent sends the person to, and the phone, were left out too until
    2026-12-30 (below). Signing out of Claude signs the installed Claude Code out everywhere, since
    the adapter runs it. Not checked with a real agent: the stand-in has two ways, refuses one and
    signs out. (The owner's first Grok session, 2026-12-10: it listed one way, `grok.com`, and
    refused with `no auth method id provided`, because the bridge had no sign-in step. Checked with
    the stand-in only; not yet seen with Grok.) Claude says it is not signed in at the first thing
    said.
  - **Signing in from any device, to any agent (2026-12-30).** The owner began a Codex session on
    their phone, was told to sign in, and had nothing to press. The first fix, the same day, knew
    Codex's way with a page and a code by its id; the owner asked for one that holds for every
    agent. So nothing here knows an agent by name: every way is offered on every device, and where
    to sign in shows in the conversation, which every device has, by whichever of these the agent
    does.
    - **It sends a page** (the protocol's `elicitation/create`, `url`), as Codex does: the bridge
      notes it (`page`) and it shows with its address written out whole, a link
      (`bridged::asked::page`). The bridge says it shows pages, without which Codex's adapter does
      not list that way. The agent is told at once that the person goes there, as they picked that
      way.
    - **Its own program signs in** (the `terminal` way), as Claude's, Copilot's and Antigravity's
      do: what the program says is shown (`says`, `words.rs`), and a line it leaves waiting for an
      answer is asked as any question is, and typed to it (`Out::Type`). The answer is kept in no
      log. The program is told it is run from afar (`SSH_CONNECTION`), so Copilot's gives a code in
      place of a browser that has to come back to the computer. An agent that opened no conversation
      is started again after it, as the protocol has it.
    - **It writes on its error output**, as Grok does when `authenticate` says `headless`: what it
      writes there during a sign-in is shown when it holds a web address, and otherwise goes to the
      session's terminal, as before.
    - **It says nothing**, as Gemini: after five seconds the conversation says that a browser, if
      one opened, is on the computer the session runs on.
    - A sign-in that fails, runs out or is stopped lists the ways again, for an agent with one way
      too: a code is good for minutes.
    - **A page outside a sign-in**, as when a server of tools wants its own account, is shown the
      same way, and the person says whether they opened it, since the agent waits to know. Only
      `https` addresses are shown; any other is refused.
    - **Rejected:** a list of which agent signs in how, which is out of date with each release of
      theirs; a browser's return to the computer passed on through the phone, which needs the phone
      updated and which, of the agents run, only Gemini would use; the sign-in copied from another
      computer of the person's, a credential the app does not read (ADR-0005); keys typed on the
      phone, which the log would keep.
    - **Known limits:** Gemini, and a server of tools whose sign-in comes back to `localhost`, are
      finished on the computer the agent runs on. OpenCode's sign-in is a menu that needs a
      terminal; it runs without an account. A person has to have allowed codes in ChatGPT's security
      settings (OpenAI's own rule). In the first run there is nowhere to type a code.
    - **Checked** on Windows: the built bridge with the real Claude (0.120.1), Codex (2.18.0),
      Antigravity (1.6.2), Copilot (1.0.129) and Grok (1.0.122), signed out, in homes made for it.
      Each came to its page, with its code where it has one; Claude's and Antigravity's programs
      read and refused a made-up code, which the log did not keep. No real sign-in was finished, and
      none of it was seen on a phone. The rest by the stand-in in the bridge's tests.
  - Only the flags listed above make a conversation. Any other flag of an agent's terminal program
    means nothing to the bridge, so a command with one stays a terminal, whole: none of its flags is
    dropped to make it a conversation. The list is kept by hand, against what each adapter was seen
    to take (Claude's 0.118.1 and Codex's 2.16.1, each run with the real bridge on 2026-12-20,
    nothing said: every mode, model and effort above was set and said back, and Claude's `dontAsk`,
    which its adapter has not, was refused). A flag an agent renames, or a value its adapter stops
    taking, ends as a terminal or as a conversation that says why it did not start, never as a
    conversation in another mode. Gemini's, Grok's, OpenCode's and Antigravity's flags are not
    listed: their adapters have not been run, and what they call their modes was not seen.
  - A session on another computer is its terminal.
  - **Windows** had no bridge until 2026-12-26. It is the same bridge there, told apart in
    `programs`, `tty`, `tools` and `tidy::uses`. Windows has no process groups, so what a bridge
    started ends by looking up what descends from it and shares its console, which leaves the
    browser a sign-in opened alone. The app's tools go through a named pipe only the person can
    open, in a socket's place. `curl` and `tar` are the system's own by their whole paths: Git's
    `tar` opens no zip, and reads the `C:` of a path as another computer. No program is asked for a
    terminal's foreground, so it is taken to be the program the shell started last that still runs
    and has no windows of its own (`terminal::agent::windows`), looked for each second and as the
    session writes; a program left running in the background reads as busy. A shell there is
    PowerShell, whose words are read and quoted its own way (`terminal::launch::ShellKind`). Its
    tests pass on GitHub's Windows (2026-12-26), a conversation in PowerShell's session among them,
    and there the agents themselves are fetched and started on a computer that never had one
    (`real_agents_are_got_ready_on_a_computer_with_nothing_installed`). The first of those runs
    found that a console drops every line feed on its way to a program that reads keys as they are,
    so nothing said was heard: an order ends with a return there (`order::LINE_END`). They found too
    that the registry lists some agents as the program itself, in no archive (Antigravity's for
    Windows, and others for every system), which is put in place as it is (`start::is_program`). Not
    seen there yet: a person signing in, and a whole day's work.
  - A phone sends a message and optional drive file ids to a specific bridged conversation. Escape
    and Control-C stop a turn. Return cannot grant permission. The device must echo the current
    offer's token to answer (amended 2026-12-11: to reject or allow once; since 2026-12-19 with any
    choice the agent gives, or answers to its questions, ordered as a press on the computer orders
    them, ADR-0016).
  - The tidy (2026-12-19) takes the log of a session whose keeper still runs but whose bridge ended,
    which shows its terminal and reads no log. A version taken out by one bridge in the instant
    another, which read the registry before it changed, is starting that version makes the second
    say its agent can't be started; starting the session again starts another or fetches one.
  - The earlier conversations offered are those the agent listed as this conversation opened, the
    first page of them, at most 50: one begun since is not among them until a new session is
    started. One is taken up only between turns.
  - The bridge holds no more of a conversation than the agent does: an agent that can't resume
    starts a new conversation after the app's launch, with the old one still drawn above it.
- **Rejected:**
  - An SDK for each agent (Anthropic's, OpenAI's app-server, and so on), as T3 Code has: four
    clients to write and keep, each in its own language's runtime, for what one protocol gives.
  - The bridge inside the app, with the agent as the app's own child: the agent would end with the
    app. In the session's terminal under its keeper it outlives a quit, an update and a crash
    (ADR-0017).
  - A socket or pipe between the app and the bridge: a second thing to reconnect after a quit, when
    the terminal is already kept.
  - Offering the app's file access and terminals to the agent, as an editor does: the agents listed
    act through their own tools, and it would be the app acting on the person's files for an agent
    (ADR-0005).
  - Keeping the conversation in the app's memory or a database: the log is a file an agent can read,
    and it is there after a crash.
