import PhoneLink
import SwiftUI

/// The computer's Home on the phone, or one page of it that has a tab of its own: the widgets
/// pinned there, running live, one under another. The short ones come first, so the first screen
/// holds as many as it can, until the person holds one and moves it. They are pinned and taken off on
/// the computer.
struct HomeScreen: View {
    let tab: BarTab
    /// Opens the files over Home, where they are when they have no tab.
    var showFiles: () -> Void = {}
    @Environment(Phone.self) private var phone
    @Environment(\.openURL) private var openURL
    /// The file a widget opened.
    @State private var linked: LinkedFile?
    @State private var settings = false
    /// The widget a finger moves.
    @State private var moving: Moving?
    /// Counts the times the cards were drawn back, for the pages that came into sight so.
    @State private var looks = 0
    @State private var top = Top()

    /// Where the cards begin in the window. It changes with every step of a scroll, which is to draw
    /// nothing again.
    private final class Top { var y: CGFloat = 0 }

    var body: some View {
        NavigationStack {
            GeometryReader { geometry in
                let room = geometry.frame(in: .global)
                let stack = stack(in: room.height)
                ScrollView {
                    // Not a lazy stack: scrolled to where a card is about to leave, that one laid
                    // itself out without end.
                    VStack(spacing: Stack.space) {
                        cards(stack, in: room)
                            // What was last shown must not pass for what is there now.
                            .opacity(phone.lags ? 0.35 : 1)
                            .allowsHitTesting(phone.state == .connected)
                            .zIndex(1)
                        if isHome { foot.opacity(moving == nil ? 1 : 0) }
                    }
                    .frame(maxWidth: .infinity)
                    .padding(Stack.space)
                    #if os(iOS)
                        .background {
                            Holds {
                                begins(at: $0, in: stack)
                            } goes: {
                                held($0, at: $1, stack, in: room, scroll: $2)
                            }
                        }
                    #endif
                }
                .scrollDisabled(moving != nil)
            }
            .background { HomeGround().ignoresSafeArea() }
            .overlay { note }
            .modifier(Barless())
            .sensoryFeedback(trigger: moving) { before, now in
                if before == nil { return .impact }
                return now != nil && before?.order != now?.order ? .selection : nil
            }
            // One was pinned or taken off meanwhile.
            .onChange(of: Set(widgets.map(\.path))) { moving = nil }
            // Nothing says that the finger let go of a screen that is not there.
            .onDisappear { moving = nil }
            // Back buttons read it.
            .navigationTitle(tab.title)
            .navigationDestination(item: $linked) { LinkedScreen(file: $0) }
        }
        .sheet(isPresented: $settings) { SettingsScreen() }
    }

    private var isHome: Bool { tab.what == .home }

    private var widgets: [PinnedPage] {
        HomeScreen.inOrder(phone.bar.widgets(of: tab, among: phone.home ?? []), said: tab.order)
    }

    /// The cards as they stand in a screen `height` tall. One alone in its tab has all of it.
    private func stack(in height: CGFloat) -> Stack {
        let widgets = widgets
        let least = !isHome && widgets.count == 1 ? height - 2 * Stack.space : 0
        return Stack(
            cards: widgets.map { ($0.path, max(least, $0.height(holding: phone.holds[$0.path]))) })
    }

    /// The cards stay where they are in the view while one is moved, and are only drawn elsewhere:
    /// their pages run on, and nothing is laid out again under the finger.
    private func cards(_ stack: Stack, in room: CGRect) -> some View {
        VStack(spacing: Stack.space) {
            ForEach(widgets) { widget in
                let held = moving?.path == widget.path
                WidgetCard(
                    widget: widget, height: stack.place(of: widget.path).height, named: moving != nil,
                    looks: looks
                ) {
                    open($0, from: widget)
                }
                .scaleEffect(held && moving?.landing == nil ? 1.06 : 1)
                .offset(moving?.offset(of: widget.path, in: stack, room: room) ?? .zero)
                .zIndex(held ? 1 : 0)
            }
        }
        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: {
            if moving == nil { top.y = $0 }
        }
        .scaleEffect(moving?.scale(stack, in: room) ?? 1, anchor: .top)
        .offset(y: moving?.shift(stack, in: room) ?? 0)
    }

