# Phone

The phone's side of the phone link (ADR-0016). The messages are in
[docs/phone-link.md](../../docs/phone-link.md).

```
Sources/PhoneLink/         reading a pairing link, the messages, the connection (no screens)
Sources/PhoneScreens/      the screens: scan, Home, inbox, chat, sessions, one session, files
Sources/phone-link-check/  a device with no screen, for checking a running Northroom
Tests/PhoneLinkTests/      the link and the messages, read and written
Tests/PhoneScreensTests/   Markdown blocks, chat commands, follow-up history and the tabs
App/                       the app itself: its entry and the `northroom://` link it opens
UITests/                   the whole app against a running Northroom
scripts/                   the phone's drawing beside the computer's (compare-drawings.sh)
Northroom.xcodeproj        builds App and UITests; the rest is the Swift package
```

## Run it

Open `Northroom.xcodeproj` in Xcode, choose a simulator or your phone, and run. On a phone, set
your team under Signing & Capabilities first.

The simulator has no camera. Pair it by opening the pairing link instead:

```bash
xcrun simctl openurl booted '<northroom://pair?… link>'
```

## Home

The app opens on the computer's Home: the pages pinned there, live, one under another
([docs/widgets.md](../../docs/widgets.md), _On your phone_). A link in one opens its file here, or a
website in that site's app. Pin and arrange them on the computer.

Each page of Home after the first has a tab (`Tabs.swift`). Edit Tabs, at the end of Home, names,
moves, removes and adds tabs (`TabsEditor.swift`). What they are is in `Phone tabs.json` at the top of
the drive, which the phone follows and writes (`TabsFile.swift`).

## Start a conversation

Pair with an updated computer. Tap Compose in Inbox to choose the agent and how to start.
The Inbox menu holds Settings (default agent, custom command, clearing the inbox and forgetting
the computer) and New Terminal. Clearing a row leaves the computer's session running.

- **Live session** opens work in the drive or a top-level folder. With the desktop bridge,
  Claude Code, Codex, Antigravity, OpenCode, Gemini and Grok can continue the same conversation
  on both devices. Cursor, custom commands and computers without the bridge use a terminal.
  Session options opens the terminal from a conversation.
- **Quick chat** runs the program once per turn at the top of the drive. Follow-ups keep the
  built-in agent selected when the chat started. Custom commands use the current setting.
  Answers are saved under `Chats/` on the computer. A short chat ID distinguishes similar filenames.

Tap Attach to reference drive files or pick photos and local files. The camera appears on
supported devices. Use keyboard dictation for voice input. On send, the computer copies phone
files to the top of the drive. Copies remain there even if the agent fails. Each message can
include eight files, each phone upload up to 20 MiB. Agents can read the referenced files.
Long-press a file in Files to ask about it or open it to share a copy. For text, pages and tables
the phone remembers your place in memory while paired.

A notice opens the session. What the agent asks is answered there, or on its card in the inbox,
with every choice it gives (allow once, always allow, reject, or its own words for them) after
reading what it would do, and its questions one at a time, as on the computer. A request whose
details are cut short, or that an agent the session's agent started asks, can only be cancelled
here. A program in a terminal that waits for a password is typed into in a password field, never
answered with Enter or Escape. A computer from before offers a grant for this once and a rejection.

### How quick chats continue

| Command                                                 | How a chat continues                                                                |
| ------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| `claude`, `grok`                                        | Each program starts its own session with the chat ID and resumes it on later turns. |
| `codex`, `opencode`                                     | The phone uses `codex exec` or `opencode run`.                                      |
| `gemini`, `agy`, `antigravity`, `agent`, `cursor-agent` | The phone uses print mode with `-p`.                                                |

For programs without a phone-selected session ID, each prompt can include up to 4 KiB of
recent complete exchanges from this chat with the same program. A failure or change of program
ends that history. A file chat includes its path. The paired computer saves questions and replies
under `Chats/`. Existing custom commands, including paths and commands with flags, still need to
accept Claude-style `-p`, `--session-id` and `--resume` arguments.

Check the program's sign-in, model, workspace trust and permissions in a terminal first. The phone
uses those settings. [Codex](https://developers.openai.com/codex/noninteractive/) expects the drive
to be inside a Git repository. A chat cannot display an interactive permission request. Use a live session
for work that needs one. The phone waits for one terminal to start before requesting another.
After 20 seconds without a start reply it reconnects and discards the pending command.

## Check a running Northroom

Choose Northroom > Connect Device…, read the QR code's link with any QR reader, then:

```bash
swift build
.build/debug/phone-link-check '<northroom://pair?… link>' /tmp/phone.key
```

The first run pairs with the link's code and lists the sessions. A second run with the same key
file is let in by its key alone. A run without the key file is turned away, since the code works
once.

Arguments after the key file change files, each one argument with `|` between its parts, and
print what the computer answered:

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

The UI tests need a running Northroom showing Connect Device…. Without the link they are skipped.
Use a fresh pairing link and an isolated workspace for each test. `MobileBridgeTests` also needs
`TEST_RUNNER_NR_STAND_IN=1`, the local Claude test double from the native provider check, and a
`readme.md` headed "Work notes". It sends messages and exercises two permission choices.
`AskedTests` needs the same: it picks the lasting choice of a request and answers two questions.
Never enable that flag with a real agent. `PhotoTests` requires the same stand-in and
`TEST_RUNNER_NR_SAMPLE_LIBRARY=1` on a disposable simulator. Seed its library with a sample
PNG using `xcrun simctl addmedia`. This test sends the first image to the scratch drive.
`ChangeTests` changes files, so give it a Northroom whose drive is a copy of the sample files
(`NR_WORKSPACE`), never the drive you work in. `TEST_RUNNER_NR_TOUCH=0.3,0.228` is where it
touches the document's page, as shares of the screen. `NativeViewsTests` needs the same: it
types in `Documents/Launch plan.md` as it is laid out and takes three steps back, shows a table of
delimited text and an SVG as their source, changes a cell three times and takes the three back,
and shows a terminal's colours. `ColoursChartsModelsTests` needs the same, with
`Documents/Code notes.md`, a page with code blocks, beside the sample files: it shows a source
file, a page's code and, with `TEST_RUNNER_NR_STAND_IN=1`, the stand-in's code in a conversation
in their colours, and a workbook's charts over its cells from `Spreadsheets/Charts.xlsx` (one
with charts, such as `core/tests/fixtures/charts/xlsxwriter.xlsx`), and last turns `3D/Mug and saucer.glb` by a drag;
`testAModelIsTurnedByADrag` turns it alone. `ProgramNoticeTests` also needs
`TEST_RUNNER_NR_PROGRAM=http://127.0.0.1:<port>/`, where
`bun scripts/program-notice.ts <that Northroom's data folder> --serve <port>` runs: it sends
notices of each level through Apple's test service and rings an alarm with the app closed.
`TabsTests` needs a Home of two pages. `TEST_RUNNER_NR_TAB` is the title of the second page's tab, and
`TEST_RUNNER_NR_TAB_FILE=<folder>|<file>` is a page to give a tab, and `TEST_RUNNER_NR_DRIVE` the path
of its drive. It renames, moves, removes and adds tabs, then writes `Phone tabs.json` there as an
agent does and sees the open app follow. Use a scratch drive: it deletes that file at the end.

```bash
TEST_RUNNER_NR_PAIR_LINK='<northroom://pair?… link>' xcodebuild test \
  -project Northroom.xcodeproj -scheme Northroom \
  -destination 'platform=iOS Simulator,name=iPhone 17'
```

## Compare the phone's drawing with the computer's

A change to how a kind of file draws or is changed on the computer ships with the phone's view
in the same commit (AGENTS.md, The phone's views). To see the two side by side, with the app
built (`scripts/snapshot-app.sh` copies it aside) and the phone app built for testing:

```bash
xcodebuild build-for-testing -project Northroom.xcodeproj -scheme Northroom \
  -destination 'id=<simulator>' -derivedDataPath /tmp/phone-dd
bun ../native/scripts/sample-files.ts /tmp/samples
NR_DERIVED_DATA=/tmp/phone-dd scripts/compare-drawings.sh <Northroom> <simulator> /tmp/samples Documents
```

It prints the sheet's path, and fails listing the files the phone shows no view for. Leave out the
folder names to draw every sample file.
