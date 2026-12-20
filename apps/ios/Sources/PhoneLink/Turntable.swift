import Foundation

/// An opened model's turn, zoom and move, as the computer turns one (`model::look::Look`, whose
/// numbers these are): a drag turns it on a turntable, across about its own up and down
/// tipping it towards or away from the camera, never past upright; let go during a drag it
/// spins on, slowing; a pinch zooms about the fingers and a drag with two fingers moves the
/// picture, both in the stage's own plane; a double tap brings it back to its still's view.
/// Time is passed in, in seconds.
public struct Turntable: Equatable, Sendable {
    /// The still's angle: turned about the model's up, then tipped so its top shows.
    static let turnDegrees: Float = -35
    static let tiltDegrees: Float = 22
    /// A drag across the whole stage turns the model this far, in radians.
    static let turnPerStage = Float.pi
    /// A spin let go of slows: its speed falls by e in this many seconds; below the least it
    /// has stopped. A drag held still this long before it is let go does not spin on.
    static let spinSlowsSeconds: Float = 0.25
    static let spinStops: Float = 0.05
    static let spinHeldSeconds = 0.08
    /// What is left of a way back falls by e in this time.
    static let returnSeconds: Float = 0.09
    static let zoomLeast: Float = 0.5
    static let zoomMost: Float = 12

    public var yaw: Float
    public var pitch: Float
    public var zoom: Float
    public var pan: (Float, Float)
    var motion: Motion

    enum Motion: Equatable {
        case still
        case dragged(at: Double, speed: (Float, Float))
        case spinning(speed: (Float, Float))
        case returning

        static func == (one: Motion, other: Motion) -> Bool {
            switch (one, other) {
            case (.still, .still), (.returning, .returning): true
            case (.dragged(let at, let speed), .dragged(let otherAt, let otherSpeed)):
                at == otherAt && speed == otherSpeed
            case (.spinning(let speed), .spinning(let otherSpeed)): speed == otherSpeed
            default: false
            }
        }
    }

    public static func == (one: Turntable, other: Turntable) -> Bool {
        one.yaw == other.yaw && one.pitch == other.pitch && one.zoom == other.zoom
            && one.pan == other.pan && one.motion == other.motion
    }

    /// The still's view.
    public static let rest = Turntable(
        yaw: turnDegrees * .pi / 180, pitch: tiltDegrees * .pi / 180, zoom: 1, pan: (0, 0),
        motion: .still)

    /// Whether it moves on its own and wants another frame.
    public var moving: Bool {
        switch motion {
        case .spinning, .returning: true
        case .still, .dragged: false
        }
    }

    /// Whether it shows the still's view, so the still can stand in for it.
    public var atRest: Bool { self == Turntable.rest }

    /// Turns by a drag of `across` and `down` points over a stage `side` points wide, at `now`.
    public mutating func dragTurn(across: Float, down: Float, side: Float, now: Double) {
        let perPoint = Turntable.turnPerStage / max(side, 1)
        let turned = (across * perPoint, down * perPoint)
        turn(by: turned)
        let speed: (Float, Float)
        switch motion {
        case .dragged(let at, let before) where now > at:
            let seconds = Float(now - at)
            // Smoothed, so one uneven event doesn't throw the spin.
            speed = (
                before.0 * 0.3 + turned.0 / seconds * 0.7, before.1 * 0.3 + turned.1 / seconds * 0.7
            )
        case .dragged(_, let before): speed = before
        case .still, .spinning, .returning: speed = (0, 0)
        }
        motion = .dragged(at: now, speed: speed)
    }

    private mutating func turn(by turned: (Float, Float)) {
        yaw = fmodf(yaw + turned.0, 2 * .pi)
        pitch = min(max(pitch + turned.1, -.pi / 2), .pi / 2)
    }

    /// The drag ends at `now`: a turn still moving spins on.
    public mutating func letGo(now: Double) {
        switch motion {
        case .dragged(let at, let speed)
        where now - at < Turntable.spinHeldSeconds
            && hypotf(speed.0, speed.1) > Turntable.spinStops:
            motion = .spinning(speed: speed)
        case .returning: break
        default: motion = .still
        }
    }

    /// Moves the picture by a drag of `across` and `down` points over a stage `side` points wide.
    public mutating func dragMove(across: Float, down: Float, side: Float) {
        let perPoint = 2 / max(side, 1)
        pan = (pan.0 + across * perPoint, pan.1 - down * perPoint)
        motion = .still
    }

