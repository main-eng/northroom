# ADR-0016: A paired phone reaches the sessions over a link that needs no server of ours

- A phone, or any device, pairs with this computer by reading a QR code off its screen, then lists
  the running sessions, watches one terminal and types into it, starts a terminal, and browses the
  drive and opens its files. The terminals, the files and the agents stay on this computer; the
  phone is a second screen and keyboard. The person still brings their own agent (ADR-0005), and
  nothing is stored anywhere else (ADR-0007).
- No account (ADR-0008): each side is known by a key it made itself. The pairing code works once,
  for five minutes. The computer's key and its paired devices are one file in the app's folder that
  only the person can read.
- A pairing link that another app or a page opens on the phone is asked about first, with the name
  of the computer it leads to, once the phone is unlocked (2026-12-26). It used to take the paired
  computer's place at once. The paired one is forgotten only once the other took the code
  (2026-12-26): a used code left the phone with neither, and nobody can pair again away from both.
  Forgetting a device ends its links even when the list without it can't be saved, and the person is
  told that it was not.
- The connection is the `northroom-link` crate, the one place that names the networking library
  (iroh), as `terminal::engine` is for the emulator. The messages are JSON and written down for
  other people's devices and hosts (`docs/phone-link.md`); the rules are the core's (`remote`),
  checked without a network.
- A watched terminal is fitted to the phone's grid, so its program lays its screen out for the
  phone, and takes its own size back when the phone leaves.
- A file opens on the phone as the computer reads it: for a kind shown as pages or as a table, the
  core says what each page draws (five kinds of mark) or sends a window of rows, so the phone has
  one drawer and one grid and reads none of the formats (ADR-0015 holds: the core still reads every
  file). A picture, a film, a sound and other text are sent whole and shown with the phone's own
  decoders, as the desktop uses its system's (ADR-0004); a page (Markdown) is read into its blocks
  (below). The phone app carries the desktop's two font files, copied in at build.
- A file is changed from the phone by the computer (amended 2026-12-05; before, the phone only
  read): the phone asks for a cell, a run of text on a page, a field of a PDF's form, the text a
  file holds about itself or a quarter turn, and the core makes the change by the code its own views
  use (`remote::change`), under ADR-0015's rule and with its refusals, said to the phone as a
  reason. The phone still reads no format and holds none of the rules. A text file is read and
  written whole (`write`), only while it is as the phone read it. A file that is text with a view of
  its own (an HTML page, an SVG, delimited text, contacts and events) is shown as its source as View
  ▸ Show Source shows it on the computer (2026-12-19): the computer says which files are, by the
  rule its own menu follows (`source`, `remote::change::shows_source`), and the phone reads and
  writes the text as any text file's. The phone takes its changes back one after another, the last
  first, and makes them again, each by setting what was there or what it made, so there is no undo
  message (2026-12-19; before, it took back the last change alone and made none again); a picture or
  a film turns either way.
- **The phone holds only what a phone is for** (amended 2026-12-24). The owner, of its screens: "I
  want to remove all the UI/UX you can that doesnt need to be there in the mobile version", since
  people "arent going to really do much on the phone besides control sessions and chat with AI or
  view widgets and pages that they build". So a control stays when the screen can't do without it,
  and what a computer does better is left to it.
  - **Files** has no heading over its top level, no stars and no sizes. Holding a file asks an agent
    about it or shares it. **An open file** has a way back, and Undo once something was changed; its
    name went on 2026-12-26 (below). One with a tab of its own has the bar of tabs under it and
    nothing over it. A touch on words, a cell or a field still changes them.
  - **The inbox** holds sessions and no other rows. Its one button starts one, over the keyboard:
    which agent, which folder, what to do.
  - **A conversation** has no menu. Stop, which was in it, stands where Send does while the agent
    works and nothing is typed. The terminal opens where only it can answer.
  - **Settings**, at the end of Home, has the tabs, Forget This Computer and the acknowledgments.
    The agent used last is the one offered next, so it is no setting.
  - **Gone from the phone:** a file's source, its details, turning a picture or a film, redo, quick
    chats, followed folders, a command of one's own, the folder a new session starts in (2026-12-27:
    the computer's own message box has no such menu, and the owner wanted the two alike; a folder's
    New session starts one there on the computer, and some 85 % of the sessions of the two weeks
    before began at the top), New Terminal (a plain one is started on the computer, and opens here
    as any session does), the switch that typed straight into a terminal's screen, and the list of
    hidden sessions (pulling the inbox down brings cleared ones back). The computer still answers
    `source`, `held`, `set-held`, `turn` and `redo`, which a phone from before asks.
  - **Rejected:** keeping them behind one "…" menu: a menu is one more button on every screen, and
    its rows are the same clutter a press later. A setting that brings them back: two apps to keep
    in step.
