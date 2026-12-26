import PhoneLink
import SwiftUI

/// What a session's agent asks the person, answered here as on the computer: every choice it
/// gives with a request for leave, or its questions one at a time. The answer goes to the
/// computer, whose bridge answers the agent as if it had been pressed there. A computer from before
/// offers a grant for this once and a rejection alone.
struct AskingView: View {
    let session: Session
    let asked: Asked
    /// Opens the session, where questions are answered; `nil` in the session itself.
    var open: (() -> Void)? = nil

    var body: some View {
        if let questions = asked.questions {
            if let open {
                QuestionsCard(session: session, asked: asked, questions: questions, open: open)
            } else {
                QuestionsView(session: session, asked: asked, questions: questions)
            }
        } else {
            LeaveView(session: session, asked: asked)
        }
    }
}

/// Who asks: the session's agent, else the session.
private func asker(_ session: Session) -> String {
    session.agent.isEmpty ? session.name : session.agent
}

/// A request for leave. What would be done is read before any choice is offered, unless all of
/// it is a short title: then the choices are on the card.
private struct LeaveView: View {
    let session: Session
    let asked: Asked
    @Environment(Phone.self) private var phone
    @State private var inspecting = false
    /// The lasting choice touched once.
    @State private var sure: Int?
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label(asker(session), systemImage: "hand.raised")
                .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            Text(asked.title.isEmpty ? "Permission requested" : asked.title)
                .font(.headline).lineLimit(3)
            if showsAll {
                choices
            } else {
                Button("Review request") { inspecting = true }.font(.subheadline).foregroundStyle(.tint)
            }
            if let error { Text(error).font(.footnote).foregroundStyle(.red) }
        }
        .padding(16).frame(maxWidth: .infinity, alignment: .leading)
        .background(.bubble, in: .bubble)
        .buttonStyle(.borderless)
        .sheet(isPresented: $inspecting) {
            NavigationStack {
                ScrollView {
                    VStack(alignment: .leading, spacing: 16) {
                        Text(session.folder).font(.subheadline).foregroundStyle(.secondary)
                        Text(asked.title).font(.headline)
                        if let detail = asked.detail, !detail.isEmpty {
                            ReviewDetail(text: detail)
                        }
                        if let error { Text(error).foregroundStyle(.red) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading).padding()
                }
                .navigationTitle("Review request")
                #if os(iOS)
                    .navigationBarTitleDisplayMode(.inline)
                #endif
                .toolbar { Button("Close") { inspecting = false } }
                .safeAreaInset(edge: .bottom) { choices.padding().onBar() }
                .onGround()
            }
            .givesWay()
        }
    }

    /// Whether the card shows all there is to read: no step's holdings, and a short title.
    private var showsAll: Bool { (asked.detail ?? "").isEmpty && asked.title.count < 70 }

    /// Every choice, by its place in what the agent gives, which is what answers it. Those for this
    /// once are side by side, the one the computer lights on the right, where the thumb is; where
    /// their names don't fit so, and where there are more than two, one above another as the agent
    /// has them. One that lasts stands apart under them.
    private var choices: some View {
        let all = Array((asked.choices ?? []).enumerated())
        let once = all.filter { !$0.element.lasts }
        return VStack(spacing: 4) {
            if once.count > 2 {
                VStack(spacing: 8) { ForEach(once, id: \.offset) { button($0, $1, lines: 2) } }
            } else {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) { ForEach(once.reversed(), id: \.offset) { button($0, $1, lines: 1) } }
                    VStack(spacing: 8) { ForEach(once, id: \.offset) { button($0, $1, lines: 2) } }
                }
            }
            ForEach(all.filter(\.element.lasts), id: \.offset) { lasting($0, $1) }
        }
        .controlSize(.large)
        .disabled(busy || phone.state != .connected)
    }

    @ViewBuilder private func button(_ at: Int, _ choice: Asked.Choice, lines: Int) -> some View {
        let button = Button {
            pick(at)
        } label: {
            Text(choice.name).lineLimit(lines).frame(maxWidth: .infinity)
        }
        if at == 0 {
            button.modifier(Filled())
        } else {
            button.buttonStyle(.bordered)
        }
    }

    /// A choice that lasts is easy to touch by mistake and hard to take back, so it is touched twice.
    private func lasting(_ at: Int, _ choice: Asked.Choice) -> some View {
        Button {
            if sure == at { pick(at) } else { sure = at }
        } label: {
            Text(sure == at ? choice.again : choice.name)
                .font(.footnote.weight(sure == at ? .semibold : .regular))
                .lineLimit(2)
                .frame(maxWidth: .infinity, minHeight: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(sure == at ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
        .task(id: sure) {
            // Not touched again, it was not meant.
            guard sure == at, (try? await Task.sleep(for: .seconds(4))) != nil else { return }
            sure = nil
        }
    }

    private func pick(_ at: Int) {
        busy = true
        error = nil
        Task {
            if await phone.answer(session.id, asked: asked, with: .choice(at)) {
                inspecting = false
            } else {
                busy = false
                error = "Couldn’t send this answer. Check the latest request on your computer."
            }
        }
    }
}

extension Asked.Choice {
    /// Whether it gives leave for more than this once. The computer does not say, so its name does:
    /// one that is missed stands with the others, as all did.
    var lasts: Bool {
        let name = name.lowercased().replacingOccurrences(of: "’", with: "'")
        return ["always", "don't ask again", "this session", "auto-accept", "bypass"].contains(where: name.contains)
    }

    /// What it says once it was touched.
    fileprivate var again: String {
        name.hasPrefix("Always") ? "Tap again to a" + name.dropFirst() : "Tap again: \(name)"
    }
}

/// The agent's questions on the inbox's card: what it asks first, and a way into the session,
/// where they are answered.
private struct QuestionsCard: View {
    let session: Session
    let asked: Asked
    let questions: [Asked.Question]
    let open: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label(asker(session), systemImage: "questionmark.bubble")
                .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            Text(questions.first?.text ?? asked.title).font(.headline).lineLimit(3)
            Button(questions.count > 1 ? "Answer \(questions.count) questions" : "Answer", action: open)
                .modifier(Filled()).controlSize(.large)
        }
        .padding(16).frame(maxWidth: .infinity, alignment: .leading)
        .background(.bubble, in: .bubble)
    }
}

