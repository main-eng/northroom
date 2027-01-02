# ADR-0005: People bring their own agent

- No built-in assistant, skills or models. An agent in a conversation is given a few tools of the
  app's (ADR-0030, 2026-12-22); one in a plain terminal is given nothing.
- Never pass on the app's environment (on Windows the emulator library adds the app's variables the
  fresh environment does not name, as other terminals do), read agent credentials, edit agent
  settings, or write into PATH or folders.
- A session is what a person works in, not a file they manage (2026-11-29). ⌘N, the sessions list's
  New session row and a folder's New session start one in the folder on screen or the folder
  clicked, with what the person started last: the agent they last started in any session (its name
  and the flags that carry over, never its prompt), or the row they last chose. The shell runs it
  before its first prompt, after reading the person's profile, so the agent shows and not a prompt
  with a command typed at it; the shell is theirs again when the agent ends. A shell not known to
  run a command and stay (anything but zsh, bash, fish and PowerShell) has it typed and entered at
  its prompt. Nothing about it is kept with the session.
- Nothing is reached by a right click alone (2026-12-21). A context menu is out of sight until it is
  asked for, and nothing in the window says a row takes one, so what a row's menu offers has a way
  in that can be seen. The menu bar has a File menu with what a right click in the tree offers
  (`menus::file_bar`): New page, New folder, New session and Import…, then Open in New Tab, Rename,
  Change Icon, Compress, Duplicate, Share…, the file manager's item and Move to Trash, which act on
  the tree's selected files and are off while the tree is out of sight or nothing of theirs is
  selected, as the Finder's are. A new page or folder is made, and files are imported, in the folder
  a new session starts in: no row was clicked to name one. The menu shows no key but ⌘N, since a key
  listed in the menu bar acts from any view that passes it on, and ⌘⌫ there would trash the tree's
  selection while the person works elsewhere. Open, Copy, Paste and a widget's and a session's
  commands are left out, which a press on the row, the Edit and View menus and the sessions list
  have. The New session row has an arrow at its end, where a session's row has its X, drawn always;
  a press on it lists what a session can start with, beside the arrow. **Why:** the owner,
  2026-12-21: "How would someone know for the first time that they can right click stuff. Like new
  session". They would not. Once anything had been started, the other agents, the plain terminal and
  Add Agent… were behind a right click on that row alone, and New page, New folder, Import…, Rename,
  Change Icon, Compress, Duplicate and Share… behind one in the tree. Apple's Human Interface
  Guidelines say of context menus: "Always make context menu items available in the main interface,
  too", and that on a Mac the menu bar lists every command, those of context menus included. The
  message box's plus follows the same rule (2026-12-10). **Rejected:** a first-run tip or tour,
  since the first run asks nothing and a tip is dismissed unread; an arrow shown only under the
  pointer, as a session's X is, since the X ends what is in sight and the arrow is the one sign that
  the list exists.
