import XCTest

/// The whole app against a running Northroom: pair, open a session, answer it.
///
/// Needs a computer showing Connect Device… with one session running. Pass its pairing link as
/// `TEST_RUNNER_NR_PAIR_LINK` to `xcodebuild test`; without it the test is skipped.
final class PairAndAnswerTests: XCTestCase {
    @MainActor
    func testPairingOpensASessionAndTypesIntoIt() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"],
            let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        keep("1 scan")

        XCUIDevice.shared.system.open(url)
        let open = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }

        XCTAssertTrue(app.buttons["Files"].waitForExistence(timeout: 30), "it paired")
        app.buttons["Files"].tap()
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
        app.buttons["Inbox"].tap()
        more(in: app).tap()
        app.buttons["All Sessions"].tap()

        // Opens a session that is running, or starts one.
        let session = app.cells.firstMatch
        if session.waitForExistence(timeout: 5) {
            keep("2 sessions")
            session.tap()
        } else {
            app.buttons["New Terminal"].tap()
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

/// The inbox against a running Northroom: follow a folder, open its newest file, chat with the
/// agent, start a session and write to it.
///
/// Needs a computer showing Connect Device…. Pass its pairing link as
/// `TEST_RUNNER_NR_PAIR_LINK`; without it the test is skipped. The agent is `echo asked:`, so
/// what is asked is only echoed.
final class InboxTests: XCTestCase {
    @MainActor
    func testTheInboxTellsOfAFollowedFolderAChatAndASession() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"],
            let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "echo asked:", "-unlocked", "YES"]
        app.launch()
        XCUIDevice.shared.system.open(url)
        let open = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }

        let pencil = app.buttons["New Chat"]
        XCTAssertTrue(pencil.waitForExistence(timeout: 30), "it paired, and the inbox is first")
        XCTAssertFalse(app.buttons["Sessions"].exists, "there is no sessions tab")
        keep("1 empty inbox")

        app.buttons["Files"].tap()
        let notes = app.cells.staticTexts["Notes"]
        XCTAssertTrue(notes.waitForExistence(timeout: 10), "the drive is listed")
        notes.tap()
        app.buttons["Follow"].tap()
        XCTAssertTrue(app.buttons["Unfollow"].waitForExistence(timeout: 3), "the folder is followed")
        app.buttons["Inbox"].tap()
        let plan = app.staticTexts["Plan"]
        XCTAssertTrue(plan.waitForExistence(timeout: 15), "its newest file has a row")
        plan.tap()
        let about = app.descendants(matching: .any)["Ask about this"]
        XCTAssertTrue(about.waitForExistence(timeout: 10), "the file opens with a field to ask of it")
        sleep(3)
        keep("2 file from the inbox")
        app.navigationBars.buttons.firstMatch.tap()

        pencil.tap()
        let message = app.descendants(matching: .any)["Message"]
        XCTAssertTrue(message.waitForExistence(timeout: 5), "the pencil opens a chat")
        keep("3 new chat")
        message.tap()
        app.typeText("say it's working")
        app.buttons["Send"].tap()
        let answered = app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'asked:'")).firstMatch
        XCTAssertTrue(answered.waitForExistence(timeout: 40), "the agent's answer comes as a message")
        keep("4 chat answered")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.staticTexts["say it's working"].waitForExistence(timeout: 5), "the chat has a row")
        sleep(1)
        keep("5 inbox")

        more(in: app).tap()
        let new = app.buttons["New Session"]
        XCTAssertTrue(new.waitForExistence(timeout: 5))
        print("NRTEST new session enabled:", new.isEnabled)
        new.tap()
        let ask = app.descendants(matching: .any)["Ask"]
        XCTAssertTrue(ask.waitForExistence(timeout: 5))
        ask.tap()
        app.typeText("build the thing")
        app.buttons["Start"].tap()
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

        more(in: app).tap()
        app.buttons["All Sessions"].tap()
        XCTAssertTrue(app.navigationBars["Sessions"].waitForExistence(timeout: 5))
        sleep(1)
        keep("7 all sessions")

        // Opened as the owner opens it, with nothing passed: locked until the system has
        // seen who holds the phone.
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertFalse(app.buttons["New Chat"].waitForExistence(timeout: 6), "it opens locked")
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

