import PhoneLink
import SwiftUI

/// Mermaid diagrams, drawn where their source is written, as the computer draws them (ADR-0015):
/// in what an agent said, in a page, and a `.mmd` file. The computer lays a diagram out and sends
/// its drawing, asked for by its source, so this device reads no Mermaid.
extension Phone {
    /// Whether the computer draws diagrams for this device; one from before shows their source.
    public var drawsDiagrams: Bool { can.contains("diagrams") }

    /// A diagram by its source and what it is drawn on in each look.
    public struct DiagramKey: Hashable, Sendable {
        public var source: String
        public var light: Paper
        public var dark: Paper
    }

    /// What came of a diagram.
    public enum Diagram: Equatable, Sendable {
        /// It is asked for, by this token.
        case asked(String)
        case drawn(Sketches)
        /// It cannot be drawn, and why, in one line.
        case refused(String)
    }

    /// The most diagrams kept: past them the one asked for longest ago goes, and is asked for again
    /// where it is still shown.
    static let diagramsMost = 64

    /// What `source` drawn on `ground` goes by.
    func diagram(_ source: String, on ground: Ground) -> DiagramKey {
        let papers = ground.papers(in: looks)
        return DiagramKey(source: source, light: papers.light, dark: papers.dark)
    }

    /// Asks for `key`, once.
    func askDiagram(_ key: DiagramKey) {
        guard drawsDiagrams, link != nil, diagrams[key] == nil else { return }
        let token = UUID().uuidString
        diagrams[key] = .asked(token)
        diagramsAsked.append(key)
        if diagramsAsked.count > Phone.diagramsMost { diagrams[diagramsAsked.removeFirst()] = nil }
        send(.diagram(token: token, source: key.source, light: key.light, dark: key.dark))
    }

    func tookDiagram(_ token: String, _ came: Diagram) {
        guard let key = diagrams.first(where: { $0.value == .asked(token) })?.key else { return }
        diagrams[key] = came
    }

    /// What was asked on a link that ended is never answered: it is asked for again on the next.
    func forgetAskedDiagrams() {
        let unanswered = diagrams.filter { if case .asked = $0.value { true } else { false } }
        for key in unanswered.keys { diagrams[key] = nil }
        diagramsAsked.removeAll { unanswered[$0] != nil }
    }
}

/// How a code block or a file is known to be a diagram, as the computer knows it.
enum Mermaid {
    static let extensions: Set<String> = ["mmd", "mermaid"]

    /// Whether a block whose fence says `language` is one: its first word is `mermaid`.
    static func names(_ language: String?) -> Bool {
        language?.split(whereSeparator: { " \t,{".contains($0) }).first == "mermaid"
    }
}

/// A diagram where its source is written: `written`, that source as the place shows it, until the
/// drawing is here, where there is none, and once the person asks for it. A tap shows it large.
struct DiagramBlock<Written: View>: View {
    let source: String
    @ViewBuilder let written: () -> Written
    @Environment(Phone.self) private var phone
    @Environment(\.codeGround) private var ground
    @Environment(\.colorScheme) private var scheme
    /// The source is shown though it can be drawn, and stays while it is typed in.
    @State private var showsSource = false
    /// Why it was not drawn, when last asked for.
    @State private var why: String?
    @State private var isLarge = false

    /// What it is asked for by, and again once a link is there or the drawing was let go.
    private struct Wanted: Equatable {
        var key: Phone.DiagramKey
        var reached: Int
        var isMissing: Bool
        var showsSource: Bool
    }

    var body: some View {
        let key = phone.diagram(source, on: ground)
        let came = phone.diagrams[key]
        Group {
            if case .drawn(let sketches)? = came, !showsSource {
                picture(sketches.sketch(dark: scheme == .dark))
            } else {
                VStack(alignment: .leading, spacing: 4) {
                    written()
                    if let why, showsSource {
                        Text("Not drawn: \(why)").font(.caption).foregroundStyle(.secondary)
                    }
                    if showsSource {
                        Button("Show Diagram", systemImage: "point.3.connected.trianglepath.dotted") {
                            showsSource = false
                            why = nil
                        }
                        .font(.caption)
                    }
                }
            }
        }
        .task(
            id: Wanted(
                key: key, reached: phone.reached, isMissing: came == nil, showsSource: showsSource)
        ) {
            if !showsSource { phone.askDiagram(key) }
        }
        .onChange(of: refusal(came), initial: true) { _, reason in
            guard let reason else { return }
            why = reason
            showsSource = true
        }
    }

    /// Why it cannot be drawn, while its drawing is what is to be shown.
    private func refusal(_ came: Phone.Diagram?) -> String? {
        guard case .refused(let reason)? = came, !showsSource else { return nil }
        return reason
    }

    private func picture(_ sketch: Sketch) -> some View {
        // Whole, however wide it is: a part past the edge would be missed. A tap shows it large.
        DrawnSVG(svg: sketch.svg)
            .aspectRatio(sketch.width / max(sketch.height, 1), contentMode: .fit)
            .frame(maxWidth: sketch.width)
            .padding(10)
            .frame(maxWidth: .infinity)
            .background(ground, in: RoundedRectangle(cornerRadius: 6))
            .contentShape(Rectangle())
            .onTapGesture { isLarge = true }
            .accessibilityElement()
            .accessibilityLabel("Diagram")
            .accessibilityIdentifier("Diagram")
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { isLarge = true }
            .sheet(isPresented: $isLarge) {
                LargeDiagram(sketch: sketch) {
                    isLarge = false
                    showsSource = true
                }
                .givesWay()
            }
    }
}

