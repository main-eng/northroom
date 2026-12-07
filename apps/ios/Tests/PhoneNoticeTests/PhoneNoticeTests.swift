import CryptoKit
import UserNotifications
import XCTest

@testable import PhoneNotice

final class PhoneNoticeTests: XCTestCase {
    private let key = Data(repeating: 5, count: 32)

    private func sealed(_ json: String, with key: Data) throws -> String {
        try ChaChaPoly.seal(Data(json.utf8), using: SymmetricKey(data: key)).combined
            .base64EncodedString()
    }

    func testANoticeOpensOnlyWithItsKeyAndSaysWhatTheSessionAsks() throws {
        let json =
            #"{"session":"s1","name":"app","doing":"Fixing","question":"Allow edit?","activity":"needs-you"}"#
        let notice = try XCTUnwrap(Notice(sealed: try sealed(json, with: key), key: key))
        XCTAssertNil(Notice(sealed: try sealed(json, with: key), key: Data(repeating: 6, count: 32)))
        XCTAssertNil(Notice(sealed: "not sealed", key: key))
        let content = UNMutableNotificationContent()
        notice.write(to: content)
        XCTAssertEqual(content.title, "app")
        XCTAssertEqual(content.subtitle, "Needs you")
        XCTAssertEqual(content.body, "Allow edit?")
        XCTAssertEqual(content.categoryIdentifier, Notice.answerable)
        XCTAssertEqual(content.userInfo[Notice.sessionKey] as? String, "s1")
    }

    func testAFinishedSessionSaysWhatItWasDoingAndTakesNoAnswer() throws {
        let json =
            #"{"session":"s2","name":"Trading Desk","doing":"Review trades","question":"","activity":"finished"}"#
        let notice = try XCTUnwrap(Notice(sealed: try sealed(json, with: key), key: key))
        let content = UNMutableNotificationContent()
        notice.write(to: content)
        XCTAssertEqual(content.subtitle, "Finished")
        XCTAssertEqual(content.body, "Review trades")
        XCTAssertEqual(content.categoryIdentifier, "")
    }

    /// What a running Northroom sealed for a phone opens with that phone's key: pass what it
    /// posted to the relay as `NR_SEALED_NOTICE` and the key it keeps for the phone, as hex, as
    /// `NR_NOTICE_KEY`.
    func testWhatTheComputerSealsOpensHere() throws {
        let given = ProcessInfo.processInfo.environment
        guard let sealed = given["NR_SEALED_NOTICE"], let hex = given["NR_NOTICE_KEY"] else {
            throw XCTSkip("no notice sealed by a computer was given")
        }
        let bytes = stride(from: 0, to: hex.count, by: 2).compactMap { at -> UInt8? in
            let start = hex.index(hex.startIndex, offsetBy: at)
            return UInt8(hex[start..<hex.index(start, offsetBy: 2)], radix: 16)
        }
        let notice = try XCTUnwrap(Notice(sealed: sealed, key: Data(bytes)))
        XCTAssertTrue(notice.needsYou)
        XCTAssertFalse(notice.session.isEmpty)
        print("the computer's notice says:", notice)
    }
}
