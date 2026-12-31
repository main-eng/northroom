import Foundation

/// What this device draws a diagram on in one look, and writes its words in, each `#rrggbb`: the
/// computer makes the diagram's other colours of the two (docs/phone-link.md, Diagrams).
public struct Paper: Equatable, Hashable, Sendable {
    public var ground: String
    public var ink: String

    public init(ground: String, ink: String) {
        self.ground = ground
        self.ink = ink
    }

    var fields: [String: String] { ["ground": ground, "ink": ink] }
}

/// A diagram drawn in one look: its SVG, and the size it is drawn at, in points.
public struct Sketch: Decodable, Equatable, Sendable {
    public var svg: String
    public var width: Double
    public var height: Double

    public init(svg: String, width: Double, height: Double) {
        self.svg = svg
        self.width = width
        self.height = height
    }
}

/// A diagram drawn in both of this device's looks.
public struct Sketches: Equatable, Sendable {
    public var light: Sketch
    public var dark: Sketch

    public init(light: Sketch, dark: Sketch) {
        self.light = light
        self.dark = dark
    }

    public func sketch(dark isDark: Bool) -> Sketch { isDark ? dark : light }
}

/// A diagram the computer drew, or why it did not: a look names `light` and `dark` as a skin.
struct DiagramWire: Decodable {
    var token: String
    var light: Sketch?
    var dark: Sketch?
    var why: String?

    var tell: Tell {
        guard let light, let dark else { return .noDiagram(token: token, why: why ?? "") }
        return .diagram(token: token, Sketches(light: light, dark: dark))
    }
}
