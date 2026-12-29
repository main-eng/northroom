import PhoneLink
import PhoneNotice
import SwiftUI

/// The app's settings: its tabs, how loud a session's notice is, and the computer it is paired
/// with. The tabs can be moved, taken out, named and given a symbol, and a page of Home or any file
/// of the drive can be put in: that is written into a file on the computer (`TabsFile`), and
/// what an agent changes there shows here at once.
struct SettingsScreen: View {
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    /// A file is being chosen.
    @State private var choosing = false
    @State private var forgetting = false
    @State private var alert = SessionAlert.chosen

    var body: some View {
        NavigationStack {
            List {
                Group {
                    Section {
                        ForEach(phone.bar.tabs) { tab in
                            // Not a list being edited, whose rows open nothing when pressed.
                            NavigationLink(value: tab) {
                                HStack {
                                    Label(tab.title, systemImage: tab.icon)
                                    Spacer()
                                    if tab.canGo {
                                        Button("Remove \(tab.title)", systemImage: "minus.circle.fill") {
                                            withAnimation { phone.changeTabs { $0.remove(tab.id) } }
                                        }
                                        .labelStyle(.iconOnly)
                                        .buttonStyle(.borderless)
                                        .foregroundStyle(.red)
                                    }
                                }
                            }
                        }
                        .onMove { from, to in
                            var ids = phone.bar.tabs.map(\.id)
                            ids.move(fromOffsets: from, toOffset: to)
                            phone.changeTabs { [ids] in $0.order(ids) }
                        }
                    } header: {
                        Heading("Tabs")
                    }
                    .disabled(!phone.changesTabs)
                    Section {
                        ForEach(phone.bar.off) { tab in
                            adding(tab.title, tab.icon) { withAnimation { phone.changeTabs { $0.add(tab.id) } } }
                        }
                        adding("Choose a File…", "doc.badge.plus") { choosing = true }
                    } footer: {
                        Text(note)
                    }
                    .disabled(phone.bar.isFull || !phone.changesTabs)
                    if !phone.others.isEmpty {
                        Section {
                            ForEach(phone.computers, id: \.key) { one in
                                Button {
                                    dismiss()
                                    Task { await phone.show(one) }
                                } label: {
                                    HStack {
                                        Label(one.name, systemImage: "desktopcomputer")
                                        Spacer()
                                        if one.key == phone.computer?.key { Image(systemName: "checkmark") }
                                    }
                                }
                                .accessibilityAddTraits(one.key == phone.computer?.key ? .isSelected : [])
                            }
                        } header: {
                            Heading("Computers")
                        }
                    }
                    Section {
                        Picker("Session alerts", selection: $alert) {
                            Text("Silent").tag(SessionAlert.silent)
                            Text("Vibrate").tag(SessionAlert.vibrate)
                            Text("Sound").tag(SessionAlert.sound)
                        }
                        .onChange(of: alert) { _, chosen in SessionAlert.chosen = chosen }
                        Button("Forget This Computer", role: .destructive) { forgetting = true }
                            .foregroundStyle(.red)
                            .confirmationDialog(
                                phone.others.isEmpty
                                    ? "Disconnect and remove this computer from the phone?"
                                    : "Take this computer out of your devices? Your others forget it too.",
                                isPresented: $forgetting, titleVisibility: .visible
                            ) {
                                Button("Forget This Computer", role: .destructive) {
                                    dismiss()
                                    Task { await phone.forget() }
                                }
                            }
                        NavigationLink("Acknowledgments") { Acknowledgments() }
                    } header: {
                        Heading(phone.computer?.name ?? "Computer")
                    }
                }
                .skinnedRows(raised: true)
            }
            .onGround()
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .navigationTitle("Settings")
            .toolbar { Button("Done") { dismiss() } }
            .navigationDestination(for: BarTab.self) { TabLook(tab: $0) }
        }
        .sheet(isPresented: $choosing) {
            NavigationStack {
                DrivePicker(folder: nil) { item in
                    if let path = phone.drivePath(of: item.id) { phone.changeTabs { $0.add(file: path) } }
                    choosing = false
                }
                .toolbar { Button("Cancel") { choosing = false } }
            }
            .givesWay()
        }
    }

    private var note: String {
        if phone.tabsFollowed.broken {
            return "“\(TabsFile.name)” on your computer has a mistake in it, so the tabs are as they were "
                + "before. Ask your agent to fix it."
        }
        if !phone.changesTabs { return "The tabs can be changed while your computer is connected." }
        if phone.bar.isFull { return "There is room for five. Take one out to add another." }
        return "Hold a tab and drag to move it, or ask your agent to change them."
    }

    private func adding(_ title: String, _ symbol: String, add: @escaping () -> Void) -> some View {
        Button(action: add) {
            HStack {
                Label(title, systemImage: symbol)
                Spacer()
                Image(systemName: "plus.circle.fill").foregroundStyle(phone.bar.isFull ? .gray : .green)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .tint(.primary)
        .accessibilityLabel("Add \(title)")
    }
}

/// What a part of Settings is called, in the theme's heading face when it has one.
private struct Heading: View {
    let words: String
    @Environment(\.skin) private var skin

    init(_ words: String) { self.words = words }

    var body: some View {
        // The system writes a heading over rows at 15 points.
        if let face = skin.heading(15) { Text(words).font(face) } else { Text(words) }
    }
}

/// The name and the symbol of one tab.
private struct TabLook: View {
    let tab: BarTab
    @Environment(Phone.self) private var phone
    @State private var name = ""

    var body: some View {
        Form {
            TextField(tab.ownName, text: $name)
                .skinnedRows(raised: true)
                .accessibilityIdentifier("Name")
                .onChange(of: name) { _, name in phone.changeTabs { $0.name(tab.id, name) } }
                // An agent named it meanwhile, and that stays.
                .onChange(of: now.name ?? "") { _, given in
                    if given != name.trimmingCharacters(in: .whitespacesAndNewlines) { name = given }
                }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 52), spacing: 8)], spacing: 8) {
                ForEach(BarTab.symbols, id: \.self) { symbol in
                    let chosen = symbol == now.icon
                    Button {
                        phone.changeTabs { $0.symbol(tab.id, symbol) }
                    } label: {
                        Image(systemName: symbol).font(.title3).frame(width: 52, height: 48)
                            .background(
                                chosen ? AnyShapeStyle(.tint.opacity(0.2)) : AnyShapeStyle(.clear),
                                in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(chosen ? .isSelected : [])
                }
            }
            .padding(.vertical, 6)
            .skinnedRows(raised: true)
        }
        .onGround()
        .navigationTitle(now.title)
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
        #endif
        .onAppear { name = tab.name ?? "" }
    }

    /// The tab as it is now: `tab` is as it was when it was pressed.
    private var now: BarTab { phone.bar.tabs.first { $0.id == tab.id } ?? tab }
}
