import XCTest
import notify

/// Opens the pairing `link` on the phone, as the camera does. A phone that is paired already asks
/// before it leaves its computer, and is told to.
@MainActor func pair(with link: URL, in app: XCUIApplication) {
    XCUIDevice.shared.system.open(link)
    let open = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
    if open.waitForExistence(timeout: 5) { open.tap() }
    let connect = app.alerts.buttons["Connect"]
    if connect.waitForExistence(timeout: 2) { connect.tap() }
}

/// The whole app against a running Northroom: pair, open a session, answer it.
///
/// Needs a computer showing Connect Device…. Pass its pairing link as `TEST_RUNNER_NR_PAIR_LINK`
/// to `xcodebuild test`; without it the test is skipped. It starts a session when none runs.
final class PairAndAnswerTests: XCTestCase {
    @MainActor
    func testPairingOpensASessionAndTypesIntoIt() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"],
            let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "echo asked:", "-unlocked", "YES"]
        app.launch()
        keep("1 scan")

        pair(with: url, in: app)

        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
        barTab("Files", in: app).tap()
        XCTAssertTrue(app.cells.firstMatch.waitForExistence(timeout: 10), "the drive is listed")
        keep("2 files")
        // Opens the first page or file listed, when the top of the drive has one.
        let file = app.cells.containing(.image, identifier: "doc.text").firstMatch
        if file.exists {
            file.tap()
            sleep(3)
            keep("2 file open")
            app.navigationBars.buttons.firstMatch.tap()
        }
        openFiles(in: app)
        barTab("Inbox", in: app).tap()

        // Opens a session that is running, or starts one.
        let session = app.cells.firstMatch
        if session.waitForExistence(timeout: 5) {
            keep("2 sessions")
            session.tap()
        } else {
            startTerminal(in: app)
        }

        let terminal = app.otherElements["Terminal"]
        XCTAssertTrue(terminal.waitForExistence(timeout: 10))
        sleep(3)
        keep("3 session")
        terminal.tap()
        app.typeText("echo typed on the phone\n")
        sleep(3)
        keep("4 answered")
    }

    /// Opens each file `NR_OPEN_FILES` names (paths from the top of the drive, `;` between
    /// them) and keeps a picture of it.
    @MainActor
    private func openFiles(in app: XCUIApplication) {
        let wanted = ProcessInfo.processInfo.environment["NR_OPEN_FILES"] ?? ""
        for path in wanted.split(separator: ";") {
            let names = path.split(separator: "/").map(String.init)
            for name in names {
                let row = app.cells.staticTexts[name]
                XCTAssertTrue(row.waitForExistence(timeout: 10), "\(name) is listed")
                row.tap()
            }
            sleep(6)
            keep("file \(names.last ?? "")")
            for _ in names { app.navigationBars.buttons.firstMatch.tap() }
        }
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// The inbox against a running Northroom: start a session and write to it, clear its row and bring
/// it back; nothing is on the way there but the pencil, and the app opens locked.
///
/// Needs a computer showing Connect Device…. Pass its pairing link as
/// `TEST_RUNNER_NR_PAIR_LINK`; without it the test is skipped. The agent is `echo asked:`, so
/// what is asked is only echoed.
final class InboxTests: XCTestCase {
    @MainActor
    func testTheInboxHoldsSessionsAndNothingElse() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"],
            let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "echo asked:", "-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)

        openInbox(in: app)
        let pencil = app.buttons["Compose"]
        XCTAssertTrue(pencil.waitForExistence(timeout: 5), "the inbox has a pencil")
        XCTAssertEqual(app.navigationBars["Inbox"].buttons.count, 1, "and only that")
        keep("1 empty inbox")

        let message = app.descendants(matching: .any)["Message"]
        pencil.tap()
        XCTAssertTrue(message.waitForExistence(timeout: 5))
        message.tap()
        app.typeText("build the thing")
        app.buttons["Send"].tap()
        // The row's line is what the session came to, then what was asked.
        let started = app.staticTexts.containing(
            NSPredicate(format: "label CONTAINS 'build the thing'")
        ).firstMatch
        XCTAssertTrue(started.waitForExistence(timeout: 15), "the asked session has a row")
        started.tap()
        let terminal = app.otherElements["Terminal"]
        XCTAssertTrue(terminal.waitForExistence(timeout: 15), "the session opens from its row")
        sleep(3)
        keep("6 session")
        app.navigationBars.buttons.firstMatch.tap()

        XCTAssertTrue(pencil.waitForExistence(timeout: 5))
        keep("6 inbox")
        started.swipeLeft()
        let clear = app.buttons["Clear"].firstMatch
        if clear.waitForExistence(timeout: 2) { clear.tap() }
        XCTAssertTrue(started.waitForNonExistence(timeout: 5))
        let list = app.collectionViews.firstMatch
        list.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2))
            .press(forDuration: 0.05, thenDragTo: list.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)))
        XCTAssertTrue(app.cells.firstMatch.waitForExistence(timeout: 5), "pulled down, it is back")
        keep("7 back again")

        // Opened as the owner opens it, with nothing passed: locked until the system has
        // seen who holds the phone.
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertFalse(barTab("Inbox", in: app).waitForExistence(timeout: 6), "it opens locked")
        sleep(1)
        keep("8 locked")
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// Goes to the inbox once the phone has paired, which opens on Home.
@MainActor
func openInbox(in app: XCUIApplication) {
    let inbox = barTab("Inbox", in: app)
    XCTAssertTrue(inbox.waitForExistence(timeout: 30), "it paired")
    inbox.tap()
}

/// Starts a terminal from the inbox and opens it. The app was launched with an `-agent` that is no
/// agent, whose command is typed into a terminal.
@MainActor
func startTerminal(in app: XCUIApplication) {
    app.buttons["Compose"].tap()
    let message = app.descendants(matching: .any)["Message"]
    XCTAssertTrue(message.waitForExistence(timeout: 5))
    message.tap()
    app.typeText("hello")
    app.buttons["Send"].tap()
    let row = app.cells.firstMatch
    XCTAssertTrue(row.waitForExistence(timeout: 15), "the terminal has a row")
    row.tap()
}

/// Changing files from the phone against a running Northroom whose drive is a copy of the
/// sample files: a table's cell typed over and taken back, a document's words and a text file. A
/// file that was not changed has nothing over it but its name and the way back.
///
/// Needs a computer showing Connect Device…. Pass its pairing link as
/// `TEST_RUNNER_NR_PAIR_LINK`; without it the test is skipped.
final class ChangeTests: XCTestCase {
    @MainActor
    func testFilesAreChangedFromThePhone() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"],
            let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
        barTab("Files", in: app).tap()

        // A cell of delimited text is typed over, and the change taken back.
        show(["Spreadsheets", "Price list.csv"], in: app)
        let cell = app.staticTexts["cell 1 1"]
        XCTAssertTrue(cell.waitForExistence(timeout: 15), "the table's rows are shown")
        XCTAssertEqual(app.navigationBars.buttons.count, 1, "only the way back")
        cell.tap()
        let value = app.buttons["field 1"]
        XCTAssertTrue(value.waitForExistence(timeout: 10), "the row opens whole")
        keep("1 row open")
        value.tap()
        let field = app.textFields["type over"]
        XCTAssertTrue(field.waitForExistence(timeout: 10), "the cell is typed over in a field")
        XCTAssertEqual(field.value as? String, "Morning Tide", "the field holds what the cell says")
        keep("1 cell open")
        type("Evening Tide", over: field, in: app)
        XCTAssertTrue(wait(for: cell, toSay: "Evening Tide"), "the cell says what was typed")
        keep("2 cell changed")
        app.buttons["Undo"].tap()
        XCTAssertTrue(wait(for: cell, toSay: "Morning Tide"), "the change is taken back")
        XCTAssertTrue(app.buttons["Undo"].waitForNonExistence(timeout: 5), "with nothing left to undo")

