# Open

- **iroh's public relays are for development (ADR-0016, ADR-0032, 2026-12-26).** Two devices that
  find no direct way to each other go through a relay, and the app uses iroh's public ones unless
  `phone_relay` names another. Their maker says they are "suitable for development and hobby use
  only", are limited in rate, promise no uptime and can drop support for older versions at any time
  (`docs.iroh.computer/iroh-services/relays/public`). ADR-0032 turned a relay of our own down
  "before the public ones are too slow for someone"; that was the wrong test. The owner chooses
  between a paid one and one of our own. Since ADR-0036 a device learns its computer's new relay
  when they are next linked, or from another device, so a relay can be changed without pairing again
  as long as the old one runs until each device was linked once.
- **The list of agents is not signed (ADR-0021, 2026-12-26).** Since 2026-12-31 it can name only
  which version of each maker's own program or package is started, so whoever changes it can have an
  older or a newer one of theirs run, and no other. What a package depends on is not pinned, and is
  two days old at the least. A list of our own, signed with the release, would name exact versions
  and sums.
- **A file that takes too long (ADR-0015, 2026-12-26).** Readers bound how deep they go and what
  they build, and a panic is the file's loss alone (`contained`), but documents are still read on
  the thread that draws. A separate program with a limit on its time and memory, as live pages have,
  would end what no bound foresaw.

- **Menu commands behind the first run's last step (ADR-0034).** The folder is open by then, so ⌘N
  and ⌘, act though nothing shows them until the person is through; a session or file opened so
  takes the place of the first message. The menu bar would have to know that the first run shows.
- **Linux without `curl` (ADR-0021, ADR-0034).** A new Ubuntu has none, and the first run then asks
  the person to install it. The AppImage could bring its own. `wget`, which is there, follows a
  redirect to an address with no encryption.
- **Selecting across blocks, pages and cells on the phone (ADR-0016).** On the computer, dragging
  selects words across a page's blocks and across the pages of a PDF, a deck or a document, and a
  block of a table's cells. The phone uses the system's text selection inside each field, and
  nothing is selected in a table past one cell. A drag between fields scrolls the page, so selecting
  further needs a touch gesture that leaves scrolling available, such as the system's handles
  carried from one field to the next.
