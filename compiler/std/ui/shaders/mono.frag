#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

layout(location = 0) flat in vec4 v_dest;
layout(location = 1) flat in vec4 v_tile;
layout(location = 2) flat in vec4 v_color;
layout(location = 3) flat in int v_clip;

layout(location = 0) out vec4 out_color;

void main() {
    vec2 p = gl_FragCoord.xy;
    // A sprite drawn at its size samples the middle of each texel.
    vec2 texel = v_tile.xy + (p - v_dest.xy) * v_tile.zw / v_dest.zw;
    float a = texture(alpha_atlas, texel / vec2(textureSize(alpha_atlas, 0))).r;
    out_color = v_color * a * clip_coverage(v_clip, p);
}
