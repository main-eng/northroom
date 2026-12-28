import Foundation
import PhoneLink
import Testing

@testable import PhoneScreens

/// A call with an agent by its own voice, with a stand-in for the sound.
@MainActor
struct CallTests {
    /// Sound that goes as soon as it knows what to connect by.
    private final class StandInLine: CallLine {
        var changed: ((Bool) -> Void)?
        var hears = true
        private(set) var connected: [String] = []
        private(set) var isMuted = false, isClosed = false

        func mayHear() async -> Bool { hears }
        func offer() async throws -> String { "v=0 offer" }
        func connect(by answer: String) async throws {
            connected.append(answer)
            changed?(true)
        }
        func mute(_ muted: Bool) { isMuted = muted }
        func close() { isClosed = true }
    }

    private func until(_ holds: () async -> Bool) async -> Bool {
        for _ in 0..<200 {
            if await holds() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return await holds()
    }

    /// A phone on the conversation of an agent on `computer`, and the sound of its next call.
    private func phone(with computer: StandInComputer) async throws -> (Phone, StandInLine) {
        let phone = Phone(
            keep: Keep(store: try #require(UserDefaults(suiteName: UUID().uuidString)), key: Link.newSecret()))
        let line = StandInLine()
        phone.lineForCall = { line }
        await phone.pair(link: await computer.pairing)
        try #require(await until { phone.state == .connected && !phone.sessions.isEmpty })
        await phone.hear("s1")
        return (phone, line)
    }

    @Test func anAgentWithAVoiceIsCalledAndHungUp() async throws {
        let computer = try await StandInComputer(files: [:], answersCall: ["answer": "v=0 answer"])
        let (phone, line) = try await phone(with: computer)
        try #require(await until { phone.offersCall(in: "s1") })
        phone.startCall(in: "s1")
        let call = try #require(phone.call)
        #expect(call.stands == .connecting)
        try #require(await until { call.stands != .connecting })
        #expect(line.connected == ["v=0 answer"])
        // Told of again, as a phone that was away is, it connects no second time.
        phone.tookVoice(
            AgentVoice(offers: true, call: .init(id: call.id, answer: "v=0 answer")), of: "s1")
        call.muted = true
        #expect(line.isMuted)
        // It goes on behind other screens, and is still told of.
        phone.leaveHearing("s1")
        #expect(phone.call === call && phone.hearing == nil)
        phone.hangUp()
        #expect(phone.call == nil && line.isClosed && phone.callFailed == nil)
        #expect(await until { await computer.asked.suffix(2) == ["hang-up", "hear"] })
        #expect(line.connected.count == 1)
        await computer.close()
    }

    @Test func aCallTheAgentsMakerRefusesSaysWhy() async throws {
        let computer = try await StandInComputer(files: [:], answersCall: ["over": "You reached your limit."])
        let (phone, line) = try await phone(with: computer)
        try #require(await until { phone.offersCall(in: "s1") })
        phone.startCall(in: "s1")
        #expect(await until { phone.call == nil })
        #expect(phone.callFailed == CallFailure(session: "s1", why: "You reached your limit."))
        #expect(line.isClosed && line.connected.isEmpty)
        // What is over there is not ended again.
        #expect(await !computer.asked.contains("hang-up"))
        await computer.close()
    }

    @Test func aCallThatIsCutOffSaysSo() async throws {
        let computer = try await StandInComputer(files: [:], answersCall: ["answer": "v=0 answer"])
        let (phone, line) = try await phone(with: computer)
        try #require(await until { phone.offersCall(in: "s1") })
        phone.startCall(in: "s1")
        try #require(await until { line.connected.count == 1 })
        line.changed?(false)
        #expect(phone.call == nil)
        #expect(phone.callFailed?.why == CallFailure.lost.why)
        await computer.close()
    }

    @Test func withoutTheMicrophoneNothingIsAskedOfTheAgent() async throws {
        let computer = try await StandInComputer(files: [:], answersCall: ["answer": "v=0 answer"])
        let (phone, line) = try await phone(with: computer)
        try #require(await until { phone.offersCall(in: "s1") })
        line.hears = false
        phone.startCall(in: "s1")
        #expect(await until { phone.callFailed?.why == CallFailure.notHeard.why })
        #expect(await !computer.asked.contains("call"))
        await computer.close()
    }

    @Test func onlyAnAgentWithAVoiceIsCalled() async throws {
        let phone = Phone(
            keep: Keep(store: try #require(UserDefaults(suiteName: UUID().uuidString)), key: Link.newSecret()))
        phone.lineForCall = { StandInLine() }
        phone.can = ["call"]
        #expect(!phone.offersCall(in: "s1"))
        phone.tookVoice(AgentVoice(offers: false), of: "s1")
        #expect(!phone.offersCall(in: "s1"))
        phone.tookVoice(AgentVoice(offers: true), of: "s1")
        #expect(phone.offersCall(in: "s1") && !phone.offersCall(in: "s2"))
        // A computer from before takes no call.
        phone.can = []
        #expect(!phone.offersCall(in: "s1"))
    }
}
