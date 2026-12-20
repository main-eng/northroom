import Combine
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
        if let typing = phone.typing, typing.file == file, typing.target != .held {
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
            .background(.bar)
            .id(typing.target)
            .onChange(of: typing.before, initial: true) { _, before in
                guard let before else { return }
                text = before
                focused = true
            }
        }
    }
}

/// What a file's toolbar offers to change it: take changes back and make them again, turn a
/// picture or a film either way, show a file that is text as its source, and the text the file
/// holds about itself.
struct ChangeButtons: ToolbarContent {
    let item: Item
    /// Whether the file shows as its source, as View ▸ Show Source shows it on the computer.
    @Binding var asSource: Bool
    @Environment(Phone.self) private var phone

    private var turns: Bool {
        phone.canChange && (item.kind == "image" || item.kind == "video")
    }

    var body: some ToolbarContent {
        ToolbarItemGroup(placement: .primaryAction) {
            if phone.canTakeBack(in: item.id) {
                Button {
                    phone.takeBack(in: item.id)
                } label: {
                    Image(systemName: "arrow.uturn.backward")
                }
                .accessibilityLabel("Undo")
            }
            if phone.canMakeAgain(in: item.id) {
                Button {
                    phone.makeAgain(in: item.id)
                } label: {
                    Image(systemName: "arrow.uturn.forward")
                }
                .accessibilityLabel("Redo")
            }
            if turns {
                // A touch turns right, as it did; held, it offers either way, as the computer's
                // View menu does.
                Menu {
                    Button("Rotate Left", systemImage: "rotate.left") {
                        phone.turn(item.id, clockwise: false)
                    }
                    Button("Rotate Right", systemImage: "rotate.right") { phone.turn(item.id) }
                } label: {
                    Image(systemName: "rotate.right")
                } primaryAction: {
                    phone.turn(item.id)
                }
                .accessibilityLabel("Rotate")
            }
            if phone.sources[item.id] != nil {
                Button {
                    asSource.toggle()
                    if !asSource { phone.showAgain(item.id) }
                } label: {
                    Image(systemName: "chevron.left.forwardslash.chevron.right")
                        .symbolVariant(asSource ? .circle.fill : .none)
                }
                .accessibilityLabel(asSource ? "Hide Source" : "Show Source")
            }
            if case .text(let text, let labelled) = phone.held[item.id] {
                Button {
                    phone.type(over: .held, in: item.id, saying: text)
                } label: {
                    Image(systemName: labelled ? "info.circle" : "text.alignleft")
                }
                .accessibilityLabel(labelled ? "Details" : "Text")
                .sheet(isPresented: heldShown) {
                    HeldSheet(item: item, labelled: labelled)
                }
            }
        }
    }

    /// Whether the text the file holds is being typed in.
    private var heldShown: Binding<Bool> {
        Binding {
            phone.typing?.file == item.id && phone.typing?.target == .held
        } set: { shown in
            if !shown { phone.stopTyping() }
        }
    }
}

/// The text a file holds though it is not text, to type in: what a sound, a font or a film
/// says of itself as a form, a field to each line, and any other as its text.
private struct HeldSheet: View {
    let item: Item
    let labelled: Bool
    @Environment(Phone.self) private var phone
    @State private var text = ""
    @State private var details: [Detail] = []

    var body: some View {
        let typing = phone.typing
        NavigationStack {
            Group {
                if labelled {
                    Form {
                        Section {
                            ForEach($details) { $detail in
                                LabeledContent(detail.label) {
                                    TextField("", text: $detail.value)
                                        .multilineTextAlignment(.trailing)
                                        .autocorrectionDisabled()
                                }
                            }
                        } footer: {
                            if let refused = typing?.refused {
                                Text(refused).foregroundStyle(.red)
                            }
                        }
                    }
                } else {
                    VStack(alignment: .leading, spacing: 0) {
                        TextEditor(text: $text)
                            .font(.system(.footnote, design: .monospaced))
                            .autocorrectionDisabled()
                        if let refused = typing?.refused {
                            Text(refused).font(.footnote).foregroundStyle(.red).padding(10)
                        }
                    }
                }
            }
            .navigationTitle(item.name)
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { phone.stopTyping() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { phone.commit(typed) }.disabled(typing?.sending == true)
                }
            }
        }
        .onAppear {
            text = typing?.before ?? ""
            details = Detail.details(of: text) ?? []
        }
    }

    /// The file's text as it is typed now.
    private var typed: String {
        labelled ? Detail.text(text, saying: details) : text
    }
}

