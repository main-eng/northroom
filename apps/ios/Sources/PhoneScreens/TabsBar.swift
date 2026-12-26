import SwiftUI

/// Where the bar of tabs stands: not under a screen that is read whole, as an opened file or a
/// conversation is, and what a touch on the tab in sight moves back to its top.
@MainActor
@Observable
final class BarPlace {
    /// The screens in sight that are read whole.
    private var whole: Set<ObjectIdentifier> = []
    /// What the system keeps clear at the foot of the screen, as SwiftUI tells it (`StandingBar`). Never
    /// ask a window while SwiftUI draws: it lays itself out for that, and what was being drawn is lost.
    var foot: CGFloat = 34 {
        didSet {
            #if os(iOS)
                if foot != oldValue { for one in over { one.screen.map(makeRoom) } }
            #endif
        }
    }

    /// How far the bar's foot is from the screen's: as far as the system's own bar, which is nearer than
    /// the system keeps clear, or a little off the edge of a phone with a button under its screen.
    var lift: CGFloat { foot > 0 ? 21 : 8 }
    #if os(iOS)
        /// The screens in sight that have the bar under them.
        @ObservationIgnored private var over: [Weak] = []

        private struct Weak {
            weak var screen: UIViewController?
        }
    #endif

    var isCovered: Bool { !whole.isEmpty }

    func cover(_ screen: AnyObject) { whole.insert(ObjectIdentifier(screen)) }
    /// Every screen that goes says so, and most covered nothing.
    func uncover(_ screen: AnyObject) { if isCovered { whole.remove(ObjectIdentifier(screen)) } }

    #if os(iOS)
        func stand(under screen: UIViewController) {
            leave(screen)
            over.append(Weak(screen: screen))
            makeRoom(in: screen)
        }

        /// Keeps `screen` clear of the bar, as the system does of its own: through UIKit, since a page's
        /// web view takes no room that SwiftUI gives.
        private func makeRoom(in screen: UIViewController) {
            screen.additionalSafeAreaInsets.bottom = lift - foot + TabsBar.height + 6
        }

        func leave(_ screen: UIViewController) {
            over.removeAll { $0.screen == nil || $0.screen === screen }
        }

        /// The tab in sight was touched again: back to its first screen, or to the top of that.
        func again() {
            guard let screen = over.last?.screen else { return }
            if let stack = screen.navigationController, stack.viewControllers.count > 1 {
                stack.popToRootViewController(animated: true)
            } else if let scroll = BarPlace.scroll(in: screen.view) {
                let top = -scroll.adjustedContentInset.top
                scroll.setContentOffset(CGPoint(x: scroll.contentOffset.x, y: top), animated: true)
            }
        }

        /// The first view in `view` that scrolls up and down, from the outside in.
        private static func scroll(in view: UIView) -> UIScrollView? {
            var next = [view]
            while !next.isEmpty {
                let found = next.removeFirst()
                if let scroll = found as? UIScrollView, scroll.scrollsUpAndDown { return scroll }
                next += found.subviews
            }
            return nil
        }
    #else
        func again() {}
    #endif
}

private struct BarPlaceKey: EnvironmentKey {
    static let defaultValue: BarPlace? = nil
}

extension EnvironmentValues {
    var barPlace: BarPlace? {
        get { self[BarPlaceKey.self] }
        set { self[BarPlaceKey.self] = newValue }
    }
}

extension View {
    /// A screen with the bar under it: what it holds ends clear of the bar, and scrolls behind it.
    func overBar() -> some View { modifier(OverBar()) }

    /// A screen read whole, which has no bar.
    func barless() -> some View { modifier(CoversBar()) }
}

private struct OverBar: ViewModifier {
    @Environment(\.barPlace) private var place

    func body(content: Content) -> some View {
        #if os(iOS)
            content.background { InSight(place: place, covers: false).frame(width: 0, height: 0) }
        #else
            content
        #endif
    }
}

private struct CoversBar: ViewModifier {
    @Environment(\.barPlace) private var place