- A right click on text opens one menu everywhere (2026-12-26, `menus::text`): Cut, Copy, Paste and
  Select All; on a link Open Link and Copy Link first; on a picture Copy Image; and with words
  selected Look Up, Translate and Share… last, as far as the system has them. It opens in every
  field (the message box, the start box, Settings, dialogs, ⌘K, find, a cell, a rename), in what was
  said in a conversation, in a terminal, and in a page, code, a long file, a PDF, a document, slides
  and a table's cells. What a text can never take is left out, so words that are only read offer no
  Cut or Paste, and what it can't take now is greyed. The entries are the Edit menu's, which stays
  the way in that can be seen, and the terminal's grid now answers that menu too. Look Up, Translate
  and Share… are in the Edit menu as well, always there, and say "Nothing is selected" when nothing
  is; Open Link's other way in is a press on the link, and Copy Link's is to open it, whose address
  then shows; a picture opened large, or as a file, is copied by Edit ▸ Copy and ⌘C.
  - **What it acts on.** What is selected stays when the click is in it. Else the word under the
    pointer is selected, as a Mac's own text does. Beside the words, a text that is typed in takes
    the caret there, and one that is only read keeps what it has, so a click that just misses loses
    nothing. Off a Mac, a text that is typed in takes the caret and not the word: there Paste is
    expected to add, and over a word taken unasked it would replace it.
  - **The keys stay in the text.** Every other menu takes them. This one hears them first and leaves
    the focus where it is (`Menus::open_over_text`), since losing it ends a rename, keeps a cell and
    hides what is selected.
  - **A program that tracks the mouse keeps its right click** in a terminal, as its other clicks;
    with ⇧ held the menu opens. In a page's table the cell's menu goes on with the table's rows and
    columns, and typing in the cell ends only when one of those is chosen.
  - **Why:** the owner, 2026-12-26: "if I want to highlight and right click to copy. Or paste in the
    chat input". It is what every other app does there, and nothing happened.
  - **The words sent on are a copy the clipboard never sees.** Look Up, Translate and Share… ask the
    view with the keyboard for its Copy and catch what it writes (`platform::catch_copy`), so every
    view that copies has them, with the words it would copy (a page's chosen blocks as Markdown),
    and none has code of its own for it. Files chosen in the tree are no words. A live page on a
    Mac, which copies by itself, is asked through the system's services call instead.
  - **Translate is a small library in Swift** (`gpui/shell/translate`), since Apple offers its
    translation popover to SwiftUI alone. It is loaded when first used. Only a build a team signed
    carries it, as library validation refuses it beside an ad-hoc signature; a build without it
    doesn't offer Translate, nor does macOS before 14.4. **Rejected:** turning library validation
    off for it, and sending the words to a translation site.
  - **A copied picture is a PNG**, whatever the file is, as every program that takes a picture takes
    one: a PNG's own bytes, anything else decoded upright and encoded again.
  - **On a live page** a Mac shows WebKit's own menu. Off a Mac the page is drawn as pictures of a
    web view offscreen, whose own menu would open out of place, so a script of ours says what is
    under a right click (`page-menu.js`) and the app's menu opens there. A page that has a menu of
    its own keeps it, a password's words are never told, and a page can't open the app's menu
    without a person's own click.
  - **Look Up, Translate, Share… and Open Link** were left out at first as clutter, and added the
    same day on the owner's word ("lets implement that all"). The first three come last, after a
    line, so the four that are used stay together.
  - **Left out:** Search the Web, spelling and formatting, which nobody asked for; shortcuts and
    icons beside the entries. The phone has the system's own text menu.
- A tab's menu sends the file it shows (2026-12-28, `menus::tab_menu`): Copy and Share…, the same
  entries that the file's row in the tree has, on whichever tab is clicked, in front or not. A
  session and a web page are no file, and their tabs offer neither. Linux has no share sheet, so
  Show in Folder stands in Share…'s place there, to send the file from its folder. The menu is words
  alone, as a text's is: Close tab and Reopen closed tab have no icon, and beside icons the words
  did not line up. **Why:** the owner, 2026-12-28: "I don't need to go find the file in the file
  section to find it to send it to someone". The way in that can be seen stays the File menu's
  Share… and the tree. **Left out:** Rename, Duplicate, Compress and Move to Trash, which change the
  file and are not about sending what is open, and Show in Finder where there is a share sheet.
- The arrow at the end of the New session row lists what a session can start with, and so do a right
  click on the row and a plain press before any agent was started: the known agents installed on
  this computer (found on the search path the person's shell reports), each by its plain command,
  the person's own commands from the settings file's `agents` key (ADR-0014), and a plain terminal.
  An agent is the command that starts it (2026-11-30): each row shows its command as typed, and two
  rows are the same only when their commands are, so one agent can be listed with different flags,
  and an agent Northroom has never heard of, or one run on a local model, is used the day the person
  writes its command down. Choosing one starts it and makes it what the next plain press starts. The
  menu edits that key too: the X on a highlighted row takes its command off, and a known agent's
  plain command goes into `agents_hidden`, since it would list again by being installed; Add Agent…
  asks for a command and adds it as a row, showing a hidden one again. A command the person typed
  there runs without the question below.
- A command from the settings file, other than a known agent's plain name (`claude`, `codex`), runs
  only once the person has said so: the first start of one asks, naming its program and showing the
  command whole, and it is then kept as approved in the app's own folder, to the letter. The
  person's agent edits that file, so without the question an agent, or a page it read, could change
  what every later session runs.
- A session is not a file and nothing is written into the person's folders for one (2026-11-29). The
  open sessions are a list in the drive's app data (`sessions.json`): each has an id of its own and
  the folder its shell runs in. They come back at the next launch, each agent opening its
  conversation again. Only the person ends a session, by its X or End Session (2026-11-29): closing
  its tab, quitting, or its agent or shell exiting leaves it on the list, and only an ended session
  is off it. The `.nterm` files earlier versions wrote are read no longer and list as files like any
  other, for the person to delete.
- The sidebar has one sessions list under the tree (ADR-0018): every open session (ADR-0002), the
  ones that need the person first, each row the mark and activity a tab shows and what the session
  is called. A session is called the same in its row, its tab and a notice: the task it reports,
  else the name the person gave its terminal file, else its agent's name, else for a plain shell the
  program the person started in it, else the folder it works in. The row under the pointer shows its
  terminal's last lines beside the list. A press shows the session in the tab that already shows it,
  else beside the sidebar in the tab in use, in place of what that showed, which Back returns to (a
  file's row in the tree does the same, so nothing is open in two tabs because it was pressed
  twice); and the X on the row under the pointer ends it, asking first while it is working or
  waiting. A right click offers Open in New Tab and End Session. Command-click and Shift-click
  select several rows, as in the tree, and a right click on them offers End N Sessions, which asks
  once while any of them is working or waiting. With no session open there is no list.
- A plain shell is called by the program the person started in it, else by the folder its shell
  works in, as a terminal's tab names its shell (2026-12-19, `sessions::name_of`, `agent::Program`):
  forty shells all called "Terminal" could not be told apart
  (`Northroom/Plans/2026-12-17-many-items.html`). The program is read from the terminal's foreground
  each second, its arguments only until it has had two seconds to exec, so a script `node` or
  `python3` runs is called by the script; the folder is the shell's own, so a `cd` renames it.
  Windows shows no foreground program, so a shell there is called by the folder it started in.
  Rejected: numbering them ("Terminal 2"), which says nothing of what each is for; and the whole
  command line, which is long and holds whatever was typed after the program's name.
- The sessions list holds everything about sessions, with nothing to open first (2026-12-03). Its
  first row, New session, starts one; then come the open sessions. Another computer's are in its own
  list, shown with its drive from the sidebar's foot (ADR-0032). The title bar has no session
  buttons: the sessions button, its menu and its "2 need you" pill are gone, and the new-session
  button is the list's first row. The list's order, each row's mark, the Dock's count and the
  notices already say which sessions wait, and a menu was one press between the person and their
  sessions. With the sidebar hidden, ⌘N still starts one. The command palette finds a running
  session by its task or folder.
- **Control is ⌘ on Windows and Linux** (2026-12-27, `kit::keys`). The app is written in a Mac's
  keys, and GPUI reads `cmd` there as the Windows key: from the first Windows build Ctrl+C, Ctrl+V
  and Ctrl+A did nothing in the message box, nor Ctrl+K, Ctrl+T and Ctrl+W in the window, and Ctrl
  with a click opened a menu, a Mac's habit, where it adds to what is selected. The two now change
  places in the one place all input comes in (`zoom::window`), so a view, a binding and a menu are
  written once, as for a Mac. What has to hear the keyboard as it is puts them back (`as_is`): a
  terminal's program, for which Ctrl+C stays a stop and Ctrl+Shift+C, V, A and F are the app's, as
  in the terminals there; and a live page, which has its own system's keys. What AltGr types is
  text, though Windows says Control and Alt are held. In text, words and a line's ends have the keys
  they have there (`ELSEWHERE`: Ctrl+←, Home), and Ctrl+Y makes a change again. Shortcuts are
  written as each system writes them, `⌘⇧T` or `Ctrl+Shift+T` (`menus::Shortcut::text`).
  **Rejected:** `secondary` in each binding and view, which GPUI has for this: some thirty places
  had to be right, and the next one written on a Mac would be wrong again unseen.
- **The window's buttons are at its top left on every system, and the app draws them where the
  system draws none** (2026-12-27, `window::own_frame`, `screens::window_frame`). GPUI's title bar
  is the app's own everywhere, but it has a system's buttons in it on a Mac only. On Windows, and on
  a Linux desktop that leaves the frame to the app (GNOME on Wayland), there was an empty place
  where they belong: the window could not be closed, minimised or zoomed with the pointer, nor moved
  on Windows, where `Window::start_window_move` does nothing, nor sized on GNOME. The owner, on a
  new Windows PC: "there is no icons in the top left to close open minimize ... I cant drag things
  around Like I can on mac". They are a Mac's: its three round buttons, colours and places, with the
  marks on them while the pointer is among them, and they act as they are let go. They are over
  every screen, the first run's and an open menu's too, as a Mac's are. Close quits, asking first,
  as closing the window does. Zoom fills the screen and gives the size back, and is named to Windows
  as its zoom button, for Windows 11 to show its layouts over it (not seen: GitHub's Windows shows
  none). The kit's window (`kit::zoom::window`) puts right what GPUI leaves out, so a press on any
  screen's empty strip moves the window and two zoom it. On Linux the app asks to have the frame
  (`WindowDecorations::Client`), so there is one title bar and not two; an X11 desktop that can't
  leave it to the app draws its own over ours, and then ours has no buttons. **Rejected:** Windows'
  own three at the top right, which its programs have (the owner's rule is one look, and the tabs
  and the update button are there); GPUI's areas for a title bar (`WindowControlArea::Drag`) for
  moving, which take the press before the core says whether a tab is under it. No check inside the
  app can see a press the system keeps, so check this by hand on GitHub's Windows
  (`scripts/windows/by-hand.ps1`). What it says of GNOME was read in GPUI's code and not seen on
  one.
- **On Windows a path is told as people write it, and known as the system resolves it** (2026-12-27,
  `northroom_bridge::plain`). The drive is stored by its canonical path, so a link and its folder
  are one choice, and on Windows that is `\\?\C:\Work`. The app reads by it, which also opens paths
  over 260 letters, but little else takes one. In 1.22.0 a terminal began in it, where `cmd` says
  "UNC paths are not supported" and works in `C:\Windows` instead, as each script `npm` runs would;
  Move to Trash, Share and Show in File Explorer were refused; and a file given to an agent had an
  address that names no file. So the prefix comes off where a path leaves the app: the folder a
  session starts in, files named to an agent or typed into a terminal (in quotes when they need
  them, as Windows Terminal types them), and Windows' own calls. A path that comes back in is
  resolved before it is compared, as it was, and a drive written by hand in the settings is taken
  either way. **Rejected:** storing the drive without the prefix. The folder of what the app keeps
  for a drive is named from that path, so everyone's tabs, widgets and sessions on Windows would
  have looked lost. A conversation begun in 1.22.0 goes on in the folder as it was told then, since
  agents file theirs by it.
- A notice of a session that needs the person says what it asks, and the row under the pointer shows
  beside the list what its agent said as its last turn ended, or the terminal's last lines while the
  agent works and for any other program. Northroom never answers an agent for the person.
- A notice says what happened (2026-12-19): what the session asks when it needs the person; for one
  that finished, its folder and the end of what its agent said as its turn ended, in words without
  the Markdown that set them ("Sales: …All 42 tests pass. Push it?"); else what it waits for and its
  folder, as before. The end, not the start, since that is where an agent says what it came to and
  asks what next, and what a glance missed (Warp's notices quote the end of a command's output for
  that reason); at most 160 letters, about what Notification Center shows of a notice opened. A
  notice is taken back from Notification Center once its session is seen: the person looked at it in
  the window they are at, or it no longer waits as it was told of (answered from the phone, at work
  again, ended). Why: notices said only the state and the folder, and old ones piled up for sessions
  already answered (the owner's approval of `Plans/2026-12-18-what-to-borrow.html`, card c4). Known
  limits: notices told before the app last started are not taken back, and a system that cannot take
  a notice back (GPUI's call is best-effort) leaves it to age out; checked by unit tests only, since
  a check's run sends no notices.
- A turn that ends on an error of the agent's service (a rate limit, a sign-in, an overload) needs
  the person, with the error in the agent's words as what it asks (2026-12-19): "You've hit your
  limit · resets 5pm". Claude Code's terminal program says so by `StopFailure`, which it runs in
  place of `Stop`, and the plugin hooks it; an agent the bridge runs says so by failing its turn
  (Claude's adapter fails one its plan's limit stopped with the limit's message), and a turn failed
  because it was stopped is finished as before. Why: a rate-limited turn ran no hook and passed for
  one at rest, so a session the person thought at work had stopped until they happened to look (the
  owner's approval of `Plans/2026-12-18-what-to-borrow.html`, card c9). Each failure needs the
  person, not only a limit: none is got past by the agent alone.
- A program in a terminal that waits for a password needs the person (2026-12-19): one the person
  started that reads a whole line with the terminal's echo off, as `sudo`, `ssh` and `git` do to ask
  for one, puts its session under Needs you, counts on the Dock and sends a notice that says "Asks
  for a password" (`activity::Session::asks_password`). Once it has its line the session is doing
  what it did before, unless its program reported something else meanwhile. It is read from the
  terminal's settings at the look at its foreground the session already takes every second, and must
  be seen at two looks in a row, so a program that turns its echo off for a moment is not taken for
  one that waits. A program that takes each key itself (an editor, an agent's own screen, a shell at
  its prompt) turns line reading off too and is not taken for one, as Warp tells them apart; Escape
  there is a letter of the password, not a no. Why: such a session sat as working or idle until
  someone happened to look. Known limits: macOS and Linux only, as the keepers are; a prompt on the
  far side of `ssh` is that computer's terminal, not this one's.
- A conversation is open in one session (2026-12-06). When an agent opens a conversation another
  open session is already in (`/resume` in a new session, or two sessions resuming one at launch),
  that session is shown and the one that opened it again ends (`sessions::ffi::merge_reopened`). The
  owner asked for it: the same conversation was listed three times, each a separate program writing
  to one history. The agent's hook says a conversation was opened only as the agent starts, resumes
  or clears (`opened=`), so a session at work is never ended for reporting the conversation it was
  already in; and a session that ran on while the app was away is known to be in the conversation it
  was in at the quit. Only an agent whose hook reports its conversation is covered (Claude Code).
  Rejected: asking first, since the session ended has only just opened the conversation and holds
  nothing of its own.
- The sessions list has no Recent group (2026-12-06). From 1.5.0 it listed the last conversations
  that had ended, to resume one from its row. The owner asked for it gone: a session now stays until
  the person ends it and outlives the app (ADR-0017), so the group only held conversations ended on
  purpose, and an agent's own resume (`claude --resume`) in a new session opens one of those. It
  also filled with rows that were not the person's: each agent started by another agent was kept as
  a conversation under the session's task. A drive's `recent-conversations.json` is deleted when the
  drive opens.
- Home has a message box at its foot, where a session begins with what is said in it (2026-12-21,
  `sessions::begin`, the start box). It is the conversation's own box where a conversation in that
  tab has it, so the box is where it was once the session shows; lines are added over its foot, as a
  conversation's are (amended later on 2026-12-21; as first built its first line was a little over
  the tab's middle, the palette's hint under it, and lines were added under its top). It has that
  box's buttons in their places, a plus, the microphone and the button that sends, and where a
  conversation says what its agent is set to, what a session would start with (amended 2026-12-23;
  it was the agent's name on a line under the box, as amended 2026-12-22; that agent's mark was in
  the plus's place, and the box had no microphone and took no files). The owner: "I think we could
  improve this chat input to be maybe exactly like the others when there is an active session". The
  plus lists what the box takes, as a conversation's does (amended 2026-12-23, the entry below; it
  opened the file picker); files picked from that list, dropped on the box or pasted in it go with
  the first thing said. The agent is the one picked there, else the one a plain press on New session
  starts, else the first installed. The menu a press there opens lists the others, each by its
  command as the new-session menu lists it. The mark's menu hung under it, where the window ends: it
  was moved up over the pointer, and letting the button go picked a row, so it closed as it opened.
  The release of the press that opened a menu now picks nothing in any menu
  (`kit::menu::opens_with`). Return, or the button at its right, starts a session in the folder a
  new session starts in, exactly as that agent's row of the new-session menu does (the next plain
  press starts it again), and what was typed is the first thing said in it, as its conversation
  first shows; where it can't be said then, it waits in that conversation's box. It offers only what
  starts a conversation: a known agent the bridge runs (ADR-0021), by its plain command or by one
  from the settings file the person has already let run. With none of those the tab has no box. The
  box takes the keys by itself once, as it first shows after the first run, with a first message in
  it (ADR-0034), so the caret is where a person who has never started a session looks; after that a
  press gives it the keys, and the tree keeps them otherwise, since a folder selected with the arrow
  keys shows an empty tab too. Nothing is kept for it. **Why:** the owner, 2026-12-21: a person who
  had just joined did not know where a session starts. The one way in sight was a row at the foot of
  the sidebar, under the whole tree, and the tab's middle said only "Search ⌘K". They proposed the
  sessions list taking half the sidebar while it is empty, a first-run flow, or a blank session box
  as Codex and Claude Code have. **Copied:** the new-conversation screen the owner named, of Codex
  and Claude Code: one box in an otherwise empty view, typed into before anything is started, with
  what it starts picked in the box. Its place is Antigravity's and Conductor's, whose box is at the
  foot of a new conversation, and the hint in it is Conductor's, which says "⌘L to focus" at the end
  of its empty box. **Why its foot:** the owner, 2026-12-21, of an empty tab on a skin with a
  picture: "I really hate what an empty workspace/session looks like". Of 13 agent programs looked
  at that day, 5 have the box in the middle of a view and 3 at its foot, and none draws a picture
  behind it: the middle is where a blank view is looked at. A tab here may show a skin's picture
  whole, the one place it does, and a box across the middle is across what the picture is of.
  Apple's lock screen and desktop keep what is pressed at the top and foot of a person's picture for
  the same reason. At the foot the box is also in one place in every tab, before a session and in
  it. **Rejected:** half the sidebar for a sessions list with nothing in it (it takes the tree's
  room to say what one box says, and the eye is on the tab, not the sidebar's foot; reversed
  2026-12-27, ADR-0018); a first-run flow of steps (one more thing between the person and the work,
  seen once, where the box is there every time a tab is empty; reversed 2026-12-24, ADR-0034);
  starting a session unasked while a drive has none (an agent's program run for nobody, and ending
  the last session would start another); a button in the tab's middle (a person has to know what a
  session is to press it, and anyone knows what a box is for); the box in the tab's middle (as first
  built: across a skin's picture, two shapes on it, the box and the hint under it, and the box moved
  to the foot as its session showed); a heading and the recent sessions with the box, as Factory and
  T3 Code have (the heading says what the box says, and the sessions are listed in the sidebar); a
  list of actions and their keys, as an editor's empty tab and Herdr's have (an editor's first act
  is opening a file, and a list can't be typed in); one box that also searches (Return on a file's
  name would start an agent; left until the box has been used). **Limits:** the box has no `@` list;
  a file dragged from the tree is not taken by it; a command from the settings file that still asks
  before it first runs is not offered until it has run once from the menu; what was said for a
  session whose agent never opens a conversation (it could not be fetched, or the person is not
  signed in) is said once it does, and is dropped if the session ends first. **Checked**
  (2026-12-21, a scratch copy of the app with the bridge's stand-in agent where Claude's is looked
  for): the box shows in an empty tab in both themes with the hint under it; the mark's menu lists
  the installed agents with the one it starts ticked, and picking Codex changes the mark and the
  words; three lines grow down from its top; Return started a session, the words showed as the first
  thing said and the stand-in answered them. Not checked: the keys going to the box after the first
  screen's folder is chosen (the system's own dialog can't be scripted), a tab with no agent
  installed (this computer has some outside the search path a check can set), and the agents' own
  programs, which need an account.
- The start box lists what its agent takes and says its model and effort (2026-12-23), though no
  agent runs yet to say either: they are what the agent last said, kept by the bridge beside what
  was last picked (`northroom_bridge::next`, `history::starts_with`). `/` lists the options and
  commands over the box, and a skill's own mark its skills, by the list a conversation has
  (`command_list`, which both boxes share). The box says the model and effort, and a press on them
  opens the menu a conversation's do (amended the same day, `options` below; they were on a line
  under it after the agent's name). One picked there, or typed as `/model` with a value, is kept as
  one picked in a conversation is, so the session begun, and those after it, start with it. **Left
  out:** the mode, and the Max effort, which are for one conversation and are not carried (below),
  so a pick here would have done nothing; `clear`, `export` and `resume`, which act on a
  conversation; the options of a command from the settings file, which may ask for a model of its
  own. **Why:** the owner, 2026-12-23: "SO i can drag images, use / and + and select the model and
  start a session straight from here". **Rejected:** running an agent for the box so it can be asked
  (a program run for nobody, and a second or more before the list is right). **Limits:** before an
  agent's first conversation there is nothing to list; the commands are those of the folder its last
  one was in, so a command another project adds shows once and is answered by the agent as one it
  has not; and a model that takes no effort is still shown with the last one's until a conversation
  with it opens, which passes the effort over. The plus opens that same list and leaves what is
  typed as it is (amended the same day): a press on it went straight to the file picker. The owner:
  "it should work just like normal sessions … the exact same component".
- Known limits: what a session asks is known from the plugin or a notification; other agents show
  their folder as before.
- Known limits: Claude Code older than 2.1.280 ignores the plugin, and one that predates
  `StopFailure` (2.1.353 has it) ignores that hook. Codex shows approvals only through OSC 9. Codex
  can't be hooked without editing its config (no environment-only hooks or `notify`), so what it is
  doing is read from its title and notifications only. Agents inside tmux or ssh aren't seen.
- **Why:** people already pay for their agent. The terminal works for every vendor; not every agent
  speaks MCP. Bundled models freeze at release.
- **Rejected:**
  - A built-in assistant or vendor-SDK chat: our cost, plus vendor approval.
  - Bundled models: a runtime, a download and a licence per platform.
  - Skills or instruction files in folders: copies that go stale.
  - Northroom-only command-line tools, or an MCP server for the drive's files: they drift from the
    files, which an agent reads and writes itself. (Until 2026-12-22 this ruled out any local MCP
    server. ADR-0030 says what changed.)
  - Split panes and side panels: layouts to maintain. A sessions sidebar was rejected here too, for
    hiding waiting sessions; that was reversed on 2026-11-29, since a list that puts the waiting
    ones first and is always in view hides them less than a menu behind a button, and a file to
    make, name and find is a worse handle on a session than its row.
  - Bringing one agent's conversation into another agent: converting one vendor's undocumented
    format into another's breaks whenever either changes.
  - Listing a folder's past conversations under its sessions, read from each agent's own store
    (removed 2026-11-29): muted rows read as broken sessions, a press on one started a session where
    the person expected one to show, and the list grew with conversations they had not kept. A
    session now stays until the person ends it, so the list holds what they chose to keep.
  - Ending a session when its tab closed with only its shell left: the person lost a session they
    had not ended.
  - Typing the agent's command and leaving Return to the person: a second step every time, to run
    the command they ran last.
  - A box that takes the task and starts the agent with it: a chat window under another name.
  - No list of agents to pick from, only the one started last (the rule until 2026-11-29): a person
    who uses two agents had to type the other's name, and a new person whose agent was not the last
    one started got a bare shell.
  - A screen for adding an agent or setting its flags: the settings file already is one, and the
    person's agent can write it. Add Agent… is one field in a dialog, not a screen.
  - A name for each agent beside its command (the rule until 2026-11-30): a second thing to type,
    and since a row was known by its name, adding a known agent with new flags replaced its row
    without saying so, and one agent could not be listed twice.
  - Each row showing the command under its name: the name says what it starts, and two lines a row
    doubled the menu.
  - Running the settings file's commands unasked, or asking every time: the first lets a file edit
    run anything, the second is a click on every session.
  - Allow and Deny buttons on a waiting row: keys pressed in the person's agent for a command they
    have not read, and each agent draws its questions differently.
  - Keeping every ended terminal as a file named by its task: folders fill with terminal files.
  - A file under each session, hidden from the folder's list: Finder, git and agents still see it,
    an ended one fills the Trash, and a crash leaves it behind.
