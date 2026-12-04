#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

layout(location = 0) flat in vec4 v_bounds;
layout(location = 1) flat in vec4 v_fill;
layout(location = 2) flat in vec4 v_border;
layout(location = 3) flat in vec4 v_widths;
layout(location = 4) flat in vec4 v_radii;
layout(location = 5) flat in int v_clip;

layout(location = 0) out vec4 out_color;

void main() {
    vec2 p = gl_FragCoord.xy;
    float outer = coverage(sd_rounded(p, v_bounds, v_radii));
    float inner = outer;
    vec4 w = v_widths;
    if (w.x > 0.0 || w.y > 0.0 || w.z > 0.0 || w.w > 0.0) {
        // The inside of the border, its corners' radii less the border's width.
        vec4 r = vec4(v_bounds.x + w.w, v_bounds.y + w.x, v_bounds.z - w.y - w.w, v_bounds.w - w.x - w.z);
        vec4 radii = max(v_radii - vec4(max(w.w, w.x), max(w.x, w.y), max(w.y, w.z), max(w.z, w.w)), vec4(0.0));
        inner = (r.z > 0.0 && r.w > 0.0) ? min(coverage(sd_rounded(p, r, radii)), outer) : 0.0;
    }
    // The border is laid over the fill, which goes under it to the outer edge.
    vec4 band = v_border + v_fill * (1.0 - v_border.a);
    out_color = (v_fill * inner + band * (outer - inner)) * clip_coverage(v_clip, p);
}
