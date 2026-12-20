import PhoneLink
import SwiftUI

/// A 3D model turned here, drawn by this device's GPU from what the computer's renderer draws
/// with (ADR-0015, ADR-0016): the computer sends the model ready to draw and the same shader,
/// translated for Metal, so each frame is the computer's drawing at the phone's own pace, under
/// the finger, wherever the phone is.
extension Phone {
    /// The bytes one `scene` asks for.
    static let scenePiece = 1024 * 1024

    /// Brings the model `file` here ready to draw, a piece at a time.
    public func askScene(of file: String) {
        guard drawsModels, scenes[file] == nil else { return }
        scenes[file] = .coming(received: 0, size: 0)
        sceneBytes[file] = Data()
        send(.scene(file: file, from: 0, length: Phone.scenePiece))
    }

    func tookScene(_ file: String, from: Int, size: Int, _ piece: Data) {
        guard case .coming(let received, _) = scenes[file], from == received else { return }
        sceneBytes[file, default: Data()].append(piece)
        let now = received + piece.count
        if piece.isEmpty || now >= size {
            let bytes = sceneBytes.removeValue(forKey: file) ?? Data()
            scenes[file] = ModelScene(bytes).map(SceneLoad.ready) ?? .failed
        } else {
            scenes[file] = .coming(received: now, size: size)
            send(.scene(file: file, from: now, length: Phone.scenePiece))
        }
    }

    func noScene(_ file: String) {
        sceneBytes[file] = nil
        scenes[file] = .failed
    }

    /// Lets go of the model `file` made ready to draw.
    public func discardScene(of file: String) {
        scenes[file] = nil
        sceneBytes[file] = nil
    }
}

/// How far a model made ready to draw has come.
public enum SceneLoad {
    case coming(received: Int, size: Int)
    case ready(ModelScene)
    case failed

    var isComing: Bool {
        if case .coming = self { return true }
        return false
    }
}

