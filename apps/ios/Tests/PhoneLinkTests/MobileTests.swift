import Foundation
import Testing
@testable import PhoneLink

struct MobileTests {
    @Test func aPhoneCanOnlyAnswerTheReviewItSaw() throws {
        let json = #"{"type":"sessions","sessions":[{"id":"work","activity":"needs-you","name":"Test","agent":"Claude Code","folder":"Work","doing":"","bridge":"log123","review":{"token":"turn2","title":"Edit plan.md","detail":"Change Thursday to Friday","allow":true}}]}"#
        guard case .sessions(let sessions) = Tell(Data(json.utf8)) else {
            Issue.record("No sessions")
            return
        }
        let session = try #require(sessions.first)
        let review = try #require(session.review)
        #expect(session.bridge == "log123")
        #expect(review.detail == "Change Thursday to Friday")
        for allow in [true, false] {
            let ask = Ask.decide(session: session.id, token: review.token, allow: allow)
            let data = try #require(try JSONSerialization.jsonObject(with: ask.encoded()) as? [String:Any])
            #expect(data["type"] as? String == "decide")
            #expect(data["allow"] as? Bool == allow)
            #expect(data["token"] as? String == "turn2")
        }
    }
}

extension MobileTests {
    @Test func attachmentsAreNamedByTheComputer() throws {
        let part = Ask.upload(token: "a", name: "note.txt", from: 0, data: Data("ABC".utf8), last: true)
        let data = try #require(try JSONSerialization.jsonObject(with: part.encoded()) as? [String:Any])
        #expect(data["data"] as? String == "QUJD")
        let json = #"{"type":"receipt","token":"a","ok":true,"value":"drive-item"}"#
        guard case .receipt("a", true, let item?) = Tell(Data(json.utf8)) else {
            Issue.record("Upload failed")
            return
        }
        let message = Ask.message(token: "b", session: "work", bridge: "c", text: "Read", files: [item])
        let request = try #require(try JSONSerialization.jsonObject(with: message.encoded()) as? [String:Any])
        #expect(request["files"] as? [String] == ["drive-item"])
        #expect(request["bridge"] as? String == "c")
    }
}