/// The agent's questions, asked one at a time as the computer asks them: an answer it offers
/// is picked with a touch, or ticked where any number may be, and the person's own words are
/// typed where they may be. The answers go together once the last question has one.
private struct QuestionsView: View {
    let session: Session
    let asked: Asked
    let questions: [Asked.Question]
    @Environment(Phone.self) private var phone
    /// The question asked now, and the answers to those before it.
    @State private var at = 0
    @State private var answers: [Asked.Answer] = []
    /// The answers ticked of a question that takes any number, and the words typed.
    @State private var ticked: Set<Int> = []
    @State private var typed = ""
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Label(asker(session), systemImage: "questionmark.bubble")
                Spacer()
                if at > 0 {
                    Button("Back", systemImage: "chevron.left", action: back).labelStyle(.iconOnly)
                }
                if questions.count > 1 { Text("\(at + 1) of \(questions.count)") }
            }
            .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            if let question = questions.indices.contains(at) ? questions[at] : nil {
                Text(question.text).font(.headline).fixedSize(horizontal: false, vertical: true)
                ForEach(Array(question.picks.enumerated()), id: \.offset) { place, pick in
                    PickRow(pick: pick, many: question.takesMany, ticked: ticked.contains(place)) {
                        tap(place, of: question)
                    }
                }
                if question.words != nil { own(question) }
                ending(question)
            } else {
                // Nothing the computer can ask here: the form is sent as it is.
                Button("Done") { answered(Asked.Answer()) }.modifier(Filled())
            }
            if busy { ProgressView().frame(maxWidth: .infinity) }
            if let error { Text(error).font(.footnote).foregroundStyle(.red) }
        }
        .padding(16).frame(maxWidth: .infinity, alignment: .leading)
        .background(.bubble, in: .bubble)
        .disabled(busy || phone.state != .connected)
    }

    /// The field for the person's own words, and, where one answer is taken, the button that
    /// gives them as it.
    private func own(_ question: Asked.Question) -> some View {
        HStack(spacing: 8) {
            TextField(question.picks.isEmpty ? "Your answer" : "Your own answer", text: $typed, axis: .vertical)
                .lineLimit(1...4)
                .onSubmit { if !question.takesMany { give(question) } }
                #if os(iOS)
                    .keyboardType(question.words == "words" ? .default : .numbersAndPunctuation)
                #endif
                .padding(.horizontal, 12).padding(.vertical, 9)
                .overlay(RoundedRectangle(cornerRadius: 10).stroke(.quaternary))
                .accessibilityIdentifier("Own answer")
            if !question.takesMany {
                Button("Send answer", systemImage: "arrow.up.circle.fill") { give(question) }
                    .labelStyle(.iconOnly).font(.title).foregroundStyle(.tint)
                    .disabled(question.inWords(typed) == nil)
            }
        }
    }

    /// What ends a question that takes any number of answers, and passes over one with none
    /// offered while nothing is typed.
    @ViewBuilder private func ending(_ question: Asked.Question) -> some View {
        if question.takesMany {
            Button {
                give(question)
            } label: {
                Text("Done").frame(maxWidth: .infinity)
            }
            .modifier(Filled()).controlSize(.large)
            .disabled(!typed.isEmpty && question.inWords(typed) == nil)
        } else if question.picks.isEmpty && question.inWords(typed) == nil {
            Button("Skip") { answered(Asked.Answer()) }.font(.subheadline).foregroundStyle(.tint)
        }
    }

    private func tap(_ place: Int, of question: Asked.Question) {
        guard question.takesMany else { return answered(Asked.Answer(picks: [place])) }
        if ticked.remove(place) == nil { ticked.insert(place) }
    }

    /// Gives what is ticked and typed as the answer to `question`.
    private func give(_ question: Asked.Question) {
        let words = question.inWords(typed)
        guard question.takesMany || words != nil else { return }
        answered(Asked.Answer(picks: ticked.sorted(), words: words))
    }

    /// Keeps `answer` and asks the next question, or sends the answers after the last.
    private func answered(_ answer: Asked.Answer) {
        answers.append(answer)
        ticked = []
        typed = ""
        guard at + 1 >= questions.count else {
            at += 1
            return
        }
        busy = true
        error = nil
        Task {
            if !(await phone.answer(session.id, asked: asked, with: .answers(answers))) {
                busy = false
                error = "Couldn’t send your answers. Check the latest question on your computer."
                back(to: answers.count - 1)
            }
        }
    }

    /// Asks the question before again, as it was answered.
    private func back() {
        at -= 1
        back(to: at)
    }

    /// Takes back the answers from question `place` on, showing what it was given.
    private func back(to place: Int) {
        guard answers.indices.contains(place) else { return }
        let given = answers[place]
        answers.removeSubrange(place...)
        ticked = Set(given.picks)
        typed = given.words ?? ""
    }
}

