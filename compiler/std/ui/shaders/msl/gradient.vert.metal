// Written by compiler/std/ui/shaders/build.py from gradient.vert with glslang 11:15.1.0, SPIRV-Cross 2021.01.15+1.3.239.0-1build1. Do not edit.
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

struct gradient_vert_out
{
    float4 v_bounds [[user(locn0)]];
    float4 v_radii [[user(locn1)]];
    float4 v_geometry [[user(locn2)]];
    int4 v_params [[user(locn3)]];
    float4 v_stops0 [[user(locn4)]];
    float4 v_stops1 [[user(locn5)]];
    float4 v_color0 [[user(locn6)]];
    float4 v_color1 [[user(locn7)]];
    float4 v_color2 [[user(locn8)]];
    float4 v_color3 [[user(locn9)]];
    float4 v_color4 [[user(locn10)]];
    float4 v_color5 [[user(locn11)]];
    float4 v_color6 [[user(locn12)]];
    float4 v_color7 [[user(locn13)]];
    float4 gl_Position [[position]];
};

struct gradient_vert_in
{
    float4 a_bounds [[attribute(0)]];
    float4 a_radii [[attribute(1)]];
    float4 a_geometry [[attribute(2)]];
    float4 a_params [[attribute(3)]];
    float4 a_stops0 [[attribute(4)]];
    float4 a_stops1 [[attribute(5)]];
    float4 a_color0 [[attribute(6)]];
    float4 a_color1 [[attribute(7)]];
    float4 a_color2 [[attribute(8)]];
    float4 a_color3 [[attribute(9)]];
    float4 a_color4 [[attribute(10)]];
    float4 a_color5 [[attribute(11)]];
    float4 a_color6 [[attribute(12)]];
    float4 a_color7 [[attribute(13)]];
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

vertex gradient_vert_out gradient_vert(gradient_vert_in in [[stage_in]], constant Push& pc [[buffer(0)]], const device Clips& v_96 [[buffer(1)]], uint gl_VertexIndex [[vertex_id]])
{
    gradient_vert_out out = {};
    int clip = int(in.a_params.x);
    float4 param = in.a_bounds;
    float param_1 = 1.0;
    float4 drawn = grow(param, param_1);
    float4 param_2 = drawn;
    int param_3 = clip;
    out.gl_Position = quad_vertex(param_2, param_3, pc, gl_VertexIndex, v_96);
    out.v_bounds = in.a_bounds;
    out.v_radii = in.a_radii;
    out.v_geometry = in.a_geometry;
    float4 param_4 = drawn;
    int param_5 = clip;
    out.v_params = int4(clip_for(param_4, param_5, v_96), int(in.a_params.y), int(in.a_params.z), 0);
    out.v_stops0 = in.a_stops0;
    out.v_stops1 = in.a_stops1;
    out.v_color0 = in.a_color0;
    out.v_color1 = in.a_color1;
    out.v_color2 = in.a_color2;
    out.v_color3 = in.a_color3;
    out.v_color4 = in.a_color4;
    out.v_color5 = in.a_color5;
    out.v_color6 = in.a_color6;
    out.v_color7 = in.a_color7;
    out.gl_Position.y = -out.gl_Position.y;
    return out;
}

