import Metal
import Testing

struct PictureShadersTests {
    @Test(.enabled(if: MTLCreateSystemDefaultDevice() != nil, "needs a Metal device"))
    func bothPipelinesCompile() async throws {
        let device = try #require(MTLCreateSystemDefaultDevice())
        let pipelines = try await PictureShaders.pipelines(device: device)
        #expect(pipelines.exact.device === device)
        #expect(pipelines.scaled.device === device)
    }
}