- **What is read on the phone has the whole screen** (2026-12-26). The owner asked about "getting
  rid of headers like when I click on a file" and for a bar "more compact smaller", as ChatGPT's is,
  with "wording on the icons", and took all six changes of `Plans/2026-12-26-phone-without-headers`.
  - **An opened file or conversation** has no title bar and no bar of tabs. Its buttons float on the
    page, go as a finger reads on, and are back as it is scrolled back a little, stands at its top
    or is typed in (`Headless.swift`). A finger decides that and never the place the content is at,
    which moves by itself as an answer comes in and as the system gives the buttons' room to what
    scrolls. With VoiceOver or Switch Control they stay. A table's names of columns move up with
    them.
  - **A conversation, an inbox row and "… needs you"** say the session's task, as the computer finds
    it (`sessions::task_said`), with the folder under it: ten rows that say "Claude Code" name
    nothing. One with no task is named by its agent and folder, as before.
  - **A choice that lasts** ("Always allow") is small, under Deny and Allow, and is given by a
    second touch within four seconds: it stood between the two, as large as they are. Which choice
    lasts is told by the words the agent gives it, as the computer sends no more. A kind sent with
    each choice would be surer, and is left for a release of the computer's.
  - **The bar of tabs is the app's own** (`TabsBar.swift`): 48 points of glass for the system's 61,
    no wider than its tabs need, a word under each symbol. An app can't make the system's lower. The
    `TabView` under it still keeps every screen alive. The bar is a UIKit view of its own, over the
    screens, and its room is told to them through UIKit too, as the system's is: drawn and spaced by
    SwiftUI alone, VoiceOver found the rows behind it, and a web page ended under it. How far it
    stands from the foot of the screen comes from SwiftUI's geometry and never from the window:
    asking the window while SwiftUI draws lays the window out in the middle of that, and the bar
    then missed one change in two (`TabsTests` found it). What the system's did is made again here:
    a touch on the tab in sight goes back to the first screen, then to its top; the badge;
    VoiceOver's words. The drop of glass is the system's own (2026-12-27, `GlassTabs.swift`). As
    first built a flat pill slid from tab to tab, and the owner missed Apple's: it lifts under the
    finger, bends what it passes over and follows a finger that slides. The system gives it to its
    tab bar and to a segmented control alone, and that one takes any height, so from iOS 26 the tabs
    are the segments of one, on a pane of glass. It is told the segment under the finger as the
    finger lands, since it lifts the drop only for a touch on the lit one. At the largest text sizes
    it is left alone, and a held finger opens its list of the tabs, drawn large, to pick from.
    Before iOS 26 there was no such glass and the flat pill stays. Seen on iOS 26.3 and 27.2.
    - **Rejected:** a drop of our own drawn with `glassEffect` (glass can't bend glass, so the
      symbols under it stay flat); the accent only where the drop is, as the system's bar has it
      (the drop's place would have to be read from views the system does not name, so the tab under
      the finger takes the accent at once); the FabBar and UnionTabView packages, whose idea this is
      (both reach into those views).
  - A conversation's parts stand in a plain stack. A lazy one, scrolled back on the iOS 26 simulator
    to where a part was about to leave, laid itself out without end, as Home's had (ADR-0029): 73 s
    before the app answered, about 1 s in a plain one. All parts here are laid out as it opens: 0.13
    s for forty of them with 39 blocks of 30 lines of code, on a Mac.
  - **Rejected:** a title that shows as a page is read, as Safari's address does: whoever opened the
    file knows its name. Symbols alone in the bar, as in ChatGPT's: the owner wants the words, and a
    tab for a file of one's own has no symbol anyone knows. A bar that shrinks as one reads, as the
    system's can: it would be a second thing that moves, on screens that are only glanced at.
  - **iOS 27**, which the owner's phone runs, was first checked on 2026-12-27, on a 27.2 simulator:
    the bar, the tabs and what an agent asks. How the rest looks there was not gone through.