        // One the computer can't take back, in a folder it may not write in, says why.
        if let drive = ProcessInfo.processInfo.environment["NR_DRIVE"] {
            cell.tap()
            value.tap()
            XCTAssertTrue(field.waitForExistence(timeout: 10))
            type("Evening Tide", over: field, in: app)
            XCTAssertTrue(wait(for: cell, toSay: "Evening Tide"), "the cell says what was typed")
            let folder = URL(filePath: drive).appending(path: "Spreadsheets").path
            try FileManager.default.setAttributes([.posixPermissions: 0o555], ofItemAtPath: folder)
            defer { try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: folder) }
            app.buttons["Undo"].tap()
            XCTAssertTrue(app.staticTexts["The file can't hold this here."].waitForExistence(timeout: 10), "it says why")
            XCTAssertEqual(cell.label, "Evening Tide")
            keep("2 not taken back")
            app.buttons["Close"].tap()
            XCTAssertTrue(app.staticTexts["The file can't hold this here."].waitForNonExistence(timeout: 5))
        }
        back(2, in: app)

        // A workbook's cell that a formula works out says why it is not typed over.
        show(["Spreadsheets", "Subscription model.xlsx"], in: app)
        XCTAssertTrue(app.staticTexts["cell 1 1"].waitForExistence(timeout: 15))
        sleep(1)
        keep("3 workbook")
        back(2, in: app)

        // A document's words are typed over where the page is touched.
        show(["Documents", "Wholesale letter.docx"], in: app)
        sleep(6)
        keep("4 document")
        let page = app.windows.firstMatch
        let touch = ProcessInfo.processInfo.environment["NR_TOUCH"]?.split(separator: ",")
            .compactMap { Double($0) }
        if let touch, touch.count == 2 {
            page.coordinate(withNormalizedOffset: CGVector(dx: touch[0], dy: touch[1])).tap()
            if field.waitForExistence(timeout: 10) {
                keep("5 words open")
                type("HARBOR COFFEE CO", over: field, in: app)
                sleep(4)
                keep("6 words changed")
            } else {
                keep("5 no words there")
            }
        }
        back(2, in: app)

        // A text file is typed in, and written a moment after.
        show(["Documents", "Cupping notes.txt"], in: app)
        let text = app.textViews["text"]
        XCTAssertTrue(text.waitForExistence(timeout: 15), "text is typed in where it is shown")
        text.tap()
        app.typeText("Typed on the phone. ")
        sleep(3)
        keep("7 text typed")
        back(2, in: app)
    }

    /// Opens the file the names lead to from the folder shown.
    @MainActor
    private func show(_ names: [String], in app: XCUIApplication) {
        for name in names {
            let row = app.cells.staticTexts[name]
            XCTAssertTrue(row.waitForExistence(timeout: 10), "\(name) is listed")
            row.tap()
        }
    }

    @MainActor
    private func back(_ times: Int, in app: XCUIApplication) {
        for _ in 0..<times { app.navigationBars.buttons.firstMatch.tap() }
    }

    /// Types `text` in place of what `field` holds, and sends it.
    @MainActor
    private func type(_ text: String, over field: XCUIElement, in app: XCUIApplication) {
        let held = (field.value as? String) ?? ""
        field.tap()
        app.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: held.count + 2))
        app.typeText(text + "\n")
    }

    @MainActor
    private func wait(for element: XCUIElement, toSay text: String) -> Bool {
        let says = NSPredicate(format: "label == %@", text)
        return XCTWaiter().wait(for: [expectation(for: says, evaluatedWith: element)], timeout: 15)
            == .completed
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// A notice while the app is away: a session that comes to need the person is told of, and a
/// tap on the notice opens that session.
///
/// Needs what `PairAndAnswerTests` needs, and a session that comes to need the person some time
/// after the phone has paired. The computer's notices must reach this simulator: a check hands
/// them to it with `simctl push` in the relay's place. A simulator runs no notification
/// extension for those, so the notice is shown still sealed, and the tap opens it in the app.
final class NoticeTests: XCTestCase {
    @MainActor
    func testASessionThatNeedsThePersonIsToldOfAndATapOpensIt() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"],
            let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES", "-notices", "YES"]
        app.launch()
        pair(with: url, in: app)
        let open = springboard.buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }
        let allow = springboard.buttons["Allow"]
        if allow.waitForExistence(timeout: 20) { allow.tap() }
        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
        // Time for Apple to give the phone its address and the computer to be told it.
        sleep(6)
        XCUIDevice.shared.press(.home)

        let words = NSPredicate(
            format: "label CONTAINS 'Needs you' OR label CONTAINS 'waiting on your computer'")
        let notice = springboard.descendants(matching: .any).matching(words).firstMatch
        XCTAssertTrue(notice.waitForExistence(timeout: 90), "the notice came")
        keep("1 notice")
        notice.tap()
        XCTAssertTrue(
            app.otherElements["Terminal"].waitForExistence(timeout: 20), "its session opened")
        sleep(3)
        keep("2 opened")
    }

    /// `NR_FILES_OVER=1` says that the drive's `.phone-tabs.json` has the inbox in the bar and Files
    /// not, so that Files opens over the tabs. The notice handed in names a session and says "Needs
    /// you".
    @MainActor
    func testATapOpensTheInboxInPlaceOfFiles() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link), given["NR_FILES_OVER"] == "1"
        else { throw XCTSkip("no pairing link given, or Files has a tab") }
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES", "-notices", "YES"]
        app.launch()
        pair(with: url, in: app)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let open = springboard.buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }
        let allow = springboard.buttons["Allow"]
        if allow.waitForExistence(timeout: 20) { allow.tap() }
        XCTAssertTrue(app.webViews.firstMatch.waitForExistence(timeout: 30), "it paired")
        let files = barTab("Files", in: app)
        for _ in 0..<12 where !(files.exists && files.isHittable) { app.swipeUp() }
        files.tap()
        XCTAssertTrue(app.buttons["Close"].waitForExistence(timeout: 5), "Files is over Home")
        XCUIDevice.shared.press(.home)
        let words = NSPredicate(format: "label CONTAINS 'Needs you'")
        let notice = springboard.descendants(matching: .any).matching(words).firstMatch
        XCTAssertTrue(notice.waitForExistence(timeout: 90), "the notice came")
        notice.tap()
        XCTAssertTrue(app.buttons["Close"].waitForNonExistence(timeout: 10), "Files is not over it")
        XCTAssertTrue(barTab("Inbox", in: app).isSelected, "the inbox is in front")
        keep("3 the inbox")
    }

    /// A sheet is open with words in it, and another over a sheet: what comes from outside is in front
    /// all the same, and the words are there when the person comes back to them. The notice handed in
    /// names a session and says "Needs you".
    @MainActor
    func testWhatComesFromOutsideIsInFrontOfAnOpenSheet() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link), given["NR_NOTICES"] == "1"
        else { throw XCTSkip("no pairing link given, or nobody hands in notices") }
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES", "-notices", "YES"]
        app.launch()
        pair(with: url, in: app)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let allow = springboard.buttons["Allow"]
        if allow.waitForExistence(timeout: 20) { allow.tap() }
        let inbox = barTab("Inbox", in: app)
        XCTAssertTrue(inbox.waitForExistence(timeout: 30), "it paired")
        inbox.tap()
        app.buttons["Compose"].tap()
        let message = app.descendants(matching: .any)["Message"]
        XCTAssertTrue(message.waitForExistence(timeout: 5))
        message.tap()
        app.typeText("half a thought")

        XCUIDevice.shared.press(.home)
        let words = NSPredicate(format: "label CONTAINS 'Needs you'")
        let notice = springboard.descendants(matching: .any).matching(words).firstMatch
        XCTAssertTrue(notice.waitForExistence(timeout: 90), "the notice came")
        notice.tap()
        let terminal = app.otherElements["Terminal"]
        XCTAssertTrue(terminal.waitForExistence(timeout: 10) && terminal.isHittable, "no sheet is over it")
        keep("4 the session in place of a sheet")
        let back = app.navigationBars.buttons.firstMatch
        XCTAssertTrue(back.waitForExistence(timeout: 5) && back.isHittable, "its session is open")
        back.tap()
        XCTAssertTrue(app.buttons["Compose"].waitForExistence(timeout: 5))
        app.buttons["Compose"].tap()
        XCTAssertTrue(message.waitForExistence(timeout: 5), "the sheet opens again")
        XCTAssertEqual(message.value as? String, "half a thought")

        // Another computer's link, with a sheet over that sheet.
        app.buttons["Attach"].tap()
        app.buttons["From drive"].tap()
        XCTAssertTrue(app.buttons["Cancel"].waitForExistence(timeout: 5), "the drive is open")
        let other = try XCTUnwrap(
            URL(string: "northroom://pair?key=\(String(repeating: "ab", count: 32))&code=code&name=Theirs"))
        XCUIDevice.shared.system.open(other)
        let open = springboard.buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }
        let asks = app.alerts["Connect to another computer?"]
        XCTAssertTrue(asks.waitForExistence(timeout: 10), "it asks over the tabs")
        keep("5 it asks")
        asks.buttons["Cancel"].tap()
        XCTAssertTrue(asks.waitForNonExistence(timeout: 5))
        app.buttons["Compose"].tap()
        XCTAssertTrue(message.waitForExistence(timeout: 5), "a sheet opens after it")
        app.buttons["Attach"].tap()
        app.buttons["From drive"].tap()
        XCTAssertTrue(app.buttons["Cancel"].waitForExistence(timeout: 5), "and one over it")
    }

    @MainActor
    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}

/// What a program sends, at each level: an important notice is shown, over the app too, and a
/// tap on it asks once whether notices may ring; an alarm then rings with the app closed, until
/// it is stopped; a quiet one is only in the list.
///
/// Needs what `PairAndAnswerTests` needs, and as `TEST_RUNNER_NR_PROGRAM` the address of
/// `scripts/program-notice.ts --serve`, reading the data of the Northroom it pairs with. The
/// notices go through the relay and Apple's test service, since `simctl push` runs no extension.
final class ProgramNoticeTests: XCTestCase {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    @MainActor
    func testANoticeIsAsLoudAsTheProgramSays() async throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link),
            let program = given["NR_PROGRAM"]
        else { throw XCTSkip("no pairing link or program given") }
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES", "-notices", "YES"]
        app.launch()
        pair(with: url, in: app)
        let open = springboard.buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }
        let allow = springboard.buttons["Allow"]
        if allow.waitForExistence(timeout: 20) { allow.tap() }
        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
        // Time for Apple to give the phone its address and the computer to be told it.
        try await Task.sleep(for: .seconds(6))

        try await send(program, "important", "Bought NVDA")
        XCTAssertTrue(shown("Bought NVDA").waitForExistence(timeout: 30), "shown over the app")
        keep("1 important, over the app")
        XCUIDevice.shared.press(.home)

        try await send(program, "important", "Sold NVDA")
        XCTAssertTrue(shown("Sold NVDA").waitForExistence(timeout: 30), "shown over another app")
        shown("Sold NVDA").tap()
        // Asked once: a simulator keeps the answer, even when the app is removed.
        if allow.waitForExistence(timeout: 8) {
            keep("2 may it ring")
            allow.tap()
        }
        app.terminate()

        try await send(program, "alarm", "Down 5%, unprotected")
        // The alarm's own button: the notice's words have no "Stop" in them.
        let stop = springboard.buttons["Stop"]
        XCTAssertTrue(stop.waitForExistence(timeout: 30), "it rings with the app closed")
        keep("3 alarm")
        stop.tap()

        try await send(program, "quiet", "Day summary")
        XCTAssertFalse(shown("Day summary").waitForExistence(timeout: 8), "a quiet one pops up")
        let top = springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.0))
        top.press(
            forDuration: 0.1,
            thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.8)))
        XCTAssertTrue(shown("Day summary").waitForExistence(timeout: 10), "it is in the list")
        keep("4 the list")
    }

    @MainActor
    private func shown(_ title: String) -> XCUIElement {
        springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS %@", title)).firstMatch
    }

    @MainActor
    private func send(_ program: String, _ level: String, _ title: String) async throws {
        var address = try XCTUnwrap(URLComponents(string: program))
        address.queryItems = [
            URLQueryItem(name: "level", value: level), URLQueryItem(name: "title", value: title),
            URLQueryItem(name: "body", value: "A check of the phone's notices."),
        ]
        let (said, _) = try await URLSession.shared.data(from: try XCTUnwrap(address.url))
        XCTAssertEqual(String(decoding: said, as: UTF8.self), #"200 {"ok":true}"#)
    }

    @MainActor
    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}

