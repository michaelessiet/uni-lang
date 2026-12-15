// Written by compiler/std/ui/shaders/build.py from quad.vert with glslang 11:15.1.0, SPIRV-Cross 2021.01.15+1.3.239.0-1build1. Do not edit.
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

struct Clip_1
{
    float4 rect;
    float4 round_rect;
    float4 radii;
};

struct quad_vert_out
{
    float4 v_bounds [[user(locn0)]];
    float4 v_fill [[user(locn1)]];
    float4 v_border [[user(locn2)]];
    float4 v_widths [[user(locn3)]];
    float4 v_radii [[user(locn4)]];
    int v_clip [[user(locn5)]];
    float4 gl_Position [[position]];
};

struct quad_vert_in
{
    float4 a_bounds [[attribute(0)]];
    float4 a_fill [[attribute(1)]];
    float4 a_border [[attribute(2)]];
    float4 a_widths [[attribute(3)]];
    float4 a_radii [[attribute(4)]];
    float4 a_params [[attribute(5)]];
};

static inline __attribute__((always_inline))
float4 grow(thread const float4& r, thread const float& by)
{
    return float4(r.xy - float2(by), r.zw + float2(2.0 * by));
}

static inline __attribute__((always_inline))
float4 clipped(thread const float4& r, thread const int& clip, const device Clips& v_96)
{
    float4 param = v_96.clips[clip].rect;
    float param_1 = 1.0;
    float4 c = grow(param, param_1);
    float2 lo = fast::max(r.xy, c.xy);
    float2 hi = fast::min(r.xy + r.zw, c.xy + c.zw);
    return float4(lo, fast::max(hi - lo, float2(0.0)));
}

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

static inline __attribute__((always_inline))
float4 quad_vertex(thread const float4& r, thread const int& clip, constant Push& pc, thread uint& gl_VertexIndex, const device Clips& v_96)
{
    float4 param = r;
    int param_1 = clip;
    float4 c = clipped(param, param_1, v_96);
    float2 param_2 = c.xy + (unit_corner(gl_VertexIndex) * c.zw);
    return to_ndc(param_2, pc);
}

static inline __attribute__((always_inline))
int clip_for(thread const float4& r, thread const int& clip, const device Clips& v_96)
{
    Clip_1 c;
    c.rect = v_96.clips[clip].rect;
    c.round_rect = v_96.clips[clip].round_rect;
    c.radii = v_96.clips[clip].radii;
    float2 lo = r.xy - c.rect.xy;
    float2 hi = (c.rect.xy + c.rect.zw) - (r.xy + r.zw);
    bool _175 = c.round_rect.z <= 0.0;
    bool _192;
    if (_175)
    {
        _192 = fast::min(fast::min(lo.x, lo.y), fast::min(hi.x, hi.y)) >= 2.0;
    }
    else
    {
        _192 = _175;
    }
    return _192 ? (-1) : clip;
}

vertex quad_vert_out quad_vert(quad_vert_in in [[stage_in]], constant Push& pc [[buffer(0)]], const device Clips& v_96 [[buffer(1)]], uint gl_VertexIndex [[vertex_id]])
{
    quad_vert_out out = {};
    int clip = int(in.a_params.x);
    float4 param = in.a_bounds;
    float param_1 = 1.0;
    float4 drawn = grow(param, param_1);
    float4 param_2 = drawn;
    int param_3 = clip;
    out.gl_Position = quad_vertex(param_2, param_3, pc, gl_VertexIndex, v_96);
    out.v_bounds = in.a_bounds;
    out.v_fill = in.a_fill;
    out.v_border = in.a_border;
    out.v_widths = in.a_widths;
    out.v_radii = in.a_radii;
    float4 param_4 = drawn;
    int param_5 = clip;
    out.v_clip = clip_for(param_4, param_5, v_96);
    out.gl_Position.y = -out.gl_Position.y;
    return out;
}

