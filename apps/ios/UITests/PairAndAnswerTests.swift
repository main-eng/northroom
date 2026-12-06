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
        app.launchArguments = ["-agent", "echo asked:"]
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
        let started = app.staticTexts["build the thing"]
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
