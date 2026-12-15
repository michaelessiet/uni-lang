// Written by compiler/std/ui/shaders/build.py from shadow.frag with glslang 11:15.1.0, SPIRV-Cross 2021.01.15+1.3.239.0-1build1. Do not edit.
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

struct shadow_frag_out
{
    float4 out_color [[color(0)]];
};

struct shadow_frag_in
{
    float4 v_bounds [[user(locn0), flat]];
    float4 v_radii [[user(locn1), flat]];
    float4 v_color [[user(locn2), flat]];
    float v_sigma [[user(locn3), flat]];
    int v_clip [[user(locn4)]];
    int v_inset [[user(locn5)]];
    float4 v_box [[user(locn6), flat]];
    float4 v_box_radii [[user(locn7), flat]];
};

static inline __attribute__((always_inline))
float2 erf2(thread const float2& x)
{
    float2 s = sign(x);
    float2 a = abs(x);
    float2 t = float2(1.0) + ((float2(0.2783930003643035888671875) + ((float2(0.23038899898529052734375) + ((a * a) * 0.07810799777507781982421875)) * a)) * a);
    t *= t;
    return s - (s / (t * t));
}

static inline __attribute__((always_inline))
float blur_along_x(thread const float& x, thread const float& y, thread const float& sigma, thread const float& corner, thread const float2& half_size)
{
    float delta = fast::min((half_size.y - corner) - abs(y), 0.0);
    float curved = (half_size.x - corner) + sqrt(fast::max(0.0, (corner * corner) - (delta * delta)));
    float2 param = (float2(x) + float2(-curved, curved)) * (0.707106769084930419921875 / sigma);
    float2 integral = float2(0.5) + (erf2(param) * 0.5);
    return integral.y - integral.x;
}

static inline __attribute__((always_inline))
float gaussian(thread const float& x, thread const float& sigma)
{
    return exp((-(x * x)) / ((2.0 * sigma) * sigma)) / (2.5066282749176025390625 * sigma);
}

static inline __attribute__((always_inline))
float sd_rounded(thread const float2& p, thread const float4& rect, thread const float4& radii)
{
    float2 half_size = rect.zw * 0.5;
    float2 q0 = p - (rect.xy + half_size);
    float _71;
    if (q0.x > 0.0)
    {
        float _78;
        if (q0.y > 0.0)
        {
            _78 = radii.z;
        }
        else
        {
            _78 = radii.y;
        }
        _71 = _78;
    }
    else
    {
        float _92;
        if (q0.y > 0.0)
        {
            _92 = radii.w;
        }
        else
        {
            _92 = radii.x;
        }
        _71 = _92;
    }
    float r = _71;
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
float clip_coverage(thread const int& clip, thread const float2& p, const device Clips& v_186)
{
    float cov = 1.0;
    if (clip >= 0)
    {
        Clip c;
        c.rect = v_186.clips[clip].rect;
        c.round_rect = v_186.clips[clip].round_rect;
        c.radii = v_186.clips[clip].radii;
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

fragment shadow_frag_out shadow_frag(shadow_frag_in in [[stage_in]], const device Clips& v_186 [[buffer(0)]], float4 gl_FragCoord [[position]])
{
    shadow_frag_out out = {};
    float2 p = gl_FragCoord.xy;
    float2 half_size = in.v_bounds.zw * 0.5;
    float2 point = p - (in.v_bounds.xy + half_size);
    float _348;
    if (point.x > 0.0)
    {
        float _354;
        if (point.y > 0.0)
        {
            _354 = in.v_radii.z;
        }
        else
        {
            _354 = in.v_radii.y;
        }
        _348 = _354;
    }
    else
    {
        float _369;
        if (point.y > 0.0)
        {
            _369 = in.v_radii.w;
        }
        else
        {
            _369 = in.v_radii.x;
        }
        _348 = _369;
    }
    float corner = _348;
    corner = fast::min(corner, fast::min(half_size.x, half_size.y));
    float low = point.y - half_size.y;
    float high = point.y + half_size.y;
    float start = fast::clamp((-3.0) * in.v_sigma, low, high);
    float end = fast::clamp(3.0 * in.v_sigma, low, high);
    float step_y = (end - start) / 4.0;
    float y = start + (step_y * 0.5);
    float alpha = 0.0;
    for (int i = 0; i < 4; i++)
    {
        float param = point.x;
        float param_1 = point.y - y;
        float param_2 = in.v_sigma;
        float param_3 = corner;
        float2 param_4 = half_size;
        float param_5 = y;
        float param_6 = in.v_sigma;
        alpha += ((blur_along_x(param, param_1, param_2, param_3, param_4) * gaussian(param_5, param_6)) * step_y);
        y += step_y;
    }
    if (in.v_inset == 1)
    {
        float2 param_7 = p;
        float4 param_8 = in.v_box;
        float4 param_9 = in.v_box_radii;
        float param_10 = sd_rounded(param_7, param_8, param_9);
        alpha = (1.0 - fast::clamp(alpha, 0.0, 1.0)) * coverage(param_10);
    }
    int param_11 = in.v_clip;
    float2 param_12 = p;
    out.out_color = (in.v_color * alpha) * clip_coverage(param_11, param_12, v_186);
    return out;
}

