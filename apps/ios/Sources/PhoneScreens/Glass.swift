import PhoneLink
import SwiftUI

/// The theme's painting behind glass, over all of a screen or in one card of it, as the computer
/// has its panes over it (`scene.wgsl`): the frosted copy as it lies in the window, wherever what
/// this fills stands or scrolls to, under the glass's tint, which is as thick as the computer
/// worked out that text on it needs.
struct Frosted: View {
    let painting: Painting
    /// How far past the window's edges it reaches, for what the system draws beside where it says.
    var beyond: CGFloat = 0
    @Environment(\.skin) private var skin

    var body: some View {
        GeometryReader { _ in
            painting.frosted
                .resizable()
                .interpolation(.high)
                .frame(
                    width: Frosted.window.width + 2 * beyond, height: Frosted.window.height + 2 * beyond
                )
                .visualEffect { [beyond] copy, place in
                    let at = place.frame(in: .global)
                    // Home's cards are drawn smaller while one is moved, and the painting is not.
                    let scale = max(0.01, at.width / max(1, place.size.width))
                    return copy.scaleEffect(1 / scale, anchor: .topLeading)
                        .offset(x: -(at.minX + beyond) / scale, y: -(at.minY + beyond) / scale)
                }
        }
        .overlay(Color(hex: skin.dress?.colors["ground"]) ?? .clear)
        .clipped()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private static var window: CGSize {
        #if canImport(UIKit)
            UIScreen.main.bounds.size
        #else
            .zero
        #endif
    }
}

/// A card of Home: glass over the painting with light on its rim, or the theme's panel, or the
/// system's own.
struct CardGround: View {
    @Environment(\.skin) private var skin

    var body: some View {
        if let painting = skin.painting {
            Frosted(painting: painting)
        } else if skin.dress?.picture != nil {
            // The painting is on its way, or cannot be drawn here.
            skin.raised
        } else {
            skin.panel ?? Color.homeCard
        }
    }
}

/// The light the top of a pane catches, which fades down its sides, and what lifts it off the
/// painting; or the theme's line round a card on a plain ground.
struct Rim: ViewModifier {
    let shape: RoundedRectangle
    var on = true
    @Environment(\.skin) private var skin

    // One view whatever the theme brings: another in its place would make the card's page anew, as
    // when the painting is ready after it.
    func body(content: Content) -> some View {
        let edge = on ? skin.painting?.pictured.edge : nil
        content
            .overlay {
                if let edge {
                    shape.strokeBorder(
                        LinearGradient(
                            colors: [edge, edge.opacity(0.28)], startPoint: .top, endPoint: .bottom),
                        lineWidth: 1
                    )
                    .allowsHitTesting(false)
                } else if on, let line = skin.line {
                    shape.strokeBorder(line, lineWidth: 1).allowsHitTesting(false)
                }
            }
            .background {
                if edge != nil { shape.fill(.black.opacity(0.3)).blur(radius: 8).offset(y: 1) }
            }
    }
}

extension Pictured {
    /// The light on a pane's rim.
    fileprivate var edge: Color? {
        // The scene's numbers hold it after the glass's tint (`scene::numbered`).
        guard scene.count > 40 else { return nil }
        let light = scene[36..<40].map(Double.init)
        return Color(.sRGB, red: light[0], green: light[1], blue: light[2], opacity: light[3])
    }
}

/// A button filled with the accent, its words in the theme's colour for there.
struct Filled: ViewModifier {
    @Environment(\.skin) private var skin

    func body(content: Content) -> some View {
        content.buttonStyle(.borderedProminent).foregroundStyle(skin.onAccent)
    }
}

/// What a whole screen stands on: glass over all of the painting, or the theme's ground.
private struct ScreenGround: View {
    var beyond: CGFloat = 0
    @Environment(\.skin) private var skin

    var body: some View {
        if let painting = skin.painting {
            Frosted(painting: painting, beyond: beyond)
        } else if let ground = skin.ground {
            ground
        }
    }
}

/// The ground of a screen again, over what scrolls under the clock.
struct ClockGround: View {
    /// How tall the system's bar under the clock is, when its buttons float: what scrolls shows round
    /// them.
    var buttons: CGFloat?
    @Environment(\.skin) private var skin

