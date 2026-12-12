import Foundation

extension Phone {
    static func chatProgram(_ agent: String) -> String? {
        switch agent {
        case "codex", "opencode", "gemini", "agy", "antigravity", "agent", "cursor-agent", "grok", "claude":
            return agent
        default:
            return nil
        }
    }

    /// The program and arguments for one non-interactive turn. Interactive
    /// sessions continue to run the command the person typed in the inbox.
    static func chatInvocation(agent: String, chat: Chat, turn: Int) -> String {
        let prompt = chat.turns[turn - 1].asked
        let about = chat.about.map { "About the file \"\($0)\": " } ?? ""
        switch agent {
        case "codex", "opencode", "gemini", "agy", "antigravity", "agent", "cursor-agent":
            let command = switch agent {
            case "codex": "codex exec"
            case "opencode": "opencode run"
            default: "\(agent) -p"
            }
            let context = chat.recentContext(for: agent, before: turn)
            return "\(command) \(quoted(argument(context + about + prompt)))"
        default:
            let starts = chat.startsSession(for: agent, before: turn)
            let session = chat.id.uuidString.lowercased()
            let which = starts ? "--session-id \(session)" : "--resume \(session)"
            let text = starts ? about + prompt : prompt
            if agent == "grok" {
                // Grok's -p takes a value. Place the session options before it.
                return "grok \(which) -p \(quoted(argument(text)))"
            }
            // Claude Code and existing custom commands use the original contract.
            return "\(agent) -p \(which) \(quoted(argument(text)))"
        }
    }

    /// Shell quoting alone does not keep a leading hyphen from being parsed as an option.
    private static func argument(_ text: String) -> String {
        text.hasPrefix("-") ? " " + text : text
    }
}

extension Chat {
    func startsSession(for agent: String, before turn: Int) -> Bool {
        // Legacy turns used Claude's session contract. Custom commands retain
        // that contract without persisting their arguments.
        let program = agent == "claude" || agent == "grok" ? agent : nil
        return !turns.prefix(turn - 1).contains {
            $0.failed != true && ($0.agent == program || (agent == "claude" && $0.agent == nil))
        }
    }

    /// One-shot commands have no shared, client-chosen session ID. Include only
    /// complete, recent exchanges with this same program, bounded in UTF-8 bytes.
    /// A provider change or legacy turn without provenance ends the context.
    func recentContext(for agent: String, before turn: Int) -> String {
        var exchanges: [String] = []
        var remaining = 4096
        let encoder = JSONEncoder()
        for prior in turns.prefix(turn - 1).reversed() {
            guard prior.agent == agent, prior.failed != true, let answer = prior.answer else { break }
            // Encode control characters in model output before pasting into a terminal.
            guard prior.asked.utf8.count + answer.utf8.count <= remaining,
                let data = try? encoder.encode(["user": prior.asked, "assistant": answer]),
                data.count + 1 <= remaining
            else { break }
            remaining -= data.count + 1
            exchanges.append(String(decoding: data, as: UTF8.self))
        }
        guard !exchanges.isEmpty else { return "" }
        let messages = exchanges.reversed().joined(separator: ",")
        return "Previous messages (JSON) [\(messages)] Current message: "
    }
}
