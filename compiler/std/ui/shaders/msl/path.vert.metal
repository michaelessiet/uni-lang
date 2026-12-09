// Written by compiler/std/ui/shaders/build.py from path.vert with glslang 11:15.1.0, SPIRV-Cross 2021.01.15+1.3.239.0-1build1. Do not edit.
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

struct path_vert_out
{
    float4 v_color [[user(locn0)]];
    int v_clip [[user(locn1)]];
    float4 gl_Position [[position]];
};

struct path_vert_in
{
    float4 a_vertex [[attribute(0)]];
    float4 a_color [[attribute(1)]];
};

static inline __attribute__((always_inline))
float4 to_ndc(thread const float2& p, constant Push& pc)
{
    return float4(((p / pc.viewport.xy) * 2.0) - float2(1.0), 0.0, 1.0);
}

vertex path_vert_out path_vert(path_vert_in in [[stage_in]], constant Push& pc [[buffer(0)]])
{
    path_vert_out out = {};
    float2 param = in.a_vertex.xy;
    out.gl_Position = to_ndc(param, pc);
    out.v_color = in.a_color * in.a_vertex.z;
    out.v_clip = int(in.a_vertex.w);
    out.gl_Position.y = -out.gl_Position.y;
    return out;
}