/// A text file: a page (Markdown) is read as it is laid out and typed in as it is written, and
/// any other text is typed in where it is shown. What is typed is written to the computer a
/// moment after the typing stops; there is no Save.
struct TextFile: View {
    let item: Item
    let url: URL
    let isPage: Bool
    @Environment(Phone.self) private var phone
    @State private var text = ""
    /// What the computer was last sent, or the file said when it was read.
    @State private var kept: String?
    @State private var typingIn = false
    /// The text the file's colours are of: what it held when the computer coloured it.
    @State private var colouredAs: String?

    var body: some View {
        Group {
            if !phone.canWrite {
                if isPage {
                    PageText(text: text, file: item.id)
                } else {
                    CodeText(text: text, colours: colours, colouredAs: colouredAs)
                }
            } else if isPage, !typingIn {
                PageText(text: text, file: item.id)
            } else if !isPage {
                CodeEditor(text: $text, colours: colours, colouredAs: colouredAs)
            } else {
                TextEditor(text: $text)
                    .font(isPage ? .body : .system(.footnote, design: .monospaced))
                    .autocorrectionDisabled(!isPage)
                    #if os(iOS)
                        .textInputAutocapitalization(isPage ? .sentences : .never)
                    #endif
                    .padding(.horizontal, 8)
                    .accessibilityIdentifier("text")
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { note }
        .toolbar {
            if isPage, phone.canWrite {
                ToolbarItem(placement: .primaryAction) {
                    Button(typingIn ? "Done" : "Edit") { typingIn.toggle() }
                }
            }
            if phone.canWrite, !isPage || typingIn {
                ToolbarItemGroup(placement: .primaryAction) { TypingHistory() }
            }
        }
        .task {
            guard kept == nil else { return }
            text = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
            kept = text
            if !isPage { phone.askColours(of: item.id) }
        }
        // Colours of the file as the computer holds it, which is what was last read or saved
        // here, unless someone else wrote it since.
        .onChange(of: phone.colouredFiles[item.id]) { _, coloured in
            guard case .coloured(let units, _) = coloured, let kept, kept.utf16.count == units
            else { return }
            colouredAs = kept
        }
        // Written a second after the typing stops, as the computer's own views save.
        .task(id: text) {
            guard kept != nil, text != kept else { return }
            try? await Task.sleep(for: .seconds(1))
            if !Task.isCancelled { save() }
        }
        .onDisappear { save() }
    }

    /// The file's colours, once the computer has sent them.
    private var colours: CodeColours? {
        guard case .coloured(_, let colours) = phone.colouredFiles[item.id] else { return nil }
        return colours
    }

    private func save() {
        guard let kept, text != kept, phone.saves[item.id] != .kept else { return }
        self.kept = text
        phone.save(text, of: item)
    }

    /// What is said over the text when a save did not go through.
    @ViewBuilder private var note: some View {
        switch phone.saves[item.id] {
        case .kept:
            HStack {
                Text("This file changed on the computer.").font(.footnote)
                Spacer()
                Button("Reload") { phone.reload(item) }.font(.footnote.bold())
            }
            .padding(10)
            .background(.yellow.opacity(0.25))
        case .failed:
            Text("The computer could not save this.")
                .font(.footnote)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
                .background(.red.opacity(0.2))
        case .saving, .saved, nil: EmptyView()
        }
    }
}

/// Undo and redo for words typed in a text view, as many steps as the system's text view keeps,
/// each step saved as any typing is.
private struct TypingHistory: View {
    @Environment(\.undoManager) private var undoManager
    /// Counts changes to what can be undone, so the buttons are drawn again.
    @State private var steps = 0

    var body: some View {
        let _ = steps
        Button {
            undoManager?.undo()
        } label: {
            Image(systemName: "arrow.uturn.backward")
        }
        .accessibilityLabel("Undo")
        .disabled(undoManager?.canUndo != true)
        Button {
            undoManager?.redo()
        } label: {
            Image(systemName: "arrow.uturn.forward")
        }
        .accessibilityLabel("Redo")
        .disabled(undoManager?.canRedo != true)
        // Only what changes the steps: a checkpoint comes at every turn of the run loop, and
        // drawing again on it would draw again for ever.
        .onReceive(TypingHistory.changes) { _ in steps += 1 }
    }

    /// What tells that the steps to undo or redo changed.
    private static let changes = Publishers.MergeMany(
        [.NSUndoManagerDidCloseUndoGroup, .NSUndoManagerDidUndoChange, .NSUndoManagerDidRedoChange]
            .map { NotificationCenter.default.publisher(for: $0) })
}
