// Written by compiler/std/ui/shaders/build.py from backdrop.frag with glslang 11:15.1.0, SPIRV-Cross 2021.01.15+1.3.239.0-1build1. Do not edit.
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

struct backdrop_frag_out
{
    float4 out_color [[color(0)]];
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

fragment backdrop_frag_out backdrop_frag(const device Clips& v_169 [[buffer(0)]], constant Push& pc [[buffer(1)]], texture2d<float> source [[texture(0)]], sampler sourceSmplr [[sampler(0)]], float4 gl_FragCoord [[position]])
{
    backdrop_frag_out out = {};
    float2 p = gl_FragCoord.xy;
    float2 at = (p - pc.p3.xy) / float2(pc.p3.z);
    at = fast::clamp(at, float2(0.5), pc.p4.xy - float2(0.5));
    float4 c = source.sample(sourceSmplr, (at / float2(int2(source.get_width(), source.get_height()))));
    float luma = dot(c.xyz, float3(0.2125999927520751953125, 0.715200006961822509765625, 0.072200000286102294921875));
    float4 _264 = c;
    float _272 = c.w;
    float3 _274 = fast::clamp(mix(float3(luma), _264.xyz, float3(pc.p3.w)), float3(0.0), float3(_272));
    c.x = _274.x;
    c.y = _274.y;
    c.z = _274.z;
    c = pc.p2 + (c * (1.0 - pc.p2.w));
    float2 param = p;
    float4 param_1 = pc.p0;
    float4 param_2 = pc.p1;
    float param_3 = sd_rounded(param, param_1, param_2);
    float mask = coverage(param_3);
    int param_4 = int(pc.p4.z);
    float2 param_5 = p;
    out.out_color = (c * mask) * clip_coverage(param_4, param_5, v_169);
    return out;
}

