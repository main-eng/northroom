# Phone

The phone's side of the phone link (ADR-0016). The messages are in
[docs/phone-link.md](../../docs/phone-link.md).

```
Sources/PhoneLink/         reading a pairing link, the messages, the connection (no screens)
Sources/PhoneScreens/      the screens: scan, Home, inbox, one session, files, settings
Sources/phone-link-check/  a device with no screen, for checking a running Northroom
Tests/PhoneLinkTests/      the link and the messages, read and written
Tests/PhoneScreensTests/   Markdown blocks, live pages, tables, the tabs and the theme
App/                       the app itself: its entry and the `northroom://` link it opens
UITests/                   the whole app against a running Northroom
scripts/                   the phone's drawing beside the computer's (compare-drawings.sh)
Northroom.xcodeproj        builds App and UITests; the rest is the Swift package
```

## Run it

Open `Northroom.xcodeproj` in Xcode, choose a simulator or your phone, and run. On a phone, set your
team under Signing & Capabilities first.

The simulator has no camera. Pair it by opening the pairing link instead:

```bash
xcrun simctl openurl booted '<northroom://pair?… link>'
```

A phone that is paired already asks before it leaves its computer for the link's.

## Home

The app opens on the computer's Home: the pages pinned there, live, one under another
([docs/widgets.md](../../docs/widgets.md), _On your phone_). A link in one opens its file here, or a
website in that site's app. Pin them on the computer. A widget that is held is moved
(`Moving.swift`).

Each page of Home after the first has a tab (`Tabs.swift`). Settings, at the end of Home, names,
moves, removes and adds tabs, says how loud a session's notice is (`SessionAlert.swift`), forgets
the computer and lists the acknowledgments (`Settings.swift`). What the tabs are is in
`.phone-tabs.json`, hidden at the top of the drive, which the phone follows and writes
(`TabsFile.swift`).

The phone is for talking to agents and looking at what they made. What a computer does better is
left to it (ADR-0016): before adding a button here, see whether the screen can do without it.

## Over and under a screen

A screen in a tab takes `.overBar()`, which keeps what it holds clear of the bar of tabs
(`TabsBar.swift`). One that is opened to be read, as a file or a conversation is, takes
`.headless()` in its place: no title, no bar of tabs, and buttons that float and go as it is read on
(`Headless.swift`). One that needs its title but not the bar, as a terminal does, takes
`.barless()`.

## Leaving and coming back

The lock is a window over the app's others (`Lock.swift`), so what was on screen stays under it as
it was left. Keep it that way: a screen taken down as the app leaves is built again on each return.
Every link has new names for the live pages, which their web views take without being made anew
(`LiveWeb.run`). What is shown is marked as old when `phone.lags`, not whenever the state is not
`connected`: reaching the computer takes a blink.

## The theme

The phone wears the computer's theme ([DECISIONS.md](../../DECISIONS.md), ADR-0027). `Skin.swift`
holds its colours for every screen, `Gallery.swift` brings and keeps its files, `Painting.swift`
draws the scene with the computer's shader, and `Glass.swift` is what cards, screens, sheets and
bars stand on. A new screen takes `onGround()`, its rows `skinnedRows()`, a filled button
`Filled()`, and words that are pressed `.foregroundStyle(.tint)`, since the theme's text colour is
what words have otherwise.

## Start a conversation

Pair with an updated computer. Tap the pencil in Inbox, choose the agent over the keyboard, and say
what you want. The phone remembers the agent you used last. The agent works in a session on the
computer, at the top of the drive, with its own sign-in, model and permissions, and both devices
show the same conversation. Cursor, and any agent on a computer without the bridge, runs in a
terminal instead.

The inbox holds sessions and nothing else. Swipe a row to clear it, which leaves the session
running, and pull the list down to bring cleared ones back. A session that ended on the computer has
no row, as in the computer's own list.

Tap Attach to reference drive files or pick photos and local files. The camera appears on supported
devices. Use keyboard dictation to say a message. On send, the computer copies phone files to the
top of the drive. Copies remain there even if the agent fails. Each message can include eight files,
each phone upload up to 20 MiB. Agents can read the referenced files. While an agent works and
nothing is typed, Stop stands where Send does.

Where the agent has a voice of its own that other programs can use, Talk stands where Send does
while nothing is typed (ADR-0035, `Call.swift`): the sound goes between the phone and the agent's
maker (`SoundLine.swift`). A call goes on behind other screens, each of which can end it. It is
Codex alone today, signed in with ChatGPT.

Long-press a file in Files to ask about it or share a copy. Tap one to open it, and tap words, a
cell or a field in it to change them; Undo appears once something was changed. For text, pages and
tables the phone remembers your place in memory while paired.

A notice opens the session. What the agent asks is answered there, or on its card in the inbox, with
every choice it gives (allow once, always allow, reject, or its own words for them) after reading
what it would do, and its questions one at a time, as on the computer. A request whose details are
cut short, or that an agent the session's agent started asks, can only be cancelled here. A program
in a terminal that waits for a password is typed into in a password field, never answered with Enter
or Escape. A computer from before offers a grant for this once and a rejection.

The phone waits for one terminal to start before requesting another. After 20 seconds without a
start reply it reconnects and discards the pending command.

## Check a running Northroom

Choose Northroom > Connect Device…, read the QR code's link with any QR reader, then:

```bash
swift build
.build/debug/phone-link-check '<northroom://pair?… link>' /tmp/phone.key
```

The first run pairs with the link's code and lists the sessions. A second run with the same key file
is let in by its key alone. A run without the key file is turned away, since the code works once.

Arguments after the key file change files, each one argument with `|` between its parts, and print
what the computer answered:

```bash
.build/debug/phone-link-check '<link>' /tmp/phone.key \
  'cell|Spreadsheets/Price list.csv|0|1|1|Evening Tide' \
  'run|Documents/Wholesale letter.docx|0|HARBOR|HARBOR COFFEE CO' \
  'held|Sound/Harbor theme.mp3|Title|Harbor theme' \
  'turn|Pictures/Launch announcement.png'
