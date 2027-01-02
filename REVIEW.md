# Review

What every review of a Northroom change checks, besides [DECISIONS.md](DECISIONS.md) and the
[code standards](.claude/skills/code-standards/SKILL.md). Each line is a bug a review found after
every gate had passed. When a review finds another kind, its fix comes with a test that fails
without it, and the kind gets a line here.

## Always check

### Text and input

- A string cut at a byte offset. After a letter of more than one byte (é, a dash, any CJK letter)
  the cut falls inside the letter and the app ends (1.6.1: a quote typed after `café`).
- A place kept from an earlier layout, such as a selection, used after the words changed (1.6.1).
- A line typed into a terminal or a shell command built from a file name or a person's words. Every
  letter a shell acts on is escaped or written by its number (1.6.1: backticks and `$` ran).
- A file a person writes by hand: commas, a byte order mark or one letter that isn't UTF-8 lose only
  their own word, not the file (1.13.0: `words.txt`).

- A common prefix or suffix counted in bytes or UTF-16 units can stop inside a letter. Replace one
  accented letter or emoji with another that shares its first or last unit.
- A message box reused to edit an earlier message must keep unsent words and attachments safe.
  Replies to several messages can arrive out of order. Deliver the messages in the order spoken.

### What acts without the person

- A key that answers a question while the person was typing something else (after 1.18.0: Return
  after "no, stop" allowed the command). A press or a chosen row answers; words don't.
- A link from another program that changes something when it opens. Show what it would do and ask
  (after 1.18.0: any page could pair the phone with another computer).
- A tool run in the session's folder that reads its settings there, as npm, git and Python do. A
  cloned repository is a stranger's (after 1.18.0: `npx` ran the shell its `.npmrc` named).
- An agent started in a folder nobody was asked about. The settings there run programs before a word
  is said (after 1.18.0: Claude and Codex, through their adapters). `trust.rs` asks first.
- A yes kept by the name or the path of what it was given for. What is there changes later and runs
  unasked: keep a sum of what was shown (after 1.27.0: a fetched change added a hook to a trusted
  folder).
- A list fetched from somewhere that says what to run. Unless it is signed it says which version and
  nothing else; where a program comes from, and what it is started with, is written in the app. Its
  sum beside its address proves nothing (after 1.27.0: the registry of agents).
- A safeguard the decisions promise that one platform lacks. Run its check on all three (after
  1.18.0: the Mac took an older version as an update).

### Files from anyone

Skins, SVGs, fonts, pictures, documents and every path an agent names are untrusted.

- Read on the thread that draws. A pipe, `/dev/zero`, a link or a huge file hangs the app, and hangs
  it at every start when a setting names it (1.13.0: an SVG `<image href="/dev/zero">`, a pipe named
  as a picture). Open only plain files, and read no more than a limit. An open made only to watch a
  file waits on a pipe too (1.17.0: a pipe named as a database's `-wal`).
- A picture asked for at a size worked out from what it holds. A drawing (SVG) is made as large as
  it is asked for, so the size has a limit of its own (1.18.0: a small mark in an icon, 27 GB).
- A size taken from what a file says (its metadata, a header, a link's target) instead of what is
  read, and compressed data inflated to its end (1.13.0: a WOFF2 Brotli bomb).
- A link where the app writes a file: replace it, never write through it (1.13.0). A link the person
  has in the drive to another file of the drive is followed, and stays a link (after 1.18.0: saving
  `CLAUDE.md` left `AGENTS.md` old).
- A save that loses what else the file was: its mode, its access list, its attributes (after 1.18.0:
  a private `.env` became readable by everyone). `drive::replace` keeps them.
- A reader that calls itself, or follows a reference, for as long as the file says to. Give it a
  depth, a set of what it has read, or a total; then add a file that broke it to
  `tests/fixtures/damaged` and run `NORTHROOM_DAMAGE_ROUNDS=500` on the `contained` tests (after
  1.18.0: a PDF of 251 bytes froze the app and one of 394 ended it).
- A reader of a format other programs write, tested only on files its own tests wrote: both have the
  same idea of the format. Draw files by the programs people use, beside another reader (up to
  1.28.0: tax forms without digits, pages saved on a Mac without words; `pdf::beside`).
- `clamp` with bounds from a file. It panics when they are the wrong way round or not numbers.
- A file for the person alone, such as a log, is mode 0600 (1.6.1).
- A folder the tree lists as a file, such as an `.app` package (1.8.0).

- Count a name's bytes including its extension and any number added for a collision. Test a long
  title with emoji. A decoder must check dimensions before allocating pixels and use an alternative
  image only when it decodes.
- A failed read or parse must leave the original file intact when a person changes one setting.

### What only a debug build checks

A release build doesn't fail on these. Every test runs in a debug build (App CI); code no test
reaches is checked by none.

- Arithmetic that can overflow on a number from a file or a reference: a row, a column, a whole
  column's `usize::MAX`. Release wraps it and reads another cell (after 1.13.0: a chart read a whole
  column as no points). Check or saturate it.
- An Objective-C message whose argument or result has a Rust type that encodes otherwise than the
  method's: a Core Foundation, Core Graphics or Core Video pointer sent as an object
  (`.cast::<AnyObject>()`) or as `*const c_void` (a `CGColorRef` is `^{CGColor=}`), bytes as
  `*const u8` where the method takes `const void *`, `()` for a method that returns an object.
  `objc2` checks a message's types in a debug build only. Give a pointer a type with the method's
  own encoding, as `SampleRef` and kit's `CGColor` do (after 1.13.0: a receipt's film; every hosted
  view, the menu bar icon and the About panel).

