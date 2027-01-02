# Context

Northroom shows a folder on your computer as it is. You run your own AI agents in sessions inside
the app, and they make and change files with their own tools. There is no Northroom file format
(ADR-0003), no account (ADR-0008) and no backend (ADR-0006).

## Terms

- **Drive**: The folder the app shows. Picked in the first run (any folder the person already has,
  ADR-0002, ADR-0034) and changed with Change Folder… One at a time.
- **Folder**: A folder in the drive, at any depth.
- **File**: Anything in a folder, in any format.
- **Sidebar**: The strip at the window's left: the tree, with the sessions list under it, which
  starts a session and lists the open ones. Dragging its right edge makes it wider or narrower, and
  dragging the line above the sessions list gives the list more of it or less. The title bar's first
  button, ⌥⌘S or View ▸ Hide Sidebar puts it away, and the file shown then takes the whole window;
  the button then has a dot while a session needs you. At its foot are the name of the computer
  whose drive it shows and the app's menu, with Settings in it. The one way to see the drive
  (ADR-0018).
- **Tree**: The drive's files in the sidebar, by name in Finder's order (numbers as numbers, case
  aside). A folder opens in place under its row, and closes again. The one file selected shows
  beside the sidebar.
- **Palette**: The command palette, shown as Search: ⌘K or View ▸ Search…. One box that finds by
  name the drive's commands, the running sessions and, once something is typed, the drive's files
  and folders (ADR-0025). A file opens in a tab and a folder in the tree. Nothing is kept for it:
  the drive is walked each time it opens.
- **Home**: What shows while no tab is in use: the widgets and the start box. It is a place, not a
  tab, and is always there. The house beside Back and Forward, lit while it shows, and ⌘T go to it.
- **Page**: A Markdown file, edited as blocks (paragraph, heading, list, to-do, quote, code,
  divider, table). Front matter is kept but not shown. An edit rewrites only the blocks it changed.
  What is typed is saved a second after the typing stops, and a change another program made to the
  file meanwhile is merged in, block by block.
- **Preview**: How a file is shown: a page as blocks, HTML as a live page with no network, video
  playing, a 3D model drawn by the core and turned with a drag, a table as a grid with a workbook's
  charts over its cells, a PDF, document or presentation as its pages, a font as a specimen,
  anything else as its details (ADR-0015). A page is edited as blocks. A view changes its file only
  where everything else in it stays as it was: text files are typed in, a cell of delimited text, of
  a workbook (the formulas that read it are worked out again) or of a database is typed over, a text
  cell of an OpenDocument spreadsheet, a one-line field of a contact or an event and a run of a
  Word, PowerPoint, OpenDocument or rich text file's text are typed over, an Office 97–2003 file
  takes a number or text of the same length written over in place, a file that is text under a view
  of its own (an HTML page, an SVG, a text 3D model) is typed in as its source (View → Show Source),
  a PDF form's fields are filled in, a picture or a film is turned a quarter turn (View → Rotate
  Left or Right), and a file that is not text shows the text it holds as its source: a sound's tags,
  a font's names and a film's title as a form (View → Show Details), a binary model's JSON, notes or
  name, and the words of a Keynote, Pages or Numbers document; and an entry of a zip is renamed.
  Every other view only shows its file.
- **Long file**: A text or delimited file of over 1 MB, of any size (ADR-0031). It is read a piece
  at a time as it is scrolled, and is selected and copied but not typed in. Its rows are counted
  while the first of them show.
- **Settings file**: `~/.config/northroom/settings.json` (`%APPDATA%\Northroom` on Windows). Holds
  the drive, appearance and your own agents (`agents`: each the command that starts it, flags
  included). The app, the person or an agent can edit it; changes apply live (ADR-0014).