```

The forms are listed at the top of `Sources/phone-link-check/main.swift`; `scene|<path>|<file>`
keeps a 3D model made ready to draw, to read its shader and parts.

## Tests

```bash
swift test
```

App CI runs these on each push, and builds the app for a simulator.

The UI tests need a running Northroom showing Connect Device…. Without the link they are skipped.
Use a fresh pairing link and an isolated workspace for each test. `MobileBridgeTests` also needs
`TEST_RUNNER_NR_STAND_IN=1`, the local Claude test double from the native provider check, and a
`readme.md` headed "Work notes". It sends messages and exercises two permission choices.
`AskedTests` needs the same: it picks the lasting choice of a request and answers two questions.
Never enable that flag with a real agent. `PhotoTests` requires the same stand-in and
`TEST_RUNNER_NR_SAMPLE_LIBRARY=1` on a disposable simulator. Seed its library with a sample PNG
using `xcrun simctl addmedia`. This test sends the first image to the scratch drive, then finds it
over its words and opens it. `SentPicturesTests` needs a Northroom in whose one session pictures
were sent, and how many as `TEST_RUNNER_NR_SENT_PICTURES`. `ChangeTests` changes files, so give it a
Northroom whose drive is a copy of the sample files (`NR_WORKSPACE`), never the drive you work in.
`TEST_RUNNER_NR_TOUCH=0.3,0.228` is where it touches the document's page, as shares of the screen.
`NativeViewsTests` needs the same: it types in `Documents/Launch plan.md` as it is laid out and
takes three steps back, changes a cell three times and takes the three back, and shows a terminal's
colours. `ColoursChartsModelsTests` needs the same, with `Documents/Code notes.md`, a page with code
blocks, beside the sample files: it shows a source file, a page's code and, with
`TEST_RUNNER_NR_STAND_IN=1`, the stand-in's code in a conversation in their colours, and a
workbook's charts over its cells from `Spreadsheets/Charts.xlsx` (one with charts, such as
`core/tests/fixtures/charts/xlsxwriter.xlsx`), and last turns `3D/Mug and saucer.glb` by a drag;
`testAModelIsTurnedByADrag` turns it alone. `ProgramNoticeTests` also needs
`TEST_RUNNER_NR_PROGRAM=http://127.0.0.1:<port>/`, where
`bun scripts/program-notice.ts <that Northroom's data folder> --serve <port>` runs: it sends notices
of each level through Apple's test service and rings an alarm with the app closed. `CallTests` calls
a real Codex and uses a little of its plan. It needs `TEST_RUNNER_NR_MICROPHONE_HEARS`, the path of
a question as raw 16-bit samples (one channel, 48 kHz) that is heard in place of the microphone, and
`TEST_RUNNER_NR_CALL_EXPECT`, a word of its answer. What the agent said aloud is written to
`TEST_RUNNER_NR_SPEAKER_SAYS` and never played (`CheckSound.swift`). `BarTests` touches each tab,
slides from one to another and touches the lit one again. `TabsTests` needs a Home of two pages.
`TEST_RUNNER_NR_TAB` is the title of the second page's tab, and
`TEST_RUNNER_NR_TAB_FILE=<folder>|<file>` is a page to give a tab, and `TEST_RUNNER_NR_DRIVE` the
path of its drive. It renames, moves, removes and adds tabs, then writes `.phone-tabs.json` there as
an agent does and sees the open app follow. Use a scratch drive: it deletes that file at the end.
`MovingTests` needs a Home of three widgets or more and `TEST_RUNNER_NR_DRIVE`: it holds a widget,
moves it down and up again, writes another order as an agent does, and deletes that file too.
`NoticeTests` need someone to hand notices to the simulator while they run, in the relay's place,
every few seconds: `xcrun simctl push <simulator> com.northroom.phone <file>`, a file that says
`{"aps":{"alert":{"title":"Shell","body":"Needs you"}},"session":"none"}`. With
`TEST_RUNNER_NR_NOTICES=1` one is tapped, and another computer's link opened, while sheets are open.
`SessionAlertTests` chooses how loud a session's notice is and finds the choice kept. With
`TEST_RUNNER_NR_NOTICES=1` a notice then comes through the relay with the app closed.
`ComeBackTests` leaves the app with words half typed and comes back to them under the lock, with a
face it shows the simulator. `UsedLinkTests` opens the pairing link a second time and finds the
phone still paired. `ChangeTests` with `TEST_RUNNER_NR_DRIVE` also locks a folder, to see that an
undo that is not made says why. `SharedPageTests` needs `TEST_RUNNER_NR_DRIVE`, the path of a
scratch drive: it writes `Shared page.md` there as an agent does while the page is open and typed in
on the phone. With `TEST_RUNNER_NR_RESTARTS`, the path of a file it makes to have that Northroom
started again and waits to be gone, it types in an open text file after that too. It also locks a
folder, to see that a page says when it is not saved. `ReadingTests` needs
`TEST_RUNNER_NR_LONG_FILES=<file>;<file>`, files at the top of the drive that are longer than the
screen, by the names the phone lists them under: it reads each on and back, and leaves it with a
swipe. With `TEST_RUNNER_NR_STAND_IN=1` it reads a conversation and gives a lasting choice.
`ThemeTests` needs `TEST_RUNNER_NR_SETTINGS`, the path of that Northroom's settings file (with
`NR_WORKSPACE` and `NR_METADATA`, `settings.json` in the latter). It writes over it: three themes
and both modes, each of which the open app takes on.

```bash
TEST_RUNNER_NR_PAIR_LINK='<northroom://pair?… link>' xcodebuild test \
  -project Northroom.xcodeproj -scheme Northroom \
  -destination 'platform=iOS Simulator,name=iPhone 17'
```

## Compare the phone's drawing with the computer's

A change to how a kind of file draws or is changed on the computer ships with the phone's view in
the same commit (AGENTS.md, The phone's views). To see the two side by side, with the app built
(`scripts/snapshot-app.sh` copies it aside) and the phone app built for testing:

```bash
xcodebuild build-for-testing -project Northroom.xcodeproj -scheme Northroom \
  -destination 'id=<simulator>' -derivedDataPath /tmp/phone-dd
bun ../native/scripts/sample-files.ts /tmp/samples
NR_DERIVED_DATA=/tmp/phone-dd scripts/compare-drawings.sh <Northroom> <simulator> /tmp/samples Documents
```

It prints the sheet's path, and fails listing the files the phone shows no view for. Leave out the
folder names to draw every sample file.