- A page (Markdown) is typed in as it is laid out (amended 2026-12-19; before, a page was sent
  whole, read by the phone's own Markdown reader and typed as Markdown after Edit). The computer
  reads the page into its blocks as its own view does and sends each block's words as they show,
  with their marks as runs over them (`remote::blocks`); the phone draws them in its own text views,
  with the system's selection, keyboard, autocorrection, dictation, text size and VoiceOver, and
  sends what the person does as steps: words typed over, Return, Backspace at a line's start, a
  tick, a turn into another kind, a level in or out, undo and redo. The computer makes each step by
  its page editor's own code (`page::edit`, `page::inline_edit`) on the Markdown the words stand
  for, so a mark a step crosses stays whole and `# ` typed at a line's start makes a heading, and
  writes the page as its own view does, only while the file holds what it last read or wrote,
  merging in what someone else wrote meanwhile (`page::merge`); each batch of steps is one step of
  undo. The phone shows each step at once by the same few rules (Return goes on with a list,
  Backspace at a line's start first takes a line's look) and takes the computer's blocks whenever
  nothing it typed is on its way, so where the two differ the computer's shows a moment later. When
  someone else changes the file, the computer says so (2026-12-26, `Tell::BlocksChanged`; before,
  the phone asked every two seconds) and the phone asks for the blocks once nothing typed there is
  on its way. Not the blocks at once: the page would move on under the words being typed, whose
  steps name blocks that a rewrite takes away, and the batch would be refused. A computer from
  before lists no `blocks`, and the phone types the page as Markdown, as it did. Rejected: sending
  each key and waiting for the page (a round trip on every letter, a tenth of a second or more
  through a relay); the phone writing the Markdown and sending the page whole (a second writer of
  the format, whose marks and escapes would drift from the computer's, and the whole page over the
  link for a letter); showing the marks while typing (not the page as it is laid out); the
  computer's views on the phone through GPUI's iOS port (experimental in 2026, and less at home
  there than the system's own text views).
- An HTML file runs on the phone as a live page (amended 2026-12-18; before, the file alone was sent
  and the phone's web view opened it, so a page that shows other pages of its folder in frames or
  keeps its data in a database showed nothing, and the page could reach the network, which on the
  computer it can't). The phone's web view is one more shell of the page host (`page::host`), as the
  computer's are: it passes every request it makes over the link (`remote::live`), and the host
  answers it as it answers the computer's own, with the page's folder and below, the pinned
  libraries and fonts, and the page's databases, and nothing outside the folder. The scripts it runs
  first, the block list it compiles, the schemes it may navigate to and what may play come with the
  page, so the phone holds none of the rules and a computer's update changes them. The computer
  tells the page when a file it read changes (it loads again) or a database it asked changes
  (`nr:change`), as it tells its own, and every window of the page hears that a database changed,
  each frame's at any depth (2026-12-19; before, the top window alone did, on the computer as on the
  phone, so a page shown in a frame, as each tab of a page that frames its others is, never asked
  again): the call runs in the top window and walks the page's frames itself (`data-changed.js`), so
  every shell and every device does the same without a rule of its own. It answers the page's
  requests on threads of their own, a few at once, so a query that waits on its database holds up
  neither the link's other answers nor the computer (2026-12-19). A phone's web view has no public
  switch for WebRTC (iOS 27.2's WebKit has none), so a first script takes the constructors from
  every window of the page before the page can reach it (2026-12-19; before, a frame made with an
  address kept them on its first, empty window, where WebKit runs no script); the one case it can't
  reach is in docs/phone-link.md, Limits. A computer from before answers no `live`, and the phone
  opens the file alone, as it did.
- A session's conversation is read from its agent's own history (added 2026-12-07; before, a device
  showed only the terminal). A terminal fitted to a phone's 50 columns is hard to read, and reading
  is most of what a phone is opened for. Where the session's agent keeps a history the core has a
  reader for (`sessions::history`: Claude Code's), a device asks for what was said a window at a
  time and shows it as a conversation: what the person asked, what the agent answered as Markdown,
  and what it did between as steps. The history is only read, never written or kept; a line that
  does not read as expected is passed over; and one that reads as nothing is answered `no-history`,
  which leaves the terminal showing, as it does for a shell and for every agent with no reader.
  Failing the history, what the agent's hook reported as its last turn ended (ADR-0005) is the whole
  of it. For a terminal program the phone sends keys to the terminal. For bridged agents the
  conversation log and messages below apply (2026-12-11).
- What an agent says shows on the phone as it is said (2026-12-26, `Ask::Hear`; before, the phone
  asked every two seconds while the session worked). The computer remembers, for the one
  conversation a device has on screen, how far it told it, and sends the last part as it grows and
  what follows it. That bit of state per device was the reason this was turned down at first; it is
  one part's text, gone with the link. A device that comes back asks from the last part it has and
  is told the eight before it again (2026-12-28, `TOLD_AGAIN`): in a call one of those may have been
  growing as the link broke, and it stayed cut short. Measured on one Mac with an agent that says a
  word every 100 ms: a word was on the device 84 ms after it was written (median of 80; 1,071 ms
  before), and the reply came in 54 steps in place of 5.
- **Opening the phone is quick because nothing is thrown away** (2026-12-26). The owner asked for
  the phone to be "a lot more quicker and more responsive". Leaving the app had taken every screen
  down, so each return built Home's web views again (twice, as the painting came after them),
  dialled only once the face was seen, and asked for one thing at a time.
  - The screens stay as they were left, under the lock: a window over all others, put there before
    the system takes its picture of the app (`Lock.swift`). An open session, a scrolled place and
    half-typed words are there on return.
  - The phone dials while the system looks for the owner's face, lets go if it was not seen, and
    sends what Home needs with the greeting (`Phone.wantedFirst`). A widget's web view takes the
    page the computer runs anew and loads it in place (`LiveWeb.run`).
  - What was on screen is shown as old only once the computer was not reached for a second
    (`Phone.lags`).
  - The computer listens at the same port after every start, worked out from its key
    (`northroom_link::port_of`), and the phone keeps the address it last reached it at. A random
    port had meant that every connection after a restart began through the relay.
  - A watched terminal is looked at every 15 ms for 200 ms after a key (`Service::awaits_echo`): a
    key was on the device after 5 ms on average, 23 at worst (53 and 161 before).
  - What stays open is brought up to date at every connection, not after ten minutes away (a review
    of this, the same day). The phone first lists the folders of what is open again
    (`Phone.openFiles`): that says which files changed, and a computer that started again knows a
    file only once its folder was listed, by a new id if it was written anew since
    (`Phone.calledHere`). A text file is written with the stamp of the text the person sees
    (`Phone.stamps`), never a newer one, so what an agent wrote meanwhile is read, or the save is
    refused and the person told. Before, one letter typed after a short absence wrote the old text
    over the agent's work.
  - What was asked with no link is asked at the next one (`Phone.reached`), and what is written to a
    terminal waits in its box until the computer is there. A link that ends while the app is in
    front is dialled again once, unless it ended as soon as it was made.
  - Each return asks for the owner's face once. After a no the link is let go, and only Unlock asks
    again (`Lock.asked`): the system's prompt makes the app active again as it closes, which had
    asked again without end and kept the computer from sending notices.
  - What comes from outside the app, a tapped notice or a pairing link, closes every sheet
    (`givesWay`), and the words of an unsent message are in the box when it is next opened.
  - **Measured (simulator, iPhone 17 Pro, on the Mac it was linked to, a Home of nine widgets with
    five in sight; medians of six runs after and three before, the ones after while other builds
    kept the Mac busy):** from the app in front to the first live widget 0.16 s (0.66 before), after
    the computer's Northroom restarted 0.16 s (0.95), from a cold start 0.84 s (1.25). Not measured
    on a phone or away from home, where the network's own time comes on top.
  - **Rejected:** keeping the link up for a while after the app is left: the computer holds notices
    back from a connected phone, so an alarm in that time would not ring. Showing a picture of each
    widget until it runs: old figures would look live. The link's lanes on the phone: it asks for a
    file a piece at a time, so little ever stands in front of a small message.
- A session's notice makes no sound on the phone until the person asks for one (2026-12-27,
  `PhoneNotice/SessionAlert.swift`). The owner: "We should have the ability to turn off sounds for
  agents finishing etc. They should also be off by default. it would be cool if there was a vibrate
  option". Settings has Session alerts: Silent, which it is at first, Vibrate or Sound. It is the
  phone's own setting: the notification extension reads it as the notice comes, so nothing has to be
  told to the computer or the relay. A program's notice keeps the loudness it asks for
  (`ProgramNotice.Level`): an alarm the person set up must not go quiet with the agents.
  - iOS vibrates only for a notice that has a sound, and has no way to ask for the one without the
    other, so Vibrate plays a second of silence (`App/Silence.caf`). Whether it is felt is the
    iPhone's own Haptics setting.
  - **Known limits:** a notice that can't be opened, as after a restart before the phone is first
    unlocked, may be a program's, so it keeps the sound Apple was given it with. A computer has
    nothing to vibrate, so it has no such choice.
  - **Rejected:** leaving it to iOS's own switch for the app's sounds: it takes the programs'
    important notices with it, and has no vibration alone.
- What a session's agent asks is answered on the phone as on the computer (2026-12-19; before, the
  phone gave leave once or refused it, and answered no question, which waited for the computer). The
  session's row carries `asked`: every choice the agent gives with a request for leave, in the order
  and with the first lit as the list over the message box shows them (ADR-0020), or its questions
  with the answers each offers, whether any number may be picked and what the person's own words
  must be. The phone shows them in its own views, a choice a button and the questions one at a time,
  and sends `answer` with the places of what was picked and the words typed. The computer turns it
  into the order a press there gives (`remote::review`; `sessions::conversation::questions` builds
  the form from the same picks for both), refuses an answer its list could not give, and takes it
  only while the agent asks what the offer's token names: the session, its log, the log's revision,
  the request and all that was shown. What the step would do is read before a choice is offered;
  where it is cut short, or an agent the conversation's agent started asks, the one choice is the
  one that gives no leave. A notice on the lock screen offers no answer (2026-12-11): it opens the
  session, where every choice is. The row also says what kind of thing the session asks (`asks`), so
  a terminal's program waiting for a password is typed into out of sight and never offered Enter or
  Escape, which would send an empty password or a letter of one. A computer from before sends no
  `asked`, and the phone offers its grant for this once and its rejection, as before. Rejected: the
  phone building the agent's form itself (the list's rules a second time, to drift from the first);
  choices on the notice (it can't name the request it would answer); telling a password by the words
  `question` carries (they are the person's language, and change).
- Code is coloured on the phone as on the computer (2026-12-19, `remote::colours`): a source file
  the phone shows as its text, and each code block of a page and of what an agent said. The core
  colours it with its own highlighter (ADR-0015), so the phone holds no grammar or theme, and moves
  each colour by its lightness until it reads at 4.5:1 on the ground the phone says it draws the
  code on, both of the phone's looks in one answer: a file by `colours`, a page's blocks and a
  conversation's parts whenever their ask names its `grounds`. Runs are counted in UTF-16 units of
  the text as the phone holds it. Words typed since keep the colours on either side of them until
  the file is saved and coloured again, as on the computer, and a code block of a page takes its
  colours with the computer's next blocks. An answer colours at most 64K units of blocks, so it
  keeps well inside a message; the rest are plain. Rejected: the phone colouring code itself (a
  second highlighter whose colours drift from the computer's, and fourteen grammars in the app); the
  phone drawing code on the computer's grounds (its views keep the system's own); a round trip for
  each block (each would wait on the link before it showed).
- A workbook's charts are drawn on the phone over its cells, where its sheet places them
  (2026-12-19, `remote::charts`). A sheet's head says where each stands: between two cells' corners,
  as shares of the cells, or from a corner at a size of its own. The phone places it over the same
  cells of its own grid and asks for its marks laid out at the size it stands at there, as a page is
  laid out at the phone's width, so the computer's own layout places and thins its title, legend and
  labels for that size. Its words, rules and ground are the phone's own, as they are the theme's on
  the computer; its data come in their colours for both looks, each moved until it stands 3:1 from
  the phone's ground. On a sheet with charts every row is one line, so a chart covers the cells it
  covers in Excel; a row is opened whole by a touch, as before. Rejected: marks laid out at the
  computer's size and stretched (words drawn out of shape); a chart at its size in Excel's points
  (it would stand over other cells); the phone laying out a chart itself (a second layout, to drift
  from the first).
- A 3D model opens on the phone as the still the computer keeps for it (`model_still`), at once, and
  is then turned by the phone's own GPU (2026-12-19, `model::sent`). The computer sends the model as
  its renderer puts it on its GPU, ready to draw: each part's corners and triangles, its material's
  uniforms, its textures as PNGs at most 2,048 pixels a side, the studio's reflections and the DFG
  table, and the shader it draws with, translated for Metal from `shade.wgsl` by naga, the
  translator wgpu runs on a Mac. The phone draws it in one Metal pass as the computer does and
  turns, zooms and moves it by the computer's turntable, its numbers ported (`model::look`): one
  finger turns it, a pinch zooms about the fingers, two fingers move it, a double tap brings it
  back. So its first frame is the still: on the sample mug the phone's first frame differs from the
  computer's still by 4.9 of 255 on average, the resampling of the still, against 23 after a turn.
  The phone reads no 3D format: the computer sends what to draw, as it sends a page's marks.
  - **Why drawn on the phone, not frames drawn by the computer and sent (measured 2026-12-19):** a
    frame at the phone's 1,170 pixels encodes in 2 ms as a JPEG of 112 KB, so 60 frames a second is
    6.9 MB/s and 120 is 13.8 MB/s, more than most homes send upstream, so away from home a model
    would stutter; and each frame would trail the finger by the link's round trip, a few tens of
    milliseconds at home and a tenth of a second or more through a relay, plus the computer's frame,
    10 to 15 ms. Drawn on the phone, it turns at the screen's pace, up to 120 frames a second, with
    no round trip, the same at home and away once it has come, and the GPU works only while it
    moves. Kept 1:1 by the same shader source and the same numbers: the scene carries the shader, so
    a computer's update reaches the phone, and a change to the turntable ships with the phone's in
    the same commit.
  - **Rejected:** SceneKit or RealityKit (their own materials and lighting, so the model would jump
    from its still when it began to turn); the core's renderer built for the phone (the core stays
    off the phone, and wgpu built for iOS beside it); glTF read on the phone (a second reader of the
    format).
- The phone app is its own shell in Swift, in this repository. It is a device speaking the messages,
  not a second home for the core's rules, so ADR-0001's one shell for the three desktop systems
  stands.
- The phone's views are kept in step with the computer's by one rule (2026-12-19, when the owner
  chose views of the phone's own over the computer's views run on it): a change to how a kind of
  file draws or is changed on the computer ships with the phone's view in the same commit, or the
  commit says why not, and DECISIONS Open keeps the list of what the phone lacks (AGENTS.md,
  CONTRIBUTING.md). `apps/ios/scripts/compare-drawings.sh` draws every sample file on both, one run
  of a scratch copy of the app and one UI test, lays the two side by side and fails where the phone
  shows no view for a file the computer draws; and a kind of block the page gains breaks the build
  in `remote::blocks` until the phone is sent it. Pixels are not compared: the two draw at different
  widths in different shells, so a test of pixels would fail at every change of either and soon be
  switched off; a person, or an agent that reads pictures, reads the sheet. Rejected: the computer's
  views run on the phone through GPUI's iOS port (above); a check run on every commit (minutes of a
  simulator for a change that draws nothing; it runs when a view changes).
- **Why:** sessions wait for the person while they are away from the computer. A link by key needs
  no sign-in and no database, and an open message set lets others build devices and hosts that work
  with Northroom.
- **Measured (2026-11-25, iroh 1.5):** two devices that knew only each other's key connected in 0.7
  s through a public relay. The link adds 153 crates to the app's tree and changes no existing
  version; built alone it took 31 s and 15 MB.
- **Rejected:**
  - Our own relay protocol with everything passing through our server: every byte paid for, slower,
    and encryption of our own to get right.
  - Writing the direct connection (hole punching) ourselves: years of router and carrier cases.
  - Tailscale or a VPN the person installs: a second product to set up before the first use.
  - Syncing files to the phone: the sessions need this computer's terminals, not copies of its
    files.
  - Sending a live page's folder to the phone: the folder of a page at the top of the drive is the
    whole drive, a database would be changed away from the computer's copy, and the phone would hold
    the host's rules.
  - Finding a page's files on the phone by listing its folders and reading each: no databases, no
    libraries, and the host's rules of what is served and how a page is rewritten written a second
    time.
  - The core built into the phone app to change a copy of the file there and write it back whole: a
    second home for every format's reader, a whole workbook or film over the link for one cell or
    one turn, and a database changed away from its journal.
  - A chat view built on one vendor's SDK: only that vendor's agent would work (ADR-0005).
  - Starting and driving each agent ourselves in a structured mode and keeping its events in a
    database of our own, as T3 Code does: the session would stop being the person's terminal, one
    started in a terminal could not be shown, every agent would need an adapter before it worked at
    all, and the conversations would be stored a second time (ADR-0007).
  - Reading what was said off the terminal's screen: a guess at each agent's drawing, wrong whenever
    it changes.
  - Having the agent's hook name its history file (`transcript_path`) through the terminal: anything
    that writes to the terminal could then point a device at any file. The file is found by the
    conversation's id under the agent's own folder.
  - Addresses published to a lookup service: a third party would learn which keys are online. The
    pairing link carries the address.