- **Skin**: The look of the whole app (ADR-0027): a preset the app ships, or a folder
  `<name>.nrskin` in `skins/` beside the settings file, holding `skin.json` (its colours for each
  theme, its four state colours, its picture and how much of it shows) and what it names. A picture
  alone is a whole skin: its colours are read from it. On a Mac it is a scene that moves, and the
  window's parts are panes of glass over it, as clear as their words allow; elsewhere, and for a
  GIF, it shows still or looping behind a veil. A skin may also lay materials under the title bar
  and the sidebar, draw frames along their edges, bring its own glyphs and marks (SVG, in one colour
  or in their own), and faces for every word, for code and for headings (all shown as the skin is
  put on). It has no sounds. Nothing in a skin runs. The layout is never a skin's. What the person
  changes of a skin is kept apart from it (`appearance.changes`), so a new `version` of the same
  `id` brings the rest and Reset gives the skin's own back. One is sent to someone as a file,
  `<name>.nrtheme`; the skin library (`skin::library`), once it opens, has more online.
- **Session**: Your shell, and the agent you start in it, running in a folder. The sessions list's
  New session row, ⌘N or a folder's New session starts one with what you started last, in the folder
  selected in the tree, else the folder the selected files share, else the drive's own; its arrow or
  a right click lists the agents installed (the six of the first run where there is none) and your
  own in the settings file, each by its command, and a plain terminal. Open sessions are listed in
  the sidebar under the tree, the ones that need you first, each by the task its program reports,
  else its agent's name, else its program or folder name; a press shows one beside the sidebar, its
  X ends it, and ⌘-click or Shift-click selects several, which a right click ends together. A
  session stays listed until you end it: closing its tab, quitting or relaunching never does. A
  conversation is open in one session: resuming, in another session, one that a session is already
  in shows that session and ends the other. The app knows which agent runs in it (ADR-0005). A
  session started for a known agent by its plain command (`claude`, `codex`, `grok` and the like) is
  a conversation: the app's bridge runs the agent over the Agent Client Protocol (ADR-0021), and the
  app draws what you said, what the agent said as formatted text whose links and file names open,
  and what it did as short lines, with a message box under it. As you type `/` the box lists the
  agent's own options (model, effort, mode) and commands to pick from; what the agent asks you is
  listed there with its choices; files dropped on it or pasted are attached to the next thing you
  say (ADR-0020). The agents its agent starts are a line where it started them ("Ran 3 agents · 3
  min"), which a press lists, and while they work a tray over the box says what each is doing and
  for how long, its cross stopping one; none of them opens (ADR-0026). Any other session is its
  terminal: a plain terminal, a command with flags, a session on Windows or on another computer. An
  agent started there runs as its own terminal program. It is not a file: open sessions are kept in
  the app's own data. On macOS and Linux its shell runs under a keeper, so it and its agent keep
  running while the app quits, updates or crashes, and come back as they are (ADR-0017).
- **Start box**: The message box at the foot of Home, where a conversation has its own, and where a
  session begins. What is typed there and sent with Return starts a session in the folder a new
  session starts in, with the agent, model and effort set in the box, and is the first thing said in
  it, with the files attached. A press on those lists the others, and the other agents that start a
  conversation; with none installed it offers the six the first run does, which the app fetches. A
  web address alone opens its page in a web tab instead. It takes the keys by itself once, after the
  first run, with a first message written in it and selected (ADR-0034). Nothing is kept for it.
- **Phone**: A phone paired with this computer by Connect Phone…'s QR code (ADR-0016). It lists the
  running sessions, shows what was said in one as a conversation where the app's bridge runs its
  agent or its agent keeps a history the app reads (else its terminal, fitted to the phone's width),
  and types into it. It opens the drive's files in views of its own and types in a page as it is
  laid out, each change made by this computer. Nothing leaves this computer but what the phone is
  shown.
- **Computer**: Another computer running Northroom, paired with this one by a link or reached
  through SSH (ADR-0032). The sidebar's foot names the computer the window shows, and a press there
  lists them; ⌘1 is this one, ⌘2 the next. Showing another puts its tree, tabs, Home and sessions in
  place of this one's, drawn by this computer and changed there, and leaves this one's as they were.
  Its tabs are the same on every computer that shows it (ADR-0039). The foot has a dot while a
  session needs you on a computer that is not shown. Northroom > Stay Reachable When Closed has this
  computer serve the others with no window open, from when you sign in.
- **Machine**: A computer reached through SSH, added with Connect Over SSH… by what `ssh` is given
  for it (ADR-0019). It needs no window open: Northroom with no window (`northroom-host`) serves its
  sessions and its drive, and is copied there when missing. It is one of the computers the switcher
  lists.
- **Call**: Talking with an agent by its maker's own voice, from the phone (ADR-0035). What is asked
  aloud is done in the open conversation.
- **Dictation**: Saying what would be typed (ADR-0022). The microphone in the message box of a
  conversation or of Home, or ⌥Space, hears the person: a tap stays on until the next one, a hold
  hears while it is held, Escape drops it. Five bars move with the voice meanwhile. Stopped with the
  microphone or its key, the words are put in the box at the caret, to read and send; stopped with
  Return, or with the box's send button where something was already typed, they are sent as soon as
  they are written down. It stops by itself after a minute of quiet or ten minutes of talk, and the
  words wait in the box. The words are written on this computer by the scribe (`northroom-scribe`),
  which the app starts at the first press and which gets its speech model (671 MB) then. A Mac only
  so far.
- **Web tab**: A page from the web in a tab, in the system's own web view (ADR-0028): opened, while
  Northroom is the default browser, by a link pressed in a conversation, on a page or in a PDF or
  ⌘-pressed in a terminal, and always by a `.webloc` or `.url` file, an address typed in Search ⌘K
  or in the start box, or Open Location… (⌘L). One row over the page holds Back, Forward and Reload,
  which walk the page's own history, and its address field, which shows the host and takes an
  address or words to search for; the title bar's Back and Forward are for what the tab showed
  before. What a page asks (`alert`, `confirm`, `prompt`) is drawn over the page alone. While
  another browser is the default a link opens there, and ⌥ with a press opens it in the other of the
  two. A web tab is sealed from the drive and the app: no `file:`, no page host, no bridge, and a
  website data store of its own that keeps sign-ins. Downloads go to the Downloads folder. A Mac
  only so far.
- **Widget**: A live HTML file pinned to Home, on any cells of its fine grid, with the space between
  widgets and the background the person chose. Its layout belongs to the drive's view choices. The
  file stays where it is (ADR-0029).

## Who owns what

| Area                                                  | Owner                                                                                                                                             |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Rules, state, layout, words and requests              | Core, `apps/native/core`                                                                                                                          |
| Drawing, input and platform calls                     | GPUI shell, `apps/native/gpui`                                                                                                                    |
| Live HTML pages                                       | Core `page/host/` with the shell's `webhost`                                                                                                      |
| 3D models, their stills and the opened model          | Core `model/` on the GPU, with the shell's `screens/model.rs`                                                                                     |
| Updates                                               | GitHub releases, checked and verified in core `update/`                                                                                           |
| A paired phone's link (ADR-0016)                      | Core `remote/` with `crates/northroom-link`                                                                                                       |
| What a company forbids (ADR-0037)                     | `crates/northroom-link/src/rules.rs`, with core `rules.rs`; the page for IT is `docs/company-rules.md`                                            |
| A session's shell while the app is away               | `crates/northroom-keeper` (ADR-0017)                                                                                                              |
| A session's agent, run over the Agent Client Protocol | `crates/northroom-bridge`, with core `sessions/bridge.rs` (ADR-0021)                                                                              |
| What is said, written down (ADR-0022)                 | `crates/northroom-scribe`, with core `dictation/` and the shell's `kit/microphone.rs`                                                             |
| A computer with no window, and SSH to it              | Core `remote/host.rs` and `remote/install.rs`, with the program `crates/northroom-host` (ADR-0019)                                                |
| Another computer's drive in the window (ADR-0032)     | Core `places.rs` and `remote/reach/`; served by `remote/folders.rs` and `remote/service.rs`; reachable with the window closed by `remote/stay.rs` |
| Marketing, FAQ, download and legal pages              | The `main-eng/northroom-web` repository                                                                                                           |

## Rules of thumb

- Media time is seconds, durations are milliseconds, layout is points from the top-left.
- Parse untrusted input where it enters, then trust the type.
- Use `Option` for absence, with one stored form for "none".
- Before retrying an approach, search [docs/decisions](docs/decisions) for it: it may have been
  rejected there. [DECISIONS.md](DECISIONS.md) lists what has been decided.