    #if os(iOS)
        /// Whether a finger held at `point` of the window takes up a widget.
        private func begins(at point: CGPoint, in stack: Stack) -> Bool {
            moving == nil && stack.cards.count > 1 && phone.changesTabs
                && stack.path(at: point.y - top.y) != nil
        }

        private func held(
            _ step: Holds.Step, at point: CGPoint, _ stack: Stack, in room: CGRect, scroll: UIScrollView
        ) {
            switch step {
            case .began:
                guard let path = stack.path(at: point.y - top.y) else { return }
                withAnimation(.snappy, completionCriteria: .logicallyComplete) {
                    moving = Moving(path: path, order: stack.paths, finger: point, began: point, top: top.y)
                } completion: {
                    looks += 1
                }
            case .moved:
                withAnimation(.interactiveSpring) { moving?.follow(point, in: stack, room: room) }
            case .ended:
                guard var landed = moving else { return }
                let inset = scroll.adjustedContentInset
                let end = scroll.contentSize.height + inset.bottom - scroll.bounds.height
                landed.land(
                    in: stack, room: room, up: scroll.contentOffset.y + inset.top,
                    down: end - scroll.contentOffset.y)
                withAnimation(.snappy, completionCriteria: .logicallyComplete) {
                    moving = landed
                } completion: {
                    settle(landed, scroll: scroll)
                }
            case .cancelled: withAnimation(.snappy) { moving = nil }
            }
        }

        /// The cards are drawn where they are to stand: now they stand there.
        private func settle(_ landed: Moving, scroll: UIScrollView) {
            guard moving == landed else { return }
            var still = Transaction()
            still.disablesAnimations = true
            withTransaction(still) {
                if landed.order != widgets.map(\.path) {
                    phone.changeTabs { [id = tab.id] in $0.arrange(id, landed.order) }
                }
                moving = nil
                scroll.contentOffset.y += landed.landing ?? 0
            }
        }
    #endif

    /// Under the last widget, as the button that changes an iPhone's own widgets is: the app's one
    /// way to its settings.
    private var foot: some View {
        HStack(spacing: 10) {
            if !phone.bar.tabs.contains(where: { $0.what == .files }) {
                Button(BarTab.files.title, systemImage: BarTab.files.icon, action: showFiles)
            }
            Button("Settings", systemImage: "gearshape") { settings = true }
        }
        .buttonStyle(FootButton())
        .padding(.vertical, 8)
    }

    /// `widgets` as the phone stacks them: those the person put in order as the file has `said`, then
    /// the others, the shortest first and those as tall as each other as they are read on the computer.
    static func inOrder(_ widgets: [PinnedPage], said: [String]? = nil) -> [PinnedPage] {
        let said = said ?? []
        func place(_ widget: PinnedPage) -> [Int] {
            let cells = widget.cells
            return [
                said.firstIndex(of: widget.path) ?? said.count, cells.height, cells.page, cells.y, cells.x,
            ]
        }
        return widgets.sorted { place($0).lexicographicallyPrecedes(place($1)) }
    }

    /// Opens what `widget` asked for when it was pressed: a file of the drive here, and a website
    /// in its own app when the phone has it, else in the browser.
    private func open(_ asked: String, from widget: PinnedPage) {
        if let site = HomeScreen.site(asked) {
            openURL(site)
        } else {
            linked = Phone.path(of: asked, from: widget).map(LinkedFile.init)
        }
    }

    /// The website `asked` names, when it is one.
    static func site(_ asked: String) -> URL? {
        guard let url = URL(string: asked), url.scheme?.lowercased() == "https", url.host() != nil
        else { return nil }
        return url
    }

