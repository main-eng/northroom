import SwiftUI

extension View {
    /// A screen read whole, as an opened file or a conversation is: no title stands over it, and the
    /// buttons of the system's bar float. They go as it is read on, and are back as it is scrolled
    /// back or at its top. What the screen is called is still said to back buttons and VoiceOver.
    func headless() -> some View { modifier(Headless()) }
}

/// The buttons that float over a screen read whole, for what stands at its top with them.
@MainActor
@Observable
final class FloatingButtons {
    /// They are there, not away.
    fileprivate(set) var shown = true
    /// How much of the screen, under the clock, they stand in.
    fileprivate(set) var room: CGFloat = 44
}

private struct FloatingButtonsKey: EnvironmentKey {
    static let defaultValue: FloatingButtons? = nil
}

extension EnvironmentValues {
    /// `nil` where nothing floats.
    var floatingButtons: FloatingButtons? {
        get { self[FloatingButtonsKey.self] }
        set { self[FloatingButtonsKey.self] = newValue }
    }
}

/// Gives a view the room of the buttons that float over it, down to the clock: it leaves that free for
/// them itself, as a table does whose names move with them.
struct UnderButtons: ViewModifier {
    @Environment(\.floatingButtons) private var buttons

    func body(content: Content) -> some View {
        if let buttons {
            GeometryReader { space in
                content
                    .safeAreaInset(edge: .top, spacing: 0) {
                        Color.clear.frame(height: max(0, space.safeAreaInsets.top - buttons.room))
                    }
                    .ignoresSafeArea(.container, edges: .top)
            }
        } else {
            content
        }
    }
}

private struct Headless: ViewModifier {
    @State private var buttons = FloatingButtons()

    func body(content: Content) -> some View {
        #if os(iOS)
            content
                .environment(\.floatingButtons, buttons)
                // What scrolls by does not run into the clock.
                .overlay(alignment: .top) { ClockGround(buttons: buttons.room) }
                .background { Fading(buttons: buttons).frame(width: 0, height: 0) }
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .principal) { Text("").accessibilityHidden(true) } }
                .modifier(Clear())
                .barless()
        #else
            content
        #endif
    }
}

/// Whether the buttons are away, from the finger that reads a screen. Only a finger takes them away, by
/// where it is and not by where the screen's content is: that moves by itself too, as an answer comes
/// in, and as the buttons go and the system gives their room to what scrolls.
struct Reading {
    /// How far a finger goes before it means it.
    private static let least: CGFloat = 8

    private(set) var away = false
    /// The furthest the finger went against the way that would change this.
    private var furthest: CGFloat?

    /// A finger was put on the screen.
    mutating func touched() { furthest = nil }

    /// The finger is `y` down the screen, and what it moves is read `past` where the buttons were.
    mutating func moved(to y: CGFloat, past: Bool) {
        let from = furthest ?? y
        furthest = away ? min(from, y) : max(from, y)
        guard abs(y - from) > Reading.least, y != furthest, away || past else { return }
        away.toggle()
        furthest = y
    }

    /// It is at its top again.
    mutating func top() { self = Reading() }
}

