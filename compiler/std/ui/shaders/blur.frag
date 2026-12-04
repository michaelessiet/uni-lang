#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

// One direction of a separable Gaussian blur: the pixel at `p` of the rectangle `p0` is the
// weighted sum of the pixels of `source` along `p1.xy` around `p - p0.xy + p3.xy`, of
// deviation `p1.z` and out to `p1.w` pixels, inside the rectangle `p2` (x0, y0, x1, y1).
layout(location = 0) out vec4 out_color;

void main() {
    ivec2 at = ivec2(floor(gl_FragCoord.xy - pc.p0.xy + pc.p3.xy));
    ivec2 lo = ivec2(pc.p2.xy);
    ivec2 hi = ivec2(pc.p2.zw) - 1;
    ivec2 dir = ivec2(pc.p1.xy);
    float sigma = pc.p1.z;
    int radius = int(pc.p1.w);
    vec4 sum = vec4(0.0);
    float total = 0.0;
    for (int i = -radius; i <= radius; i++) {
        float w = exp(-float(i * i) / (2.0 * sigma * sigma));
        sum += texelFetch(source, clamp(at + dir * i, lo, hi), 0) * w;
        total += w;
    }
    out_color = sum / total;
}