#if canImport(UIKit)
    import MetalKit
    import UIKit
    import os

    /// Why a model was not drawn here, for the system's log.
    private let modelLog = Logger(subsystem: "com.northroom.phone", category: "model")

    /// The model drawn in its studio square, turned by touch: one finger turns it, a pinch zooms
    /// about the fingers, two fingers move it, a double tap brings it back. `drawn` is set once
    /// the first frame is up, so the still stands in until then.
    struct TurningView: UIViewRepresentable {
        let scene: ModelScene
        @Binding var drawn: Bool

        func makeCoordinator() -> ModelRenderer { ModelRenderer(scene: scene) }

        func makeUIView(context: Context) -> MTKView {
            let renderer = context.coordinator
            let view = MTKView(frame: .zero, device: renderer.device)
            view.colorPixelFormat = .bgra8Unorm
            view.depthStencilPixelFormat = .depth32Float
            view.sampleCount = ModelRenderer.samples
            view.clearColor = MTLClearColor(
                red: ModelRenderer.studio, green: ModelRenderer.studio, blue: ModelRenderer.studio,
                alpha: 1)
            view.isPaused = true
            view.enableSetNeedsDisplay = true
            view.preferredFramesPerSecond = 120
            view.isOpaque = true
            view.delegate = renderer
            renderer.view = view
            renderer.onFirstFrame = { DispatchQueue.main.async { drawn = true } }
            let turn = UIPanGestureRecognizer(
                target: renderer, action: #selector(ModelRenderer.turned))
            turn.maximumNumberOfTouches = 1
            let move = UIPanGestureRecognizer(
                target: renderer, action: #selector(ModelRenderer.moved))
            move.minimumNumberOfTouches = 2
            let pinch = UIPinchGestureRecognizer(
                target: renderer, action: #selector(ModelRenderer.pinched))
            let back = UITapGestureRecognizer(
                target: renderer, action: #selector(ModelRenderer.back))
            back.numberOfTapsRequired = 2
            for gesture in [turn, move, pinch, back] as [UIGestureRecognizer] {
                gesture.delegate = renderer
                view.addGestureRecognizer(gesture)
            }
            view.accessibilityIdentifier = "turning"
            view.isAccessibilityElement = true
            view.accessibilityLabel = "Model"
            view.accessibilityHint = "Drag to turn it, pinch to zoom, double-tap to bring it back."
            return view
        }

        func updateUIView(_ view: MTKView, context: Context) {}
    }

    /// Draws a model as the computer's renderer does (`model::draw`): one pass, four samples a
    /// pixel, the solid parts first, then the see-through ones farthest first, each its back
    /// faces before its front, on the studio's grey.
    final class ModelRenderer: NSObject, MTKViewDelegate, UIGestureRecognizerDelegate {
        static let samples = 4
        /// The studio's grey, sRGB-encoded as the shader writes its colours (`board::face`).
        static let studio = 0xd4 / 255.0
        /// The buffers the shader reads the frame's and a material's uniforms from, and the one
        /// the corners come in, as the computer translated it.
        private static let frameSlot = 0
        private static let materialSlot = 1
        private static let cornerSlot = 2
        private static let cornerStride = 18 * 4

        let device: MTLDevice?
        weak var view: MTKView?
        var onFirstFrame: (() -> Void)?

        private let scene: ModelScene
        private var turntable = Turntable.rest
        private var lastFrame: CFTimeInterval?
        private var queue: MTLCommandQueue?
        private var solid: MTLRenderPipelineState?
        private var blended: MTLRenderPipelineState?
        private var writesDepth: MTLDepthStencilState?
        private var keepsDepth: MTLDepthStencilState?
        private var studio: (MTLTexture, MTLSamplerState)?
        private var dfg: (MTLTexture, MTLSamplerState)?
        private var textures: [(MTLTexture, MTLSamplerState)?] = []
        private var blank: (srgb: MTLTexture, linear: MTLTexture, sampler: MTLSamplerState)?
        private var parts: [Drawn] = []
        private var firstDrawn = false

        /// A part on the GPU.
        private struct Drawn {
            let corners: MTLBuffer
            let indices: MTLBuffer
            let count: Int
            let material: MTLBuffer
            let maps: [Int]
            let blended: Bool
            let middle: [Float]
        }

        init(scene: ModelScene) {
            self.scene = scene
            device = MTLCreateSystemDefaultDevice()
            super.init()
            guard let device else { return }
            queue = device.makeCommandQueue()
            makePipelines(device)
            upload(device)
        }

        // MARK: Made once

        private func makePipelines(_ device: MTLDevice) {
            let library: MTLLibrary
            do {
                library = try device.makeLibrary(source: scene.shader.source, options: nil)
            } catch {
                modelLog.error("the model's shader did not compile: \(error, privacy: .public)")
                return
            }
            guard let vertex = library.makeFunction(name: scene.shader.vertex),
                let fragment = library.makeFunction(name: scene.shader.fragment)
            else {
                modelLog.error("the model's shader has no functions of its names")
                return
            }
            let corners = MTLVertexDescriptor()
            let attributes: [(MTLVertexFormat, Int)] = [
                (.float3, 0), (.float3, 12), (.float4, 24), (.float2, 40), (.float2, 48),
                (.float4, 56),
            ]
            for (location, (format, offset)) in attributes.enumerated() {
                corners.attributes[location].format = format
                corners.attributes[location].offset = offset
                corners.attributes[location].bufferIndex = ModelRenderer.cornerSlot
            }
            corners.layouts[ModelRenderer.cornerSlot].stride = ModelRenderer.cornerStride
            let made = { (blend: Bool) -> MTLRenderPipelineState? in
                let described = MTLRenderPipelineDescriptor()
                described.vertexFunction = vertex
                described.fragmentFunction = fragment
                described.vertexDescriptor = corners
                described.rasterSampleCount = ModelRenderer.samples
                described.depthAttachmentPixelFormat = .depth32Float
                let colour = described.colorAttachments[0]
                colour?.pixelFormat = .bgra8Unorm
                if blend {
                    colour?.isBlendingEnabled = true
                    colour?.sourceRGBBlendFactor = .sourceAlpha
                    colour?.destinationRGBBlendFactor = .oneMinusSourceAlpha
                    colour?.sourceAlphaBlendFactor = .one
                    colour?.destinationAlphaBlendFactor = .oneMinusSourceAlpha
                }
                do {
                    return try device.makeRenderPipelineState(descriptor: described)
                } catch {
                    modelLog.error("the model's pipeline was not made: \(error, privacy: .public)")
                    return nil
                }
            }
            solid = made(false)
            blended = made(true)
            let depth = { (writes: Bool) -> MTLDepthStencilState? in
                let described = MTLDepthStencilDescriptor()
                described.depthCompareFunction = .lessEqual
                described.isDepthWriteEnabled = writes
                return device.makeDepthStencilState(descriptor: described)
            }
            writesDepth = depth(true)
            keepsDepth = depth(false)
        }

        private func upload(_ device: MTLDevice) {
            studio = halfTexture(device, levels: scene.studio, format: .rgba16Float, pixel: 8).map {
                ($0, sampler(device, u: .repeat, v: .clampToEdge, mip: .linear))
            }
            dfg = halfTexture(device, levels: [scene.dfg], format: .rg16Float, pixel: 4).map {
                ($0, sampler(device, u: .clampToEdge, v: .clampToEdge, mip: .notMipmapped))
            }
            let loader = MTKTextureLoader(device: device)
            textures = scene.textures.map { texture in
                let options: [MTKTextureLoader.Option: Any] = [
                    .SRGB: texture.srgb, .generateMipmaps: texture.mipmaps,
                    .origin: MTKTextureLoader.Origin.topLeft,
                ]
                guard
                    let made = try? loader.newTexture(
                        data: scene.bytes(texture.png), options: options)
                else { return nil }
                return (made, sampler(device, texture))
            }
            if let srgb = white(device, srgb: true), let linear = white(device, srgb: false) {
                blank = (srgb, linear, sampler(device, u: .repeat, v: .repeat, mip: .notMipmapped))
            }
            parts = scene.parts.compactMap { part in
                let corners = scene.bytes(part.corners)
                let indices = scene.bytes(part.indices)
                guard !corners.isEmpty, !indices.isEmpty,
                    let cornerBuffer = corners.withUnsafeBytes({
                        device.makeBuffer(bytes: $0.baseAddress!, length: $0.count)
                    }),
                    let indexBuffer = indices.withUnsafeBytes({
                        device.makeBuffer(bytes: $0.baseAddress!, length: $0.count)
                    }),
                    let material = device.makeBuffer(
                        bytes: part.material, length: part.material.count * 4)
                else { return nil }
                return Drawn(
                    corners: cornerBuffer, indices: indexBuffer, count: part.count,
                    material: material, maps: part.maps, blended: part.blended,
                    middle: part.middle)
            }
        }

        /// A texture of half floats, its levels one after another.
        private func halfTexture(
            _ device: MTLDevice, levels: [ModelScene.Level], format: MTLPixelFormat, pixel: Int
        ) -> MTLTexture? {
            guard let first = levels.first else { return nil }
            let described = MTLTextureDescriptor.texture2DDescriptor(
                pixelFormat: format, width: first.width, height: first.height,
                mipmapped: levels.count > 1)
            described.mipmapLevelCount = levels.count
            described.usage = .shaderRead
            guard let texture = device.makeTexture(descriptor: described) else { return nil }
            for (level, round) in levels.enumerated() {
                let bytes = scene.bytes(round.data)
                guard bytes.count >= round.width * round.height * pixel else { return nil }
                bytes.withUnsafeBytes { raw in
                    texture.replace(
                        region: MTLRegionMake2D(0, 0, round.width, round.height),
                        mipmapLevel: level, withBytes: raw.baseAddress!,
                        bytesPerRow: round.width * pixel)
                }
            }
            return texture
        }

        private func white(_ device: MTLDevice, srgb: Bool) -> MTLTexture? {
            let described = MTLTextureDescriptor.texture2DDescriptor(
                pixelFormat: srgb ? .rgba8Unorm_srgb : .rgba8Unorm, width: 1, height: 1,
                mipmapped: false)
            let texture = device.makeTexture(descriptor: described)
            let pixel: [UInt8] = [255, 255, 255, 255]
            texture?.replace(
                region: MTLRegionMake2D(0, 0, 1, 1), mipmapLevel: 0, withBytes: pixel,
                bytesPerRow: 4)
            return texture
        }

        private func sampler(
            _ device: MTLDevice, u: MTLSamplerAddressMode, v: MTLSamplerAddressMode,
            mip: MTLSamplerMipFilter
        ) -> MTLSamplerState {
            let described = MTLSamplerDescriptor()
            described.sAddressMode = u
            described.tAddressMode = v
            described.minFilter = .linear
            described.magFilter = .linear
            described.mipFilter = mip
            return device.makeSamplerState(descriptor: described)!
        }

        /// A texture's sampler, as the computer's renderer makes it from the file's.
        private func sampler(_ device: MTLDevice, _ texture: ModelScene.Texture) -> MTLSamplerState
        {
            let address = { (wrap: String) -> MTLSamplerAddressMode in
                switch wrap {
                case "clamp": .clampToEdge
                case "mirror": .mirrorRepeat
                default: .repeat
                }
            }
            let described = MTLSamplerDescriptor()
            described.sAddressMode = address(texture.wrap.first ?? "repeat")
            described.tAddressMode = address(texture.wrap.last ?? "repeat")
            described.magFilter = texture.smoothUp ? .linear : .nearest
            described.minFilter = texture.smoothDown ? .linear : .nearest
            described.mipFilter = texture.smoothBetween ? .linear : .nearest
            if !texture.mipmaps { described.lodMaxClamp = 0 }
            return device.makeSamplerState(descriptor: described)!
        }

        // MARK: Each frame

        func mtkView(_ view: MTKView, drawableSizeWillChange size: CGSize) {
            view.setNeedsDisplay()
        }

        func draw(in view: MTKView) {
            let now = CACurrentMediaTime()
            if let last = lastFrame, turntable.moving {
                turntable.step(Float(min(now - last, 0.1)))
            }
            lastFrame = now
            guard let queue, let solid, let blended, let writesDepth, let keepsDepth,
                let pass = view.currentRenderPassDescriptor, let drawable = view.currentDrawable,
                let commands = queue.makeCommandBuffer(),
                let encoder = commands.makeRenderCommandEncoder(descriptor: pass)
            else {
                modelLog.error(
                    "a frame of the model was not drawn: \(view.drawableSize.debugDescription, privacy: .public)"
                )
                return
            }
            let frame = turntable.frame(scene.frame, framing: scene.framing)
            encoder.setFrontFacing(.counterClockwise)
            encoder.setVertexBytes(frame, length: frame.count * 4, index: ModelRenderer.frameSlot)
            encoder.setFragmentBytes(frame, length: frame.count * 4, index: ModelRenderer.frameSlot)
            bindStudio(encoder)
            encoder.setRenderPipelineState(solid)
            encoder.setDepthStencilState(writesDepth)
            encoder.setCullMode(.none)
            for part in parts where !part.blended { draw(part, with: encoder) }
            let model = turntable.model(framing: scene.framing)
            let depth = { (part: Drawn) -> Float in
                model[2] * part.middle[0] + model[6] * part.middle[1] + model[10] * part.middle[2]
                    + model[14]
            }
            encoder.setRenderPipelineState(blended)
            encoder.setDepthStencilState(keepsDepth)
            for part in parts.filter(\.blended).sorted(by: { depth($0) < depth($1) }) {
                encoder.setCullMode(.front)
                draw(part, with: encoder)
                encoder.setCullMode(.back)
                draw(part, with: encoder)
            }
            encoder.endEncoding()
            commands.present(drawable)
            if !firstDrawn {
                firstDrawn = true
                commands.addCompletedHandler { [weak self] _ in self?.onFirstFrame?() }
            }
            commands.commit()
            view.isPaused = !turntable.moving
        }

        private func bindStudio(_ encoder: MTLRenderCommandEncoder) {
            for (slot, bound) in [studio, dfg].enumerated() {
                guard let (texture, sampler) = bound else { continue }
                encoder.setFragmentTexture(texture, index: slot)
                encoder.setFragmentSamplerState(sampler, index: slot)
            }
        }

        private func draw(_ part: Drawn, with encoder: MTLRenderCommandEncoder) {
            encoder.setVertexBuffer(part.corners, offset: 0, index: ModelRenderer.cornerSlot)
            encoder.setVertexBuffer(part.material, offset: 0, index: ModelRenderer.materialSlot)
            encoder.setFragmentBuffer(part.material, offset: 0, index: ModelRenderer.materialSlot)
            // The base and emissive maps are read as sRGB, the rest as they are.
            for (slot, map) in part.maps.enumerated() {
                let found = textures.indices.contains(map) ? textures[map] : nil
                let srgb = slot == 0 || slot == 4
                guard
                    let (texture, sampler) = found
                        ?? blank.map({ (srgb ? $0.srgb : $0.linear, $0.sampler) })
                else { continue }
                encoder.setFragmentTexture(texture, index: 2 + slot)
                encoder.setFragmentSamplerState(sampler, index: 2 + slot)
            }
            encoder.drawIndexedPrimitives(
                type: .triangle, indexCount: part.count, indexType: .uint32,
                indexBuffer: part.indices, indexBufferOffset: 0)
        }

        // MARK: Touch

        private var side: Float {
            Float(max(view?.bounds.width ?? 1, view?.bounds.height ?? 1))
        }

        private func redraw() {
            view?.isPaused = !turntable.moving
            view?.setNeedsDisplay()
        }

        @objc func turned(_ gesture: UIPanGestureRecognizer) {
            let moved = gesture.translation(in: gesture.view)
            gesture.setTranslation(.zero, in: gesture.view)
            let now = CACurrentMediaTime()
            switch gesture.state {
            case .changed:
                turntable.dragTurn(
                    across: Float(moved.x), down: Float(moved.y), side: side, now: now)
            case .ended, .cancelled: turntable.letGo(now: now)
            default: break
            }
            redraw()
        }

        @objc func moved(_ gesture: UIPanGestureRecognizer) {
            let moved = gesture.translation(in: gesture.view)
            gesture.setTranslation(.zero, in: gesture.view)
            turntable.dragMove(across: Float(moved.x), down: Float(moved.y), side: side)
            redraw()
        }

        @objc func pinched(_ gesture: UIPinchGestureRecognizer) {
            guard let view = gesture.view, view.bounds.width > 0, view.bounds.height > 0 else {
                return
            }
            let at = gesture.location(in: view)
            let point = (
                Float(at.x / view.bounds.width * 2 - 1), Float(1 - at.y / view.bounds.height * 2)
            )
            turntable.zoom(by: Float(gesture.scale), at: point)
            gesture.scale = 1
            redraw()
        }

        @objc func back(_ gesture: UITapGestureRecognizer) {
            turntable.goBack()
            lastFrame = CACurrentMediaTime()
            redraw()
        }

        func gestureRecognizer(
            _ gesture: UIGestureRecognizer,
            shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool {
            // A pinch and a two-finger move go together.
            !(gesture is UITapGestureRecognizer) && !(other is UITapGestureRecognizer)
        }
    }
#endif
