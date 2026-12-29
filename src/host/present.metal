#include <metal_stdlib>
using namespace metal;

struct Vertex {
    float4 position [[position]];
    float2 uv;
};

// One oversized triangle, with the top-left of the desktop at UV (0, 0).
vertex Vertex desktop_vertex(uint id [[vertex_id]]) {
    float2 uv = float2(id == 1 ? 2.0 : 0.0, id == 2 ? 2.0 : 0.0);
    return Vertex{float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0), uv};
}

fragment float4 desktop_pixel(Vertex v [[stage_in]], texture2d<float> desktop [[texture(0)]]) {
    constexpr sampler pixel(coord::normalized, address::clamp_to_edge, filter::nearest);
    // The DIB has 0x00RRGGBB words. Ignore the high byte, even on a transparent layer.
    return float4(desktop.sample(pixel, v.uv).rgb, 1.0);
}
