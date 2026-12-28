import PhoneLink
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

enum DraftError: LocalizedError {
    case offline, start, changed, importFailed, size, full

    var errorDescription: String? {
        switch self {
        case .offline: "Reconnect to your computer before sending."
        case .start: "Couldn’t start this agent. Check its sign-in and the session on your computer."
        case .changed: "Couldn’t confirm delivery. Check the conversation before sending again."
        case .importFailed: "Couldn’t attach the file. Check the file and your connection."
        case .size: "Choose a file up to 20 MB."
        case .full: "Attach up to eight files at a time."
        }
    }
}

struct DraftFile: Identifiable {
    let id = UUID()
    let name: String
    var bytes: Data?
    var file: String?
}

/// The original stays here until the computer acknowledges a send. Reusing an
/// uploaded ID on retry avoids copying the same file into the drive twice.
@MainActor @Observable final class Draft {
    var text = ""
    var files: [DraftFile] = []
    var error: String?
    var busy = false
    /// It was sent a moment ago. A second press meant for Send would meet what stands there now.
    private(set) var justSent = false
    var ready: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !files.isEmpty }
    static let most = 20 * 1024 * 1024
    static let settlesIn: Duration = .milliseconds(600)

    func add(_ item: Item) {
        guard !files.contains(where: { $0.file == item.id }) else { return }
        add(DraftFile(name: item.fileName, file: item.id))
    }

    func add(_ file: DraftFile) {
        guard files.count < 8 else { error = DraftError.full.localizedDescription; return }
        guard (file.bytes?.count ?? 0) <= Self.most else { error = DraftError.size.localizedDescription; return }
        files.append(file)
    }

    func submit(phone: Phone, send: (String, [String]) async throws -> Void) async {
        guard ready, !busy else { return }
        busy = true
        defer { busy = false }
        error = nil
        do {
            guard phone.state == .connected, let computer = phone.computer else { throw DraftError.offline }
            for index in files.indices {
                guard let data = files[index].bytes else { continue }
                let id = try await phone.upload(data, name: files[index].name)
                guard phone.computer?.key == computer.key else { throw DraftError.offline }
                files[index].file = id
                files[index].bytes = nil
            }
            try await send(text.trimmingCharacters(in: .whitespacesAndNewlines), files.compactMap(\.file))
            text = ""
            files = []
            settle()
        } catch { self.error = error.localizedDescription }
    }

    private func settle() {
        justSent = true
        Task {
            try? await Task.sleep(for: Self.settlesIn)
            justSent = false
        }
    }
}

struct MessageComposer: View {
    @Bindable var draft: Draft
    var focused: FocusState<Bool>.Binding
    var attach: Bool
    /// Stops what the agent is doing; `nil` while it does nothing. It is where Send is until there
    /// is something to send.
    var stop: (() -> Void)?
    /// Calls the agent by its own voice; `nil` when it has none. It stands where Send does, too.
    var talk: (() -> Void)?
    let send: (String, [String]) async throws -> Void
    @Environment(Phone.self) private var phone
    @State private var picking = false
    @State private var drive = false
    @State private var library = false
    @State private var photo: PhotosPickerItem?
    @State private var camera = false

