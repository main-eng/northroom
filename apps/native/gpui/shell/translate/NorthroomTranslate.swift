// Opens the system's translation popover (Apple's Translation framework), which only Swift can: a
// SwiftUI view a point large is put in the app's own view, where the popover hangs from it, and is
// taken out once the popover closes. The app loads this library the first time words are
// translated (`kit/src/platform/mac/words.rs`); `scripts/bundle.sh` builds it.

import AppKit
import SwiftUI
import Translation

@available(macOS 14.4, *)
private struct Anchor: View {
    let words: String
    let closed: () -> Void
    @State private var shows = false

    var body: some View {
        Color.clear
            .frame(width: 1, height: 1)
            .translationPresentation(isPresented: $shows, text: words)
            .onAppear { shows = true }
            .onChange(of: shows) { _, showing in
                if !showing { closed() }
            }
    }
}

/// Opens the popover for `words` at (`x`, `y`) of `view`, an `NSView` of the app's. Called on the
/// main thread.
@_cdecl("nr_translate")
public func translate(
    _ view: UnsafeMutableRawPointer, _ words: UnsafePointer<CChar>, _ x: Double, _ y: Double
) {
    guard #available(macOS 14.4, *) else { return }
    let under = Unmanaged<NSView>.fromOpaque(view).takeUnretainedValue()
    let words = String(cString: words)
    MainActor.assumeIsolated {
        var anchor: NSView?
        let shown = NSHostingView(
            rootView: Anchor(words: words) {
                anchor?.removeFromSuperview()
                anchor = nil
            })
        shown.frame = NSRect(x: x, y: y, width: 1, height: 1)
        anchor = shown
        under.addSubview(shown)
    }
}