    func body(content: Content) -> some View {
        #if os(iOS)
            content.background { InSight(place: place, covers: true).frame(width: 0, height: 0) }
        #else
            content
        #endif
    }
}

#if os(iOS)
    /// Says when its screen comes into sight and leaves it. SwiftUI says the second only once the
    /// screen has gone, which is too late for the bar to come back beside it.
    private struct InSight: UIViewControllerRepresentable {
        let place: BarPlace?
        let covers: Bool

        func makeUIViewController(context: Context) -> Watcher { Watcher(place: place, covers: covers) }
        func updateUIViewController(_ watcher: Watcher, context: Context) {}

        final class Watcher: UIViewController {
            private let place: BarPlace?
            private let covers: Bool

            init(place: BarPlace?, covers: Bool) {
                self.place = place
                self.covers = covers
                super.init(nibName: nil, bundle: nil)
            }

            required init?(coder: NSCoder) { fatalError("made in code") }

            override func viewWillAppear(_ animated: Bool) {
                super.viewWillAppear(animated)
                if covers { place?.cover(self) } else if let onScreen { place?.stand(under: onScreen) }
            }

            override func viewWillDisappear(_ animated: Bool) {
                super.viewWillDisappear(animated)
                guard covers else { return onScreen.map { place?.leave($0) } ?? () }
                // A swipe back may yet be let go of, and the screen stays.
                if let way = transitionCoordinator, way.isInteractive {
                    way.notifyWhenInteractionChanges { [weak self] way in
                        guard let self, !way.isCancelled else { return }
                        place?.uncover(self)
                    }
                } else {
                    place?.uncover(self)
                }
            }

            /// Gone with no word, as when its tab is taken out of the bar.
            override func didMove(toParent parent: UIViewController?) {
                super.didMove(toParent: parent)
                if parent == nil { place?.uncover(self) }
            }
        }
    }

    extension UIViewController {
        /// The screen this is a part of, as its stack of screens has it.
        var onScreen: UIViewController? {
            var one: UIViewController? = self
            while let next = one, !(next.parent is UINavigationController) { one = next.parent }
            return one
        }
    }

    extension UIScrollView {
        /// Whether there is more of it than is in sight, over or under.
        var scrollsUpAndDown: Bool {
            let room = bounds.height - adjustedContentInset.top - adjustedContentInset.bottom
            return isScrollEnabled && contentSize.height > room + 1
        }
    }
#endif

/// The app's tabs in a thin bar of glass over the foot of the screen, as wide as they need: a symbol
/// over its word for each, the one in sight lit, and on the inbox's how many wait on the person. The
/// system draws its own a quarter taller, and no app can make that one lower.
struct TabsBar: View {
    let tabs: [BarTab]
    /// The tab in sight, by its id.
    @Binding var tab: String
    /// How many rows of the inbox wait on the person.
    let waiting: Int
    /// The tab in sight was touched.
    let again: () -> Void
    @Namespace private var space
    @Environment(\.skin) private var skin
    @Environment(\.accessibilityReduceMotion) private var still

    static let height: CGFloat = 48

    var body: some View {
        HStack(spacing: 0) {
            ForEach(tabs) { one in
                Button {
                    if one.id == tab { again() } else { tab = one.id }
                } label: {
                    item(one)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(one.title)
                .accessibilityValue(waits(one) > 0 ? "\(waits(one)) waiting" : "")
                .accessibilityAddTraits(one.id == tab ? .isSelected : [])
                .accessibilityShowsLargeContentViewer { Label(one.title, systemImage: one.icon) }
            }
        }
        .padding(3)
        .frame(height: TabsBar.height)
        .modifier(BarGlass())
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isTabBar)
        .accessibilityIdentifier("Tabs")
        .padding(.horizontal, 12)
        .animation(still ? nil : .snappy(duration: 0.25), value: tab)
    }

