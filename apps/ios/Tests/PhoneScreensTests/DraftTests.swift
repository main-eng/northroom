import PhoneLink
import Testing

@testable import PhoneScreens

/// A message as it is written and sent.
@MainActor
struct DraftTests {
    /// Stop takes Send's place at once, under the second press of someone who pressed twice.
    @Test func stopTakesNoPressRightAfterASend() async throws {
        let before = Keep().computer
        defer { Keep().computer = before }
        let key = String(repeating: "a", count: 64)
        Keep().computer = Computer(invite: try #require(Invite(link: "northroom://pair?key=\(key)&code=1")))
        let (phone, draft) = (Phone(), Draft())
        draft.text = "Go on"
        await draft.submit(phone: phone) { _, _ in }
        #expect(draft.error != nil && !draft.justSent, "what was not sent holds nothing up")
        phone.state = .connected
        await draft.submit(phone: phone) { _, _ in }
        #expect(draft.text.isEmpty && draft.justSent)
        for _ in 0..<100 where draft.justSent { try await Task.sleep(for: .milliseconds(20)) }
        #expect(!draft.justSent)
    }
}
