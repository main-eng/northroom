import XCTest

/// How loud a session's notice is on this phone: silent until the person chooses, and what they
/// chose is kept.
///
/// Needs a computer showing Connect Device…, its pairing link as `TEST_RUNNER_NR_PAIR_LINK`. With
/// `TEST_RUNNER_NR_NOTICES=1` a session then comes to need the person with the app closed, whose
/// notice goes through the relay and Apple's test service. What it is played with is in the
/// simulator's log (`SpringBoard`), which a test can't read.
final class SessionAlertTests: XCTestCase {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    @MainActor
    func testANoticeIsSilentUntilThePersonChooses() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"], let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        continueAfterFailure = false
        let app = XCUIApplication()
        // A command that asks for a password, so its session needs the person.
        app.launchArguments = ["-agent", "htpasswd -n", "-unlocked", "YES", "-notices", "YES"]
        app.launch()
        XCUIDevice.shared.system.open(url)
        for name in ["Open", "Allow"] {
            let button = springboard.buttons[name]
            if button.waitForExistence(timeout: 10) { button.tap() }
        }
        XCTAssertTrue(barTab("Inbox", in: app).waitForExistence(timeout: 40), "it paired")

        openSettings(in: app)
        XCTAssertTrue(alerts(in: app).label.contains("Silent"), alerts(in: app).label)
        keep("1 silent at first")
        alerts(in: app).tap()
        XCTAssertTrue(app.buttons["Vibrate"].waitForExistence(timeout: 5))
        keep("2 the choices")
        app.buttons["Vibrate"].tap()
        app.terminate()
        app.launch()
        openSettings(in: app)
        XCTAssertTrue(alerts(in: app).label.contains("Vibrate"), alerts(in: app).label)
        keep("3 kept")

        guard given["NR_NOTICES"] == "1" else { return }
        app.buttons["Done"].tap()
        openInbox(in: app)
        startTerminal(in: app)
        sleep(3)
        // Left, which ends its link: one that is killed is taken to be connected for a while.
        XCUIDevice.shared.press(.home)
        let notice = springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS 'Needs you'")).firstMatch
        XCTAssertTrue(notice.waitForExistence(timeout: 60), "the notice came, opened by the extension")
        keep("4 the notice")
    }

    /// The row's button, which says what is chosen.
    @MainActor
    private func alerts(in app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS 'Session alerts'")).firstMatch
    }

    @MainActor
    private func openSettings(in app: XCUIApplication) {
        let settings = app.buttons["Settings"]
        XCTAssertTrue(barTab("Home", in: app).waitForExistence(timeout: 30))
        barTab("Home", in: app).tap()
        for _ in 0..<12 where !(settings.exists && settings.isHittable) { app.swipeUp() }
        settings.tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
        for _ in 0..<4 where !(alerts(in: app).exists && alerts(in: app).isHittable) { app.swipeUp() }
    }

    @MainActor
    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
