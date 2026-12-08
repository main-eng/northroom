# Phone

The phone's side of the phone link (ADR-0016). The messages are in
[docs/phone-link.md](../../docs/phone-link.md).

```
Sources/PhoneLink/         reading a pairing link, the messages, the connection (no screens)
Sources/PhoneScreens/      the screens: scan, inbox, chat, sessions, one session, files
Sources/phone-link-check/  a device with no screen, for checking a running Northroom
Tests/PhoneLinkTests/      the link and the messages, read and written
Tests/PhoneScreensTests/   a page's Markdown read as blocks
App/                       the app itself: its entry and the `northroom://` link it opens
UITests/                   the whole app against a running Northroom
Northroom.xcodeproj        builds App and UITests; the rest is the Swift package
```

## Run it

Open `Northroom.xcodeproj` in Xcode, choose a simulator or your phone, and run. On a phone, set
your team under Signing & Capabilities first.

The simulator has no camera. Pair it by opening the pairing link instead:

```bash
xcrun simctl openurl booted '<northroom://pair?… link>'
```

## Check a running Northroom

Choose Northroom > Connect Phone…, read the QR code's link with any QR reader, then:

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

The forms are listed at the top of `Sources/phone-link-check/main.swift`.

## Tests

```bash
swift test
```

The end-to-end test needs a running Northroom showing Connect Phone…, with one session that is
working or needs you. Without the link it is skipped.
`ChangeTests` changes files, so give it a Northroom whose drive is a copy of the sample files
(`NR_WORKSPACE`), never the drive you work in. `TEST_RUNNER_NR_TOUCH=0.3,0.228` is where it
touches the document's page, as shares of the screen.

```bash
TEST_RUNNER_NR_PAIR_LINK='<northroom://pair?… link>' xcodebuild test \
  -project Northroom.xcodeproj -scheme Northroom \
  -destination 'platform=iOS Simulator,name=iPhone 17'
```