    @ViewBuilder private var note: some View {
        if phone.state != .connected {
            if widgets.isEmpty {
                Reaching()
            } else if phone.lags {
                // Over what was last shown, whose words it would else run into.
                Reaching().fixedSize(horizontal: false, vertical: true).padding(24)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 22, style: .continuous))
                    .padding(40)
            }
        } else if !phone.showsHome {
            ContentUnavailableView(
                "Home needs a newer Northroom", systemImage: "arrow.down.circle",
                description: Text("Update Northroom on \(phone.computer?.name ?? "the computer")."))
        } else if let home = phone.home {
            if home.isEmpty {
                ContentUnavailableView(
                    "Nothing on Home yet", systemImage: "square.grid.2x2",
                    description: Text("Widgets you pin on the computer show here."))
            }
        } else {
            ProgressView()
        }
    }
}

/// A button under the widgets, on a small card of its own so that it reads over a painting.
private struct FootButton: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        let shape = RoundedRectangle(cornerRadius: 22, style: .continuous)
        configuration.label
            .padding(.horizontal, 18)
            .frame(minHeight: 44)
            .background { CardGround() }
            .clipShape(shape)
            .modifier(Rim(shape: shape))
            .contentShape(shape)
            .opacity(configuration.isPressed ? 0.6 : 1)
    }
}

/// How near a widget's card is to sight. From `near`, half a screen, its page runs.
enum Nearness: Int, Comparable {
    case away, near, inSight

    init(of card: GeometryProxy) {
        let own = CGRect(origin: .zero, size: card.size)
        guard let sight = card.bounds(of: .scrollView(axis: .vertical)) else { self = .away; return }
        self =
            sight.intersects(own)
            ? .inSight : sight.insetBy(dx: 0, dy: -sight.height / 2).intersects(own) ? .near : .away
    }

    static func < (one: Nearness, other: Nearness) -> Bool { one.rawValue < other.rawValue }
}

/// One pinned page, as wide as the phone and about as tall as it is on the computer, or as tall as
/// what it holds.
private struct WidgetCard: View {
    let widget: PinnedPage
    let height: CGFloat
    /// It says what it is called while its page does not run: one is being moved among them.
    let named: Bool
    let looks: Int
    let open: (String) -> Void
    @Environment(Phone.self) private var phone
    @Environment(\.skin) private var skin
    /// How near it is on its screen, which another may be over.
    @State private var near = Nearness.away
    @State private var shown = false
    /// Counts the times it came into sight, as with no scroll when the order changes.
    @State private var seen = 0

    var body: some View {
        ZStack {
            if widget.background != "none" { CardGround() }
            switch phone.lived[widget.path] {
            case .running(let page):
                LivePageView(
                    page: page,
                    asWidget: LivePageView.Pinned(
                        skin: WidgetSkin(skin, on: widget.background), looks: looks + seen
                    ) {
                        phone.holds[widget.path] = $0
                    },
                    open: open)
            case .refused:
                Text("\(widget.name) can’t be opened").font(.subheadline).foregroundStyle(.secondary)
            case .opening, nil: if named { Text(widget.name).font(.title).foregroundStyle(.secondary) }
            }
        }
        .frame(maxWidth: .infinity)
        .frame(height: height)
        .clipShape(shape)
        .modifier(Rim(shape: shape, on: widget.background != "none"))
        .contentShape(.accessibility, shape)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(widget.name)
        .accessibilityIdentifier("Widget")
        .onGeometryChange(for: Nearness.self, of: Nearness.init) {
            near = $0
            if near == .inSight { seen += 1 }
            if shown { phone.widget(widget.path, is: near) }
        }
        .onAppear {
            shown = true
            phone.widget(widget.path, is: near)
        }
        .onDisappear {
            shown = false
            phone.widget(widget.path, is: .away)
        }
    }

    private var shape: RoundedRectangle { RoundedRectangle(cornerRadius: 22, style: .continuous) }
}

extension PinnedPage {
    /// The file's name without its extension.
    var name: String { ((path as NSString).lastPathComponent as NSString).deletingPathExtension }

    /// The points a cell of Home's grid is high in the computer's first window.
    private static let cell = 20
    /// The tallest it is here for being tall on the computer: a page that fills what room it has,
    /// as a list that scrolls, leaves some of the phone to the others.
    private static let tallest = 460