    /// Zooms by `factor` about `at`, a point of the normalized picture (-1 to 1, up positive),
    /// which stays where it is.
    public mutating func zoom(by factor: Float, at: (Float, Float)) {
        let zoomed = min(max(zoom * factor, Turntable.zoomLeast), Turntable.zoomMost)
        let applied = zoomed / zoom
        pan = (at.0 + (pan.0 - at.0) * applied, at.1 + (pan.1 - at.1) * applied)
        zoom = zoomed
        if case .dragged = motion {} else { motion = .still }
    }

    /// Starts back to the still's view.
    public mutating func goBack() {
        motion = .returning
    }

    /// Moves on by `seconds` on its own: a spin slows, a way back closes in.
    public mutating func step(_ seconds: Float) {
        switch motion {
        case .spinning(let speed):
            turn(by: (speed.0 * seconds, speed.1 * seconds))
            let kept = expf(-seconds / Turntable.spinSlowsSeconds)
            let slowed = (speed.0 * kept, speed.1 * kept)
            motion =
                hypotf(slowed.0, slowed.1) < Turntable.spinStops ? .still : .spinning(speed: slowed)
        case .returning: closeIn(seconds)
        case .still, .dragged: break
        }
    }

    private mutating func closeIn(_ seconds: Float) {
        let rest = Turntable.rest
        let kept = expf(-seconds / Turntable.returnSeconds)
        // The yaw goes the short way round.
        let tau = 2 * Float.pi
        let around = yaw - rest.yaw + .pi
        let yawLeft = around - tau * (around / tau).rounded(.down) - .pi
        let towards = { (now: Float, goal: Float) in goal + (now - goal) * kept }
        yaw = rest.yaw + yawLeft * kept
        pitch = towards(pitch, rest.pitch)
        zoom = towards(zoom, rest.zoom)
        pan = (towards(pan.0, 0), towards(pan.1, 0))
        let near =
            abs(yaw - rest.yaw) < 1e-3 && abs(pitch - rest.pitch) < 1e-3 && abs(zoom - 1) < 1e-3
            && hypotf(pan.0, pan.1) < 1e-3
        if near { self = rest }
    }

    /// The turn as a matrix, column by column: about x by the pitch, after about y by the yaw.
    public var turn: [Float] {
        let (sx, cx) = (sinf(pitch), cosf(pitch))
        let (sy, cy) = (sinf(yaw), cosf(yaw))
        let aboutX: [Float] = [1, 0, 0, 0, 0, cx, sx, 0, 0, -sx, cx, 0, 0, 0, 0, 1]
        let aboutY: [Float] = [cy, 0, -sy, 0, 0, 1, 0, 0, sy, 0, cy, 0, 0, 0, 0, 1]
        return Turntable.multiply(aboutX, aboutY)
    }

    /// The model's matrix for this look under `framing` (centre, scale, cut centre, cut half):
    /// centred, scaled, then turned.
    public func model(framing: [Float]) -> [Float] {
        let scale = framing[3]
        var placed: [Float] = [scale, 0, 0, 0, 0, scale, 0, 0, 0, 0, scale, 0, 0, 0, 0, 1]
        for axis in 0..<3 { placed[12 + axis] = -framing[axis] * scale }
        return Turntable.multiply(turn, placed)
    }

    /// What the picture is scaled and moved by after projection under `framing`: x and y scale,
    /// then x and y move.
    public func cut(framing: [Float]) -> [Float] {
        let scale = zoom / framing[6]
        return [scale, scale, pan.0 - framing[4] * scale, pan.1 - framing[5] * scale]
    }

    /// The frame's uniforms for this look, from those at rest.
    public func frame(_ rest: [Float], framing: [Float]) -> [Float] {
        var frame = rest
        frame.replaceSubrange(0..<16, with: model(framing: framing))
        frame.replaceSubrange(16..<32, with: turn)
        frame.replaceSubrange(48..<52, with: cut(framing: framing))
        return frame
    }

    static func multiply(_ a: [Float], _ b: [Float]) -> [Float] {
        (0..<16).map { at in
            let (column, row) = (at / 4, at % 4)
            return (0..<4).reduce(Float(0)) { $0 + a[$1 * 4 + row] * b[column * 4 + $1] }
        }
    }
}