/// A session whose agent keeps a history shows as a conversation, with its terminal a button
/// away.
///
/// Needs what `PairAndAnswerTests` needs, and as `TEST_RUNNER_NR_AGENT_COMMAND` a command that
/// runs in a terminal as an agent whose history the computer can read.
final class ConversationTests: XCTestCase {
    @MainActor
    func testASessionWithAHistoryShowsAsAConversation() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link),
            let command = given["NR_AGENT_COMMAND"]
        else { throw XCTSkip("no pairing link or agent command given") }
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "echo asked:", "-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        openInbox(in: app)

        // A new terminal has nothing said in it yet: it shows as a terminal.
        startTerminal(in: app)
        let terminal = app.otherElements["Terminal"]
        XCTAssertTrue(terminal.waitForExistence(timeout: 10), "a session with no history is a terminal")
        terminal.tap()
        app.typeText(command + "\n")
        sleep(4)
        keep("1 terminal")

        // Opened again with its agent running, it shows what was said.
        app.navigationBars.buttons.firstMatch.tap()
        let session = app.cells.firstMatch
        XCTAssertTrue(session.waitForExistence(timeout: 10))
        session.tap()
        // Each run of steps is one line; the last is the one before the agent's last words.
        let steps = app.buttons.matching(identifier: "Steps").firstMatch
        XCTAssertTrue(steps.waitForExistence(timeout: 10), "its history shows as a conversation")
        sleep(1)
        keep("2 conversation")
        let lines = app.buttons.matching(identifier: "Steps")
        lines.element(boundBy: lines.count - 1).tap()
        sleep(1)
        keep("3 steps")

        // What is written under the conversation is typed into the session itself.
        let field = app.textFields["Message"].exists ? app.textFields["Message"] : app.textViews["Message"]
        field.tap()
        app.typeText("Groceries for all three")
        keep("5 writing")
        app.buttons["Send"].tap()
        XCTAssertTrue(
            app.staticTexts["Groceries for all three"].waitForExistence(timeout: 10), "it is said there")
        keep("6 typed")
    }

    @MainActor
    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}

/// Only run against the scratch agent from the bridge example. This fixture
/// simulates permission requests without performing the operation.
final class MobileBridgeTests: XCTestCase {
    @MainActor
    func testPhoneAndComputerShareOneConversation() throws {
        let env = ProcessInfo.processInfo.environment
        guard env["NR_STAND_IN"] == "1", let link = env["NR_PAIR_LINK"], let url = URL(string: link)
        else { throw XCTSkip("needs an isolated stand-in-agent desktop") }
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "claude", "-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        openInbox(in: app)
        let compose = app.buttons["Compose"]
        XCTAssertTrue(compose.waitForExistence(timeout: 5))
        keep("1 inbox")
        compose.tap()
        let field = app.descendants(matching: .any)["Message"]
        XCTAssertTrue(field.waitForExistence(timeout: 8))
        keep("2 compose")
        app.buttons["Agent, Claude Code"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Codex"].waitForExistence(timeout: 5))
        keep("2 providers")
        app.buttons["Claude Code"].tap()
        app.buttons["Attach"].tap()
        app.buttons["From drive"].tap()
        let file = app.staticTexts["readme"]
        XCTAssertTrue(file.waitForExistence(timeout: 10))
        file.tap()
        field.tap()
        app.typeText("Open readme.md")
        keep("3 attachment")
        app.buttons["Send"].tap()
        let reply = app.staticTexts.containing(NSPredicate(format: "label CONTAINS '1 links'")).firstMatch
        XCTAssertTrue(reply.waitForExistence(timeout: 32))
        keep("4 reply")
        let output = app.buttons["Open readme.md"]
        XCTAssertTrue(output.waitForExistence(timeout: 8))
        output.tap()
        let heading = app.textViews.matching(NSPredicate(format: "value == 'Work notes'")).firstMatch
        XCTAssertTrue(heading.waitForExistence(timeout: 10))
        keep("4 file")
        app.buttons["Close"].firstMatch.tap()
        // The stand-in's own choices, as the computer lists them.
        for (decision, expected) in [("Deny", "Left alone."), ("Allow", "Deleted.")] {
            field.tap()
            app.typeText("ask")
            app.buttons["Send"].tap()
            let review = app.buttons["Review request"].firstMatch
            XCTAssertTrue(review.waitForExistence(timeout: 15))
            review.tap()
            let action = app.buttons[decision]
            XCTAssertTrue(action.waitForExistence(timeout: 5))
            keep(decision == "Deny" ? "5 review" : "6 allow")
            action.tap()
            XCTAssertTrue(app.staticTexts[expected].waitForExistence(timeout: 10))
        }
        keep("7 resolved")
        // While it works Send's place holds Stop, which ends the turn; its bar has only the way back.
        field.tap()
        app.typeText("slow")
        app.buttons["Send"].doubleTap()
        let stop = app.buttons["Stop"]
        XCTAssertTrue(stop.waitForExistence(timeout: 10), "a turn at work can be stopped")
        sleep(1)
        XCTAssertTrue(stop.isEnabled, "but not by the second of two presses on Send")
        XCTAssertEqual(app.navigationBars.buttons.count, 1)
        keep("7 working")
        stop.tap()
        XCTAssertTrue(stop.waitForNonExistence(timeout: 10), "and it is")
        XCTAssertTrue(app.descendants(matching: .any)["Working"].waitForNonExistence(timeout: 5))
        keep("7 stopped")
        app.navigationBars.buttons.firstMatch.tap()
        // The tab counts what waits in its value: nothing, as all of it was watched here.
        XCTAssertEqual(barTab("Inbox", in: app).value as? String ?? "", "")
        keep("7 inbox")
        barTab("Files", in: app).tap()
        XCTAssertTrue(file.waitForExistence(timeout: 10))
        file.press(forDuration: 0.8)
        app.buttons["Ask about this"].tap()
        XCTAssertTrue(app.buttons["Remove readme.md"].waitForExistence(timeout: 5))
        keep("8 file question")
    }

    @MainActor private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}

/// What an agent asks, answered on the phone with any choice it gives and with its questions, as
/// on the computer. Only against the stand-in agent from the bridge's example: needs
/// `TEST_RUNNER_NR_STAND_IN=1` and the pairing link of a scratch Northroom whose `claude` is it.
final class AskedTests: XCTestCase {
    @MainActor
    func testEveryChoiceAndEveryQuestionIsAnsweredFromThePhone() throws {
        let env = ProcessInfo.processInfo.environment
        guard env["NR_STAND_IN"] == "1", let link = env["NR_PAIR_LINK"], let url = URL(string: link)
        else { throw XCTSkip("needs an isolated stand-in-agent desktop") }
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "claude", "-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        openInbox(in: app)
        let compose = app.buttons["Compose"]
        XCTAssertTrue(compose.waitForExistence(timeout: 5))
        compose.tap()
        let field = app.descendants(matching: .any)["Message"]
        XCTAssertTrue(field.waitForExistence(timeout: 8))
        field.tap()
        app.typeText("ask")
        app.buttons["Send"].tap()

        // Leave: what would be done is read first, then every choice the agent gives.
        let review = app.buttons["Review request"].firstMatch
        XCTAssertTrue(review.waitForExistence(timeout: 30))
        review.tap()
        for name in ["Allow", "Always allow", "Deny"] {
            XCTAssertTrue(app.buttons[name].waitForExistence(timeout: 5), "\(name) is offered")
        }
        sleep(1)
        keep("permission with all its choices")
        app.buttons["Always allow"].tap()
        app.buttons["Tap again to always allow"].tap()
        XCTAssertTrue(app.staticTexts["Deleted."].waitForExistence(timeout: 15), "the lasting leave was given")

        // Questions: one at a time, a touch for one answer, ticks and own words for any number.
        field.tap()
        app.typeText("question")
        app.buttons["Send"].tap()
        let ochre = app.buttons.containing(NSPredicate(format: "label BEGINSWITH 'Ochre'")).firstMatch
        XCTAssertTrue(ochre.waitForExistence(timeout: 30))
        XCTAssertTrue(app.staticTexts["1 of 2"].exists)
        sleep(1)
        keep("question with options")
        ochre.tap()
        XCTAssertTrue(app.staticTexts["2 of 2"].waitForExistence(timeout: 5))
        app.buttons.containing(NSPredicate(format: "label BEGINSWITH 'Hall'")).firstMatch.tap()
        app.buttons.containing(NSPredicate(format: "label BEGINSWITH 'Study'")).firstMatch.tap()
        let own = app.descendants(matching: .any)["Own answer"]
        own.tap()
        app.typeText("Attic")
        keep("question ticked")
        app.buttons["Done"].tap()
        let answered = app.staticTexts.containing(
            NSPredicate(format: "label CONTAINS 'question_1_custom'")
        ).firstMatch
        XCTAssertTrue(answered.waitForExistence(timeout: 15), "the agent got the answers")
        for part in [#""question_0":"Ochre""#, #""question_1":["Hall","Study"]"#, #""question_1_custom":"Attic""#] {
            XCTAssertTrue(answered.label.contains(part), "\(part) in \(answered.label)")
        }
        keep("questions answered")
    }

    @MainActor private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}

/// The pictures a person sent from the computer, on the phone. Needs what `PairAndAnswerTests` needs,
/// and as `TEST_RUNNER_NR_SENT_PICTURES` how many were sent in the scratch Northroom's one session.
final class SentPicturesTests: XCTestCase {
    @MainActor
    func testPicturesSentOnTheComputerShowAndOpen() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link),
            let count = given["NR_SENT_PICTURES"].flatMap(Int.init)
        else { throw XCTSkip("no pairing link or count of sent pictures given") }
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        openInbox(in: app)
        let session = app.cells.firstMatch
        XCTAssertTrue(session.waitForExistence(timeout: 10))
        session.tap()
        let sent = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Picture '"))
        XCTAssertTrue(sent.firstMatch.waitForExistence(timeout: 10), "what was sent shows")
        XCTAssertEqual(sent.count, count)
        let screen = app.windows.firstMatch.frame
        for picture in sent.allElementsBoundByIndex { XCTAssertTrue(screen.contains(picture.frame)) }
        sleep(2)
        keep("1 sent")
        sent.firstMatch.tap()
        let close = app.buttons["Close"]
        XCTAssertTrue(close.waitForExistence(timeout: 5), "a tap shows one large")
        sleep(1)
        keep("2 large")
        close.tap()
        XCTAssertTrue(close.waitForNonExistence(timeout: 5))
        keep("3 back")
    }

    @MainActor
    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}

