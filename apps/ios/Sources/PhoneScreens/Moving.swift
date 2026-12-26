import SwiftUI

#if os(iOS)
    import UIKit.UIGestureRecognizerSubclass
#endif

/// Where the cards of a screen stand, one under another, by how tall each is.
struct Stack {
    /// The space around the cards and between them.
    static let space: CGFloat = 12

    let cards: [(path: String, height: CGFloat)]

    var paths: [String] { cards.map(\.path) }
    var height: CGFloat { cards.map(\.height).reduce(0, +) + Stack.space * CGFloat(max(0, cards.count - 1)) }

    /// How far down the card `path` begins, and how tall it is.
    func place(of path: String) -> (top: CGFloat, height: CGFloat) {
        var top: CGFloat = 0
        for card in cards {
            if card.path == path { return (top, card.height) }
            top += card.height + Stack.space
        }
        return (0, 0)
    }

    /// The card that is `down` from the top of them all.
    func path(at down: CGFloat) -> String? {
        paths.first { path in
            let place = place(of: path)
            return (place.top...place.top + place.height).contains(down)
        }
    }

    /// The same cards in the order of `paths`.
    func ordered(_ paths: [String]) -> Stack {
        Stack(cards: paths.compactMap { path in cards.first { $0.path == path } })
    }

    /// The order with the card `path` where it is nearest to a finger `down` from the top. It is
    /// found from the finger alone, as on the computer, so it can't flicker between two.
    func order(moving path: String, to down: CGFloat) -> [String] {
        guard let height = cards.first(where: { $0.path == path })?.height else { return paths }
        let others = cards.filter { $0.path != path }
        var top: CGFloat = 0
        var nearest = (at: 0, far: CGFloat.infinity)
        for at in 0...others.count {
            let far = abs(top + height / 2 - down)
            if far < nearest.far { nearest = (at, far) }
            if at < others.count { top += others[at].height + Stack.space }
        }
        var order = others.map(\.path)
        order.insert(path, at: nearest.at)
        return order
    }
}

/// A widget held by a finger, on its way to another place among those of its screen. All of them
/// draw back meanwhile until they fit it, since one can be as tall as the phone.
struct Moving: Equatable {
    let path: String
    /// The order they are left in if the finger lets go now.
    var order: [String]
    /// Where the finger is in the window, and where it began.
    var finger: CGPoint
    let began: CGPoint
    /// Where the cards begin in the window at their own size.
    let top: CGFloat
    /// Set once the finger let go: how much further down Home will have been scrolled, for the
    /// widget to be in sight where it now stands.
    var landing: CGFloat?

    /// How far a finger goes before it moves the widget and does not only hold it.
    static let slack: CGFloat = 10

    /// How large the cards of `stack` are drawn in the `room` the screen has.
    func scale(_ stack: Stack, in room: CGRect) -> CGFloat {
        landing == nil ? min(1, (room.height - 2 * Stack.space) / max(1, stack.height)) : 1
    }

    /// How far down from their own place they are drawn.
    func shift(_ stack: Stack, in room: CGRect) -> CGFloat {
        if let landing { return -landing }
        return room.midY - scale(stack, in: room) * stack.height / 2 - top
    }

    /// Where the finger is among the cards of `stack`: across from their middle, and down from
    /// their top.
    func reach(_ stack: Stack, in room: CGRect) -> CGPoint {
        let scale = scale(stack, in: room)
        return CGPoint(
            x: (finger.x - room.midX) / scale,
            y: (finger.y - room.midY) / scale + stack.height / 2)
    }

    /// How far the card `path` is drawn from where it stands in `stack`.
    func offset(of path: String, in stack: Stack, room: CGRect) -> CGSize {
        let own = stack.place(of: path)
        if path == self.path, landing == nil {
            let reach = reach(stack, in: room)
            return CGSize(width: reach.x, height: reach.y - own.top - own.height / 2)
        }
        return CGSize(width: 0, height: stack.ordered(order).place(of: path).top - own.top)
    }

