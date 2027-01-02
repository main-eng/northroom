# ADR-0030: An agent is told it is in Northroom, and shows, pins and arranges what it made

- Tanner asked whether agents know how to open a tab or make a widget (2026-12-22). They do not:
  neither is in an agent's training. Asked ten plain things such as "Make me a timer widget", Claude
  Code and Codex made web pages for a browser, a Mac app and panels for Claude Code, and none ended
  beside the person's work (12 of 20 runs finished before the round was stopped, one of them having
  installed an app on the computer it ran on).
- With the tools, all 20 runs of the same ten requests ended with the widget pinned, and so did both
  runs of an eleventh that asked for two widgets in a given order, side and height: Claude Code in
  17 to 85 seconds, Codex in 53 to 189. A program stood in for the app in these; more requests were
  then made in the app itself, with and without a skin. Were an agent to come that knows all this,
  or never calls the tools, they are to be taken out.
- The bridge gives each conversation one server of tools, its own program started with
  `--tools <socket>`: `open_file` (a tab that waits), `widget_guide` (size, the theme's colours, how
  a page keeps data), `see_widget` (pictures of the page at three sizes a widget can have, in the
  person's theme, and one without its data), `pin_widget`, `unpin_widget` and `arrange_widgets`
  (places, sizes, the space between, hidden; given nothing, it tells how they are). Its
  instructions, read in every conversation, are one paragraph. The guide is read only when a widget
  is made. `settings_guide` (2026-12-28) says where the settings file is and what it takes
  (`docs/settings.md`, which people read too), with what the file can't say: the keys every command
  has now, the themes there are and what could not be used. The agent edits the file itself
  (ADR-0014), so there is no tool that changes a setting. **Why:** asked to change a shortcut or the
  theme, an agent knew of no such file.
- This reverses ADR-0005's "no MCP server", for this alone. Its reason was drift: tools that repeat
  what the files say go wrong as the files change. These repeat no file. They say what only the
  running app knows, they ship in the app, and the core's tests hold the sizes and colour names in
  the guide to the ones the app uses. The drive's files stay the agent's to read and write directly.
- The agent pins and arranges; the person need not press anything. A first design had the agent ask
  and a card with Pin and Not now over the message box. Tanner said the same day, in another session
  that passed it on, that it should be mainly the agent's doing, after another session made three
  widgets and told them to use the View menu. The person's own ways stay (ADR-0029). The agent is
  told to change what is pinned only when asked for something that needs it, and to say what it
  changed. Everything it can do there is undone from the widget's menu, taking one out leaves its
  file and its data, and a full stack is the person's to choose from.
- A file still opens behind the tab in use. No tool closes a tab or changes a setting.
- Leave for these tools is given by the bridge without asking, and only for the server the app gave:
  Claude's adapter says which server a tool is of and where it came from.
- The bridge asks the app through the session's terminal (`OSC 6973;northroom;tool=…`), and only a
  session whose agent the bridge runs on this computer is listened to. The app answers with an
  order, and the bridge says in the terminal which request that was (`tool-answered=…`): an app that
  comes back to a session reads all that was said, and does only what still waits. Nothing listens
  on the network; the socket is in a folder only the person can enter.
- The pictures are drawn by a web view that is never on screen. On a Mac it is given frames of its
  own to draw in, and what its styles animate is moved on for it. On Windows and Linux, where every
  live page is drawn as pictures, it is one of those pages with no place in the window, silent, and
  a picture counts once it has the size asked for (2026-12-31; until then the agent there was told
  that none can be made, and pinned what it had never seen). A session followed from the phone
  changes the computer's stack, which the phone does not show (ADR-0029).
- A look at a widget changes nothing: the page runs, and most make their tables as they start, so
  what it asks of a database goes to a copy that goes with the look (`Host::changing_nothing`). Past
  256 MB for one look, or 5 seconds for one database, it is only read. What its writer has yet to
  move into the file counts.
- **A page is told when each file it reads was written** (2026-12-31, `Last-Modified`,
  `Host::answer`), and the guide has it say so when the next figures are late. Nothing changes when
  a job stops, so old figures look like new ones. Five widgets made with the guide of before, over
  files last written three days ago: three said so, from a time in the file, and the two whose file
  holds none could not know; one of them called its figures today's. Ten made with this one all said
  so, and none did over fresh files. Rejected: a mark of the app's own on a widget that is late, as
  the app does not know how often a file is due.
- **A page that reads files or databases is shown once more with none of them** (2026-12-31,
  `Host::alone`), at the usual size, with the errors it has then. What it is made of is there:
  pages, scripts, stylesheets, pictures, sounds, films and fonts (`is_made_of`); any other file is
  not, and each database is an empty one. Of the 11 widgets on the owner's own Home 8 showed an
  error so, and an agent had no way to see it: it is how a widget looks to somebody who was just
  given it, and to its owner once a file is moved. The guide says what to do about it. Rejected:
  telling the agent in words alone, which is how the 8 were made; a switch the agent sets, which one
  that does not think of it never does.
- An answer is typed into the bridge's terminal, so none is given once the bridge that asked is
  gone: the shell there would run it, with what the person has at its prompt.
- **Rejected:** a long prompt added to every conversation (paid for each time, mostly unread); a
  folder of skills written into the person's drive (stale after an update, and theirs to clean up);
  tools for the drive's files.