#if targetEnvironment(simulator)
/// Run only in a disposable simulator with sample images and a stand-in desktop.
final class PhotoTests: XCTestCase {
    @MainActor
    func testAttachingASamplePhoto() throws {
        let env = ProcessInfo.processInfo.environment
        guard env["NR_STAND_IN"] == "1", env["NR_SAMPLE_LIBRARY"] == "1",
            let link = env["NR_PAIR_LINK"], let url = URL(string: link)
        else { throw XCTSkip("needs a disposable sample library and a stand-in agent") }
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "claude", "-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        openInbox(in: app)
        let compose = app.buttons["Compose"]
        XCTAssertTrue(compose.waitForExistence(timeout: 5))
        compose.tap()
        app.buttons["Attach"].tap()
        app.buttons["Photo library"].tap()
        let sample = app.images.matching(identifier: "PXGGridLayout-Info").firstMatch
        XCTAssertTrue(sample.waitForExistence(timeout: 10))
        // The system picker exposes the thumbnail's frame but no AX hit point.
        let frame = sample.frame
        app.coordinate(withNormalizedOffset: .zero).withOffset(
            CGVector(dx: frame.midX, dy: frame.midY)
        ).tap()
        let attached = app.buttons.containing(NSPredicate(format: "label BEGINSWITH 'Remove Photo.'")).firstMatch
        XCTAssertTrue(attached.waitForExistence(timeout: 10))
        app.descendants(matching: .any)["Message"].tap()
        app.typeText("Describe the picture")
        keep("1 photo")
        app.buttons["Send"].tap()
        let reply = app.staticTexts.containing(NSPredicate(format: "label CONTAINS '1 pictures'")).firstMatch
        XCTAssertTrue(reply.waitForExistence(timeout: 32))
        // It stands over the words, whose bubble does not name it, and a tap shows it large.
        let sent = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Picture '")).firstMatch
        XCTAssertTrue(sent.waitForExistence(timeout: 10))
        let words = app.staticTexts["Describe the picture"]
        XCTAssertTrue(words.exists)
        XCTAssertLessThan(sent.frame.maxY, words.frame.minY)
        XCTAssertLessThan(sent.frame.height, 201)
        sleep(2)
        keep("2 sent")
        sent.tap()
        XCTAssertTrue(app.buttons["Close"].waitForExistence(timeout: 5))
        sleep(2)
        keep("3 large")
        app.buttons["Close"].tap()
        XCTAssertTrue(sent.waitForExistence(timeout: 5))
        keep("4 back")
    }

    @MainActor private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
#endif

/// A live page against a running Northroom: an HTML file of the drive runs on the phone as on the
/// computer, and hears what changes there. Needs what `PairAndAnswerTests` needs, and as
/// `TEST_RUNNER_NR_LIVE_PAGE` the page's path from the top of the drive and as
/// `TEST_RUNNER_NR_LIVE_EXPECT` words the page shows only after the person running the check
/// changes, on the computer, what the page reads, such as a row of a database it asks.
final class LivePageTests: XCTestCase {
    @MainActor
    func testALivePageShowsWhatChangesOnTheComputer() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link),
            let page = given["NR_LIVE_PAGE"], let expected = given["NR_LIVE_EXPECT"]
        else { throw XCTSkip("no pairing link, page or words given") }
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)

        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
        barTab("Files", in: app).tap()
        for name in page.split(separator: "/").map(String.init) {
            let row = app.cells.staticTexts[name]
            XCTAssertTrue(row.waitForExistence(timeout: 10), "\(name) is listed")
            row.tap()
        }
        let words = app.webViews.staticTexts.containing(
            NSPredicate(format: "label CONTAINS %@", expected)
        ).firstMatch
        sleep(6)
        XCTAssertFalse(words.exists, "the page shows the change only once it is made")
        keep("1 live page")
        XCTAssertTrue(words.waitForExistence(timeout: 120), "the page hears of the change")
        keep("2 live page changed")
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// A pairing link that was used before, opened on a phone that has a computer: it says that the link no
/// longer works, and the phone keeps the computer it has.
///
/// Needs `TEST_RUNNER_NR_PAIR_LINK`.
final class UsedLinkTests: XCTestCase {
    @MainActor
    func testALinkUsedBeforeLeavesThePhoneWithItsComputer() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"], let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
        pair(with: url, in: app)
        let said = app.alerts.staticTexts.matching(NSPredicate(format: "label CONTAINS 'still paired with'")).firstMatch
        XCTAssertTrue(said.waitForExistence(timeout: 20), "it says that the link no longer works")
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = "used link"
        picture.lifetime = .keepAlways
        add(picture)
        app.alerts.buttons["OK"].tap()
        XCTAssertTrue(app.alerts.firstMatch.waitForNonExistence(timeout: 5))
        barTab("Files", in: app).tap()
        XCTAssertTrue(app.cells.firstMatch.waitForExistence(timeout: 10), "its computer answers")
    }
}

