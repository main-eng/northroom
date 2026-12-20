import PhoneLink
import SwiftUI

/// A 3D model, opened (ADR-0015): its still at once, on the studio grey the computer draws it
/// on, the still the computer keeps for its own card and view.
extension Phone {
    /// Whether the computer says which files are 3D models and sends their stills; one from
    /// before has a model shown by its details.
    public var drawsModels: Bool { can.contains("models") }

    /// How often a still being drawn is asked for again, and for how long at most.
    static let stillAgain: Duration = .milliseconds(400)
    static let stillTries = 60

    /// Asks whether `file` is a 3D model, and for its still.
    public func askModel(of file: String) {
        guard drawsModels else { return }
        send(.model(file: file))
    }

    func tookModel(_ file: String, still: Data?, drawing: Bool) {
        if let still, let picture = PlatformPicture(data: still) {
            modelled[file] = .still(picture)
        } else if drawing {
            let tries = (modelTries[file] ?? 0) + 1
            modelTries[file] = tries
            modelled[file] = tries < Phone.stillTries ? .drawing : .undrawn
            guard tries < Phone.stillTries else { return }
            Task { [weak self] in
                try? await Task.sleep(for: Phone.stillAgain)
                guard let self, self.modelled[file] == .drawing else { return }
                self.askModel(of: file)
            }
        } else {
            modelled[file] = .undrawn
        }
    }

    /// Lets go of what is known of `file` as a model.
    public func discardModel(of file: String) {
        modelled[file] = nil
        modelTries[file] = nil
        discardScene(of: file)
    }
}

/// Whether a file is a 3D model, once the computer has said, and how far its still is.
public enum Modelled: Equatable {
    /// Its still, drawn.
    case still(PlatformPicture)
    /// Its still is being drawn.
    case drawing
    /// It cannot be drawn.
    case undrawn
    /// It is no 3D model.
    case notModel
}

/// An opened model: its still on studio grey, as large as the screen allows within a margin, as
/// the computer shows it, until the model is here to draw and its first frame is up; then the
/// model, turned by touch.
struct ModelView: View {
    let file: String
    let name: String
    @Environment(Phone.self) private var phone
    /// Whether the model's first frame is up, so the still is covered.
    @State private var drawn = false

    /// The grey of the computer's studio, which a still stands on (`board::face`).
    static let studio = Color(red: 0xd4 / 255, green: 0xd4 / 255, blue: 0xd4 / 255)
    /// The room kept around the studio's square.
    private static let margin = 16.0

    var body: some View {
        GeometryReader { space in
            let side = max(min(space.size.width, space.size.height) - 2 * ModelView.margin, 0)
            ZStack {
                #if canImport(UIKit)
                    if case .ready(let scene) = phone.scenes[file] {
                        TurningView(scene: scene, drawn: $drawn).accessibilityIdentifier("turning")
                    }
                #endif
                // The still stands over the model until its first frame is up.
                if !drawn {
                    ModelView.studio
                    still
                }
            }
            .frame(width: side, height: side)
            .position(x: space.size.width / 2, y: space.size.height / 2)
        }
        // The model is brought here to draw once it is known to be one.
        .onChange(of: phone.modelled[file], initial: true) { _, modelled in
            switch modelled {
            case .still?, .drawing?: phone.askScene(of: file)
            default: break
            }
        }
    }

    @ViewBuilder private var still: some View {
        Group {
            switch phone.modelled[file] {
            case .still(let picture):
                Image(picture: picture).resizable().interpolation(.high).scaledToFit()
                    .accessibilityLabel(name)
            case .undrawn:
                Image(systemName: "cube").font(.largeTitle).foregroundStyle(.secondary)
                    .accessibilityLabel("This model can't be drawn")
            default:
                Image(systemName: "cube").font(.largeTitle).foregroundStyle(.secondary)
                    .overlay(alignment: .bottom) { ProgressView().offset(y: 40) }
            }
        }
    }
}
