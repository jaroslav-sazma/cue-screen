import Metal

// The shaders are compiled when the app starts rather than when it is built, so that building it
// needs no Metal toolchain beyond the system's. A triangle covers the viewport; the exact path
// reads one texel per pixel, the scaled one filters.
nonisolated enum PictureShaders {
    struct Pipelines: @unchecked Sendable {
        let exact: any MTLRenderPipelineState
        let scaled: any MTLRenderPipelineState
    }

    static let pixelFormat = MTLPixelFormat.bgra8Unorm

    static func pipelines(device: any MTLDevice) async throws -> Pipelines {
        let library = try await device.makeLibrary(source: source, options: nil)
        func pipeline(_ fragment: String) async throws -> any MTLRenderPipelineState {
            let descriptor = MTLRenderPipelineDescriptor()
            descriptor.vertexFunction = library.makeFunction(name: "picture_vertex")
            descriptor.fragmentFunction = library.makeFunction(name: fragment)
            descriptor.colorAttachments[0].pixelFormat = pixelFormat
            return try await device.makeRenderPipelineState(descriptor: descriptor)
        }
        return Pipelines(
            exact: try await pipeline("picture_exact"), scaled: try await pipeline("picture_scaled")
        )
    }

    static let source = """
        #include <metal_stdlib>
        using namespace metal;

        struct Fragment {
            float4 position [[position]];
            float2 uv;
        };

        struct Source {
            float2 origin;
            float2 size;
            float scale;
        };

        vertex Fragment picture_vertex(uint id [[vertex_id]]) {
            float2 uv = float2((id << 1) & 2, id & 2);
            Fragment out;
            out.position = float4(uv.x * 2 - 1, 1 - uv.y * 2, 0, 1);
            out.uv = uv;
            return out;
        }

        fragment float4 picture_exact(Fragment in [[stage_in]],
                                      texture2d<float> picture [[texture(0)]],
                                      constant Source &source [[buffer(0)]]) {
            uint2 texel = uint2(source.origin + min(floor(in.uv * source.size), source.size - 1));
            return float4(picture.read(texel).rgb, 1);
        }

        // Enlarged, bilinear; shrunk, the mean of up to 4 x 4 bilinear taps over the footprint of
        // each pixel, so that text does not alias. Taps stay inside the source, which may be one
        // display of several in the framebuffer.
        fragment float4 picture_scaled(Fragment in [[stage_in]],
                                       texture2d<float> picture [[texture(0)]],
                                       sampler linear [[sampler(0)]],
                                       constant Source &source [[buffer(0)]]) {
            float2 texture_size = float2(picture.get_width(), picture.get_height());
            float2 low = source.origin + 0.5;
            float2 high = source.origin + source.size - 0.5;
            float2 centre = source.origin + in.uv * source.size;
            if (source.scale <= 1) {
                return float4(picture.sample(linear, clamp(centre, low, high) / texture_size).rgb, 1);
            }
            int taps = clamp(int(ceil(source.scale)), 1, 4);
            float step = source.scale / taps;
            float2 first = centre - 0.5 * source.scale + 0.5 * step;
            float3 sum = 0;
            for (int y = 0; y < taps; y++) {
                for (int x = 0; x < taps; x++) {
                    float2 at = clamp(first + float2(x, y) * step, low, high);
                    sum += picture.sample(linear, at / texture_size).rgb;
                }
            }
            return float4(sum / float(taps * taps), 1);
        }
        """
}