/// A page (Markdown) open on the phone while someone else writes to its file: it shows what they
/// wrote by itself, and what is being typed on the phone stays.
///
/// Needs `TEST_RUNNER_NR_PAIR_LINK`, and `TEST_RUNNER_NR_DRIVE`, the path of a scratch drive, where
/// the test makes `Shared page.md` and writes to it: in a simulator, which reaches its Mac's files.
final class SharedPageTests: XCTestCase {
    @MainActor
    func testAnOpenPageShowsWhatSomeoneElseWrites() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link), let drive = given["NR_DRIVE"]
        else { throw XCTSkip("no pairing link or drive given") }
        continueAfterFailure = false
        let file = URL(filePath: drive).appending(path: "Shared page.md")
        try "First line\n\nSecond line\n".write(to: file, atomically: true, encoding: .utf8)
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pairOnce(with: url, in: app)
        barTab("Files", in: app).tap()
        let row = app.cells.staticTexts["Shared page"]
        XCTAssertTrue(row.waitForExistence(timeout: 10), "the page is listed")
        row.tap()
        let first = words("First line", in: app)
        XCTAssertTrue(first.waitForExistence(timeout: 15), "the page is open")

        try "First line\n\nSecond line\n\nThird, by the agent\n"
            .write(to: file, atomically: true, encoding: .utf8)
        XCTAssertTrue(words("Third, by the agent", in: app).waitForExistence(timeout: 5))
        keep("shared 1 a line came")

        // The agent rewrites the very line that is being typed in, before the phone sent any of it.
        first.coordinate(withNormalizedOffset: CGVector(dx: 0.98, dy: 0.5)).tap()
        app.typeText(", typed here")
        try "First of all\n\nSecond line\n\nThird, by the agent\n"
            .write(to: file, atomically: true, encoding: .utf8)
        app.typeText(" and there")
        XCTAssertTrue(words("typed here and there", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(words("First of all", in: app).waitForExistence(timeout: 5), "both are kept")
        keep("shared 2 both wrote")
        let held = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(held.contains("typed here and there") && held.contains("First of all"), held)
    }

    /// A text file an agent rewrote while the app was away is shown as it is now, and what is typed then
    /// is added to the agent's work, not written over it. With `NR_RESTARTS`, a file whoever runs this
    /// waits for to start that Northroom again, the open file is still there after that.
    @MainActor
    func testATextFileRewrittenWhileAwayIsNotWrittenOver() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link), let drive = given["NR_DRIVE"]
        else { throw XCTSkip("no pairing link or drive given") }
        continueAfterFailure = false
        let file = URL(filePath: drive).appending(path: "Shared notes.txt")
        try "First line\n".write(to: file, atomically: true, encoding: .utf8)
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pairOnce(with: url, in: app)
        barTab("Files", in: app).tap()
        let row = app.cells.staticTexts["Shared notes.txt"]
        XCTAssertTrue(app.cells.firstMatch.waitForExistence(timeout: 10))
        // Clear of the bar, which takes a tap on a row under it.
        for _ in 0..<6 where !row.exists || row.frame.maxY > tabsBar(in: app).frame.minY { app.swipeUp() }
        row.tap()
        XCTAssertTrue(words("First line", in: app).waitForExistence(timeout: 15), "the file is open")

        XCUIDevice.shared.press(.home)
        sleep(2)
        try "The agent's work\n".write(to: file, atomically: true, encoding: .utf8)
        app.activate()
        let work = words("The agent's work", in: app)
        XCTAssertTrue(work.waitForExistence(timeout: 10), "it is read again")
        try type("and mine", in: work, of: app, to: file)
        keep("shared 3 both in a text file")

        guard let restarts = given["NR_RESTARTS"] else { return }
        try "now".write(toFile: restarts, atomically: true, encoding: .utf8)
        let end = Date().addingTimeInterval(60)
        while FileManager.default.fileExists(atPath: restarts), Date() < end { sleep(1) }
        // A link that was cut is known to be dead only after a while: what is typed goes once there is
        // another.
        try type("after a restart", in: work, of: app, to: file, within: 60)
        XCTAssertFalse(app.staticTexts["Can't read this file"].exists)
        keep("shared 4 after a restart")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(row.waitForExistence(timeout: 10), "its folder is there")
    }

    /// What is typed in a page the computer can no longer save stays on the phone, which says so.
    @MainActor
    func testAPageThatIsNotSavedSaysSo() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link), let drive = given["NR_DRIVE"]
        else { throw XCTSkip("no pairing link or drive given") }
        continueAfterFailure = false
        let folder = URL(filePath: drive).appending(path: "A locked folder")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try "First line\n".write(to: folder.appending(path: "Page.md"), atomically: true, encoding: .utf8)
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pairOnce(with: url, in: app)
        barTab("Files", in: app).tap()
        app.cells.staticTexts["A locked folder"].tap()
        app.cells.staticTexts["Page"].tap()
        let first = words("First line", in: app)
        XCTAssertTrue(first.waitForExistence(timeout: 15), "the page is open")
        // A save puts a new file in the old one's place, which this folder no longer lets it.
        try FileManager.default.setAttributes([.posixPermissions: 0o555], ofItemAtPath: folder.path)
        defer { try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: folder.path) }
        first.coordinate(withNormalizedOffset: CGVector(dx: 0.98, dy: 0.5)).tap()
        app.typeText(", typed here")
        let said = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'could not save this'")).firstMatch
        XCTAssertTrue(said.waitForExistence(timeout: 10), "it says so")
        XCTAssertTrue(words("typed here", in: app).exists, "what was typed is there")
        keep("shared 5 not saved")
    }

    /// Pairs, unless the test before did: a link works once.
    @MainActor
    private func pairOnce(with url: URL, in app: XCUIApplication) {
        if barTab("Files", in: app).waitForExistence(timeout: 4) { return }
        pair(with: url, in: app)
        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
    }

    /// Types `more` in `file`, open in `view`, and waits until it is saved beside what the agent wrote.
    @MainActor
    private func type(
        _ more: String, in view: XCUIElement, of app: XCUIApplication, to file: URL, within seconds: Double = 10
    ) throws {
        // Under the last line, which puts the caret at the end.
        view.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.4)).tap()
        app.typeText(more)
        let began = Date()
        while try !String(contentsOf: file, encoding: .utf8).contains(more), Date().timeIntervalSince(began) < seconds {
            usleep(100_000)
        }
        print("“\(more)” was in the file after \(Date().timeIntervalSince(began)) s")
        let now = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(now.contains("The agent's work") && now.contains(more), now)
        XCTAssertFalse(app.buttons["Reload"].exists, "nothing was refused")
    }

    /// The text view whose words hold `text`.
    @MainActor
    private func words(_ text: String, in app: XCUIApplication) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value CONTAINS %@", text)).firstMatch
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// The computer's Home on the phone, against a running Northroom with pages pinned: they run, one
/// opens a file of the drive and one a website when pressed, and one hears of a change made on
/// the computer.
///
/// Needs a computer showing Connect Device…. Pass its pairing link as `TEST_RUNNER_NR_PAIR_LINK`;
/// without it the test is skipped. `NR_HOME_FILE` is the label of a widget's button that opens a
/// file and the file's name, `NR_HOME_SITE` the label of one that opens a website, and
/// `NR_LIVE_EXPECT` the words a widget says once a database it asked is changed, which whoever
/// runs this does once the log names the picture "7 further down". `NR_PAGE_LINK` is a page at the
/// top of the drive, the label of its button that opens another file, and that file's name.
/// `NR_HOME_WORDS` is what each widget of Home says, from its top to its end. `NR_TALL_WIDGET` is the
/// name of a tab whose widget is taller than the phone, words at its top and words at its end.
final class HomeTests: XCTestCase {
    /// Home and a page in it never both wait for the finger: what the widget holds goes with its card,
    /// to its end and back.
    @MainActor
    func testATallWidgetScrollsWithHomeAlone() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link),
            let tall = given["NR_TALL_WIDGET"]?.split(separator: "|").map(String.init), tall.count == 3
        else { throw XCTSkip("no pairing link or tall widget given") }
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"]
        if allow.waitForExistence(timeout: 6) { allow.tap() }
        let tab = barTab(tall[0], in: app)
        XCTAssertTrue(tab.waitForExistence(timeout: 40), "the widget has its tab")
        tab.tap()
        let card = app.descendants(matching: .any).matching(identifier: "Widget").firstMatch
        let first = app.webViews.staticTexts[tall[1]].firstMatch
        let ends = app.webViews.staticTexts.matching(identifier: tall[2])
        XCTAssertTrue(first.waitForExistence(timeout: 40), "it runs")
        sleep(3)
        let last = ends.element(boundBy: ends.count - 1)
        keep("1 its top")

        let window = app.windows.firstMatch
        let low = window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7))
        let high = window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35))
        let within = first.frame.minY - card.frame.minY
        func goes(from: XCUICoordinate, to: XCUICoordinate, until there: () -> Bool) -> Int {
            for drag in 0..<20 {
                if there() { return drag }
                from.press(forDuration: 0.05, thenDragTo: to, withVelocity: 700, thenHoldForDuration: 0.1)
                sleep(1)
                XCTAssertEqual(
                    first.frame.minY - card.frame.minY, within, accuracy: 1,
                    "it scrolls inside: drag \(drag + 1), the card at \(card.frame.minY), \(card.frame.height) tall")
            }
            return 20
        }
        let end = window.frame.maxY - 90
        XCTAssertLessThan(goes(from: low, to: high) { last.exists && last.frame.maxY < end }, 20, "its end shows")
        keep("2 its end")
        XCTAssertLessThan(goes(from: high, to: low) { card.frame.minY > 0 }, 20, "and its top again")
        keep("3 its top again")
    }

    /// The computer runs eight pages at once for a phone. Home may hold more, and each in sight runs.
    @MainActor
    func testEveryWidgetInSightRuns() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link),
            let words = given["NR_HOME_WORDS"]?.split(separator: "|").map(String.init)
        else { throw XCTSkip("no pairing link or words given") }
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        XCTAssertTrue(app.webViews.staticTexts[words[0]].waitForExistence(timeout: 40), "Home runs")

        func eachRuns(_ words: [String], turn: () -> Void) {
            for word in words {
                let said = app.webViews.staticTexts[word]
                for _ in 0..<12 where !(said.exists && said.isHittable) {
                    turn()
                    _ = said.waitForExistence(timeout: 3)
                }
                XCTAssertTrue(said.isHittable, "\(word) runs")
            }
        }
        eachRuns(words) { app.swipeUp(velocity: .slow) }
        keep("1 the end")
        eachRuns(words.reversed()) { app.swipeDown(velocity: .slow) }
        keep("2 the top again")
    }

    @MainActor
    func testPinnedPagesRunOpenFilesAndHearOfChanges() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link),
            let file = given["NR_HOME_FILE"]?.split(separator: "|").map(String.init), file.count == 2
        else { throw XCTSkip("no pairing link or button given") }
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"]
        if allow.waitForExistence(timeout: 6) { allow.tap() }

        let button = app.webViews.buttons[file[0]]
        XCTAssertTrue(button.waitForExistence(timeout: 40), "it opens on Home, whose pages run")
        sleep(3)
        keep("1 home")
        button.tap()
        let title = (file[1] as NSString).deletingPathExtension
        XCTAssertTrue(app.navigationBars[title].waitForExistence(timeout: 3), "the file opens at once")
        XCTAssertTrue(app.webViews.staticTexts.firstMatch.waitForExistence(timeout: 15), "and shows")
        sleep(3)
        keep("2 file")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(button.waitForExistence(timeout: 5), "Home is as it was")

        if let site = given["NR_HOME_SITE"] {
            app.webViews.buttons[site].tap()
            let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
            XCTAssertTrue(safari.wait(for: .runningForeground, timeout: 15), "the site opens on the phone")
            sleep(4)
            keep("3 site")
            app.activate()
            XCTAssertTrue(button.waitForExistence(timeout: 20), "Home comes back")
            sleep(3)
            keep("4 home again")
        }
        for number in 5...7 {
            // What a swipe returns to is a screen at rest: one that lays itself out without end
            // makes it wait a minute.
            let began = Date()
            app.swipeUp(velocity: .slow)
            XCTAssertLessThan(Date().timeIntervalSince(began), 30, "Home comes to rest")
            sleep(2)
            keep("\(number) further down")
        }
        if let expected = given["NR_LIVE_EXPECT"] {
            let words = app.webViews.descendants(matching: .any).containing(
                NSPredicate(format: "label CONTAINS %@", expected)
            ).firstMatch
            XCTAssertTrue(words.waitForExistence(timeout: 150), "a widget hears of the change")
            sleep(1)
            keep("8 changed on the computer")
        }
        if let names = given["NR_PAGE_LINK"]?.split(separator: "|").map(String.init), names.count == 3 {
            barTab("Files", in: app).tap()
            let page = app.cells.staticTexts[names[0]]
            XCTAssertTrue(page.waitForExistence(timeout: 10), "the page is listed")
            page.tap()
            let link = app.webViews.buttons[names[1]]
            XCTAssertTrue(link.waitForExistence(timeout: 15), "the page runs")
            link.tap()
            let title = (names[2] as NSString).deletingPathExtension
            XCTAssertTrue(app.navigationBars[title].waitForExistence(timeout: 5), "its link opens")
            sleep(2)
            keep("9 opened from a page")
            app.navigationBars.buttons.firstMatch.tap()
            XCTAssertTrue(link.waitForExistence(timeout: 15), "the page is there again")
        }
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// The computer's theme on the phone, against a running Northroom whose theme changes while the
/// phone looks on: the painting comes, the mode chosen there holds, another theme takes its place,
/// and the last one is there at once when the app opens again.
///
/// Needs a computer showing Connect Device…. Pass its pairing link as `TEST_RUNNER_NR_PAIR_LINK`;
/// without it the test is skipped. `NR_SETTINGS` is the path of that computer's settings file, on
/// this Mac: the test writes over it.
final class ThemeTests: XCTestCase {
    @MainActor
    func testTheComputersThemeIsWornAndFollowed() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link),
            let settings = given["NR_SETTINGS"]
        else { throw XCTSkip("no pairing link or settings file given") }
        continueAfterFailure = false
        func choose(_ skin: String, _ mode: String) throws {
            try #"{"appearance":{"theme":"\#(mode)","skin":"\#(skin)"}}"#
                .write(toFile: settings, atomically: true, encoding: .utf8)
        }
        XCUIDevice.shared.appearance = .light
        try choose("", "light")
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        if system.buttons["Open"].waitForExistence(timeout: 5) { system.buttons["Open"].tap() }
        if system.buttons["Allow"].waitForExistence(timeout: 6) { system.buttons["Allow"].tap() }
        XCTAssertTrue(app.webViews.firstMatch.waitForExistence(timeout: 40), "it opens on Home")

        XCTAssertTrue(sees { $0.light > 0.75 }, "a plain light theme")
        sleep(3)
        keep("1 plain")
        let plain = Seen.now()
        try choose("ronin", "light")
        XCTAssertTrue(sees { $0.differs(from: plain) && $0.light > 0.5 }, "its painting comes")
        keep("2 a painting")
        try choose("ronin", "dark")
        XCTAssertTrue(sees { $0.light < 0.45 }, "dark there is dark here")
        sleep(1)
        keep("3 dark")
        let dark = Seen.now()
        try choose("spirit-forest", "dark")
        XCTAssertTrue(sees { $0.differs(from: dark) }, "another theme takes its place")
        sleep(1)
        keep("4 another")
        let last = Seen.now()

        app.terminate()
        app.launch()
        XCTAssertTrue(tabsBar(in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(sees(within: 5) { !$0.differs(from: last) }, "the last theme is there at once")
        keep("5 opened again")
        try choose("", "light")
        XCTAssertTrue(sees { !$0.differs(from: plain) }, "and goes")
        keep("6 plain again")
    }

    /// Whether the screen comes to be as `right` says.
    @MainActor
    private func sees(within seconds: TimeInterval = 20, _ right: (Seen) -> Bool) -> Bool {
        let end = Date().addingTimeInterval(seconds)
        while Date() < end {
            if right(Seen.now()) { return true }
            Thread.sleep(forTimeInterval: 0.3)
        }
        return false
    }

    /// The colours of the screen, too small to read what is on it.
    private struct Seen {
        var colors: [Double] = []

        @MainActor static func now() -> Seen {
            let (wide, tall) = (9, 18)
            var bytes = [UInt8](repeating: 0, count: wide * tall * 4)
            guard let screen = XCUIScreen.main.screenshot().image.cgImage,
                let small = CGContext(
                    data: &bytes, width: wide, height: tall, bitsPerComponent: 8,
                    bytesPerRow: wide * 4, space: CGColorSpaceCreateDeviceRGB(),
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
            else { return Seen() }
            small.interpolationQuality = .medium
            small.draw(screen, in: CGRect(x: 0, y: 0, width: wide, height: tall))
            return Seen(colors: bytes.enumerated().filter { $0.offset % 4 < 3 }.map { Double($0.element) / 255 })
        }

        /// How light it is, 0 to 1.
        var light: Double { colors.reduce(0, +) / Double(max(1, colors.count)) }

        /// Whether it is another picture, not the same one with something drifting over it.
        func differs(from other: Seen) -> Bool {
            let apart = zip(colors, other.colors).map { abs($0 - $1) }
            return apart.reduce(0, +) / Double(max(1, apart.count)) > 0.05
        }
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// The phone's bar, against a running Northroom whose Home has two pages: the second has a tab,
/// and the person names it, takes Files out, puts a file in and moves it, which the file of the
/// tabs then says. That file is then written on the computer, as an agent does, and the open app
/// follows it with nothing pressed; what it says stays when the app opens again.
///
/// Needs a computer showing Connect Device…. Pass its pairing link as `TEST_RUNNER_NR_PAIR_LINK`;
/// without it the test is skipped. `NR_TAB` is the name the second page's tab has by itself, and
/// `NR_TAB_FILE` a folder at the top of the drive and an HTML file in it. `NR_DRIVE` is the path of
/// the drive, on this Mac.
final class TabsTests: XCTestCase {
    @MainActor
    func testTheBarFollowsHomeAndIsChanged() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link), let page = given["NR_TAB"],
            let file = given["NR_TAB_FILE"]?.split(separator: "|").map(String.init), file.count == 2,
            let drive = given["NR_DRIVE"]
        else { throw XCTSkip("no pairing link, tab, file or drive given") }
        let tabs = URL(fileURLWithPath: drive).appendingPathComponent(".phone-tabs.json")
        let own = (file[1] as NSString).deletingPathExtension
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for name in ["Open", "Allow"] {
            let button = springboard.buttons[name]
            if button.waitForExistence(timeout: 6) { button.tap() }
        }

        let bar = tabsBar(in: app)
        XCTAssertTrue(barTab(page, in: app).waitForExistence(timeout: 40), "the second page has a tab")
        let widgets = app.webViews
        XCTAssertTrue(widgets.firstMatch.waitForExistence(timeout: 15), "Home's widgets run")
        sleep(3)
        keep("1 home")
        barTab(page, in: app).tap()
        XCTAssertTrue(widgets.staticTexts.firstMatch.waitForExistence(timeout: 15), "so do the page's")
        sleep(3)
        keep("2 the page")
        barTab("Home", in: app).tap()
        XCTAssertTrue(widgets.buttons.firstMatch.waitForExistence(timeout: 15), "Home's run again")
        sleep(2)
        keep("3 home again")

        openEditor(in: app)
        keep("4 settings")
        row(page, in: app).staticTexts[page].tap()
        let name = app.textFields["Name"]
        XCTAssertTrue(name.waitForExistence(timeout: 5), "a tab opens to be changed")
        name.tap()
        name.typeText("Markets")
        app.buttons["bolt"].tap()
        keep("5 its name and symbol")
        app.navigationBars.buttons["Settings"].tap()
        XCTAssertTrue(row("Markets", in: app).waitForExistence(timeout: 5), "it has its name")

        app.buttons["Remove Files"].tap()
        XCTAssertTrue(app.buttons["Add Files"].waitForExistence(timeout: 5), "Files can be put back")
        app.buttons["Add Choose a File…"].tap()
        for name in file {
            let row = app.staticTexts[name].firstMatch
            XCTAssertTrue(row.waitForExistence(timeout: 10), "\(name) is listed")
            row.tap()
        }
        let added = row(own, in: app)
        XCTAssertTrue(added.waitForExistence(timeout: 5), "the file is in the bar")
        let onto = row("Markets", in: app).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.1))
        added.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .press(forDuration: 1, thenDragTo: onto, withVelocity: .slow, thenHoldForDuration: 0.5)
        sleep(1)
        keep("6 changed")
        app.buttons["Done"].tap()

        shows(["Home", own, "Markets", "Inbox"], in: bar)
        let said = try String(contentsOf: tabs, encoding: .utf8)
        XCTAssertTrue(said.contains(#""name":"Markets""#) && said.contains(#""icon":"bolt""#), said)
        XCTAssertTrue(said.contains("\"\(file[0])/\(file[1])\""), said)
        barTab(own, in: app).tap()
        XCTAssertTrue(widgets.staticTexts.firstMatch.waitForExistence(timeout: 15), "the file runs in it")
        XCTAssertFalse(app.navigationBars.firstMatch.exists, "with no bar over it")
        XCTAssertTrue(bar.isHittable, "over the bar, which stays")
        sleep(2)
        keep("7 the file's tab")

        barTab("Home", in: app).tap()
        showFoot(in: app)
        app.buttons["Files"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts[file[0]].waitForExistence(timeout: 10), "Files opens over Home")
        keep("8 files")
        app.buttons["Close"].tap()

        // An agent writes the file on the computer, and hides the inbox, which stays. Nothing is
        // pressed here.
        let agents = said.replacingOccurrences(of: "\"Markets\"", with: "\"Money\"")
            .replacingOccurrences(of: #"{"show":"inbox"}"#, with: #"{"hidden":true,"show":"inbox"}"#)
            .replacingOccurrences(of: #"{"hidden":true,"show":"files"}"#, with: #"{"name":"All","show":"files"}"#)
        try agents.write(to: tabs, atomically: true, encoding: .utf8)
        let now = ["Home", own, "Money", "Inbox", "All"]
        shows(now, in: bar)
        keep("9 an agent changed it")
        // An agent may name a file before it has written it.
        let coming = URL(fileURLWithPath: drive).appendingPathComponent("\(file[0])/Coming.html")
        try agents.replacingOccurrences(of: "\(file[0])/\(file[1])", with: "\(file[0])/Coming.html")
            .write(to: tabs, atomically: true, encoding: .utf8)
        shows(["Home", "Coming", "Money", "Inbox", "All"], in: bar)
        barTab("Coming", in: app).tap()
        XCTAssertTrue(app.staticTexts["This file is gone"].waitForExistence(timeout: 10))
        try "<!doctype html><p>It came".write(to: coming, atomically: true, encoding: .utf8)
        XCTAssertTrue(widgets.staticTexts["It came"].waitForExistence(timeout: 10), "it shows once it is there")
        keep("9b a file that came")
        barTab("Home", in: app).tap()
        try agents.write(to: tabs, atomically: true, encoding: .utf8)
        try FileManager.default.removeItem(at: coming)
        shows(now, in: bar)
        // One it can't read changes nothing.
        try "{ \"tabs\": [".write(to: tabs, atomically: true, encoding: .utf8)
        openEditor(in: app)
        XCTAssertTrue(
            app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'mistake'")).firstMatch
                .waitForExistence(timeout: 5), "and the person is told")
        keep("10 a mistake in the file")
        try agents.write(to: tabs, atomically: true, encoding: .utf8)
        XCTAssertTrue(app.buttons["Remove Money"].wait(for: \.isEnabled, toEqual: true, timeout: 5))
        XCTAssertFalse(app.buttons["Remove Home"].exists || app.buttons["Remove Inbox"].exists, "these stay")
        app.buttons["Done"].tap()
        shows(now, in: bar)
        app.terminate()
        app.launch()
        shows(now, in: bar)
        sleep(4)
        shows(now, in: bar)
        // Without the file the bar follows Home alone.
        try FileManager.default.removeItem(at: tabs)
        XCTAssertTrue(barTab(page, in: app).waitForExistence(timeout: 5))
        keep("12 without the file")
    }

    /// The bar comes to hold these tabs, in this order.
    @MainActor
    private func shows(_ names: [String], in bar: XCUIElement) {
        // One look at all of it: it may change between two.
        func buttons(in part: any XCUIElementSnapshot) -> [String] {
            part.elementType == .button ? [part.label] : part.children.flatMap(buttons)
        }
        let until = Date().addingTimeInterval(20)
        var now: [String] = []
        repeat { now = (try? bar.snapshot()).map(buttons) ?? [] } while now != names && Date() < until
        XCTAssertEqual(now, names)
    }

    /// The row of the tab `name`.
    @MainActor
    private func row(_ name: String, in app: XCUIApplication) -> XCUIElement {
        app.cells.containing(.staticText, identifier: name).firstMatch
    }

    /// Scrolls Home to its end, where the bar is changed.
    @MainActor
    private func showFoot(in app: XCUIApplication) {
        let edit = app.buttons["Settings"]
        for _ in 0..<12 where !(edit.exists && edit.isHittable) { app.swipeUp() }
        XCTAssertTrue(edit.isHittable, "Home ends with the button that changes the bar")
    }

    @MainActor
    private func openEditor(in app: XCUIApplication) {
        showFoot(in: app)
        keep("3b the foot of Home")
        app.buttons["Settings"].tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// Leaves the app and comes back: covered until the owner's face is seen, then as it was left.
///
/// Needs `TEST_RUNNER_NR_PAIR_LINK`, and a simulator, whose face the test shows.
final class ComeBackTests: XCTestCase {
    #if targetEnvironment(simulator)
        @MainActor
        func testWhatWasOnScreenIsUnderTheLockAndStaysAsItWasLeft() throws {
            guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"], let url = URL(string: link)
            else { throw XCTSkip("no pairing link given") }
            continueAfterFailure = false
            face(enrolled: true)
            defer { face(enrolled: false) }
            let app = XCUIApplication()
            app.launch()
            XCUIDevice.shared.system.open(url)
            let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
            for name in ["Open", "Allow"] {
                let button = springboard.buttons[name]
                if button.waitForExistence(timeout: 6) { button.tap() }
            }
            let inbox = barTab("Inbox", in: app)
            XCTAssertTrue(inbox.waitForExistence(timeout: 40), "it paired")
            inbox.tap()
            app.buttons["Compose"].tap()
            let message = app.descendants(matching: .any)["Message"]
            XCTAssertTrue(message.waitForExistence(timeout: 5))
            message.tap()
            app.typeText("half a thought")

            XCUIDevice.shared.press(.home)
            sleep(2)
            app.activate()
            XCTAssertTrue(app.staticTexts["Northroom Is Locked"].waitForExistence(timeout: 5))
            sleep(1)
            XCTAssertFalse(message.exists, "nothing under the lock is read out")
            keep("1 locked over a sheet")
            // Another face opens nothing, and the owner can still show theirs after.
            show(face: false)
            let cancel = springboard.buttons["Cancel"].firstMatch
            XCTAssertTrue(cancel.waitForExistence(timeout: 5))
            XCTAssertFalse(message.exists)
            cancel.tap()
            let unlock = app.buttons["Unlock"]
            XCTAssertTrue(unlock.waitForExistence(timeout: 5))
            // After a no it asks when it is told to, not again and again: a face shown now opens nothing.
            sleep(2)
            show(face: true)
            sleep(2)
            XCTAssertFalse(message.exists, "nobody pressed Unlock")
            unlock.tap()
            sleep(1)
            show(face: true)
            XCTAssertTrue(message.waitForExistence(timeout: 5), "the sheet is still open")
            XCTAssertEqual(message.value as? String, "half a thought")
            keep("2 as it was left")
            message.tap()
            app.typeText(" more")
            // Where the touch puts the caret is the field's own business.
            let now = message.value as? String ?? ""
            XCTAssertTrue(now.contains("half a thought") && now.contains(" more"), now)
        }

        /// Whether the simulator's phone knows a face, as Features > Face ID > Enrolled sets it.
        private func face(enrolled: Bool) {
            let name = "com.apple.BiometricKit.enrollmentChanged"
            var token: Int32 = 0
            notify_register_check(name, &token)
            notify_set_state(token, enrolled ? 1 : 0)
            notify_post(name)
            notify_cancel(token)
        }

        private func show(face matches: Bool) {
            notify_post("com.apple.BiometricKit_Sim.pearl.\(matches ? "match" : "nomatch")")
        }

        @MainActor
        private func keep(_ name: String) {
            let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            picture.name = name
            picture.lifetime = .keepAlways
            add(picture)
        }
    #endif
}

/// A widget of Home held by a finger and moved, against a running Northroom: Home begins at the
/// top, a hold alone changes nothing, the widget stands where it was let go and in sight, the file of
/// the tabs says so, and the order an agent writes there shows with nothing pressed.
///
/// Needs a computer showing Connect Device…. Pass its pairing link as `TEST_RUNNER_NR_PAIR_LINK`;
/// without it the test is skipped. Its Home has three widgets or more, and `NR_DRIVE` is the path of its drive, on this Mac. The test deletes the file of the tabs.
final class MovingTests: XCTestCase {
    @MainActor
    func testAWidgetIsHeldAndMoved() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link), let drive = given["NR_DRIVE"]
        else { throw XCTSkip("no pairing link or drive given") }
        let file = URL(fileURLWithPath: drive).appendingPathComponent(".phone-tabs.json")
        try? FileManager.default.removeItem(at: file)
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for name in ["Open", "Allow"] {
            let button = springboard.buttons[name]
            if button.waitForExistence(timeout: 6) { button.tap() }
        }
        XCTAssertTrue(app.webViews.staticTexts.firstMatch.waitForExistence(timeout: 40), "Home's widgets run")
        sleep(4)
        keep("1 home")
        let window = app.windows.firstMatch
        let before = shown(in: app)
        XCTAssertGreaterThan(before.count, 2, "\(before)")
        let first = app.descendants(matching: .any).matching(identifier: "Widget")
            .matching(NSPredicate(format: "label == %@", before[0])).firstMatch
        XCTAssertLessThan(first.frame.minY, 80, "Home begins at the top")

        first.press(forDuration: 1.5)
        sleep(1)
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path), "a hold alone changes nothing")
        XCTAssertEqual(shown(in: app), before)

        // To the end, where it is seen to stand.
        let foot = window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.86))
        middle(of: first).press(forDuration: 0.8, thenDragTo: foot, withVelocity: 260, thenHoldForDuration: 1.5)
        sleep(2)
        keep("2 moved to the end")
        let moved = try order(in: file)
        XCTAssertEqual(moved.last, before[0], "\(moved)")
        XCTAssertEqual(shown(in: app).last, before[0])
        XCTAssertTrue(first.isHittable, "Home goes with it")

        // And back to the top, held by its middle.
        let head = window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.09))
        middle(of: first).press(forDuration: 0.8, thenDragTo: head, withVelocity: 260, thenHoldForDuration: 1)
        sleep(2)
        keep("3 back at the top")
        XCTAssertEqual(try order(in: file).first, before[0])
        XCTAssertEqual(shown(in: app).first, before[0])
        XCTAssertTrue(first.isHittable && first.frame.minY < 80, "Home is at its top again")

        // A finger that moves at once still scrolls.
        for _ in 1...3 {
            app.swipeUp()
            XCTAssertTrue(comes { first.frame.minY < 0 }, "Home scrolls")
            for _ in 1...2 { app.swipeDown() }
            XCTAssertTrue(comes { first.frame.minY > 0 }, "and back")
        }

        // An agent writes another order on the computer. Nothing is pressed here.
        var said = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        var tabs = try XCTUnwrap(said["tabs"] as? [[String: Any]])
        let home = try XCTUnwrap(tabs.firstIndex { $0["show"] as? String == "home" })
        let paths = try XCTUnwrap(tabs[home]["order"] as? [String])
        tabs[home]["order"] = Array(paths.reversed())
        said["tabs"] = tabs
        try JSONSerialization.data(withJSONObject: said).write(to: file, options: .atomic)
        let agents = Array(try order(in: file))
        XCTAssertTrue(comes { shown(in: app) == agents }, "the phone follows the file")
        keep("4 an agent's order")

        app.terminate()
        app.launch()
        XCTAssertTrue(app.webViews.staticTexts.firstMatch.waitForExistence(timeout: 40))
        sleep(3)
        XCTAssertEqual(shown(in: app).first, agents.first, "and it stays")
        try FileManager.default.removeItem(at: file)
    }

    /// Whether it comes to be so.
    @MainActor
    private func comes(_ so: () -> Bool) -> Bool {
        let until = Date().addingTimeInterval(8)
        while Date() < until {
            if so() { return true }
            usleep(200_000)
        }
        return false
    }

    @MainActor
    private func middle(of widget: XCUIElement) -> XCUICoordinate {
        widget.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    }

    /// Home's widgets from the top down, by name.
    @MainActor
    private func shown(in app: XCUIApplication) -> [String] {
        func pages(in part: any XCUIElementSnapshot) -> [(String, CGFloat)] {
            let own = part.identifier == "Widget" ? [(part.label, part.frame.minY)] : []
            return own + part.children.flatMap(pages)
        }
        let all = (try? app.snapshot()).map(pages) ?? []
        return all.sorted { $0.1 < $1.1 }.map(\.0)
    }

    /// Home's widgets in the order the file says, by name.
    @MainActor
    private func order(in file: URL) throws -> [String] {
        let said = try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any]
        let home = (said?["tabs"] as? [[String: Any]])?.first { $0["show"] as? String == "home" }
        return try XCTUnwrap(home?["order"] as? [String]).map {
            (($0 as NSString).lastPathComponent as NSString).deletingPathExtension
        }
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// The phone's own views of files against a running Northroom whose drive is a copy of the
/// sample files: a page typed in as it is laid out and its changes taken back three steps, a
/// table's cell changed three times and taken back three times, and a terminal's colours. Needs
/// what `ChangeTests` needs.
final class NativeViewsTests: XCTestCase {
    @MainActor
    func testFilesAreShownAndTypedInAsOnTheComputer() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"],
            let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "echo asked:", "-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
        barTab("Files", in: app).tap()