    /// How tall it is on the phone when what its page holds is `held` tall, once the page said.
    func height(holding held: CGFloat?) -> CGFloat {
        let own = CGFloat(min(max(cells.height, 6) * PinnedPage.cell, PinnedPage.tallest))
        return max(own, min(held ?? 0, LiveWeb.widgetMost))
    }
}

/// A file of the drive that a page opened, by its path from the top, or from the computer's root.
struct LinkedFile: Hashable, Identifiable {
    var path: String
    var id: String { path }

    /// What its screen is called (`Item.title`).
    var title: String {
        let name = (path as NSString).lastPathComponent
        let bare = (name as NSString).pathExtension.lowercased()
        return ["md", "html", "htm"].contains(bare) ? (name as NSString).deletingPathExtension : name
    }
}

/// The file a page opened. It shows at once, and the file as soon as the computer has found it.
struct LinkedScreen: View {
    let file: LinkedFile
    /// It is a tab of its own, not opened over another.
    var inTab = false
    @Environment(Phone.self) private var phone
    @State private var item: Item?
    @State private var gone = false

    var body: some View {
        Group {
            if let item {
                FileScreen(item: item, inTab: inTab).id(item.id)
            } else {
                Group {
                    if gone {
                        ContentUnavailableView("This file is gone", systemImage: "doc.questionmark")
                    } else if inTab, phone.state != .connected {
                        Reaching()
                    } else {
                        ProgressView()
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .onGround()
                .modifier(Barless(on: inTab))
                .navigationTitle(file.title)
                #if os(iOS)
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar(inTab ? .automatic : .hidden, for: .tabBar)
                #endif
            }
        }
        .task(id: phone.state) { await look() }
        .onChange(of: phone.timesListed) { if gone { Task { await look() } } }
    }

    private func look() async {
        // The computer's ids last only while its Northroom runs, and a tab stays longer.
        guard phone.state == .connected, inTab || item == nil else { return }
        let found = await phone.file(at: file.path)
        guard phone.state == .connected, !Task.isCancelled else { return }
        item = found
        gone = found == nil
        if gone { phone.watchFolder(of: file.path) }
    }
}

extension Color {
    #if os(iOS)
        static let homeGround = Color(uiColor: .systemGroupedBackground)
        static let homeCard = Color(uiColor: .secondarySystemGroupedBackground)
    #else
        static let homeGround = Color(nsColor: .windowBackgroundColor)
        static let homeCard = Color(nsColor: .controlBackgroundColor)
    #endif
}

// MARK: What the phone knows of Home

extension Phone {
    /// The most live pages the computer runs for one device: one more ends its oldest, which
    /// would go on showing here and hear of nothing (`remote::live`).
    static let livesMost = 8

    /// Whether the computer says how its Home is.
    public var showsHome: Bool { can.contains("folders") && runsLivePages }

    /// The computer said what is pinned. One taken off there stops running here.
    func tookHome(_ widgets: [PinnedPage]) {
        let pinned = Set(widgets.map(\.path))
        widgetsNear = widgetsNear.filter { pinned.contains($0.key) }
        holds = holds.filter { pinned.contains($0.key) }
        for path in widgetsRun where !pinned.contains(path) { closeLive(path) }
        if home != widgets {
            home = widgets
            keep.home = widgets
        }
        var now = bar
        now.take(widgets)
        if now != bar { bar = now }
    }

    /// The card of the widget `path` is now so `near` to sight.
    func widget(_ path: String, is near: Nearness) {
        let before = widgetsNear.updateValue(near, forKey: path) ?? .away
        if near > before, let at = widgetsRun.firstIndex(of: path) { widgetsRun.append(widgetsRun.remove(at: at)) }
        // One that was not there may be there by now.
        if before == .away, lived[path] == .refused { endLive(path) }
        runWidgets()
    }

    /// Runs the widgets near sight that do not run yet, those in sight first, as far as there is
    /// room for them.
    func runWidgets() {
        let waiting = widgetsNear.filter { $0.value > .away && lived[$0.key] == nil }
        for (path, _) in waiting.sorted(by: { ($1.value, $0.key) < ($0.value, $1.key) }) {
            guard makeRoom(for: path) else { return }
            openLive(path)
            widgetsRun.append(path)
        }
    }

    /// Ends the widget furthest from sight when `file` would be one live page more than the computer
    /// runs, and of those as far the one that came near longest ago. None is ended for a widget no
    /// nearer than itself, whereas a file that was opened is over them all. Whether there is room.
    @discardableResult
    func makeRoom(for file: String) -> Bool {
        let running = lived.filter { $0.value != .refused && $0.key != file }.count
        guard running >= Phone.livesMost else { return true }
        let near = { (path: String) in self.widgetsNear[path] ?? .away }
        guard let furthest = widgetsRun.filter({ $0 != file }).min(by: { near($0) < near($1) }),
            widgetsNear[file].map({ near(furthest) < $0 }) ?? true
        else { return false }
        endLive(furthest)
        return true
    }

    /// There is no file at `path`: from now on the computer says when what its folder holds changes.
    func watchFolder(of path: String) {
        guard let top = tabsFollowed.top else { return }
        let isWhole = path.hasPrefix("/") || path.hasPrefix(top + "/")
        let folder = Phone.folder(of: isWhole ? path : "\(top)/\(path)")
        if folder != top, foldersWatched.insert(folder).inserted { watchFolders() }
    }

    /// Has the computer say what those folders hold, and the top of the drive, where the file of the
    /// tabs is (`TabsFile`): now, and each time that changes. It then says how Home is, too.
    func watchFolders() {
        if showsHome { send(.folders([""] + foldersWatched.sorted())) }
    }

    /// A part of what the watched `folder`, which is at `path`, holds came.
    func tookListing(of folder: String, at path: String, _ part: String, more: Bool) {
        listing += part
        if more { return }
        let all = Listed.all(in: listing)
        listing = ""
        guard let all else { return }
        if folder.isEmpty { tookTop(at: path, holding: all) }
        timesListed += 1
        // A widget that was not there runs once it is.
        let names = Set(all.map(\.name))
        for widget in widgetsNear.keys where lived[widget] == .refused && Phone.folder(of: widget) == path {
            if names.contains((widget as NSString).lastPathComponent) { endLive(widget) }
        }
        runWidgets()
    }

    private static func folder(of path: String) -> String { (path as NSString).deletingLastPathComponent }

    /// The path of the file `asked` names in a page of Home: from the page's folder, or from the
    /// top of the drive when it starts with a slash. `nil` when it leads out of the drive's top.
    static func path(of asked: String, from widget: PinnedPage) -> String? {
        joined(asked, to: folder(of: widget.path))
    }

    /// The path of the file `asked` names in the page `item`.
    func path(of asked: String, from item: Item) -> String? {
        guard let page = drivePath(of: item.id) else { return nil }
        return Phone.joined(asked, to: Phone.folder(of: page))
    }

    private static func joined(_ asked: String, to folder: String) -> String? {
        let fromTop = asked.hasPrefix("/")
        var names = fromTop ? [] : folder.split(separator: "/").map(String.init)
        for name in asked.split(separator: "/") where name != "." {
            if name != ".." {
                names.append(String(name))
            } else if names.popLast() == nil {
                return nil
            }
        }
        guard !names.isEmpty else { return nil }
        let fromRoot = !fromTop && folder.hasPrefix("/")
        return (fromRoot ? "/" : "") + names.joined(separator: "/")
    }

    /// The file at `path`, from the top of the drive or from the computer's root, as the computer
    /// lists it now. `nil` when the drive has no such file.
    func file(at path: String) async -> Item? {
        let token = UUID().uuidString
        guard let found = await request(.resolve(token: token, session: nil, path: path), token: token)
        else { return nil }
        let names = found.split(separator: "/").map(String.init)
        guard let name = names.last else { return nil }
        return await file(named: name, in: Array(names.dropLast()))
    }
}