    var body: some View {
        GeometryReader { room in
            let top = room.safeAreaInsets.top
            // A sheet begins under the clock.
            let sheet = room.frame(in: .global).minY - top > 1
            ground
                .frame(height: buttons.map { sheet ? 0 : max(0, top - $0) } ?? top)
                .offset(y: -top)
        }
        .frame(height: 0)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    @ViewBuilder private var ground: some View {
        if skin.ground == nil {
            Rectangle().fill(.bar)
        } else {
            ScreenGround()
                .mask {
                    LinearGradient(
                        stops: [.init(color: .black, location: 0.7), .init(color: .clear, location: 1)],
                        startPoint: .top, endPoint: .bottom)
                }
        }
    }
}

/// What Home stands on: the painting itself, alive while it is in sight, or the theme's ground.
struct HomeGround: View {
    @Environment(\.skin) private var skin
    @Environment(\.scenePhase) private var phase
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var inSight = false
    @State private var savesPower = ProcessInfo.processInfo.isLowPowerModeEnabled

    var body: some View {
        Group {
            if let painting = skin.painting {
                #if canImport(UIKit)
                    LivingScene(painting: painting, moves: moves && painting.pictured.lives)
                #else
                    Frosted(painting: painting)
                #endif
            } else {
                skin.ground ?? Color.homeGround
            }
        }
        .onAppear { inSight = true }
        .onDisappear { inSight = false }
        .onReceive(
            NotificationCenter.default.publisher(for: .NSProcessInfoPowerStateDidChange)
                .receive(on: RunLoop.main)
        ) { _ in savesPower = ProcessInfo.processInfo.isLowPowerModeEnabled }
        .accessibilityHidden(true)
    }

    /// It moves only while someone sees it, and lets it.
    private var moves: Bool { skin.moves && inSight && phase == .active && !still && !savesPower }
}

extension View {
    /// Stands a screen on the theme's ground, its lists too; on the system's without a theme.
    func onGround() -> some View { modifier(OnGround()) }

    /// Stands a bar over what scrolls on the ground its screen has; on the system's own without a
    /// theme.
    func onBar() -> some View { modifier(OnBar()) }

    /// A list's rows as the theme has them: on the ground itself, or `raised` off it a step.
    func skinnedRows(raised: Bool = false) -> some View { modifier(SkinnedRows(raised: raised)) }
}

/// Stands a sheet that has no screen of its own in it on the theme's ground.
struct SheetGround: ViewModifier {
    @Environment(\.skin) private var skin

    func body(content: Content) -> some View {
        if skin.ground == nil {
            content
        } else {
            content.presentationBackground { ScreenGround(beyond: 24).environment(\.skin, skin) }
        }
    }
}

private struct OnGround: ViewModifier {
    @Environment(\.skin) private var skin

    func body(content: Content) -> some View {
        content
            .scrollContentBackground(skin.ground == nil ? .automatic : .hidden)
            .background { ScreenGround().ignoresSafeArea() }
    }
}

private struct OnBar: ViewModifier {
    @Environment(\.skin) private var skin

    func body(content: Content) -> some View {
        if skin.ground == nil { content.background(.bar) } else { content.background { ScreenGround() } }
    }
}

private struct SkinnedRows: ViewModifier {
    let raised: Bool
    @Environment(\.skin) private var skin

    func body(content: Content) -> some View {
        content
            .listRowBackground(skin.ground.map { _ in raised ? skin.raised : Color.clear })
            .listRowSeparatorTint(skin.line)
    }
}

/// What a message that is not the person's, or a card in one, is filled with: a step off the
/// ground.
struct Raised: ShapeStyle {
    func resolve(in environment: EnvironmentValues) -> Color {
        #if os(iOS)
            environment.skin.raised ?? Color(uiColor: .secondarySystemBackground)
        #else
            environment.skin.raised ?? Color(nsColor: .controlBackgroundColor)
        #endif
    }
}

extension ShapeStyle where Self == Raised {
    static var bubble: Raised { Raised() }
}
