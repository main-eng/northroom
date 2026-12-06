import PhoneLink
import SwiftUI

/// Every session running on the computer, the ones that need the person first (the computer's
/// order), and a way to start a plain terminal.
struct SessionsScreen: View {
    @Environment(Phone.self) private var phone

    var body: some View {
        List(phone.running) { session in
            NavigationLink(value: session.id) { SessionRow(session: session) }
        }
        .overlay {
            if phone.state != .connected {
                Reaching()
            } else if phone.running.isEmpty {
                ContentUnavailableView(
                    "No sessions running", systemImage: "terminal",
                    description: Text("Start one with the plus."))
            }
        }
        .navigationTitle("Sessions")
        .toolbar {
            Button("New Terminal", systemImage: "plus") { Task { await phone.start() } }
                .disabled(phone.state != .connected)
        }
    }
}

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
