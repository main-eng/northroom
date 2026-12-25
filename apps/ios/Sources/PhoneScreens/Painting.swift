import PhoneLink
import SwiftUI

#if canImport(UIKit)
    import ImageIO
    import MetalKit
    import UIKit
    import os

    /// Why a painting was not drawn here, for the system's log.
    private let paintingLog = Logger(subsystem: "com.northroom.phone", category: "theme")
#endif

/// A theme's painting ready to draw. This device's GPU draws it with the computer's own shader,
/// translated for Metal, from the computer's own numbers (`scene::sent`): the painting moved by its
/// depth, with the weather and the light its theme names. Of it all but Home shows only the frosted
/// copy, which is drawn once and stands still.
final class Painting: Sendable {
    let pictured: Pictured
    let shader: String
    /// The painting behind glass, for the whole window.
    let frosted: Image
    #if canImport(UIKit)
        let scene: PaintedScene

        /// Made anew from the files here for a `window` so many points large, or from what `before`
        /// holds of the same files, as the light of a day changes over one picture.
        init?(_ pictured: Pictured, shader: String, window: CGSize, after before: Painting?) {
            let same = before.flatMap { before in
                before.shader == shader && before.pictured.files == pictured.files ? before.scene : nil
            }
            guard let scene = same ?? PaintedScene(pictured, shader: shader, window: window),
                let frosted = scene.frosted(pictured.scene, window: window)
            else { return nil }
            self.pictured = pictured
            self.shader = shader
            self.scene = scene
            self.frosted = Image(decorative: frosted, scale: 1)
        }
    #else
        init?(_ pictured: Pictured, shader: String, window: CGSize, after before: Painting?) { return nil }
    #endif
}

extension Pictured {
    /// The files it is drawn from.
    var files: [String?] { [picture, depth, night] }

    /// Whether anything of it moves: by its depth, or rain, mist, what drifts, or a lamp.
    var lives: Bool {
        guard scene.count > Numbers.lights else { return false }
        return depth != nil
            || [Numbers.rain, Numbers.mist, Numbers.drift, Numbers.lights].contains { scene[$0] > 0 }
    }
}

/// Where the shader's numbers stand (`scene::numbered`).
private enum Numbers {
    static let size = 0
    static let art = 2
    static let pointer = 4
    static let time = 6
    static let scale = 7
    static let rain = 8
    static let mist = 12
    static let drift = 20
    /// How many lamps there are.
    static let lights = 73
}

