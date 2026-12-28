#if os(iOS)
    import SwiftUI
    import UIKit

    /// The bar's tabs under the system's own drop of glass: it lifts as a finger lands, goes where the
    /// finger goes and settles on the tab it is let go over. The system gives that drop to its bar of
    /// tabs, whose height is its own, and to a segmented control, which takes any. So the tabs are the
    /// segments of one, on a pane of glass.
    @available(iOS 26, *)
    struct GlassTabs: UIViewRepresentable {
        let tabs: [BarTab]
        @Binding var tab: String
        let waiting: Int
        let again: () -> Void
        @Environment(\.skin) private var skin

        func makeUIView(context: Context) -> GlassTabsView { GlassTabsView() }

        func updateUIView(_ view: GlassTabsView, context: Context) {
            view.chosen = { id in if id == tab { again() } else { tab = id } }
            view.show(
                tabs.map { GlassTabsView.Item(tab: $0, waiting: $0.what == .inbox ? waiting : 0) },
                chosen: tab, accent: UIColor(skin.accent ?? .accentColor))
        }

        func sizeThatFits(_ room: ProposedViewSize, uiView view: GlassTabsView, context: Context) -> CGSize? {
            CGSize(width: view.width(in: room.width ?? .infinity), height: TabsBar.height)
        }
    }

    @available(iOS 26, *)
    final class GlassTabsView: UIView {
        struct Item: Equatable {
            let id, title, icon: String
            let waiting: Int

            init(tab: BarTab, waiting: Int) {
                (id, title, icon, self.waiting) = (tab.id, tab.title, tab.icon, waiting)
            }
        }

        /// The glass shows past the tabs by this much on every side.
        private static let rim: CGFloat = 2
        var chosen: (String) -> Void = { _ in }
        private let glass = UIVisualEffectView(effect: nil)
        private let segments = Segments()
        private var items: [Item] = []
        private var accent = UIColor.tintColor

        init() {
            super.init(frame: .zero)
            let effect = UIGlassEffect(style: .regular)
            effect.isInteractive = true
            glass.effect = effect
            glass.cornerConfiguration = .capsule()
            addSubview(glass)
            glass.contentView.addSubview(segments)
            segments.settled = { [weak self] at in
                guard let self, items.indices.contains(at) else { return }
                chosen(items[at].id)
            }
            segments.moved = { [weak self] in self?.draw() }
            accessibilityIdentifier = "Tabs"
            accessibilityTraits = .tabBar
            accessibilityContainerType = .semanticGroup
            // The glass turns light or dark by what is behind it, and what stands on it does too.
            segments.registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitLegibilityWeight.self]) {
                [weak self] (_: Segments, _: UITraitCollection) in self?.draw(anew: true)
            }
        }

        required init?(coder: NSCoder) { fatalError("made in code") }

        func show(_ next: [Item], chosen id: String, accent colour: UIColor) {
            let changed = next != items || colour != accent
            if next.map(\.id) != items.map(\.id) {
                segments.removeAllSegments()
                for at in next.indices { segments.insertSegment(with: UIImage(), at: at, animated: false) }
                (drawn, laid) = ([], [])
            }
            (items, accent) = (next, colour)
            let at = next.firstIndex { $0.id == id } ?? UISegmentedControl.noSegment
            // A finger on the bar has the drop until it is let go.
            if !segments.isHeld, segments.selectedSegmentIndex != at { segments.selectedSegmentIndex = at }
            draw(anew: changed)
            if changed { setNeedsLayout() }
        }

        /// How wide the bar is: as its tabs need, and no wider than `room`.
        func width(in room: CGFloat) -> CGFloat {
            widths(in: room - 2 * Self.rim).reduce(2 * Self.rim, +)
        }

        /// Each tab's width: as its word needs, the widest giving way first when there is no room.
        private func widths(in room: CGFloat) -> [CGFloat] {
            // Five on a small phone leave their words less around them, before one is cut.
            let around: CGFloat = items.count > 4 ? 4 : 10
            var widths = items.map { max(62, ceil(TabFace.width(of: $0.title)) + 2 * around) }
            while let widest = widths.max(), widest > 44, widths.reduce(0, +) > room {
                for at in widths.indices where widths[at] == widest { widths[at] -= 1 }
            }
            return widths
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            glass.frame = bounds
            segments.frame = bounds.insetBy(dx: Self.rim, dy: Self.rim)
            let widths = widths(in: segments.bounds.width)
            // A tab drawn again fades in, so none is while nothing about it changed.
            guard widths != laid else { return }
            laid = widths
            for (at, width) in widths.enumerated() { segments.setWidth(width, forSegmentAt: at) }
            draw(anew: true)
        }

        // MARK: What each shows

        /// Whether each was drawn as the lit one.
        private var drawn: [Bool] = []
        /// How wide each was when it was drawn.
        private var laid: [CGFloat] = []

        private func draw(anew: Bool = false) {
            let lit = items.indices.map { $0 == segments.selectedSegmentIndex }
            let widths = widths(in: segments.bounds.width)
            segments.traitCollection.performAsCurrent {
                for (at, item) in items.enumerated() where anew || drawn.count != items.count || drawn[at] != lit[at] {
                    let face = TabFace(item: item, lit: lit[at], accent: accent, width: widths[at])
                    segments.setImage(face.picture(), forSegmentAt: at)
                }
            }
            if anew || lit != drawn { name() }
            drawn = lit
        }

        // MARK: What VoiceOver finds

        private func name() {
            var left = segments.frame.minX
            accessibilityElements = zip(items, widths(in: segments.bounds.width)).enumerated().map { at, one in
                let (item, width) = one
                let element = Named(accessibilityContainer: self)
                element.accessibilityLabel = item.title
                element.accessibilityValue = item.waiting > 0 ? "\(item.waiting) waiting" : nil
                element.accessibilityTraits = at == segments.selectedSegmentIndex ? [.button, .selected] : .button
                element.accessibilityFrameInContainerSpace = CGRect(x: left, y: 0, width: width, height: bounds.height)
                element.pressed = { [weak self] in self?.chosen(item.id) }
                left += width
                return element
            }
        }

        private final class Named: UIAccessibilityElement {
            var pressed: () -> Void = {}

            override func accessibilityActivate() -> Bool {
                pressed()
                return true
            }
        }
    }

    /// The segments. The system lifts the drop for a finger that lands on the segment it is over, and
    /// only slides it to another. So it is told the segment under the finger first, as the finger lands.
    @available(iOS 26, *)
    private final class Segments: UISegmentedControl {
        /// The finger was let go over the segment at this place, the one it was on before too.
        var settled: (Int) -> Void = { _ in }
        /// The drop is on its way to another.
        var moved: () -> Void = {}
        /// Where the drop was as the finger landed, and when that was.
        private var before: (at: Int, when: TimeInterval)?
        var isHeld: Bool { before != nil }
        /// At the largest text sizes a held finger opens the system's list of the tabs, drawn large, to
        /// pick from. It comes only when the segments are left alone.
        private var isLarge: Bool { traitCollection.preferredContentSizeCategory.isAccessibilityCategory }

        init() {
            super.init(frame: .zero)
            selectedSegmentTintColor = .label.withAlphaComponent(0.1)
            backgroundColor = .clear
            addAction(UIAction { [weak self] _ in self?.picked() }, for: .valueChanged)
        }

        required init?(coder: NSCoder) { fatalError("made in code") }

        override func layoutSubviews() {
            super.layoutSubviews()
            // The ground and the rules between segments. The glass under them is the bar's.
            for part in subviews where part is UIImageView { part.alpha = 0 }
        }

        /// The system moved the drop by itself.
        private func picked() {
            guard isLarge || !isHeld else { return }
            moved()
            settled(selectedSegmentIndex)
        }

        private func segment(under touch: UITouch) -> Int {
            var left: CGFloat = 0
            let x = touch.location(in: self).x
            for at in 0..<numberOfSegments {
                left += widthForSegment(at: at)
                if x < left { return at }
            }
            return numberOfSegments - 1
        }

        private func follow(_ touches: Set<UITouch>) {
            guard isHeld, !isLarge, let touch = touches.first else { return }
            let at = segment(under: touch)
            guard at != selectedSegmentIndex else { return }
            selectedSegmentIndex = at
            moved()
        }

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
            before = (selectedSegmentIndex, event?.timestamp ?? 0)
            follow(touches)
            super.touchesBegan(touches, with: event)
        }

        override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
            follow(touches)
            super.touchesMoved(touches, with: event)
        }

        override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
            follow(touches)
            super.touchesEnded(touches, with: event)
            guard let before else { return }
            self.before = nil
            // Left alone, it says itself that it went to another, and not that the same was touched.
            let short = (event?.timestamp ?? 0) - before.when < 0.4
            let same = touches.first.map(segment) == before.at && selectedSegmentIndex == before.at
            if !isLarge || (short && same) { settled(selectedSegmentIndex) }
        }

        override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
            if let before, !isLarge { selectedSegmentIndex = before.at }
            before = nil
            moved()
            super.touchesCancelled(touches, with: event)
        }
    }

    /// One tab as it stands in the bar: a symbol over its word, and how many wait at its corner.
    private struct TabFace {
        let item: (title: String, icon: String, waiting: Int)
        let lit: Bool
        let accent: UIColor
        let width: CGFloat

        @available(iOS 26, *)
        init(item: GlassTabsView.Item, lit: Bool, accent: UIColor, width: CGFloat) {
            self.item = (item.title, item.icon, item.waiting)
            (self.lit, self.accent, self.width) = (lit, accent, width)
        }

        private static func font(lit: Bool) -> UIFont { .systemFont(ofSize: 10, weight: lit ? .semibold : .medium) }

        /// As wide as it is when it is lit, so nothing moves as it is.
        static func width(of title: String) -> CGFloat {
            (title as NSString).size(withAttributes: [.font: font(lit: true)]).width
        }

        func picture() -> UIImage {
            let size = CGSize(width: max(width, 1), height: 36)
            return UIGraphicsImageRenderer(size: size).image { _ in
                let colour = lit ? accent : .label
                let look = UIImage.SymbolConfiguration(pointSize: 17, weight: .medium)
                let named = UIImage(systemName: item.icon + ".fill", withConfiguration: look)
                let symbol = (named ?? UIImage(systemName: item.icon, withConfiguration: look))?
                    .withTintColor(colour, renderingMode: .alwaysOriginal)
                let from = symbol?.size ?? .zero
                let place = CGRect(
                    x: (size.width - from.width) / 2, y: 2 + (20 - from.height) / 2, width: from.width, height: from.height)
                symbol?.draw(in: place)

                let line = NSMutableParagraphStyle()
                (line.alignment, line.lineBreakMode) = (.center, .byTruncatingTail)
                (item.title as NSString).draw(
                    in: CGRect(x: 1, y: 23, width: size.width - 2, height: 13),
                    withAttributes: [
                        .font: Self.font(lit: lit), .foregroundColor: colour, .paragraphStyle: line,
                    ])
                if item.waiting > 0 { badge(at: CGPoint(x: place.maxX, y: 0)) }
            }.withRenderingMode(.alwaysOriginal)
        }

        private func badge(at corner: CGPoint) {
            let look: [NSAttributedString.Key: Any] = [
                .font: UIFont.monospacedDigitSystemFont(ofSize: 10.5, weight: .semibold), .foregroundColor: UIColor.white,
            ]
            let count = "\(item.waiting)" as NSString
            let word = count.size(withAttributes: look)
            let wide = max(15, word.width + 8)
            // At its corner, not over it.
            let place = CGRect(x: corner.x + 9 - wide, y: corner.y, width: wide, height: 15)
            UIColor.systemRed.setFill()
            UIBezierPath(roundedRect: place, cornerRadius: 7.5).fill()
            count.draw(at: CGPoint(x: place.midX - word.width / 2, y: place.midY - word.height / 2), withAttributes: look)
        }
    }
#endif
