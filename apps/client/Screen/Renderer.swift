import CueCore
import Metal
import QuartzCore
import os

private struct SourceUniforms {
    var origin: SIMD2<Float>
    var size: SIMD2<Float>
    var scale: Float
}

final class Renderer {
    let device: MTLDevice
    private let queue: MTLCommandQueue
    private let pipelines: PictureShaders.Pipelines
    private let sampler: MTLSamplerState

    // Compiling the shaders takes a moment, which Metal spends off the main thread.
    static func make() async throws(RendererError) -> Renderer {
        guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue()
        else { throw .noDevice }
        let samplerDescriptor = MTLSamplerDescriptor()
        samplerDescriptor.minFilter = .linear
        samplerDescriptor.magFilter = .linear
        samplerDescriptor.sAddressMode = .clampToEdge
        samplerDescriptor.tAddressMode = .clampToEdge
        guard let sampler = device.makeSamplerState(descriptor: samplerDescriptor) else {
            throw .noDevice
        }
        let pipelines: PictureShaders.Pipelines
        do {
            pipelines = try await PictureShaders.pipelines(device: device)
        } catch {
            Log.render.error("The shaders did not compile: \(error, privacy: .public)")
            throw .shaders
        }
        return Renderer(device: device, queue: queue, pipelines: pipelines, sampler: sampler)
    }

    private init(
        device: MTLDevice, queue: MTLCommandQueue, pipelines: PictureShaders.Pipelines,
        sampler: MTLSamplerState
    ) {
        self.device = device
        self.queue = queue
        self.pipelines = pipelines
        self.sampler = sampler
    }

    // Draws `source`, in framebuffer pixels, into the drawable: pixel for pixel when the
    // drawable has room for exactly that, scaled to fit otherwise, black around it and under
    // the insets.
    func draw(
        _ picture: FramePicture, source: CGRect, insets: PixelInsets,
        into drawable: CAMetalDrawable, reader: ObjectIdentifier,
        interval: OSSignpostIntervalState?
    ) {
        let target = drawable.texture
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 1)
        pass.colorAttachments[0].storeAction = .store
        guard let commands = queue.makeCommandBuffer(),
            let encoder = commands.makeRenderCommandEncoder(descriptor: pass)
        else {
            if let interval {
                Log.latency.endInterval("Frame", interval)
            }
            return
        }
        // A layout and the picture can disagree for a moment while the Mac changes its size.
        let source = source.intersection(CGRect(origin: .zero, size: picture.size))
        if let texture = picture.texture, !source.isEmpty {
            let drawableSize = CGSize(width: target.width, height: target.height)
            let viewport = WindowGeometry.viewport(
                source: source.size, drawable: drawableSize, insets: insets)
            encoder.setViewport(
                MTLViewport(
                    originX: viewport.minX, originY: viewport.minY, width: viewport.width,
                    height: viewport.height, znear: 0, zfar: 1))
            let oneToOne = viewport.size == source.size
            var uniforms = SourceUniforms(
                origin: SIMD2(Float(source.minX), Float(source.minY)),
                size: SIMD2(Float(source.width), Float(source.height)),
                scale: Float(source.width / max(viewport.width, 1)))
            encoder.setRenderPipelineState(oneToOne ? pipelines.exact : pipelines.scaled)
            encoder.setFragmentTexture(texture, index: 0)
            encoder.setFragmentSamplerState(sampler, index: 0)
            encoder.setFragmentBytes(
                &uniforms, length: MemoryLayout<SourceUniforms>.stride, index: 0)
            encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        }
        encoder.endEncoding()
        if let interval {
            drawable.addPresentedHandler { _ in Log.latency.endInterval("Frame", interval) }
        }
        commands.present(drawable)
        commands.commit()
        picture.read(by: reader, in: commands)
    }
}

enum RendererError: Error {
    case noDevice
    case shaders
}

// The remote framebuffer as a texture, shared by the windows of one session, each of which draws
// its own display out of it. Only what changed is copied, under the core's frame lock.
final class FramePicture {
    private(set) var texture: MTLTexture?
    private var generation: UInt64 = 0
    private var pending = true
    private var interval: OSSignpostIntervalState?
    private var readers: [ObjectIdentifier: MTLCommandBuffer] = [:]

    var size: CGSize {
        CGSize(width: texture?.width ?? 0, height: texture?.height ?? 0)
    }

    // The core has a new picture; the next draw takes it.
    func setPending(_ interval: OSSignpostIntervalState) {
        pending = true
        if let earlier = self.interval {
            Log.latency.endInterval("Frame", earlier)
        }
        self.interval = interval
    }

    // The interval of the picture it took, for the draw that first shows it.
    func update(from session: CoreSession, device: MTLDevice) -> OSSignpostIntervalState? {
        guard pending else { return nil }
        pending = false
        defer { interval = nil }
        // A texture the GPU still reads would show half of the new picture. Waited for before
        // the frame is locked, so that the decoder never waits for the GPU.
        for commands in readers.values {
            commands.waitUntilCompleted()
        }
        readers.removeAll()
        _ = session.withFrame { frame in
            guard frame.generation != 0, let pixels = frame.pixels else { return }
            var whole: [CueRect] = []
            if frame.generation != generation || texture == nil {
                generation = frame.generation
                texture = Self.makeTexture(
                    device: device, width: Int(frame.width), height: Int(frame.height))
                whole = [
                    CueRect(x: 0, y: 0, width: Int32(frame.width), height: Int32(frame.height))
                ]
            }
            guard let texture else { return }
            let changed =
                whole.isEmpty
                ? Array(UnsafeBufferPointer(start: frame.dirty, count: frame.dirty_count)) : whole
            for rect in changed {
                let offset = Int(rect.y) * frame.stride + Int(rect.x) * 4
                texture.replace(
                    region: MTLRegionMake2D(
                        Int(rect.x), Int(rect.y), Int(rect.width), Int(rect.height)),
                    mipmapLevel: 0, withBytes: pixels + offset, bytesPerRow: frame.stride)
            }
        }
        return interval
    }

    func read(by reader: ObjectIdentifier, in commands: MTLCommandBuffer) {
        readers[reader] = commands
    }

    private static func makeTexture(device: MTLDevice, width: Int, height: Int) -> MTLTexture? {
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .bgra8Unorm, width: width, height: height, mipmapped: false)
        descriptor.usage = .shaderRead
        descriptor.storageMode = .shared
        let texture = device.makeTexture(descriptor: descriptor)
        if texture == nil {
            Log.render.error("No texture for a \(width)×\(height) framebuffer.")
        }
        return texture
    }
}
