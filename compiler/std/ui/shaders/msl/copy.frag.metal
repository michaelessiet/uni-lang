// Written by compiler/std/ui/shaders/build.py from copy.frag with glslang 11:15.1.0, SPIRV-Cross 2021.01.15+1.3.239.0-1build1. Do not edit.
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

struct copy_frag_out
{
    float4 out_color [[color(0)]];
};

fragment copy_frag_out copy_frag(constant Push& pc [[buffer(0)]], texture2d<float> source [[texture(0)]], sampler sourceSmplr [[sampler(0)]], float4 gl_FragCoord [[position]])
{
    copy_frag_out out = {};
    float2 at = pc.p1.xy + ((gl_FragCoord.xy - pc.p0.xy) * pc.p1.zw);
    at = fast::clamp(at, pc.p2.xy + float2(0.5), pc.p2.zw - float2(0.5));
    out.out_color = source.sample(sourceSmplr, (at / float2(int2(source.get_width(), source.get_height()))));
    return out;
}

