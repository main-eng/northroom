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

        XCTAssertTrue(app.buttons["Sessions"].waitForExistence(timeout: 30), "it paired")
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
        app.buttons["Sessions"].tap()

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

/// The inbox against a running Northroom: follow a folder, ask for something, open the session
/// it started and write to it.
///
/// Needs a computer showing Connect Device…. Pass its pairing link as
/// `TEST_RUNNER_NR_PAIR_LINK`; without it the test is skipped. The agent is `echo asked:`, so
/// what is asked is only echoed.
final class InboxTests: XCTestCase {
    @MainActor
    func testTheInboxTellsOfAFollowedFolderAndAnAsk() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"],
            let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "echo asked:"]
        app.launch()
        XCUIDevice.shared.system.open(url)
        let open = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }

        let pencil = app.buttons["New Ask"]
        XCTAssertTrue(pencil.waitForExistence(timeout: 30), "it paired, and the inbox is first")
        keep("1 empty inbox")

        app.buttons["Files"].tap()
        let notes = app.cells.staticTexts["Notes"]
        XCTAssertTrue(notes.waitForExistence(timeout: 10), "the drive is listed")
        notes.tap()
        app.buttons["Follow"].tap()
        XCTAssertTrue(app.buttons["Unfollow"].waitForExistence(timeout: 3), "the folder is followed")
        app.buttons["Inbox"].tap()
        XCTAssertTrue(app.staticTexts["Plan"].waitForExistence(timeout: 15), "its newest file has a row")

        pencil.tap()
        let ask = app.descendants(matching: .any)["Ask"]
        XCTAssertTrue(ask.waitForExistence(timeout: 5))
        ask.tap()
        app.typeText("say it's working")
        keep("2 new ask")
        app.buttons["Send"].tap()
        let started = app.staticTexts["say it's working"]
        XCTAssertTrue(started.waitForExistence(timeout: 15), "the asked session has a row")
        sleep(3)
        keep("3 inbox")

        started.tap()
        let terminal = app.otherElements["Terminal"]
        XCTAssertTrue(terminal.waitForExistence(timeout: 15), "the session opens from its note")
        sleep(3)
        keep("4 session")

        app.descendants(matching: .any)["Message"].tap()
        app.typeText("echo from the field\n")
        sleep(3)
        keep("5 message sent")

        app.buttons["Keys"].tap()
        sleep(1)
        keep("6 keys menu")
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
