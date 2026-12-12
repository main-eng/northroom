import PhoneLink
import SwiftUI

struct SessionRow: View {
    let session: Session

    var body: some View {
        HStack(spacing: 12) {
            Circle().fill(colour).frame(width: 10, height: 10)
            VStack(alignment: .leading, spacing: 2) {
                Text(session.name)
                Text(detail).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
            }
        }
    }

    private var detail: String {
        switch session.activity {
        case .needsYou: "Needs you"
        case .finished: "Finished"
        default: session.doing.isEmpty ? (session.agent.isEmpty ? "Shell" : session.agent) : session.doing
        }
    }

    private var colour: Color {
        switch session.activity {
        case .needsYou: .orange
        case .finished: .green
        case .working: .blue
        case .idle: .gray.opacity(0.4)
        }
    }
}
