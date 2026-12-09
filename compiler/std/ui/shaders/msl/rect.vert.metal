// Written by compiler/std/ui/shaders/build.py from rect.vert with glslang 11:15.1.0, SPIRV-Cross 2021.01.15+1.3.239.0-1build1. Do not edit.
#pragma clang diagnostic ignored "-Wmissing-prototypes"

#include <metal_stdlib>
#include <simd/simd.h>

using namespace metal;

struct Push
{
    float4 viewport;
    float4 p0;
    float4 p1;
    float4 p2;
    float4 p3;
    float4 p4;
};

struct Clip
{
    float4 rect;
    float4 round_rect;
    float4 radii;
};

struct Clips
{
    Clip clips[1];
};

struct rect_vert_out
{
    float4 gl_Position [[position]];
};

static inline __attribute__((always_inline))
float2 unit_corner(thread uint& gl_VertexIndex)
{
    return float2(float(int(gl_VertexIndex) & 1), float(int(gl_VertexIndex) >> 1));
}

static inline __attribute__((always_inline))
float4 to_ndc(thread const float2& p, constant Push& pc)
{
    return float4(((p / pc.viewport.xy) * 2.0) - float2(1.0), 0.0, 1.0);
}

vertex rect_vert_out rect_vert(constant Push& pc [[buffer(0)]], uint gl_VertexIndex [[vertex_id]])
{
    rect_vert_out out = {};
    float2 param = pc.p0.xy + (unit_corner(gl_VertexIndex) * pc.p0.zw);
    out.gl_Position = to_ndc(param, pc);
    out.gl_Position.y = -out.gl_Position.y;
    return out;
}