    mutating func follow(_ finger: CGPoint, in stack: Stack, room: CGRect) {
        self.finger = finger
        // A hold let go where it began changes nothing.
        guard order != stack.paths || hypot(finger.x - began.x, finger.y - began.y) > Moving.slack else { return }
        order = stack.order(moving: path, to: reach(stack, in: room).y)
    }

    /// The finger let go. Home will be scrolled for the widget to show, by no more than the scroll
    /// view can go `up` or `down` from where it is, and not at all when it shows already.
    mutating func land(in stack: Stack, room: CGRect, up: CGFloat, down: CGFloat) {
        let place = stack.ordered(order).place(of: path)
        let now = top + place.top
        let shows = now >= room.minY && now + place.height <= room.maxY
        let wanted = max(room.minY + Stack.space, room.midY - place.height / 2)
        landing = shows ? 0 : min(max(now - wanted, -max(0, up)), max(0, down))
    }
}

#if os(iOS)
    /// Hears of a finger held on what scrolls around this: a press of its own would take the finger
    /// from the scroll view and the widgets' pages.
    struct Holds: UIViewRepresentable {
        enum Step { case began, moved, ended, cancelled }

        /// Whether a hold at this point of the window begins anything.
        let begins: (CGPoint) -> Bool
        let goes: (Step, CGPoint, UIScrollView) -> Void

        func makeUIView(context: Context) -> Finder { Finder() }
        func updateUIView(_ view: Finder, context: Context) { (view.begins, view.goes) = (begins, goes) }

        /// A page has a score of recognizers of its own, for its links, pictures and words, which would
        /// end this one before its time.
        private final class Hold: UILongPressGestureRecognizer {
            override func canBePrevented(by other: UIGestureRecognizer) -> Bool { false }

            /// Takes the finger from them, so that the page counts no press as it lifts.
            func takeOver() {
                guard let view else { return }
                var part = view.hitTest(location(in: view), with: nil)
                while let under = part, under !== view {
                    for other in under.gestureRecognizers ?? [] where other.isEnabled {
                        other.isEnabled = false
                        other.isEnabled = true
                    }
                    part = under.superview
                }
            }
        }

        final class Finder: UIView, UIGestureRecognizerDelegate {
            var begins: (CGPoint) -> Bool = { _ in false }
            var goes: (Step, CGPoint, UIScrollView) -> Void = { _, _, _ in }
            private lazy var hold = Hold(target: self, action: #selector(held))
            /// Where the finger rested as the hold was one.
            private var rested = CGPoint.zero
            /// The keyboard is up, so a hold is for the words being typed.
            private var types = false

            override init(frame: CGRect) {
                super.init(frame: frame)
                isUserInteractionEnabled = false
                // As long as on the computer.
                hold.minimumPressDuration = 0.45
                hold.delegate = self
                let center = NotificationCenter.default
                center.addObserver(
                    self, selector: #selector(typing), name: UIResponder.keyboardWillShowNotification, object: nil)
                center.addObserver(
                    self, selector: #selector(typed), name: UIResponder.keyboardWillHideNotification, object: nil)
            }

            required init?(coder: NSCoder) { nil }

            override func didMoveToWindow() {
                super.didMoveToWindow()
                hold.view?.removeGestureRecognizer(hold)
                guard window != nil else { return }
                var view = superview
                while let part = view, !(part is UIScrollView) { view = part.superview }
                view?.addGestureRecognizer(hold)
            }

            @objc private func typing() { types = true }
            @objc private func typed() { types = false }

            override func gestureRecognizerShouldBegin(_ hold: UIGestureRecognizer) -> Bool {
                rested = hold.location(in: nil)
                return !types && begins(rested)
            }

            @objc private func held() {
                guard let scroll = hold.view as? UIScrollView else { return }
                let step: Step? =
                    switch hold.state {
                    case .began: .began
                    case .changed: .moved
                    case .ended: .ended
                    case .cancelled, .failed: .cancelled
                    default: nil
                    }
                if step == .began { hold.takeOver() }
                if let step { goes(step, step == .began ? rested : hold.location(in: nil), scroll) }
            }
        }
    }
#endif
