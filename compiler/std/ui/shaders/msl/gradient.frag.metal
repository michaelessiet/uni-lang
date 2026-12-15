// Written by compiler/std/ui/shaders/build.py from gradient.frag with glslang 11:15.1.0, SPIRV-Cross 2021.01.15+1.3.239.0-1build1. Do not edit.
#pragma clang diagnostic ignored "-Wmissing-prototypes"
#pragma clang diagnostic ignored "-Wmissing-braces"

#include <metal_stdlib>
#include <simd/simd.h>

using namespace metal;

template<typename T, size_t Num>
struct spvUnsafeArray
{
    T elements[Num ? Num : 1];
    
    thread T& operator [] (size_t pos) thread
    {
        return elements[pos];
    }
    constexpr const thread T& operator [] (size_t pos) const thread
    {
        return elements[pos];
    }
    
    device T& operator [] (size_t pos) device
    {
        return elements[pos];
    }
    constexpr const device T& operator [] (size_t pos) const device
    {
        return elements[pos];
    }
    
    constexpr const constant T& operator [] (size_t pos) const constant
    {
        return elements[pos];
    }
    
    threadgroup T& operator [] (size_t pos) threadgroup
    {
        return elements[pos];
    }
    constexpr const threadgroup T& operator [] (size_t pos) const threadgroup
    {
        return elements[pos];
    }
};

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

struct gradient_frag_out
{
    float4 out_color [[color(0)]];
};

struct gradient_frag_in
{
    float4 v_bounds [[user(locn0), flat]];
    float4 v_radii [[user(locn1), flat]];
    float4 v_geometry [[user(locn2), flat]];
    int4 v_params [[user(locn3)]];
    float4 v_stops0 [[user(locn4), flat]];
    float4 v_stops1 [[user(locn5), flat]];
    float4 v_color0 [[user(locn6), flat]];
    float4 v_color1 [[user(locn7), flat]];
    float4 v_color2 [[user(locn8), flat]];
    float4 v_color3 [[user(locn9), flat]];
    float4 v_color4 [[user(locn10), flat]];
    float4 v_color5 [[user(locn11), flat]];
    float4 v_color6 [[user(locn12), flat]];
    float4 v_color7 [[user(locn13), flat]];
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

fragment gradient_frag_out gradient_frag(gradient_frag_in in [[stage_in]], const device Clips& v_169 [[buffer(0)]], float4 gl_FragCoord [[position]])
{
    gradient_frag_out out = {};
    float2 p = gl_FragCoord.xy;
    float2 param = p;
    float4 param_1 = in.v_bounds;
    float4 param_2 = in.v_radii;
    float param_3 = sd_rounded(param, param_1, param_2);
    int param_4 = in.v_params.x;
    float2 param_5 = p;
    float shape = coverage(param_3) * clip_coverage(param_4, param_5, v_169);
    float t;
    if (in.v_params.y == 0)
    {
        float2 d = in.v_geometry.zw - in.v_geometry.xy;
        t = dot(p - in.v_geometry.xy, d) / fast::max(dot(d, d), 9.9999999747524270787835121154785e-07);
    }
    else
    {
        t = length((p - in.v_geometry.xy) / fast::max(in.v_geometry.zw, float2(9.9999999747524270787835121154785e-07)));
    }
    t = fast::clamp(t, 0.0, 1.0);
    spvUnsafeArray<float, 8> _298 = spvUnsafeArray<float, 8>({ in.v_stops0.x, in.v_stops0.y, in.v_stops0.z, in.v_stops0.w, in.v_stops1.x, in.v_stops1.y, in.v_stops1.z, in.v_stops1.w });
    spvUnsafeArray<float, 8> stops;
    stops = _298;
    spvUnsafeArray<float4, 8> _318 = spvUnsafeArray<float4, 8>({ in.v_color0, in.v_color1, in.v_color2, in.v_color3, in.v_color4, in.v_color5, in.v_color6, in.v_color7 });
    spvUnsafeArray<float4, 8> colors;
    colors = _318;
    float4 color = colors[0];
    float4 _355;
    for (int i = 1; i < 8; i++)
    {
        if (i >= in.v_params.z)
        {
            break;
        }
        float a = stops[i - 1];
        float b = stops[i];
        if (t > a)
        {
            if (b > a)
            {
                _355 = mix(colors[i - 1], colors[i], float4(fast::clamp((t - a) / (b - a), 0.0, 1.0)));
            }
            else
            {
                _355 = colors[i];
            }
            color = _355;
        }
    }
    float _noise = fract(52.98291778564453125 * fract(dot(p, float2(0.067110560834407806396484375, 0.005837149918079376220703125)))) - 0.5;
    color = fast::clamp(color + (float4(float3(_noise / 255.0), 0.0) * color.w), float4(0.0), float4(color.w, color.w, color.w, 1.0));
    out.out_color = color * shape;
    return out;
}