/// A diagram as large as the screen; a pinch looks closer. Its source is a press away.
private struct LargeDiagram: View {
    let sketch: Sketch
    let showSource: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            DrawnSVG(svg: sketch.svg, zooms: true)
                .padding()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .onGround()
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                    ToolbarItem(placement: .primaryAction) { SourceButton(action: showSource) }
                }
        }
    }
}

/// Shows a diagram's source, as the computer's button on one does.
private struct SourceButton: View {
    let action: () -> Void

    var body: some View {
        Button("Show Source", systemImage: "chevron.left.forwardslash.chevron.right", action: action)
            .labelStyle(.iconOnly)
    }
}

/// A `.mmd` or `.mermaid` file: its diagram, and its source to type in a press away, or where it
/// cannot be drawn.
struct DiagramFile: View {
    let item: Item
    let url: URL
    @Environment(Phone.self) private var phone
    @Environment(\.colorScheme) private var scheme
    @State private var source: String?
    @State private var showsSource = false

    var body: some View {
        let key = source.map { phone.diagram($0, on: .screen) }
        let came = key.flatMap { phone.diagrams[$0] }
        Group {
            if case .drawn(let sketches)? = came, !showsSource {
                DrawnSVG(svg: sketches.sketch(dark: scheme == .dark).svg, zooms: true)
                    .padding()
                    .overlay(alignment: .bottomTrailing) {
                        SourceButton { showsSource = true }.buttonStyle(.bordered).padding()
                    }
            } else if isComing(came) {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                TextFile(item: item, url: url)
                    .safeAreaInset(edge: .bottom, spacing: 0) {
                        if case .refused(let why)? = came {
                            Text("Not drawn: \(why)")
                                .font(.caption).foregroundStyle(.secondary).padding()
                        }
                    }
                    .overlay(alignment: .bottomTrailing) {
                        if showsSource {
                            Button("Show Diagram") { showsSource = false }
                                .buttonStyle(.bordered).padding()
                        }
                    }
            }
        }
        // What was typed is in this device's copy of the file.
        .task(id: showsSource) {
            if !showsSource { source = try? String(contentsOf: url, encoding: .utf8) }
        }
        .task(id: [key.map(\.hashValue) ?? 0, phone.reached]) {
            if let key { phone.askDiagram(key) }
        }
    }

    /// Whether the drawing is on its way, or will be asked for.
    private func isComing(_ came: Phone.Diagram?) -> Bool {
        guard !showsSource, phone.drawsDiagrams, phone.link != nil else { return false }
        if case .asked? = came { return true }
        return came == nil
    }
}

#if canImport(UIKit)
    import WebKit

    /// An SVG the computer drew, by the system's web view, which draws every SVG here. It runs no
    /// script, asks for nothing and goes nowhere: the source came from an agent. As wide as its
    /// place; with `zooms` a pinch looks closer, and otherwise every touch is its place's own.
    struct DrawnSVG: UIViewRepresentable {
        let svg: String
        var zooms = false

        func makeCoordinator() -> Coordinator { Coordinator() }

        func makeUIView(context: Context) -> WKWebView {
            let settings = WKWebViewConfiguration()
            settings.defaultWebpagePreferences.allowsContentJavaScript = false
            settings.websiteDataStore = .nonPersistent()
            let view = WKWebView(frame: .zero, configuration: settings)
            view.navigationDelegate = context.coordinator
            view.isOpaque = false
            view.backgroundColor = .clear
            view.scrollView.backgroundColor = .clear
            view.scrollView.isScrollEnabled = zooms
            view.isUserInteractionEnabled = zooms
            return view
        }

        func updateUIView(_ view: WKWebView, context: Context) {
            let page = DrawnSVG.page(of: svg, zooms: zooms)
            guard context.coordinator.page != page else { return }
            context.coordinator.page = page
            view.loadHTMLString(page, baseURL: nil)
        }

        final class Coordinator: NSObject, WKNavigationDelegate {
            var page: String?

            /// Its page is all it ever loads: a link in a diagram goes nowhere.
            func webView(_ view: WKWebView, decidePolicyFor action: WKNavigationAction) async
                -> WKNavigationActionPolicy
            {
                action.navigationType == .other ? .allow : .cancel
            }

            /// The system ends a web view's program to save room, which leaves the view empty.
            func webViewWebContentProcessDidTerminate(_ view: WKWebView) {
                if let page { view.loadHTMLString(page, baseURL: nil) }
            }
        }
    }
#else
    /// Off a phone nothing draws it.
    struct DrawnSVG: View {
        let svg: String
        var zooms = false

        var body: some View { Color.clear }
    }
#endif

extension DrawnSVG {
    /// The page that holds `svg` and nothing else.
    static func page(of svg: String, zooms: Bool) -> String {
        let viewport = "width=device-width, initial-scale=1" + (zooms ? ", maximum-scale=8" : "")
        return """
            <!doctype html><meta charset="utf-8"><meta name="viewport" content="\(viewport)">
            <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
            <style>
            html, body { margin: 0; background: transparent; -webkit-text-size-adjust: none }
            body { display: grid; align-items: center; min-height: 100vh }
            svg { display: block; width: 100% !important; max-width: 100% !important; height: auto !important }
            </style>
            \(svg)
            """
    }
}
