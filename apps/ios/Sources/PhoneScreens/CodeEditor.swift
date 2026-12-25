import PhoneLink
import SwiftUI

#if canImport(UIKit)
    import UIKit

    /// A source file typed in where it is shown, in the colours the computer sent for it, as the
    /// computer's own source view is (ADR-0015): monospace, no autocorrection, the system's own
    /// selection, keyboard, undo and VoiceOver. Words typed take the colour of what they are
    /// typed into, and what is either side of a change keeps its colours, until the colours of
    /// the file as saved come.
    struct CodeEditor: UIViewRepresentable {
        @Binding var text: String
        /// The file's colours, and the text they are of.
        let colours: CodeColours?
        let colouredAs: String?
        @Environment(\.colorScheme) private var scheme
        @Environment(\.dynamicTypeSize) private var typeSize
        @Environment(\.skin) private var skin

        /// The size code is set at before the person's text size, as a page's code is.
        private static let size = WordsLook.code.size

        func makeCoordinator() -> Coordinator { Coordinator() }

        func makeUIView(context: Context) -> UITextView {
            let view = UITextView()
            view.delegate = context.coordinator
            view.autocorrectionType = .no
            view.autocapitalizationType = .none
            view.spellCheckingType = .no
            view.smartQuotesType = .no
            view.smartDashesType = .no
            view.smartInsertDeleteType = .no
            view.backgroundColor = .clear
            view.alwaysBounceVertical = true
            view.keyboardDismissMode = .interactive
            view.textContainerInset = UIEdgeInsets(top: 8, left: 8, bottom: 8, right: 8)
            view.accessibilityIdentifier = "text"
            return view
        }

        func updateUIView(_ view: UITextView, context: Context) {
            let coordinator = context.coordinator
            coordinator.editor = self
            let fonts = fonts(for: view.traitCollection)
            let ink = Inks(skin).text
            if view.text != text {
                let selection = view.selectedRange
                view.attributedText = NSAttributedString(
                    string: text, attributes: [.font: fonts.plain, .foregroundColor: ink])
                coordinator.applied = nil
                let at = min(selection.location, view.text.utf16.count)
                view.selectedRange = NSRange(location: at, length: 0)
            }
            let wanted = Applied(
                colours: colours, colouredAs: colouredAs, dark: scheme == .dark,
                typeSize: typeSize, ink: ink)
            guard coordinator.applied != wanted else { return }
            coordinator.applied = wanted
            let spans =
                colours?.inked(dark: wanted.dark).spans(
                    over: view.text, colouredAs: colouredAs ?? "")
                ?? []
            let selection = view.selectedRange
            CodeInk.apply(spans, to: view.textStorage, fonts: fonts, ink: ink)
            view.typingAttributes = [.font: fonts.plain, .foregroundColor: ink]
            view.selectedRange = selection
        }

        private func fonts(for traits: UITraitCollection) -> (plain: UIFont, bold: UIFont) {
            let size = UIFontMetrics(forTextStyle: .body).scaledValue(
                for: CodeEditor.size, compatibleWith: traits)
            return (
                Faces.uiFont(size: size, weight: 400, mono: true),
                Faces.uiFont(size: size, weight: 700, mono: true)
            )
        }

        /// What the text view's colours were last set from.
        struct Applied: Equatable {
            var colours: CodeColours?
            var colouredAs: String?
            var dark: Bool
            var typeSize: DynamicTypeSize
            var ink: UIColor
        }

        final class Coordinator: NSObject, UITextViewDelegate {
            var editor: CodeEditor?
            var applied: Applied?

            func textViewDidChange(_ view: UITextView) {
                guard view.markedTextRange == nil else { return }
                editor?.text = view.text
            }

            func textViewDidEndEditing(_ view: UITextView) {
                editor?.text = view.text
            }
        }
    }
#else
    /// Off a phone the source is typed in the system's own editor, uncoloured.
    struct CodeEditor: View {
        @Binding var text: String
        let colours: CodeColours?
        let colouredAs: String?

        var body: some View {
            TextEditor(text: $text).font(.system(.footnote, design: .monospaced))
        }
    }
#endif

/// A source file to read, from a computer that takes no writes: its text in its colours.
struct CodeText: View {
    let text: String
    let colours: CodeColours?
    let colouredAs: String?
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        ScrollView {
            Text(shown)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding()
        }
    }

    private var shown: AttributedString {
        let spans =
            colours?.inked(dark: scheme == .dark).spans(over: text, colouredAs: colouredAs ?? "")
            ?? []
        return CodeInk.attributed(text, spans: spans, font: .system(.footnote, design: .monospaced))
    }
}
