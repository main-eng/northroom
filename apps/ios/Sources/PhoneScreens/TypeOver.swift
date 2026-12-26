import PhoneLink
import SwiftUI

/// The field over the keyboard that types over a cell, a run of a document's text or a field
/// of a form: what it says now, to change and send. The computer makes the change and says
/// why when the file cannot take it.
struct TypeOverBar: View {
    let file: String
    @Environment(Phone.self) private var phone
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        if let typing = phone.typing, typing.file == file {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 10) {
                    if typing.before == nil, typing.refused == nil {
                        ProgressView()
                        Spacer()
                    } else if typing.before != nil {
                        TextField("", text: $text)
                            .textFieldStyle(.roundedBorder)
                            .focused($focused)
                            .submitLabel(.done)
                            .autocorrectionDisabled()
                            .onSubmit { phone.commit(text) }
                            .disabled(typing.sending)
                            .accessibilityIdentifier("type over")
                    } else {
                        Spacer()
                    }
                    Button {
                        phone.stopTyping()
                    } label: {
                        Image(systemName: "xmark.circle.fill").font(.title3)
                    }
                    .foregroundStyle(.secondary)
                    .accessibilityLabel("Cancel")
                }
                if let refused = typing.refused {
                    Text(refused).font(.footnote).foregroundStyle(.red)
                }
            }
            .padding(10)
            .onBar()
            .id(typing.target)
            .onChange(of: typing.before, initial: true) { _, before in
                guard let before else { return }
                text = before
                focused = true
            }
        } else if let why = phone.notMade[file] {
            HStack(spacing: 10) {
                Text(why).font(.footnote).foregroundStyle(.red)
                Spacer()
                Button("Close", systemImage: "xmark.circle.fill") { phone.notMade[file] = nil }
                    .labelStyle(.iconOnly)
                    .foregroundStyle(.secondary)
            }
            .padding(10)
            .onBar()
        }
    }
}

/// A text file, typed in where it is shown. What is typed is written to the computer a moment after
/// the typing stops; there is no Save. The system's own gestures take typing back.
struct TextFile: View {
    let item: Item
    let url: URL
    @Environment(Phone.self) private var phone
    @State private var text = ""
    /// What the computer was last sent, or the file said when it was read.
    @State private var kept: String?
    /// The text the file's colours are of: what it held when the computer coloured it.
    @State private var colouredAs: String?

    var body: some View {
        Group {
            if phone.canWrite {
                CodeEditor(text: $text, colours: colours, colouredAs: colouredAs)
            } else {
                CodeText(text: text, colours: colours, colouredAs: colouredAs)
            }
        }
        // It scrolls under what floats over it, but not under what is said over it.
        .ignoresSafeArea(.container, edges: isNoted ? [] : .top)
        .safeAreaInset(edge: .top, spacing: 0) { note }
        .task {
            guard kept == nil else { return }
            text = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
            kept = text
            phone.askColours(of: item.id)
        }
        // Colours of the file as the computer holds it, which is what was last read or saved
        // here, unless someone else wrote it since.
        .onChange(of: phone.colouredFiles[item.id]) { _, coloured in
            guard case .coloured(let units, _) = coloured, let kept, kept.utf16.count == units
            else { return }
            colouredAs = kept
        }
        .onChange(of: text) {
            guard let kept else { return }
            if text == kept { phone.typedIn.remove(item.id) } else { phone.typedIn.insert(item.id) }
        }
        // Written a second after the typing stops, as the computer's own views save.
        .task(id: text) {
            guard kept != nil, text != kept else { return }
            try? await Task.sleep(for: .seconds(1))
            if !Task.isCancelled { save() }
        }
        .onDisappear {
            save()
            phone.typedIn.remove(item.id)
        }
    }

    /// The file's colours, once the computer has sent them.
    private var colours: CodeColours? {
        guard case .coloured(_, let colours) = phone.colouredFiles[item.id] else { return nil }
        return colours
    }

    private func save() {
        guard let kept, text != kept, phone.saves[item.id] != .kept else { return }
        self.kept = text
        phone.save(text, typedIn: url, of: item)
    }

    private var isNoted: Bool {
        switch phone.saves[item.id] {
        case .kept, .failed: true
        default: false
        }
    }

    /// What is said over the text when a save did not go through.
    @ViewBuilder private var note: some View {
        switch phone.saves[item.id] {
        case .kept:
            HStack {
                Text("This file changed on the computer.").font(.footnote)
                Spacer()
                Button("Reload") { phone.reload(item) }.font(.footnote.bold()).foregroundStyle(.tint)
            }
            .padding(10)
            .background(.yellow.opacity(0.25))
        case .failed:
            Unsaved(words: "The computer could not save this.")
        case .saving, .saved, nil: EmptyView()
        }
    }
}

/// Says over a file that what was typed in it is not on the computer.
struct Unsaved: View {
    let words: String

    var body: some View {
        Text(words)
            .font(.footnote)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(10)
            .background(.red.opacity(0.2))
    }
}