- **Ways in that can be seen (2026-12-21).** The tree's menu and the New session row's list have one
  each (the File menu, the row's arrow). Not yet looked at: a table's rows and columns (Tab in the
  last cell adds a row; the rest is its cell's menu), a widget's Open, Move and Remove, Reopen
  Closed Tab, and End N Sessions for several rows. The website's demo draws neither the File menu
  nor the arrow.
- **Opening a file in its own application, on the phone (ADR-0015, 2026-12-30, by choice).** The
  phone has no such button: the application would start on the computer, where nobody may be
  looking.
- **A page's errors on the phone (ADR-0033).** The phone runs the same page with the same script,
  but shows no notice when it breaks. The computer's notice begins a session there, so the phone's
  would need to ask the computer to.
- **A step's pictures, on the phone (ADR-0020, 2026-12-26).** What a step gave its agent as a
  picture is not shown there: the phone is sent each step as a line.
- **Widgets on the phone (ADR-0029).** The phone moves them within a page (2026-12-26). It has no
  way to pin a page, take one off or move one to another page, and no way to open a widget's own
  file whole. VoiceOver has no way to move one; the file can be changed. With some fifteen widgets
  on one page they are drawn very small while one is moved. A widget as tall as its view (`100vh`)
  inside a page with room around it says it holds more than it is given at each height, and so grows
  on the phone in steps to the most a widget may be.
- **The theme on the phone (ADR-0027, 2026-12-24).** It takes the colours, the painting, its scene
  and the heading face. Not yet: a skin's own icons, marks, frames, materials and borders, and its
  faces for words and code. A painting in vectors (SVG) gives its colours alone, and a GIF its first
  frame. Code a conversation shows already keeps the colours of the theme it came in until the
  conversation is opened again.
- **A notice tapped while Settings is open on the phone (2026-12-24).** The inbox opens behind
  Settings, which stays until it is closed: it is a sheet of Home's own, where Files is put away
  (`Root.swift`).
- **Phone link (ADR-0016).** What the agent is set to (2026-12-20): the phone shows neither that
  (model, effort, mode) nor how a limit of the plan stands, which the computer shows in its message
  box and under it (ADR-0020). The session's row would carry them as it carries `asked`, and the
  phone would set an option with the order the computer gives.
- **Phone link (ADR-0016).** Editing what was said (2026-12-20): the phone has no pencil beside what
  the person said, so a conversation goes back only from the computer (ADR-0020). What was said from
  there on goes from the phone's view too once the agent went back, since it reads the same log. The
  session's row would say which words have a place, and the phone would give the order the computer
  gives.
- **Phone link (ADR-0016).** Reading an answer aloud (2026-12-20): the phone has no speaker button.
  It would speak with the phone's own voice, not send sound from the computer, and it needs
  `aloud::speakable` given to the phone's view of a conversation; a voice on the computer is no use
  to someone holding the phone elsewhere. To do with the phone's next round.
- **A call with an agent (ADR-0035, 2026-12-28).** Checked with real Codex, a simulator and a
  recorded question, and by the owner on their iPhone. To do on a real phone: headphones, a call
  that comes in meanwhile, and a locked screen. The computer's message box has no button for a call,
  and one can't be begun from the sheet that starts a conversation: the first message is typed. A
  phone that is gone without hanging up is given up by Codex after about 40 seconds.
- **Dictation (ADR-0022, 2026-12-10).** Built and checked with recorded speech in the microphone's
  place (`Northroom/Plans/2026-12-10-voice-input.html`), then given its two ways to stop, the stop
  after a minute of quiet and pieces, with the box's plus and its button that sends
  (`Northroom/Plans/2026-12-10-message-box-and-dictation.html`). To do: the owner's first try of
  Attach files…, whose file picker has not been seen; the owner's first press in the signed app,
  which is the first time the real microphone, the system's question and the entitlement are seen;
  and the same first press on Windows and Linux, where no real microphone was heard either
  (2026-12-30: a tone played on an output was heard back from it, on Windows). To decide after he
  has used it: whether a soft voice or a loud room is told apart from quiet well enough, since that
  sets when a piece is cut and when a minute of quiet has passed; whether the words should show
  while he talks (left out: the model writes a piece only once it is whole); whether his own words
  ("GPUI", file names) come out well enough, or need a list of the person's words; a copy of the
  model at an address of ours; a microphone in the other fields.
- **Agents through the bridge (ADR-0021, 2026-12-10).** Built and checked with a stand-in agent only
  (`Northroom/Plans/2026-12-10-agents-through-acp-plan.html`). To do: the owner's first run with
  Claude Code, Codex and Grok in the installed app, and fixing what the real adapters do
  differently; and the website's demo after the release. Decided 2026-12-20: a command whose flags
  only choose options is a conversation that starts with them (ADR-0021); on master, to be released,
  and to do: the owner's run of his own `claude --dangerously-skip-permissions` row in the installed
  app, and the flags of Gemini, Grok, OpenCode and Antigravity once their adapters are run.
- **Phone link (ADR-0016).** Conversations on the phone (2026-12-11). This supersedes the earlier
  inbox, chat and notice controls below. One composer starts a session, which uses the desktop
  bridge when supported. (Quick chats, which it also started, and the menu with the terminal went on
  2026-12-24.) File references open through the drive and phone uploads create new drive files.
  Return after a typed message could previously grant a permission that arrived while typing.
  Tapping a notice now opens the session. A decision is tied to the session, conversation, revision,
  request and details shown. Only a single grant or rejection was offered until 2026-12-19, when
  every choice the agent gives and its questions came to the phone (ADR-0016), checked against a
  scratch copy of the app and the stand-in agent in the simulator, not yet on a phone or with a real
  agent.
- **Phone link (ADR-0016).** What only the computer does with a file (2026-12-24, by choice): the
  phone shows no file's source, turns no picture or film, does not show or change what a sound, a
  font or a film says of itself, and makes no change again once it was taken back. Below, what is
  said of these is how they were built, before they were taken off the phone.
- **Phone link (ADR-0016).** Changing files (2026-12-05): the owner asked that a file be changed on
  the phone as on the computer. Built: a touch on a table's cell, on words of a document or slide,
  or on a text field of a PDF's form opens one field over the keyboard holding what is there, and
  Done sends it; a check box is ticked by its touch; a text file is typed in where it is shown,
  saved a second after the typing stops, and a page (Markdown) as it is laid out (2026-12-19,
  ADR-0016), each step made by the computer; the toolbar turns a picture or a film, opens what a
  sound, a font or a film says of itself as a form (and an Apple document's words or a model's notes
  as text), and takes the last change back. A file the computer cannot change that way says why
  under the field. Checked against a scratch copy of the app on the sample files: by
  `phone-link-check` for a cell of delimited text, a workbook and a database, a run of a Word,
  OpenDocument, rich text (file and package), Word 97–2003 and PowerPoint file, a sound's title, a
  picture's turn and a text file's write, with the Word and PowerPoint packages compared part by
  part; and in the simulator for the cell with its undo, the text file, the turn and the details
  form. Not yet checked: a PDF's form through the link with a real file (the sample PDF has none),
  on a phone, and against the installed app, which lacks `change` and `write` until a release has
  them (the phone then shows files as before). Typing a page as it is laid out was checked against a
  scratch copy of the app on the sample files' launch plan (2026-12-19): words typed at a
  paragraph's end, Return in a to-do that went on as a to-do, a tick, each written by the computer a
  second later with the rest of the file as it was, and three steps taken back (`NativeViewsTests`,
  `Northroom/Plans/2026-12-19-phone-native-page-*.png`). Show Source for a file with a view of its
  own, Rotate Left, and undo and redo of as many changes as were made came the same day, checked in
  the simulator: a table's delimited text and an SVG shown as their source, and a cell changed three
  times, taken back three times and made again once
  (`Northroom/Plans/2026-12-19-phone-native-source-*.png`, `-undo-*.png`, `-redo.png`); words typed
  in a text file or a source take the system's own undo and redo, as many steps as its text view
  keeps. The phone's views and the computer's are kept in step by the same-commit rule and
  `compare-drawings.sh` (ADR-0016). Left out: the typed text drawn in its place on a document's page
  while it is typed (it is typed in a field over the keyboard), and a view for kinds the phone's
  system cannot decode. Code came in its colours on 2026-12-19 (ADR-0016), checked in the simulator
  in light and dark against a scratch copy of the app: a Rust source file, a page's Rust and
  TypeScript blocks and the stand-in agent's shell blocks in a conversation
  (`ColoursChartsModelsTests`, `Northroom/Plans/2026-12-19-phone-native2-code-*.png`); a workbook's
  charts the same day, over its cells, checked with the line, column and pie charts XlsxWriter wrote
  (`-charts-*.png`); and 3D models, their still at once and turned by the phone's own GPU, checked
  with the sample mug turned by a drag (`-model-*.png`). Not yet on a phone: the touch at 120 frames
  a second, a model's memory on a phone, and models with textures.
- **Sessions list: a heading for each state (2026-12-06).** The open sessions in the sidebar are
  under a heading that says what they are doing: Needs you, Finished, Working, Idle, in that order,
  a state with no session having none. The owner asked for it, as Recent has its heading. Before,
  the list was in the same order with only each row's mark to say why, and the marks had to be
  learned. Weighed (`Northroom/Plans/2026-12-06-session-states.html`): no headings; two headings
  (waiting for the person, and the rest); the state's word at the end of every row; the word only on
  rows that wait. Chosen because the rows were already sorted this way, so a heading costs a row and
  moves nothing that did not move before, and the list already had headings. A heading is 20 points
  tall to a row's 28, and the one over the sessions that need the person is in their mark's colour;
  the others are muted. A starting session is listed with the working ones. A row's mark shows what
  the row is listed as doing, so a shell running a program has the working mark under Working (it
  had the idle one). The marks keep their colours and motion: a tab has the same mark and no
  heading, and motion is seen without reading. While the pointer is on the list its sessions stay
  where they are (2026-12-06, `sessions::list::held`): a press on a finished session makes it idle,
  which moved its row from under the pointer and the next row into its place, so the owner pressing
  down the finished ones saw them jump. The mark changes at once and the row goes to its heading
  when the pointer leaves, or has lain still on the list for three seconds, as it does while the
  person reads or types in the session they pressed (a browser's tab strip holds its tabs' widths
  the same way until the pointer leaves it); a session that starts or ends lists them all as they
  are. Rejected: a finished session staying finished until it is typed into, which loses the
  heading's meaning of not yet seen.
- **A turn that ends with its own agents still at work is working (2026-12-06).** Claude Code ends
  its turn while agents it started in the background run on, and each of their tools reports
  working, so the row went from working to idle and back, and now from heading to heading. Its title
  turns (◐ ◑) until the last of them is done and then rests (✳). So for a program with hooks the
  title decides between working and at rest where the hooks can't: finished under a turning title
  stays working and is finished when the title rests, and a title that turns in a session at rest is
  working, which a turn woken by a background command is until its first tool. A program whose title
  never turns is read by its hooks alone, as before. Recorded from Claude Code 2.1.337. A session
  the bridge runs (ADR-0021) has no such title: since 2026-12-17 its bridge counts the agents its
  agent started (ADR-0023) and reports it finished only once the turn and the last of them have
  ended.
- **What an agent left running is a still mark at the end of its session's row (2026-12-22,
  `Session::jobs`, `sessions::list::Row::left`).** A turn that ended with a command still going in
  the background (a build) read as idle, and the owner asked whether anything was running. The
  session's row now has a small muted terminal mark at its end, where the X is while the pointer is
  on the row; the row says "Running: Release build", with "+ 2 more" when there are more, in a
  tooltip while the pointer rests on it, and an open conversation says it on the line under what was
  said (`layout::status_line`). It goes as the session works again or nothing is left. The session
  stays under Finished or Idle, since it can be spoken to. The mark does not turn: what turns in
  this list is an agent at work. Claude Code gives its Stop hook what still runs
  (`background_tasks`), and the app's hook passes it on, for an agent the bridge runs too, for which
  the hook says only that (`NORTHROOM_JOBS`). Agents it started are left out: the session works
  while they do. As first built that day it was a muted row of its own under the session, with a
  turning mark; the owner: "they feel like they dont fit with this UI/UX". It was as tall as a
  session and marked as one, so three sessions took six rows, and a sidebar's width cut the job's
  name off. Weighed in `Northroom/Plans/2026-12-22-running-rows` against how other apps do it: bb
  marks such a row in the colour of one at work, and is asked to keep an agent's readiness apart
  from what runs behind it (get-bb/bb#9003); Claude's desktop app says it only in the open session,
  and is asked to show it in the list (anthropics/claude-code#118522). Known gaps: Codex and other
  agents say nothing of it; a job the person stops by hand stays until the next turn ends; the phone
  and paired computers do not show it; an agent in a plain terminal has the mark and the tooltip but
  no line. Rejected: a second line in the row, which makes rows of two heights and still cuts names
  off; a turning mark at the row's end; a heading of its own, Waiting, where a dev server would sit
  all day; a section of tasks, which parts a job from the session it belongs to; calling it Working,
  which says to wait when there is no need; and a setting.
- **Phone link (ADR-0016).** A session that ended has no row in the inbox (2026-12-28), as in the
  computer's own list. Its row stayed, saying "Ended" only when it had no answer to show, and a tap
  on it did nothing; the owner asked why some rows can't be opened. So did every row while the
  computer was not reached yet, though its session ran: now a row opens at any time, and its
  session's screen closes when the computer says it has ended. Weighed and not done: opening what
  was said in an ended session, whose log goes as it ends. A computer whose app quits says for a
  moment that no session runs, so an empty list hides the rows and lets go of none. Checked in the
  simulator against a stand-in computer, beside the app as it was; not yet on a phone.
- **Phone link (ADR-0016).** The inbox's look (2026-12-06): a session that needs the person is a
  card the width of the screen, with what it asks in heavier type and Yes and No each half the card;
  a touch anywhere else on the card opens the session, so the row's Open button is gone. Every other
  row is two lines, its name and one line of words, with what a session came to at the start of that
  line ("Finished. …") instead of on a line of its own; a file's row is called by the file, not its
  folder. Rules run from edge to edge, words keep the system's margin, and an opened row loses its
  dot and its heavy name. The bar has no "Inbox" title, since the tab says it. The owner chose this
  over rows edge to edge with a tinted row, and over a card for every row
  (`Northroom/Plans/2026-12-06-phone-inbox-looks.html`). The cost: a chat's answer shows one line,
  not two, before it is opened. Checked in the simulator against a scratch copy of the app, light
  and dark; not yet on a phone.
- **Phone link (ADR-0016).** Notices (2026-12-06): the phone is told on its lock screen when a
  session comes to need the person or finishes, and Yes and No answer from the notice once the phone
  is unlocked; a tap opens the session. An app that is not running is woken only by Apple, and Apple
  takes notices only from whoever holds the app's key, which can't ship inside an app anyone can
  download. So this is the one place the link uses a server of ours: a relay (`apps/push`, a
  Cloudflare Worker at `push.northroom.com`) that holds the key and passes on what a computer posts.
  It is given a device's address and a sealed blob and nothing else: the words are sealed on the
  computer with a key the phone made and sent over the link, and opened on the phone by a
  notification extension (`apps/ios/Notices`), as Signal does. A notice goes only to a phone with no
  link open, since an open app shows the inbox. Weighed and not done: sending the words in the clear
  (the relay and Apple would read what agents ask), the computer talking to Apple itself (it would
  need the key), and polling from the phone (iOS doesn't run a closed app often enough). Known
  limits: the relay takes posts from anyone who knows a device's address, slowed to 30 a minute an
  address; only Apple's phones are served; the phone decides sandbox or not by how it was built.
- **Phone link (ADR-0016).** Lock (2026-12-06): a paired phone is a terminal on the computer, so the
  app asks the system for the owner's face, finger or passcode each time it is opened, and shows
  nothing and connects to nothing until it has it. It locks when it leaves the front. A phone with
  no passcode has nothing to ask with and opens; so does an unpaired one. A build made for testing
  passes with `-unlocked YES`, which a release does not read. Checked in the simulator: opened with
  nothing passed, the system's prompt is over a locked screen. Not yet checked with a face on a
  phone. Rejected: a time after leaving in which it stays open (a setting, and the minute after a
  phone is put down is when it is picked up by someone else).
- **Phone link (ADR-0016).** Post-quantum key exchange (2026-12-06): the owner asked that the link
  be safe from a quantum computer. The computer's side now builds iroh's TLS on aws-lc-rs in place
  of ring and prefers `X25519MLKEM768`, so two computers agree a link's keys with X25519 and
  ML-KEM-768 together, and a link recorded now is not read later; a test reads what a link agreed
  on, and another that a side with X25519 alone still connects. The phone has it since 2026-12-30,
  with iroh-swift 2.0.0: before, that package was built on ring, which has no ML-KEM, and a phone's
  link was agreed with X25519 alone. Who each side is, is still proved with Ed25519: there is no
  post-quantum signature in iroh's TLS, and forging one needs a quantum computer at work during the
  connection, not after. A link through SSH was post-quantum already where both ends run OpenSSH 9
  or newer. Rejected: only the post-quantum exchange (every phone and every released computer would
  stop connecting); a second encryption of our own inside the link (cryptography of our own).
- **Phone link (ADR-0016).** One inbox (2026-12-05): the inbox lists first the sessions that need
  the person, then the sessions at work, then what happened, newest first. A connection attempt that
  ends after a newer one began changes nothing: an old one failing had marked a newly paired
  computer unreachable. A start reply carries no request ID, so the phone allows one outstanding
  launch per link and discards pending commands on disconnect. Quick chats, built the same day, went
  on 2026-12-24: one ran the agent once a turn and kept its words as a page in `Chats/` on the
  computer, where those pages stay. Since conversations came to the phone (2026-12-11) a session
  does all a chat did, can ask for leave, and is one thing to learn in place of two.
- **Phone link (ADR-0016).** Inbox (2026-12-05): the phone opens on an inbox laid out as a mailbox,
  kept on the phone: a row for each session that started for an ask, came to need the person or
  finished (one row a session, showing what it is at now and what was asked or what it says it is
  doing). A row has a dot until it is opened, orange while its session needs the person, and is
  cleared with a swipe. The owner chose this over one conversation thread, a feed and notifications
  alone (`Northroom/Plans/2026-12-05-phone-inbox-options.html`). It also told of new files in
  folders the person followed with a star, until 2026-12-24. The pencil starts an agent on what is
  asked, at the top of the drive. A session is the system's own parts: its navigation bar, a menu of
  the keys a phone's keyboard lacks, and a field that sends a message then Enter, with Yes and No
  while the session needs the person. The inbox only gains what happens while the phone is connected
  or finds on connecting: nothing reaches a phone that is not open (no push yet). Checked in the
  simulator against a scratch copy of the app; not yet on a phone, and not against a real agent.
  Built: pairing by QR code, the sessions list (shells at their prompt too), a full-screen terminal
  typed into directly with scrolling, starting a terminal, browsing the drive, and opening files
  (pages, tables, pictures, film and sound, pages and text, SVG and HTML). Checked end to end in the
  simulator against the running app, and by the owner on an iPhone on the home network. Not yet
  tried: a connection from outside the home network, and on any phone the SVG and HTML view and the
  "can't play" message. Northroom > Forget Device lists what is paired and forgets one once
  confirmed. One computer also reaches another (2026-11-27): Connect Device… on each, the link
  copied from one and pasted into the other, then the other's sessions are in the sessions menu and
  open as terminals that follow them byte for byte (`remote::reach`, `docs/phone-link.md`). Checked
  with two copies of the app on one Mac; not yet tried with a Windows computer as either side, or
  across networks. Done in ADR-0019: ending a far session from here, reaching a computer with no
  window open through SSH, and the other computer's folders in the sidebar with sessions started in
  them and files copied here. A far file's copy is kept in step both ways. Left for it: a drive that
  is another computer's (no copy), making, renaming and deleting there, the Linux host in a release,
  a host built without media, its agent and activity on the tab, and a bound on output queued for a
  slow link. Still to build: selecting and finding text in a document; a password prompt for a
  locked PDF; film kinds the phone's system can't play (Matroska, WebM, Ogg, Opus) and playing a
  film before it has all arrived. To decide: which relays ship as the default. iroh's public relays
  are not meant for production, and a relay of our own is a server (ADR-0006).
- **What a terminal's row could do (2026-11-29).** No file is a terminal now, so no row is one.
  Still in the code and reached by nothing: terminals selected together opening side by side in one
  tab (`Opened::together`, `window::tiles`, the shell's tiled screen), and files dropped on a
  terminal's row handed to its program as references (`NrDropPlace::Terminal`, `takes_references`).
  To decide for each: bring it back for a session's row in the sidebar's sessions list, or delete
  it. Dropping files on the terminal's own view still hands them over.
- **Cloud cleanup.** Done on 2026-11-21 except the download Worker (`northroom-server`), its
  container and its one secret, which go once GitHub releases serve downloads. Then apply
  `northroom-infra`; its first apply turns on the www redirect, firewall and rate limit.
- **An agent's screen and resizes (2026-12-19).** Checked whether an agent's own terminal program
  leaves a copy of its screen in the scrollback each time a window, the sidebar or a phone resizes
  its session, as Warp reasons from its code (`specs/tui-output-redraw`; it recorded none either).
  In the emulator (`terminal::engine` test
  `a_screen_drawn_again_on_every_resize_leaves_no_copies_on_the_alternate_screen`), a screen cleared
  with `ESC[H ESC[2J` and drawn again after six resizes leaves no copy on the alternate screen and
  seven on the main screen, where a full clear keeps what it cleared above it, as a shell's `clear`
  should; one that also clears the scrollback (`ESC[3J`, as Ink's `clearTerminal` does) leaves none
  and takes the shell's earlier output with it. Claude Code 2.1.353 draws on the alternate screen
  when its `tui` setting is `fullscreen`, the owner's setting, so nothing piles up there. Its
  classic renderer, Codex and Gemini CLI were not recorded, since a check does not start a real
  agent. Not fixed: nothing recorded piles up. The fix, if a recording shows one that does, is in
  front of the emulator (ADR-0001): while an agent's own program holds the terminal, `ESC[H ESC[2J`
  becomes `ESC[H ESC[0J`, the same length and the same screen, with nothing pushed into the
  scrollback.
- **Web tabs (ADR-0028, 2026-12-19).** Built on the Mac on the owner's approvals
  (`Northroom/Plans/2026-12-18-web-tab.html`), checked by the seal's test and in a scratch copy of
  the app, not yet in the signed app. To do: the owner's first days of use against the quit rule;
  his tries of Google's sign-in, Apple Passwords' AutoFill and copy-protected film; one video call
  in the signed app for the camera's entitlement; the Account Holder's request for the passkey
  entitlement, if passkeys are wanted. The phone shows no web tab, and a `.webloc` or `.url` file
  shows there as its details: it would need its own web view under the computer's rules, as a live
  page has (ADR-0016). Windows and Linux open links in the browser until a web view can sit in
  GPUI's window there.
- **Phone link (ADR-0016).** A table as a sheet (2026-12-22): the phone's conversation has no button
  that opens a table as a sheet, nor one that copies it (ADR-0020). It would ask the computer to
  save it, since the file belongs in the session's folder, and open the file from the drive.
- **Files too large to read whole (ADR-0031, 2026-12-22).** The phone shows a large delimited file
  as a table and scrolls it, by the messages it has for any table. Other text it reads whole, as
  before, and shows up to 2 MB of it: it would ask for a view's rows of text as it asks for a
  table's. Not looked at: a contact, calendar, workbook or presentation file over its own limit (16
  MB for the text ones), which still shows as its details.
- **Decide what makes Northroom 10x better** before the next release.
