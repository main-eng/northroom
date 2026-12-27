import AVFAudio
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
        notice.write(to: content, alert: .silent)
        XCTAssertEqual(content.title, "app")
        XCTAssertEqual(content.subtitle, "Needs you")
        XCTAssertEqual(content.body, "Allow edit?")
        XCTAssertEqual(content.categoryIdentifier, "")
        XCTAssertEqual(content.userInfo[Notice.sessionKey] as? String, "s1")
    }

    func testAFinishedSessionSaysWhatItWasDoingAndTakesNoAnswer() throws {
        let json =
            #"{"session":"s2","name":"Trading Desk","doing":"Review trades","question":"","activity":"finished"}"#
        let notice = try XCTUnwrap(Notice(sealed: try sealed(json, with: key), key: key))
        let content = UNMutableNotificationContent()
        notice.write(to: content, alert: .silent)
        XCTAssertEqual(content.subtitle, "Finished")
        XCTAssertEqual(content.body, "Review trades")
        XCTAssertEqual(content.categoryIdentifier, "")
    }

    /// Apple is given every notice with a sound, which the phone keeps, takes off or makes silence.
    func testASessionsNoticeIsAsLoudAsThePersonChose() throws {
        let json = #"{"session":"s1","name":"app","doing":"","question":"","activity":"finished"}"#
        let notice = try XCTUnwrap(Notice(sealed: try sealed(json, with: key), key: key))
        let silence = UNNotificationSound(named: UNNotificationSoundName("Silence.caf"))
        let loud: [(SessionAlert, UNNotificationSound?)] = [
            (.silent, nil), (.vibrate, silence), (.sound, .default),
        ]
        for (alert, sound) in loud {
            let content = UNMutableNotificationContent()
            content.sound = .default
            notice.write(to: content, alert: alert)
            XCTAssertEqual(content.sound, sound, alert.rawValue)
        }
    }

    /// The system plays its own sound for a file that is missing, or that it can't play.
    func testTheAppCarriesSilenceToVibrateWith() throws {
        let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../App").standardizedFileURL
        let file = try AVAudioFile(forReading: app.appendingPathComponent(SessionAlert.silence))
        let frames = AVAudioFrameCount(file.length)
        XCTAssertGreaterThan(frames, 0)
        let heard = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: frames))
        try file.read(into: heard)
        let samples = UnsafeBufferPointer(start: heard.floatChannelData?[0], count: Int(heard.frameLength))
        XCTAssertEqual(samples.count, Int(frames))
        XCTAssertTrue(samples.allSatisfy { $0 == 0 })
    }

    private func program(_ json: String, key: SymmetricKey) throws -> String {
        try XCTUnwrap(AES.GCM.seal(Data(json.utf8), using: key).combined).base64EncodedString()
    }

    /// The key as `scripts/program-notice.ts` and any other sender makes it.
    func testAProgramsKeyIsMadeAsItsSendersMakeIt() {
        let made = ProgramNotice.key(from: key).withUnsafeBytes { Data($0) }
        XCTAssertEqual(made.map { String(format: "%02x", $0) }.joined(), "8f4d41595cbd86815da84295e0d62fe4659924558b7d16c3ac33a8a456057360")
    }

    func testAProgramsNoticeIsAsLoudAsItSays() throws {
        let loud: [(String, UNNotificationInterruptionLevel, Bool)] = [
            ("alarm", .timeSensitive, true), ("important", .timeSensitive, true),
            ("quiet", .passive, false),
        ]
        for (level, interruption, sounds) in loud {
            let json =
                #"{"id":"1","level":"\#(level)","title":"NVDA: in","body":"Stop 176.10","link":"https://a.b/c"}"#
            let sealed = try program(json, key: ProgramNotice.key(from: key))
            XCTAssertNil(Notice(sealed: sealed, key: key), "a program can't speak as a session")
            let notice = try XCTUnwrap(ProgramNotice(sealed: sealed, key: key))
            let content = UNMutableNotificationContent()
            notice.write(to: content)
            XCTAssertEqual(content.title, "NVDA: in")
            XCTAssertEqual(content.body, "Stop 176.10")
            XCTAssertEqual(content.interruptionLevel, interruption)
            XCTAssertEqual(content.sound != nil, sounds)
            XCTAssertEqual(content.userInfo[ProgramNotice.levelKey] as? String, level)
            XCTAssertEqual(content.userInfo[ProgramNotice.linkKey] as? String, "https://a.b/c")
            XCTAssertNil(content.userInfo[Notice.sessionKey])
        }
    }

    func testAProgramsNoticeOpensOnlyWithItsKeyAndALevelThatExists() throws {
        let json = #"{"id":"1","level":"important","title":"t","body":""}"#
        let own = ProgramNotice.key(from: key)
        XCTAssertNil(ProgramNotice(sealed: try program(json, key: SymmetricKey(data: key)), key: key))
        XCTAssertNil(
            ProgramNotice(sealed: try program(json, key: own), key: Data(repeating: 6, count: 32)))
        let louder = json.replacingOccurrences(of: "important", with: "critical")
        XCTAssertNil(ProgramNotice(sealed: try program(louder, key: own), key: key))
    }

    func testATapOpensOnlyAWebPage() {
        XCTAssertNotNil(ProgramNotice.page("https://mempool.space/tx/1"))
        for link in [nil, "", "http://a.b", "tel:911", "northroom://pair?k=1", "file:///etc"] {
            XCTAssertNil(ProgramNotice.page(link), link ?? "none")
        }
    }

    func testOneNoticeHasOneAlarm() throws {
        func alarm(_ id: String) throws -> UUID {
            let json = #"{"id":"\#(id)","level":"alarm","title":"t","body":""}"#
            let sealed = try program(json, key: ProgramNotice.key(from: key))
            return try XCTUnwrap(ProgramNotice(sealed: sealed, key: key)).alarmID
        }
        XCTAssertEqual(try alarm("1"), try alarm("1"))
        XCTAssertNotEqual(try alarm("1"), try alarm("2"))
    }

    /// The first copy of an alarm may have come unopened, less loud or before alarms were allowed.
    func testAnAlarmIsSilentOnlyOnceItRang() throws {
        let json = #"{"id":"1","level":"alarm","title":"t","body":""}"#
        let sealed = try program(json, key: ProgramNotice.key(from: key))
        let content = UNMutableNotificationContent()
        content.userInfo = ["sealed": sealed]
        func hasRung(_ name: String = "a") -> Bool {
            let shown = UNNotificationRequest(identifier: "a", content: content, trigger: nil)
            return ProgramNotice.hasRung(name, among: [shown])
        }
        XCTAssertFalse(ProgramNotice.hasRung("a", among: []))
        XCTAssertFalse(hasRung(), "it is shown as Apple was given it")
        try XCTUnwrap(ProgramNotice(sealed: sealed, key: key)).write(to: content)
        XCTAssertFalse(hasRung(), "it made its own sound alone")
        XCTAssertNotNil(content.sound)
        ProgramNotice.markRung(content)
        XCTAssertTrue(hasRung())
        XCTAssertFalse(hasRung("b"))
        XCTAssertNil(content.sound)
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
