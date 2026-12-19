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

extension MobileTests {
    /// Every choice the computer lists is shown, and the answer names the offer and the choice's
    /// place, which the computer turns into what a press there gives.
    @Test func everyChoiceTheComputerListsIsAnsweredByItsPlace() throws {
        let json = #"{"type":"sessions","sessions":[{"id":"work","activity":"needs-you","name":"Test","agent":"Claude Code","folder":"Work","doing":"","bridge":"log1","asks":"permission","review":{"token":"old","title":"Delete old receipts","detail":"rm","allow":true},"asked":{"token":"new","title":"Delete old receipts","detail":"rm","choices":[{"name":"Allow"},{"name":"Always allow"},{"name":"Deny"}]}}]}"#
        guard case .sessions(let sessions) = Tell(Data(json.utf8)) else {
            Issue.record("No sessions")
            return
        }
        let session = try #require(sessions.first)
        let asking = try #require(session.asking)
        #expect(asking.token == "new")
        #expect(asking.choices?.map(\.name) == ["Allow", "Always allow", "Deny"])
        #expect(!session.answersWithKeys)
        let ask = Ask.answer(session: "work", token: "new", given: .choice(1))
        let data = try #require(try JSONSerialization.jsonObject(with: ask.encoded()) as? [String: Any])
        #expect(data["type"] as? String == "answer")
        #expect(data["token"] as? String == "new")
        #expect(data["choice"] as? Int == 1)
        #expect(data["answers"] == nil)
    }

    /// A computer from before offers a grant for this once and a rejection, shown as two choices.
    @Test func aComputerFromBeforeOffersAGrantForThisOnceAndARejection() throws {
        let review = Review(token: "turn2", title: "Edit plan.md", detail: "", allow: true)
        #expect(Asked(review: review).choices?.map(\.name) == ["Allow once", "Reject"])
        let refused = Review(token: "turn3", title: "Edit plan.md", detail: "", allow: false)
        #expect(Asked(review: refused).choices?.map(\.name) == ["Reject"])
    }

    @Test func questionsAreAnsweredTogetherWithPicksAndWords() throws {
        let json = #"{"type":"sessions","sessions":[{"id":"work","activity":"needs-you","name":"Test","agent":"Claude Code","folder":"Work","doing":"","bridge":"log1","asks":"question","asked":{"token":"q","title":"Please answer the following questions.","questions":[{"text":"Which colour?","words":"words","picks":[{"name":"Blue","about":"Calm"},{"name":"Ochre"}]},{"text":"How many coats?","words":"whole","picks":[]},{"text":"Which rooms?","many":true,"picks":[{"name":"Hall"}]}]}}]}"#
        guard case .sessions(let sessions) = Tell(Data(json.utf8)) else {
            Issue.record("No sessions")
            return
        }
        let questions = try #require(sessions.first?.asking?.questions)
        #expect(questions.map(\.takesMany) == [false, false, true])
        #expect(questions[0].picks[0].about == "Calm")
        #expect(questions[0].inWords("  Green ") == "Green")
        #expect(questions[1].inWords("3.5") == nil)
        #expect(questions[1].inWords("3") == "3")
        #expect(questions[2].inWords("Attic") == nil, "takes no words")
        let given: [Asked.Answer] = [.init(picks: [1]), .init(words: "3"), .init(picks: [0])]
        let ask = Ask.answer(session: "work", token: "q", given: .answers(given))
        let data = try #require(try JSONSerialization.jsonObject(with: ask.encoded()) as? [String: Any])
        let answers = try #require(data["answers"] as? [[String: Any]])
        #expect(answers.count == 3)
        #expect(answers[0]["picks"] as? [Int] == [1])
        #expect(answers[0]["words"] == nil)
        #expect(answers[1]["words"] as? String == "3")
        #expect(answers[1]["picks"] == nil)
        #expect(data["choice"] == nil)
    }

    /// A program waiting for a password is told by the kind the computer names, not by its words:
    /// Enter there would send an empty password, and Escape is a letter of it.
    @Test func aPasswordIsNeverAnsweredWithEnterOrEscape() throws {
        let row = { (asks: String, bridge: String?) in
            var fields: [String: Any] = [
                "id": "s", "name": "sudo", "folder": "Work", "doing": "", "agent": "",
                "activity": "needs-you", "question": "Asks for a password", "asks": asks,
            ]
            fields["bridge"] = bridge
            let data = try JSONSerialization.data(withJSONObject: fields)
            return try JSONDecoder().decode(Session.self, from: data)
        }
        let password = try row("password", nil)
        #expect(!password.answersWithKeys)
        #expect(password.asksPassword)
        #expect(password.asking == nil)
        let prompt = try row("question", nil)
        #expect(prompt.answersWithKeys)
        #expect(!prompt.asksPassword)
        #expect(!(try row("permission", "log1")).answersWithKeys, "a bridged agent is answered by its choices")
    }
}
