import XCTest

/// The app's bar of tabs, and the tab `name` in it, whose symbol and word are each found as one too.
@MainActor
func tabsBar(in app: XCUIApplication) -> XCUIElement { app.otherElements["Tabs"] }
@MainActor
func barTab(_ name: String, in app: XCUIApplication) -> XCUIElement { tabsBar(in: app).buttons[name].firstMatch }

/// What stands over and under a screen: an opened file and a conversation have no title and no bar of
/// tabs, their buttons go as they are read on and are back as they are scrolled back, and the bar
/// is there with a word under each symbol everywhere else.
///
/// Needs a computer showing Connect Device…, its pairing link as `TEST_RUNNER_NR_PAIR_LINK`, and as
/// `TEST_RUNNER_NR_LONG_FILES` files longer than the screen, by the names the phone's list shows at
/// the top of the drive, `;` between them. The conversation needs `TEST_RUNNER_NR_STAND_IN=1` and the
/// stand-in agent behind `claude`, never a real one: a lasting choice is given.
final class ReadingTests: XCTestCase {
    @MainActor
    func testAFileIsReadWithNothingOverIt() throws {
        guard let long = ProcessInfo.processInfo.environment["NR_LONG_FILES"], !long.isEmpty
        else { throw XCTSkip("no long files given") }
        let app = try paired()
        for name in ["Home", "Inbox", "Files"] {
            XCTAssertTrue(barTab(name, in: app).exists, "\(name) says its name")
            XCTAssertGreaterThanOrEqual(barTab(name, in: app).frame.width, 44, "\(name) is as wide as a finger")
        }
        XCTAssertLessThan(tabsBar(in: app).frame.height, 52, "the bar is thin")
        sleep(2)
        keep("home")
        barTab("Files", in: app).tap()
        XCTAssertTrue(app.cells.firstMatch.waitForExistence(timeout: 10), "the drive is listed")
        keep("files")
        for name in long.split(separator: ";").map(String.init) { read(name, in: app) }
        // A folder keeps the bar, and a touch on its tab goes back to the top.
        let folder = app.cells.containing(.image, identifier: "folder").firstMatch
        if folder.exists {
            let name = folder.staticTexts.firstMatch.label
            folder.tap()
            XCTAssertTrue(app.navigationBars[name].waitForExistence(timeout: 5), "a folder says its name")
            XCTAssertTrue(tabsBar(in: app).exists, "with the bar under it")
            sleep(1)
            keep("folder")
            barTab("Files", in: app).tap()
            XCTAssertTrue(app.navigationBars[name].waitForNonExistence(timeout: 5), "its tab goes back to the top")
        }
    }

    @MainActor
    func testAConversationIsReadWithNothingOverIt() throws {
        guard ProcessInfo.processInfo.environment["NR_STAND_IN"] == "1"
        else { throw XCTSkip("needs an isolated stand-in-agent desktop") }
        let app = try paired()
        barTab("Inbox", in: app).tap()
        talk(in: app)
    }