### Windows and Linux

The Mac a review runs on never runs this code.

- A path written or compared as text with `/`. Windows writes `\` and roots at `C:/`: compare paths
  part by part (1.6.1, 1.10.0).
- A path as Windows resolves it (`\\?\C:\…`, what `fs::canonicalize` gives and every path of the
  drive is) handed to a program, an agent, the person or one of the system's own calls: take the
  ordinary one (`northroom_bridge::plain`). `cmd` works in no such folder and the Recycle Bin takes
  no such file, and tests in `%TEMP%` have ordinary paths, so resolve theirs (1.22.0: no file could
  be deleted, shared or shown in File Explorer, and a terminal's `cmd` ran in `C:\Windows`).
- A path another device names, used as it came. It is told with `/` (`service::told_path`) and read
  back by `run::path_from_root`; without that no file of a drive on Windows is found by it (after
  1.28.0: moving one widget on the laptop took all of them off the PC's Home). A link's tests in
  `reach/tests.rs` run on a Mac and Linux only: test what a message does in `service/tests.rs`.
- A Windows path written into Markdown, a URL or JSON, where `\` before punctuation is an escape
  (1.13.0: `…\Temp\.tmp…`).
- A file name with a quote, a colon or a trailing dot, which Windows can't have. Make one in a test
  only where it can exist (1.6.1).
- Windows hides by a mark and the other systems by a dot: the tree and search leave out both, by one
  rule (`workspace::is_listed`; 1.10.0: AppData, 1.22.0: Documents' `desktop.ini`).
- Something a Mac's system does for every app, taken for granted elsewhere: that a file goes to the
  window that is open, and that the icon brings it forward. Windows and Linux start the program
  again (1.25.0: a second window on the same drive for each file; `scripts/second-start-check.py`).
- An event given to another program's window on Windows. A window of another process inside ours
  shares its input with ours, so a press posted to it takes the pointer and the keys from the app
  (1.22.0: a widget was picked up and never moved).
- Windows' read-only mark on a folder says that it has an icon of its own, not that nothing can be
  written there: Documents, Desktop and Downloads have it on every PC (1.22.0: none of them could be
  the drive).
- A device opened or a program started on the window's thread. A wireless headset takes a second or
  two to open, and Windows looks through a program it has not run before for half a second; a tap
  made meanwhile counts as a press that was held (2026-12-30: the microphone's first press did
  nothing). Each is done on a thread of its own (`kit::sound::Running`, `dictation::scribe::run`).
- Work made for one picture, used for each frame of a film. Time it on a film, at the size it is
  drawn (2026-12-30: `media::Pictures`, 200 ms a frame where a film has 33).
- Something that starts when it is drawn, asks for a redraw and then ends by itself: the redraw
  starts it again, without end (2026-12-30: a film of one frame took a processor core and more, in
  `kit::lists::clips`). It stays until it is no longer drawn.
- A call to Windows' shell on the window's thread (Explorer, the Recycle Bin). While it works it
  gives the window its messages, and GPUI, in the middle of the press that asked, ends the app. Ask
  on a thread of its own (`platform::windows::with_the_shell`), or once the event is over, as a drag
  out does. It shows only when the call succeeds (1.22.0: it always failed, by its path, and hid
  this).
- A function of GPUI's that does nothing on a system and says so nowhere but in its default in
  `platform.rs`: read the body for each system (1.22.0: no window could be moved on Windows).
- A view that reads Control or `platform` as the keyboard has them. In the app `platform` is ⌘, and
  Control off a Mac (`kit::keys`); only a terminal's program and a live page have the keys `as_is`
  (1.22.0: Ctrl+C, Ctrl+V and Ctrl+K did nothing on Windows and Linux).
- What only a real person's computer shows, since a check runs in folders of its own on a machine
  that has Git, Node and PowerShell 7. Walk through it with `windows-by-hand.yml` (1.22.0: no window
  buttons, and a first run that stopped at its folder).
- `cfg(target_os = …)` code the Mac never compiles, and features CI never builds
  (`northroom-scribe --features program`: run its Clippy and tests locally).
- A feature offered on one system may add the only search result. Check for an empty list on the
  others before assuming that a first row exists.
- What the app starts as it quits. Windows has it quit when it shuts down too, and ends what was
  started (after 1.27.0: the setup of an update put off until then). Ask the system why first.
- A program that can be started while its own files are replaced (after 1.27.0: the app, opened
  again while its update went in). On a Mac and Linux one rename puts the new one in place; Windows
  copies file by file.
- A test that fails early on one platform hides its later asserts there. Before tagging, read every
  new test for file names, path separators and clocks (1.6.1).

### Time

- A test that waits a fixed time. A slow runner keeps it waiting: count against the time the test
  really waited, and inject the clock (1.6.1).
- A test that closes a locked file and expects the lock to be free at once. A program another test
  is just starting holds the file too until it runs: unlock it, or wait for it (after 1.28.0: a test
  of the bridge failed on a Mac now and then).
- A download or read with no limit of its own. Give up once nothing has come for a minute (1.6.1).
- A machine's name, a user's name or a path in a test's expected output (1.8.0: a runner's hostname
  held "6c").

### What the person sees and does

- Text that reads on a plain page but disappears over a picture or a coloured button. Check the
  final background in both modes, including the terminal's named colours and a cursor blinking on an
  otherwise empty line.
- Something new in a tab that was looked at on a plain skin only. A skin's picture is drawn by
  whichever view opens it (`kit::backdrop::open`), over all drawn before it: look at the tab on a
  skin with a picture too (2026-12-21: the picture was drawn with the empty tab's hint, over the box
  where a session begins; `scripts/begin-check.py`).
- A menu opened from a control near the window's foot: it is moved up to fit, under the pointer. Try
  it with a press held and let go, not only a click's two events in one turn (2026-12-22: the start
  box's menu closed as it opened).
- Work done again each time something is drawn though it comes out the same: a colour converted, a
  block's text made ready. Follow it through everything one frame draws more than once, and time a
  scroll with a long, coloured block across it (1.16.0: a conversation fades over its box in 24
  steps, each of which converted every colour of a tool's output again, so scrolling it stuttered).
  A text is shaped through what keeps it (`kept_set`, `kept_line`, `typeset::measure`), not `set`.
- Work on a whole file for each piece of it: a clone in a loop, a list looked through from its start
  for each line, a file read again for each question. Time it on a file of a megabyte (1.17.0: a
  long JSON file froze as it opened, its whole text copied for each of its lines; and the pointer
  over a paragraph set it again for each of its links).
- A picture read at the size it is drawn at: each new size is another picture, and there is none
  until it is read, so it blinks at every step of a resize. Drag the sidebar and the window's edge
  with it in sight. One that fills a frame the window sets shows the size it has meanwhile
  (`thumbs::read_to_fill`; 2026-12-31: diagrams were gone for most of a drag of the sidebar).
- Something that moves asking for the next frame: the whole window is drawn again at the display's
  rate for as long as it moves. It asks through `kit::motion::again_in`, at the rate it needs
  (1.17.0: an agent at work took close to half a processor core).
- News that can come faster than it is dealt with, such as files a build writes. What answers it
  must rest between answers and still take in the last (1.17.0: the sidebar listed its folders over
  and over until the build was done; `FolderWatch`).
- Something shown that lies behind another: what a notice opens must also put away what is over it
  (1.17.0: on the phone, a tapped notice opened the inbox behind Files).
- What the person did, counted for a page that came after it. A page's own count starts anew with
  it; one the app keeps must too (1.17.0: a page that threw as it loaded, soon after any key).
- An exception made for assistive technology that takes away a safeguard. Ask for what such a person
  does do: WebKit marks their press as trusted (1.17.0: with VoiceOver on, a page on the phone could
  open websites unasked).
- A view that fills its own ground, or draws to the edge of its room, over a skin's scene: it hides
  the glass or scrolls past the pane's end. `kit::scene::live()` says there is glass under it
  (2026-12-22: tables, web pages, and the field typed in on a page).
- Something an agent or another program does that moves the selection or focus, so a later ⌘⌫ or
  Return acts on what the person didn't choose (1.10.0: an agent's `open -g` moved the tree's
  selection).
- A control placed in window points inside a view that is itself placed: it is drawn where it should
  be, and takes its presses as far off as that view is from the window's corner. Put such children
  in `kit::controls::at_window_frames`, and press them in the real window (2026-12-23: a press on a
  web tab's address field did nothing; `scripts/web-tab-check.py`).
- A drag that crosses a native view must release at the view that took the press. Scrolling a second
  view leaves the keyboard with the first. A hidden view must neither take keys nor show through
  another view, including a full-screen movie.
- A double press, whose second press meets the control the first one left (1.6.1: send became stop),
  or one that comes: what a page can have shown under the pointer takes no press at first (1.17.0: a
  page's error, and Fix, which starts an agent). The phone has its own copy of each such control: a
  fix on one is looked for on the other (1.17.0: Send became Stop there).
- A place to press made larger. What lies over it and beside it had those presses: a drag over the
  words of a text box, the edge of a neighbour (1.17.0: selecting words turned Home's pages).
- A wheel's handler that asks whether its hitbox is hovered. GPUI calls nothing hovered while the
  last input was a key, so a scroll begun right after typing is dropped until the pointer moves: ask
  `should_handle_scroll`, as `screens::on_bubble_over` does for a scroll (2026-12-21: typing `/` and
  scrolling its list, or the conversation, did nothing).
- A request answered after its owner ended goes to nobody, or to another with the same number
  (1.6.1).
- A failure that hides what was showing. A link that fails keeps the page (1.8.0).
- A script that posts as it begins, injected before what it posts through: the message is lost
  without a word (1.17.0). Check a notice that comes also goes, and comes again.
- A stamp of a file taken after it was read hides a write made meanwhile. Keep the one taken before,
  unless the app itself wrote (1.17.0: a widget kept a job's first answer).
- A press, a file or an address that is handed on and dropped: by a handler that takes only the
  kinds it knows, or an answer nobody waits for. Whoever hands it on hears what came of it, or it is
  said (1.16.0: web links went nowhere while Northroom was the default browser).
- A folder taken as proof of what it holds. Ask for a file in it: a cache or a copy that stopped
  keeps folders and not their files (after 1.27.0: App CI's cache emptied the Vulkan SDK, and the
  scribe no longer linked).
- A press lands where the thing shows, after scrolling and clipping (1.8.0).
- A layer over the window (`popover::layer`) that fills its parent, which has no size: it is drawn
  whole and takes no press. Give it the window's size (after 1.19.0: a picture opened large let
  every press through to the conversation).
- A layer opened from a view and left up when another view takes its place: the new one has the keys
  and can't be seen (after 1.19.0: Escape at a large picture stopped the agent of the session a
  notice had opened under it).
- A menu whose entries go to the view that has the keys, opened by a press that gave the view under
  it none (after 1.19.0: Copy on a page's selected words copied the tree's file).
- A command run to learn something, with what it does held back meanwhile. What it does later, such
  as an effect the window carries out, is not held back (after 1.19.0: Look Up copied the tree's
  file).
- A filtered or paged list must use the item shown for both selecting and sharing. Check the last
  partial page, keep the arrows in place and switch appearance while browsing another collection.
- A select that clips its longest label after accounting for its swatch and caret.
- A name shown in two places and changed in one. The other still holds the old one, and writes it
  back when it is next left, though nobody typed in it (2027-01-01: a page renamed in the tree was
  called "Untitled" again after a press on its heading).
- A field that takes another's place. Try each key the old one took: Return, Escape, Tab, undo, a
  paste of several lines, and where the keys go once it closes (2027-01-01: Escape in a new page's
  heading named the page by what was half typed, where in the tree it had dropped it).
- A choice made in one place, undone when the settings file is next read (1.13.0).
- A choice the app makes for a person, or lets them try, counted as theirs. What is newest wins
  between their computers, so a new one's defaults would replace the look made on the other (1.18.0:
  the first run). A person whose folder or settings can't be read is not a new one.
- A step whose only way on is a press of the pointer. Go through it with the keys alone, with every
  request failed (1.18.0: signing in, in the first run).
- A rule for one agent by its name or id, where what it lists or says would do. The rest are left
  without, and the rule is out of date with that agent's next release (after 1.27.0: only Codex
  could be signed in to from a phone).

### Disk and processes

- What a program is told again after a break (a session's kept output, on joining it) is not a new
  request: doing it again undoes what the person did since (1.16.0: a removed widget came back).
- A message to a device is limited by its bytes and not by how many rows it has: one too large
  closes the connection (1.16.0: a wide table).
- A database's size is not its file's: what its writer has yet to move is beside it, in `-wal`
  (1.16.0).
- A pipe or a device in a file's place, read to its end, holds the window for ever (1.16.0: a
  document that is a folder).
- A child's last message can come from either standard output or standard error. When their order
  matters, use one pipe. Separate readers can report an earlier progress line after the error that
  ended sign-in, and an end before its reason (1.17.0: a link through `ssh` that closed without
  saying why).
- Keep pending edits through closing a view, a disconnect and a failed write. Confirm each batch
  only after saving it. Test two writers changing the same paragraph and a retry after a restart.

- A change made before the file it goes into was read writes over what the file says. Hold it, and
  make it again on what was read (1.17.0: `Phone tabs.json`).
- A limit on how many run at once, where the one that is ended is in sight. End the furthest, and
  none for one no nearer (1.17.0: widgets on the phone).
- A thing marked as done when it was begun or seen, so a failure is never tried again (1.17.0: an
  alarm that did not ring silenced the next, a theme's painting stayed missing).
- Two sessions writing one file or folder at once. Write in a folder of its own and rename it into
  place (1.6.1).
- A call that not every disk takes, as another computer's over the network, and whose refusal fails
  the save. Fall back to what they all take (1.19.0: `File::sync_data` on a Mac is the full flush).
- One thread that answers for everything, given one answer that waits for another computer. That
  part gets a thread of its own (1.26.0: with the other computer off, no widget of this one was
  drawn for 15 s a question).
- A thing refused by one line and acted on by the next (1.26.0: a forgotten computer was not let in,
  and dialled all the same).
- Two computers' clocks compared as if they were one (1.26.0: Forget did nothing to a device paired
  by a clock that ran ahead).
- What happened told to another device, and not how things are now: it misses all that happens with
  no link (up to 1.27.0: a page an agent opened while the laptop slept had no tab there). Tell the
  state once linked, and again when it changes.
- Something gone from a list taken for something the person took out of it (ADR-0039: a tab whose
  file is being written anew, and the sessions of a computer that is quitting, which lists none).
- One way for what the person does and for what is heard of: a session they end here, and one that
  is gone from the other computer, want different things of its tabs (before 1.28.0: one ended from
  here came back). Follow each caller to the function that is changed.
- A file's own time taken for when it came. What is moved or unpacked into its place brings an older
  time along (after 1.27.0: a widget's version was filed before the one it replaced, and lost).
- Nothing found taken for nothing to keep. "It had none when we looked" is a fact of its own, or
  what comes later passes for what was always there (after 1.27.0: settings new to a folder that
  Claude Code trusts ran unasked).
- What waits for something to end, and is looked at again after one of its two ends only (after
  1.27.0: words typed while signing in were sent once signed in, but not after signing out first).
- What another device acts on, kept only as the app quits: after a crash it is told what was true
  long before (ADR-0039: it would close every tab opened since).
- An answer acted on that does not say how old it is (1.26.0: a computer paired again was told that
  it was taken out, by one that had not heard yet, and forgot it).
- What a program said is heard again when the app returns to it, by a shell the program has left
  too. Act on it only where the program still runs (1.19.0: a relaunch could end the session an
  agent was working in, for a shell another had left).
- What is kept for after a restart, deleted as it is read and written again only at an orderly end.
  Windows ends a program with no window without telling it (after 1.19.0: every open conversation).
- What is found through another thing, looked for again after that thing has gone: a program Windows
  has just started, through its parent, which is ended first. Hold on to all that were found
  (1.21.0: ending a program could leave one it had just started).
- A date or size kept of a file before the last thing that changes it: copying a resource fork moves
  the date (1.19.0: the phone's second save was thrown away).
- A way to reach another device that begins without a `northroom_link::rules::Permit`, or keeps one
  for later: a company's rule has to hold for it too (ADR-0037).
- A program started in a folder from someone else finds that folder's own first: by an empty part of
  the `PATH`, by npm's `node_modules/.bin`, by Windows' search (1.19.0: a cloned folder's `node`).
- A limit against files made to do harm that ordinary files reach, or that leaves things out in
  place of refusing (1.19.0: the last rows of a wide `.xls`). Try the limit on the widest real file
  first.
- A nearly full disk. Delete what is being replaced before fetching its successor, when nothing
  reads it any more (1.13.0).
- One failed run that leaves a shared engine broken for every run after it (1.13.0: ggml's Metal
  backend).
