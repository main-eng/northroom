import PhoneLink
import SwiftUI

struct SessionRow: View {
    let session: Session
    @Environment(\.skin) private var skin

    var body: some View {
        HStack(spacing: 12) {
            Circle().fill(colour).frame(width: 10, height: 10)
            VStack(alignment: .leading, spacing: 2) {
                Text(Phone.title(of: session)).lineLimit(1)
                Text(detail).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
            }
        }
    }

    private var detail: String {
        let state: String? =
            switch session.activity {
            case .needsYou: "Needs you"
            case .finished: "Finished"
            default: nil
            }
        if Phone.task(of: session) != nil {
            return [state, session.agent.isEmpty ? nil : session.agent, Phone.place(of: session)]
                .compactMap { $0 }.joined(separator: " · ")
        }
        return state ?? (session.doing.isEmpty ? (session.agent.isEmpty ? "Shell" : session.agent) : session.doing)
    }

    /// The state's colour in the computer's skin (`Skin`).
    private var colour: Color {
        switch session.activity {
        case .needsYou: skin.needsYou
        case .finished: skin.finished
        case .working: skin.working
        case .idle: skin.idle.opacity(0.4)
        }
    }
}
