import XCTest

/// A call with a real agent by its own voice, with a recorded question for a microphone.
///
/// Needs a computer showing Connect Device…, with Codex signed in with a ChatGPT account whose plan has
/// voice; a call uses a little of that plan. Pass the pairing link as `TEST_RUNNER_NR_PAIR_LINK`, the
/// question as `TEST_RUNNER_NR_MICROPHONE_HEARS` (raw 16-bit samples, one channel, 48 kHz), what the
/// answer has to say as `TEST_RUNNER_NR_CALL_EXPECT`, and where to keep what the agent said as
/// `TEST_RUNNER_NR_SPEAKER_SAYS`. Without them the test is skipped. With some of the first words of a
/// question of ten seconds as `TEST_RUNNER_NR_CALL_BEGINS` and some of its last as
/// `TEST_RUNNER_NR_CALL_ENDS`, it is seen to be written as it is said.
final class CallTests: XCTestCase {
    @MainActor
    func testAnAgentIsAskedAloudAndAnswersInTheConversation() throws {
        let given = ProcessInfo.processInfo.environment
        guard let link = given["NR_PAIR_LINK"].flatMap(URL.init(string:)),
            let question = given["NR_MICROPHONE_HEARS"], let expected = given["NR_CALL_EXPECT"]
        else { throw XCTSkip("no pairing link, question and answer given") }
        let app = XCUIApplication()
        app.launchArguments = ["-agent", "codex", "-unlocked", "YES"]
        app.launchEnvironment = ["NR_MICROPHONE_HEARS": question, "NR_SPEAKER_SAYS": given["NR_SPEAKER_SAYS"] ?? ""]
        app.launch()
        pair(with: link, in: app)

        openInbox(in: app)
        app.buttons["Compose"].tap()
        let message = app.descendants(matching: .any)["Message"]
        XCTAssertTrue(message.waitForExistence(timeout: 10))
        message.tap()
        app.typeText("Answer with the one word ready.")
        app.buttons["Send"].tap()

        // Its conversation opens once the agent has the message.
        let talk = app.buttons["Talk"]
        XCTAssertTrue(talk.waitForExistence(timeout: 60), "an agent with a voice can be called")
        keep("1 it can be called")
        talk.tap()
        XCTAssertTrue(app.staticTexts["Just talk"].waitForExistence(timeout: 25), "the call connects")
        XCTAssertFalse(message.exists, "the call is in the message box's place")
        keep("2 the call is on")

        let saying = { (words: String) in
            app.descendants(matching: .any)
                .matching(NSPredicate(format: "label CONTAINS[c] %@", words)).firstMatch
        }
        if let begins = given["NR_CALL_BEGINS"], let ends = given["NR_CALL_ENDS"] {
            XCTAssertTrue(saying(begins).waitForExistence(timeout: 15), "what is said shows")
            XCTAssertFalse(saying(ends).exists, "it shows while it is said, not once it all was")
            keep("2 it is being said")
        }
        let answer = saying(expected)
        XCTAssertTrue(answer.waitForExistence(timeout: 60), "what was asked aloud is answered in the conversation")
        keep("3 it answered")

        app.buttons["Mute"].tap()
        XCTAssertTrue(app.staticTexts["Muted"].waitForExistence(timeout: 5))
        app.navigationBars.buttons.firstMatch.tap()
        let ends = app.buttons["End call"]
        XCTAssertTrue(app.buttons["Compose"].waitForExistence(timeout: 5), "the inbox is on screen")
        XCTAssertTrue(ends.waitForExistence(timeout: 5), "the call shows there too")
        keep("4 the call from the inbox")
        ends.tap()
        XCTAssertTrue(ends.waitForNonExistence(timeout: 5))
        app.cells.firstMatch.tap()
        XCTAssertTrue(talk.waitForExistence(timeout: 20), "it can be called again")
        keep("5 after the call")
    }

    @MainActor
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
