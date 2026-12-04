// Written by compiler/std/ui/shaders/build.py from blur.frag with glslang 11:15.1.0, SPIRV-Cross 2021.01.15+1.3.239.0-1build1. Do not edit.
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

struct blur_frag_out
{
    float4 out_color [[color(0)]];
};

fragment blur_frag_out blur_frag(constant Push& pc [[buffer(0)]], texture2d<float> source [[texture(0)]], sampler sourceSmplr [[sampler(0)]], float4 gl_FragCoord [[position]])
{
    blur_frag_out out = {};
    int2 at = int2(floor((gl_FragCoord.xy - pc.p0.xy) + pc.p3.xy));
    int2 lo = int2(pc.p2.xy);
    int2 hi = int2(pc.p2.zw) - int2(1);
    int2 dir = int2(pc.p1.xy);
    float sigma = pc.p1.z;
    int radius = int(pc.p1.w);
    float4 sum = float4(0.0);
    float total = 0.0;
    int _72 = -radius;
    for (int i = _72; i <= radius; i++)
    {
        float w = exp((-float(i * i)) / ((2.0 * sigma) * sigma));
        sum += (source.read(uint2(clamp(at + (dir * int2(i)), lo, hi)), 0) * w);
        total += w;
    }
    out.out_color = sum / float4(total);
    return out;
}

