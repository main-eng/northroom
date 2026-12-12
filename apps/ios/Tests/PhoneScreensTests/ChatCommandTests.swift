import Foundation
import Testing

@testable import PhoneScreens

@MainActor
struct ChatCommandTests {
    private let first = "What's in the folder?"
    private let next = "Show the smallest file."

    @Test func similarChatsStartedTogetherHaveSeparatePages() {
        let time = Date(timeIntervalSince1970: 123456)
        let one = Phone.chatName(for: first, at: time, id: UUID())
        let two = Phone.chatName(for: first, at: time, id: UUID())
        #expect(one != two)
        #expect(one.contains("What s in the folder"))
    }

    @Test func theProviderGetsItsOwnArguments() {
        for (agent, prefix) in [
            ("codex", "codex exec"), ("opencode", "opencode run"), ("gemini", "gemini -p"),
            ("agy", "agy -p"), ("antigravity", "antigravity -p"), ("agent", "agent -p"),
            ("cursor-agent", "cursor-agent -p"),
        ] {
            let chat = Chat(about: "notes.md", turns: [
                .init(asked: first, agent: agent, answer: "Three files."),
                .init(asked: next, agent: agent),
            ])
            let start = Phone.chatInvocation(agent: agent, chat: chat, turn: 1)
            #expect(start == prefix + " " + Phone.quoted("About the file \"notes.md\": " + first))
            let again = Phone.chatInvocation(agent: agent, chat: chat, turn: 2)
            #expect(again.hasPrefix(prefix + " "))
            #expect(again.contains("Three files."))
            #expect(again.contains(next))
            #expect(!again.contains("--resume"))
        }
    }

    @Test func aClientChosenSessionIsStartedOnce() {
        for agent in ["claude", "grok", "custom --flag"] {
            let chat = Chat(turns: [.init(asked: first, agent: Phone.chatProgram(agent)), .init(asked: next)])
            let id = chat.id.uuidString.lowercased()
            let start = Phone.chatInvocation(agent: agent, chat: chat, turn: 1)
            let again = Phone.chatInvocation(agent: agent, chat: chat, turn: 2)
            #expect(start.contains("--session-id " + id))
            #expect(again.contains("--resume " + id))
            #expect(again.hasSuffix(Phone.quoted(next)))
            if agent == "grok" { #expect(start.hasPrefix("grok --session-id " + id + " -p ")) }
        }
    }

    @Test func previousMessagesStayWithTheirProvider() throws {
        let legacy = try JSONDecoder().decode(Chat.Turn.self, from: Data(
            #"{"asked":"oversized-message","answer":"unattributed","at":0}"#.utf8))
        let chat = Chat(turns: [
            legacy, .init(asked: first, agent: "codex", answer: "First"),
            .init(asked: next, agent: "gemini", answer: "Second"), .init(asked: "Continue"),
        ])
        #expect(chat.recentContext(for: "codex", before: 2).isEmpty)
        #expect(chat.recentContext(for: "codex", before: 4).isEmpty)
        #expect(!chat.recentContext(for: "gemini", before: 4).contains("First"))
        #expect(Phone.chatProgram("custom --flag") == nil)
    }

    @Test func switchingStartsTheSelectedSessionAndSkipsFailedTurns() {
        let chat = Chat(about: "file", turns: [
            .init(asked: first, agent: "codex", answer: "First"),
            .init(asked: next, agent: "grok", failed: true, answer: Phone.noAnswer),
            .init(asked: next, agent: "grok", answer: "Second"),
            .init(asked: "Continue", agent: "grok"),
        ])
        for turn in 2...3 {
            let command = Phone.chatInvocation(agent: "grok", chat: chat, turn: turn)
            #expect(command.hasPrefix("grok --session-id "))
            #expect(command.contains("About the file"))
        }
        #expect(Phone.chatInvocation(agent: "grok", chat: chat, turn: 4).hasPrefix("grok --resume "))
        #expect(chat.startsSession(for: "claude", before: 4))
        let legacy = Chat(turns: [.init(asked: first, answer: "Seen")])
        #expect(!legacy.startsSession(for: "claude", before: 2))
        #expect(legacy.startsSession(for: "grok", before: 2))
    }

    @Test func contextBoundsAndEncodesEarlierResponses() {
        let chat = Chat(turns: [
            .init(asked: "oversized-message", agent: "agent", answer: String(repeating: "🎈", count: 1050)),
            .init(asked: first, agent: "agent", answer: "one\n\u{1b}two"),
            .init(asked: next, agent: "agent", failed: true, answer: Phone.noAnswer),
        ])
        let text = chat.recentContext(for: "agent", before: 3)
        #expect(text.contains("one"))
        #expect(!text.contains("oversized-message"))
        #expect(!text.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains))
        #expect(chat.recentContext(for: "agent", before: 4).isEmpty)
    }

    @Test func failureHelpDoesNotCopyCustomArgumentsIntoTheChat() {
        #expect(Phone.nothingSaid(by: "codex").contains("Git repository"))
        #expect(!Phone.nothingSaid(by: "custom --key private-value").contains("private-value"))
    }

    #if os(macOS)
    @Test func theShellHandsOffOneLiteralPromptAndRecordsItsAnswer() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let prompt = "What's \"new\"? $(echo sample)\nSecond line"
        for agent in ["codex", "opencode", "claude", "gemini", "agy", "agent", "grok"] {
            let chat = Chat(name: agent, turns: [.init(asked: prompt, agent: agent)])
            let command = Phone.chatCommand(agent: agent, chat: chat, turn: 1, tag: "sample")
            let shell = Process()
            shell.executableURL = URL(fileURLWithPath: "/bin/sh")
            shell.currentDirectoryURL = folder
            shell.environment = ["PATH": "/bin:/usr/bin"]
            shell.arguments = ["-c", "\(agent)() { for arg do last=$arg; done; printf '%s' \"$last\"; }; " + command]
            try shell.run()
            shell.waitUntilExit()
            #expect(shell.terminationStatus == 0)
            let page = try String(contentsOf: folder.appendingPathComponent("Chats/\(agent).md"), encoding: .utf8)
            #expect(Phone.answer(in: page, tag: "sample") == prompt)
        }
    }
    #endif
}
