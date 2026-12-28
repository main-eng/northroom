import XCTest

/// The bar of tabs under a finger: a touch goes to the tab it lands on, a finger that slides goes to
/// the one it is let go over, and one that is on its tab already takes it back to its first screen.
///
/// Needs a computer showing Connect Device…, its pairing link as `TEST_RUNNER_NR_PAIR_LINK`, whose
/// drive has a folder.
final class BarTests: XCTestCase {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    @MainActor
    func testATouchAndASlideGoToTheTabTheyEndOn() throws {
        guard let link = ProcessInfo.processInfo.environment["NR_PAIR_LINK"], let url = URL(string: link)
        else { throw XCTSkip("no pairing link given") }
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-unlocked", "YES"]
        app.launch()
        XCUIDevice.shared.system.open(url)
        for name in ["Open", "Allow"] {
            let button = springboard.buttons[name]
            if button.waitForExistence(timeout: 10) { button.tap() }
        }
        let home = barTab("Home", in: app), inbox = barTab("Inbox", in: app), files = barTab("Files", in: app)
        XCTAssertTrue(files.waitForExistence(timeout: 40), "it paired")
        XCTAssertEqual(tabsBar(in: app).frame.height, 48, accuracy: 1)
        for tab in [inbox, files, home, files, inbox] {
            tab.tap()
            XCTAssertTrue(tab.wait(for: \.isSelected, toEqual: true, timeout: 3), tab.label)
            XCTAssertEqual([home, inbox, files].filter(\.isSelected).count, 1)
        }
        inbox.press(forDuration: 0.4, thenDragTo: home, withVelocity: 160, thenHoldForDuration: 0.4)
        XCTAssertTrue(home.wait(for: \.isSelected, toEqual: true, timeout: 3), "slid from one to the next")
        // From one it was not on, over all of them.
        files.press(forDuration: 0.2, thenDragTo: home, withVelocity: 260, thenHoldForDuration: 0.3)
        XCTAssertTrue(home.isSelected, "let go where it began")
        home.press(forDuration: 0.2, thenDragTo: files, withVelocity: 260, thenHoldForDuration: 0.3)
        XCTAssertTrue(files.wait(for: \.isSelected, toEqual: true, timeout: 3))

        let folder = app.cells.containing(.image, identifier: "folder").firstMatch
        XCTAssertTrue(folder.waitForExistence(timeout: 10))
        folder.tap()
        let back = app.navigationBars.buttons.firstMatch
        XCTAssertTrue(back.waitForExistence(timeout: 5))
        files.tap()
        XCTAssertTrue(back.waitForNonExistence(timeout: 5), "touched again, it goes back to the first screen")
        XCTAssertTrue(files.isSelected)
    }
}