#if canImport(UIKit)
    /// A painting on the GPU, and what draws it. Nothing of it changes once it is made.
    final class PaintedScene: @unchecked Sendable {
        /// The shader as the computer sends it, and what its functions are called.
        private struct Shader: Decodable {
            var source: String
            var cover: String
            var frost: String
            var shade: String
        }

        let device: MTLDevice
        private let queue: MTLCommandQueue
        private let frost: MTLRenderPipelineState
        private let shade: MTLRenderPipelineState
        private let sampler: MTLSamplerState
        private let picture: MTLTexture
        private let depth: MTLTexture
        private let night: MTLTexture?
        /// Stands for the frosted copy, which only glass drawn by the shader itself is read from.
        private let blank: MTLTexture

        /// The frosted copy is this many times smaller than the window (`FROST_SHRINKS`).
        private static let shrinks = 8

        /// The pixels a point the moving scene is drawn at: enough for a painting, and less than
        /// half the work of the screen's three.
        static let scale: CGFloat = 2

        init?(_ pictured: Pictured, shader: String, window: CGSize) {
            guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue(),
                let file = Gallery.file(shader), let sent = try? Data(contentsOf: file),
                let shader = try? JSONDecoder().decode(Shader.self, from: sent)
            else { return nil }
            func pipeline(_ library: MTLLibrary, _ function: String) throws -> MTLRenderPipelineState {
                let described = MTLRenderPipelineDescriptor()
                described.vertexFunction = library.makeFunction(name: shader.cover)
                described.fragmentFunction = library.makeFunction(name: function)
                described.colorAttachments[0].pixelFormat = .bgra8Unorm
                return try device.makeRenderPipelineState(descriptor: described)
            }
            do {
                let library = try device.makeLibrary(source: shader.source, options: nil)
                frost = try pipeline(library, shader.frost)
                shade = try pipeline(library, shader.shade)
            } catch {
                paintingLog.error("the scene's shader was not taken: \(error)")
                return nil
            }
            let sampling = MTLSamplerDescriptor()
            sampling.minFilter = .linear
            sampling.magFilter = .linear
            sampling.mipFilter = .linear
            // It covers the window by its height, so more of it than that is never seen.
            let tall = window.height * PaintedScene.scale
            guard let sampler = device.makeSamplerState(descriptor: sampling),
                let picture = PaintedScene.read(pictured.picture, tall: tall, on: device, by: queue),
                let blank = PaintedScene.texture(width: 1, height: 1, on: device)
            else { return nil }
            blank.replace(
                region: MTLRegionMake2D(0, 0, 1, 1), mipmapLevel: 0, withBytes: [0, 0, 0, 255] as [UInt8],
                bytesPerRow: 4)
            self.device = device
            self.queue = queue
            self.sampler = sampler
            self.picture = picture
            self.blank = blank
            // Without a depth all of it is far: rain falls before it and nothing sways.
            depth = pictured.depth.flatMap { PaintedScene.read($0, tall: tall, on: device, by: queue) } ?? blank
            night = pictured.night.flatMap {
                PaintedScene.read($0, tall: tall, as: picture, on: device, by: queue)
            }
        }

        private static func texture(
            width: Int, height: Int, copies: Bool = false, usage: MTLTextureUsage = .shaderRead,
            on device: MTLDevice
        ) -> MTLTexture? {
            let described = MTLTextureDescriptor.texture2DDescriptor(
                pixelFormat: .bgra8Unorm, width: width, height: height, mipmapped: copies)
            described.usage = usage
            return device.makeTexture(descriptor: described)
        }

        /// The file `name` as a texture with its smaller copies, about `tall` pixels high; the
        /// middle of it in the shape `of` another, so the two stand on each other unstretched.
        private static func read(
            _ name: String, tall: CGFloat, as other: MTLTexture? = nil, on device: MTLDevice,
            by queue: MTLCommandQueue
        ) -> MTLTexture? {
            guard let file = Gallery.file(name),
                let source = CGImageSourceCreateWithURL(file as CFURL, nil),
                let about = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
                let width = about[kCGImagePropertyPixelWidth] as? Double,
                let height = about[kCGImagePropertyPixelHeight] as? Double, width > 0, height > 0
            else { return nil }
            let long = max(width, height) * min(1, tall / min(width, height))
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: Int(long.rounded()),
            ]
            guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
            else { return nil }
            let (wide, high) = (other?.width ?? image.width, other?.height ?? image.height)
            var bytes = [UInt8](repeating: 0, count: wide * high * 4)
            let drawn = bytes.withUnsafeMutableBytes { bytes in
                guard
                    let context = CGContext(
                        data: bytes.baseAddress, width: wide, height: high, bitsPerComponent: 8,
                        bytesPerRow: wide * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                        bitmapInfo: CGImageAlphaInfo.noneSkipFirst.rawValue
                            | CGBitmapInfo.byteOrder32Little.rawValue)
                else { return false }
                let fill = max(Double(wide) / Double(image.width), Double(high) / Double(image.height))
                let size = CGSize(width: Double(image.width) * fill, height: Double(image.height) * fill)
                context.draw(
                    image,
                    in: CGRect(
                        origin: CGPoint(x: (Double(wide) - size.width) / 2, y: (Double(high) - size.height) / 2),
                        size: size))
                return true
            }
            guard drawn, let texture = texture(width: wide, height: high, copies: true, on: device),
                let commands = queue.makeCommandBuffer(), let copying = commands.makeBlitCommandEncoder()
            else { return nil }
            texture.replace(
                region: MTLRegionMake2D(0, 0, wide, high), mipmapLevel: 0, withBytes: bytes,
                bytesPerRow: wide * 4)
            if texture.mipmapLevelCount > 1 { copying.generateMipmaps(for: texture) }
            copying.endEncoding()
            commands.commit()
            return texture
        }

        /// `numbers` for a window `size` pixels large, `scale` to a point.
        private func filled(
            _ numbers: [Float], size: CGSize, scale: CGFloat, time: Float = 0, pointer: SIMD2<Float> = .zero
        ) -> [Float] {
            var numbers = numbers
            numbers[Numbers.size] = Float(size.width)
            numbers[Numbers.size + 1] = Float(size.height)
            numbers[Numbers.art] = Float(picture.width)
            numbers[Numbers.art + 1] = Float(picture.height)
            numbers[Numbers.pointer] = pointer.x
            numbers[Numbers.pointer + 1] = pointer.y
            numbers[Numbers.time] = time
            numbers[Numbers.scale] = Float(scale)
            return numbers
        }

        private func encode(
            _ pipeline: MTLRenderPipelineState, _ numbers: [Float], into pass: MTLRenderPassDescriptor,
            _ commands: MTLCommandBuffer
        ) {
            guard let encoder = commands.makeRenderCommandEncoder(descriptor: pass) else { return }
            encoder.setRenderPipelineState(pipeline)
            encoder.setFragmentBytes(numbers, length: numbers.count * 4, index: 0)
            for (at, texture) in [picture, depth, blank, night ?? picture].enumerated() {
                encoder.setFragmentTexture(texture, index: at)
            }
            encoder.setFragmentSamplerState(sampler, index: 0)
            encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
            encoder.endEncoding()
        }

        /// The scene as it is behind glass in a `window` so many points large, drawn small.
        func frosted(_ numbers: [Float], window: CGSize) -> CGImage? {
            guard numbers.count > Numbers.lights else { return nil }
            let scale = PaintedScene.scale
            let size = CGSize(width: window.width * scale, height: window.height * scale)
            let width = Int((size.width / CGFloat(PaintedScene.shrinks)).rounded(.up))
            let height = Int((size.height / CGFloat(PaintedScene.shrinks)).rounded(.up))
            guard
                let target = PaintedScene.texture(
                    width: width, height: height, usage: .renderTarget, on: device),
                let commands = queue.makeCommandBuffer()
            else { return nil }
            let pass = MTLRenderPassDescriptor()
            pass.colorAttachments[0].texture = target
            pass.colorAttachments[0].loadAction = .clear
            pass.colorAttachments[0].storeAction = .store
            encode(frost, filled(numbers, size: size, scale: scale), into: pass, commands)
            commands.commit()
            commands.waitUntilCompleted()
            guard commands.status == .completed else {
                paintingLog.error("the scene was not frosted: \(String(describing: commands.error))")
                return nil
            }
            var bytes = [UInt8](repeating: 0, count: width * height * 4)
            target.getBytes(
                &bytes, bytesPerRow: width * 4, from: MTLRegionMake2D(0, 0, width, height), mipmapLevel: 0)
            guard let provider = CGDataProvider(data: Data(bytes) as CFData) else { return nil }
            return CGImage(
                width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGBitmapInfo(
                    rawValue: CGImageAlphaInfo.noneSkipFirst.rawValue
                        | CGBitmapInfo.byteOrder32Little.rawValue),
                provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        }

        /// Draws the open scene as it is at `time` into `view`.
        @MainActor func draw(_ numbers: [Float], in view: MTKView, time: Float, pointer: SIMD2<Float>) {
            guard numbers.count > Numbers.lights, let pass = view.currentRenderPassDescriptor,
                let drawable = view.currentDrawable, let commands = queue.makeCommandBuffer()
            else { return }
            let filled = filled(
                numbers, size: view.drawableSize, scale: view.contentScaleFactor, time: time,
                pointer: pointer)
            encode(shade, filled, into: pass, commands)
            commands.present(drawable)
            commands.commit()
        }
    }

    /// The painting itself, alive: what drifts in it drifts, and it turns by its depth as the phone
    /// is tilted, as it follows the pointer on the computer. It moves only while `moves`, and is
    /// drawn once otherwise.
    struct LivingScene: UIViewRepresentable {
        let painting: Painting
        let moves: Bool

        func makeCoordinator() -> Drawer { Drawer() }

        func makeUIView(context: Context) -> MTKView {
            let view = MTKView(frame: .zero, device: painting.scene.device)
            view.colorPixelFormat = .bgra8Unorm
            (view.layer as? CAMetalLayer)?.colorspace = CGColorSpace(name: CGColorSpace.sRGB)
            view.contentScaleFactor = PaintedScene.scale
            view.autoResizeDrawable = true
            view.preferredFramesPerSecond = 30
            view.isPaused = true
            view.enableSetNeedsDisplay = true
            view.isUserInteractionEnabled = false
            view.delegate = context.coordinator
            view.addMotionEffect(Tilt { [weak drawer = context.coordinator] in drawer?.tilted = $0 })
            return view
        }

        func updateUIView(_ view: MTKView, context: Context) {
            context.coordinator.painting = painting
            view.contentScaleFactor = PaintedScene.scale
            view.enableSetNeedsDisplay = !moves
            view.isPaused = !moves
            context.coordinator.last = nil
            if !moves { view.setNeedsDisplay() }
        }

        static func dismantleUIView(_ view: MTKView, coordinator: Drawer) { view.isPaused = true }

        @MainActor final class Drawer: NSObject, MTKViewDelegate {
            var painting: Painting?
            /// Where the phone is tilted to, -1 to 1 each way.
            var tilted = SIMD2<Float>.zero
            private var pointer = SIMD2<Float>.zero
            private var time: Float = 0
            /// When it last drew, while it moves: time stands still between.
            var last: CFTimeInterval?
            /// How fast it follows, a second (`FOLLOWS`).
            private static let follows: Float = 3.2

            func mtkView(_ view: MTKView, drawableSizeWillChange size: CGSize) {
                if view.isPaused { view.setNeedsDisplay() }
            }

            func draw(in view: MTKView) {
                if !view.isPaused {
                    let now = CACurrentMediaTime()
                    let passed = Float(min(now - (last ?? now), 0.1))
                    last = now
                    time += passed
                    pointer += (tilted - pointer) * (1 - exp(-passed * Drawer.follows))
                }
                painting?.scene.draw(painting?.pictured.scene ?? [], in: view, time: time, pointer: pointer)
            }
        }
    }

    /// Says how the phone is tilted, as the system's own icons over a wallpaper hear it: it settles
    /// wherever the phone is held, and says nothing under Reduce Motion.
    private final class Tilt: UIMotionEffect {
        private let told: (SIMD2<Float>) -> Void

        init(_ told: @escaping (SIMD2<Float>) -> Void) {
            self.told = told
            super.init()
        }

        required init?(coder: NSCoder) { nil }

        // It keeps nothing a copy would need its own of.
        override func copy(with zone: NSZone? = nil) -> Any { self }

        override func keyPathsAndRelativeValues(forViewerOffset offset: UIOffset) -> [String: Any]? {
            told(SIMD2(Float(offset.horizontal), Float(offset.vertical)))
            return nil
        }
    }
#endif