#if os(iOS)
    /// Takes the ground off the system's bar, where its buttons bring their own. Before iOS 26 they
    /// are words on nothing, so there the bar keeps it, and goes with them.
    private struct Clear: ViewModifier {
        func body(content: Content) -> some View {
            if #available(iOS 26, *) {
                content
                    .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
                    .scrollEdgeEffectHidden(true, for: .top)
            } else {
                content
            }
        }
    }

    /// Fades the buttons of the system's bar with how the screen is scrolled, whatever scrolls in it:
    /// a list, a page's own web view or the system's text view.
    private struct Fading: UIViewControllerRepresentable {
        let buttons: FloatingButtons

        func makeUIViewController(context: Context) -> Fader { Fader(buttons) }
        func updateUIViewController(_ fader: Fader, context: Context) {}
    }

    private final class Fader: UIViewController, UIGestureRecognizerDelegate {
        private static let takes = 0.22

        private let buttons: FloatingButtons
        private var reading = Reading()
        /// What the finger last touched that scrolls.
        private weak var scroll: UIScrollView?
        private var tops: NSKeyValueObservation?
        /// What is kept clear over it while the buttons are there.
        private var over: CGFloat = 0
        private var touches: UIGestureRecognizer?

        init(_ buttons: FloatingButtons) {
            self.buttons = buttons
            super.init(nibName: nil, bundle: nil)
        }

        required init?(coder: NSCoder) { fatalError("made in code") }

        override func viewDidLoad() {
            super.viewDidLoad()
            NotificationCenter.default.addObserver(
                self, selector: #selector(heard),
                name: UIAccessibility.voiceOverStatusDidChangeNotification, object: nil)
            NotificationCenter.default.addObserver(
                self, selector: #selector(writes), name: UIResponder.keyboardWillShowNotification, object: nil)
        }

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            back()
            if room > 0, buttons.room != room { buttons.room = room }
            guard touches == nil, let screen = onScreen?.view else { return }
            // It takes no touch: that one came is all it is for.
            let touches = UITapGestureRecognizer()
            touches.delegate = self
            screen.addGestureRecognizer(touches)
            self.touches = touches
        }

        override func viewWillDisappear(_ animated: Bool) {
            super.viewWillDisappear(animated)
            back()
        }

        func gestureRecognizer(_ touches: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            var view = touch.view
            while let part = view, part !== touches.view {
                if let part = part as? UIScrollView, part.scrollsUpAndDown {
                    if part !== scroll { follow(part) }
                    break
                }
                view = part.superview
            }
            return false
        }

        private func follow(_ part: UIScrollView) {
            leave()
            scroll = part
            over = part.adjustedContentInset.top + (reading.away ? room : 0)
            part.panGestureRecognizer.addTarget(self, action: #selector(moved))
            tops = part.observe(\.contentOffset) { [weak self] part, _ in
                MainActor.assumeIsolated {
                    guard let self, self.reading.away, !self.isPast(part) else { return }
                    self.reading.top()
                    self.show(true)
                }
            }
        }

        private func leave() {
            scroll?.panGestureRecognizer.removeTarget(self, action: #selector(moved))
            (scroll, tops) = (nil, nil)
        }

        /// How tall the system's bar is.
        private var room: CGFloat { navigationController?.navigationBar.frame.height ?? 0 }

        /// Whether it is read further than the room the buttons have.
        private func isPast(_ part: UIScrollView) -> Bool { part.contentOffset.y + over > room + 1 }

        @objc private func moved(_ finger: UIPanGestureRecognizer) {
            guard let scroll, let window = view.window else { return }
            if finger.state == .began { reading.touched() }
            let before = reading.away
            reading.moved(to: finger.location(in: window).y, past: isPast(scroll))
            if reading.away != before { show(before) }
        }

        /// The buttons are there again, as at first.
        private func back() {
            reading.top()
            leave()
            show(true)
        }

        /// Who writes may want Undo.
        @objc private func writes() {
            guard view.window != nil else { return }
            reading.top()
            show(true)
        }

        @objc private func heard() { if UIAccessibility.isVoiceOverRunning { back() } }

        private func show(_ shown: Bool) {
            // What is not in sight can't be heard or switched to either.
            let needed = UIAccessibility.isVoiceOverRunning || UIAccessibility.isSwitchControlRunning
            guard let bar = navigationController?.navigationBar else { return }
            // At nothing at all the system would give the bar's room to what scrolls, which moves under
            // the finger for it. So it is there still, too faint to see.
            let alpha = shown || needed ? 1 : 0.005
            guard bar.alpha != alpha else { return }
            bar.isUserInteractionEnabled = alpha == 1
            bar.accessibilityElementsHidden = alpha != 1
            withAnimation(.easeOut(duration: Fader.takes)) { buttons.shown = alpha == 1 }
            UIView.animate(
                withDuration: Fader.takes, delay: 0,
                options: [.beginFromCurrentState, .allowUserInteraction, .curveEaseOut]
            ) { bar.alpha = alpha }
        }
    }
#endif
