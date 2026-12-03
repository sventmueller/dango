#include <metal_stdlib>
using namespace metal;

// Mirrors `objects::Vertex`.
struct Vertex {
    packed_float3 position;
    packed_float3 normal;
    packed_float2 uv;
    packed_float4 color;
};

// Mirrors `objects::Uniforms`.
struct Uniforms {
    float4x4 transform;
    float4x4 rotation;
    float4 tint;
    float4 light;
    float2 viewport;
    float brightness;
    float textured;
};

struct Shaded {
    float4 position [[position]];
    float3 normal;
    float2 uv;
    float4 color;
};

// The transform takes model units to drawable pixels with y up and z towards the viewer.
vertex Shaded object_vertex(uint id [[vertex_id]],
                            const device Vertex *vertices [[buffer(0)]],
                            constant Uniforms &u [[buffer(1)]]) {
    Vertex v = vertices[id];
    float4 world = u.transform * float4(float3(v.position), 1.0);
    float deep = 4.0 * max(u.viewport.x, u.viewport.y);
    Shaded out;
    out.position = float4(world.x / u.viewport.x * 2.0 - 1.0, world.y / u.viewport.y * 2.0 + 1.0,
                          clamp(0.5 - world.z / deep, 0.0, 1.0), 1.0);
    out.normal = (u.rotation * float4(float3(v.normal), 0.0)).xyz;
    out.uv = float2(v.uv);
    out.color = float4(v.color) * u.tint;
    return out;
}

fragment float4 object_fragment(Shaded in [[stage_in]],
                                texture2d<float> picture [[texture(0)]],
                                constant Uniforms &u [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::repeat);
    float4 base = in.color;
    if (u.textured > 0.5) {
        base *= picture.sample(smooth, in.uv);
    }
    // Lit from both sides, as models do not agree on which way their faces turn.
    float facing = abs(dot(normalize(in.normal), normalize(u.light.xyz)));
    float lit = u.light.w + (1.0 - u.light.w) * facing;
    float3 rgb = min(base.rgb * lit * u.brightness, 1.0);
    return float4(rgb * base.a, base.a);
}

// Mirrors `surface::SurfacePoint`.
struct SurfaceVertex {
    packed_float3 position;
    packed_float2 uv;
};

struct SurfaceShaded {
    float4 position [[position]];
    float2 uv;
};

// The terminal's picture laid on its surface in 3D, through the camera's matrix to clip space.
vertex SurfaceShaded surface_vertex(uint id [[vertex_id]],
                                    const device SurfaceVertex *vertices [[buffer(0)]],
                                    constant float4x4 &camera [[buffer(1)]]) {
    SurfaceVertex v = vertices[id];
    SurfaceShaded out;
    out.position = camera * float4(float3(v.position), 1.0);
    out.uv = float2(v.uv);
    return out;
}

fragment float4 surface_fragment(SurfaceShaded in [[stage_in]], texture2d<float> picture [[texture(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    return picture.sample(smooth, in.uv);
}