/// One answer a question offers: its words and what it says of itself, ticked or not where any
/// number may be picked.
private struct PickRow: View {
    let pick: Asked.Pick
    let many: Bool
    let ticked: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                if many {
                    Image(systemName: ticked ? "checkmark.circle.fill" : "circle")
                        .foregroundStyle(ticked ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(pick.name)
                    if let about = pick.about, !about.isEmpty {
                        Text(about).font(.footnote).foregroundStyle(.secondary)
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12).padding(.vertical, 10)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(.quaternary))
        .accessibilityAddTraits(ticked ? .isSelected : [])
    }
}

/// Display the bridge's fenced code literally. Preserve every command and
/// every change marker, including lines the Markdown renderer would interpret.
private struct ReviewDetail: View {
    let text: String

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Array(sections.enumerated()), id: \.offset) { _, section in
                if section.code {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(Array(section.lines.enumerated()), id: \.offset) { _, line in
                            Text(verbatim: line)
                                .foregroundStyle(colour(line, diff: section.diff))
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .font(.system(.callout, design: .monospaced))
                    .padding(12).background(.bubble, in: RoundedRectangle(cornerRadius: 12))
                } else {
                    Text(verbatim: section.lines.joined(separator: "\n")).font(.subheadline.weight(.medium))
                }
            }
        }.textSelection(.enabled)
    }

    private func colour(_ line: String, diff: Bool) -> Color {
        if diff && line.hasPrefix("-") { return .red }
        if diff && line.hasPrefix("+") { return .green }
        return .primary
    }

    private struct Section {
        var lines: [String]
        var code = false
        var diff = false
    }

    private var sections: [Section] {
        var sections = [Section]()
        let lines = text.components(separatedBy: "\n")
        var index = 0
        while index < lines.count {
            let line = lines[index]
            let fence = String(line.prefix(while: { $0 == "`" }))
            index += 1
            if fence.count >= 3, ["", "diff", "json"].contains(String(line.dropFirst(fence.count))),
                let end = lines[index...].firstIndex(of: fence)
            {
                sections.append(Section(lines: Array(lines[index..<end]), code: true, diff: line.hasSuffix("diff")))
                index = end + 1
            } else if !line.isEmpty {
                let path = fence.count == 1 && line.hasSuffix("`") && line.count > 2
                sections.append(Section(lines: [path ? String(line.dropFirst().dropLast()) : line]))
            }
        }
        return sections
    }
}
