#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

// Copies `source` into the rectangle `p0`, scaled: the pixel at `p` reads `source` at
// `p1.xy + (p - p0.xy) * p1.zw`, linearly filtered, inside the rectangle `p2` (x0, y0, x1,
// y1) of `source`. Halving, with a scale of 2, averages each square of four pixels.
layout(location = 0) out vec4 out_color;

void main() {
    vec2 at = pc.p1.xy + (gl_FragCoord.xy - pc.p0.xy) * pc.p1.zw;
    at = clamp(at, pc.p2.xy + 0.5, pc.p2.zw - 0.5);
    out_color = texture(source, at / vec2(textureSize(source, 0)));
}
