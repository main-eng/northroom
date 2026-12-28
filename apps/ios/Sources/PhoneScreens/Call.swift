import Foundation
import PhoneLink
import SwiftUI

/// A call with an agent by the voice its maker gives it (ADR-0035): what is said goes between this
/// phone and that maker, and what the agent does for it comes in the conversation. The computer
/// passes on what the two find each other by, and nothing of the sound.
@MainActor @Observable
final class Call {
    enum Stands: Equatable {
        case connecting
        case on(since: Date)
    }

    let id = UUID().uuidString
    let session: String
    /// The conversation it is in, as the computer names it.
    let conversation: String
    fileprivate(set) var stands = Stands.connecting
    /// The person is not heard.
    var muted = false {
        didSet { line.mute(muted) }
    }
    @ObservationIgnored fileprivate let line: any CallLine
    /// The computer was asked for it, and has not said it is over.
    @ObservationIgnored fileprivate var known = false
    /// The computer said what to connect by.
    @ObservationIgnored fileprivate var answered = false

    init(session: String, conversation: String, line: any CallLine) {
        (self.session, self.conversation, self.line) = (session, conversation, line)
    }
}

/// What carries the sound of a call.
@MainActor protocol CallLine: AnyObject {
    /// Told once the sound goes, and once it goes no more.
    var changed: ((_ on: Bool) -> Void)? { get set }
    /// Whether the person lets the app hear them. They are asked the first time.
    func mayHear() async -> Bool
    /// What the other end is to connect by.
    func offer() async throws -> String
    func connect(by answer: String) async throws
    func mute(_ muted: Bool)
    func close()
}

/// Why a call ended other than by the person, in the words they read.
struct CallFailure: Error, Equatable {
    var session = ""
    let why: String

    static let notHeard = Self(why: "Northroom can’t hear you. Allow the microphone for it in Settings.")
    static let unanswered = Self(why: "The call didn’t connect. Try again.")
    static let lost = Self(why: "The call was cut off.")
}

extension Phone {
    /// How long a call may take to connect once the computer has it.
    private static let connectsWithin = Duration.seconds(25)

    #if os(iOS)
        static let soundLine: (@MainActor () -> any CallLine)? = { SoundLine() }
    #else
        static let soundLine: (@MainActor () -> any CallLine)? = nil
    #endif

    /// Whether the agent of `session` can be called from here.
    func offersCall(in session: String) -> Bool {
        lineForCall != nil && can.contains("call") && voices[session]?.offers == true
    }

    /// Calls the agent of `session`. One call is on at a time.
    func startCall(in session: String) {
        guard offersCall(in: session), let line = lineForCall?(),
            let conversation = sessions.first(where: { $0.id == session })?.bridge, !conversation.isEmpty
        else { return }
        hangUp()
        let call = Call(session: session, conversation: conversation, line: line)
        (self.call, callFailed) = (call, nil)
        line.changed = { [weak self, weak call] on in
            guard let self, let call else { return }
            guard on else { return end(call, .lost) }
            // It may have been lost for a moment and be back.
            if call.stands == .connecting { call.stands = .on(since: .now) }
        }
        Task { await connect(call) }
    }

    private func connect(_ call: Call) async {
        guard await call.line.mayHear() else { return end(call, .notHeard) }
        guard let offer = try? await call.line.offer() else { return end(call, .unanswered) }
        guard self.call === call else { return }
        call.known = true
        let asks = Ask.call(
            token: call.id, session: call.session, conversation: call.conversation, offer: offer)
        guard await request(asks, token: call.id) != nil else { return end(call, .unanswered) }
        try? await Task.sleep(for: Self.connectsWithin)
        if call.stands == .connecting { end(call, .unanswered) }
    }

    /// The person ends the call.
    func hangUp() {
        if let call { end(call, nil) }
    }

    private func end(_ call: Call, _ failure: CallFailure?) {
        guard self.call === call else { return }
        self.call = nil
        call.line.changed = nil
        call.line.close()
        if call.known {
            send(.hangUp(token: call.id, session: call.session, conversation: call.conversation))
        }
        // Its conversation was still told of for the call alone.
        if tellsOfTheSaid, hearing == nil { send(.hear(session: nil)) }
        if let failure { callFailed = CallFailure(session: call.session, why: failure.why) }
    }

    /// The computer said how the voice of `session`'s agent stands.
    func tookVoice(_ voice: AgentVoice, of session: String) {
        voices[session] = voice
        guard let call, call.session == session else { return }
        guard let told = voice.call, told.id == call.id else {
            // Until this one is known there, what is told of is the one before it.
            if call.answered { end(call, nil) }
            return
        }
        if let over = told.over {
            call.known = false
            end(call, over.isEmpty ? nil : CallFailure(why: over))
        } else if let answer = told.answer, !call.answered {
            call.answered = true
            Task {
                do { try await call.line.connect(by: answer) } catch { end(call, .unanswered) }
            }
        }
    }

    /// A call ends with its session. A computer whose app is quitting says for a moment that none
    /// run (`forgetEnded`), and the agent goes on.
    func endCallOfEnded() {
        guard let call, !sessions.isEmpty, !sessions.contains(where: { $0.id == call.session }) else { return }
        call.known = false
        end(call, nil)
    }
}

/// The call in the place of the message box, while it is on: whether the person is heard, how it
/// stands, and its end.
struct CallBar: View {
    let call: Call
    @Environment(Phone.self) private var phone

    var body: some View {
        HStack(spacing: 6) {
            Button { call.muted.toggle() } label: {
                Image(systemName: call.muted ? "mic.slash.fill" : "mic.fill")
                    .frame(width: 44, height: 48)
            }
            .foregroundStyle(call.muted ? AnyShapeStyle(.secondary) : AnyShapeStyle(.tint))
            .accessibilityLabel(call.muted ? "Unmute" : "Mute")
            stands.frame(maxWidth: .infinity, alignment: .leading)
            Button { phone.hangUp() } label: {
                Image(systemName: "phone.down.circle.fill").font(.system(size: 34))
                    .symbolRenderingMode(.palette).foregroundStyle(.white, .red)
                    .frame(width: 44, height: 48)
            }
            .accessibilityLabel("End call")
        }
        .padding(.leading, 4).padding(.trailing, 5)
        .glass(in: RoundedRectangle(cornerRadius: 25, style: .continuous))
        .padding(.horizontal, 12).padding(.vertical, 8)
    }

    @ViewBuilder private var stands: some View {
        switch call.stands {
        case .connecting: Text("Calling…").foregroundStyle(.secondary)
        case .on(let since):
            HStack {
                Text(call.muted ? "Muted" : "Just talk")
                Spacer()
                Text(since, style: .timer).monospacedDigit().foregroundStyle(.secondary)
            }
        }
    }
}

/// The call while its conversation is not on screen. The person is still heard, so every screen says
/// so and can end it.
struct CallPill: View {
    @Environment(Phone.self) private var phone

    var body: some View {
        if let call = phone.call, phone.hearing != call.session {
            Button { phone.hangUp() } label: {
                Label("End call", systemImage: "phone.down.fill")
                    .font(.subheadline.weight(.semibold)).foregroundStyle(.white)
                    .padding(.horizontal, 14).padding(.vertical, 8)
                    .background(.red, in: .capsule)
            }
            .padding(.top, 4)
        }
    }
}
