#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

layout(location = 0) flat in vec4 v_dest;
layout(location = 1) flat in vec4 v_tile;
layout(location = 2) flat in vec4 v_radii;
layout(location = 3) flat in vec4 v_params;

layout(location = 0) out vec4 out_color;

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 texel = v_tile.xy + (p - v_dest.xy) * v_tile.zw / v_dest.zw;
    vec4 c = texture(color_atlas, texel / vec2(textureSize(color_atlas, 0)));
    if (v_params.y > 0.5) {
        c.rgb = vec3(dot(c.rgb, vec3(0.2126, 0.7152, 0.0722)));
    }
    float mask = coverage(sd_rounded(p, v_dest, v_radii));
    out_color = c * v_params.x * mask * clip_coverage(int(v_params.z), p);
}
