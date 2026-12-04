#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

// Glass: what was drawn behind the rounded rectangle `p0` (corners `p1`), blurred into
// `source` at a smaller size, saturated, tinted with `p2`, and laid back inside the shape.
// The blurred copy starts at `p3.xy` of the surface and is `p3.z` times smaller; `p3.w` is
// the saturation; `p4.xy` is the size of the blurred copy and `p4.z` the clip.
layout(location = 0) out vec4 out_color;

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 at = (p - pc.p3.xy) / pc.p3.z;
    at = clamp(at, vec2(0.5), pc.p4.xy - 0.5);
    vec4 c = texture(source, at / vec2(textureSize(source, 0)));
    float luma = dot(c.rgb, vec3(0.2126, 0.7152, 0.0722));
    c.rgb = clamp(mix(vec3(luma), c.rgb, pc.p3.w), vec3(0.0), vec3(c.a));
    c = pc.p2 + c * (1.0 - pc.p2.a);
    float mask = coverage(sd_rounded(p, pc.p0, pc.p1));
    out_color = c * mask * clip_coverage(int(pc.p4.z), p);
}
