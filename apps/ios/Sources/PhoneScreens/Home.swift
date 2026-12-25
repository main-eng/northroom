import PhoneLink
import SwiftUI

/// The computer's Home on the phone, or one page of it that has a tab of its own: the widgets
/// pinned there, running live, one under another. The short ones come first, so the first screen
/// holds as many as it can. They are pinned, moved and taken off on the computer.
struct HomeScreen: View {
    let tab: BarTab
    /// Opens the inbox or the files over Home, which they are when they have no tab.
    var show: (BarTab) -> Void = { _ in }
    @Environment(Phone.self) private var phone
    @Environment(\.openURL) private var openURL
    /// The file a widget opened.
    @State private var linked: LinkedFile?
    @State private var settings = false
    /// Whether the cards were scrolled up over the painting, as far as the clock.
    @State private var covered = false
    @Environment(\.skin) private var skin
    /// The space around the widgets and between them.
    private static let space: CGFloat = 12

    var body: some View {
        NavigationStack {
            GeometryReader { room in
                ScrollView {
                    // Not a lazy stack: scrolled to where a card is about to leave, that one laid
                    // itself out without end.
                    VStack(spacing: HomeScreen.space) {
                        if opening > 0 {
                            Color.clear.frame(height: room.size.height * opening)
                                .onGeometryChange(for: Bool.self) {
                                    $0.frame(in: .scrollView(axis: .vertical)).maxY < 0
                                } action: { covered = $0 }
                        }
                        if isHome, phone.waiting > 0, lacks(.inbox) { waiting }
                        ForEach(widgets) { widget in
                            WidgetCard(widget: widget, least: least(in: room.size.height)) {
                                open($0, from: widget)
                            }
                        }
                        // What was last shown must not pass for what is there now.
                        .opacity(phone.state == .connected ? 1 : 0.35)
                        .allowsHitTesting(phone.state == .connected)
                        if isHome { foot }
                    }
                    .padding(HomeScreen.space)
                }
            }
            .background { HomeGround().ignoresSafeArea() }
            .overlay { note }
            .modifier(Barless(covers: opening == 0 || covered))
            // Back buttons read it.
            .navigationTitle(tab.title)
            .navigationDestination(item: $linked) { LinkedScreen(file: $0) }
        }
        .sheet(isPresented: $settings) { SettingsScreen() }
    }

    private var isHome: Bool { tab.what == .home }

    /// The share of the screen over the first card that is left to the theme's painting: the cards
    /// are as wide as the phone, so it would show nowhere else. A widget that has a tab to itself
    /// has all of it.
    private var opening: CGFloat { skin.painting == nil || (!isHome && widgets.count == 1) ? 0 : 0.2 }

    private var widgets: [PinnedPage] {
        HomeScreen.inOrder(phone.bar.widgets(of: tab, among: phone.home ?? []))
    }

    /// The least height of a widget in a screen `height` tall: one alone in its tab has all of it.
    private func least(in height: CGFloat) -> CGFloat {
        !isHome && widgets.count == 1 ? height - 2 * HomeScreen.space : 0
    }

    private func lacks(_ tab: BarTab) -> Bool { !phone.bar.tabs.contains { $0.what == tab.what } }

    /// Agents wait for the person and no tab says so: it comes before everything else.
    private var waiting: some View {
        Button { show(.inbox) } label: {
            Label(
                phone.waiting == 1 ? "1 session needs you" : "\(phone.waiting) sessions need you",
                systemImage: "tray.full"
            )
            .font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
        }
        .modifier(Filled())
        .buttonBorderShape(.capsule)
    }

    /// Under the last widget, as the button that changes an iPhone's own widgets is: the app's one
    /// way to its settings.
    private var foot: some View {
        HStack(spacing: 10) {
            ForEach([BarTab.inbox, .files].filter(lacks)) { tab in
                Button(tab.title, systemImage: tab.icon) { show(tab) }
            }
            Button("Settings", systemImage: "gearshape") { settings = true }
        }
        .buttonStyle(FootButton())
        .padding(.vertical, 8)
    }

    /// `widgets` as the phone stacks them: the shortest first, and those as tall as each other
    /// as they are read on the computer.
    static func inOrder(_ widgets: [PinnedPage]) -> [PinnedPage] {
        func place(_ widget: PinnedPage) -> [Int] {
            let cells = widget.cells
            return [cells.height, cells.page, cells.y, cells.x]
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
            } else {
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
    /// It is no shorter than this.
    let least: CGFloat
    let open: (String) -> Void
    @Environment(Phone.self) private var phone
    @Environment(\.skin) private var skin
    /// How near it is on its screen, which another may be over.
    @State private var near = Nearness.away
    @State private var shown = false

    var body: some View {
        ZStack {
            if widget.background != "none" { CardGround() }
            switch phone.lived[widget.path] {
            case .running(let page):
                LivePageView(
                    page: page,
                    asWidget: LivePageView.Pinned(skin: WidgetSkin(skin, on: widget.background)) {
                        phone.holds[widget.path] = $0
                    },
                    open: open)
            case .refused:
                Text("\(widget.name) can’t be opened").font(.subheadline).foregroundStyle(.secondary)
            case .opening, nil: EmptyView()
            }
        }
        .frame(height: max(least, widget.height(holding: phone.holds[widget.path])))
        .clipShape(shape)
        .modifier(Rim(shape: shape, on: widget.background != "none"))
        .onGeometryChange(for: Nearness.self, of: Nearness.init) {
            near = $0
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
        home = widgets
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