    /// The app, paired with the computer: by the link, or by the test before.
    @MainActor
    private func paired() throws -> XCUIApplication {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"], let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        continueAfterFailure = true
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "claude", "-unlocked", "YES"]
        app.launch()
        if tabsBar(in: app).waitForExistence(timeout: 4) { return app }
        XCUIDevice.shared.system.open(url)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for name in ["Open", "Allow"] {
            let button = springboard.buttons[name]
            if button.waitForExistence(timeout: 6) { button.tap() }
        }
        XCTAssertTrue(tabsBar(in: app).waitForExistence(timeout: 30), "the tabs have a bar")
        return app
    }

    /// Opens the file `name`, reads it on and back, and leaves it with a swipe from the edge.
    @MainActor
    private func read(_ name: String, in app: XCUIApplication) {
        let row = app.cells.staticTexts[name]
        for _ in 0..<6 where !row.isHittable { app.swipeUp() }
        row.tap()
        let back = app.navigationBars.buttons.firstMatch
        XCTAssertTrue(back.waitForExistence(timeout: 10), "\(name) has a way back")
        XCTAssertTrue(tabsBar(in: app).waitForNonExistence(timeout: 5), "\(name) has no tabs under it")
        sleep(3)
        keep("\(name) 1 opened")
        slide(app, from: 0.75, to: 0.4)
        XCTAssertFalse(back.isHittable, "\(name): the way back goes as it is read on")
        keep("\(name) 2 read on")
        slide(app, from: 0.4, to: 0.5)
        XCTAssertTrue(back.isHittable, "\(name): it is there again, scrolled back a little")
        keep("\(name) 3 scrolled back")
        // Near its top, where the room of the buttons is given and taken, it comes to rest too.
        for to in [0.5, 0.44, 0.7, 0.42, 0.9] { slide(app, from: 0.4, to: to) }
        XCTAssertTrue(back.isHittable, "\(name): it is there at the top")
        // From the edge, half way and let go: it stays. Then all the way.
        let edge = app.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5))
        edge.press(
            forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5)),
            withVelocity: .slow, thenHoldForDuration: 0.3)
        sleep(1)
        XCTAssertFalse(tabsBar(in: app).exists, "\(name): a swipe let go of early leaves it open")
        // Read on, so that the way back is away.
        slide(app, from: 0.75, to: 0.4)
        edge.press(
            forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)))
        XCTAssertTrue(tabsBar(in: app).waitForExistence(timeout: 5), "\(name): a swipe leaves it")
        XCTAssertTrue(app.cells.firstMatch.waitForExistence(timeout: 5))
    }

    /// Starts a conversation, reads it, and answers what is asked for good.
    @MainActor
    private func talk(in app: XCUIApplication) {
        app.buttons["Compose"].tap()
        let field = app.descendants(matching: .any)["Message"]
        XCTAssertTrue(field.waitForExistence(timeout: 8))
        field.tap()
        app.typeText("title and code")
        app.buttons["Send"].tap()
        XCTAssertTrue(app.staticTexts.firstMatch.waitForExistence(timeout: 20))
        sleep(8)
        keep("talk 1")
        let back = app.navigationBars.buttons.firstMatch
        slide(app, from: 0.3, to: 0.7)
        XCTAssertTrue(back.isHittable, "scrolled back, the way back is there")
        keep("talk 2 scrolled back")
        slide(app, from: 0.7, to: 0.4)
        XCTAssertFalse(back.isHittable, "read on, it is away")
        keep("talk 3 read on")
        // It comes to rest wherever it is let go of.
        for (from, to) in [(0.4, 0.6), (0.3, 0.6), (0.7, 0.5), (0.3, 0.7), (0.6, 0.4), (0.4, 0.6)] {
            let began = Date()
            slide(app, from: from, to: to)
            XCTAssertLessThan(Date().timeIntervalSince(began), 20, "it does not lay itself out without end")
        }
        back.tap()
        XCTAssertTrue(tabsBar(in: app).waitForExistence(timeout: 5))
        sleep(1)
        keep("inbox")
        app.cells.firstMatch.tap()
        XCTAssertTrue(field.waitForExistence(timeout: 8))
        field.tap()
        app.typeText("ask")
        app.buttons["Send"].tap()
        let review = app.buttons["Review request"].firstMatch
        XCTAssertTrue(review.waitForExistence(timeout: 30))
        keep("asked in the conversation")
        back.tap()
        sleep(2)
        keep("inbox needs you")
        review.tap()
        let deny = app.buttons["Deny"], allow = app.buttons["Allow"], always = app.buttons["Always allow"]
        XCTAssertTrue(always.waitForExistence(timeout: 5))
        sleep(1)
        keep("choices")
        XCTAssertLessThan(deny.frame.maxX, allow.frame.minX, "Allow is on the right")
        XCTAssertGreaterThanOrEqual(always.frame.minY, allow.frame.maxY, "the lasting choice is under them")
        always.tap()
        let again = app.buttons["Tap again to always allow"]
        XCTAssertTrue(again.waitForExistence(timeout: 2), "it asks once more")
        keep("choices, touched once")
        XCTAssertTrue(always.waitForExistence(timeout: 8), "left alone, it was not meant")
        always.tap()
        again.tap()
        XCTAssertTrue(review.waitForNonExistence(timeout: 15), "the lasting leave was given")
        sleep(2)
        keep("inbox answered")
    }

    /// Drags slowly from one height of the screen to another, as shares of it.
    @MainActor
    private func slide(_ app: XCUIApplication, from: CGFloat, to: CGFloat) {
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: from)).press(
            forDuration: 0.02, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: to)),
            withVelocity: 500, thenHoldForDuration: 0.1)
        usleep(500_000)
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
