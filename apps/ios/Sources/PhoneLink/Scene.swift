import Foundation

/// A 3D model made ready to draw here by the computer (docs/phone-link.md, Models): everything
/// its renderer puts on its GPU and the shader it draws with, translated for Metal, so this
/// device draws the model as the computer does and turns it at its own pace. Four bytes, the
/// length of a JSON head, little-endian; the head; then the data the head places by offset and
/// length from the head's end.
public struct ModelScene: Sendable {
    public struct Shader: Decodable, Sendable {
        public var source: String
        public var vertex: String
        public var fragment: String
    }

    /// A level of the studio's reflections, or the DFG table: half floats, four or two a pixel.
    public struct Level: Decodable, Sendable {
        public var data: [Int]
        public var width: Int
        public var height: Int
    }

    /// A texture: its picture as a PNG, whether it is read as sRGB, and how it is sampled.
    public struct Texture: Decodable, Sendable {
        public var png: [Int]
        public var srgb: Bool
        /// Along u, then v: `repeat`, `clamp` or `mirror`.
        public var wrap: [String]
        public var smoothUp: Bool
        public var smoothDown: Bool
        public var mipmaps: Bool
        public var smoothBetween: Bool

        enum CodingKeys: String, CodingKey {
            case png, srgb, wrap, mipmaps
            case smoothUp = "smooth_up"
            case smoothDown = "smooth_down"
            case smoothBetween = "smooth_between"
        }
    }

    /// One part: its corners (18 floats each) and triangles, its material's uniforms, the
    /// texture of each of its five maps (-1 for none), whether it is see-through, and the middle
    /// of its corners.
    public struct Part: Decodable, Sendable {
        public var corners: [Int]
        public var indices: [Int]
        public var count: Int
        public var material: [Float]
        public var maps: [Int]
        public var blended: Bool
        public var middle: [Float]
    }

    struct Head: Decodable {
        var shader: Shader
        var framing: [Float]
        var frame: [Float]
        var studio: [Level]
        var dfg: Level
        var textures: [Texture]
        var parts: [Part]
    }

    public let shader: Shader
    /// The framing as numbers: the centre of the model's bounds, its scale, the centre of the
    /// cut square and half its side.
    public let framing: [Float]
    /// The frame's uniforms at rest.
    public let frame: [Float]
    public let studio: [Level]
    public let dfg: Level
    public let textures: [Texture]
    public let parts: [Part]
    /// The data after the head.
    public let data: Data

    /// The scene `bytes` hold; `nil` when they are not one, or place data past their end.
    public init?(_ bytes: Data) {
        guard bytes.count >= 4 else { return nil }
        let length = bytes.prefix(4).enumerated().reduce(0) {
            $0 | Int($1.element) << ($1.offset * 8)
        }
        guard length > 0, 4 + length <= bytes.count,
            let head = try? JSONDecoder().decode(
                Head.self,
                from: bytes.subdata(in: bytes.startIndex + 4..<bytes.startIndex + 4 + length))
        else { return nil }
        let data = bytes.subdata(in: bytes.startIndex + 4 + length..<bytes.endIndex)
        let spans =
            head.studio.map(\.data) + [head.dfg.data] + head.textures.map(\.png)
            + head.parts.flatMap { [$0.corners, $0.indices] }
        guard head.frame.count == 84, head.framing.count == 7,
            spans.allSatisfy({
                $0.count == 2 && $0[0] >= 0 && $0[1] >= 0 && $0[0] + $0[1] <= data.count
            }),
            head.parts.allSatisfy({
                $0.material.count == 68 && $0.maps.count == 5 && $0.middle.count == 3
            })
        else { return nil }
        shader = head.shader
        framing = head.framing
        frame = head.frame
        studio = head.studio
        dfg = head.dfg
        textures = head.textures
        parts = head.parts
        self.data = data
    }

    /// The bytes a span of the head places.
    public func bytes(_ span: [Int]) -> Data {
        data.subdata(in: data.startIndex + span[0]..<data.startIndex + span[0] + span[1])
    }
}
