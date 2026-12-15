// Written by compiler/std/ui/shaders/build.py from quad.frag with glslang 11:15.1.0, SPIRV-Cross 2021.01.15+1.3.239.0-1build1. Do not edit.
#pragma clang diagnostic ignored "-Wmissing-prototypes"

#include <metal_stdlib>
#include <simd/simd.h>

using namespace metal;

struct Clip
{
    float4 rect;
    float4 round_rect;
    float4 radii;
};

struct Clip_1
{
    float4 rect;
    float4 round_rect;
    float4 radii;
};

struct Clips
{
    Clip_1 clips[1];
};

struct Push
{
    float4 viewport;
    float4 p0;
    float4 p1;
    float4 p2;
    float4 p3;
    float4 p4;
};

struct quad_frag_out
{
    float4 out_color [[color(0)]];
};

struct quad_frag_in
{
    float4 v_bounds [[user(locn0), flat]];
    float4 v_fill [[user(locn1), flat]];
    float4 v_border [[user(locn2), flat]];
    float4 v_widths [[user(locn3), flat]];
    float4 v_radii [[user(locn4), flat]];
    int v_clip [[user(locn5)]];
};

static inline __attribute__((always_inline))
float sd_rounded(thread const float2& p, thread const float4& rect, thread const float4& radii)
{
    float2 half_size = rect.zw * 0.5;
    float2 q0 = p - (rect.xy + half_size);
    float _54;
    if (q0.x > 0.0)
    {
        float _61;
        if (q0.y > 0.0)
        {
            _61 = radii.z;
        }
        else
        {
            _61 = radii.y;
        }
        _54 = _61;
    }
    else
    {
        float _75;
        if (q0.y > 0.0)
        {
            _75 = radii.w;
        }
        else
        {
            _75 = radii.x;
        }
        _54 = _75;
    }
    float r = _54;
    r = fast::min(r, fast::min(half_size.x, half_size.y));
    float2 q = (abs(q0) - half_size) + float2(r);
    return (fast::min(fast::max(q.x, q.y), 0.0) + length(fast::max(q, float2(0.0)))) - r;
}

static inline __attribute__((always_inline))
float coverage(thread const float& d)
{
    return fast::clamp(0.5 - d, 0.0, 1.0);
}

static inline __attribute__((always_inline))
float rect_coverage(thread const float2& p, thread const float4& r)
{
    float2 lo = fast::clamp((p - r.xy) + float2(0.5), float2(0.0), float2(1.0));
    float2 hi = fast::clamp(((r.xy + r.zw) - p) + float2(0.5), float2(0.0), float2(1.0));
    float2 m = fast::min(lo, hi);
    return m.x * m.y;
}

static inline __attribute__((always_inline))
float clip_coverage(thread const int& clip, thread const float2& p, const device Clips& v_169)
{
    float cov = 1.0;
    if (clip >= 0)
    {
        Clip c;
        c.rect = v_169.clips[clip].rect;
        c.round_rect = v_169.clips[clip].round_rect;
        c.radii = v_169.clips[clip].radii;
        float2 param = p;
        float4 param_1 = c.rect;
        cov = rect_coverage(param, param_1);
        if (c.round_rect.z > 0.0)
        {
            float2 param_2 = p;
            float4 param_3 = c.round_rect;
            float4 param_4 = c.radii;
            float param_5 = sd_rounded(param_2, param_3, param_4);
            cov *= coverage(param_5);
        }
    }
    return cov;
}

fragment quad_frag_out quad_frag(quad_frag_in in [[stage_in]], const device Clips& v_169 [[buffer(0)]], float4 gl_FragCoord [[position]])
{
    quad_frag_out out = {};
    float2 p = gl_FragCoord.xy;
    float2 param = p;
    float4 param_1 = in.v_bounds;
    float4 param_2 = in.v_radii;
    float param_3 = sd_rounded(param, param_1, param_2);
    float outer = coverage(param_3);
    float inner = outer;
    float4 w = in.v_widths;
    bool _233 = w.x > 0.0;
    bool _240;
    if (!_233)
    {
        _240 = w.y > 0.0;
    }
    else
    {
        _240 = _233;
    }
    bool _247;
    if (!_240)
    {
        _247 = w.z > 0.0;
    }
    else
    {
        _247 = _240;
    }
    bool _254;
    if (!_247)
    {
        _254 = w.w > 0.0;
    }
    else
    {
        _254 = _247;
    }
    if (_254)
    {
        float4 r = float4(in.v_bounds.x + w.w, in.v_bounds.y + w.x, (in.v_bounds.z - w.y) - w.w, (in.v_bounds.w - w.x) - w.z);
        float4 radii = fast::max(in.v_radii - float4(fast::max(w.w, w.x), fast::max(w.x, w.y), fast::max(w.y, w.z), fast::max(w.z, w.w)), float4(0.0));
        bool _314 = r.z > 0.0;
        bool _320;
        if (_314)
        {
            _320 = r.w > 0.0;
        }
        else
        {
            _320 = _314;
        }
        float _321;
        if (_320)
        {
            float2 param_4 = p;
            float4 param_5 = r;
            float4 param_6 = radii;
            float param_7 = sd_rounded(param_4, param_5, param_6);
            _321 = fast::min(coverage(param_7), outer);
        }
        else
        {
            _321 = 0.0;
        }
        inner = _321;
    }
    float4 band = in.v_border + (in.v_fill * (1.0 - in.v_border.w));
    int param_8 = in.v_clip;
    float2 param_9 = p;
    out.out_color = ((in.v_fill * inner) + (band * (outer - inner))) * clip_coverage(param_8, param_9, v_169);
    return out;
}