        typeInAPage(app)
        takeBackThreeChanges(app)
        terminalColours(app)
    }

    @MainActor
    private func typeInAPage(_ app: XCUIApplication) {
        show(["Documents", "Launch plan"], in: app)
        let intro = words("Harbor Monthly sends fresh coffee", in: app)
        XCTAssertTrue(intro.waitForExistence(timeout: 20), "the page is laid out as blocks")
        sleep(1)
        keep("page 1 before")
        intro.coordinate(withNormalizedOffset: CGVector(dx: 0.98, dy: 0.92)).tap()
        app.typeText(" Typed on the phone.")
        keep("page 2 typing")
        let card = words("Write the welcome card", in: app)
        XCTAssertTrue(card.exists, "a to-do's words are typed in")
        app.buttons["Hide Keyboard"].tap()
        for _ in 0..<6 where !card.isHittable { app.swipeUp() }
        card.coordinate(withNormalizedOffset: CGVector(dx: 0.98, dy: 0.5)).tap()
        app.typeText("\nOrder the stickers")
        sleep(2)
        app.buttons.matching(NSPredicate(format: "label == 'To-do'")).element(boundBy: 2).tap()
        sleep(4)
        keep("page 3 saved")
        for _ in 0..<3 {
            app.navigationBars.buttons["Undo"].tap()
            sleep(2)
        }
        keep("page 4 three steps back")
        back(2, in: app)
    }

    @MainActor
    private func takeBackThreeChanges(_ app: XCUIApplication) {
        show(["Spreadsheets", "Price list.csv"], in: app)
        let cell = app.staticTexts["cell 1 1"]
        XCTAssertTrue(cell.waitForExistence(timeout: 15))
        for name in ["Dawn Tide", "Noon Tide", "Dusk Tide"] {
            cell.tap()
            let value = app.buttons["field 1"]
            XCTAssertTrue(value.waitForExistence(timeout: 10), "the row opens whole")
            value.tap()
            let field = app.textFields["type over"]
            XCTAssertTrue(field.waitForExistence(timeout: 10))
            type(name, over: field, in: app)
            XCTAssertTrue(wait(for: cell, toSay: name), "the cell says \(name)")
        }
        keep("undo 1 three changes")
        for name in ["Noon Tide", "Dawn Tide", "Morning Tide"] {
            app.buttons["Undo"].tap()
            XCTAssertTrue(wait(for: cell, toSay: name), "taken back to \(name)")
        }
        keep("undo 2 three steps back")
        back(2, in: app)
    }

    @MainActor
    private func terminalColours(_ app: XCUIApplication) {
        barTab("Inbox", in: app).tap()
        startTerminal(in: app)
        let terminal = app.otherElements["Terminal"]
        XCTAssertTrue(terminal.waitForExistence(timeout: 15))
        sleep(2)
        terminal.tap()
        app.typeText(
            "clear; for n in 0 1 2 3 4 5 6 7; do printf '\\033[3%sm colour %s \\033[9%sm bright %s\\033[0m\\n' $n $n $n $n; done\n"
        )
        sleep(3)
        keep("terminal colours")
    }

    /// The text view whose words hold `text`.
    @MainActor
    private func words(_ text: String, in app: XCUIApplication) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value CONTAINS %@", text)).firstMatch
    }

    @MainActor
    private func show(_ names: [String], in app: XCUIApplication) {
        for name in names {
            let row = app.cells.staticTexts[name]
            XCTAssertTrue(row.waitForExistence(timeout: 10), "\(name) is listed")
            row.tap()
        }
    }

    @MainActor
    private func back(_ times: Int, in app: XCUIApplication) {
        for _ in 0..<times { app.navigationBars.buttons.firstMatch.tap() }
    }

    @MainActor
    private func type(_ text: String, over field: XCUIElement, in app: XCUIApplication) {
        let held = (field.value as? String) ?? ""
        field.tap()
        app.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: held.count + 2))
        app.typeText(text + "\n")
    }

    @MainActor
    private func wait(for element: XCUIElement, toSay text: String) -> Bool {
        let says = NSPredicate(format: "label == %@", text)
        return XCTWaiter().wait(for: [expectation(for: says, evaluatedWith: element)], timeout: 15)
            == .completed
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// Code in its colours, a workbook's charts and a 3D model turned, as the computer draws them.
/// Needs what `ChangeTests` needs, with `Documents/Code notes.md` (code blocks) and
/// `Spreadsheets/Charts.xlsx` (a workbook with charts) beside the sample files. With
/// `TEST_RUNNER_NR_STAND_IN=1` and a Northroom whose `claude` is the stand-in agent, it also asks
/// for the stand-in's answer of code.
final class ColoursChartsModelsTests: XCTestCase {
    @MainActor
    func testCodeChartsAndModelsAreDrawnAsOnTheComputer() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "claude", "-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
        barTab("Files", in: app).tap()

        show(["Code", "inventory.rs"], in: app)
        XCTAssertTrue(app.textViews["text"].waitForExistence(timeout: 20), "the source shows")
        sleep(3)
        keep("code-file")
        back(2, in: app)

        show(["Documents", "Code notes"], in: app)
        let code = app.textViews.containing(NSPredicate(format: "value CONTAINS 'roast_seconds'"))
        XCTAssertTrue(code.firstMatch.waitForExistence(timeout: 20), "the page's code shows")
        sleep(3)
        keep("code-page")
        back(2, in: app)

        show(["Spreadsheets", "Charts.xlsx"], in: app)
        XCTAssertTrue(app.otherElements["chart 0"].waitForExistence(timeout: 20), "a chart stands")
        // The workbook stands its charts beside its numbers: the first is brought to the left.
        let chart = app.otherElements["chart 0"]
        let from = app.coordinate(withNormalizedOffset: .zero).withOffset(
            CGVector(dx: min(chart.frame.minX, app.frame.width - 20), dy: app.frame.height * 0.6))
        let to = from.withOffset(CGVector(dx: -chart.frame.minX + 4, dy: 0))
        from.press(forDuration: 0.2, thenDragTo: to)
        sleep(4)
        keep("charts")
        back(2, in: app)

        turnAModel(app)
        if given["NR_STAND_IN"] == "1" { codeSaid(app) }
    }

    /// A model alone: its still, then turned by a drag.
    @MainActor
    func testAModelIsTurnedByADrag() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"],
            let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
        barTab("Files", in: app).tap()
        turnAModel(app)
    }

    @MainActor
    private func turnAModel(_ app: XCUIApplication) {
        show(["3D", "Mug and saucer.glb"], in: app)
        // Its still shows at once and stands until the model's first frame, drawn here, is up.
        let turning = app.otherElements["turning"]
        XCTAssertTrue(turning.waitForExistence(timeout: 40), "the model is drawn here")
        sleep(2)
        keep("model-before")
        turning.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5)).press(
            forDuration: 0.05,
            thenDragTo: turning.coordinate(withNormalizedOffset: CGVector(dx: 0.75, dy: 0.6)))
        sleep(2)
        keep("model-after")
        back(2, in: app)
    }

    /// The stand-in agent's answer of code, in a conversation.
    @MainActor
    private func codeSaid(_ app: XCUIApplication) {
        barTab("Inbox", in: app).tap()
        let compose = app.buttons["Compose"]
        XCTAssertTrue(compose.waitForExistence(timeout: 10))
        compose.tap()
        let field = app.descendants(matching: .any)["Message"]
        XCTAssertTrue(field.waitForExistence(timeout: 8))
        field.tap()
        app.typeText("Show me some code")
        app.buttons["Send"].tap()
        let code = app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'part_12'"))
            .firstMatch
        XCTAssertTrue(code.waitForExistence(timeout: 40), "the answer's code shows")
        sleep(3)
        keep("code-conversation")
    }

    /// Opens the file the names lead to.
    @MainActor
    private func show(_ names: [String], in app: XCUIApplication) {
        for name in names {
            let row = app.cells.staticTexts[name]
            XCTAssertTrue(row.waitForExistence(timeout: 15), "\(name) is listed")
            row.tap()
        }
    }

    @MainActor
    private func back(_ times: Int, in app: XCUIApplication) {
        for _ in 0..<times {
            app.navigationBars.buttons.element(boundBy: 0).tap()
            sleep(1)
        }
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

/// Each sample file as the phone draws it, for `scripts/compare-drawings.sh`, which lays them
/// beside the computer's: a picture of each, named by the file's place in the list, and a
/// failure for each file the phone shows no view for. Needs what `ChangeTests` needs, and as
/// `TEST_RUNNER_NR_DRAW_FILES` the files, as the phone's list names them from the top of the
/// drive, `;` between them.
final class DrawingTests: XCTestCase {
    /// What the phone says where it has no view of a file.
    private static let noView = [
        "No view for this kind yet", "Can't read this file", "This phone can't play this kind",
    ]

    @MainActor
    func testEverySampleFileIsDrawn() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link),
            let files = given["NR_DRAW_FILES"]
        else { throw XCTSkip("no pairing link or files given") }
        continueAfterFailure = true
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        pair(with: url, in: app)
        XCTAssertTrue(barTab("Files", in: app).waitForExistence(timeout: 30), "it paired")
        for (index, path) in files.split(separator: ";").enumerated() {
            // The top of the drive: back out of the file and its folders (a file hides the tab
            // bar), then a touch on the tab shown goes back to its top.
            let tab = barTab("Files", in: app)
            for _ in 0..<6 where !tab.exists { app.navigationBars.buttons.element(boundBy: 0).tap() }
            tab.tap()
            tab.tap()
            let names = path.split(separator: "/").map(String.init)
            guard show(names, in: app) else { continue }
            // Drawn once nothing is still on its way, or after a while.
            let waiting = app.activityIndicators.firstMatch
            for _ in 0..<20 where waiting.exists { usleep(500_000) }
            sleep(1)
            let none = DrawingTests.noView.first { app.staticTexts[$0].exists }
            keep((none == nil ? "phone-" : "missing-") + String(index + 1))
            XCTAssertNil(none, "\(path): \(none ?? "")")
        }
    }

    /// Opens the file the names lead to; false when one is not listed.
    @MainActor
    private func show(_ names: [String], in app: XCUIApplication) -> Bool {
        for name in names {
            let row = app.cells.staticTexts[name]
            guard row.waitForExistence(timeout: 15) else {
                XCTFail("\(name) is not listed")
                return false
            }
            row.tap()
        }
        return true
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