/// The inbox's menu of everything but a new chat: the last button of its bar.
@MainActor
func more(in app: XCUIApplication) -> XCUIElement {
    let buttons = app.navigationBars["Inbox"].buttons
    print("inbox bar buttons:", buttons.allElementsBoundByIndex.map(\.label))
    return buttons.element(boundBy: buttons.count - 1)
}

/// Changing files from the phone against a running Northroom whose drive is a copy of the
/// sample files: a table's cell typed over and taken back, a document's words, a text file,
/// a picture's turn and what a sound says of itself.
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
        XCUIDevice.shared.system.open(url)
        let open = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }
        XCTAssertTrue(app.buttons["Files"].waitForExistence(timeout: 30), "it paired")
        app.buttons["Files"].tap()

        // A cell of delimited text is typed over, and the change taken back.
        show(["Spreadsheets", "Price list.csv"], in: app)
        let cell = app.staticTexts["cell 1 1"]
        XCTAssertTrue(cell.waitForExistence(timeout: 15), "the table's rows are shown")
        cell.tap()
        let field = app.textFields["type over"]
        XCTAssertTrue(field.waitForExistence(timeout: 10), "the cell is typed over in a field")
        XCTAssertEqual(field.value as? String, "Morning Tide", "the field holds what the cell says")
        keep("1 cell open")
        type("Evening Tide", over: field, in: app)
        XCTAssertTrue(wait(for: cell, toSay: "Evening Tide"), "the cell says what was typed")
        keep("2 cell changed")
        app.buttons["Undo"].tap()
        XCTAssertTrue(wait(for: cell, toSay: "Morning Tide"), "the change is taken back")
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

        // A picture is turned.
        show(["Pictures", "Launch announcement.png"], in: app)
        sleep(4)
        keep("8 picture")
        app.buttons["Rotate"].tap()
        sleep(5)
        keep("9 picture turned")
        back(2, in: app)

        // What a sound says of itself is a form.
        show(["Sound", "Harbor theme.mp3"], in: app)
        let details = app.buttons["Details"]
        XCTAssertTrue(details.waitForExistence(timeout: 15), "a sound has details")
        details.tap()
        let title = app.textFields.firstMatch
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        title.tap()
        app.typeText("Harbor theme")
        keep("10 details")
        app.buttons["Done"].tap()
        sleep(3)
        keep("11 details saved")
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
        XCUIDevice.shared.system.open(url)
        let open = springboard.buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }
        let allow = springboard.buttons["Allow"]
        if allow.waitForExistence(timeout: 20) { allow.tap() }
        XCTAssertTrue(app.buttons["Files"].waitForExistence(timeout: 30), "it paired")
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
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        XCUIDevice.shared.system.open(url)
        let open = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }
        XCTAssertTrue(app.buttons["Files"].waitForExistence(timeout: 30), "it paired")

        // A new terminal has nothing said in it yet: it shows as a terminal.
        app.buttons["Inbox"].tap()
        more(in: app).tap()
        app.buttons["All Sessions"].tap()
        app.buttons["New Terminal"].tap()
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

        app.buttons["Terminal"].tap()
        XCTAssertTrue(terminal.waitForExistence(timeout: 10), "the terminal is a button away")
        sleep(2)
        keep("4 terminal")
        app.buttons["Conversation"].tap()
        XCTAssertTrue(steps.waitForExistence(timeout: 10), "and the conversation a button back")

        // What is written under the conversation is typed into the session itself.
        let field = app.textFields["Message"].exists ? app.textFields["Message"] : app.textViews["Message"]
        field.tap()
        app.typeText("Groceries for all three")
        keep("5 writing")
        app.buttons["Send"].tap()
        sleep(2)
        app.buttons["Terminal"].tap()
        XCTAssertTrue(terminal.waitForExistence(timeout: 10))
        sleep(2)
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
