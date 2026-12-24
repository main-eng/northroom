import PhoneLink
import SwiftUI

/// The computer's Home on the phone: the pages pinned there, running live, one under another.
/// The short ones come first, so the first screen holds as many as it can. They are pinned,
/// moved and taken off on the computer.
struct HomeScreen: View {
    @Environment(Phone.self) private var phone
    @Environment(\.openURL) private var openURL
    /// The file a widget opened.
    @State private var linked: LinkedFile?
    /// The widgets in sight, or near enough to be drawn.
    @State private var drawn: Set<String> = []

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(spacing: 12) {
                    ForEach(widgets) { widget in
                        WidgetCard(widget: widget) { open($0, from: widget) }
                            .onAppear {
                                drawn.insert(widget.id)
                                phone.showWidget(widget.path)
                            }
                            .onDisappear { drawn.remove(widget.id) }
                    }
                }
                .padding(12)
                // What was last shown must not pass for what is there now.
                .opacity(phone.state == .connected ? 1 : 0.35)
                .allowsHitTesting(phone.state == .connected)
            }
            .background(Color.homeGround)
            .overlay { note }
            // What scrolls by does not run into the clock.
            .overlay(alignment: .top) {
                Color.clear.frame(height: 0).background(.bar, ignoresSafeAreaEdges: .top)
            }
            // The tab says where this is, so there is no bar; back buttons still read the title.
            .navigationTitle("Home")
            #if os(iOS)
                .toolbar(.hidden, for: .navigationBar)
            #endif
            .navigationDestination(item: $linked) { LinkedScreen(file: $0) }
        }
        // A page opened over Home may have taken a widget's place (`Phone.makeRoom`).
        .onChange(of: linked) { _, linked in
            if linked == nil { drawn.forEach(phone.showWidget) }
        }
    }

    private var widgets: [PinnedPage] { HomeScreen.inOrder(phone.home ?? []) }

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

/// One pinned page, as wide as the phone and about as tall as it is on the computer, or as tall as
/// what it holds.
private struct WidgetCard: View {
    let widget: PinnedPage
    let open: (String) -> Void
    @Environment(Phone.self) private var phone

    var body: some View {
        ZStack {
            Color.homeCard
            switch phone.lived[widget.path] {
            case .running(let page):
                LivePageView(page: page, asWidget: { phone.holds[widget.path] = $0 }, open: open)
            case .refused:
                Text("\(widget.name) can’t be opened").font(.subheadline).foregroundStyle(.secondary)
            case .opening, nil: EmptyView()
            }
        }
        .frame(height: widget.height(holding: phone.holds[widget.path]))
        .clipShape(RoundedRectangle(cornerRadius: 22, style: .continuous))
    }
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

    /// Its name as the computer lists it: a page without its extension.
    var name: String {
        let name = (path as NSString).lastPathComponent
        return name.hasSuffix(".md") ? String(name.dropLast(3)) : name
    }
}

/// The file a page opened. It shows at once, and the file as soon as the computer has found it.
struct LinkedScreen: View {
    let file: LinkedFile
    @Environment(Phone.self) private var phone
    @State private var item: Item?
    @State private var gone = false

    var body: some View {
        if let item {
            FileScreen(item: item)
        } else {
            Group {
                if gone {
                    ContentUnavailableView("This file is gone", systemImage: "doc.questionmark")
                } else {
                    ProgressView()
                }
            }
            .navigationTitle(file.name)
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar(.hidden, for: .tabBar)
            #endif
            .task(id: phone.state) {
                guard phone.state == .connected else { return }
                item = await phone.file(at: file.path)
                gone = item == nil
            }
        }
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
        for path in widgetsRun where !pinned.contains(path) { closeLive(path) }
        holds = holds.filter { pinned.contains($0.key) }
        widgetsRun.removeAll { !pinned.contains($0) }
        home = widgets
    }

    /// The widget `path` came into sight: it runs, if it does not yet.
    func showWidget(_ path: String) {
        widgetsRun.removeAll { $0 == path }
        if lived[path] == nil { openLive(path) }
        widgetsRun.append(path)
    }

    /// Ends the widget that came into sight longest ago when `file` would be one live page more
    /// than the computer runs.
    func makeRoom(for file: String) {
        let running = lived.filter { $0.value != .refused && $0.key != file }.count
        guard running >= Phone.livesMost, let oldest = widgetsRun.first(where: { $0 != file }) else { return }
        widgetsRun.removeAll { $0 == oldest }
        closeLive(oldest)
    }

    /// The path of the file `asked` names in a page of Home: from the page's folder, or from the
    /// top of the drive when it starts with a slash. `nil` when it leads out of the drive's top.
    static func path(of asked: String, from widget: PinnedPage) -> String? {
        joined(asked, to: (widget.path as NSString).deletingLastPathComponent)
    }

    /// The path of the file `asked` names in the page `item`.
    func path(of asked: String, from item: Item) -> String? {
        guard let page = drivePath(of: item.id) else { return nil }
        return Phone.joined(asked, to: (page as NSString).deletingLastPathComponent)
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