    var body: some View {
        VStack(spacing: 4) {
            if let error = draft.error {
                Text(error).foregroundStyle(.red).font(.footnote).padding(.horizontal)
            }
            if !draft.files.isEmpty {
                ScrollView(.horizontal) {
                    HStack {
                        ForEach(draft.files) { file in
                            Button { draft.files.removeAll { $0.id == file.id } } label: {
                                Label(file.name, systemImage: "xmark.circle.fill").lineLimit(1)
                            }
                            .accessibilityLabel("Remove " + file.name)
                            .buttonStyle(.bordered)
                        }
                    }.padding(.horizontal)
                }
                if draft.files.contains(where: { $0.bytes != nil }) {
                    Text("Phone files are copied to the top of your drive when sent.")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            HStack(alignment: .bottom, spacing: 6) {
                if attach { attachments }
                TextField("Message", text: $draft.text, axis: .vertical)
                    .lineLimit(1...5)
                    .focused(focused)
                    .padding(.vertical, 14)
                    .accessibilityIdentifier("Message")
                    .accessibilityHint("Type or use keyboard dictation")
                if draft.busy {
                    ProgressView().frame(width: 44, height: 48)
                } else if draft.ready {
                    Button {
                        Task { await draft.submit(phone: phone, send: send) }
                    } label: {
                        Image(systemName: "arrow.up.circle.fill").font(.system(size: 34))
                            .foregroundStyle(.tint)
                            .frame(width: 44, height: 48)
                    }
                    .accessibilityLabel("Send")
                    .disabled(phone.state != .connected || phone.starting)
                } else if let stop {
                    Button(action: stop) {
                        Image(systemName: "stop.circle.fill").font(.system(size: 34))
                            .foregroundStyle(.tint)
                            .frame(width: 44, height: 48)
                    }
                    .accessibilityLabel("Stop")
                    .disabled(phone.state != .connected || draft.justSent)
                } else if let talk {
                    Button(action: talk) {
                        Image(systemName: "waveform.circle.fill").font(.system(size: 34))
                            .foregroundStyle(.tint)
                            .frame(width: 44, height: 48)
                    }
                    .accessibilityLabel("Talk")
                    .disabled(phone.state != .connected || draft.justSent)
                }
            }
            .padding(.leading, attach ? 4 : 20).padding(.trailing, 5)
            .glass(in: RoundedRectangle(cornerRadius: 25, style: .continuous))
            .padding(.horizontal, 12).padding(.vertical, 8)
        }
        .disabled(draft.busy)
        .sheet(isPresented: $drive) {
            NavigationStack {
                DrivePicker(folder: nil) { item in draft.add(item); drive = false }
                    .toolbar { Button("Cancel") { drive = false } }
            }
            .givesWay()
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.data]) { result in
            load { try await Self.localFile(result.get()) }
        }
        .photosPicker(isPresented: $library, selection: $photo, matching: .images)
        .onChange(of: phone.timesCalled) { (picking, library) = (false, false) }
        .onChange(of: photo) { _, chosen in
            guard let chosen else { return }
            photo = nil
            load {
                guard let data = try await chosen.loadTransferable(type: Data.self) else { throw DraftError.importFailed }
                let ext = chosen.supportedContentTypes.first?.preferredFilenameExtension ?? "jpg"
                return DraftFile(name: "Photo." + ext, bytes: data)
            }
        }
        #if os(iOS)
        .fullScreenCover(isPresented: $camera) {
            Capture { data in
                camera = false
                if let data { draft.add(DraftFile(name: "Photo.jpg", bytes: data)) }
            }.ignoresSafeArea().givesWay()
        }
        #endif
    }

    private var attachments: some View {
        Menu {
            Button("From drive", systemImage: "desktopcomputer") { drive = true }
            Button("Choose file", systemImage: "folder") { picking = true }
            Button("Photo library", systemImage: "photo") { library = true }
            #if os(iOS)
            if UIImagePickerController.isSourceTypeAvailable(.camera) {
                Button("Take photo", systemImage: "camera") { camera = true }
            }
            #endif
        } label: {
            Image(systemName: "plus").frame(width: 44, height: 48)
        }
        .accessibilityLabel("Attach")
        .disabled(draft.files.count >= 8)
    }

    private func load(_ read: @escaping () async throws -> DraftFile) {
        draft.busy = true
        Task {
            defer { draft.busy = false }
            do { draft.add(try await read()) }
            catch { draft.error = error.localizedDescription }
        }
    }

    nonisolated private static func localFile(_ url: URL) async throws -> DraftFile {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        let data = try handle.read(upToCount: 20 * 1024 * 1024 + 1) ?? Data()
        return DraftFile(name: url.lastPathComponent, bytes: data)
    }
}

/// Chooses a file of the drive.
struct DrivePicker: View {
    let folder: Item?
    let picked: (Item) -> Void
    @Environment(Phone.self) private var phone

    var body: some View {
        List {
            if case .listed(_, let items) = phone.folders[folder?.id ?? Phone.top] {
                ForEach(items.filter { $0.kind != "terminal" }) { item in
                    if item.isFolder {
                        NavigationLink { DrivePicker(folder: item, picked: picked) } label: { ItemRow(item: item) }
                    } else {
                        Button { picked(item) } label: { ItemRow(item: item) }.buttonStyle(.plain)
                    }
                }
                .skinnedRows(raised: true)
            } else if case .gone = phone.folders[folder?.id ?? Phone.top] {
                Text("Folder unavailable")
            } else { ProgressView() }
        }
        .onGround()
        .navigationTitle(folder?.name ?? "Drive")
        .task { await phone.list(folder: folder?.id) }
    }
}

#if os(iOS)
private struct Capture: UIViewControllerRepresentable {
    let completion: (Data?) -> Void
    func makeCoordinator() -> Delegate { Delegate(completion) }
    func makeUIViewController(context: Context) -> UIImagePickerController {
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        picker.delegate = context.coordinator
        return picker
    }
    func updateUIViewController(_ picker: UIImagePickerController, context: Context) {}
    final class Delegate: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let done: (Data?) -> Void
        init(_ done: @escaping (Data?) -> Void) { self.done = done }
        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { done(nil) }
        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            done((info[.originalImage] as? UIImage)?.jpegData(compressionQuality: 0.88))
        }
    }
}
#endif
