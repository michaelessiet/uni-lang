#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

// A layer drawn on a surface of its own, laid on the surface below with an opacity: `p0` is
// the part it covers, `p1.x` its opacity and `p1.y` the clip.
layout(location = 0) out vec4 out_color;

void main() {
    vec2 p = gl_FragCoord.xy;
    vec4 c = texture(source, p / vec2(textureSize(source, 0)));
    out_color = c * pc.p1.x * clip_coverage(int(pc.p1.y), p);
}