    private func item(_ one: BarTab) -> some View {
        let lit = one.id == tab
        return VStack(spacing: 2) {
            Image(systemName: one.icon)
                .symbolVariant(.fill)
                .font(.system(size: 17, weight: .medium))
                .frame(height: 20)
                .overlay(alignment: .topTrailing) { badge(waits(one)) }
            Text(one.title)
                .font(.system(size: 10, weight: lit ? .semibold : .medium))
                .lineLimit(1)
                .minimumScaleFactor(0.9)
        }
        .foregroundStyle(lit ? AnyShapeStyle(skin.accent ?? .accentColor) : AnyShapeStyle(.primary))
        // Five on a small phone leave their words less around them, before one is cut.
        .padding(.horizontal, tabs.count > 4 ? 4 : 10)
        .frame(minWidth: 62, maxHeight: .infinity)
        .background {
            if lit {
                Capsule().fill(.primary.opacity(0.1)).matchedGeometryEffect(id: "lit", in: space)
            }
        }
        // As far as the bar's own edge.
        .contentShape(Rectangle().inset(by: -3))
    }

    private func waits(_ one: BarTab) -> Int { one.what == .inbox ? waiting : 0 }

    @ViewBuilder private func badge(_ count: Int) -> some View {
        if count > 0 {
            Text("\(count)")
                .font(.system(size: 10.5, weight: .semibold).monospacedDigit())
                .foregroundStyle(.white)
                .padding(.horizontal, 4)
                .frame(minWidth: 15, minHeight: 15)
                .background(.red, in: Capsule())
                .fixedSize()
                // At its corner, not over it.
                .offset(x: 9, y: -4)
        }
    }
}

/// What the bar is made of: the system's glass, or its bars' ground before there was any.
private struct BarGlass: ViewModifier {
    func body(content: Content) -> some View {
        #if os(iOS)
            if #available(iOS 26, *) {
                content.glassEffect(.regular, in: Capsule())
            } else {
                content.background(.bar, in: Capsule())
                    .overlay { Capsule().strokeBorder(.primary.opacity(0.1), lineWidth: 0.5) }
                    .shadow(color: .black.opacity(0.15), radius: 10, y: 2)
            }
        #else
            content.background(.bar, in: Capsule())
        #endif
    }
}

/// The bar at the foot of the screen, over everything there but a screen read whole. The keyboard
/// covers it.
struct StandingBar: View {
    let bar: TabsBar
    let place: BarPlace
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        VStack {
            if !place.isCovered {
                Fronted(bar: bar).padding(.bottom, place.lift)
                    .transition(still ? .opacity : .opacity.combined(with: .offset(y: 24)))
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
        .animation(.easeOut(duration: 0.22), value: place.isCovered)
        .ignoresSafeArea()
        .onGeometryChange(for: CGFloat.self) { $0.safeAreaInsets.bottom } action: { place.foot = $0 }
        .ignoresSafeArea(.keyboard)
    }
}

#if os(iOS)
    /// The bar in a view of its own. Drawn by the view the screens stand in, it was in front of them to
    /// the eye alone: VoiceOver found the rows behind it.
    private struct Fronted: UIViewControllerRepresentable {
        let bar: TabsBar

        func makeUIViewController(context: Context) -> UIHostingController<AnyView> {
            let host = UIHostingController(rootView: dressed(context))
            host.view.backgroundColor = .clear
            host.sizingOptions = .intrinsicContentSize
            host.safeAreaRegions = []
            return host
        }

        func updateUIViewController(_ host: UIHostingController<AnyView>, context: Context) {
            host.rootView = dressed(context)
        }

        func sizeThatFits(
            _ room: ProposedViewSize, uiViewController host: UIHostingController<AnyView>, context: Context
        ) -> CGSize? {
            host.sizeThatFits(in: room.replacingUnspecifiedDimensions())
        }

        private func dressed(_ context: Context) -> AnyView {
            AnyView(bar.environment(\.skin, context.environment.skin))
        }
    }
#else
    private struct Fronted: View {
        let bar: TabsBar

        var body: some View { bar }
    }
#endif
