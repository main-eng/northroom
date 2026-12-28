import Foundation
import PhoneLink
import Testing

@testable import PhoneScreens

/// The rows of the inbox: a session has one while it runs, and no other row is there to be tapped.
@MainActor
struct InboxTests {
    private let store = UserDefaults(suiteName: UUID().uuidString)!

    private func phone() -> Phone { Phone(keep: Keep(store: store, key: Link.newSecret())) }

    /// The computer's word that `running` run, each `id activity`.
    private func said(_ running: String...) throws -> Tell {
        let sessions = running.map { one in
            let word = one.split(separator: " ").map(String.init)
            return ["id": word[0], "name": word[0], "folder": "Work", "doing": "", "agent": "Claude Code", "activity": word[1]]
        }
        let told = try JSONSerialization.data(withJSONObject: ["type": "sessions", "sessions": sessions])
        return try #require(Tell(told))
    }

    private func rows(of phone: Phone) -> [String] { phone.news.map(\.session) }

    @Test func aSessionThatEndedHasNoRow() throws {
        let phone = phone()
        phone.take(try said("a finished", "b finished"))
        #expect(rows(of: phone) == ["a", "b"] && phone.waiting == 2)
        phone.take(try said("b finished"))
        #expect(rows(of: phone) == ["b"] && phone.waiting == 1)
        // The last one ends.
        phone.take(try said())
        #expect(rows(of: phone) == [] && phone.waiting == 0)
    }

    @Test func rowsStandAsTheyWereUntilTheComputerHasSaidWhichRun() throws {
        phone().take(try said("a finished", "b finished"))
        let again = phone()
        #expect(rows(of: again) == ["a", "b"])
        // One ended while the phone was away.
        again.take(try said("a finished"))
        #expect(rows(of: again) == ["a"])
        #expect(rows(of: phone()) == ["a"])
    }

    /// Its app lets go of its sessions before its links end, and the next app has them again.
    @Test func aRowThatWasReadIsNoNewsAfterTheComputersAppStartedAgain() throws {
        let phone = phone()
        phone.take(try said("a finished"))
        phone.read(try #require(phone.news.first).id)
        phone.take(try said())
        #expect(rows(of: phone) == [])
        phone.take(try said("a finished"))
        #expect(rows(of: phone) == ["a"] && phone.waiting == 0)
    }
}
